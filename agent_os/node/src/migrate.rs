// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! The only place that reads formats this version does not write: `migrate` for old node files,
//! and `import-archive` for memory archives from a phone.
//!
//! Old files prove nothing about who wrote them: their keys and signatures rest on an algorithm
//! this version does not accept alone. So content comes over because the user asked for it, and
//! authority (identity, devices, grants) does not. The old file is only read, never changed.

use super::identity::text;
use super::state::{encode, Node};
use super::{handoff, now_millis, read_file, secrets, Args, NodeResult};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use traceweave_crypto::encoding::{hex, Reader};
use traceweave_crypto::envelope::{self, Unlock, MAX_CONTENT};
use traceweave_crypto::hash::sha256;
use traceweave_crypto::legacy::{self, LegacyFormat};
use traceweave_crypto::policy::purpose;
use traceweave_portable::legacy::{migrate_state, Migrated};
use traceweave_portable::{Clock, SubstrateState, TaskCheckpoint, Version};
use zeroize::Zeroizing;

const ARCHIVE_FORMAT: &str = "com.inceptless.traceweave.memory";
const ARCHIVE_LEGACY_FORMAT: &str = "org.traceform.agentos.memory";
/// Context of the envelope around a phone archive.
const ARCHIVE_CONTEXT: &[u8] = b"TAOS4";
/// The newest data version of the phone app (`MemoryArchive.SCHEMA_VERSION`).
const ARCHIVE_SCHEMA: u64 = 7;
/// Bound for the signature and key fields of old handoffs, which are skipped.
const MAX_OLD_FIELD: usize = 1024;

struct Old {
    format: &'static str,
    signed: bool,
    content: Zeroizing<Vec<u8>>,
}

fn is_archive(bytes: &[u8]) -> bool {
    bytes.starts_with(b"TAOS")
}

/// Recognise an old file, check its layout byte by byte, and decrypt it if it is encrypted.
fn open_old(args: &Args, bytes: &[u8]) -> NodeResult<Old> {
    let bad = |error| format!("old file: {error}");
    if envelope::is_envelope(bytes) {
        return Err("this file is in the current format; nothing to migrate".to_string());
    }
    if bytes.first() == Some(&b'{') {
        return Ok(Old { format: "state", signed: false, content: Zeroizing::new(bytes.to_vec()) });
    }
    let mut reader = Reader::new(bytes, "old file");
    // The salt and nonce, both with a length that has only one legal value.
    let parameters = |reader: &mut Reader| -> NodeResult<([u8; legacy::SALT_LEN], [u8; legacy::NONCE_LEN])> {
        if usize::from(reader.u16().map_err(bad)?) != legacy::SALT_LEN {
            return Err("old file: unexpected salt length".to_string());
        }
        let salt = reader.array().map_err(bad)?;
        if usize::from(reader.u16().map_err(bad)?) != legacy::NONCE_LEN {
            return Err("old file: unexpected nonce length".to_string());
        }
        Ok((salt, reader.array().map_err(bad)?))
    };
    let (name, format) = if is_archive(bytes) {
        reader.expect(b"TAOS").map_err(bad)?;
        ("TAOS", Some(LegacyFormat::Taos))
    } else {
        match &reader.array::<5>().map_err(|_| "not a file of an older version")? {
            b"TWPN1" => ("TWPN1", Some(LegacyFormat::Twpn1)),
            b"TWPN2" => ("TWPN2", Some(LegacyFormat::Twpn2)),
            b"TWPH1" => ("TWPH1", None),
            b"TWPH2" => ("TWPH2", Some(LegacyFormat::Twph2)),
            b"TWPH3" => ("TWPH3", Some(LegacyFormat::Twph3)),
            _ => return Err("not a file of an older version".to_string()),
        }
    };
    let Some(format) = format else {
        reader.i64().map_err(bad)?;
        reader.field(MAX_OLD_FIELD).map_err(bad)?;
        let content = Zeroizing::new(reader.field(MAX_CONTENT).map_err(bad)?.to_vec());
        reader.field(MAX_OLD_FIELD).map_err(bad)?;
        reader.finish().map_err(bad)?;
        return Ok(Old { format: name, signed: true, content });
    };
    let signed = matches!(format, LegacyFormat::Twph2 | LegacyFormat::Twph3);
    let (salt, nonce);
    let (mut aad, ciphertext);
    if format == LegacyFormat::Taos {
        let version = reader.u8().map_err(bad)?;
        // The iteration count is part of the header but not a choice.
        if !(1..=3).contains(&version) || reader.u32().map_err(bad)? != 600_000 {
            return Err(format!("unsupported archive version {version} or key derivation parameters"));
        }
        salt = reader.array().map_err(bad)?;
        nonce = reader.array().map_err(bad)?;
        aad = &bytes[..bytes.len() - reader.remaining()];
        ciphertext = reader.raw(reader.remaining()).map_err(bad)?;
    } else {
        if signed {
            reader.i64().map_err(bad)?;
            reader.field(MAX_OLD_FIELD).map_err(bad)?;
            reader.field(MAX_OLD_FIELD).map_err(bad)?;
        }
        (salt, nonce) = parameters(&mut reader)?;
        aad = &bytes[..bytes.len() - reader.remaining()];
        ciphertext = reader.field(MAX_CONTENT).map_err(bad)?;
        reader.finish().map_err(bad)?;
    }
    if format == LegacyFormat::Twpn1 {
        aad = b"traceweave-portable-node-v1";
    }
    let passphrase = secrets::required(args, "passphrase")?;
    let content = legacy::open(format, &passphrase, &salt, &nonce, aad, ciphertext).map_err(bad)?;
    Ok(Old { format: name, signed, content })
}

