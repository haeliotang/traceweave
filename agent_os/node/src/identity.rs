// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Commands that create, extend and recover the personal identity.
//!
//! Two kinds of node exist. The owner's node holds the identity key and may change the identity
//! log. Every other node only has its device key, asks to be enrolled with a signed request, and
//! learns the log from the owner.

use super::files::{self, Staged};
use super::keys::StoreChoice;
use super::state::{Config, KeyRef, Node, STATE_FILE};
use super::{handoff, now_millis, read_file, secrets, write_file, Args, NodeResult};
use std::io::Write;
use std::path::{Path, PathBuf};
use traceweave_crypto::encoding::hex;
use traceweave_crypto::policy::Suite;
use traceweave_crypto::recovery::RecoveryCode;
use traceweave_crypto::{KeyUsage, SigningKey};
use traceweave_portable::identity::Statement;
use traceweave_portable::{
    recover_state, Adoption, DeviceKeyRequest, IdentityBook, KeyStatus, RecoveryReason, RotationReason, Trust,
};

pub fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// The key store the user asked for. There is no default: files are a weaker choice and must be
/// a decision.
fn store_choice(args: &Args) -> NodeResult<StoreChoice> {
    let mut choices = Vec::new();
    if args.flag("key-files")? {
        choices.push(StoreChoice::Files);
    }
    if let Some(service) = args.optional("keychain-service") {
        choices.push(StoreChoice::Keychain { service: service.to_string() });
    }
    if let Some(service) = args.optional("secret-service") {
        choices.push(StoreChoice::SecretService { service: service.to_string() });
    }
    if let Some(tag) = args.optional("key-agent-tag") {
        choices.push(StoreChoice::KeyAgent { tag: tag.to_string() });
    }
    let named = |choice: &StoreChoice| match choice {
        StoreChoice::Files => true,
        StoreChoice::Keychain { service: name } | StoreChoice::SecretService { service: name } | StoreChoice::KeyAgent { tag: name } => {
            !name.is_empty() && name.len() <= 200 && !name.contains(char::is_control)
        }
    };
    match choices.len() {
        1 if named(&choices[0]) => Ok(choices.remove(0)),
        1 => Err("the key store name must have 1 to 200 characters".to_string()),
        0 => Err("choose where the keys live: --keychain-service NAME, --key-agent-tag TAG, --secret-service NAME, \
or --key-files true for plain files that anyone with access to the directory can use"
            .to_string()),
        _ => Err("choose one key store only".to_string()),
    }
}

/// Prepare a directory for a new node, or continue an attempt that stopped before its state was
/// written. Anything already there that this command did not make stops it.
fn new_node(args: &Args, identity: Option<&Suite>) -> NodeResult<(Node, Option<SigningKey>)> {
    let choice = store_choice(args)?;
    let dir = PathBuf::from(args.get("dir")?);
    std::fs::create_dir_all(&dir).map_err(|error| format!("create {}: {error}", dir.display()))?;
    let lock = files::lock_directory(&dir)?;
    let config = Config::load(&dir)?;
    if dir.join(STATE_FILE).symlink_metadata().is_ok() {
        return Err(match config {
            Some(_) => format!("{} already initialized", dir.display()),
            None => format!("{} holds a node of an older version; use a new directory, then migrate", dir.display()),
        });
    }
    let config = match config {
        Some(config) if config.key_store == choice => config,
        Some(_) => return Err("an earlier init of this directory chose another key store".to_string()),
        None => {
            for old in ["device.key", "identity.key"] {
                if dir.join(old).exists() {
                    return Err(format!("{} holds {old} of an older version; use a new directory", dir.display()));
                }
            }
            let config = Config::new(choice)?;
            config.save(&dir)?;
            config
        }
    };
    Node::create(&dir, config, lock, identity)
}

