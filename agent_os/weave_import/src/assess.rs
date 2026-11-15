// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Verify and decide: the step that writes nothing.
//!
//! [`assess`] runs H1 on a container that is already staged, with the local keyset and, when
//! the manifest names a predecessor that Traceweave has accepted, that stored predecessor as
//! `previous`. It then applies the receiving rules:
//!
//! - the unit is the whole container: it is accepted whole or not at all;
//! - `invalid` is rejected (F5 甲);
//! - `unverifiable` is held for trust (F5 乙) only when the one thing missing is a local trust
//!   root: every error code, container and record, is `E_KEY_UNTRUSTED`. Any other
//!   `unverifiable` (for example `E_KEY_UNKNOWN` or `E_SIG_UNVERIFIABLE`, which anyone can cause
//!   by editing the unsigned `signatures/manifest.sig.json`) is rejected like `invalid`;
//! - a `valid` container whose manifest digest is only held for trust is accepted, and the held
//!   copy is marked superseded: a held copy never blocks the container it claims to be;
//! - a `valid` or held container whose manifest fields cannot be read is rejected;
//! - a predecessor that is not accepted in the store rejects the container (F6-1 甲);
//! - a new chain head for a known origin is accepted and flagged (F6-2 甲);
//! - a second container naming an accepted predecessor that already has an accepted
//!   successor is accepted and flagged as a fork (F6-3 甲);
//! - the same manifest digest again is a duplicate (directory and zip forms of one container
//!   share the manifest digest).
//!
//! Manifest fields (origin, `created_at`, `previous_manifest`) are read from the staged bytes
//! with H1's own canonical JSON parser and digest; they count as verified only when H1 reports
//! the same manifest digest and the container is `valid`.

use std::collections::{BTreeMap, BTreeSet};

use hyphaweave_verify::report::Report;
use hyphaweave_verify::{json, limits, report_json, ContainerInput, Verdict, VerifyOptions};

use crate::port::StoreError;
use crate::{sha256_hex, ImportError};

/// One local keyset file: its storage name (`<sha256 hex>.json`) and raw bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeysetFile {
    /// File name; the keyset is passed to H1 in this name order (as `--keys` reads a
    /// directory).
    pub name: String,
    /// Raw bytes.
    pub bytes: Vec<u8>,
}

impl KeysetFile {
    /// A keyset file named after the SHA-256 of its bytes.
    #[must_use]
    pub fn content_addressed(bytes: Vec<u8>) -> Self {
        Self {
            name: format!("{}.json", sha256_hex(&bytes)),
            bytes,
        }
    }
}

/// Manifest fields read from staged bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManifestFacts {
    /// §2.4 manifest digest of the bytes read.
    pub manifest_digest: String,
    /// `origin.project`.
    pub origin_project: String,
    /// `origin.instance`.
    pub origin_instance: String,
    /// `created_at`.
    pub created_at: String,
    /// `previous_manifest.digest`, when non-null.
    pub previous_manifest_digest: Option<String>,
    /// `level`.
    pub level: String,
}