/// An untouched node: what init made and nothing else.
fn is_pristine(state: &SubstrateState) -> bool {
    state.memories.is_empty() && state.tasks.is_empty() && state.policies.is_empty() && state.audit.is_empty()
}

pub fn command_migrate(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let at = now_millis(args)?;
    let bytes = read_file(args.get("in")?)?;
    let old = open_old(args, &bytes)?;
    let source = hex(&sha256(&bytes));
    if is_archive(&bytes) {
        let label = phone_label(&node, args)?;
        let state = archive_to_state(&old.content, &label)?;
        let mut merged = import_phone(&mut node, &state, &label, &source, at)?;
        merged["from_format"] = serde_json::json!(old.format);
        merged["note"] = serde_json::json!("read from an old archive; the file was not changed");
        return Ok(merged.to_string());
    }
    let Migrated { mut state, from_version, grants_dropped, identity_dropped } =
        migrate_state(&old.content).map_err(|error| format!("old state: {error}"))?;
    // The old format kept markers for removed policies. Here a marker is a decision made on this
    // node, and none was made.
    state.policies.retain(|name, _| !name.starts_with("policy_unset."));
    let refused = handoff::leave_out_impossible(&mut state, &node.device_id)?;
    let (memories, tasks, policies) = (state.memories.len(), state.tasks.len(), state.policies.len());
    // The migration itself added one entry.
    let audit_entries = state.audit.len() - 1;
    let pristine = is_pristine(&node.state);
    let mut merged = if pristine {
        state.identity = node.state.identity.take();
        node.state = state;
        serde_json::json!({"memories_merged": memories, "tasks_added": tasks, "policies_not_applied": []})
    } else {
        handoff::merge_unsigned(&mut node.state, &state, "migrated", at)?
    };
    merged["records_refused"] = serde_json::json!(&refused);
    node.state.audit.append(format!("migrated:{}:v{from_version}:{source}", old.format).as_bytes());
    node.save()?;
    let mut dropped = vec![format!("{grants_dropped} grants: authorize again what is still needed")];
    if identity_dropped {
        dropped.push("the old identity and its device list: enrol the other devices again with key-request and trust".to_string());
    }
    if old.signed {
        dropped.push("the old signature: it was not checked and proves nothing here".to_string());
    }
    if !refused.is_empty() {
        dropped.push(format!("{} records that cannot be right, listed under records_refused: only the source file has them", refused.len()));
    }
    if !pristine {
        dropped.push(format!("the old audit chain ({audit_entries} entries): this node already has its own"));
    }
    Ok(serde_json::json!({
        "from_format": old.format,
        "from_state_version": from_version,
        "source_sha256": source,
        "source_file": if refused.is_empty() {
            "not changed; keep it as a backup or destroy it, it is weaker protected than the new state"
        } else {
            "not changed; keep it: some of its records are nowhere else. It is weaker protected than the new state"
        },
        "merged": merged,
        "policies_in_source": policies,
        "tasks_need_authorization": true,
        "audit_chain_kept": pristine,
        "dropped": dropped,
        "state_sha256": hex(&sha256(&encode(&node.state)?)),
    })
    .to_string())
}