/// Show a secret that exists only now, then put the change in force. If it cannot be shown,
/// nothing changes: an identity whose recovery code nobody has seen must not exist.
fn show_then_commit(output: &serde_json::Value, staged: Staged) -> NodeResult<String> {
    let mut stdout = std::io::stdout();
    writeln!(stdout, "{output}")
        .and_then(|()| stdout.flush())
        .map_err(|error| format!("could not show the recovery code; nothing was changed: {error}"))?;
    staged
        .commit()
        .map_err(|error| format!("write state: {error}; the recovery code above is NOT in use, run the command again"))?;
    Ok(String::new())
}

pub fn command_init(args: &Args) -> NodeResult<String> {
    let at = now_millis(args)?;
    if args.flag("join")? {
        let (mut node, _) = new_node(args, None)?;
        node.save()?;
        return Ok(serde_json::json!({
            "initialized": node.dir.display().to_string(),
            "device_id": node.device_id,
            "device_key_id": node.local.device.key_id,
            "identity_id": null,
            "next": "run key-request and have the owner's node trust it",
        })
        .to_string());
    }
    let (mut node, identity) = new_node(args, Some(KeyUsage::Identity.suite()))?;
    let identity = identity.ok_or("no identity key")?;
    let code = RecoveryCode::generate().map_err(text)?;
    let mut book = IdentityBook::genesis(&identity, &code.signing_key().map_err(text)?, at).map_err(text)?;
    let request = DeviceKeyRequest::new(&node.device_id, &node.device_key()?).map_err(text)?;
    book.enroll(&identity, request, at).map_err(text)?;
    node.use_book(book);
    // The audit chain starts empty: genesis is already recorded in the identity log.
    let staged = node.stage()?;
    let output = serde_json::json!({
        "initialized": node.dir.display().to_string(),
        "device_id": node.device_id,
        "device_key_id": node.local.device.key_id,
        "identity_id": node.identity_id_hex(),
        "recovery_code": code.to_text().as_str(),
        "recovery_code_note": "shown once and stored nowhere; write it down and keep it offline",
    });
    show_then_commit(&output, staged)
}

fn read_code(args: &Args) -> NodeResult<SigningKey> {
    let code = secrets::required(args, "recovery-code")?;
    RecoveryCode::parse(&code).and_then(|code| code.signing_key()).map_err(text)
}

fn read_request(path: &str) -> NodeResult<DeviceKeyRequest> {
    let request: DeviceKeyRequest =
        serde_json::from_slice(&read_file(path)?).map_err(|error| format!("device request: {error}"))?;
    request.verify().map_err(|error| format!("device request: {error}"))?;
    Ok(request)
}

fn write_request(path: &str, request: &DeviceKeyRequest) -> NodeResult<()> {
    write_file(path, &serde_json::to_vec_pretty(request).map_err(text)?)
}

/// Write the signed request with which the owner's node enrols this device.
pub fn command_key_request(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let out = args.get("out")?;
    if args.flag("new-device")? {
        let Trust::Revoked { .. } = node.trust() else {
            return Err("--new-device is for a device that was revoked".to_string());
        };
        let (old, old_id) = (node.local.clone(), node.device_id.clone());
        node.become_new_device(None)?;
        node.state.audit.append(format!("new-device-id:{old_id}:{}", node.device_id).as_bytes());
        node.save()?;
        node.settle(&old, &old_id)?;
    }
    let key = node.device_key()?;
    write_request(out, &DeviceKeyRequest::new(&node.device_id, &key).map_err(text)?)?;
    Ok(serde_json::json!({
        "out": out,
        "device_id": node.device_id,
        "device_key_id": node.local.device.key_id,
    })
    .to_string())
}

/// Enrol a device, or replace its key. The user must repeat the key id that the device itself
/// shows; the file alone could come from anyone.
pub fn command_trust(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let at = now_millis(args)?;
    let request = read_request(args.get("request")?)?;
    let key_id = request.verify().map_err(text)?.id().to_hex();
    let confirmed = args
        .get("device-key-id")
        .map_err(|_| format!("the request is for {} with key {key_id}; compare it with the device and repeat it as --device-key-id", request.device_id))?;
    if confirmed != key_id {
        return Err(format!("device key id mismatch: the request has {key_id}"));
    }
    let identity = node.identity_key()?;
    let device_id = request.device_id.clone();
    let mut book = node.book()?.clone();
    let replace = args.flag("replace")?;
    if replace {
        if device_id == node.device_id {
            return Err("use rotate-device-key for this node's own key".to_string());
        }
        book.rotate_device(&identity, request, at).map_err(|error| format!("replace key: {error}"))?;
    } else {
        book.enroll(&identity, request, at).map_err(|error| format!("enroll: {error}"))?;
    }
    node.use_book(book);
    let event = if replace { "device-key-replaced" } else { "trusted" };
    node.state.audit.append(format!("{event}:{device_id}:{key_id}").as_bytes());
    node.save()?;
    Ok(serde_json::json!({"trusted": device_id, "device_key_id": key_id, "replaced": replace, "at": at}).to_string())
}