/// Reads `manifest.json` from a staged container and parses it with H1's canonical parser.
/// `None` when it is absent, unreadable, not canonical or not shaped like a manifest; H1 then
/// reports the actual failure.
#[must_use]
pub fn read_manifest_facts(input: &ContainerInput) -> Option<ManifestFacts> {
    let limit = limits::MAX_MANIFEST_BYTES;
    let bytes = match input {
        ContainerInput::Directory(path) => {
            let path = path.join("manifest.json");
            let metadata = std::fs::symlink_metadata(&path).ok()?;
            if !metadata.file_type().is_file() || metadata.len() > limit as u64 {
                return None;
            }
            std::fs::read(&path).ok()?
        }
        ContainerInput::Zip(bytes) => {
            let archive = hyphaweave_verify::zip::open(bytes).ok()?;
            let mut found = archive
                .entries
                .iter()
                .filter(|entry| entry.name == "manifest.json" && !entry.is_directory);
            let entry = found.next()?;
            if found.next().is_some() {
                return None;
            }
            archive.read(entry, limit as u64).ok()?
        }
        ContainerInput::Files(files) => files.get("manifest.json")?.clone(),
    };
    let object = json::parse_canonical_object(&bytes, limit).ok()?;
    let canonical = json::canonical_object_bytes(&object);
    let origin = object.get_object("origin")?;
    let previous = match object.get("previous_manifest")? {
        value if value.is_null() => None,
        value => Some(value.as_object()?.get_str("digest")?.to_string()),
    };
    Some(ManifestFacts {
        manifest_digest: hyphaweave_verify::digest::manifest_digest(&canonical),
        origin_project: origin.get_str("project")?.to_string(),
        origin_instance: origin.get_str("instance")?.to_string(),
        created_at: object.get_str("created_at")?.to_string(),
        previous_manifest_digest: previous,
        level: object.get_str("level")?.to_string(),
    })
}

/// Where a stored container lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryState {
    /// Accepted: valid, in the chain index.
    Accepted,
    /// Held for trust (F5): stored, never treated as accepted, not in the chain.
    Pending,
}

impl EntryState {
    /// Stable spelling.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::Pending => "pending-trust",
        }
    }
}

/// A stored container as the decision step sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredEntry {
    /// Manifest digest (the storage key).
    pub manifest_digest: String,
    /// Accepted or pending.
    pub state: EntryState,
    /// Manifest origin project.
    pub origin_project: String,
    /// Manifest origin instance.
    pub origin_instance: String,
    /// `previous_manifest.digest`.
    pub previous_manifest_digest: Option<String>,
}

/// Read access to what is stored.
pub trait StoreView {
    /// Every accepted and pending container.
    ///
    /// # Errors
    /// A storage failure.
    fn stored(&self) -> Result<Vec<StoredEntry>, StoreError>;
    /// An accepted container as verifier input, for use as `previous`.
    ///
    /// # Errors
    /// A storage failure.
    fn previous_input(&self, manifest_digest: &str) -> Result<Option<ContainerInput>, StoreError>;
}

/// The inputs of one verification besides the target: what a later re-verification needs to
/// reproduce the report byte for byte.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifyContext {
    /// Keyset file names (`<sha256>.json`) in the order given to H1.
    pub keyset: Vec<String>,
    /// Manifest digest of the stored container passed as `previous`, if any.
    pub previous: Option<String>,
}

impl VerifyContext {
    /// A stable id: SHA-256 hex over a line-oriented description.
    #[must_use]
    pub fn id(&self) -> String {
        let mut text = String::from("traceweave-weave-verify-context/1\n");
        for name in &self.keyset {
            text.push_str("keyset ");
            text.push_str(name);
            text.push('\n');
        }
        text.push_str("previous ");
        text.push_str(self.previous.as_deref().unwrap_or("-"));
        text.push('\n');
        sha256_hex(text.as_bytes())
    }

    /// Traceweave's own JSON description (stored next to the report).
    #[must_use]
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "format": "traceweave-weave-verify-context/1",
            "keyset": self.keyset,
            "previous": self.previous,
        })
    }

    /// Parses [`Self::to_json`].
    #[must_use]
    pub fn from_json(value: &serde_json::Value) -> Option<Self> {
        if value["format"] != "traceweave-weave-verify-context/1" {
            return None;
        }
        let keyset = value["keyset"]
            .as_array()?
            .iter()
            .map(|item| item.as_str().map(str::to_string))
            .collect::<Option<Vec<_>>>()?;
        let previous = match &value["previous"] {
            serde_json::Value::Null => None,
            other => Some(other.as_str()?.to_string()),
        };
        Some(Self { keyset, previous })
    }
}

