// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! What is kept of `weave-record/2` containers.
//!
//! ```text
//! context/<hex>.json                            weave.* records for later runs, by file digest
//! context-lists/<sha256>.json                   the context of a run: a list of those names
//! policies/<sha256>.json                        exact policy bytes of a run
//! policy-log/<seq>.json                         which policy was used; the last one counts
//! containers/<hex>/original/... | original.zip  received bytes
//! containers/<hex>/traceweave/meta.json         written once, at import
//! containers/<hex>/traceweave/runs/<run>.json   inputs of a run: policy and context list
//! containers/<hex>/traceweave/reports/<rev>/<run>.json   report bytes of verifier <rev>
//! containers/<hex>/traceweave/events/<seq>.json later judgements, reports of a new verifier
//! rejected/<seq>/traceweave/...                 metadata, run and report, no original
//! aborted/<seq>.json, index.json, .journal.json, .txn-<op>.partial/   as in version 1
//! ```
//!
//! `<hex>` of a container is its manifest digest. `<run>` is the SHA-256 of the file's own content,
//! so equal inputs are one run. Transactions are those of [`crate::journal`].
//!
//! The metadata says which context records must exist (`context_kept`). One that is missing or
//! changed stops every command; it is never left out silently. Files nobody asked for are ignored.

use std::collections::{BTreeMap, BTreeSet};

use hyphaweave_verify_2::v2::{digest, limits};
use hyphaweave_verify_2::ContainerInput;
use serde_json::{json as j, Value};

use super::judge::{
    self, check_context_limits, hex_of, ContextFile, Decision, Judgement, StoredContainer,
};
use super::policy::{admit, Admitted, AppliedPolicy, LastPolicy};
use super::{MEANING, RECORD_FORMAT};
use crate::fault;
use crate::intake::{Form, Received};
use crate::journal::{self, audit_record, to_bytes, AuditSink, Recovery, ABORTED_DIR};
use crate::port::{StoreError, WeavePort};
use crate::store::{ACCEPTED_DIR, INDEX, META, REJECTED_DIR};
use crate::{sha256_hex, ImportError, HYPHAWEAVE_2_REV, HYPHAWEAVE_REPOSITORY};

/// Records for later runs.
pub const CONTEXT_DIR: &str = "context";
/// Contexts of runs.
pub const CONTEXT_LISTS_DIR: &str = "context-lists";
/// Policies of runs.
pub const POLICIES_DIR: &str = "policies";
/// Order of the policies used.
pub const POLICY_LOG_DIR: &str = "policy-log";

const AUDIT_FORMAT: &str = "traceweave-weave2-audit/1";
const RUN_FORMAT: &str = "traceweave-weave2-run/1";
const REPORT_LIMIT: u64 = 256 * 1024 * 1024;

/// An open transaction: files staged so far and where they go.
struct Txn {
    op: String,
    staging: String,
    seq: u64,
    moves: Vec<(String, String)>,
}

/// Result of [`Store::import`].
#[derive(Clone, Debug)]
pub struct ImportOutcome {
    /// Received form.
    pub form: Form,
    /// What was found and decided.
    pub judgement: Judgement,
    /// Its audit entry. A duplicate has one only if its policy had to be recorded.
    pub audit_seq: Option<u64>,
    /// Where it was stored.
    pub stored_at: Option<String>,
    /// Other accepted containers should be judged again: this one brought new identity events or
    /// revocations.
    pub recheck_recommended: bool,
    /// Recovery done before the import.
    pub recovery: Recovery,
}

impl ImportOutcome {
    /// Command output.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let judgement = &self.judgement;
        let mut meaning = vec![MEANING.to_string()];
        let mut say = |condition: bool, text: &str| {
            if condition {
                meaning.push(text.to_string());
            }
        };
        say(
            judgement.summary["authentication"]["container"].is_u64(),
            "records counted under authentication.container carry no signature of their own: only the publisher of the \
             container vouches for them, and their actor is the publisher's statement",
        );
        say(
            judgement.summary["identities_without_anchor"]
                .as_array()
                .is_some_and(|list| !list.is_empty()),
            "identities_without_anchor: the policy names no anchor for them. Compare identity and inception digest with the \
             owner over a separate channel, add the anchor to the policy under a higher version and import again",
        );
        say(
            judgement.decision.reason() == Some("work-limit-with-context"),
            "the verifier's work limit was reached together with the history of this store; the container alone may be below it",
        );
        say(
            !judgement.fork_with.is_empty(),
            "FORK: another accepted container names the same predecessor; both are kept, neither is chosen",
        );
        say(
            judgement.other_files_than_stored,
            "same manifest as the accepted container, but other signatures or time stamps; the stored copy was not changed",
        );
        say(
            judgement.previous_is_v1,
            "the predecessor is a weave-record/1 container; its content was not verified here",
        );
        say(
            self.recheck_recommended,
            "new identity events or revocations arrived: run weave2-verify with the policy to judge the other containers again",
        );
        j!({
            "format": RECORD_FORMAT,
            "decision": judgement.decision.as_str(),
            "reason": judgement.decision.reason(),
            "accepted": matches!(judgement.decision, Decision::Accept | Decision::Duplicate),
            "verdict": judgement.verdict,
            "manifest_digest": judgement.manifest_digest,
            "previous_manifest_digest": judgement.previous,
            "previous_is_v1": judgement.previous_is_v1,
            "fork_with": judgement.fork_with,
            "same_manifest_other_files": judgement.other_files_than_stored,
            "report": judgement.summary,
            "received_form": self.form.as_str(),
            "audit_seq": self.audit_seq,
            "stored_at": self.stored_at,
            "context_records_kept": judgement.context_kept.len(),
            "new_status_records": judgement.new_status_records,
            "recheck_recommended": self.recheck_recommended,
            "recovery": self.recovery.to_json(),
            "verifier_rev": HYPHAWEAVE_2_REV,
            "meaning": meaning,
        })
    }
}

