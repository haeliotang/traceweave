// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! `weave-*` commands: take delivery of `weave-record/1` containers (J1b).
//!
//! The node is only the host: verification, the receiving rules and the storage protocol live
//! in `traceweave-weave-import`, which embeds the Hyphaweave H1 verifier. The node supplies the
//! directory lock (`.node.lock`), the storage root `<dir>/weave/` and its audit chain, where
//! every import, trust decision, promotion and new report is one entry (the commit point).
//! Nothing received is projected into memory, tasks or the canonical state (F7).
//!
//! `weave-record/1` is an external format. Its signatures use one classical algorithm that its
//! specification fixes, checked only inside that verifier. A record that verifies is stored as
//! somebody's statement: it grants no authority here, enrols no device and names no key that any
//! other command accepts.
//!
//! The format is retired, because forged containers can verify as `valid`. New ones are taken only
//! with `--accept-retired-format true`. What is stored stays readable without it.
//!
//! Exit codes: 0 accepted (or already accepted) / done; 1 rejected, or a stored report was not
//! reproduced; 2 usage or I/O error, nothing stored; 3 held for trust; 4 accepted but a fork
//! was detected.

use std::path::Path;
use std::process::ExitCode;

use traceweave_crypto::encoding::hex;
use traceweave_crypto::hash::sha256;
use traceweave_weave_import::assess::{Decision, EntryState};
use traceweave_weave_import::port::{FsPort, StoreError};
use traceweave_weave_import::store::{AuditSink, Store};
use traceweave_weave_import::{intake, ImportError, RECORD_FORMAT_WARNING};

use super::{now_millis, Args, Node};

/// The node's audit chain as the import protocol's commit log.
pub(super) struct NodeAudit<'a> {
    pub(super) node: &'a mut Node,
}

impl AuditSink for NodeAudit<'_> {
    fn next_seq(&self) -> u64 {
        self.node.state.audit.len() as u64 + 1
    }

    fn payload_hash(&self, seq: u64) -> Option<[u8; 32]> {
        let index = usize::try_from(seq.checked_sub(1)?).ok()?;
        self.node
            .state
            .audit
            .entries()
            .get(index)
            .map(|entry| entry.payload_hash)
    }

    fn append(&mut self, payload: &[u8]) -> Result<u64, StoreError> {
        let entry = self.node.state.audit.append(payload);
        self.node.save().map_err(StoreError)?;
        Ok(entry.seq)
    }
}

pub(super) struct Failure {
    code: u8,
    message: String,
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Self { code: 2, message }
    }
}

impl From<ImportError> for Failure {
    fn from(error: ImportError) -> Self {
        Self {
            code: 2,
            message: error.to_string(),
        }
    }
}

impl From<StoreError> for Failure {
    fn from(error: StoreError) -> Self {
        Self {
            code: 2,
            message: format!("storage: {error}"),
        }
    }
}

pub(super) type Output = Result<(serde_json::Value, u8), Failure>;

/// Runs a `weave-*` command; `None` for any other command.
pub(super) fn dispatch(args: &Args) -> Option<ExitCode> {
    let result = match args.command.as_str() {
        "weave-import" => command_import(args),
        "weave-trust" => command_trust(args),
        "weave-verify" => command_verify(args),
        "weave-list" => command_list(args),
        _ => return None,
    };
    Some(finish(result))
}

/// Prints the result of a command.
pub(super) fn finish(result: Output) -> ExitCode {
    match result {
        Ok((value, code)) => {
            println!("{}", crate::printable(&value.to_string()));
            ExitCode::from(code)
        }
        Err(failure) => {
            eprintln!("error: {}", crate::printable_text(&failure.message));
            ExitCode::from(failure.code)
        }
    }
}

fn open_store(dir: &Path) -> Result<(Node, Store<FsPort>), Failure> {
    let node = Node::open(dir)?;
    let port = FsPort::open(&dir.join("weave"))?;
    Ok((node, Store::new(port)))
}

/// Asked before anything is opened, so a refusal leaves no trace.
fn accept_retired_format(args: &Args) -> Result<(), Failure> {
    if args.flag("accept-retired-format")? {
        return Ok(());
    }
    Err(format!("refused: {RECORD_FORMAT_WARNING}. To take it all the same: --accept-retired-format true").into())
}