/// Why a container was not taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RejectReason {
    /// H1 verdict `invalid` (F5 甲).
    Invalid,
    /// The named predecessor is not in the store (F6-1 甲).
    PredecessorMissing,
    /// The named predecessor is only held for trust, not accepted.
    PredecessorPending,
    /// H1 verdict `unverifiable` for a reason other than a missing local trust root (F5 乙 as
    /// narrowed by decision 2026-11-15 #12 K1).
    UnverifiableBeyondTrust,
    /// H1 judged it `valid` (or only missing trust) but the manifest fields could not be read
    /// with H1's own parser; nothing could be filed under its origin or chain.
    ManifestUnreadable,
}

impl RejectReason {
    /// Stable spelling.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Invalid => "invalid",
            Self::PredecessorMissing => "predecessor-not-in-store",
            Self::PredecessorPending => "predecessor-held-for-trust",
            Self::UnverifiableBeyondTrust => "unverifiable-not-only-untrusted-key",
            Self::ManifestUnreadable => "manifest-fields-unreadable",
        }
    }
}

/// The receiving decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    /// Take it.
    Accept,
    /// Store it as held for trust (F5 乙).
    HoldForTrust,
    /// Already stored under this manifest digest; nothing new is written.
    Duplicate(EntryState),
    /// Do not take it; only the report and an audit entry are kept.
    Reject(RejectReason),
}

impl Decision {
    /// Stable spelling.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Accept => "accepted",
            Self::HoldForTrust => "held-for-trust",
            Self::Duplicate(EntryState::Accepted) => "duplicate",
            Self::Duplicate(EntryState::Pending) => "duplicate-held-for-trust",
            Self::Reject(_) => "rejected",
        }
    }
}

/// Chain observations (F6).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChainFacts {
    /// `previous_manifest.digest` named by the manifest.
    pub predecessor: Option<String>,
    /// True when the predecessor was found accepted and passed to H1 as `previous`.
    pub predecessor_linked: bool,
    /// True when another accepted container has the same origin.
    pub origin_known: bool,
    /// A chain head (`previous_manifest` null) for an origin that already has accepted
    /// containers: either a second tier (Koinoweave `ledger` / `receipts`), `--new-chain`, or
    /// a silent restart. One container cannot tell these apart (§11.5).
    pub new_chain_head: bool,
    /// Accepted containers that name the same predecessor (a fork).
    pub fork_with: Vec<String>,
}

/// Counts derived from the report.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReportSummary {
    /// Top-level verdict.
    pub verdict: String,
    /// Record verdict counts.
    pub counts: BTreeMap<String, u64>,
    /// Records per kind.
    pub records_by_kind: BTreeMap<String, u64>,
    /// Kinds reported `kind_known: false`.
    pub unregistered_kinds: BTreeSet<String>,
    /// Record error codes with counts.
    pub record_errors: BTreeMap<String, u64>,
    /// Record notice codes with counts.
    pub record_notices: BTreeMap<String, u64>,
    /// Container errors.
    pub container_errors: Vec<String>,
    /// Container notices.
    pub container_notices: Vec<String>,
    /// Every error code, container and record, deduplicated and sorted.
    pub error_codes: Vec<String>,
    /// `limitations`, verbatim.
    pub limitations: Vec<String>,
}

