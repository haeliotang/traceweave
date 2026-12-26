// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Handoffs, format 4: one device gives its state to one other device, or to a backup.
//!
//! The content is signed by the sender and names the recipient. A file is that content inside a
//! passphrase envelope. Content travels bare only inside the authenticated channel of `net.rs`.

use super::files;
use super::identity::{adoption_json, log_json, text, trust_name};
use super::state::{encode, Node};
use super::{
    now_millis, policies_digest, read_file, secrets, system_now, write_file, Args, NodeResult, ZERO_HEAD,
};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use traceweave_crypto::encoding::{hex, Reader, Writer};
use traceweave_crypto::envelope::{self, Unlock, MAX_CONTENT};
use traceweave_crypto::hash::sha256;
use traceweave_crypto::policy::purpose;
use traceweave_crypto::sign::{MAX_COMPOSITE_SIGNATURE, MAX_PUBLIC_KEY};
use traceweave_crypto::{KeyId, KeyUsage, PublicKey};
use traceweave_portable::state::{MAX_STATE_BYTES, RESERVED_STATE_BYTES};
use traceweave_portable::{AuditChain, Clock, ConflictRecord, KeyStatus, StepStatus, SubstrateState, TaskCheckpoint, Trust, Version};
use zeroize::Zeroizing;

pub const FORMAT: &str = "TWPH4";
/// The recipient field of a backup.
const BACKUP: [u8; 48] = [0; 48];
pub const FUTURE_SKEW_MS: i64 = 120_000;

pub struct Handoff {
    identity_id: [u8; 48],
    pub sender_id: String,
    pub sender_key: PublicKey,
    recipient: [u8; 48],
    pub sequence: u64,
    pub created_at: i64,
    pub state: SubstrateState,
    state_sha256: String,
}

/// Our state, signed for `recipient`, or for a backup.
pub fn content(node: &Node, recipient: Option<&KeyId>, at: i64) -> NodeResult<Zeroizing<Vec<u8>>> {
    let key = node.device_key()?;
    let state = Zeroizing::new(encode(&node.state)?);
    let unsigned = Zeroizing::new(
        Writer::new()
            .raw(FORMAT.as_bytes())
            .raw(node.book()?.id().as_bytes())
            .field(node.device_id.as_bytes())
            .field(key.public().encode())
            .raw(recipient.map_or(BACKUP.as_slice(), |id| id.as_bytes()))
            .u64(node.state.audit.len() as u64)
            .i64(at)
            .field(&state)
            .finish(),
    );
    let signature = key.sign(purpose::HANDOFF, &unsigned).map_err(text)?;
    Ok(Zeroizing::new(Writer::new().raw(&unsigned).field(&signature).finish()))
}

/// Decode and check everything a handoff says about itself. Whether its sender is anyone we know
/// is the caller's question.
pub fn parse(content: &[u8]) -> NodeResult<Handoff> {
    let bad = |error| format!("handoff: {error}");
    let mut reader = Reader::new(content, "handoff");
    reader.expect(FORMAT.as_bytes()).map_err(bad)?;
    let identity_id = reader.array::<48>().map_err(bad)?;
    let sender_id = reader.field(64).map_err(bad)?;
    let sender_key = reader.field(MAX_PUBLIC_KEY).map_err(bad)?;
    let recipient = reader.array::<48>().map_err(bad)?;
    let sequence = reader.u64().map_err(bad)?;
    let created_at = reader.i64().map_err(bad)?;
    let state = reader.field(MAX_CONTENT).map_err(bad)?;
    let signed = &content[..content.len() - reader.remaining()];
    let signature = reader.field(MAX_COMPOSITE_SIGNATURE).map_err(bad)?;
    reader.finish().map_err(bad)?;
    let sender_key = PublicKey::decode_for(sender_key, KeyUsage::Device).map_err(bad)?;
    sender_key.verify(purpose::HANDOFF, signed, signature).map_err(bad)?;

    let state_sha256 = hex(&sha256(state));
    let state = SubstrateState::from_bytes(state).map_err(|error| format!("incoming state: {error}"))?;
    if !state.audit.verify() {
        return Err("incoming state: the audit chain does not verify".to_string());
    }
    if state.audit.len() as u64 != sequence {
        return Err("handoff: the sequence does not match the audit chain".to_string());
    }
    match &state.identity {
        Some(book) if book.id().as_bytes() == &identity_id => {}
        _ => return Err("handoff: the state belongs to another identity than the handoff says".to_string()),
    }
    Ok(Handoff {
        identity_id,
        sender_id: std::str::from_utf8(sender_id).map_err(|_| "handoff: sender id is not text")?.to_string(),
        sender_key,
        recipient,
        sequence,
        created_at,
        state,
        state_sha256,
    })
}

