// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! The import protocol over a [`WeavePort`].
//!
//! Layout under the storage root (Traceweave's own files never share a namespace with the
//! received bytes, which live only under `original/` or in `original.zip`):
//!
//! ```text
//! keyset/<sha256>.json                         local trust roots (raw declaration bytes)
//! trust-log/<seq>.json                         one record per weave-trust
//! containers/<hex>/original/...                accepted, directory form (received bytes)
//! containers/<hex>/original.zip                accepted, zip form (received bytes)
//! containers/<hex>/traceweave/meta.json        Traceweave metadata (written once)
//! containers/<hex>/traceweave/contexts/<c>.json   verification inputs of report <c>
//! containers/<hex>/traceweave/reports/<rev>/<c>.json   H1 §14.6 report bytes, append-only
//! containers/<hex>/traceweave/keyset/<sha256>.json     keyset snapshot used by the reports
//! containers/<hex>/traceweave/events/<seq>.json        later events (promotion, re-verify)
//! pending/<hex>/...                            held for trust, same shape
//! superseded/<seq>/...                         a held bundle replaced by the valid container
//!                                              accepted at audit <seq>; marker in
//!                                              traceweave/superseded.json
//! rejected/<seq>/traceweave/...                rejected: metadata and report, no original
//! aborted/<seq>.json                           a committed transaction that could not finish
//! index.json                                   derived listing, rebuilt from the above
//! .journal.json                                the one in-flight transaction
//! .txn-<op>.partial/                           its staging directory
//! ```
//!
//! Commit protocol (one transaction at a time; the host holds an exclusive lock):
//! 1. write `.journal.json` with phase `staging` (point `journal`);
//! 2. write the received bytes into `.txn-<op>.partial/` (point `staged`), verify that copy,
//!    decide, and write metadata and report next to it (point `meta`);
//! 3. make the staging tree durable and rewrite the journal with phase `committing`, the audit
//!    payload, its expected sequence number and the renames (point `commit-journal`);
//! 4. append the audit entry — **the commit point** (point `audit`);
//! 5. apply the renames (point `moved`), rebuild `index.json` (point `index`), then delete the
//!    journal and the staging directory.
//!
//! Recovery, run before every operation: a journal in phase `staging`, or in phase
//! `committing` whose audit entry is absent, is rolled back (staging deleted, nothing left);
//! a journal whose audit entry is present is rolled forward (renames are idempotent). Then
//! every `.`-prefixed `.partial` name at the root is removed. Either way the next run sees a
//! container fully taken (original, metadata, report and audit entry) or nothing.

use std::collections::BTreeMap;

use hyphaweave_verify::{b64, digest, json, limits, ContainerInput, Verdict, VerifyOptions};
use serde_json::{json as j, Value};

use crate::assess::{
    self, Assessment, Decision, EntryState, KeysetFile, RejectReason, StoreView, StoredEntry,
    VerifyContext,
};
use crate::fault;
use crate::intake::{Form, Received};
use crate::port::{StoreError, WeavePort};
use crate::{
    sha256_hex, ImportError, HYPHAWEAVE_REPOSITORY, HYPHAWEAVE_REV, RECORD_FORMAT,
    RECORD_FORMAT_STATUS, RECORD_FORMAT_WARNING,
};

/// The in-flight transaction journal.
pub const JOURNAL: &str = ".journal.json";
/// Derived listing.
pub const INDEX: &str = "index.json";
/// Local trust roots.
pub const KEYSET_DIR: &str = "keyset";
/// Trust records.
pub const TRUST_LOG_DIR: &str = "trust-log";
/// Accepted containers.
pub const ACCEPTED_DIR: &str = "containers";
/// Containers held for trust.
pub const PENDING_DIR: &str = "pending";
/// Rejection log.
pub const REJECTED_DIR: &str = "rejected";
/// Held bundles superseded by a valid container with the same manifest digest.
pub const SUPERSEDED_DIR: &str = "superseded";
/// Aborted transactions.
pub const ABORTED_DIR: &str = "aborted";
/// Metadata path inside a bundle.
pub const META: &str = "traceweave/meta.json";

const META_LIMIT: u64 = 16 * 1024 * 1024;
const REPORT_LIMIT: u64 = 256 * 1024 * 1024;

/// The host's append-only audit chain. Payloads are stored by the host only as hashes, so
/// Traceweave keeps every payload's original text in its own metadata.
pub trait AuditSink {
    /// The sequence number the next append will get.
    fn next_seq(&self) -> u64;
    /// SHA-256 of the payload at `seq`, if that entry exists.
    fn payload_hash(&self, seq: u64) -> Option<[u8; 32]>;
    /// Appends a payload and makes it durable; returns its sequence number.
    ///
    /// # Errors
    /// A host storage failure.
    fn append(&mut self, payload: &[u8]) -> Result<u64, StoreError>;
}

/// Test double for [`AuditSink`]: keeps the payloads in memory.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VecAudit {
    /// Payloads, sequence number = index + 1.
    pub payloads: Vec<Vec<u8>>,
}

impl AuditSink for VecAudit {
    fn next_seq(&self) -> u64 {
        self.payloads.len() as u64 + 1
    }

    fn payload_hash(&self, seq: u64) -> Option<[u8; 32]> {
        let index = usize::try_from(seq.checked_sub(1)?).ok()?;
        self.payloads
            .get(index)
            .map(|payload| digest::sha256(payload))
    }

    fn append(&mut self, payload: &[u8]) -> Result<u64, StoreError> {
        self.payloads.push(payload.to_vec());
        Ok(self.payloads.len() as u64)
    }
}

/// What recovery did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Recovery {
    /// Transactions rolled back (nothing left of them).
    pub rolled_back: u64,
    /// Transactions rolled forward (fully taken).
    pub rolled_forward: u64,
    /// Committed transactions that could not be finished; an abort entry was appended.
    pub aborted: u64,
    /// `.`-prefixed `.partial` residues removed.
    pub residues_removed: u64,
}

impl Recovery {
    fn changed(&self) -> bool {
        self.rolled_back + self.rolled_forward + self.aborted + self.residues_removed > 0
    }

    /// JSON form for command output.
    #[must_use]
    pub fn to_json(&self) -> Value {
        j!({
            "rolled_back": self.rolled_back,
            "rolled_forward": self.rolled_forward,
            "aborted": self.aborted,
            "residues_removed": self.residues_removed,
        })
    }
}

/// Result of [`Store::import`].
#[derive(Clone, Debug)]
pub struct ImportOutcome {
    /// Received form.
    pub form: Form,
    /// The decision step's result.
    pub assessment: Assessment,
    /// True when the received directory had a `readable/` entry that was not kept (F8).
    pub readable_present_not_stored: bool,
    /// Audit sequence number of this import (none for a duplicate).
    pub audit_seq: Option<u64>,
    /// Where the bundle was stored (none for a duplicate).
    pub stored_at: Option<String>,
    /// Recovery done before the import.
    pub recovery: Recovery,
    /// Where the held copy with the same manifest digest went, when this import superseded it.
    pub superseded_pending: Option<String>,
}

