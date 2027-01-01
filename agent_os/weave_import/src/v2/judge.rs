// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Runs the verifier and decides whether to take a container. Writes nothing.

use std::collections::{BTreeMap, BTreeSet};

use hyphaweave_verify_2::v2::layout::{self, Stored};
use hyphaweave_verify_2::v2::{self, codes, digest, limits, record, report::Report};
use hyphaweave_verify_2::{json, ContainerInput};
use serde_json::{json as j, Value};

use crate::{sha256_hex, ImportError};

/// A `weave.*` record kept as context for later runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextFile {
    /// Hex part of its file digest; names the stored file.
    pub hex: String,
    /// Its bytes.
    pub bytes: Vec<u8>,
}

/// What the decision needs to know about an accepted container.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredContainer {
    /// `sha384:…`
    pub manifest_digest: String,
    /// The predecessor it names.
    pub previous: Option<String>,
    /// See [`files_sha256`].
    pub files_sha256: String,
}

/// Why a container is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RejectReason {
    /// The verdict is `invalid`.
    Invalid,
    /// The verdict is `unverifiable`.
    Unverifiable,
    /// `E_WORK_LIMIT` while the history took part of the work. The container alone may be below it.
    WorkLimitWithContext,
    /// `valid` without an authenticated manifest. Should not occur.
    NotAuthenticated,
    /// `valid`, but the report lacks a member that the decision needs. Should not occur.
    ReportIncomplete,
    /// It continues a `weave-record/2` container that was not accepted here.
    PredecessorNotInStore,
}

impl RejectReason {
    /// Its name in output and metadata.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Invalid => "invalid",
            Self::Unverifiable => "unverifiable",
            Self::WorkLimitWithContext => "work-limit-with-context",
            Self::NotAuthenticated => "not-authenticated",
            Self::ReportIncomplete => "report-incomplete",
            Self::PredecessorNotInStore => "predecessor-not-in-store",
        }
    }
}

/// What happens to a container.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    /// Taken.
    Accept,
    /// Its manifest digest is accepted already; nothing is stored.
    Duplicate,
    /// Not taken.
    Reject(RejectReason),
}

impl Decision {
    /// Its name in output and metadata.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Accept => "accepted",
            Self::Duplicate => "duplicate",
            Self::Reject(_) => "rejected",
        }
    }

    /// The reason of a refusal.
    #[must_use]
    pub fn reason(self) -> Option<&'static str> {
        match self {
            Self::Reject(reason) => Some(reason.as_str()),
            _ => None,
        }
    }
}

/// The result of [`judge`].
#[derive(Clone, Debug)]
pub struct Judgement {
    /// The decision.
    pub decision: Decision,
    /// `valid`, `invalid` or `unverifiable`.
    pub verdict: String,
    /// The report as the verifier writes it.
    pub report_bytes: Vec<u8>,
    /// What the report says, for output and metadata.
    pub summary: Value,
    /// Manifest digest, if the container got that far.
    pub manifest_digest: Option<String>,
    /// The predecessor the container names.
    pub previous: Option<String>,
    /// The predecessor is a `weave-record/1` container.
    pub previous_is_v1: bool,
    /// Accepted containers that name the same predecessor.
    pub fork_with: Vec<String>,
    /// Only for a duplicate: signatures or time stamps differ from the stored copy.
    pub other_files_than_stored: bool,
    /// See [`files_sha256`]; `None` if the files could not be listed.
    pub files_sha256: Option<String>,
    /// What later runs get as context.
    pub context_kept: Vec<ContextFile>,
    /// Kept identity events and revocations that the context did not have.
    pub new_status_records: usize,
}