pub fn seal(passphrase: &str, content: &[u8]) -> NodeResult<Vec<u8>> {
    envelope::seal(Unlock::Passphrase(passphrase), purpose::SEALED_HANDOFF, FORMAT.as_bytes(), content).map_err(text)
}

fn require_envelope(bytes: &[u8]) -> NodeResult<()> {
    if envelope::is_envelope(bytes) {
        Ok(())
    } else {
        Err("not a sealed handoff; files from older versions are read by migrate".to_string())
    }
}

pub fn unseal(passphrase: &str, bytes: &[u8]) -> NodeResult<Zeroizing<Vec<u8>>> {
    require_envelope(bytes)?;
    envelope::unseal(Unlock::Passphrase(passphrase), purpose::SEALED_HANDOFF, FORMAT.as_bytes(), bytes)
        .map_err(|error| format!("sealed handoff: {error}"))
}

/// What the user expects of a handoff beyond the rules that always hold.
#[derive(Default)]
pub struct Expected<'a> {
    pub device_id: Option<&'a str>,
    pub device_key_id: Option<&'a str>,
    pub identity_id: Option<&'a str>,
    pub audit_head: Option<&'a str>,
    pub policies: Option<&'a str>,
    pub state: Option<&'a str>,
    pub max_age_ms: Option<&'a str>,
    /// Let an incoming task replace a local one with more completed steps.
    pub accept_incoming: bool,
}

impl<'a> Expected<'a> {
    pub fn from_args(args: &'a Args) -> NodeResult<Self> {
        Ok(Self {
            device_id: args.optional("expected-device-id"),
            device_key_id: args.optional("expected-device-key-id"),
            identity_id: args.optional("expected-identity"),
            audit_head: args.optional("expected-audit-head"),
            policies: args.optional("expected-policies-sha256"),
            state: args.optional("expected-state-sha256"),
            max_age_ms: args.optional("max-age-ms"),
            accept_incoming: args.flag("accept-incoming")?,
        })
    }

    fn check(&self, handoff: &Handoff) -> NodeResult<()> {
        let compare = |what: &str, expected: Option<&str>, actual: &str| match expected {
            Some(expected) if expected != actual => Err(format!("handoff {what} mismatch: expected {expected}, got {actual}")),
            _ => Ok(()),
        };
        compare("signer", self.device_id, &handoff.sender_id)?;
        compare("device key", self.device_key_id, &handoff.sender_key.id().to_hex())?;
        compare("identity", self.identity_id, &hex(&handoff.identity_id))?;
        compare("policies", self.policies, &policies_digest(&handoff.state.policies))?;
        let head = handoff.state.audit.entries().last().map_or_else(|| ZERO_HEAD.to_string(), |entry| hex(&entry.hash));
        compare("audit head", self.audit_head, &head)?;
        compare("state", self.state, &handoff.state_sha256)?;
        check_age(handoff.created_at, self.max_age_ms)
    }
}

/// The time is the sender's claim. It can stop an honest old file, not a dishonest one; the
/// sequence does that.
fn check_age(created_at: i64, max_age_ms: Option<&str>) -> NodeResult<()> {
    let now = system_now()?;
    if created_at > now.saturating_add(FUTURE_SKEW_MS) {
        return Err(format!("handoff signed in the future: {created_at} > {now}"));
    }
    if let Some(raw) = max_age_ms {
        let max: i64 = raw.parse().ok().filter(|max| *max >= 0).ok_or("--max-age-ms must be a positive integer")?;
        if created_at < now.saturating_sub(max) {
            return Err(format!("handoff too old: signed at {created_at}, max age {max}ms"));
        }
    }
    Ok(())
}