pub fn command_revoke(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let at = now_millis(args)?;
    let device_id = args.get("device-id")?.to_string();
    let reason = args.get("reason")?.to_string();
    if device_id == node.device_id {
        return Err("this node cannot revoke itself; use another owner node or recover".to_string());
    }
    let identity = node.identity_key()?;
    let mut book = node.book()?.clone();
    book.revoke(&identity, &device_id, &reason, at).map_err(|error| format!("revoke: {error}"))?;
    node.use_book(book);
    node.state.audit.append(format!("revoked:{device_id}").as_bytes());
    node.save()?;
    Ok(serde_json::json!({"revoked": device_id, "at": at, "reason": reason}).to_string())
}

/// Delete a key that a saved change made obsolete. The change holds either way.
fn retire(node: &Node, key: Option<KeyRef>) -> Option<String> {
    key.and_then(|key| node.delete_key(&key).err())
}

pub fn command_rotate_device_key(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let at = now_millis(args)?;
    let request_out = args.optional("request-out");
    if node.local.identity.is_some() == request_out.is_some() {
        return Err(if request_out.is_some() {
            "this node holds the identity key and needs no request".to_string()
        } else {
            "this node cannot sign the change itself: pass --request-out FILE and have the owner's node trust it".to_string()
        });
    }
    if node.trust() != Trust::Active {
        return Err("this device is not active in the identity log".to_string());
    }
    let identity = request_out.is_none().then(|| node.identity_key()).transpose()?;
    // An earlier request may already have been trusted by the owner, so its key is asked for again
    // and never thrown away.
    let (reference, key) = match node.local.next_device.clone() {
        Some(reference) => {
            let key = node.requested_key(&reference)?;
            (reference, key)
        }
        None => node.new_key(KeyUsage::Device, KeyUsage::Device.suite())?,
    };
    let key_id = reference.key_id.clone();
    let request = DeviceKeyRequest::new(&node.device_id, &key).map_err(text)?;
    node.local.next_device = Some(reference);
    let mut obsolete = None;
    if let Some(identity) = &identity {
        let mut book = node.book()?.clone();
        book.rotate_device(identity, request, at).map_err(|error| format!("rotate device key: {error}"))?;
        obsolete = node.use_book(book);
        node.state.audit.append(format!("device-key-rotated:{key_id}").as_bytes());
        node.save()?;
    } else {
        node.state.audit.append(format!("device-key-requested:{key_id}").as_bytes());
        node.save()?;
        write_request(request_out.unwrap_or_default(), &request)?;
    }
    let left: Vec<String> = retire(&node, obsolete).into_iter().collect();
    Ok(serde_json::json!({
        "device_id": node.device_id,
        "device_key_id": key_id,
        "active": identity.is_some(),
        "request": request_out,
        "next": request_out.map(|_| "after the owner's node ran trust --replace, take over its log with identity-import"),
        "key_store_warnings": left,
        "at": at,
    })
    .to_string())
}