impl ImportOutcome {
    /// True when the container is now accepted (newly or already).
    #[must_use]
    pub fn accepted(&self) -> bool {
        matches!(
            self.assessment.decision,
            Decision::Accept | Decision::Duplicate(EntryState::Accepted)
        )
    }

    /// Command output: what was decided and what was checked, in the verifier's own terms.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let assessment = &self.assessment;
        let mut value = describe(assessment);
        value["accepted"] = Value::Bool(self.accepted());
        value["decision"] = Value::from(assessment.decision.as_str());
        value["reason"] = match assessment.decision {
            Decision::Reject(reason) => Value::from(reason.as_str()),
            Decision::Duplicate(EntryState::Pending) => Value::from(
                "already held for trust; after weave-trust run weave-verify --promote true, or import it again",
            ),
            _ => Value::Null,
        };
        // Without a local trust root H1 cannot tell an undeclared signing key from a root
        // declaration that only the keyset supplies: both are `E_KEY_UNKNOWN`, and both are
        // rejected (K1 ①). Rejection is not sticky, so say how the genuine case gets in.
        value["hint"] = match assessment.decision {
            Decision::Reject(RejectReason::UnverifiableBeyondTrust)
                if assessment
                    .summary
                    .error_codes
                    .iter()
                    .any(|code| code == hyphaweave_verify::error_codes::e::KEY_UNKNOWN) =>
            {
                Value::from(
                    "if this is because the trust root has not been imported yet, run weave-trust first and then import again",
                )
            }
            _ => Value::Null,
        };
        value["received_form"] = Value::from(self.form.as_str());
        value["readable_present_not_stored"] = Value::Bool(self.readable_present_not_stored);
        value["audit_seq"] = self.audit_seq.map_or(Value::Null, Value::from);
        value["stored_at"] = self.stored_at.clone().map_or(Value::Null, Value::from);
        value["recovery"] = self.recovery.to_json();
        value["superseded_pending"] = self
            .superseded_pending
            .clone()
            .map_or(Value::Null, Value::from);
        value
    }
}

/// Shared description of an assessment (verdict, counts, chain, wording).
#[must_use]
pub fn describe(assessment: &Assessment) -> Value {
    let summary = &assessment.summary;
    let chain = &assessment.chain;
    let chain_status = if chain.predecessor.is_none() {
        if chain.new_chain_head {
            "new-chain-head-for-known-origin"
        } else {
            "chain-head"
        }
    } else if !chain.fork_with.is_empty() {
        "fork"
    } else if chain.predecessor_linked {
        "linked-to-stored-predecessor"
    } else {
        "predecessor-not-linked"
    };
    let mut meaning = vec![Value::from(
        "valid means: every digest and signature matched under version 1 rules; a key that nobody declared can pass them, and it does not mean the content is true",
    )];
    if !summary.unregistered_kinds.is_empty() {
        meaning.push(Value::from(
            "unregistered kinds: kind not registered in weave-record/1, body not validated (N_KIND_UNKNOWN_OPAQUE); integrity and authorisation were checked",
        ));
    }
    if chain.new_chain_head {
        meaning.push(Value::from(
            "NEW CHAIN HEAD for an origin this node already holds: a second export tier, a deliberate new chain, or a silent restart; one container cannot tell them apart",
        ));
    }
    if !chain.fork_with.is_empty() {
        meaning.push(Value::from(
            "FORK: another accepted container names the same predecessor; both are kept, neither is chosen",
        ));
    }
    meaning.push(Value::from(
        "the manifest chain does not detect rollback or truncation",
    ));
    j!({
        "format": RECORD_FORMAT,
        "format_status": RECORD_FORMAT_STATUS,
        "verdict": summary.verdict,
        "manifest_digest": assessment.manifest_digest(),
        "previous_manifest_digest": chain.predecessor,
        "chain": {
            "status": chain_status,
            "predecessor_linked": chain.predecessor_linked,
            "origin_known": chain.origin_known,
            "new_chain_head": chain.new_chain_head,
            "fork_with": chain.fork_with,
        },
        "origin": assessment.facts.as_ref().map(|facts| j!({
            "project": facts.origin_project,
            "instance": facts.origin_instance,
        })),
        "created_at": assessment.facts.as_ref().map(|facts| facts.created_at.clone()),
        "counts": summary.counts,
        "records_by_kind": summary.records_by_kind,
        "unregistered_kinds": summary.unregistered_kinds,
        "record_errors": summary.record_errors,
        "record_notices": summary.record_notices,
        "container_errors": summary.container_errors,
        "container_notices": summary.container_notices,
        "limitations": summary.limitations,
        "input": {
            "sha256": assessment.report.input.sha256,
            "size": assessment.report.input.size,
        },
        "context_id": assessment.context.id(),
        "keyset": assessment.context.keyset,
        "h1_rev": HYPHAWEAVE_REV,
        "meaning": meaning,
    })
}

/// Result of [`Store::trust`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrustOutcome {
    /// Declared key id.
    pub key_id: String,
    /// `human` or `organization`.
    pub key_type: String,
    /// SHA-256 hex of the 32 raw public-key bytes (compare out of band).
    pub public_key_sha256: String,
    /// SHA-256 hex of the declaration bytes.
    pub declaration_sha256: String,
    /// Storage path.
    pub stored_as: String,
    /// True when the same bytes were already trusted (nothing written).
    pub already_present: bool,
    /// Audit sequence number, when written.
    pub audit_seq: Option<u64>,
}

/// One re-verified report of a stored container.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextCheck {
    /// Context id.
    pub context_id: String,
    /// Report path in the bundle for the current H1 rev.
    pub report_path: String,
    /// Verdict now.
    pub verdict: String,
    /// `Some(true)` when a report for this rev was stored and is byte-identical; `Some(false)`
    /// when it differs (never overwritten); `None` when none was stored for this rev.
    pub identical: Option<bool>,
    /// True when a new report (new H1 rev) was stored by this run.
    pub newly_stored: bool,
}

/// Result of re-verifying one stored container.
#[derive(Clone, Debug)]
pub struct ReverifyOutcome {
    /// Manifest digest.
    pub manifest_digest: String,
    /// State before this run.
    pub state: EntryState,
    /// Re-verification of each recorded context.
    pub checks: Vec<ContextCheck>,
    /// For a held container: assessment under the current local keyset.
    pub current: Option<Assessment>,
    /// For a promoted container: the promotion's audit sequence number.
    pub promoted_seq: Option<u64>,
    /// Audit sequence number of a new-report event, if any.
    pub event_seq: Option<u64>,
}