/// A phone is not in the identity log, so its records carry a label the user chooses. The label
/// must not be the name of a real device: that would let the archive speak for it.
fn phone_label(node: &Node, args: &Args) -> NodeResult<String> {
    let label = args.get("from-device")?;
    let valid = (1..=64).contains(&label.len()) && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    let taken = label == node.device_id || node.state.identity.as_ref().is_some_and(|book| book.device(label).is_some());
    if !valid || taken {
        return Err("--from-device is a label for the phone: letters, digits, - and _, and not the id of an enrolled device".to_string());
    }
    Ok(label.to_string())
}

fn import_phone(node: &mut Node, state: &SubstrateState, label: &str, source: &str, at: i64) -> NodeResult<serde_json::Value> {
    let mut merged = handoff::merge_unsigned(&mut node.state, state, label, at)?;
    node.state.audit.append(format!("phone-archive:{label}:{source}").as_bytes());
    node.save()?;
    merged["from_device"] = serde_json::json!(label);
    merged["memories"] = serde_json::json!(state.live_memory_count());
    merged["tombstones"] = serde_json::json!(state.tombstone_count());
    merged["source_sha256"] = serde_json::json!(source);
    Ok(merged)
}

/// Import a memory archive written by the current phone app. The passphrase is its only proof.
pub fn command_import_archive(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let at = now_millis(args)?;
    let label = phone_label(&node, args)?;
    let bytes = read_file(args.get("in")?)?;
    if is_archive(&bytes) {
        return Err("this archive is from an older app; read it with migrate".to_string());
    }
    if !envelope::is_envelope(&bytes) {
        return Err("not a memory archive".to_string());
    }
    let passphrase = secrets::required(args, "passphrase")?;
    let content = envelope::unseal(Unlock::Passphrase(&passphrase), purpose::SEALED_ARCHIVE, ARCHIVE_CONTEXT, &bytes)
        .map_err(|error| format!("memory archive: {}", text(error)))?;
    let state = archive_to_state(&content, &label)?;
    let (left_out, audit_reason) = stated_by_phone(&content)?;
    let mut report = import_phone(&mut node, &state, &label, &hex(&sha256(&bytes)), at)?;
    report["left_out_by_phone"] = serde_json::json!(left_out);
    report["audit_trail_incomplete_by_phone"] = serde_json::json!(audit_reason);
    Ok(report.to_string())
}

/// Checks the data version and returns what the phone says is missing from the archive, for the user to
/// see: how many damaged records it left out, and why its audit trail is not complete.
fn stated_by_phone(content: &[u8]) -> NodeResult<(u64, Option<String>)> {
    let root: serde_json::Value = serde_json::from_slice(content).map_err(|error| format!("archive JSON: {error}"))?;
    match root.get("schemaVersion").and_then(serde_json::Value::as_u64) {
        Some(ARCHIVE_SCHEMA) => {}
        Some(1..ARCHIVE_SCHEMA) if root.get("omittedRecords").is_none() && root.get("auditReason").is_none() => {}
        Some(1..ARCHIVE_SCHEMA) => return Err("the archive has fields that its data version does not know".to_string()),
        other => return Err(format!("unsupported archive data version: {other:?}")),
    }
    let left_out = match root.get("omittedRecords") {
        None => 0,
        Some(count) => count.as_u64().ok_or("the archive has no valid number of omitted records")?,
    };
    let reason = match root.get("auditReason").map(serde_json::Value::as_str) {
        None => None,
        Some(Some(reason @ ("size_limit" | "rows_unverified" | "anchor_broken"))) => Some(reason.to_string()),
        Some(_) => return Err("the archive gives an unknown reason for its incomplete audit trail".to_string()),
    };
    Ok((left_out, reason))
}