pub fn command_rotate_identity_key(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let at = now_millis(args)?;
    let reason = match args.optional("reason").unwrap_or("scheduled") {
        "scheduled" => RotationReason::Scheduled,
        "algorithm-migration" => RotationReason::AlgorithmMigration,
        _ => return Err("--reason must be scheduled or algorithm-migration; after a loss or theft use recover".to_string()),
    };
    let current = node.identity_key()?;
    let suite = next_identity_suite(node.book()?, reason == RotationReason::AlgorithmMigration)?;
    let (reference, key) = node.new_key(KeyUsage::Identity, suite)?;
    let key_id = reference.key_id.clone();
    let mut book = node.book()?.clone();
    book.rotate_identity(&current, &key, reason, at).map_err(|error| format!("rotate identity key: {error}"))?;
    let epoch = book.identity_epoch();
    node.use_book(book);
    let obsolete = node.local.identity.replace(reference);
    node.state.audit.append(format!("identity-key-rotated:{key_id}").as_bytes());
    node.save()?;
    let warnings: Vec<String> = retire(&node, obsolete).into_iter().collect();
    Ok(serde_json::json!({
        "identity_id": node.identity_id_hex(),
        "identity_key_id": key_id,
        "identity_epoch": epoch,
        "identity_suite": suite.name,
        "key_store_warnings": warnings,
        "at": at,
    })
    .to_string())
}

pub fn command_rotate_recovery_key(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let at = now_millis(args)?;
    let current = read_code(args)?;
    let code = RecoveryCode::generate().map_err(text)?;
    let mut book = node.book()?.clone();
    if current.public().id() != book.recovery_key().id() {
        return Err("this is not the current recovery code of this identity".to_string());
    }
    book.rotate_recovery(&current, &code.signing_key().map_err(text)?, at)
        .map_err(|error| format!("rotate recovery key: {error}"))?;
    let epoch = book.recovery_epoch();
    node.use_book(book);
    node.state.audit.append(b"recovery-key-rotated");
    let staged = node.stage()?;
    let output = serde_json::json!({
        "identity_id": node.identity_id_hex(),
        "recovery_epoch": epoch,
        "recovery_code": code.to_text().as_str(),
        "recovery_code_note": "shown once; the old code stops working on every node that learns this change",
        "at": at,
    });
    show_then_commit(&output, staged)
}

/// The identity log for another node. It holds public keys, device ids and signatures.
pub fn command_identity_export(args: &Args) -> NodeResult<String> {
    let node = Node::open_unlocked(Path::new(args.get("dir")?))?;
    let out = args.get("out")?;
    let book = node.book()?;
    write_file(out, &book.canonical_bytes().map_err(text)?)?;
    Ok(serde_json::json!({"out": out, "identity_id": book.id().to_hex(), "records": book.len()}).to_string())
}

pub fn command_identity_import(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let incoming = IdentityBook::from_canonical_bytes(&read_file(args.get("in")?)?)
        .map_err(|error| format!("identity log: {error}"))?;
    let id = incoming.id().to_hex();
    if let Some(expected) = args.optional("identity-id") {
        if expected != id {
            return Err(format!("identity id mismatch: the file has {id}"));
        }
    }
    let mut obsolete = None;
    let result = if node.state.identity.is_some() {
        let (adoption, old_key) = node.adopt(&incoming)?;
        obsolete = old_key;
        adoption
    } else {
        // The first log decides whom this node will believe from now on, so a person confirms it.
        if args.optional("identity-id").is_none() {
            return Err(format!("the file is for identity {id}; compare it with the owner's node and repeat it as --identity-id"));
        }
        match incoming.key_status(&node.device_key_id()?) {
            KeyStatus::Current { device_id } if device_id == node.device_id => {}
            _ => return Err("this identity log does not enrol this device".to_string()),
        }
        let records = incoming.len();
        node.use_book(incoming);
        Adoption::Extended { records }
    };
    if result != Adoption::Unchanged {
        node.state.audit.append(format!("identity-log:{}", hex(node.book()?.head())).as_bytes());
        node.save()?;
    }
    let warnings: Vec<String> = retire(&node, obsolete).into_iter().collect();
    Ok(serde_json::json!({
        "identity_id": id,
        "result": adoption_json(result),
        "device_status": trust_name(node.trust()),
        "key_store_warnings": warnings,
    })
    .to_string())
}