impl ReverifyOutcome {
    /// Command output.
    #[must_use]
    pub fn to_json(&self) -> Value {
        j!({
            "manifest_digest": self.manifest_digest,
            "format": RECORD_FORMAT,
            "format_status": RECORD_FORMAT_STATUS,
            "state": self.state.as_str(),
            "checks": self.checks.iter().map(|check| j!({
                "context_id": check.context_id,
                "report_path": check.report_path,
                "verdict": check.verdict,
                "identical_to_stored": check.identical,
                "newly_stored": check.newly_stored,
            })).collect::<Vec<_>>(),
            "current_trust": self.current.as_ref().map(|assessment| {
                let mut value = describe(assessment);
                value["decision"] = Value::from(assessment.decision.as_str());
                value
            }),
            "promoted": self.promoted_seq.is_some(),
            "promoted_audit_seq": self.promoted_seq,
            "event_audit_seq": self.event_seq,
        })
    }

    /// True when every stored report for the current rev was reproduced byte for byte.
    #[must_use]
    pub fn reproduced(&self) -> bool {
        self.checks
            .iter()
            .all(|check| check.identical != Some(false))
    }
}

/// The import store.
#[derive(Debug)]
pub struct Store<P: WeavePort> {
    port: P,
}

fn hex_of(manifest_digest: &str) -> Result<&str, ImportError> {
    manifest_digest
        .strip_prefix("sha256:")
        .filter(|hex| hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| {
            ImportError::Usage(format!("not a sha256 manifest digest: {manifest_digest}"))
        })
}

fn bundle_dir(state: EntryState, hex: &str) -> String {
    match state {
        EntryState::Accepted => format!("{ACCEPTED_DIR}/{hex}"),
        EntryState::Pending => format!("{PENDING_DIR}/{hex}"),
    }
}

fn original_name(form: Form) -> &'static str {
    match form {
        Form::Directory => "original",
        Form::Zip => "original.zip",
    }
}

fn report_path(context_id: &str) -> String {
    format!("traceweave/reports/{HYPHAWEAVE_REV}/{context_id}.json")
}