impl ReportSummary {
    /// Summarises an H1 report.
    #[must_use]
    pub fn of(report: &Report) -> Self {
        let mut summary = Self {
            verdict: report.verdict.as_str().to_string(),
            limitations: report.limitations.clone(),
            ..Self::default()
        };
        for verdict in ["valid", "invalid", "unverifiable", "erased"] {
            summary.counts.insert(verdict.to_string(), 0);
        }
        for record in &report.records {
            *summary
                .counts
                .entry(record.verdict.as_str().to_string())
                .or_default() += 1;
            let kind = record.kind.clone().unwrap_or_else(|| "?".to_string());
            if record.kind_known == Some(false) {
                summary.unregistered_kinds.insert(kind.clone());
            }
            *summary.records_by_kind.entry(kind).or_default() += 1;
            for code in &record.errors {
                *summary
                    .record_errors
                    .entry((*code).to_string())
                    .or_default() += 1;
            }
            for code in &record.notices {
                *summary
                    .record_notices
                    .entry((*code).to_string())
                    .or_default() += 1;
            }
        }
        if let Some(container) = &report.container {
            summary.container_errors = container.errors.iter().map(|c| (*c).to_string()).collect();
            summary.container_notices =
                container.notices.iter().map(|c| (*c).to_string()).collect();
        }
        let codes: BTreeSet<String> = summary
            .container_errors
            .iter()
            .chain(summary.record_errors.keys())
            .cloned()
            .collect();
        summary.error_codes = codes.into_iter().collect();
        summary
    }

    /// True when the only thing missing is a local trust root: every error code is
    /// `E_KEY_UNTRUSTED` (and there is at least one).
    #[must_use]
    pub fn only_trust_missing(&self) -> bool {
        !self.error_codes.is_empty()
            && self
                .error_codes
                .iter()
                .all(|code| code == hyphaweave_verify::error_codes::e::KEY_UNTRUSTED)
    }
}

/// The outcome of [`assess`].
#[derive(Clone, Debug)]
pub struct Assessment {
    /// H1's report.
    pub report: Report,
    /// `report_json::to_bytes(&report)`: the bytes that are stored.
    pub report_bytes: Vec<u8>,
    /// Manifest fields; present only when H1 computed the same manifest digest.
    pub facts: Option<ManifestFacts>,
    /// The verification inputs besides the target.
    pub context: VerifyContext,
    /// The decision.
    pub decision: Decision,
    /// Chain observations.
    pub chain: ChainFacts,
    /// Counts.
    pub summary: ReportSummary,
    /// True for an [`Decision::Accept`] whose manifest digest is held for trust: the held copy
    /// is marked superseded in the same transaction.
    pub supersedes_pending: bool,
}

impl Assessment {
    /// Manifest digest reported by H1, if determined.
    #[must_use]
    pub fn manifest_digest(&self) -> Option<&str> {
        self.report
            .container
            .as_ref()
            .and_then(|container| container.manifest_digest.as_deref())
    }
}