/// One stored run, run again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunCheck {
    /// The run.
    pub run: String,
    /// Its verdict.
    pub verdict: String,
    /// Same bytes as the stored report; `None` if this verifier had none yet.
    pub identical: Option<bool>,
}

/// Result of [`Store::reproduce`] for one container.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reproduction {
    /// Its manifest digest.
    pub manifest_digest: String,
    /// The stored files are those that were received.
    pub original_unchanged: bool,
    /// Every stored run.
    pub runs: Vec<RunCheck>,
    /// Audit entry, if reports of a new verifier were stored.
    pub event_seq: Option<u64>,
}

impl Reproduction {
    /// True when nothing differs.
    #[must_use]
    pub fn reproduced(&self) -> bool {
        self.original_unchanged && self.runs.iter().all(|run| run.identical != Some(false))
    }

    /// Command output.
    #[must_use]
    pub fn to_json(&self) -> Value {
        j!({
            "manifest_digest": self.manifest_digest,
            "original_unchanged": self.original_unchanged,
            "runs": self.runs.iter().map(|run| j!({
                "run": run.run,
                "verdict": run.verdict,
                "identical_to_stored": run.identical,
                "newly_stored": run.identical.is_none(),
            })).collect::<Vec<_>>(),
            "event_audit_seq": self.event_seq,
        })
    }
}

/// Result of [`Store::judge_now`] for one container.
#[derive(Clone, Debug, PartialEq)]
pub struct CurrentJudgement {
    /// Its manifest digest.
    pub manifest_digest: String,
    /// The verdict under the given policy.
    pub verdict: String,
    /// The verdict of the last stored judgement before.
    pub verdict_before: String,
    /// The report says something else than the last stored one.
    pub changed: bool,
    /// What the report says.
    pub summary: Value,
}

/// Result of [`Store::judge_now`].
#[derive(Clone, Debug, PartialEq)]
pub struct JudgedNow {
    /// Each container.
    pub containers: Vec<CurrentJudgement>,
    /// Audit entry, if anything was stored.
    pub audit_seq: Option<u64>,
}

impl JudgedNow {
    /// True when every container is `valid`.
    #[must_use]
    pub fn all_valid(&self) -> bool {
        self.containers.iter().all(|entry| entry.verdict == "valid")
    }

    /// Command output.
    #[must_use]
    pub fn to_json(&self) -> Value {
        j!({
            "all_valid": self.all_valid(),
            "containers": self.containers.iter().map(|entry| j!({
                "manifest_digest": entry.manifest_digest,
                "verdict": entry.verdict,
                "verdict_before": entry.verdict_before,
                "changed": entry.changed,
                "report": entry.summary,
            })).collect::<Vec<_>>(),
            "audit_seq": self.audit_seq,
            "verifier_rev": HYPHAWEAVE_2_REV,
            "meaning": [MEANING],
        })
    }
}

/// The store.
#[derive(Debug)]
pub struct Store<P: WeavePort> {
    port: P,
}

fn original_name(form: Form) -> &'static str {
    match form {
        Form::Directory => "original",
        Form::Zip => "original.zip",
    }
}

/// The same container for the verifier of version 2.
fn second(input: hyphaweave_verify::ContainerInput) -> ContainerInput {
    match input {
        hyphaweave_verify::ContainerInput::Directory(path) => ContainerInput::Directory(path),
        hyphaweave_verify::ContainerInput::Zip(bytes) => ContainerInput::Zip(bytes),
        hyphaweave_verify::ContainerInput::Files(files) => ContainerInput::Files(files),
    }
}

fn list_bytes(context: &[ContextFile]) -> Result<Vec<u8>, StoreError> {
    to_bytes(&Value::from(
        context
            .iter()
            .map(|file| file.hex.as_str())
            .collect::<Vec<_>>(),
    ))
}

fn run_bytes(policy_sha256: &str, list_sha256: &str) -> Result<Vec<u8>, StoreError> {
    to_bytes(&j!({
        "format": RUN_FORMAT,
        "policy": policy_sha256,
        "context_list": list_sha256,
    }))
}

fn run_path(run: &str) -> String {
    format!("traceweave/runs/{run}.json")
}