/// Import signed content addressed to this device. Any error leaves the node as it was.
pub fn import(node: &mut Node, content: &[u8], expected: &Expected) -> NodeResult<serde_json::Value> {
    let handoff = parse(content)?;
    let before = (node.state.clone(), node.local.clone());
    let result = import_parsed(node, &handoff, expected);
    if result.is_err() {
        (node.state, node.local) = before;
    }
    result
}

fn import_parsed(node: &mut Node, handoff: &Handoff, expected: &Expected) -> NodeResult<serde_json::Value> {
    if node.book()?.id().as_bytes() != &handoff.identity_id {
        return Err("handoff belongs to another identity".to_string());
    }
    if handoff.recipient == BACKUP {
        return Err("this is a backup, not a handoff; only recover reads it".to_string());
    }
    if &handoff.recipient != node.device_key_id()?.as_bytes() {
        return Err("handoff is addressed to another device".to_string());
    }
    expected.check(handoff)?;

    // The sender may bring a newer log, but the log must prove itself; only then is the sender
    // looked up in it.
    let incoming_log = handoff.state.identity.as_ref().ok_or("handoff has no identity log")?;
    let (adoption, obsolete) = node.adopt(incoming_log)?;
    let sender = node.book()?.authorize(&handoff.sender_key).map_err(|error| format!("handoff refused: {error}"))?;
    if sender.device_id != handoff.sender_id {
        return Err(format!("handoff sender mismatch: the key belongs to {}", sender.device_id));
    }
    if handoff.sender_id == node.device_id {
        return Err("this handoff was made by this node".to_string());
    }
    if let Some(last) = node.local.handoffs.get(&handoff.sender_id) {
        if handoff.sequence <= *last {
            return Err(format!(
                "handoff is not newer than the last one accepted from {} (sequence {} after {last})",
                handoff.sender_id, handoff.sequence
            ));
        }
    }
    let before = super::state::encode(&node.state)?.len();
    let merged = merge(&mut node.state, handoff, expected.accept_incoming)?;
    node.state.audit.append(format!("imported:{}:{}", handoff.sender_id, handoff.sequence).as_bytes());
    // After the audit entry, because many handoffs without content would fill the space as well.
    let after = super::state::encode(&node.state)?.len();
    if after > before && after > MAX_STATE_BYTES - RESERVED_STATE_BYTES {
        return Err("this handoff would fill the space that is reserved for revocations; nothing was changed. \
A newer identity log can still be taken over with identity-import"
            .to_string());
    }
    node.local.handoffs.insert(handoff.sender_id.clone(), handoff.sequence);
    node.save()?;
    let warning = obsolete.and_then(|key| node.delete_key(&key).err());
    Ok(serde_json::json!({
        "device_id": handoff.sender_id,
        "device_key_id": handoff.sender_key.id().to_hex(),
        "sequence": handoff.sequence,
        "created_at": handoff.created_at,
        "identity_id": hex(&handoff.identity_id),
        "identity_log": adoption_json(adoption),
        "memories_merged": merged.memories,
        "tasks_added": merged.tasks,
        "grants_not_imported": handoff.state.grants.len(),
        "task_conflicts": merged.conflicts,
        "records_refused": merged.refused,
        "policies_not_applied": merged.policies_kept,
        "key_store_warning": warning,
    }))
}

/// Write the records that an import left out to standard error, for commands that do not end and so
/// give no report. The names come from outside: they are escaped, and only the first ones are listed.
pub fn log_refused(report: &serde_json::Value) {
    const LISTED: usize = 20;
    let refused = report["records_refused"].as_array().map_or(&[][..], Vec::as_slice);
    let from = report["device_id"].as_str().unwrap_or_default();
    for record in refused.iter().take(LISTED).filter_map(serde_json::Value::as_str) {
        let _ = writeln!(std::io::stderr(), "handoff from {from:?}: left out {record:?}");
    }
    if refused.len() > LISTED {
        let _ = writeln!(std::io::stderr(), "handoff from {from:?}: left out {} more", refused.len() - LISTED);
    }
}

struct Merged {
    memories: usize,
    tasks: usize,
    conflicts: usize,
    /// Records that were left out, with the reason.
    refused: Vec<String>,
    policies_kept: Vec<String>,
}