/// Runs the verifier. The same inputs give the same bytes.
///
/// # Errors
/// [`ImportError::Usage`] for an input that gets no verdict.
pub fn verify(
    input: &ContainerInput,
    policy: &[u8],
    context: &[ContextFile],
) -> Result<Report, ImportError> {
    let usage = |error: hyphaweave_verify_2::UsageError| ImportError::Usage(error.0);
    let files: Vec<Vec<u8>> = context.iter().map(|file| file.bytes.clone()).collect();
    // Always `Some`: also an empty history is a history.
    let options = v2::Options::new(policy, Some(&files)).map_err(usage)?;
    v2::verify_container(input, &options).map_err(usage)
}

/// The report as JSON. Reports are the verifier's own output, not received data.
///
/// # Errors
/// [`ImportError::Store`]; should not occur.
pub fn report_json(bytes: &[u8]) -> Result<Value, ImportError> {
    serde_json::from_slice(bytes).map_err(|error| ImportError::Store(format!("report: {error}")))
}

/// One value for all files of a container, the same for its directory and its zip form.
#[must_use]
pub fn files_sha256(files: &layout::Files) -> String {
    let mut lines = String::new();
    for (path, stored) in files {
        let content = match stored {
            Stored::Bytes(bytes) => sha256_hex(bytes),
            Stored::Blob(facts) => facts.digest.clone(),
            Stored::Oversize => "oversize".to_string(),
        };
        lines.push_str(&format!("{content} {path}\n"));
    }
    sha256_hex(lines.as_bytes())
}

/// The files of a container, or `None` if its zip or its layout is broken.
///
/// # Errors
/// [`ImportError::Usage`] for an I/O error.
pub fn files_of(input: &ContainerInput) -> Result<Option<layout::Files>, ImportError> {
    Ok(layout::read(input)
        .map_err(|error| ImportError::Usage(error.0))?
        .ok())
}

/// Refuses a history that the verifier would not take, before it is stored. Otherwise every later
/// command would stop.
///
/// The work limit needs no check: signatures that fit into the bytes allowed here are less than
/// two thirds of it. Together with a large container it can be reached; see
/// [`RejectReason::WorkLimitWithContext`].
///
/// # Errors
/// [`ImportError::Usage`].
pub fn check_context_limits<'a>(
    files: impl Iterator<Item = &'a ContextFile>,
) -> Result<(), ImportError> {
    let too_much = |what: &str| {
        ImportError::Usage(format!(
            "the identity events, grants and revocations of accepted containers would be above the verifier's limit \
             ({what}); nothing was stored"
        ))
    };
    let (mut count, mut total, mut weight) = (0usize, 0usize, 0u64);
    for file in files {
        count += 1;
        total = total.saturating_add(file.bytes.len());
        weight = weight.saturating_add(layout::json_weight(&file.bytes));
        if let Err(code) = record::parse(&file.bytes).content {
            return Err(ImportError::Store(format!(
                "context record {} is not well-formed ({code})",
                file.hex
            )));
        }
    }
    if count > limits::MAX_CONTEXT_FILES {
        return Err(too_much("files"));
    }
    if total > limits::MAX_CONTEXT_BYTES {
        return Err(too_much("bytes"));
    }
    if weight > limits::MAX_JSON_WEIGHT {
        return Err(too_much("JSON values"));
    }
    Ok(())
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect()
}