fn report_path(run: &str) -> String {
    format!("traceweave/reports/{HYPHAWEAVE_2_REV}/{run}.json")
}

fn text(value: &Value, what: &str) -> Result<String, StoreError> {
    value
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| StoreError(format!("metadata lacks {what}")))
}

/// A report without the policy it was made with.
fn findings(report: &[u8]) -> Result<Value, ImportError> {
    let mut value = judge::report_json(report)?;
    if let Some(object) = value.as_object_mut() {
        object.remove("policy");
    }
    Ok(value)
}

impl<P: WeavePort> Store<P> {
    /// A store over `port`.
    pub fn new(port: P) -> Self {
        Self { port }
    }

    /// The port.
    pub fn port(&self) -> &P {
        &self.port
    }

    /// The port, mutably (tests).
    pub fn port_mut(&mut self) -> &mut P {
        &mut self.port
    }

    /// Finishes or undoes an interrupted transaction and removes temporaries.
    ///
    /// # Errors
    /// A storage or audit failure.
    pub fn recover(&mut self, audit: &mut dyn AuditSink) -> Result<Recovery, StoreError> {
        let recovery = journal::recover(&mut self.port, audit)?;
        if recovery.changed() || !self.port.exists(INDEX)? {
            self.rebuild_index()?;
        }
        Ok(recovery)
    }

    // --- reading ------------------------------------------------------------------------------

    fn read_json(&self, path: &str) -> Result<Value, StoreError> {
        journal::read_json(&self.port, path)?
            .ok_or_else(|| StoreError(format!("{path} is missing")))
    }

    /// Bytes stored under their SHA-256.
    fn read_addressed(&self, dir: &str, sha256: &str, limit: u64) -> Result<Vec<u8>, StoreError> {
        let path = format!("{dir}/{sha256}.json");
        let bytes = self
            .port
            .read(&path, limit)?
            .ok_or_else(|| StoreError(format!("{path} is missing")))?;
        if sha256_hex(&bytes) != sha256 {
            return Err(StoreError(format!("{path} was changed")));
        }
        Ok(bytes)
    }

    fn bundles(&self, top: &str) -> Result<Vec<(String, Value)>, StoreError> {
        let mut out = Vec::new();
        for name in self.port.list(top)? {
            if !name.starts_with('.') {
                let path = format!("{top}/{name}");
                let meta = self.read_json(&format!("{path}/{META}"))?;
                out.push((path, meta));
            }
        }
        Ok(out)
    }

    fn context_file(&self, hex: &str) -> Result<ContextFile, StoreError> {
        let path = format!("{CONTEXT_DIR}/{hex}.json");
        let bytes = self
            .port
            .read(&path, limits::MAX_RECORD_BYTES as u64)?
            .ok_or_else(|| {
                StoreError(format!(
                    "{path} is missing: it has to be given to the verifier"
                ))
            })?;
        if digest::file_digest(&bytes) != format!("sha384:{hex}") {
            return Err(StoreError(format!("{path} was changed")));
        }
        Ok(ContextFile {
            hex: hex.to_string(),
            bytes,
        })
    }

    /// Every record that the metadata of accepted and refused containers names, in name order.
    fn context(&self) -> Result<Vec<ContextFile>, StoreError> {
        let mut names = BTreeSet::new();
        for top in [ACCEPTED_DIR, REJECTED_DIR] {
            for (path, meta) in self.bundles(top)? {
                let kept = meta["context_kept"]
                    .as_array()
                    .ok_or_else(|| StoreError(format!("{path}: metadata lacks context_kept")))?;
                for name in kept {
                    names.insert(text(name, "a context name")?);
                }
            }
        }
        names.iter().map(|hex| self.context_file(hex)).collect()
    }

    fn accepted(&self) -> Result<Vec<StoredContainer>, StoreError> {
        self.bundles(ACCEPTED_DIR)?
            .iter()
            .map(|(_, meta)| {
                Ok(StoredContainer {
                    manifest_digest: text(&meta["manifest_digest"], "manifest_digest")?,
                    previous: meta["previous_manifest_digest"]
                        .as_str()
                        .map(str::to_string),
                    files_sha256: text(&meta["files_sha256"], "files_sha256")?,
                })
            })
            .collect()
    }

    fn numbered(&self, dir: &str) -> Result<BTreeMap<u64, Value>, StoreError> {
        let mut out = BTreeMap::new();
        for name in self.port.list(dir)? {
            let seq = name
                .strip_suffix(".json")
                .and_then(|seq| seq.parse().ok())
                .ok_or_else(|| StoreError(format!("{dir}/{name}: unexpected name")))?;
            out.insert(seq, self.read_json(&format!("{dir}/{name}"))?);
        }
        Ok(out)
    }

    fn last_policy(&self) -> Result<Option<LastPolicy>, StoreError> {
        let Some((seq, entry)) = self.numbered(POLICY_LOG_DIR)?.pop_last() else {
            return Ok(None);
        };
        let number = |name: &str| {
            entry[name]
                .as_i64()
                .ok_or_else(|| StoreError(format!("{POLICY_LOG_DIR}/{seq}.json lacks {name}")))
        };
        Ok(Some(LastPolicy {
            version: number("version")?,
            content_sha256: text(&entry["content_sha256"], "content_sha256")?,
            evaluation_ms: number("evaluation_ms")?,
        }))
    }