pub fn adoption_json(adoption: Adoption) -> serde_json::Value {
    match adoption {
        Adoption::Unchanged => serde_json::json!({"kind": "unchanged"}),
        Adoption::Extended { records } => serde_json::json!({"kind": "extended", "records": records}),
        Adoption::Recovered { discarded } => serde_json::json!({"kind": "recovered", "discarded": discarded}),
    }
}

pub fn trust_name(trust: Trust) -> &'static str {
    match trust {
        Trust::Active => "active",
        Trust::Revoked { .. } => "revoked",
        Trust::Unknown => "not_enrolled",
    }
}

/// The log in words, for choosing the last good record after a theft.
pub fn log_json(book: &IdentityBook) -> serde_json::Value {
    let records: Vec<serde_json::Value> = book
        .history()
        .map(|(record, at, statement)| {
            let (kind, detail) = match statement {
                Statement::EnrollDevice { device_id, .. } => ("enroll_device", device_id.clone()),
                Statement::RotateDeviceKey { device_id, .. } => ("rotate_device_key", device_id.clone()),
                Statement::RevokeDevice { device_id, reason } => ("revoke_device", format!("{device_id}: {reason}")),
                Statement::RotateIdentityKey { reason, .. } => ("rotate_identity_key", format!("{reason:?}")),
                Statement::RotateRecoveryKey { .. } => ("rotate_recovery_key", String::new()),
                Statement::RecoverIdentity { reason, .. } => ("recover_identity", format!("{reason:?}")),
            };
            serde_json::json!({"record": record, "claimed_at": at, "kind": kind, "detail": detail})
        })
        .collect();
    let devices: Vec<serde_json::Value> = book
        .devices()
        .map(|entry| {
            serde_json::json!({
                "device_id": entry.device_id,
                "device_key_id": entry.key.id().to_hex(),
                "key_epoch": entry.key_epoch,
                "status": trust_name(book.trust(&entry.device_id)),
            })
        })
        .collect();
    serde_json::json!({
        "identity_id": book.id().to_hex(),
        "identity_key_id": book.identity_key().id().to_hex(),
        "identity_suite": KeyUsage::Identity.accept(book.identity_key().suite_id()).map_or("unknown", |suite| suite.name),
        "identity_epoch": book.identity_epoch(),
        "recovery_key_id": book.recovery_key().id().to_hex(),
        "recovery_epoch": book.recovery_epoch(),
        "records": records,
        "devices": devices,
    })
}

pub fn command_identity_log(args: &Args) -> NodeResult<String> {
    Ok(log_json(Node::open_unlocked(Path::new(args.get("dir")?))?.book()?).to_string())
}

pub fn command_key(args: &Args) -> NodeResult<String> {
    let node = Node::open_unlocked(Path::new(args.get("dir")?))?;
    let key = node.device_key()?;
    Ok(serde_json::json!({
        "device_id": node.device_id,
        "device_key": key.public().to_hex(),
        "device_key_id": node.local.device.key_id,
        "device_status": trust_name(node.trust()),
        "identity_id": node.identity_id_hex(),
        "holds_identity_key": node.local.identity.is_some(),
    })
    .to_string())
}

/// The suite of the key after a rotation: the one in use, or a stronger one if `stronger`. Never a
/// weaker one, whatever the first suite of this version is.
fn next_identity_suite(book: &IdentityBook, stronger: bool) -> NodeResult<&'static Suite> {
    let current = book.identity_key().suite_id();
    if !stronger {
        return KeyUsage::Identity.accept(current).map_err(text);
    }
    KeyUsage::Identity.next_suite(current).ok_or_else(|| {
        "this version has no stronger algorithm suite for the identity key than the one in use; install a newer version. \
For a recovery, --accept-same-suite true makes a new key of the same suite, which holds while one of its parts does"
            .to_string()
    })
}