fn command_import(args: &Args) -> Output {
    accept_retired_format(args)?;
    let dir = Path::new(args.get("dir")?);
    let at = now_millis(args)?;
    let (mut node, mut store) = open_store(dir)?;
    let received = intake::open(
        Path::new(args.get("in")?),
        traceweave_weave_import::DEVICE_MAX_CONTAINER_BYTES,
        traceweave_weave_import::DEVICE_MAX_CONTAINER_ENTRIES,
    )?;
    let outcome = store.import(&mut NodeAudit { node: &mut node }, received, at)?;
    let code = match outcome.assessment.decision {
        Decision::Accept if !outcome.assessment.chain.fork_with.is_empty() => 4,
        Decision::Accept | Decision::Duplicate(EntryState::Accepted) => 0,
        Decision::HoldForTrust | Decision::Duplicate(EntryState::Pending) => 3,
        Decision::Reject(_) => 1,
    };
    let mut value = outcome.to_json();
    value["audit_length"] = serde_json::Value::from(node.state.audit.len());
    value["format_warning"] = serde_json::Value::from(RECORD_FORMAT_WARNING);
    Ok((value, code))
}

fn command_trust(args: &Args) -> Output {
    let dir = Path::new(args.get("dir")?);
    let at = now_millis(args)?;
    let (mut node, mut store) = open_store(dir)?;
    let declaration = intake::read_zip(
        Path::new(args.get("declaration")?),
        traceweave_weave_import::DEVICE_MAX_RECORD_BYTES,
    )?;
    let outcome = store.trust(&mut NodeAudit { node: &mut node }, declaration, at)?;
    Ok((
        serde_json::json!({
            "trusted": outcome.key_id,
            "key_type": outcome.key_type,
            "public_key_sha256": outcome.public_key_sha256,
            "declaration_sha256": outcome.declaration_sha256,
            "stored_as": format!("weave/{}", outcome.stored_as),
            "already_present": outcome.already_present,
            "audit_seq": outcome.audit_seq,
            "format_warning": RECORD_FORMAT_WARNING,
            "note": "compare key id and public_key_sha256 with the owner over a separate channel; this trust is device-local and does not migrate",
        }),
        0,
    ))
}

fn command_verify(args: &Args) -> Output {
    let dir = Path::new(args.get("dir")?);
    let at = now_millis(args)?;
    let promote = args.flag("promote")?;
    if promote {
        accept_retired_format(args)?;
    }
    let (mut node, mut store) = open_store(dir)?;
    let outcomes = store.reverify(
        &mut NodeAudit { node: &mut node },
        args.optional("manifest-digest"),
        promote,
        at,
    )?;
    let reproduced = outcomes.iter().all(|outcome| outcome.reproduced());
    Ok((
        serde_json::json!({
            "reproduced": reproduced,
            "containers": outcomes.iter().map(|outcome| outcome.to_json()).collect::<Vec<_>>(),
            "h1_rev": traceweave_weave_import::HYPHAWEAVE_REV,
            "format_warning": RECORD_FORMAT_WARNING,
        }),
        if reproduced { 0 } else { 1 },
    ))
}

fn command_list(args: &Args) -> Output {
    let dir = Path::new(args.get("dir")?);
    let (mut node, mut store) = open_store(dir)?;
    let recovery = store.recover(&mut NodeAudit { node: &mut node })?;
    let mut value = store.list()?;
    value["recovery"] = recovery.to_json();
    compare_audit(&node, &mut value);
    Ok((value, 0))
}

/// Adds the audit chain to a listing and checks that every payload kept in the metadata is the one
/// that the chain has a hash of.
pub(super) fn compare_audit(node: &Node, value: &mut serde_json::Value) {
    value["audit_length"] = serde_json::Value::from(node.state.audit.len());
    let head: Vec<serde_json::Value> = node
        .state
        .audit
        .entries()
        .iter()
        .map(|entry| {
            serde_json::json!({
                "seq": entry.seq,
                "payload_hash": entry.payload_hash.iter().map(|byte| format!("{byte:02x}")).collect::<String>(),
            })
        })
        .collect();
    value["audit_entries"] = serde_json::Value::from(head);
    value["audit_verified"] = serde_json::Value::Bool(node.state.audit.verify());
    // Every weave audit entry's payload text is kept in the weave metadata; the chain keeps only
    // its hash. Recompute and compare so the two cannot drift silently.
    let mut matching = 0u64;
    let mut mismatching = Vec::new();
    for reference in value["audit_refs"].as_array().cloned().unwrap_or_default() {
        let seq = reference["audit"]["seq"].as_u64();
        let payload = reference["audit"]["payload"].as_str().unwrap_or_default();
        let recomputed: String = hex(&sha256(payload.as_bytes()));
        let chained = seq
            .and_then(|seq| {
                node.state
                    .audit
                    .entries()
                    .get(usize::try_from(seq).ok()?.checked_sub(1)?)
            })
            .map(|entry| {
                entry
                    .payload_hash
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect::<String>()
            });
        if chained.as_deref() == Some(recomputed.as_str())
            && reference["audit"]["payload_sha256"].as_str() == Some(recomputed.as_str())
        {
            matching += 1;
        } else {
            mismatching.push(reference);
        }
    }
    value["audit_refs_matching"] = serde_json::Value::from(matching);
    value["audit_refs_mismatching"] = serde_json::Value::from(mismatching);
}