    /// The last stored judgement of an accepted container: a later one, or that of the import.
    fn last_judgement(&self, path: &str, meta: &Value) -> Result<Value, StoreError> {
        Ok(self
            .numbered(&format!("{path}/traceweave/events"))?
            .into_values()
            .rev()
            .find(|event| event["event"] == "judged")
            .map_or_else(
                || meta["judgement"].clone(),
                |event| event["judgement"].clone(),
            ))
    }

    fn input_of(&self, path: &str, meta: &Value) -> Result<ContainerInput, StoreError> {
        let form = meta["received"]["form"]
            .as_str()
            .and_then(Form::parse)
            .ok_or_else(|| StoreError(format!("{path}: metadata lacks the form")))?;
        self.port
            .container_input(&format!("{path}/{}", original_name(form)), form)
            .map(second)
    }

    fn selected(&self, only: Option<&str>) -> Result<Vec<(String, Value)>, ImportError> {
        if let Some(digest) = only {
            hex_of(digest)?;
        }
        let mut all = self.bundles(ACCEPTED_DIR)?;
        if let Some(digest) = only {
            all.retain(|(_, meta)| meta["manifest_digest"] == digest);
            if all.is_empty() {
                return Err(ImportError::Usage(format!(
                    "{digest}: no accepted container with this manifest digest"
                )));
            }
        }
        Ok(all)
    }

    // --- writing ------------------------------------------------------------------------------

    fn begin(&mut self, audit: &dyn AuditSink, at_ms: i64) -> Result<Txn, StoreError> {
        let op = format!("{at_ms}-{}", std::process::id());
        let staging = journal::begin(&mut self.port, &op)?;
        Ok(Txn {
            op,
            staging,
            seq: audit.next_seq(),
            moves: Vec::new(),
        })
    }

    fn put(&mut self, txn: &mut Txn, path: String, bytes: &[u8]) -> Result<(), StoreError> {
        let staged = format!("{}/file-{}", txn.staging, txn.moves.len());
        self.port.write_file(&staged, bytes)?;
        txn.moves.push((staged, path));
        Ok(())
    }

    /// Like [`Self::put`], for a file whose name follows from its content: an existing one has to
    /// be the same.
    fn put_once(&mut self, txn: &mut Txn, path: String, bytes: &[u8]) -> Result<(), StoreError> {
        if txn.moves.iter().any(|(_, to)| *to == path) {
            return Ok(());
        }
        match self.port.read(&path, REPORT_LIMIT)? {
            Some(stored) if stored == bytes => Ok(()),
            Some(_) => Err(StoreError(format!("{path} was changed"))),
            None => self.put(txn, path, bytes),
        }
    }

    /// Stages policy and context list of a run; returns its name and content.
    fn put_run_inputs(
        &mut self,
        txn: &mut Txn,
        policy: &AppliedPolicy,
        context: &[ContextFile],
    ) -> Result<(String, Vec<u8>), StoreError> {
        let list = list_bytes(context)?;
        let list_sha256 = sha256_hex(&list);
        self.put_once(
            txn,
            format!("{POLICIES_DIR}/{}.json", policy.sha256),
            &policy.bytes,
        )?;
        self.put_once(
            txn,
            format!("{CONTEXT_LISTS_DIR}/{list_sha256}.json"),
            &list,
        )?;
        let run = run_bytes(&policy.sha256, &list_sha256)?;
        Ok((sha256_hex(&run), run))
    }

    fn put_policy_log(
        &mut self,
        txn: &mut Txn,
        policy: &AppliedPolicy,
        admitted: Admitted,
        at_ms: i64,
        payload: &str,
    ) -> Result<(), StoreError> {
        self.put_once(
            txn,
            format!("{POLICIES_DIR}/{}.json", policy.sha256),
            &policy.bytes,
        )?;
        let entry = to_bytes(&j!({
            "format": "traceweave-weave2-policy-use/1",
            "version": policy.version,
            "content_sha256": policy.content_sha256,
            "evaluation_time": policy.evaluation_time,
            "evaluation_ms": policy.evaluation_ms,
            "earlier_time_accepted": admitted.earlier_time,
            "policy": policy.sha256,
            "at_ms": at_ms,
            "audit": audit_record(txn.seq, payload),
        }))?;
        let path = format!("{POLICY_LOG_DIR}/{}.json", txn.seq);
        self.put(txn, path, &entry)
    }

    fn commit(
        &mut self,
        audit: &mut dyn AuditSink,
        txn: &Txn,
        payload: &str,
    ) -> Result<(), StoreError> {
        fault::point("meta");
        journal::commit(
            &mut self.port,
            audit,
            &txn.op,
            &txn.staging,
            txn.seq,
            payload,
            &txn.moves,
        )?;
        self.rebuild_index()?;
        fault::point("index");
        journal::finish(&mut self.port, &txn.staging)
    }