/// No node writes or takes over a higher counter.
const MAX_COUNTER: u64 = 1 << 53;

/// The next counter of `actor` for a memory, or None if somebody used it up.
pub fn next_counter(versions: &[Version], actor: &str) -> Option<u64> {
    let last = versions.iter().filter_map(|version| version.clock.0.get(actor).copied()).max().unwrap_or(0);
    last.checked_add(1).filter(|next| *next <= MAX_COUNTER)
}

/// A counter for a deletion when there is no next one. Any value will do, because a deletion always
/// wins, but two versions must not have the same clock.
pub fn unused_counter() -> NodeResult<u64> {
    let random = traceweave_crypto::random::bytes().map_err(text)?;
    Ok(u64::from_le_bytes(random) % MAX_COUNTER + 1)
}

const IMPOSSIBLE_COUNTER: &str = "impossible counter";
const WRONG_STEPS: &str = "its steps are not numbered in order";

fn impossible_counter(versions: &[Version]) -> bool {
    versions.iter().any(|version| version.clock.0.values().any(|counter| *counter > MAX_COUNTER))
}

/// Steps are found by position later, also after an effect has run.
fn wrong_steps(checkpoint: &TaskCheckpoint) -> bool {
    checkpoint.steps.iter().enumerate().any(|(position, step)| step.index as usize != position)
}

/// Take the records out of an old state that a handoff could not bring either, and name them. A
/// deletion stays one, with a clock of `device_id` that is possible: a deleted memory must not return.
pub fn leave_out_impossible(state: &mut SubstrateState, device_id: &str) -> NodeResult<Vec<String>> {
    let deletion = Version { clock: Clock([(device_id.to_string(), unused_counter()?)].into()), value: None };
    let mut refused = Vec::new();
    state.memories.retain(|id, versions| {
        if !impossible_counter(versions) {
            return true;
        }
        if versions.iter().any(|version| version.value.is_none()) {
            *versions = vec![deletion.clone()];
            return true;
        }
        refused.push(format!("memory {id}: {IMPOSSIBLE_COUNTER}"));
        false
    });
    state.tasks.retain(|id, checkpoint| {
        let bad = wrong_steps(checkpoint);
        if bad {
            refused.push(format!("task {id}: {WRONG_STEPS}"));
        }
        !bad
    });
    Ok(refused)
}

fn merge(state: &mut SubstrateState, handoff: &Handoff, accept_incoming: bool) -> NodeResult<Merged> {
    let from = &handoff.sender_id;
    // One bad record must not keep out the others: the sender may be honest and have it from elsewhere.
    let mut refused = Vec::new();
    for (memory_id, versions) in &handoff.state.memories {
        let result = if impossible_counter(versions) {
            Err(IMPOSSIBLE_COUNTER.to_string())
        } else {
            state.merge_memory_from_device(from, memory_id, versions).map(drop).map_err(|error| error.to_string())
        };
        if let Err(reason) = result {
            refused.push(format!("memory {memory_id}: {reason}"));
        }
    }
    let mut merged = merge_tasks(state, &handoff.state, from, handoff.created_at, accept_incoming)?;
    merged.memories = handoff.state.memories.len() - refused.len();
    merged.refused.splice(0..0, refused);
    merged.policies_kept = merge_policies(&mut state.policies, &handoff.state.policies);
    Ok(merged)
}