fn to_bytes(value: &Value) -> Result<Vec<u8>, StoreError> {
    let mut bytes =
        serde_json::to_vec_pretty(value).map_err(|error| StoreError(format!("encode: {error}")))?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn audit_record(seq: u64, payload: &str) -> Value {
    j!({
        "seq": seq,
        "payload": payload,
        "payload_sha256": sha256_hex(payload.as_bytes()),
    })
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

    fn read_json(&self, path: &str) -> Result<Option<Value>, StoreError> {
        match self.port.read(path, META_LIMIT)? {
            Some(bytes) => serde_json::from_slice(&bytes)
                .map(Some)
                .map_err(|error| StoreError(format!("{path}: {error}"))),
            None => Ok(None),
        }
    }

    fn write_journal(&mut self, value: &Value) -> Result<(), StoreError> {
        let bytes = to_bytes(value)?;
        self.port.write_atomic(JOURNAL, &bytes)
    }

    /// Starts a transaction: journal first, then the staging directory.
    fn begin(&mut self, op: &str) -> Result<String, StoreError> {
        let staging = format!(".txn-{op}.partial");
        self.write_journal(&j!({
            "format": "traceweave-weave-journal/1",
            "op": op,
            "phase": "staging",
            "staging": staging,
        }))?;
        fault::point("journal");
        self.port.create_dir_all(&staging)?;
        Ok(staging)
    }

    fn abort(&mut self, staging: &str) -> Result<(), StoreError> {
        self.port.remove_all(staging)?;
        self.port.remove_all(JOURNAL)
    }

    fn commit(
        &mut self,
        audit: &mut dyn AuditSink,
        op: &str,
        staging: &str,
        seq: u64,
        payload: &str,
        moves: &[(String, String)],
    ) -> Result<(), StoreError> {
        if audit.next_seq() != seq {
            return Err(StoreError(format!(
                "audit chain moved during the import (expected seq {seq}, next is {})",
                audit.next_seq()
            )));
        }
        self.port.sync_tree(staging)?;
        self.write_journal(&j!({
            "format": "traceweave-weave-journal/1",
            "op": op,
            "phase": "committing",
            "staging": staging,
            "audit_seq": seq,
            "audit_payload": payload,
            "moves": moves.iter().map(|(from, to)| j!([from, to])).collect::<Vec<_>>(),
        }))?;
        fault::point("commit-journal");
        let appended = audit.append(payload.as_bytes())?;
        if appended != seq {
            return Err(StoreError(format!(
                "audit append returned seq {appended}, expected {seq}"
            )));
        }
        fault::point("audit");
        self.apply_moves(moves)?;
        fault::point("moved");
        self.rebuild_index()?;
        fault::point("index");
        self.port.remove_all(JOURNAL)?;
        self.port.remove_all(staging)
    }

    fn apply_moves(&mut self, moves: &[(String, String)]) -> Result<(), StoreError> {
        for (from, to) in moves {
            match (self.port.exists(from)?, self.port.exists(to)?) {
                (true, false) => self.port.rename(from, to)?,
                (false, true) => {}
                (true, true) => {
                    return Err(StoreError(format!(
                        "cannot move {from}: {to} already exists"
                    )))
                }
                (false, false) => {
                    return Err(StoreError(format!(
                        "cannot move {from} to {to}: source missing"
                    )))
                }
            }
        }
        Ok(())
    }

    /// Finishes or undoes an interrupted transaction and removes temporaries.
    ///
    /// # Errors
    /// A storage or audit failure.
    pub fn recover(&mut self, audit: &mut dyn AuditSink) -> Result<Recovery, StoreError> {
        let mut recovery = Recovery::default();
        if let Some(journal) = self.read_json(JOURNAL)? {
            let staging = journal["staging"]
                .as_str()
                .filter(|name| name.starts_with(".txn-") && name.ends_with(".partial"))
                .ok_or_else(|| StoreError("journal: bad staging name".to_string()))?
                .to_string();
            match journal["phase"].as_str() {
                Some("committing") => {
                    let seq = journal["audit_seq"]
                        .as_u64()
                        .ok_or_else(|| StoreError("journal: no audit_seq".to_string()))?;
                    let payload = journal["audit_payload"]
                        .as_str()
                        .ok_or_else(|| StoreError("journal: no audit_payload".to_string()))?
                        .to_string();
                    let moves: Vec<(String, String)> = journal["moves"]
                        .as_array()
                        .ok_or_else(|| StoreError("journal: no moves".to_string()))?
                        .iter()
                        .map(|pair| {
                            Some((pair[0].as_str()?.to_string(), pair[1].as_str()?.to_string()))
                        })
                        .collect::<Option<_>>()
                        .ok_or_else(|| StoreError("journal: bad moves".to_string()))?;
                    let expected = digest::sha256(payload.as_bytes());
                    if audit.payload_hash(seq) == Some(expected) {
                        if self.apply_moves(&moves).is_ok() {
                            recovery.rolled_forward += 1;
                        } else {
                            let record = format!("{ABORTED_DIR}/{seq}.json");
                            if !self.port.exists(&record)? {
                                let abort_payload = format!(
                                    "weave-txn-aborted:{}",
                                    j!({"op": journal["op"], "committed_seq": seq})
                                );
                                let abort_seq = audit.append(abort_payload.as_bytes())?;
                                let bytes = to_bytes(&j!({
                                    "format": "traceweave-weave-aborted/1",
                                    "committed": audit_record(seq, &payload),
                                    "abort": audit_record(abort_seq, &abort_payload),
                                }))?;
                                self.port.create_dir_all(ABORTED_DIR)?;
                                self.port.write_atomic(&record, &bytes)?;
                            }
                            recovery.aborted += 1;
                        }
                    } else {
                        recovery.rolled_back += 1;
                    }
                }
                _ => recovery.rolled_back += 1,
            }
            self.port.remove_all(&staging)?;
            self.port.remove_all(JOURNAL)?;
        }
        for name in self.port.list("")? {
            if name.starts_with('.') && name.ends_with(".partial") {
                self.port.remove_all(&name)?;
                recovery.residues_removed += 1;
            }
        }
        if recovery.changed() || !self.port.exists(INDEX)? {
            self.rebuild_index()?;
        }
        Ok(recovery)
    }

    /// The local keyset, in file-name order.
    ///
    /// # Errors
    /// A storage failure.
    pub fn keyset(&self) -> Result<Vec<KeysetFile>, StoreError> {
        self.keyset_at(KEYSET_DIR)
    }

    fn keyset_at(&self, dir: &str) -> Result<Vec<KeysetFile>, StoreError> {
        let mut files = Vec::new();
        for name in self.port.list(dir)? {
            if !name.ends_with(".json") {
                continue;
            }
            let bytes = self
                .port
                .read(&format!("{dir}/{name}"), limits::MAX_RECORD_BYTES as u64)?
                .ok_or_else(|| StoreError(format!("{dir}/{name}: vanished")))?;
            files.push(KeysetFile { name, bytes });
        }
        Ok(files)
    }

    fn metas(&self, top: &str) -> Result<Vec<(String, Value)>, StoreError> {
        let mut out = Vec::new();
        for name in self.port.list(top)? {
            if name.starts_with('.') {
                continue;
            }
            let path = format!("{top}/{name}");
            if let Some(meta) = self.read_json(&format!("{path}/{META}"))? {
                out.push((path, meta));
            }
        }
        Ok(out)
    }

    fn entry_of(state: EntryState, meta: &Value) -> Option<StoredEntry> {
        Some(StoredEntry {
            manifest_digest: meta["manifest_digest"].as_str()?.to_string(),
            state,
            origin_project: meta["origin"]["project"].as_str()?.to_string(),
            origin_instance: meta["origin"]["instance"].as_str()?.to_string(),
            previous_manifest_digest: meta["previous_manifest_digest"]
                .as_str()
                .map(str::to_string),
        })
    }

    /// Imports one received container.
    ///
    /// # Errors
    /// [`ImportError::Usage`] (nothing stored) or [`ImportError::Store`].
    pub fn import(
        &mut self,
        audit: &mut dyn AuditSink,
        received: Received,
        at_ms: i64,
    ) -> Result<ImportOutcome, ImportError> {
        let recovery = self.recover(audit)?;
        let keyset = self.keyset()?;
        let op = format!("{at_ms}-{}", std::process::id());
        let staging = self.begin(&op)?;
        match self.import_staged(audit, &op, &staging, received, &keyset, at_ms) {
            Ok(mut outcome) => {
                outcome.recovery = recovery;
                Ok(outcome)
            }
            Err(error) => {
                // Before the commit point nothing is kept; after it, recovery finishes the
                // transaction (the journal decides which).
                let _ = self.recover(audit);
                Err(error)
            }
        }
    }

    fn import_staged(
        &mut self,
        audit: &mut dyn AuditSink,
        op: &str,
        staging: &str,
        received: Received,
        keyset: &[KeysetFile],
        at_ms: i64,
    ) -> Result<ImportOutcome, ImportError> {
        let form = received.form();
        let bundle = format!("{staging}/bundle");
        let original = format!("{bundle}/{}", original_name(form));
        let mut readable_present_not_stored = false;
        let mut original_files: Vec<Value> = Vec::new();
        self.port.create_dir_all(&bundle)?;
        match &received {
            Received::Zip(bytes) => {
                self.port.write_file(&original, bytes)?;
                original_files.push(j!({
                    "path": original_name(form),
                    "sha256": sha256_hex(bytes),
                    "size": bytes.len(),
                }));
            }
            Received::Directory(intake) => {
                readable_present_not_stored = intake.readable_present;
                self.port.create_dir_all(&original)?;
                for dir in &intake.dirs {
                    self.port.create_dir_all(&format!("{original}/{dir}"))?;
                }
                for (path, bytes) in &intake.files {
                    self.port.write_file(&format!("{original}/{path}"), bytes)?;
                    original_files.push(j!({
                        "path": format!("original/{path}"),
                        "sha256": sha256_hex(bytes),
                        "size": bytes.len(),
                    }));
                }
            }
        }
        drop(received);
        self.port.sync_tree(&bundle)?;
        fault::point("staged");

        // Verify exactly the staged copy.
        let input = self.port.container_input(&original, form)?;
        let assessment = assess::assess(&input, keyset, &*self, None)?;
        drop(input);

        let destination_state = match assessment.decision {
            Decision::Duplicate(_) => {
                self.abort(staging)?;
                return Ok(ImportOutcome {
                    form,
                    assessment,
                    readable_present_not_stored,
                    audit_seq: None,
                    stored_at: None,
                    recovery: Recovery::default(),
                    superseded_pending: None,
                });
            }
            Decision::Accept => Some(EntryState::Accepted),
            Decision::HoldForTrust => Some(EntryState::Pending),
            Decision::Reject(_) => None,
        };
        let seq = audit.next_seq();
        let destination = match destination_state {
            Some(state) => {
                let digest = assessment.manifest_digest().ok_or_else(|| {
                    ImportError::Store("no manifest digest for a stored container".to_string())
                })?;
                bundle_dir(state, hex_of(digest)?)
            }
            None => format!("{REJECTED_DIR}/{seq}"),
        };
        // K1 ②: the held copy with this manifest digest is moved out of `pending/` in the same
        // transaction, with a marker naming the container that superseded it.
        let superseded = if assessment.supersedes_pending {
            let digest = assessment.manifest_digest().ok_or_else(|| {
                ImportError::Store("no manifest digest for a superseding container".to_string())
            })?;
            let held = bundle_dir(EntryState::Pending, hex_of(digest)?);
            let held_meta = self
                .read_json(&format!("{held}/{META}"))?
                .ok_or_else(|| ImportError::Store(format!("{held}: held bundle without meta")))?;
            Some((held, format!("{SUPERSEDED_DIR}/{seq}"), held_meta))
        } else {
            None
        };
        let superseded_pending = superseded.as_ref().map(|(_, to, _)| to.clone());
        if destination_state.is_none() {
            // F5 甲: the original of a rejected container is not kept.
            self.port.remove_all(&original)?;
            original_files.clear();
        }
        let payload = format!(
            "weave-import:{}",
            j!({
                "format": "traceweave-weave-audit/1",
                "decision": assessment.decision.as_str(),
                "reason": match assessment.decision {
                    Decision::Reject(reason) => Value::from(reason.as_str()),
                    _ => Value::Null,
                },
                "verdict": assessment.summary.verdict,
                "error_codes": assessment.summary.error_codes,
                "report_sha256": sha256_hex(&assessment.report_bytes),
                "manifest_digest": assessment.manifest_digest(),
                "input_sha256": assessment.report.input.sha256,
                "received_form": form.as_str(),
                "context_id": assessment.context.id(),
                "new_chain_head": assessment.chain.new_chain_head,
                "fork_with": assessment.chain.fork_with,
                "superseded_pending": superseded.as_ref().map(|(from, to, held_meta)| j!({
                    "from": from,
                    "to": to,
                    "held_audit_seq": held_meta["audit"]["seq"],
                })),
                "h1_rev": HYPHAWEAVE_REV,
                "at_ms": at_ms,
            })
        );
        let context_id = assessment.context.id();
        let report_rel = report_path(&context_id);
        let facts = assessment.facts.as_ref();
        let meta = j!({
            "format": "traceweave-weave-import-meta/1",
            "decision": assessment.decision.as_str(),
            "reason": match assessment.decision {
                Decision::Reject(reason) => Value::from(reason.as_str()),
                _ => Value::Null,
            },
            "manifest_digest": assessment.manifest_digest(),
            "manifest_verified": assessment.report.verdict == Verdict::Valid && facts.is_some(),
            "origin": facts.map(|facts| j!({
                "project": facts.origin_project,
                "instance": facts.origin_instance,
            })),
            "created_at": facts.map(|facts| facts.created_at.clone()),
            "level": facts.map(|facts| facts.level.clone()),
            "previous_manifest_digest": assessment.chain.predecessor,
            "received": {
                "form": form.as_str(),
                "at_ms": at_ms,
                "input": {
                    "sha256": assessment.report.input.sha256,
                    "size": assessment.report.input.size,
                },
                "readable_present_not_stored": readable_present_not_stored,
            },
            "original": if destination_state.is_some() {
                j!({"path": original_name(form), "files": original_files})
            } else {
                Value::Null
            },
            "verdict": assessment.summary.verdict,
            "counts": assessment.summary.counts,
            "records_by_kind": assessment.summary.records_by_kind,
            "unregistered_kinds": assessment.summary.unregistered_kinds,
            "record_errors": assessment.summary.record_errors,
            "record_notices": assessment.summary.record_notices,
            "container_errors": assessment.summary.container_errors,
            "container_notices": assessment.summary.container_notices,
            "error_codes": assessment.summary.error_codes,
            "limitations": assessment.summary.limitations,
            "context_id": context_id,
            "context": assessment.context.to_json(),
            "report": {
                "path": report_rel,
                "sha256": sha256_hex(&assessment.report_bytes),
            },
            "verifier": {
                "hyphaweave_rev": HYPHAWEAVE_REV,
                "repository": HYPHAWEAVE_REPOSITORY,
                "name": assessment.report.verifier.name,
                "version": assessment.report.verifier.version,
            },
            "chain": {
                "predecessor_linked": assessment.chain.predecessor_linked,
                "origin_known": assessment.chain.origin_known,
                "new_chain_head": assessment.chain.new_chain_head,
                "fork_with": assessment.chain.fork_with,
            },
            "superseded_pending": superseded.as_ref().map(|(from, to, held_meta)| j!({
                "from": from,
                "to": to,
                "held_audit_seq": held_meta["audit"]["seq"],
            })),
            "audit": audit_record(seq, &payload),
        });
        self.port
            .write_file(&format!("{bundle}/{META}"), &to_bytes(&meta)?)?;
        self.port.write_file(
            &format!("{bundle}/traceweave/contexts/{context_id}.json"),
            &to_bytes(&assessment.context.to_json())?,
        )?;
        self.port
            .write_file(&format!("{bundle}/{report_rel}"), &assessment.report_bytes)?;
        if destination_state.is_some() {
            for file in keyset {
                self.port.write_file(
                    &format!("{bundle}/traceweave/keyset/{}", file.name),
                    &file.bytes,
                )?;
            }
        }
        let mut moves = vec![(bundle.clone(), destination.clone())];
        if let Some((from, to, _)) = &superseded {
            let marker = format!("{staging}/superseded.json");
            self.port.write_file(
                &marker,
                &to_bytes(&j!({
                    "format": "traceweave-weave-superseded/1",
                    "manifest_digest": assessment.manifest_digest(),
                    "held_at": from,
                    "superseded_by": destination,
                    "at_ms": at_ms,
                    "audit": audit_record(seq, &payload),
                }))?,
            )?;
            moves.push((from.clone(), to.clone()));
            moves.push((marker, format!("{to}/traceweave/superseded.json")));
        }
        fault::point("meta");
        self.commit(audit, op, staging, seq, &payload, &moves)?;
        Ok(ImportOutcome {
            form,
            assessment,
            readable_present_not_stored,
            audit_seq: Some(seq),
            stored_at: Some(destination),
            recovery: Recovery::default(),
            superseded_pending,
        })
    }

    /// Adds a `human` or `organization` `weave.key.declared` record to the local keyset (F4):
    /// the explicit, device-local trust decision. The declaration must be accepted by H1 as a
    /// keyset entry and verify as a record.
    ///
    /// # Errors
    /// [`ImportError::Usage`] for a declaration that would establish no trust or that the
    /// verifier would refuse in the keyset.
    pub fn trust(
        &mut self,
        audit: &mut dyn AuditSink,
        declaration: Vec<u8>,
        at_ms: i64,
    ) -> Result<TrustOutcome, ImportError> {
        self.recover(audit)?;
        let usage = |message: &str| ImportError::Usage(message.to_string());
        let object = json::parse_canonical_object(&declaration, limits::MAX_RECORD_BYTES)
            .map_err(|code| ImportError::Usage(format!("not a canonical record ({code})")))?;
        if object.get_str("kind") != Some("weave.key.declared") {
            return Err(usage("not a weave.key.declared record"));
        }
        let body = object
            .get_object("body")
            .ok_or_else(|| usage("declaration has no body"))?;
        let key_type = body.get_str("key_type").unwrap_or_default().to_string();
        if key_type != "human" && key_type != "organization" {
            return Err(ImportError::Usage(format!(
                "key_type {key_type:?}: only human or organization declarations are trust roots"
            )));
        }
        let public_key = body
            .get_str("public_key")
            .and_then(|text| b64::decode_exact(text, 32).ok())
            .ok_or_else(|| usage("body.public_key is not a 32-byte base64url key"))?;
        let key_id = digest::derive_key_id(&public_key);
        let file = KeysetFile::content_addressed(declaration);
        let declaration_sha256 = sha256_hex(&file.bytes);
        let stored_as = format!("{KEYSET_DIR}/{}", file.name);
        let mut outcome = TrustOutcome {
            key_id: key_id.clone(),
            key_type: key_type.clone(),
            public_key_sha256: sha256_hex(&public_key),
            declaration_sha256: declaration_sha256.clone(),
            stored_as: stored_as.clone(),
            already_present: false,
            audit_seq: None,
        };
        if self.port.exists(&stored_as)? {
            outcome.already_present = true;
            return Ok(outcome);
        }
        let mut keyset = self.keyset()?;
        keyset.push(file.clone());
        keyset.sort_by(|left, right| left.name.cmp(&right.name));
        let mut options = VerifyOptions::new();
        options.keyset = keyset.into_iter().map(|file| file.bytes).collect();
        let report = hyphaweave_verify::verify_record(&file.bytes, &options).map_err(|error| {
            ImportError::Usage(format!("the verifier refuses this keyset: {error}"))
        })?;
        if report.verdict != Verdict::Valid {
            let errors: Vec<&str> = report
                .records
                .iter()
                .flat_map(|record| record.errors.iter().copied())
                .collect();
            return Err(ImportError::Usage(format!(
                "declaration does not verify ({} {errors:?}); it would establish no trust",
                report.verdict.as_str()
            )));
        }
        let op = format!("{at_ms}-{}", std::process::id());
        let staging = self.begin(&op)?;
        let result = (|| -> Result<u64, ImportError> {
            let seq = audit.next_seq();
            let payload = format!(
                "weave-trusted:{}",
                j!({
                    "format": "traceweave-weave-audit/1",
                    "key_id": key_id,
                    "key_type": key_type,
                    "declaration_sha256": declaration_sha256,
                    "h1_rev": HYPHAWEAVE_REV,
                    "at_ms": at_ms,
                })
            );
            self.port
                .write_file(&format!("{staging}/declaration.json"), &file.bytes)?;
            self.port.write_file(
                &format!("{staging}/record.json"),
                &to_bytes(&j!({
                    "format": "traceweave-weave-trust/1",
                    "key_id": key_id,
                    "key_type": key_type,
                    "declaration": stored_as,
                    "declaration_sha256": declaration_sha256,
                    "at_ms": at_ms,
                    "audit": audit_record(seq, &payload),
                }))?,
            )?;
            self.commit(
                audit,
                &op,
                &staging,
                seq,
                &payload,
                &[
                    (format!("{staging}/declaration.json"), stored_as.clone()),
                    (
                        format!("{staging}/record.json"),
                        format!("{TRUST_LOG_DIR}/{seq}.json"),
                    ),
                ],
            )?;
            Ok(seq)
        })();
        match result {
            Ok(seq) => {
                outcome.audit_seq = Some(seq);
                Ok(outcome)
            }
            Err(error) => {
                let _ = self.recover(audit);
                Err(error)
            }
        }
    }

    /// Re-verifies stored containers from their stored bytes (all, or the one named) and
    /// compares with the stored reports. A report for an H1 rev that has none yet is stored as
    /// a new file; an existing report is never overwritten. With `promote`, a container held
    /// for trust that is now `valid` under the local keyset is moved to the accepted set.
    ///
    /// # Errors
    /// [`ImportError::Usage`] for an unknown digest, [`ImportError::Store`] otherwise.
    pub fn reverify(
        &mut self,
        audit: &mut dyn AuditSink,
        only: Option<&str>,
        promote: bool,
        at_ms: i64,
    ) -> Result<Vec<ReverifyOutcome>, ImportError> {
        self.recover(audit)?;
        let mut targets: Vec<(EntryState, String, Value)> = Vec::new();
        for (state, top) in [
            (EntryState::Accepted, ACCEPTED_DIR),
            (EntryState::Pending, PENDING_DIR),
        ] {
            for (path, meta) in self.metas(top)? {
                if only.is_none() || meta["manifest_digest"].as_str() == only {
                    targets.push((state, path, meta));
                }
            }
        }
        if let Some(digest) = only {
            if targets.is_empty() {
                return Err(ImportError::Usage(format!(
                    "{digest}: no accepted or held container with this manifest digest"
                )));
            }
        }
        let mut outcomes = Vec::new();
        for (state, path, meta) in targets {
            outcomes.push(self.reverify_one(audit, state, &path, &meta, promote, at_ms)?);
        }
        Ok(outcomes)
    }

    fn reverify_one(
        &mut self,
        audit: &mut dyn AuditSink,
        state: EntryState,
        path: &str,
        meta: &Value,
        promote: bool,
        at_ms: i64,
    ) -> Result<ReverifyOutcome, ImportError> {
        let manifest_digest = meta["manifest_digest"]
            .as_str()
            .ok_or_else(|| ImportError::Store(format!("{path}: meta without digest")))?
            .to_string();
        let form = meta["received"]["form"]
            .as_str()
            .and_then(Form::parse)
            .ok_or_else(|| ImportError::Store(format!("{path}: meta without form")))?;
        let original = format!("{path}/{}", original_name(form));
        let snapshot = self.keyset_at(&format!("{path}/traceweave/keyset"))?;
        let mut checks = Vec::new();
        let mut new_files: Vec<(String, Vec<u8>)> = Vec::new();
        for name in self.port.list(&format!("{path}/traceweave/contexts"))? {
            let Some(context_id) = name.strip_suffix(".json") else {
                continue;
            };
            let value = self
                .read_json(&format!("{path}/traceweave/contexts/{name}"))?
                .ok_or_else(|| ImportError::Store(format!("{path}: context {name} vanished")))?;
            let context = VerifyContext::from_json(&value)
                .ok_or_else(|| ImportError::Store(format!("{path}: bad context {name}")))?;
            if context.id() != context_id {
                return Err(ImportError::Store(format!(
                    "{path}: context {name} does not match its id"
                )));
            }
            let keyset: Vec<KeysetFile> = context
                .keyset
                .iter()
                .map(|wanted| {
                    snapshot
                        .iter()
                        .find(|file| &file.name == wanted)
                        .cloned()
                        .ok_or_else(|| {
                            ImportError::Store(format!("{path}: keyset snapshot lacks {wanted}"))
                        })
                })
                .collect::<Result<_, _>>()?;
            let previous = match &context.previous {
                Some(digest) => Some(self.previous_input(digest)?.ok_or_else(|| {
                    ImportError::Store(format!(
                        "{path}: the previous container {digest} is no longer accepted in the store"
                    ))
                })?),
                None => None,
            };
            let input = self.port.container_input(&original, form)?;
            let report = assess::verify(&input, &keyset, previous)?;
            let bytes = hyphaweave_verify::report_json::to_bytes(&report);
            let report_rel = report_path(context_id);
            let stored = self
                .port
                .read(&format!("{path}/{report_rel}"), REPORT_LIMIT)?;
            let identical = stored.as_ref().map(|stored| stored == &bytes);
            let newly_stored = stored.is_none();
            if newly_stored {
                new_files.push((report_rel.clone(), bytes));
            }
            checks.push(ContextCheck {
                context_id: context_id.to_string(),
                report_path: report_rel,
                verdict: report.verdict.as_str().to_string(),
                identical,
                newly_stored,
            });
        }

        let mut outcome = ReverifyOutcome {
            manifest_digest: manifest_digest.clone(),
            state,
            checks,
            current: None,
            promoted_seq: None,
            event_seq: None,
        };
        if state == EntryState::Pending {
            let keyset = self.keyset()?;
            let input = self.port.container_input(&original, form)?;
            let current = assess::assess(&input, &keyset, &*self, Some(&manifest_digest))?;
            if promote && current.decision == Decision::Accept {
                outcome.promoted_seq = Some(self.promote(
                    audit,
                    path,
                    &manifest_digest,
                    &current,
                    new_files,
                    at_ms,
                )?);
                for check in &mut outcome.checks {
                    check.newly_stored = false;
                }
            } else if !new_files.is_empty() {
                outcome.event_seq = Some(self.store_new_reports(
                    audit,
                    path,
                    &manifest_digest,
                    new_files,
                    at_ms,
                )?);
            }
            outcome.current = Some(current);
        } else if !new_files.is_empty() {
            outcome.event_seq =
                Some(self.store_new_reports(audit, path, &manifest_digest, new_files, at_ms)?);
        }
        Ok(outcome)
    }

    fn store_new_reports(
        &mut self,
        audit: &mut dyn AuditSink,
        path: &str,
        manifest_digest: &str,
        files: Vec<(String, Vec<u8>)>,
        at_ms: i64,
    ) -> Result<u64, ImportError> {
        let op = format!("{at_ms}-{}", std::process::id());
        let staging = self.begin(&op)?;
        let result = (|| -> Result<u64, ImportError> {
            let seq = audit.next_seq();
            let payload = format!(
                "weave-reverified:{}",
                j!({
                    "format": "traceweave-weave-audit/1",
                    "manifest_digest": manifest_digest,
                    "reports": files.iter().map(|(rel, bytes)| j!({"path": rel, "sha256": sha256_hex(bytes)})).collect::<Vec<_>>(),
                    "h1_rev": HYPHAWEAVE_REV,
                    "at_ms": at_ms,
                })
            );
            let mut moves = Vec::new();
            for (index, (rel, bytes)) in files.iter().enumerate() {
                let staged = format!("{staging}/report-{index}.json");
                self.port.write_file(&staged, bytes)?;
                moves.push((staged, format!("{path}/{rel}")));
            }
            let event = format!("{staging}/event.json");
            self.port.write_file(
                &event,
                &to_bytes(&j!({
                    "format": "traceweave-weave-event/1",
                    "event": "reverified-new-rev",
                    "at_ms": at_ms,
                    "h1_rev": HYPHAWEAVE_REV,
                    "reports": files.iter().map(|(rel, _)| rel.clone()).collect::<Vec<_>>(),
                    "audit": audit_record(seq, &payload),
                }))?,
            )?;
            moves.push((event, format!("{path}/traceweave/events/{seq}.json")));
            self.commit(audit, &op, &staging, seq, &payload, &moves)?;
            Ok(seq)
        })();
        if result.is_err() {
            let _ = self.recover(audit);
        }
        result
    }

    fn promote(
        &mut self,
        audit: &mut dyn AuditSink,
        path: &str,
        manifest_digest: &str,
        current: &Assessment,
        mut new_files: Vec<(String, Vec<u8>)>,
        at_ms: i64,
    ) -> Result<u64, ImportError> {
        let hex = hex_of(manifest_digest)?.to_string();
        let destination = bundle_dir(EntryState::Accepted, &hex);
        let keyset = self.keyset()?;
        let context_id = current.context.id();
        let report_rel = report_path(&context_id);
        let context_rel = format!("traceweave/contexts/{context_id}.json");
        if !self.port.exists(&format!("{path}/{report_rel}"))? {
            new_files.retain(|(rel, _)| rel != &report_rel);
            new_files.push((report_rel.clone(), current.report_bytes.clone()));
        }
        if !self.port.exists(&format!("{path}/{context_rel}"))? {
            new_files.push((context_rel, to_bytes(&current.context.to_json())?));
        }
        for file in &keyset {
            let rel = format!("traceweave/keyset/{}", file.name);
            if !self.port.exists(&format!("{path}/{rel}"))? {
                new_files.push((rel, file.bytes.clone()));
            }
        }
        let op = format!("{at_ms}-{}", std::process::id());
        let staging = self.begin(&op)?;
        let result = (|| -> Result<u64, ImportError> {
            let seq = audit.next_seq();
            let payload = format!(
                "weave-promoted:{}",
                j!({
                    "format": "traceweave-weave-audit/1",
                    "manifest_digest": manifest_digest,
                    "verdict": current.summary.verdict,
                    "error_codes": current.summary.error_codes,
                    "report_sha256": sha256_hex(&current.report_bytes),
                    "context_id": context_id,
                    "new_chain_head": current.chain.new_chain_head,
                    "fork_with": current.chain.fork_with,
                    "h1_rev": HYPHAWEAVE_REV,
                    "at_ms": at_ms,
                })
            );
            let mut moves = vec![(path.to_string(), destination.clone())];
            for (index, (rel, bytes)) in new_files.iter().enumerate() {
                let staged = format!("{staging}/file-{index}");
                self.port.write_file(&staged, bytes)?;
                moves.push((staged, format!("{destination}/{rel}")));
            }
            let event = format!("{staging}/event.json");
            self.port.write_file(
                &event,
                &to_bytes(&j!({
                    "format": "traceweave-weave-event/1",
                    "event": "promoted",
                    "at_ms": at_ms,
                    "h1_rev": HYPHAWEAVE_REV,
                    "verdict": current.summary.verdict,
                    "context_id": context_id,
                    "context": current.context.to_json(),
                    "report": {"path": report_rel, "sha256": sha256_hex(&current.report_bytes)},
                    "chain": {
                        "predecessor_linked": current.chain.predecessor_linked,
                        "origin_known": current.chain.origin_known,
                        "new_chain_head": current.chain.new_chain_head,
                        "fork_with": current.chain.fork_with,
                    },
                    "audit": audit_record(seq, &payload),
                }))?,
            )?;
            moves.push((event, format!("{destination}/traceweave/events/{seq}.json")));
            self.commit(audit, &op, &staging, seq, &payload, &moves)?;
            Ok(seq)
        })();
        if result.is_err() {
            let _ = self.recover(audit);
        }
        result
    }

    /// Every stored item, from the stored metadata (the truth; `index.json` is derived).
    ///
    /// # Errors
    /// A storage failure.
    pub fn list(&self) -> Result<Value, StoreError> {
        let mut containers = Vec::new();
        let mut audit_refs = Vec::new();
        for (state, top) in [
            (EntryState::Accepted, ACCEPTED_DIR),
            (EntryState::Pending, PENDING_DIR),
        ] {
            for (path, meta) in self.metas(top)? {
                audit_refs.push(j!({"what": "import", "path": path, "audit": meta["audit"]}));
                let mut events = Vec::new();
                for name in self.port.list(&format!("{path}/traceweave/events"))? {
                    if let Some(event) =
                        self.read_json(&format!("{path}/traceweave/events/{name}"))?
                    {
                        audit_refs.push(
                            j!({"what": event["event"], "path": path, "audit": event["audit"]}),
                        );
                        events.push(j!({"event": event["event"], "at_ms": event["at_ms"], "audit_seq": event["audit"]["seq"]}));
                    }
                }
                let reports = self
                    .port
                    .list(&format!("{path}/traceweave/reports"))?
                    .into_iter()
                    .map(|rev| {
                        let names = self
                            .port
                            .list(&format!("{path}/traceweave/reports/{rev}"))?;
                        Ok((rev, Value::from(names)))
                    })
                    .collect::<Result<BTreeMap<String, Value>, StoreError>>()?;
                containers.push(j!({
                    "state": state.as_str(),
                    "path": path,
                    "manifest_digest": meta["manifest_digest"],
                    "format": RECORD_FORMAT,
                    "format_status": RECORD_FORMAT_STATUS,
                    "origin": meta["origin"],
                    "created_at": meta["created_at"],
                    "previous_manifest_digest": meta["previous_manifest_digest"],
                    "verdict_at_import": meta["verdict"],
                    "received_form": meta["received"]["form"],
                    "received_at_ms": meta["received"]["at_ms"],
                    "chain_at_import": meta["chain"],
                    "counts_at_import": meta["counts"],
                    "audit_seq": meta["audit"]["seq"],
                    "events": events,
                    "reports": reports,
                }));
            }
        }
        let mut rejected = Vec::new();
        for (path, meta) in self.metas(REJECTED_DIR)? {
            audit_refs.push(j!({"what": "import", "path": path, "audit": meta["audit"]}));
            rejected.push(j!({
                "path": path,
                "reason": meta["reason"],
                "verdict": meta["verdict"],
                "manifest_digest": meta["manifest_digest"],
                "input": meta["received"]["input"],
                "received_form": meta["received"]["form"],
                "container_errors": meta["container_errors"],
                "record_errors": meta["record_errors"],
                "audit_seq": meta["audit"]["seq"],
            }));
        }
        let mut superseded = Vec::new();
        for (path, meta) in self.metas(SUPERSEDED_DIR)? {
            audit_refs.push(j!({"what": "import", "path": path, "audit": meta["audit"]}));
            for name in self.port.list(&format!("{path}/traceweave/events"))? {
                if let Some(event) = self.read_json(&format!("{path}/traceweave/events/{name}"))? {
                    audit_refs
                        .push(j!({"what": event["event"], "path": path, "audit": event["audit"]}));
                }
            }
            let marker = self
                .read_json(&format!("{path}/traceweave/superseded.json"))?
                .unwrap_or(Value::Null);
            superseded.push(j!({
                "path": path,
                "manifest_digest": meta["manifest_digest"],
                "verdict_at_import": meta["verdict"],
                "error_codes_at_import": meta["error_codes"],
                "audit_seq": meta["audit"]["seq"],
                "superseded_by": marker["superseded_by"],
                "superseded_audit_seq": marker["audit"]["seq"],
            }));
        }
        let mut trust = Vec::new();
        for name in self.port.list(TRUST_LOG_DIR)? {
            if let Some(record) = self.read_json(&format!("{TRUST_LOG_DIR}/{name}"))? {
                audit_refs.push(j!({"what": "trust", "path": format!("{TRUST_LOG_DIR}/{name}"), "audit": record["audit"]}));
                trust.push(j!({
                    "key_id": record["key_id"],
                    "key_type": record["key_type"],
                    "declaration": record["declaration"],
                    "audit_seq": record["audit"]["seq"],
                }));
            }
        }
        for name in self.port.list(ABORTED_DIR)? {
            if let Some(record) = self.read_json(&format!("{ABORTED_DIR}/{name}"))? {
                audit_refs.push(j!({"what": "aborted", "path": format!("{ABORTED_DIR}/{name}"), "audit": record["abort"]}));
            }
        }
        Ok(j!({
            "format": "traceweave-weave-index/1",
            "h1_rev": HYPHAWEAVE_REV,
            "format_warning": RECORD_FORMAT_WARNING,
            "containers": containers,
            "rejected": rejected,
            "superseded": superseded,
            "trust": trust,
            "audit_refs": audit_refs,
        }))
    }

    /// Rewrites `index.json` from the stored metadata.
    ///
    /// # Errors
    /// A storage failure.
    pub fn rebuild_index(&mut self) -> Result<(), StoreError> {
        let listing = self.list()?;
        let bytes = to_bytes(&listing)?;
        self.port.write_atomic(INDEX, &bytes)
    }
}

impl<P: WeavePort> StoreView for Store<P> {
    fn stored(&self) -> Result<Vec<StoredEntry>, StoreError> {
        let mut entries = Vec::new();
        for (state, top) in [
            (EntryState::Accepted, ACCEPTED_DIR),
            (EntryState::Pending, PENDING_DIR),
        ] {
            for (path, meta) in self.metas(top)? {
                entries.push(Self::entry_of(state, &meta).ok_or_else(|| {
                    StoreError(format!("{path}: metadata lacks digest or origin"))
                })?);
            }
        }
        Ok(entries)
    }

    fn previous_input(&self, manifest_digest: &str) -> Result<Option<ContainerInput>, StoreError> {
        let Some(hex) = manifest_digest.strip_prefix("sha256:") else {
            return Ok(None);
        };
        let path = format!("{ACCEPTED_DIR}/{hex}");
        let Some(meta) = self.read_json(&format!("{path}/{META}"))? else {
            return Ok(None);
        };
        let form = meta["received"]["form"]
            .as_str()
            .and_then(Form::parse)
            .ok_or_else(|| StoreError(format!("{path}: meta without form")))?;
        self.port
            .container_input(&format!("{path}/{}", original_name(form)), form)
            .map(Some)
    }
}
