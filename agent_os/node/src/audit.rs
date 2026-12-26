// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Audit segments, format 2: a device's audit chain, signed by that device.
//!
//! ```text
//! "TWAS2" | identity id 48 | device id | device key | created at i64
//!         | count u32 | count * (payload hash 32) | head 32 | signature
//! ```
//!
//! Numbers and links follow from the payload hashes, so they are computed, not read.

use super::identity::text;
use super::state::{HeldHead, Node};
use super::{now_millis, read_file, write_file, Args, NodeResult, ZERO_HEAD};
use std::path::Path;
use traceweave_crypto::encoding::{hex, Reader, Writer};
use traceweave_crypto::policy::purpose;
use traceweave_crypto::sign::{MAX_COMPOSITE_SIGNATURE, MAX_PUBLIC_KEY};
use traceweave_crypto::{KeyUsage, PublicKey};
use traceweave_portable::{AuditChain, KeyStatus};

const MAGIC: &[u8; 5] = b"TWAS2";

struct Segment {
    identity_id: [u8; 48],
    device_id: String,
    device_key: PublicKey,
    created_at: i64,
    chain: AuditChain,
}

impl Segment {
    fn head(&self) -> String {
        self.chain.entries().last().map_or_else(|| ZERO_HEAD.to_string(), |entry| hex(&entry.hash))
    }
}

pub fn command_export(args: &Args) -> NodeResult<String> {
    let node = Node::open_unlocked(Path::new(args.get("dir")?))?;
    let out = args.get("out")?;
    let key = node.device_key()?;
    let entries = node.state.audit.entries();
    let mut writer = Writer::new()
        .raw(MAGIC)
        .raw(node.book()?.id().as_bytes())
        .field(node.device_id.as_bytes())
        .field(key.public().encode())
        .i64(now_millis(args)?)
        .u32(u32::try_from(entries.len()).map_err(text)?);
    for entry in entries {
        writer = writer.raw(&entry.payload_hash);
    }
    let unsigned = writer.raw(&entries.last().map_or([0; 32], |entry| entry.hash)).finish();
    let signature = key.sign(purpose::AUDIT_SEGMENT, &unsigned).map_err(text)?;
    let segment = Writer::new().raw(&unsigned).field(&signature).finish();
    write_file(out, &segment)?;
    Ok(serde_json::json!({
        "out": out,
        "entries": entries.len(),
        "head": node.audit_head(),
        "bytes": segment.len(),
    })
    .to_string())
}

fn parse(bytes: &[u8]) -> NodeResult<Segment> {
    let bad = |error| format!("audit segment: {error}");
    let mut reader = Reader::new(bytes, "audit segment");
    reader.expect(MAGIC).map_err(bad)?;
    let identity_id = reader.array::<48>().map_err(bad)?;
    let device_id = reader.field(64).map_err(bad)?;
    let device_key = PublicKey::decode_for(reader.field(MAX_PUBLIC_KEY).map_err(bad)?, KeyUsage::Device).map_err(bad)?;
    let created_at = reader.i64().map_err(bad)?;
    let count = reader.u32().map_err(bad)?;
    let mut hashes = Vec::new();
    for _ in 0..count {
        hashes.push(reader.array::<32>().map_err(bad)?);
    }
    let head = reader.array::<32>().map_err(bad)?;
    let signed = &bytes[..bytes.len() - reader.remaining()];
    let signature = reader.field(MAX_COMPOSITE_SIGNATURE).map_err(bad)?;
    reader.finish().map_err(bad)?;
    device_key.verify(purpose::AUDIT_SEGMENT, signed, signature).map_err(bad)?;
    let chain = AuditChain::from_payload_hashes(hashes);
    if chain.entries().last().map_or([0; 32], |entry| entry.hash) != head {
        return Err("audit segment: the chain does not lead to its head".to_string());
    }
    let device_id = std::str::from_utf8(device_id).map_err(|_| "audit segment: device id is not text")?.to_string();
    Ok(Segment { identity_id, device_id, device_key, created_at, chain })
}

/// Who signed, according to our log. A device that is or was enrolled is a known witness; its
/// status now is part of the answer.
fn signer(node: &Node, segment: &Segment) -> NodeResult<&'static str> {
    if node.book()?.id().as_bytes() != &segment.identity_id {
        return Err("audit segment belongs to another identity".to_string());
    }
    let (status, device_id) = match node.book()?.key_status(&segment.device_key.id()) {
        KeyStatus::Current { device_id } => ("active", device_id),
        KeyStatus::Retired { device_id } => ("key_replaced", device_id),
        KeyStatus::Revoked { device_id } => ("revoked", device_id),
        KeyStatus::Unknown => return Err("audit segment signer was never enrolled".to_string()),
    };
    if device_id != segment.device_id {
        return Err(format!("audit segment sender mismatch: the key belongs to {device_id}"));
    }
    Ok(status)
}

pub fn command_import(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let segment = parse(&read_file(args.get("in")?)?)?;
    let status = signer(&node, &segment)?;
    if segment.device_id == node.device_id {
        return Err("this audit segment is our own".to_string());
    }
    let new = HeldHead { entries: segment.chain.len() as u64, head: segment.head() };
    let held = node.local.audit_heads.get(&segment.device_id).cloned();
    if let Some(held) = &held {
        let continues = match held.entries.checked_sub(1) {
            None => true,
            Some(index) => usize::try_from(index)
                .ok()
                .and_then(|index| segment.chain.entries().get(index))
                .is_some_and(|entry| hex(&entry.hash) == held.head),
        };
        if !continues {
            return Err(format!(
                "audit segment does not continue the {} entries we hold for {}: it is older, or the device changed its history",
                held.entries, segment.device_id
            ));
        }
    }
    let already = held.as_ref() == Some(&new);
    if !already {
        let record = format!("audit-segment:{}:{}:{}", segment.device_id, new.entries, new.head);
        node.state.audit.append(record.as_bytes());
        node.local.audit_heads.insert(segment.device_id.clone(), new.clone());
        node.save()?;
    }
    Ok(serde_json::json!({
        "device_id": segment.device_id,
        "device_key_id": segment.device_key.id().to_hex(),
        "signer_status": status,
        "created_at": segment.created_at,
        "entries": new.entries,
        "new_entries": new.entries - held.map_or(0, |held| held.entries),
        "head": new.head,
        "already_imported": already,
        "local_audit_entries": node.state.audit.len(),
    })
    .to_string())
}

/// Check a segment. Without `--dir` nothing is known about the signer.
pub fn command_verify(args: &Args) -> NodeResult<String> {
    let segment = parse(&read_file(args.get("in")?)?)?;
    let status = args
        .optional("dir")
        .map(|dir| Node::open_unlocked(Path::new(dir)).and_then(|node| signer(&node, &segment)))
        .transpose()?;
    Ok(serde_json::json!({
        "device_id": segment.device_id,
        "device_key_id": segment.device_key.id().to_hex(),
        "signer_status": status,
        "created_at": segment.created_at,
        "entries": segment.chain.len(),
        "head": segment.head(),
        "chain_verified": true,
    })
    .to_string())
}