fn merge_tasks(
    state: &mut SubstrateState,
    incoming: &SubstrateState,
    from: &str,
    created_at: i64,
    accept_incoming: bool,
) -> NodeResult<Merged> {
    let mut merged = Merged { memories: 0, tasks: 0, conflicts: 0, refused: Vec::new(), policies_kept: Vec::new() };
    for (task_id, checkpoint) in &incoming.tasks {
        if wrong_steps(checkpoint) {
            merged.refused.push(format!("task {task_id}: {WRONG_STEPS}"));
            continue;
        }
        if let Some(local) = state.tasks.get_mut(task_id).filter(|local| checkpoint.updated_at <= local.updated_at) {
            // Our copy stays, but what already happened outside is known from now on.
            if local.absorb_effects(checkpoint) {
                local.refresh_status();
                merged.tasks += 1;
            }
            continue;
        }
        let local = state.tasks.get(task_id);
        let mut next = checkpoint.clone();
        if let Some(local) = local {
            let regressions: Vec<u32> = local
                .steps
                .iter()
                .filter(|step| step.status == StepStatus::Completed)
                .filter(|step| {
                    !checkpoint.steps.iter().any(|other| other.index == step.index && other.status == StepStatus::Completed)
                })
                .map(|step| step.index)
                .collect();
            let pending = local.resume_view().effects_needing_reconciliation;
            if !accept_incoming && !regressions.is_empty() {
                return Err(format!(
                    "task {task_id} would regress completed steps {regressions:?}; resolve them or pass --accept-incoming true"
                ));
            }
            if !accept_incoming && !pending.is_empty() {
                return Err(format!(
                    "task {task_id} has unresolved local effects {pending:?}; resolve them or pass --accept-incoming true"
                ));
            }
            next.absorb_effects(local);
            if !regressions.is_empty() {
                next.conflicts.push(ConflictRecord {
                    at: created_at,
                    kind: "regressed_steps".to_string(),
                    steps: regressions.clone(),
                    from_device: from.to_string(),
                    signed_at: created_at,
                    local_updated_at: local.updated_at,
                    incoming_updated_at: checkpoint.updated_at,
                });
                state.audit.append(format!("task-conflict:{task_id}:{regressions:?}").as_bytes());
                merged.conflicts += 1;
            }
        }
        // Authority never travels with the checkpoint: the receiving device must authorize
        // again, even if the sender had already done so.
        next.needs_authorization = true;
        next.refresh_status();
        state.put_task(next).map_err(|error| format!("task {task_id}: {error}"))?;
        merged.tasks += 1;
    }
    Ok(merged)
}

/// Take over incoming policies that make this node stricter. Returns the names left out.
///
/// A handoff never relaxes anything here: a `policy_unset` marker counts only on the node where
/// the user removed the policy, and an allowlist is taken over only where there was none, because
/// a longer allowlist allows more.
fn merge_policies(local: &mut BTreeMap<String, bool>, incoming: &BTreeMap<String, bool>) -> Vec<String> {
    const UNSET: &str = "policy_unset.";
    const ALLOWLISTS: [&str; 2] = ["allow_adapter.", "allow_model."];
    let list_of = |name: &str| ALLOWLISTS.into_iter().find(|list| name.starts_with(list));
    let restricted: BTreeSet<&str> =
        local.iter().filter(|(_, value)| **value).filter_map(|(name, _)| list_of(name)).collect();
    let mut left_out = Vec::new();
    for (name, value) in incoming {
        if local.get(name) == Some(value) {
            continue;
        }
        let relaxes = name.starts_with(UNSET)
            || (*value && list_of(name).is_some_and(|list| restricted.contains(list)));
        let removed_here = local.get(&format!("{UNSET}{name}")) == Some(&true);
        if relaxes || removed_here || (!*value && local.contains_key(name)) {
            left_out.push(name.clone());
        } else {
            local.insert(name.clone(), *value);
        }
    }
    left_out
}

/// Merge content from an old format or a phone archive, for which `from` is only a label.
pub fn merge_unsigned(state: &mut SubstrateState, incoming: &SubstrateState, from: &str, at: i64) -> NodeResult<serde_json::Value> {
    for (memory_id, versions) in &incoming.memories {
        state.merge_memory(memory_id, versions).map_err(|error| format!("merge {memory_id}: {error}"))?;
    }
    let merged = merge_tasks(state, incoming, from, at, false)?;
    let left_out = merge_policies(&mut state.policies, &incoming.policies);
    Ok(serde_json::json!({
        "memories_merged": incoming.memories.len(),
        "tasks_added": merged.tasks,
        "records_refused": merged.refused,
        "policies_not_applied": left_out,
    }))
}

fn describe(node: &Node, file: &str, bytes: &[u8], at: i64) -> NodeResult<String> {
    write_file(file, bytes)?;
    Ok(serde_json::json!({
        "out": file,
        "bytes": bytes.len(),
        "format": FORMAT,
        "sequence": node.state.audit.len(),
        "created_at": at,
        "state_sha256": hex(&sha256(&encode(&node.state)?)),
    })
    .to_string())
}

