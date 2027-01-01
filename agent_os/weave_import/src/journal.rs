// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! One transaction at a time over a [`WeavePort`], shared by the stores of both record formats.
//!
//! The protocol is described in [`crate::store`]. The audit entry is the commit point. A store
//! calls [`begin`], writes below the staging directory, calls [`commit`], rebuilds what it derives
//! from the stored files, and calls [`finish`].

use serde_json::{json as j, Value};

use crate::fault;
use crate::port::{StoreError, WeavePort};
use crate::sha256_hex;

/// The in-flight transaction journal.
pub const JOURNAL: &str = ".journal.json";
/// Aborted transactions.
pub const ABORTED_DIR: &str = "aborted";

const JSON_LIMIT: u64 = 16 * 1024 * 1024;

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
            .map(|payload| hyphaweave_verify::digest::sha256(payload))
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
    /// True when something was undone, finished or removed.
    #[must_use]
    pub fn changed(&self) -> bool {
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

/// Traceweave's own JSON, as stored.
pub(crate) fn to_bytes(value: &Value) -> Result<Vec<u8>, StoreError> {
    let mut bytes =
        serde_json::to_vec_pretty(value).map_err(|error| StoreError(format!("encode: {error}")))?;
    bytes.push(b'\n');
    Ok(bytes)
}

/// Reads [`to_bytes`]; `None` when the file does not exist.
pub(crate) fn read_json<P: WeavePort>(port: &P, path: &str) -> Result<Option<Value>, StoreError> {
    match port.read(path, JSON_LIMIT)? {
        Some(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|error| StoreError(format!("{path}: {error}"))),
        None => Ok(None),
    }
}

/// What a metadata file says about its audit entry.
pub(crate) fn audit_record(seq: u64, payload: &str) -> Value {
    j!({
        "seq": seq,
        "payload": payload,
        "payload_sha256": sha256_hex(payload.as_bytes()),
    })
}

fn write_journal<P: WeavePort>(port: &mut P, value: &Value) -> Result<(), StoreError> {
    let bytes = to_bytes(value)?;
    port.write_atomic(JOURNAL, &bytes)
}

/// Starts a transaction: journal first, then the staging directory, whose name is returned.
pub(crate) fn begin<P: WeavePort>(port: &mut P, op: &str) -> Result<String, StoreError> {
    let staging = format!(".txn-{op}.partial");
    write_journal(
        port,
        &j!({
            "format": "traceweave-weave-journal/1",
            "op": op,
            "phase": "staging",
            "staging": staging,
        }),
    )?;
    fault::point("journal");
    port.create_dir_all(&staging)?;
    Ok(staging)
}

/// Makes the staging tree durable, appends the audit entry and applies the renames.
pub(crate) fn commit<P: WeavePort>(
    port: &mut P,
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
    port.sync_tree(staging)?;
    write_journal(
        port,
        &j!({
            "format": "traceweave-weave-journal/1",
            "op": op,
            "phase": "committing",
            "staging": staging,
            "audit_seq": seq,
            "audit_payload": payload,
            "moves": moves.iter().map(|(from, to)| j!([from, to])).collect::<Vec<_>>(),
        }),
    )?;
    fault::point("commit-journal");
    let appended = audit.append(payload.as_bytes())?;
    if appended != seq {
        return Err(StoreError(format!(
            "audit append returned seq {appended}, expected {seq}"
        )));
    }
    fault::point("audit");
    apply_moves(port, moves)?;
    fault::point("moved");
    Ok(())
}

/// Ends a transaction, committed or given up.
pub(crate) fn finish<P: WeavePort>(port: &mut P, staging: &str) -> Result<(), StoreError> {
    port.remove_all(JOURNAL)?;
    port.remove_all(staging)
}

fn apply_moves<P: WeavePort>(port: &mut P, moves: &[(String, String)]) -> Result<(), StoreError> {
    for (from, to) in moves {
        match (port.exists(from)?, port.exists(to)?) {
            (true, false) => port.rename(from, to)?,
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

/// Finishes or undoes an interrupted transaction and removes temporaries. The caller rebuilds
/// what it derives from the files when [`Recovery::changed`].
pub(crate) fn recover<P: WeavePort>(
    port: &mut P,
    audit: &mut dyn AuditSink,
) -> Result<Recovery, StoreError> {
    let mut recovery = Recovery::default();
    if let Some(journal) = read_json(port, JOURNAL)? {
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
                let expected = hyphaweave_verify::digest::sha256(payload.as_bytes());
                if audit.payload_hash(seq) == Some(expected) {
                    if apply_moves(port, &moves).is_ok() {
                        recovery.rolled_forward += 1;
                    } else {
                        let record = format!("{ABORTED_DIR}/{seq}.json");
                        if !port.exists(&record)? {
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
                            port.create_dir_all(ABORTED_DIR)?;
                            port.write_atomic(&record, &bytes)?;
                        }
                        recovery.aborted += 1;
                    }
                } else {
                    recovery.rolled_back += 1;
                }
            }
            _ => recovery.rolled_back += 1,
        }
        port.remove_all(&staging)?;
        port.remove_all(JOURNAL)?;
    }
    for name in port.list("")? {
        if name.starts_with('.') && name.ends_with(".partial") {
            port.remove_all(&name)?;
            recovery.residues_removed += 1;
        }
    }
    Ok(recovery)
}