    /// Before the commit point nothing is kept; after it, recovery finishes the transaction.
    fn settle<T>(
        &mut self,
        audit: &mut dyn AuditSink,
        result: Result<T, ImportError>,
    ) -> Result<T, ImportError> {
        if result.is_err() {
            let _ = self.recover(audit);
        }
        result
    }

    /// Takes delivery of one container under `policy`.
    ///
    /// # Errors
    /// [`ImportError::Usage`] and [`ImportError::Store`]; nothing of the container is stored then.
    pub fn import(
        &mut self,
        audit: &mut dyn AuditSink,
        received: Received,
        policy: &AppliedPolicy,
        accept_earlier_time: bool,
        at_ms: i64,
    ) -> Result<ImportOutcome, ImportError> {
        let recovery = self.recover(audit)?;
        let admitted = admit(policy, self.last_policy()?.as_ref(), accept_earlier_time)?;
        let context = self.context()?;
        let accepted = self.accepted()?;
        let mut txn = self.begin(audit, at_ms)?;
        let result = self.import_staged(
            audit, &mut txn, received, policy, admitted, &context, &accepted, at_ms,
        );
        let mut outcome = self.settle(audit, result)?;
        outcome.recovery = recovery;
        Ok(outcome)
    }

    #[allow(clippy::too_many_arguments)]
    fn import_staged(
        &mut self,
        audit: &mut dyn AuditSink,
        txn: &mut Txn,
        received: Received,
        policy: &AppliedPolicy,
        admitted: Admitted,
        context: &[ContextFile],
        accepted: &[StoredContainer],
        at_ms: i64,
    ) -> Result<ImportOutcome, ImportError> {
        let form = received.form();
        let bundle = format!("{}/bundle", txn.staging);
        let original = format!("{bundle}/{}", original_name(form));
        let input_sha256 = match &received {
            Received::Zip(bytes) => Some(sha256_hex(bytes)),
            Received::Directory(_) => None,
        };
        self.port.create_dir_all(&bundle)?;
        match &received {
            Received::Zip(bytes) => self.port.write_file(&original, bytes)?,
            Received::Directory(intake) => {
                self.port.create_dir_all(&original)?;
                for dir in &intake.dirs {
                    self.port.create_dir_all(&format!("{original}/{dir}"))?;
                }
                for (path, bytes) in &intake.files {
                    self.port.write_file(&format!("{original}/{path}"), bytes)?;
                }
            }
        }
        drop(received);
        self.port.sync_tree(&bundle)?;
        fault::point("staged");

        // Judged is exactly the staged copy.
        let input = second(self.port.container_input(&original, form)?);
        let judgement = judge::judge(&input, &policy.bytes, context, accepted)?;
        drop(input);

        let mut outcome = ImportOutcome {
            form,
            audit_seq: None,
            stored_at: None,
            recheck_recommended: judgement.new_status_records > 0 && !accepted.is_empty(),
            recovery: Recovery::default(),
            judgement,
        };
        let judgement = &outcome.judgement;
        if judgement.decision == Decision::Duplicate {
            if admitted.must_record() {
                self.port.remove_all(&bundle)?;
                let payload = self.policy_payload(policy, admitted, at_ms);
                self.put_policy_log(txn, policy, admitted, at_ms, &payload)?;
                self.commit(audit, txn, &payload)?;
                outcome.audit_seq = Some(txn.seq);
            } else {
                journal::finish(&mut self.port, &txn.staging)?;
            }
            return Ok(outcome);
        }
        let known: BTreeSet<&str> = context.iter().map(|file| file.hex.as_str()).collect();
        check_context_limits(
            context.iter().chain(
                judgement
                    .context_kept
                    .iter()
                    .filter(|file| !known.contains(file.hex.as_str())),
            ),
        )?;
        let taken = judgement.decision == Decision::Accept;
        let destination = if taken {
            let digest = judgement.manifest_digest.as_deref().unwrap_or_default();
            format!("{ACCEPTED_DIR}/{}", hex_of(digest)?)
        } else {
            self.port.remove_all(&original)?;
            format!("{REJECTED_DIR}/{}", txn.seq)
        };
        let (run, run_content) = self.put_run_inputs(txn, policy, context)?;
        let report_sha256 = sha256_hex(&judgement.report_bytes);
        let kept: Vec<&str> = judgement
            .context_kept
            .iter()
            .map(|file| file.hex.as_str())
            .collect();
        let payload = format!(
            "weave2-import:{}",
            j!({
                "format": AUDIT_FORMAT,
                "decision": judgement.decision.as_str(),
                "reason": judgement.decision.reason(),
                "verdict": judgement.verdict,
                "container_errors": judgement.summary["container_errors"],
                "record_errors": judgement.summary["record_errors"],
                "manifest_digest": judgement.manifest_digest,
                "files_sha256": judgement.files_sha256,
                "input_sha256": input_sha256,
                "report_sha256": report_sha256,
                "policy_sha256": policy.sha256,
                "policy_version": policy.version,
                "earlier_time_accepted": admitted.earlier_time,
                "run": run,
                "context_kept_sha256": sha256_hex(kept.join("\n").as_bytes()),
                "fork_with": judgement.fork_with,
                "verifier_rev": HYPHAWEAVE_2_REV,
                "at_ms": at_ms,
            })
        );
        let meta = j!({
            "format": "traceweave-weave2-import-meta/1",
            "record_format": RECORD_FORMAT,
            "decision": judgement.decision.as_str(),
            "reason": judgement.decision.reason(),
            "manifest_digest": judgement.manifest_digest,
            "previous_manifest_digest": judgement.previous,
            "previous_is_v1": judgement.previous_is_v1,
            "fork_with": judgement.fork_with,
            "files_sha256": judgement.files_sha256,
            "received": {
                "form": form.as_str(),
                "at_ms": at_ms,
                "zip_sha256": input_sha256,
            },
            "original": taken.then(|| original_name(form)),
            "judgement": judgement_json(&judgement.verdict, policy, &run, &report_sha256),
            "report": judgement.summary,
            "context_kept": kept,
            "verifier": {"repository": HYPHAWEAVE_REPOSITORY, "rev": HYPHAWEAVE_2_REV},
            "audit": audit_record(txn.seq, &payload),
        });
        self.port
            .write_file(&format!("{bundle}/{META}"), &to_bytes(&meta)?)?;
        self.port
            .write_file(&format!("{bundle}/{}", run_path(&run)), &run_content)?;
        self.port.write_file(
            &format!("{bundle}/{}", report_path(&run)),
            &judgement.report_bytes,
        )?;
        txn.moves.push((bundle, destination.clone()));
        for file in &judgement.context_kept {
            self.put_once(txn, format!("{CONTEXT_DIR}/{}.json", file.hex), &file.bytes)?;
        }
        self.put_policy_log(txn, policy, admitted, at_ms, &payload)?;
        self.commit(audit, txn, &payload)?;
        outcome.audit_seq = Some(txn.seq);
        outcome.stored_at = Some(destination);
        Ok(outcome)
    }