/// Write a handoff file for one enrolled device.
pub fn command_seal_handoff(args: &Args) -> NodeResult<String> {
    let node = Node::open_unlocked(Path::new(args.get("dir")?))?;
    let at = now_millis(args)?;
    let recipient = recipient(&node, args.get("to")?)?;
    let passphrase = secrets::required(args, "passphrase")?;
    let sealed = seal(&passphrase, &content(&node, Some(&recipient), at)?)?;
    describe(&node, args.get("out")?, &sealed, at)
}

/// The key id of an active device, as our log has it.
pub fn recipient(node: &Node, device_id: &str) -> NodeResult<KeyId> {
    if device_id == node.device_id {
        return Err("a handoff to this node itself makes no sense; use export for a backup".to_string());
    }
    let book = node.book()?;
    match (book.trust(device_id), book.device(device_id)) {
        (Trust::Active, Some(entry)) => Ok(entry.key.id()),
        (trust, _) => Err(format!("{device_id} is not an active device: {}", trust_name(trust))),
    }
}

/// Write a backup. Only `recover`, with the recovery code, reads it.
pub fn command_export(args: &Args) -> NodeResult<String> {
    let node = Node::open_unlocked(Path::new(args.get("dir")?))?;
    let at = now_millis(args)?;
    let passphrase = secrets::required(args, "passphrase")?;
    let sealed = seal(&passphrase, &content(&node, None, at)?)?;
    describe(&node, args.get("out")?, &sealed, at)
}

fn open_file(args: &Args, path: &str) -> NodeResult<Zeroizing<Vec<u8>>> {
    let bytes = read_file(path)?;
    // Before asking for a passphrase that cannot help.
    require_envelope(&bytes)?;
    unseal(&secrets::required(args, "passphrase")?, &bytes)
}

/// The state in a backup. The signature shows that one of the backup's own devices wrote it, no
/// more: what makes a backup ours is the recovery key in its log, which `recover` checks.
pub fn read_backup(args: &Args, path: &str) -> NodeResult<SubstrateState> {
    let handoff = parse(&open_file(args, path)?)?;
    if handoff.recipient != BACKUP {
        return Err("this handoff is addressed to a device; it is not a backup".to_string());
    }
    let book = handoff.state.identity.as_ref().ok_or("the backup has no identity log")?;
    let signer = book.authorize(&handoff.sender_key).map_err(|error| format!("backup signer: {error}"))?;
    if signer.device_id != handoff.sender_id {
        return Err("backup signer: the key belongs to another device".to_string());
    }
    Ok(handoff.state)
}

pub fn command_import_handoff(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let content = open_file(args, args.get("in")?)?;
    Ok(import(&mut node, &content, &Expected::from_args(args)?)?.to_string())
}

/// Check a handoff or backup without a node, and show what is in it.
pub fn command_verify_state(args: &Args) -> NodeResult<String> {
    let handoff = parse(&open_file(args, args.get("in")?)?)?;
    let state = &handoff.state;
    let head = state.audit.entries().last().map(|entry| hex(&entry.hash));
    if let Some(expected) = args.optional("expected-head") {
        let actual = head.as_deref().unwrap_or(ZERO_HEAD);
        if actual != expected {
            return Err(format!("audit head mismatch: expected {expected}, got {actual}"));
        }
    }
    // Without a node there is nobody to vouch for the sender.
    let sender_status = args
        .optional("dir")
        .map(|dir| Node::open_unlocked(Path::new(dir)).and_then(|node| Ok(sender_status(&node, &handoff.sender_key)?.0)))
        .transpose()?;
    Ok(serde_json::json!({
        "format": FORMAT,
        "kind": if handoff.recipient == BACKUP { "backup" } else { "handoff" },
        "recipient_key_id": (handoff.recipient != BACKUP).then(|| hex(&handoff.recipient)),
        "sequence": handoff.sequence,
        "created_at": handoff.created_at,
        "signature_verified": true,
        "sender": {
            "device_id": handoff.sender_id,
            "device_key_id": handoff.sender_key.id().to_hex(),
            "status_in_our_log": sender_status,
        },
        "state_version": state.version,
        "state_sha256": handoff.state_sha256,
        "memories": state.live_memory_count(),
        "tombstones": state.tombstone_count(),
        "tasks": state.tasks.len(),
        "grants": state.grants.len(),
        "policies": state.policies,
        "audit_entries": state.audit.len(),
        "audit_verified": true,
        "audit_head": head,
        "identity": state.identity.as_ref().map(log_json),
        "note": "the signature shows which key wrote this; only a node's own identity log says whether to trust it",
    })
    .to_string())
}