fn archive_task_status(status: &str) -> traceweave_portable::TaskStatus {
    use traceweave_portable::TaskStatus;
    match status {
        "completed" => TaskStatus::Completed,
        "cancelled" => TaskStatus::Cancelled,
        "failed" => TaskStatus::Failed,
        _ => TaskStatus::WaitingForUser,
    }
}

/// Convert the content of a phone archive into a state. The archive has no vector clocks,
/// so each live memory receives a synthetic initial clock `{device: 1}` and each tombstone
/// `{device: 2}`; that ordering makes deletion win without inventing merge history.
fn archive_to_state(plaintext: &[u8], from_device: &str) -> NodeResult<SubstrateState> {
    let root: serde_json::Value =
        serde_json::from_slice(plaintext).map_err(|error| format!("archive JSON: {error}"))?;
    let format = root.get("format").and_then(serde_json::Value::as_str).unwrap_or("");
    if format != ARCHIVE_FORMAT && format != ARCHIVE_LEGACY_FORMAT {
        return Err(format!("unsupported archive format: {format}"));
    }

    let mut tombstoned: BTreeSet<String> = BTreeSet::new();
    let mut task_tombstones: BTreeSet<String> = BTreeSet::new();
    if let Some(tombstones) = root.get("tombstones").and_then(serde_json::Value::as_array) {
        for tombstone in tombstones {
            let entity = tombstone.get("entityType").and_then(serde_json::Value::as_str);
            let Some(id) = tombstone.get("entityId").and_then(serde_json::Value::as_str) else { continue };
            match entity {
                Some("memory") => {
                    tombstoned.insert(id.to_string());
                }
                Some("task") => {
                    task_tombstones.insert(id.to_string());
                }
                _ => {}
            }
        }
    }

    let mut state = SubstrateState::new();
    let clock = |counter: u64| {
        let mut clock = BTreeMap::new();
        clock.insert(from_device.to_string(), counter);
        Clock(clock)
    };

    if let Some(memories) = root.get("memories").and_then(serde_json::Value::as_array) {
        for memory in memories {
            let Some(id) = memory.get("id").and_then(serde_json::Value::as_str) else { continue };
            if tombstoned.contains(id) {
                continue;
            }
            let content = memory.get("content").and_then(serde_json::Value::as_str).unwrap_or("");
            state
                .merge_memory(
                    id,
                    &[Version { clock: clock(1), value: Some(content.to_string()) }],
                )
                .map_err(|error| format!("archive memory {id}: {error}"))?;
        }
    }
    for id in &tombstoned {
        state
            .merge_memory(id, &[Version { clock: clock(2), value: None }])
            .map_err(|error| format!("archive tombstone {id}: {error}"))?;
    }

    if let Some(tasks) = root.get("tasks").and_then(serde_json::Value::as_array) {
        for (index, task) in tasks.iter().enumerate() {
            let Some(id) = task.get("id").and_then(serde_json::Value::as_str) else { continue };
            if task_tombstones.contains(id) {
                continue;
            }
            let title = task.get("title").and_then(serde_json::Value::as_str).unwrap_or("");
            let status = task.get("status").and_then(serde_json::Value::as_str).unwrap_or("");
            let mut checkpoint = TaskCheckpoint::new(id, title, Vec::new());
            checkpoint.task_id = id.to_string();
            checkpoint.status = archive_task_status(status);
            checkpoint.needs_authorization = true;
            checkpoint.updated_at = index as i64;
            state.put_task(checkpoint).map_err(|error| format!("archive task {id}: {error}"))?;
        }
    }
    Ok(state)
}