    fn policy_payload(&self, policy: &AppliedPolicy, admitted: Admitted, at_ms: i64) -> String {
        format!(
            "weave2-policy:{}",
            j!({
                "format": AUDIT_FORMAT,
                "policy_sha256": policy.sha256,
                "policy_version": policy.version,
                "earlier_time_accepted": admitted.earlier_time,
                "at_ms": at_ms,
            })
        )
    }

    /// Runs every stored run again with its stored inputs and compares the bytes. Needs no policy
    /// and is no judgement of today. If this verifier has no report of a run yet, it is added.
    ///
    /// # Errors
    /// [`ImportError::Usage`] for an unknown digest, [`ImportError::Store`] for a missing or
    /// changed input.
    pub fn reproduce(
        &mut self,
        audit: &mut dyn AuditSink,
        only: Option<&str>,
        at_ms: i64,
    ) -> Result<Vec<Reproduction>, ImportError> {
        self.recover(audit)?;
        let mut out = Vec::new();
        for (path, meta) in self.selected(only)? {
            let input = self.input_of(&path, &meta)?;
            let files_sha256 = judge::files_of(&input)?.as_ref().map(judge::files_sha256);
            let mut runs = Vec::new();
            let mut added = Vec::new();
            for name in self.port.list(&format!("{path}/traceweave/runs"))? {
                let run = name.trim_end_matches(".json");
                let inputs = self.read_addressed(&format!("{path}/traceweave/runs"), run, 4096)?;
                let inputs: Value = serde_json::from_slice(&inputs)
                    .map_err(|error| StoreError(format!("run {run}: {error}")))?;
                let policy = self.read_addressed(
                    POLICIES_DIR,
                    &text(&inputs["policy"], "a policy")?,
                    super::policy::MAX_POLICY_BYTES,
                )?;
                let list = self.read_addressed(
                    CONTEXT_LISTS_DIR,
                    &text(&inputs["context_list"], "a context list")?,
                    REPORT_LIMIT,
                )?;
                let list: Vec<String> = serde_json::from_slice(&list)
                    .map_err(|error| StoreError(format!("context list of {run}: {error}")))?;
                let context = list
                    .iter()
                    .map(|hex| self.context_file(hex))
                    .collect::<Result<Vec<_>, _>>()?;
                let report = judge::verify(&input, &policy, &context)?;
                let bytes = report.to_bytes();
                let target = format!("{path}/{}", report_path(run));
                let identical = self
                    .port
                    .read(&target, REPORT_LIMIT)?
                    .map(|stored| stored == bytes);
                if identical.is_none() {
                    added.push((target, bytes));
                }
                runs.push(RunCheck {
                    run: run.to_string(),
                    verdict: report.verdict().name().to_string(),
                    identical,
                });
            }
            let event_seq = if added.is_empty() {
                None
            } else {
                Some(self.add_reports(audit, &path, &meta, added, at_ms)?)
            };
            out.push(Reproduction {
                manifest_digest: text(&meta["manifest_digest"], "manifest_digest")?,
                original_unchanged: files_sha256.as_deref() == meta["files_sha256"].as_str(),
                runs,
                event_seq,
            });
        }
        Ok(out)
    }