fn sender_status(node: &Node, key: &PublicKey) -> NodeResult<(&'static str, Option<String>)> {
    Ok(match node.book()?.key_status(&key.id()) {
        KeyStatus::Current { device_id } => ("active", Some(device_id)),
        KeyStatus::Retired { device_id } => ("key_replaced", Some(device_id)),
        KeyStatus::Revoked { device_id } => ("revoked", Some(device_id)),
        KeyStatus::Unknown => ("not_enrolled", None),
    })
}

/// Say what an import would do, without doing it.
pub fn command_preview_import(args: &Args) -> NodeResult<String> {
    let mut node = Node::open_unlocked(Path::new(args.get("dir")?))?;
    let handoff = parse(&open_file(args, args.get("in")?)?)?;
    let incoming = &handoff.state;
    if let (true, Some(log)) = (node.book()?.id().as_bytes() == &handoff.identity_id, &incoming.identity) {
        node.adopt(log)?;
    }
    let (status, device_id) = sender_status(&node, &handoff.sender_key)?;
    if args.flag("require-active-signer")? && status != "active" {
        return Err(format!("signer is not active: {}", device_id.as_deref().unwrap_or("not enrolled")));
    }
    let mut memories = [Vec::new(), Vec::new(), Vec::new()];
    for (id, versions) in &incoming.memories {
        if versions.iter().all(|version| version.value.is_none()) {
            if !node.state.is_tombstoned(id) {
                memories[2].push(id);
            }
        } else {
            memories[usize::from(node.state.memories.contains_key(id))].push(id);
        }
    }
    let mut tasks = [Vec::new(), Vec::new()];
    for (id, checkpoint) in &incoming.tasks {
        match node.state.tasks.get(id) {
            None => tasks[0].push(id),
            Some(local) if checkpoint.updated_at > local.updated_at => tasks[1].push(id),
            Some(_) => {}
        }
    }
    let before = node.state.policies.clone();
    let mut policies = before.clone();
    let left_out = merge_policies(&mut policies, &incoming.policies);
    let (added, changed): (Vec<&String>, Vec<&String>) =
        policies.iter().filter(|(name, value)| before.get(*name) != Some(*value)).map(|(name, _)| name).partition(|name| !before.contains_key(*name));
    Ok(serde_json::json!({
        "created_at": handoff.created_at,
        "sequence": handoff.sequence,
        "last_sequence_accepted": node.local.handoffs.get(&handoff.sender_id),
        "addressed_to_this_device": &handoff.recipient == node.device_key_id()?.as_bytes(),
        "signer_device_id": device_id,
        "signer_status": status,
        "signer_would_be_refused": status != "active",
        "identity_id": hex(&handoff.identity_id),
        "identity_matches": node.book()?.id().as_bytes() == &handoff.identity_id,
        "memories_new": memories[0],
        "memories_updated": memories[1],
        "memories_tombstoned": memories[2],
        "tasks_new": tasks[0],
        "tasks_newer": tasks[1],
        "grants_that_would_not_be_imported": incoming.grants.len(),
        "policies": incoming.policies,
        "policies_added": added,
        "policies_changed": changed,
        "policies_not_applied": left_out,
    })
    .to_string())
}