fn digest_hex(text: &str) -> Option<&str> {
    text.strip_prefix("sha384:").filter(|hex| {
        hex.len() == 96
            && hex
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

/// The hex part of a version 2 digest.
///
/// # Errors
/// [`ImportError::Usage`].
pub fn hex_of(digest: &str) -> Result<&str, ImportError> {
    digest_hex(digest).ok_or_else(|| {
        ImportError::Usage(format!("not a weave-record/2 manifest digest: {digest}"))
    })
}

fn record_bytes<'a>(files: &'a layout::Files, entry: &Value) -> Option<&'a [u8]> {
    let hex = digest_hex(entry["digest"].as_str()?)?;
    match files.get(&format!("records/{hex}.json"))? {
        Stored::Bytes(bytes) => Some(bytes),
        _ => None,
    }
}

/// An identity event or a revocation: what must not be forgotten.
fn is_status_record(kind: &str, bytes: &[u8]) -> bool {
    match kind {
        "weave.identity" | "weave.consent.revoked" => true,
        "weave.grant" => json::parse_object(bytes).is_ok_and(|record| {
            record
                .get_object("body")
                .and_then(|body| body.get_str("action"))
                == Some("revoke")
        }),
        _ => false,
    }
}

/// The records of this container that later runs get as context.
///
/// Of an accepted container: every `weave.*` record. Of a refused one: only identity events and
/// revocations that are `valid` and signed by nobody but anchored identities. Without these,
/// one bad record added to a container would make us forget a genuine recovery in it.
fn kept(files: &layout::Files, report: &Value, accepted: bool) -> Vec<(ContextFile, bool)> {
    let anchored: BTreeSet<&str> = report["identities"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|entry| entry["source"] == "policy")
        .filter_map(|entry| entry["identity"].as_str())
        .collect();
    let mut out = BTreeMap::new();
    for entry in report["records"].as_array().into_iter().flatten() {
        let (Some(kind), Some(bytes)) = (entry["kind"].as_str(), record_bytes(files, entry)) else {
            continue;
        };
        if !kind.starts_with("weave.") {
            continue;
        }
        let status = is_status_record(kind, bytes);
        let signatures = entry["signatures"]
            .as_array()
            .map_or(&[][..], Vec::as_slice);
        let trusted = entry["verdict"] == "valid"
            && !signatures.is_empty()
            && signatures.iter().all(|signature| {
                signature["identity"]
                    .as_str()
                    .is_some_and(|identity| anchored.contains(identity))
            });
        if accepted || (status && trusted) {
            let name = digest::file_digest(bytes);
            let hex = name.trim_start_matches("sha384:").to_string();
            out.insert(
                hex.clone(),
                (
                    ContextFile {
                        hex,
                        bytes: bytes.to_vec(),
                    },
                    status,
                ),
            );
        }
    }
    out.into_values().collect()
}

fn count(map: &mut BTreeMap<String, u64>, name: &str) {
    *map.entry(name.to_string()).or_default() += 1;
}

/// What the report says, in its own terms. Records that only the publisher vouches for are never
/// counted together with signed ones: their actor is the publisher's statement.
fn summarise(report: &Value, files: Option<&layout::Files>) -> Value {
    let mut by_kind = BTreeMap::new();
    let mut authentication = BTreeMap::new();
    let mut actors: BTreeMap<&str, BTreeMap<String, u64>> = BTreeMap::new();
    let mut errors = BTreeMap::new();
    let mut notices = BTreeMap::new();
    let mut evidence = BTreeMap::new();
    for entry in report["records"].as_array().into_iter().flatten() {
        count(&mut by_kind, entry["kind"].as_str().unwrap_or("unknown"));
        let how = entry["authentication"].as_str().unwrap_or("none");
        count(&mut authentication, how);
        if let Some(code) = entry["error"].as_str() {
            count(&mut errors, code);
        }
        for notice in strings(&entry["notices"]) {
            count(&mut notices, &notice);
        }
        count(
            &mut evidence,
            entry["evidence"]["quantum"].as_str().unwrap_or("none"),
        );
        let list = match how {
            "signed" => "signed",
            "container" => "only_stated_by_publisher",
            _ => continue,
        };
        let actor = files
            .and_then(|files| record_bytes(files, entry))
            .and_then(|bytes| json::parse_object(bytes).ok())
            .and_then(|record| Some(record.get_object("actor")?.get_str("type")?.to_string()))
            .unwrap_or_else(|| "erased".to_string());
        count(actors.entry(list).or_default(), &actor);
    }
    let container = &report["container"];
    let without_anchor: BTreeSet<&str> = report["identities"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|entry| entry["source"].is_null())
        .filter_map(|entry| entry["identity"].as_str())
        .collect();
    j!({
        "origin": container["origin"],
        "created_at": container["created_at"],
        "evidence_digest": container["evidence_digest"],
        "authenticated": container["authenticated"],
        "counts": report["summary"],
        "records_by_kind": by_kind,
        "authentication": authentication,
        "actor_types": actors,
        "record_errors": errors,
        "record_notices": notices,
        "container_errors": container["errors"],
        "container_notices": container["notices"],
        "container_evidence": container["evidence"],
        "receipts": container["receipts"],
        "record_evidence_quantum": evidence,
        "container_signatures": container["signatures"],
        "identities": report["identities"],
        "identities_without_anchor": without_anchor,
        "limitations": report["limitations"],
        "policy": report["policy"],
    })
}

/// Verifies a container and decides. The first matching rule counts (§6 of the design).
///
/// # Errors
/// [`ImportError::Usage`] when there is no verdict.
pub fn judge(
    input: &ContainerInput,
    policy: &[u8],
    context: &[ContextFile],
    accepted: &[StoredContainer],
) -> Result<Judgement, ImportError> {
    let report_bytes = verify(input, policy, context)?.to_bytes();
    let report = report_json(&report_bytes)?;
    let files = files_of(input)?;
    let container = &report["container"];
    let verdict = report["verdict"].as_str().unwrap_or_default().to_string();
    let manifest_digest = container["manifest_digest"].as_str().map(str::to_string);
    let previous = container["previous_manifest"]["digest"]
        .as_str()
        .map(str::to_string);
    let previous_is_v1 = container["previous_manifest"]["format"] == crate::RECORD_FORMAT;
    let stored = accepted
        .iter()
        .find(|entry| Some(&entry.manifest_digest) == manifest_digest.as_ref());
    let complete = manifest_digest.as_deref().and_then(digest_hex).is_some()
        && report["records"].is_array()
        && report["identities"].is_array()
        && files.is_some();
    let decision = if verdict != "valid" {
        let out_of_work = strings(&container["errors"])
            .iter()
            .any(|code| code == codes::e::WORK_LIMIT);
        Decision::Reject(if out_of_work && !context.is_empty() {
            RejectReason::WorkLimitWithContext
        } else if verdict == "unverifiable" {
            RejectReason::Unverifiable
        } else {
            RejectReason::Invalid
        })
    } else if container["authenticated"] != true {
        Decision::Reject(RejectReason::NotAuthenticated)
    } else if !complete {
        Decision::Reject(RejectReason::ReportIncomplete)
    } else if stored.is_some() {
        Decision::Duplicate
    } else if previous.as_ref().is_some_and(|previous| {
        !previous_is_v1
            && !accepted
                .iter()
                .any(|entry| &entry.manifest_digest == previous)
    }) {
        Decision::Reject(RejectReason::PredecessorNotInStore)
    } else {
        Decision::Accept
    };
    let fork_with = if decision == Decision::Accept && previous.is_some() {
        accepted
            .iter()
            .filter(|entry| entry.previous == previous)
            .map(|entry| entry.manifest_digest.clone())
            .collect()
    } else {
        Vec::new()
    };
    let files_sha256 = files.as_ref().map(files_sha256);
    let kept = match (decision, &files) {
        (Decision::Duplicate, _) | (_, None) => Vec::new(),
        (_, Some(files)) => kept(files, &report, decision == Decision::Accept),
    };
    let known: BTreeSet<&str> = context.iter().map(|file| file.hex.as_str()).collect();
    let new_status_records = kept
        .iter()
        .filter(|(file, status)| *status && !known.contains(file.hex.as_str()))
        .count();
    Ok(Judgement {
        decision,
        summary: summarise(&report, files.as_ref()),
        other_files_than_stored: decision == Decision::Duplicate
            && stored.map(|entry| &entry.files_sha256) != files_sha256.as_ref(),
        verdict,
        report_bytes,
        manifest_digest,
        previous,
        previous_is_v1,
        fork_with,
        files_sha256,
        context_kept: kept.into_iter().map(|(file, _)| file).collect(),
        new_status_records,
    })
}