    fn add_reports(
        &mut self,
        audit: &mut dyn AuditSink,
        path: &str,
        meta: &Value,
        reports: Vec<(String, Vec<u8>)>,
        at_ms: i64,
    ) -> Result<u64, ImportError> {
        let mut txn = self.begin(audit, at_ms)?;
        let result = (|| {
            let listed: Vec<Value> = reports
                .iter()
                .map(|(to, bytes)| j!({"path": to, "sha256": sha256_hex(bytes)}))
                .collect();
            let payload = format!(
                "weave2-report:{}",
                j!({
                    "format": AUDIT_FORMAT,
                    "manifest_digest": meta["manifest_digest"],
                    "reports": listed,
                    "verifier_rev": HYPHAWEAVE_2_REV,
                    "at_ms": at_ms,
                })
            );
            for (to, bytes) in reports {
                self.put(&mut txn, to, &bytes)?;
            }
            let event = to_bytes(&j!({
                "format": "traceweave-weave2-event/1",
                "event": "reports-of-new-verifier",
                "at_ms": at_ms,
                "reports": listed,
                "verifier_rev": HYPHAWEAVE_2_REV,
                "audit": audit_record(txn.seq, &payload),
            }))?;
            let to = format!("{path}/traceweave/events/{}.json", txn.seq);
            self.put(&mut txn, to, &event)?;
            self.commit(audit, &txn, &payload)?;
            Ok(txn.seq)
        })();
        self.settle(audit, result)
    }