/// Take the identity back with the recovery code: on a new device from a backup (`--in`), or on
/// an existing node.
pub fn command_recover(args: &Args) -> NodeResult<String> {
    let at = now_millis(args)?;
    let reason = match args.get("reason")? {
        "key-lost" => RecoveryReason::KeyLost,
        "key-compromised" => RecoveryReason::KeyCompromised,
        "algorithm-failure" => RecoveryReason::AlgorithmFailure,
        _ => return Err("--reason must be key-lost, key-compromised or algorithm-failure".to_string()),
    };
    let keep = args
        .optional("keep-records")
        .map(|value| value.parse::<usize>().map_err(|_| "--keep-records must be a number".to_string()))
        .transpose()?;
    match (reason, keep) {
        (RecoveryReason::KeyCompromised, None) => {
            return Err("after a theft, --keep-records N names the last record you still trust; \
see identity-log, or verify-state for a backup"
                .to_string());
        }
        (RecoveryReason::KeyCompromised, _) | (_, None) => {}
        _ => return Err("--keep-records belongs to --reason key-compromised".to_string()),
    }
    let expected_id = args.get("identity-id")?;

    // Everything is checked before the first change.
    let backup = args.optional("in").map(|path| handoff::read_backup(args, path)).transpose()?;
    let mut existing = match &backup {
        Some(_) => None,
        None => Some(Node::open(Path::new(args.get("dir")?))?),
    };
    let source = match (&backup, &existing) {
        (Some(state), _) => state,
        (None, Some(node)) => &node.state,
        (None, None) => return Err("nothing to recover".to_string()),
    };
    let book = source.identity.as_ref().ok_or("there is no identity log to recover")?;
    // A new start gets the strongest suite. Neither a backup nor a log cut by --keep-records shows for
    // certain which suite the other nodes have seen, and they refuse a weaker one.
    let suite = KeyUsage::Identity.strongest_suite();
    // The replacement must not rest on the algorithm that failed.
    if reason == RecoveryReason::AlgorithmFailure && !args.flag("accept-same-suite")? {
        next_identity_suite(book, true)?;
    }
    if book.id().to_hex() != expected_id {
        return Err(format!("identity id mismatch: found {}", book.id().to_hex()));
    }
    let mut book = match keep {
        Some(keep) if keep > book.len() => return Err(format!("the log has only {} records", book.len())),
        Some(keep) => book.rewound_to(keep).map_err(text)?,
        None => book.clone(),
    };
    let recovery = read_code(args)?;
    if recovery.public().id() != book.recovery_key().id() {
        return Err("recovery code does not match this identity".to_string());
    }
    let discarded = source.identity.as_ref().map_or(0, IdentityBook::len) - book.len();
    let mut state = recover_state(source);

    let (mut node, identity, old) = match existing.take() {
        Some(mut node) => {
            let old = (node.local.clone(), node.device_id.clone());
            let identity = node.become_new_device(Some(suite))?;
            (node, identity, Some(old))
        }
        None => {
            let (node, identity) = new_node(args, Some(suite))?;
            (node, identity, None)
        }
    };
    let identity = identity.ok_or("no identity key")?;
    let revoked = book.devices().filter(|entry| entry.revoked.is_none()).count();
    book.recover_identity(&recovery, &identity, reason, at).map_err(|error| format!("recover: {error}"))?;
    let request = DeviceKeyRequest::new(&node.device_id, &node.device_key()?).map_err(text)?;
    book.enroll(&identity, request, at).map_err(|error| format!("enroll: {error}"))?;
    let head = state.audit.entries().last().map_or_else(|| "0".repeat(64), |entry| hex(&entry.hash));
    state.audit.append(format!("recovered:{}:{head}", node.device_id).as_bytes());
    state.set_identity(book);
    node.state = state;
    node.save()?;
    let warnings: Vec<String> =
        old.and_then(|(old, old_id)| node.settle(&old, &old_id).err()).into_iter().collect();
    Ok(serde_json::json!({
        "device_id": node.device_id,
        "device_key_id": node.local.device.key_id,
        "identity_id": node.identity_id_hex(),
        "memories": node.state.live_memory_count(),
        "tasks": node.state.tasks.len(),
        "devices_revoked": revoked,
        "identity_suite": suite.name,
        "records_discarded": discarded,
        "grants": node.state.grants.len(),
        "audit_entries": node.state.audit.len(),
        "key_store_warnings": warnings,
        "next": "enrol the other devices again; run rotate-recovery-key if anyone may have seen the code",
    })
    .to_string())
}