/// Import what other devices left for us in a shared directory.
fn sync_once(node: &mut Node, mailbox: &Path, passphrase: &str, accept_incoming: bool) -> NodeResult<serde_json::Value> {
    // Saves work only: what stops a replay is the sequence in the sealed state.
    let seen_path = node.dir.join("sync-seen.json");
    let mut seen: BTreeSet<String> =
        std::fs::read(&seen_path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
    let mut files: Vec<PathBuf> = std::fs::read_dir(mailbox)
        .map_err(|error| format!("read mailbox: {error}"))?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.is_file() && path.extension().is_some_and(|extension| extension == "twph"))
        .collect();
    files.sort();
    let mut results = Vec::new();
    let mut refused = Vec::new();
    let mut imported = 0;
    for path in files {
        let name = path.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_default();
        if name.starts_with(&format!("{}-to-", node.device_id)) {
            results.push(serde_json::json!({"file": name, "status": "own_handoff"}));
            continue;
        }
        let bytes = match read_file(&path.to_string_lossy()) {
            Ok(bytes) => bytes,
            Err(error) => {
                results.push(serde_json::json!({"file": name, "status": "unreadable", "error": error}));
                continue;
            }
        };
        let digest = hex(&sha256(&bytes));
        if seen.contains(&digest) {
            results.push(serde_json::json!({"file": name, "status": "already_seen"}));
            continue;
        }
        let expected = Expected { accept_incoming, ..Expected::default() };
        match unseal(passphrase, &bytes).and_then(|content| import(node, &content, &expected)) {
            Ok(result) => {
                seen.insert(digest);
                imported += 1;
                log_refused(&result);
                for record in result["records_refused"].as_array().into_iter().flatten() {
                    refused.push(serde_json::json!({"file": name, "record": record}));
                }
                results.push(serde_json::json!({"file": name, "status": "imported", "result": result}));
            }
            Err(error) => results.push(serde_json::json!({"file": name, "status": "refused", "error": error})),
        }
    }
    files::write_atomic(&seen_path, &serde_json::to_vec(&seen).map_err(text)?)
        .map_err(|error| format!("write seen index: {error}"))?;
    Ok(serde_json::json!({
        "mailbox": mailbox.display().to_string(),
        "processed": results.len(),
        "imported": imported,
        "records_refused": refused,
        "results": results,
    }))
}

/// One file for each other active device.
fn publish(node: &Node, mailbox: &Path, passphrase: &str, at: i64) -> NodeResult<usize> {
    let peers: Vec<String> = node
        .book()?
        .devices()
        .filter(|entry| entry.revoked.is_none() && entry.device_id != node.device_id)
        .map(|entry| entry.device_id.clone())
        .collect();
    for peer in &peers {
        let sealed = seal(passphrase, &content(node, Some(&recipient(node, peer)?), at)?)?;
        let name = format!("{}-to-{peer}-{at}-{}.twph", node.device_id, node.state.audit.len());
        files::write_atomic(&mailbox.join(name), &sealed).map_err(|error| format!("publish: {error}"))?;
    }
    Ok(peers.len())
}

pub fn command_sync(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let mailbox = PathBuf::from(args.get("mailbox")?);
    let passphrase = secrets::required(args, "passphrase")?;
    let accept = args.flag("accept-incoming")?;
    let publishing = args.flag("publish")?;
    let watch = args.flag("watch")?;
    let interval: u64 = args.number("interval-seconds", 5)?;
    let max_runs: u64 = args.number("max-runs", 0)?;
    let mut last_published = None;
    let (mut runs, mut imported, mut published) = (0u64, 0u64, 0usize);
    let mut refused = Vec::new();
    loop {
        let mut report = sync_once(&mut node, &mailbox, &passphrase, accept)?;
        imported += report["imported"].as_u64().unwrap_or(0);
        // Only the last report is shown, but a refused record is named in one report alone. A watch
        // without an end never returns; there the lines of `log_refused` are the record.
        if max_runs > 0 {
            refused.extend(report["records_refused"].as_array().into_iter().flatten().cloned());
        }
        // Without the audit chain: every import adds to it, and two watching nodes would answer
        // each other for ever.
        let mut visible = node.state.clone();
        visible.audit = AuditChain::new();
        let digest = sha256(&encode(&visible)?);
        if publishing && last_published != Some(digest) {
            published += publish(&node, &mailbox, &passphrase, now_millis(args)?)?;
            last_published = Some(digest);
        }
        if !watch {
            report["published"] = serde_json::json!(published);
            return Ok(report.to_string());
        }
        runs += 1;
        if max_runs > 0 && runs >= max_runs {
            return Ok(serde_json::json!({
                "runs": runs,
                "imported": imported,
                "records_refused": refused,
                "published": published,
                "last": report
            })
            .to_string());
        }
        std::thread::sleep(std::time::Duration::from_secs(interval));
    }
}