    /// Judges accepted containers with this policy, this time and everything known now. Reports
    /// that say something new are added. Nothing is moved or deleted.
    ///
    /// # Errors
    /// [`ImportError::Usage`] for a refused policy or an unknown digest; [`ImportError::Store`].
    pub fn judge_now(
        &mut self,
        audit: &mut dyn AuditSink,
        only: Option<&str>,
        policy: &AppliedPolicy,
        accept_earlier_time: bool,
        at_ms: i64,
    ) -> Result<JudgedNow, ImportError> {
        self.recover(audit)?;
        let admitted = admit(policy, self.last_policy()?.as_ref(), accept_earlier_time)?;
        let context = self.context()?;
        let mut containers = Vec::new();
        let mut changed = Vec::new();
        for (path, meta) in self.selected(only)? {
            let input = self.input_of(&path, &meta)?;
            let judgement = judge::judge(&input, &policy.bytes, &context, &[])?;
            let last = self.last_judgement(&path, &meta)?;
            let rev = text(&last["verifier_rev"], "verifier_rev")?;
            let run = text(&last["run"], "run")?;
            let stored = format!("{path}/traceweave/reports/{rev}/{run}.json");
            let before = self
                .port
                .read(&stored, REPORT_LIMIT)?
                .filter(|bytes| last["report_sha256"] == sha256_hex(bytes))
                .ok_or_else(|| StoreError(format!("{stored} is missing or was changed")))?;
            let differs = findings(&before)? != findings(&judgement.report_bytes)?;
            containers.push(CurrentJudgement {
                manifest_digest: text(&meta["manifest_digest"], "manifest_digest")?,
                verdict: judgement.verdict.clone(),
                verdict_before: text(&last["verdict"], "verdict")?,
                changed: differs,
                summary: judgement.summary.clone(),
            });
            if differs {
                changed.push((path, meta["manifest_digest"].clone(), judgement));
            }
        }
        let audit_seq = if changed.is_empty() && !admitted.must_record() {
            None
        } else {
            let mut txn = self.begin(audit, at_ms)?;
            let result =
                self.store_judgements(audit, &mut txn, policy, admitted, &context, &changed, at_ms);
            Some(self.settle(audit, result)?)
        };
        Ok(JudgedNow {
            containers,
            audit_seq,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn store_judgements(
        &mut self,
        audit: &mut dyn AuditSink,
        txn: &mut Txn,
        policy: &AppliedPolicy,
        admitted: Admitted,
        context: &[ContextFile],
        changed: &[(String, Value, Judgement)],
        at_ms: i64,
    ) -> Result<u64, ImportError> {
        let payload = if changed.is_empty() {
            self.policy_payload(policy, admitted, at_ms)
        } else {
            let (run, run_content) = self.put_run_inputs(txn, policy, context)?;
            let payload = format!(
                "weave2-judged:{}",
                j!({
                    "format": AUDIT_FORMAT,
                    "run": run,
                    "policy_sha256": policy.sha256,
                    "policy_version": policy.version,
                    "earlier_time_accepted": admitted.earlier_time,
                    "containers": changed.iter().map(|(_, digest, judgement)| j!({
                        "manifest_digest": digest,
                        "verdict": judgement.verdict,
                        "report_sha256": sha256_hex(&judgement.report_bytes),
                    })).collect::<Vec<_>>(),
                    "verifier_rev": HYPHAWEAVE_2_REV,
                    "at_ms": at_ms,
                })
            );
            for (path, _, judgement) in changed {
                let report_sha256 = sha256_hex(&judgement.report_bytes);
                self.put_once(txn, format!("{path}/{}", run_path(&run)), &run_content)?;
                self.put_once(
                    txn,
                    format!("{path}/{}", report_path(&run)),
                    &judgement.report_bytes,
                )?;
                let event = to_bytes(&j!({
                    "format": "traceweave-weave2-event/1",
                    "event": "judged",
                    "at_ms": at_ms,
                    "judgement": judgement_json(&judgement.verdict, policy, &run, &report_sha256),
                    "audit": audit_record(txn.seq, &payload),
                }))?;
                let to = format!("{path}/traceweave/events/{}.json", txn.seq);
                self.put(txn, to, &event)?;
            }
            payload
        };
        self.put_policy_log(txn, policy, admitted, at_ms, &payload)?;
        self.commit(audit, txn, &payload)?;
        Ok(txn.seq)
    }

    /// Everything stored, from the metadata; `index.json` is a copy of it.
    ///
    /// # Errors
    /// A storage failure.
    pub fn list(&self) -> Result<Value, StoreError> {
        let mut audit_refs = Vec::new();
        let mut reference = |what: &Value, path: &str, audit: &Value| {
            audit_refs.push(j!({"what": what, "path": path, "audit": audit}));
        };
        let mut containers = Vec::new();
        for (path, meta) in self.bundles(ACCEPTED_DIR)? {
            reference(&j!("import"), &path, &meta["audit"]);
            let events = self.numbered(&format!("{path}/traceweave/events"))?;
            for event in events.values() {
                reference(&event["event"], &path, &event["audit"]);
            }
            containers.push(j!({
                "path": path,
                "manifest_digest": meta["manifest_digest"],
                "previous_manifest_digest": meta["previous_manifest_digest"],
                "previous_is_v1": meta["previous_is_v1"],
                "fork_with": meta["fork_with"],
                "origin": meta["report"]["origin"],
                "created_at": meta["report"]["created_at"],
                "received": meta["received"],
                "authentication": meta["report"]["authentication"],
                "actor_types": meta["report"]["actor_types"],
                "judgement_at_import": meta["judgement"],
                "last_stored_judgement": self.last_judgement(&path, &meta)?,
                "events": events.iter().map(|(seq, event)| j!({
                    "event": event["event"],
                    "at_ms": event["at_ms"],
                    "audit_seq": seq,
                })).collect::<Vec<_>>(),
                "audit_seq": meta["audit"]["seq"],
            }));
        }
        let mut rejected = Vec::new();
        for (path, meta) in self.bundles(REJECTED_DIR)? {
            reference(&j!("import"), &path, &meta["audit"]);
            rejected.push(j!({
                "path": path,
                "reason": meta["reason"],
                "manifest_digest": meta["manifest_digest"],
                "received": meta["received"],
                "judgement": meta["judgement"],
                "container_errors": meta["report"]["container_errors"],
                "record_errors": meta["report"]["record_errors"],
                "identities_without_anchor": meta["report"]["identities_without_anchor"],
                "context_records_kept": meta["context_kept"].as_array().map_or(0, Vec::len),
                "audit_seq": meta["audit"]["seq"],
            }));
        }
        let mut policies = Vec::new();
        for (seq, entry) in self.numbered(POLICY_LOG_DIR)? {
            reference(
                &j!("policy"),
                &format!("{POLICY_LOG_DIR}/{seq}.json"),
                &entry["audit"],
            );
            policies.push(j!({
                "version": entry["version"],
                "evaluation_time": entry["evaluation_time"],
                "earlier_time_accepted": entry["earlier_time_accepted"],
                "policy": entry["policy"],
                "audit_seq": seq,
            }));
        }
        for (seq, entry) in self.numbered(ABORTED_DIR)? {
            reference(
                &j!("aborted"),
                &format!("{ABORTED_DIR}/{seq}.json"),
                &entry["abort"],
            );
        }
        Ok(j!({
            "format": "traceweave-weave2-index/1",
            "record_format": RECORD_FORMAT,
            "verifier_rev": HYPHAWEAVE_2_REV,
            "containers": containers,
            "rejected": rejected,
            "policies": policies,
            "note": "verdicts are those of the time they name, not of today; weave2-verify with a policy judges again",
            "audit_refs": audit_refs,
        }))
    }

    /// Writes `index.json` again.
    ///
    /// # Errors
    /// A storage failure.
    pub fn rebuild_index(&mut self) -> Result<(), StoreError> {
        let bytes = to_bytes(&self.list()?)?;
        self.port.write_atomic(INDEX, &bytes)
    }
}

fn judgement_json(verdict: &str, policy: &AppliedPolicy, run: &str, report_sha256: &str) -> Value {
    j!({
        "verdict": verdict,
        "evaluation_time": policy.evaluation_time,
        "policy_version": policy.version,
        "run": run,
        "report_sha256": report_sha256,
        "verifier_rev": HYPHAWEAVE_2_REV,
    })
}