/// Runs H1 with `keyset` and the stored predecessor, then applies the receiving rules.
///
/// `exclude` names a manifest digest to ignore in the store (used when a held container is
/// re-assessed for promotion, so that it is not its own duplicate).
///
/// # Errors
/// [`ImportError::Usage`] for an H1 usage error (for example conflicting keyset declarations),
/// [`ImportError::Store`] for a storage failure. Nothing is written either way.
pub fn assess(
    input: &ContainerInput,
    keyset: &[KeysetFile],
    view: &dyn StoreView,
    exclude: Option<&str>,
) -> Result<Assessment, ImportError> {
    let stored: Vec<StoredEntry> = view
        .stored()?
        .into_iter()
        .filter(|entry| Some(entry.manifest_digest.as_str()) != exclude)
        .collect();
    let claimed = read_manifest_facts(input);
    let predecessor = claimed
        .as_ref()
        .and_then(|facts| facts.previous_manifest_digest.clone());

    let mut predecessor_problem = None;
    let mut previous = None;
    if let Some(digest) = &predecessor {
        let accepted = stored
            .iter()
            .any(|entry| entry.state == EntryState::Accepted && &entry.manifest_digest == digest);
        if accepted {
            previous = view.previous_input(digest)?;
            if previous.is_none() {
                return Err(ImportError::Store(format!(
                    "accepted container {digest} has no stored original"
                )));
            }
        } else if stored
            .iter()
            .any(|entry| entry.state == EntryState::Pending && &entry.manifest_digest == digest)
        {
            predecessor_problem = Some(RejectReason::PredecessorPending);
        } else {
            predecessor_problem = Some(RejectReason::PredecessorMissing);
        }
    }

    let context = VerifyContext {
        keyset: keyset.iter().map(|file| file.name.clone()).collect(),
        previous: previous.as_ref().and(predecessor.clone()),
    };
    let report = verify(input, keyset, previous)?;
    let report_bytes = report_json::to_bytes(&report);
    let summary = ReportSummary::of(&report);
    let reported_digest = report
        .container
        .as_ref()
        .and_then(|container| container.manifest_digest.clone());
    let facts = claimed.filter(|facts| reported_digest.as_deref() == Some(&facts.manifest_digest));

    let mut chain = ChainFacts {
        predecessor: predecessor.clone(),
        predecessor_linked: context.previous.is_some(),
        ..ChainFacts::default()
    };
    if let Some(facts) = &facts {
        let others = stored.iter().filter(|entry| {
            entry.state == EntryState::Accepted && entry.manifest_digest != facts.manifest_digest
        });
        for entry in others {
            if entry.origin_project == facts.origin_project
                && entry.origin_instance == facts.origin_instance
            {
                chain.origin_known = true;
            }
            if predecessor.is_some() && entry.previous_manifest_digest == predecessor {
                chain.fork_with.push(entry.manifest_digest.clone());
            }
        }
        chain.new_chain_head = predecessor.is_none() && chain.origin_known;
    }

    let existing = |state: EntryState| {
        reported_digest.as_deref().is_some_and(|digest| {
            stored
                .iter()
                .any(|entry| entry.state == state && entry.manifest_digest == digest)
        })
    };
    let mut supersedes_pending = false;
    let decision = match report.verdict {
        Verdict::Invalid => Decision::Reject(RejectReason::Invalid),
        _ if predecessor_problem.is_some() => {
            Decision::Reject(predecessor_problem.unwrap_or(RejectReason::PredecessorMissing))
        }
        Verdict::Valid if existing(EntryState::Accepted) => {
            Decision::Duplicate(EntryState::Accepted)
        }
        // Nothing can be filed without its origin and chain fields.
        Verdict::Valid if facts.is_none() => Decision::Reject(RejectReason::ManifestUnreadable),
        Verdict::Valid => {
            // K1 ②: a held copy under the same digest never blocks the valid container.
            supersedes_pending = existing(EntryState::Pending);
            Decision::Accept
        }
        // K1 ①: only "the local trust root is missing" is held; anything else that keeps the
        // verifier from deciding is rejected like `invalid`.
        _ if !summary.only_trust_missing() => {
            Decision::Reject(RejectReason::UnverifiableBeyondTrust)
        }
        _ if existing(EntryState::Pending) => Decision::Duplicate(EntryState::Pending),
        _ if facts.is_none() => Decision::Reject(RejectReason::ManifestUnreadable),
        // The local keyset only grows, so a container accepted under it cannot later lack
        // only trust under the same digest; were it to happen, the copy is held separately
        // rather than overwriting the accepted one.
        _ => Decision::HoldForTrust,
    };
    Ok(Assessment {
        report,
        report_bytes,
        facts,
        context,
        decision,
        chain,
        summary,
        supersedes_pending,
    })
}

/// Runs H1 on `input` (no decision).
///
/// # Errors
/// [`ImportError::Usage`] for an H1 usage error.
pub fn verify(
    input: &ContainerInput,
    keyset: &[KeysetFile],
    previous: Option<ContainerInput>,
) -> Result<Report, ImportError> {
    let mut options = VerifyOptions::new();
    options.keyset = keyset.iter().map(|file| file.bytes.clone()).collect();
    options.previous = previous;
    hyphaweave_verify::verify_container(input.clone(), &options)
        .map_err(|error| ImportError::Usage(format!("verifier: {error}")))
}
