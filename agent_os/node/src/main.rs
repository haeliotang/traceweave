// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! PC-1 reference node: a headless, one-shot host for the portable substrate.
//!
//! It proves that a non-Android operating system can hold the same state, sign with a device
//! key, exchange an encrypted state envelope, and recover after a restart. It is deliberately
//! not a daemon: every command loads the state, does one thing, saves canonical bytes and exits.
//!
//! Research-grade limitations (do not hide them):
//! - keys are software P-256 keys stored as raw seeds in `identity.key` / `device.key` (0600),
//!   not Secure Enclave keys; a real macOS adapter must use the platform key store;
//! - the encrypted envelope uses PBKDF2-HMAC-SHA256 + AES-256-GCM with a passphrase supplied on
//!   the command line (visible in shell history for this prototype);
//! - the identity book is shared out of band; the node trusts only book entries it verified
//!   through `trust`/import commands.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use p256::ecdsa::signature::Signer;
use p256::ecdsa::SigningKey;
use p256::pkcs8::EncodePublicKey;
use sha2::{Digest, Sha256};
mod weave;

use traceweave_portable::{
    fingerprint, authorize, CheckpointStep, Clock, Decision, DeviceEnrollment, DeviceRevocation,
    AuditChain, ConflictRecord, EffectOutcome, Grant, GrantRequest, IdentityBook, StepStatus,
    SubstrateState, TaskCheckpoint, Trust,
    Version, IDENTITY_FORMAT_VERSION, STATE_FORMAT_VERSION,
};

const MAGIC: &[u8; 5] = b"TWPN1";
const HTTP_PROTOCOL_VERSION: u32 = 1;
const AAD: &[u8] = b"traceweave-portable-node-v1";
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 12;
const KDF_ROUNDS: u32 = 100_000;

type NodeResult<T> = Result<T, String>;

#[derive(Debug)]
struct Args {
    command: String,
    flags: BTreeMap<String, String>,
}

impl Args {
    fn parse() -> NodeResult<Self> {
        let mut raw = std::env::args().skip(1);
        let command = raw.next().ok_or("missing command")?;
        let mut flags = BTreeMap::new();
        let rest: Vec<String> = raw.collect();
        let mut index = 0;
        while index < rest.len() {
            let item = rest[index].clone();
            if let Some(name) = item.strip_prefix("--") {
                let value = rest.get(index + 1).cloned().ok_or_else(|| format!("missing value for --{name}"))?;
                flags.insert(name.to_string(), value);
                index += 2;
            } else {
                return Err(format!("unexpected argument: {item}"));
            }
        }
        Ok(Self { command, flags })
    }

    fn get(&self, name: &str) -> NodeResult<&str> {
        self.flags.get(name).map(String::as_str).ok_or_else(|| format!("missing --{name}"))
    }

    fn optional(&self, name: &str) -> Option<&str> {
        self.flags.get(name).map(String::as_str)
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let temp = path.with_extension(format!("tmp.{}", std::process::id()));
    let mut file = fs::File::create(&temp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&temp, path)?;
    #[cfg(unix)]
    {
        if let Some(parent) = path.parent() {
            if let Ok(dir) = fs::File::open(parent) {
                let _ = dir.sync_all();
            }
        }
    }
    Ok(())
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn hex_decode(text: &str) -> NodeResult<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return Err("odd hex length".to_string());
    }
    (0..text.len() / 2)
        .map(|index| u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).map_err(|_| "invalid hex".to_string()))
        .collect()
}

fn now_millis(args: &Args) -> NodeResult<i64> {
    if let Some(at) = args.optional("at") {
        return at.parse::<i64>().map_err(|_| "--at must be unix milliseconds".to_string());
    }
    let elapsed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| "system clock before epoch".to_string())?;
    Ok(elapsed.as_millis() as i64)
}

fn random_bytes<const N: usize>() -> NodeResult<[u8; N]> {
    let mut buffer = [0u8; N];
    getrandom::getrandom(&mut buffer).map_err(|error| format!("rng: {error}"))?;
    Ok(buffer)
}

#[allow(deprecated)]
fn signing_key_from_seed(seed: &[u8]) -> NodeResult<SigningKey> {
    if seed.len() != 32 {
        return Err("key seed must be 32 bytes".to_string());
    }
    SigningKey::from_slice(seed).map_err(|_| "invalid P-256 key".to_string())
}

fn spki(signing: &SigningKey) -> Vec<u8> {
    signing
        .verifying_key()
        .to_public_key_der()
        .expect("SPKI encoding cannot fail for a P-256 key")
        .as_bytes()
        .to_vec()
}

fn verify_der(spki_der: &[u8], message: &[u8], signature_der: &[u8]) -> bool {
    use p256::ecdsa::signature::Verifier;
    use p256::ecdsa::{Signature, VerifyingKey};
    use p256::pkcs8::DecodePublicKey;
    let Ok(key) = VerifyingKey::from_public_key_der(spki_der) else {
        return false;
    };
    let Ok(signature) = Signature::from_der(signature_der) else {
        return false;
    };
    key.verify(message, &signature).is_ok()
}

const KEY_AGENT_MARKER: &str = ".key-agent";
const SECRET_SERVICE_MARKER: &str = ".secret-service";
const SESSIONS_FILE: &str = "sessions.json";

#[derive(serde::Serialize, serde::Deserialize, Clone)]
struct SessionScope {
    capability: String,
    scope: String,
}

#[derive(serde::Serialize, serde::Deserialize, Clone)]
struct AgentSession {
    id: String,
    agent_id: String,
    name: String,
    capabilities: Vec<SessionScope>,
    created_at: i64,
    expires_at: i64,
    revoked: bool,
}

fn load_sessions(dir: &Path) -> NodeResult<Vec<AgentSession>> {
    let path = dir.join(SESSIONS_FILE);
    if !path.exists() {
        return Ok(Vec::new());
    }
    let bytes = fs::read(&path).map_err(|error| format!("read sessions: {error}"))?;
    serde_json::from_slice(&bytes).map_err(|error| format!("sessions.json: {error}"))
}

fn save_sessions(dir: &Path, sessions: &[AgentSession]) -> NodeResult<()> {
    let bytes = serde_json::to_vec_pretty(sessions).map_err(|error| format!("encode sessions: {error}"))?;
    write_private(&dir.join(SESSIONS_FILE), &bytes)
}

fn active_session<'a>(
    sessions: &'a [AgentSession],
    session_id: &str,
    at: i64,
) -> NodeResult<&'a AgentSession> {
    let session = sessions
        .iter()
        .find(|session| session.id == session_id)
        .ok_or_else(|| format!("unknown session: {session_id}"))?;
    if session.revoked {
        return Err(format!("session is revoked: {session_id}"));
    }
    if at > session.expires_at {
        return Err(format!("session expired at {}: {session_id}", session.expires_at));
    }
    Ok(session)
}

fn key_agent_path() -> PathBuf {
    if let Ok(path) = std::env::var("TRACEWEAVE_KEY_AGENT") {
        return PathBuf::from(path);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            let candidate = parent.join("traceweave-key-agent");
            if candidate.exists() {
                return candidate;
            }
            let nested = parent.join("../traceweave-key-agent");
            if nested.exists() {
                return nested;
            }
        }
    }
    PathBuf::from("traceweave-key-agent")
}

fn key_agent_run(args: &[&str]) -> NodeResult<String> {
    let output = std::process::Command::new(key_agent_path())
        .args(args)
        .output()
        .map_err(|error| format!("key agent unavailable: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "key agent {} failed: {}",
            args.first().unwrap_or(&""),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn key_agent_public(tag: &str) -> NodeResult<Vec<u8>> {
    let hex = key_agent_run(&["public", tag])?;
    hex_decode(hex.trim()).map_err(|_| "key agent returned an invalid SPKI".to_string())
}

fn key_agent_create(tag: &str) -> NodeResult<Vec<u8>> {
    let hex = key_agent_run(&["create", tag])?;
    hex_decode(hex.trim()).map_err(|_| "key agent returned an invalid SPKI".to_string())
}

fn key_agent_sign(tag: &str, message: &[u8]) -> NodeResult<Vec<u8>> {
    let hex = key_agent_run(&["sign", tag, &hex_encode(message)])?;
    hex_decode(hex.trim()).map_err(|_| "key agent returned an invalid signature".to_string())
}

/// Where a signing key lives. The agent variant keeps the private key inside the Keychain and
/// only exposes sign/public operations, so the substrate never handles private key bytes.
#[derive(Clone)]
enum NodeKey {
    Software(SigningKey),
    Agent { tag: String, spki: Vec<u8> },
}

impl NodeKey {
    fn public_der(&self) -> Vec<u8> {
        match self {
            NodeKey::Software(key) => spki(key),
            NodeKey::Agent { spki, .. } => spki.clone(),
        }
    }

    fn sign(&self, message: &[u8]) -> NodeResult<Vec<u8>> {
        match self {
            NodeKey::Software(key) => Ok(sign(key, message)),
            NodeKey::Agent { tag, .. } => key_agent_sign(tag, message),
        }
    }

    /// TLS needs the private key; only the software backend can provide it.
    fn pkcs8_der(&self) -> NodeResult<Vec<u8>> {
        use p256::pkcs8::EncodePrivateKey;
        match self {
            NodeKey::Software(key) => key
                .to_pkcs8_der()
                .map(|document| document.as_bytes().to_vec())
                .map_err(|error| format!("pkcs8: {error}")),
            NodeKey::Agent { .. } => Err("TLS requires a software device key".to_string()),
        }
    }
}

fn sign(signing: &SigningKey, message: &[u8]) -> Vec<u8> {
    let signature: p256::ecdsa::Signature = signing.sign(message);
    signature.to_der().as_bytes().to_vec()
}

fn write_private(path: &Path, bytes: &[u8]) -> NodeResult<()> {
    fs::write(path, bytes).map_err(|error| format!("write {}: {error}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let permissions = fs::Permissions::from_mode(0o600);
        fs::set_permissions(path, permissions)
            .map_err(|error| format!("chmod {}: {error}", path.display()))?;
    }
    Ok(())
}

fn load_or_create_seed(path: &Path) -> NodeResult<Vec<u8>> {
    if path.is_file() {
        let seed = fs::read(path).map_err(|error| format!("read {}: {error}", path.display()))?;
        if seed.len() != 32 {
            return Err(format!("{} is not a 32-byte key seed", path.display()));
        }
        return Ok(seed);
    }
    let seed = random_bytes::<32>()?.to_vec();
    write_private(path, &seed)?;
    Ok(seed)
}

const KEYCHAIN_MARKER: &str = ".keychain";
const KEYCHAIN_IDENTITY: &str = "traceweave-identity";
const KEYCHAIN_DEVICE: &str = "traceweave-device";

const HANDOFF_MAGIC: &[u8; 5] = b"TWPH1";
const SEALED_HANDOFF_MAGIC: &[u8; 5] = b"TWPH2";
const SEALED_ARGON2_MAGIC: &[u8; 5] = b"TWPH3";
const HANDOFF_DOMAIN: &[u8] = b"traceweave-portable-handoff-v1";

const ARCHIVE_MAGIC: &[u8; 4] = b"TAOS";
const ARCHIVE_HEADER_BYTES: usize = 4 + 1 + 4 + 16 + 12;
const ARCHIVE_ITERATIONS: u32 = 600_000;
const ARCHIVE_FORMAT: &str = "com.inceptless.traceweave.memory";
const ARCHIVE_LEGACY_FORMAT: &str = "org.traceform.agentos.memory";

/// Decrypt a `MemoryArchive` exported by the Android app. This reads the frozen 0.1.5 archive
/// format; it never changes it.
fn decrypt_archive(passphrase: &str, archive: &[u8]) -> NodeResult<Vec<u8>> {
    if archive.len() < ARCHIVE_HEADER_BYTES + 16 || &archive[..4] != ARCHIVE_MAGIC {
        return Err("not a TAOS memory archive".to_string());
    }
    let version = archive[4];
    if !(1..=3).contains(&version) {
        return Err(format!("unsupported archive encryption version {version}"));
    }
    let iterations = u32::from_be_bytes([archive[5], archive[6], archive[7], archive[8]]);
    if iterations != ARCHIVE_ITERATIONS {
        return Err("unsupported archive key derivation parameters".to_string());
    }
    let salt = &archive[9..25];
    let nonce = &archive[25..37];
    let header = &archive[..ARCHIVE_HEADER_BYTES];
    let ciphertext = &archive[ARCHIVE_HEADER_BYTES..];

    let mut key = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<Sha256>(passphrase.as_bytes(), salt, ARCHIVE_ITERATIONS, &mut key);
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|_| "cipher init".to_string())?;
    cipher
        .decrypt(Nonce::from_slice(nonce), Payload { msg: ciphertext, aad: header })
        .map_err(|_| "wrong passphrase or corrupted archive".to_string())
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

/// Convert a decrypted archive JSON into a canonical v2 state. The archive has no vector clocks,
/// so each live memory receives a synthetic initial clock `{device: 1}` and each tombstone
/// `{device: 2}`; that ordering makes deletion win without inventing merge history.
fn archive_to_state(passphrase: &str, archive: &[u8], from_device: &str) -> NodeResult<SubstrateState> {
    let plaintext = decrypt_archive(passphrase, archive)?;
    let root: serde_json::Value =
        serde_json::from_slice(&plaintext).map_err(|error| format!("archive JSON: {error}"))?;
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

fn merge_incoming(
    node: &mut Node,
    incoming: &SubstrateState,
    from_device: &str,
    signed_at: i64,
    accept_incoming: bool,
) -> NodeResult<(usize, usize, usize, usize)> {
    let identity_book = node.state.identity.clone();
    if let Some(book) = identity_book {
        if !book.can_accept_record(from_device, signed_at) {
            return Err(format!("untrusted device for signed-at {signed_at}: {from_device}"));
        }
    }
    let mut memories = 0usize;
    for (memory_id, versions) in &incoming.memories {
        node.state
            .merge_memory_from_device(from_device, signed_at, memory_id, versions)
            .map_err(|error| format!("merge {memory_id}: {error}"))?;
        memories += 1;
    }
    let mut tasks = 0usize;
    let mut conflicts = 0usize;
    for (task_id, checkpoint) in &incoming.tasks {
        let newer = node
            .state
            .tasks
            .get(task_id)
            .map(|local| checkpoint.updated_at > local.updated_at)
            .unwrap_or(true);
        if newer {
            let mut accepted_conflicts: Vec<ConflictRecord> = Vec::new();
            let regressions: Vec<u32> = node
                .state
                .tasks
                .get(task_id)
                .map(|local| {
                    local
                        .steps
                        .iter()
                        .filter(|step| step.status == StepStatus::Completed)
                        .filter(|step| {
                            checkpoint
                                .steps
                                .iter()
                                .find(|incoming_step| incoming_step.index == step.index)
                                .map(|incoming_step| incoming_step.status != StepStatus::Completed)
                                .unwrap_or(false)
                        })
                        .map(|step| step.index)
                        .collect()
                })
                .unwrap_or_default();
            if !regressions.is_empty() && !accept_incoming {
                return Err(format!(
                    "task {task_id} would regress completed steps {:?}; resolve them or pass --accept-incoming true",
                    regressions
                ));
            }
            if !regressions.is_empty() {
                node.state
                    .audit
                    .append(format!("task-conflict:{task_id}:{regressions:?}").as_bytes());
                accepted_conflicts.push(ConflictRecord {
                    at: signed_at,
                    kind: "regressed_steps".to_string(),
                    steps: regressions,
                    from_device: from_device.to_string(),
                    signed_at,
                    local_updated_at: node.state.tasks.get(task_id).map(|task| task.updated_at).unwrap_or(0),
                    incoming_updated_at: checkpoint.updated_at,
                });
                conflicts += 1;
            }
            if !accept_incoming {
                if let Some(local) = node.state.tasks.get(task_id) {
                    let pending = local.resume_view().effects_needing_reconciliation;
                    if !pending.is_empty() {
                        return Err(format!(
                            "task {task_id} has unresolved local effects {:?}; resolve them or pass --accept-incoming true",
                            pending
                        ));
                    }
                }
            }
            // Authority never travels with the checkpoint: the receiving device must authorize
            // again, even if the sender had already done so.
            let mut local = checkpoint.clone();
            local.conflicts.extend(accepted_conflicts);
            local.needs_authorization = true;
            local.refresh_status();
            node.state.put_task(local).map_err(|error| format!("task {task_id}: {error}"))?;
            tasks += 1;
        }
    }
    // Policies travel with the state and never relax: a true policy wins over a local false.
    for (name, value) in &incoming.policies {
        if *value {
            node.state.policies.insert(name.clone(), true);
        } else {
            node.state.policies.entry(name.clone()).or_insert(false);
        }
    }
    // `policy_unset.<name>` is a tombstone: it removes the named policy and keeps it removed
    // through later true-wins merges until a local policy-set clears the marker.
    let unset: Vec<String> = node
        .state
        .policies
        .iter()
        .filter(|(name, value)| **value && name.starts_with("policy_unset."))
        .map(|(name, _)| name["policy_unset.".len()..].to_string())
        .collect();
    for name in unset {
        node.state.policies.remove(&name);
    }
    // Grants are deliberately not imported: history migrates, authority does not.
    let dropped = incoming.grants.len();
    node.state.audit.append(format!("imported:{from_device}").as_bytes());
    Ok((memories, tasks, dropped, conflicts))
}

fn security(args: &[&str]) -> NodeResult<String> {
    let output = std::process::Command::new("security")
        .args(args)
        .output()
        .map_err(|error| format!("security CLI unavailable: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "security {} failed: {}",
            args.first().unwrap_or(&""),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn secret_tool_path() -> PathBuf {
    std::env::var("TRACEWEAVE_SECRET_TOOL")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("secret-tool"))
}

fn secret_tool(args: &[&str], stdin: Option<&str>) -> NodeResult<String> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut command = Command::new(secret_tool_path());
    command
        .args(args)
        .stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|error| format!("secret-tool unavailable: {error}"))?;
    if let Some(input) = stdin {
        child
            .stdin
            .as_mut()
            .ok_or("secret-tool stdin")?
            .write_all(input.as_bytes())
            .map_err(|error| format!("secret-tool stdin: {error}"))?;
    }
    let output = child.wait_with_output().map_err(|error| format!("secret-tool: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "secret-tool {} failed: {}",
            args.first().unwrap_or(&""),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn secret_store(service: &str, account: &str, seed: &[u8]) -> NodeResult<()> {
    let label = format!("Traceweave {account}");
    let value = format!("{}\n", hex_encode(seed));
    secret_tool(
        &["store", "--label", &label, "service", service, "account", account],
        Some(&value),
    )?;
    Ok(())
}

fn secret_load(service: &str, account: &str) -> NodeResult<Vec<u8>> {
    let hex = secret_tool(&["lookup", "service", service, "account", account], None)?;
    hex_decode(hex.trim()).map_err(|_| "Secret Service item is not a valid key seed".to_string())
}

fn secret_seed(service: &str, account: &str) -> NodeResult<Vec<u8>> {
    match secret_load(service, account) {
        Ok(seed) if seed.len() == 32 => Ok(seed),
        _ => {
            let seed = random_bytes::<32>()?.to_vec();
            secret_store(service, account, &seed)?;
            Ok(seed)
        }
    }
}

fn keychain_store(service: &str, account: &str, seed: &[u8]) -> NodeResult<()> {
    security(&[
        "add-generic-password", "-U",
        "-a", account,
        "-s", service,
        "-w", &hex_encode(seed),
    ])?;
    Ok(())
}

fn keychain_load(service: &str, account: &str) -> NodeResult<Vec<u8>> {
    let hex = security(&["find-generic-password", "-a", account, "-s", service, "-w"])?;
    hex_decode(hex.trim()).map_err(|_| "keychain item is not a valid key seed".to_string())
}

fn keychain_seed(service: &str, account: &str) -> NodeResult<Vec<u8>> {
    match keychain_load(service, account) {
        Ok(seed) if seed.len() == 32 => Ok(seed),
        _ => {
            let seed = random_bytes::<32>()?.to_vec();
            keychain_store(service, account, &seed)?;
            Ok(seed)
        }
    }
}

struct Node {
    dir: PathBuf,
    state: SubstrateState,
    identity: NodeKey,
    device: NodeKey,
    device_id: String,
    _lock: Option<fs::File>,
}

impl Node {
    fn secret_service(dir: &Path) -> Option<String> {
        fs::read_to_string(dir.join(SECRET_SERVICE_MARKER))
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    }

    fn key_agent_tag(dir: &Path) -> Option<String> {
        fs::read_to_string(dir.join(KEY_AGENT_MARKER))
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    }

    fn keychain_service(dir: &Path) -> Option<String> {
        fs::read_to_string(dir.join(KEYCHAIN_MARKER))
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    }

    fn open(dir: &Path) -> NodeResult<Self> {
        let lock = lock_node_directory(dir)?;
        let mut node = Self::open_unlocked(dir)?;
        node._lock = Some(lock);
        Ok(node)
    }

    /// Open without the directory lock for read-only commands (writes are atomic renames).
    fn open_readonly(dir: &Path) -> NodeResult<Self> {
        Self::open_unlocked(dir)
    }

    /// Open without taking the directory lock; the caller must already hold it.
    fn open_unlocked(dir: &Path) -> NodeResult<Self> {
        let (identity, device) = if let Some(tag) = Self::key_agent_tag(dir) {
            let identity = NodeKey::Agent {
                tag: format!("{tag}-identity"),
                spki: key_agent_public(&format!("{tag}-identity"))?,
            };
            let device = NodeKey::Agent {
                tag: format!("{tag}-device"),
                spki: key_agent_public(&format!("{tag}-device"))?,
            };
            (identity, device)
        } else if let Some(service) = Self::secret_service(dir) {
            let identity = NodeKey::Software(signing_key_from_seed(&secret_load(&service, "traceweave-identity")?)?);
            let device = NodeKey::Software(signing_key_from_seed(&secret_load(&service, "traceweave-device")?)?);
            (identity, device)
        } else {
            let (identity_seed, device_seed) = match Self::keychain_service(dir) {
                Some(service) => (
                    keychain_load(&service, KEYCHAIN_IDENTITY)
                        .map_err(|error| format!("keychain identity: {error}"))?,
                    keychain_load(&service, KEYCHAIN_DEVICE)
                        .map_err(|error| format!("keychain device: {error}"))?,
                ),
                None => (
                    fs::read(dir.join("identity.key")).map_err(|_| "missing identity.key; run init".to_string())?,
                    fs::read(dir.join("device.key")).map_err(|_| "missing device.key; run init".to_string())?,
                ),
            };
            (
                NodeKey::Software(signing_key_from_seed(&identity_seed)?),
                NodeKey::Software(signing_key_from_seed(&device_seed)?),
            )
        };
        let device_id = format!("node-{}", &hex_encode(&fingerprint(&device.public_der()))[..16]);
        let bytes = fs::read(dir.join("state.bin")).map_err(|_| "missing state.bin; run init".to_string())?;
        let state = SubstrateState::from_bytes(&bytes).map_err(|error| format!("state: {error}"))?;
        Ok(Self { dir: dir.to_path_buf(), state, identity, device, device_id, _lock: None })
    }

    fn save(&self) -> NodeResult<()> {
        let bytes = self.state.canonical_bytes().map_err(|error| format!("encode: {error}"))?;
        write_atomic(&self.dir.join("state.bin"), &bytes).map_err(|error| format!("write state: {error}"))
    }

    fn fingerprint_hex(&self) -> String {
        hex_encode(&fingerprint(&self.device.public_der()))
    }
}

fn cipher_key(passphrase: &str, salt: &[u8]) -> [u8; 32] {
    let mut key = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<Sha256>(passphrase.as_bytes(), salt, KDF_ROUNDS, &mut key);
    key
}

fn encrypt(passphrase: &str, plaintext: &[u8]) -> NodeResult<Vec<u8>> {
    let salt = random_bytes::<SALT_LEN>()?;
    let nonce_bytes = random_bytes::<NONCE_LEN>()?;
    let key = cipher_key(passphrase, &salt);
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|_| "cipher init".to_string())?;
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(nonce, Payload { msg: plaintext, aad: AAD })
        .map_err(|_| "encryption failed".to_string())?;
    let mut out = Vec::with_capacity(5 + 2 + SALT_LEN + 2 + NONCE_LEN + 4 + ciphertext.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&(SALT_LEN as u16).to_be_bytes());
    out.extend_from_slice(&salt);
    out.extend_from_slice(&(NONCE_LEN as u16).to_be_bytes());
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&(ciphertext.len() as u32).to_be_bytes());
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

fn read_u16(bytes: &[u8], cursor: &mut usize) -> NodeResult<usize> {
    let slice = bytes.get(*cursor..*cursor + 2).ok_or("truncated envelope")?;
    *cursor += 2;
    Ok(u16::from_be_bytes([slice[0], slice[1]]) as usize)
}

fn read_u32(bytes: &[u8], cursor: &mut usize) -> NodeResult<usize> {
    let slice = bytes.get(*cursor..*cursor + 4).ok_or("truncated envelope")?;
    *cursor += 4;
    Ok(u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]) as usize)
}

fn decrypt(passphrase: &str, envelope: &[u8]) -> NodeResult<Vec<u8>> {
    if envelope.len() < 5 + 2 + SALT_LEN + 2 + NONCE_LEN + 4 || &envelope[..5] != MAGIC {
        return Err("not a TWPN1 envelope".to_string());
    }
    let mut cursor = 5;
    let salt_len = read_u16(envelope, &mut cursor)?;
    let salt = envelope.get(cursor..cursor + salt_len).ok_or("truncated salt")?.to_vec();
    cursor += salt_len;
    let nonce_len = read_u16(envelope, &mut cursor)?;
    let nonce = envelope.get(cursor..cursor + nonce_len).ok_or("truncated nonce")?.to_vec();
    cursor += nonce_len;
    let cipher_len = read_u32(envelope, &mut cursor)?;
    let ciphertext = envelope.get(cursor..cursor + cipher_len).ok_or("truncated ciphertext")?;
    let key = cipher_key(passphrase, &salt);
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|_| "cipher init".to_string())?;
    cipher
        .decrypt(Nonce::from_slice(&nonce), Payload { msg: ciphertext, aad: AAD })
        .map_err(|_| "wrong passphrase or corrupted envelope".to_string())
}

const ARGON2_MAGIC: &[u8; 5] = b"TWPN2";

fn argon2_key(passphrase: &str, salt: &[u8]) -> NodeResult<[u8; 32]> {
    use argon2::{Algorithm, Argon2, Params, Version};
    let params = Params::new(19_456, 2, 1, Some(32))
        .map_err(|error| format!("argon2 params: {error}"))?;
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = [0u8; 32];
    argon
        .hash_password_into(passphrase.as_bytes(), salt, &mut key)
        .map_err(|error| format!("argon2: {error}"))?;
    Ok(key)
}

fn encrypt_argon2(passphrase: &str, plaintext: &[u8]) -> NodeResult<Vec<u8>> {
    let salt = random_bytes::<SALT_LEN>()?;
    let nonce_bytes = random_bytes::<NONCE_LEN>()?;
    let key = argon2_key(passphrase, &salt)?;
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|_| "cipher init".to_string())?;
    let mut header = Vec::with_capacity(5 + 2 + SALT_LEN + 2 + NONCE_LEN);
    header.extend_from_slice(ARGON2_MAGIC);
    header.extend_from_slice(&(SALT_LEN as u16).to_be_bytes());
    header.extend_from_slice(&salt);
    header.extend_from_slice(&(NONCE_LEN as u16).to_be_bytes());
    header.extend_from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(Nonce::from_slice(&nonce_bytes), Payload { msg: plaintext, aad: &header })
        .map_err(|_| "encryption failed".to_string())?;
    let mut out = header;
    out.extend_from_slice(&(ciphertext.len() as u32).to_be_bytes());
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

fn decrypt_argon2(passphrase: &str, envelope: &[u8]) -> NodeResult<Vec<u8>> {
    if envelope.len() < 5 + 2 + SALT_LEN + 2 + NONCE_LEN + 4 || &envelope[..5] != ARGON2_MAGIC {
        return Err("not a TWPN2 envelope".to_string());
    }
    let mut cursor = 5;
    let salt_len = read_u16(envelope, &mut cursor)?;
    let salt = envelope.get(cursor..cursor + salt_len).ok_or("truncated salt")?.to_vec();
    cursor += salt_len;
    let nonce_len = read_u16(envelope, &mut cursor)?;
    let nonce = envelope.get(cursor..cursor + nonce_len).ok_or("truncated nonce")?.to_vec();
    cursor += nonce_len;
    let header = envelope[..cursor].to_vec();
    let cipher_len = read_u32(envelope, &mut cursor)?;
    let ciphertext = envelope.get(cursor..cursor + cipher_len).ok_or("truncated ciphertext")?;
    let key = argon2_key(passphrase, &salt)?;
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|_| "cipher init".to_string())?;
    cipher
        .decrypt(Nonce::from_slice(&nonce), Payload { msg: ciphertext, aad: &header })
        .map_err(|_| "wrong passphrase or corrupted envelope".to_string())
}

fn decrypt_any(passphrase: &str, envelope: &[u8]) -> NodeResult<Vec<u8>> {
    if envelope.starts_with(ARGON2_MAGIC) {
        decrypt_argon2(passphrase, envelope)
    } else {
        decrypt(passphrase, envelope)
    }
}

fn enrollment(
    identity: &NodeKey,
    device_pubkey: Vec<u8>,
    device_id: &str,
    at: i64,
) -> NodeResult<DeviceEnrollment> {
    let mut record = DeviceEnrollment {
        version: IDENTITY_FORMAT_VERSION,
        device_id: device_id.to_string(),
        device_pubkey,
        enrolled_at: at,
        signer_pubkey: identity.public_der(),
        signature: Vec::new(),
    };
    record.signature = identity
        .sign(&record.signing_bytes().map_err(|error| format!("payload: {error}"))?)?;
    Ok(record)
}

fn revocation(identity: &NodeKey, device_id: &str, at: i64, reason: &str) -> NodeResult<DeviceRevocation> {
    let mut record = DeviceRevocation {
        version: IDENTITY_FORMAT_VERSION,
        device_id: device_id.to_string(),
        revoked_at: at,
        reason: reason.to_string(),
        signer_pubkey: identity.public_der(),
        signature: Vec::new(),
    };
    record.signature = identity
        .sign(&record.signing_bytes().map_err(|error| format!("payload: {error}"))?)?;
    Ok(record)
}

fn current_identity_book(node: &Node) -> NodeResult<IdentityBook> {
    node.state
        .identity
        .clone()
        .ok_or_else(|| "state has no identity book; run init".to_string())
}

fn ensure_handoff_device_active(
    book: Option<&IdentityBook>,
    device_id: &str,
    signed_at: i64,
) -> NodeResult<()> {
    let book = book.ok_or("handoff device has no identity book")?;
    match book.trust(device_id) {
        Trust::Active => Ok(()),
        // A handoff signed before the revocation is historical data; one signed at or after it is
        // a post-revocation contribution and is refused.
        Trust::Revoked { revoked_at } if signed_at < revoked_at => Ok(()),
        Trust::Revoked { revoked_at } => Err(format!(
            "handoff device is revoked at {revoked_at}: {device_id}"
        )),
        Trust::Unknown => Err(format!("handoff device is not trusted: {device_id}")),
    }
}

fn set_book(node: &mut Node, book: IdentityBook) {
    node.state.set_identity(book);
}

fn task_mut<'a>(node: &'a mut Node, task_id: &str) -> NodeResult<&'a mut TaskCheckpoint> {
    node.state
        .tasks
        .get_mut(task_id)
        .ok_or_else(|| format!("unknown task: {task_id}"))
}

fn adopt_recovered_state(
    node: &mut Node,
    incoming: SubstrateState,
    revoke_others: bool,
    at: i64,
) -> NodeResult<(usize, usize, usize)> {
    let expected = node.identity.public_der();
    let root_matches = incoming
        .identity
        .as_ref()
        .and_then(|book| book.current_root())
        .is_some_and(|root| root.pubkey == expected);
    if !root_matches {
        return Err("recovery secret does not match this backup".to_string());
    }
    let memories = incoming.live_memory_count();
    let tasks = incoming.tasks.len();
    let mut state = incoming;
    state.grants.clear();
    for checkpoint in state.tasks.values_mut() {
        checkpoint.needs_authorization = true;
    }
    let mut book = state.identity.clone().ok_or("backup has no identity book")?;
    let device_id = node.device_id.clone();
    if !book.devices.contains_key(&device_id) {
        let record = enrollment(&node.identity, node.device.public_der(), &device_id, at)?;
        book.enroll(record).map_err(|error| format!("enroll recovered device: {error}"))?;
    }
    let mut revoked = 0usize;
    if revoke_others {
        let others: Vec<String> = book
            .devices
            .values()
            .filter(|entry| entry.device_id != device_id && entry.revoked_at.is_none())
            .map(|entry| entry.device_id.clone())
            .collect();
        for other in others {
            let record = revocation(&node.identity, &other, at, "recovered on a new device")?;
            book.revoke(record).map_err(|error| format!("revoke {other}: {error}"))?;
            revoked += 1;
        }
    }
    state.set_identity(book);
    let backup_head = state
        .audit
        .entries()
        .last()
        .map(|entry| hex_encode(&entry.hash))
        .unwrap_or_else(|| "0".repeat(64));
    state.audit.append(format!("recovered:{device_id}:{backup_head}").as_bytes());
    node.state = state;
    Ok((memories, tasks, revoked))
}

fn command_recover(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let at = now_millis(args)?;
    let bytes = fs::read(args.get("in")?).map_err(|error| format!("read backup: {error}"))?;
    let sealed = bytes.len() >= 5
        && (&bytes[..5] == SEALED_HANDOFF_MAGIC || &bytes[..5] == SEALED_ARGON2_MAGIC);
    let signed_plain = bytes.len() >= 5 && &bytes[..5] == HANDOFF_MAGIC;
    let (plaintext, signed_by) = if sealed {
        let (spki, _at, state) = open_sealed_handoff(&bytes, &require_passphrase(args)?)?;
        (state, Some(spki))
    } else if signed_plain {
        let (spki, _at, state) = open_signed_handoff(&bytes)?;
        (state, Some(spki))
    } else {
        (decrypt_any(&require_passphrase(args)?, &bytes)?, None)
    };
    let incoming = SubstrateState::from_bytes(&plaintext).map_err(|error| format!("backup state: {error}"))?;
    if !incoming.audit.verify() {
        return Err("backup audit chain does not verify".to_string());
    }
    if let Some(spki) = signed_by {
        let device_fingerprint = fingerprint(&spki);
        let entry = incoming
            .identity
            .as_ref()
            .and_then(|book| book.device_for_fingerprint(&device_fingerprint));
        let trusted = match (incoming.identity.as_ref(), entry.as_ref()) {
            (Some(book), Some(entry)) => matches!(book.trust(&entry.device_id), Trust::Active),
            _ => false,
        };
        if !trusted {
            return Err("backup signer is not an active device of the backup".to_string());
        }
    }
    let revoke_others = args.optional("revoke-others") == Some("true");
    let (memories, tasks, revoked) = adopt_recovered_state(&mut node, incoming, revoke_others, at)?;
    node.save()?;
    Ok(serde_json::json!({
        "device_id": node.device_id,
        "memories": memories,
        "tasks": tasks,
        "devices_revoked": revoked,
        "grants": node.state.grants.len(),
        "audit_entries": node.state.audit.len(),
    })
    .to_string())
}

/// Encrypted, device-signed handoff: `TWPH2 | signed_at | spki | sig | salt | nonce | ct`.
/// The DER signature covers `domain || signed_at || state`; the state itself is encrypted with
/// PBKDF2-HMAC-SHA256 (600k, the archive KDF) + AES-256-GCM, and the header is the AAD.
fn token_option(args: &Args) -> NodeResult<Option<String>> {
    let value = if let Some(token) = args.optional("token") {
        Some(token.to_string())
    } else if let Some(name) = args.optional("token-env") {
        Some(std::env::var(name).map_err(|_| format!("environment variable {name} is not set"))?)
    } else if let Some(path) = args.optional("token-file") {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(path).map_err(|error| format!("read token file: {error}"))?.permissions().mode();
            if mode & 0o077 != 0 {
                return Err("token file must not be readable by group or others".to_string());
            }
        }
        Some(fs::read_to_string(path).map_err(|error| format!("read token file: {error}"))?.trim_end_matches(['\r', '\n']).to_string())
    } else if let Some(service) = args.optional("token-keychain") {
        #[cfg(target_os = "macos")]
        {
            let account = args.optional("token-account").unwrap_or("traceweave");
            Some(security(&["find-generic-password", "-s", service, "-a", account, "-w"])?)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = service;
            return Err("--token-keychain is only supported on macOS".to_string());
        }
    } else {
        None
    };
    if let Some(token) = &value {
        if token.len() < 16 {
            return Err("token must be at least 16 characters".to_string());
        }
    }
    Ok(value)
}

fn tokens_option(args: &Args) -> NodeResult<Vec<String>> {
    let mut tokens: Vec<String> = Vec::new();
    if let Some(token) = token_option(args)? {
        tokens.push(token);
    }
    if let Some(list) = args.optional("tokens") {
        for token in list.split(',').map(str::trim).filter(|token| !token.is_empty()) {
            tokens.push(token.to_string());
        }
    }
    if let Some(path) = args.optional("tokens-file") {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(path).map_err(|error| format!("read tokens file: {error}"))?.permissions().mode();
            if mode & 0o077 != 0 {
                return Err("tokens file must not be readable by group or others".to_string());
            }
        }
        let contents = fs::read_to_string(path).map_err(|error| format!("read tokens file: {error}"))?;
        for token in contents.lines().map(str::trim).filter(|line| !line.is_empty()) {
            tokens.push(token.to_string());
        }
    }
    tokens.sort();
    tokens.dedup();
    for token in &tokens {
        if token.len() < 16 {
            return Err("tokens must be at least 16 characters".to_string());
        }
    }
    Ok(tokens)
}

fn labeled_tokens(args: &Args) -> NodeResult<Vec<(String, String, Option<String>)>> {
    let mut pairs = Vec::new();
    for entry in tokens_option(args)? {
        let mut parts = entry.splitn(3, ':');
        let (label, secret, device) = match (parts.next(), parts.next(), parts.next()) {
            (Some(label), Some(secret), device) if !label.is_empty() => {
                (label.to_string(), secret.to_string(), device.map(str::to_string))
            }
            (Some(single), None, None) => ("default".to_string(), single.to_string(), None),
            _ => (String::new(), String::new(), None),
        };
        if label.is_empty() {
            // A plain token (possibly containing ':') falls back to the default label.
            pairs.push(("default".to_string(), entry.clone(), None));
            continue;
        }
        if secret.len() < 16 {
            return Err("tokens must be at least 16 characters".to_string());
        }
        pairs.push((label, secret, device));
    }
    Ok(pairs)
}

fn passphrase_option(args: &Args) -> NodeResult<Option<String>> {
    if let Some(passphrase) = args.optional("passphrase") {
        return Ok(Some(passphrase.to_string()));
    }
    if let Some(name) = args.optional("passphrase-env") {
        let value = std::env::var(name).map_err(|_| format!("environment variable {name} is not set"))?;
        if value.is_empty() {
            return Err(format!("environment variable {name} is empty"));
        }
        return Ok(Some(value));
    }
    if let Some(service) = args.optional("passphrase-keychain") {
        #[cfg(target_os = "macos")]
        {
            let account = args.optional("passphrase-account").unwrap_or("traceweave");
            let value = security(&["find-generic-password", "-s", service, "-a", account, "-w"])?;
            if value.is_empty() {
                return Err("keychain item is empty".to_string());
            }
            return Ok(Some(value));
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = service;
            return Err("--passphrase-keychain is only supported on macOS".to_string());
        }
    }
    if let Some(path) = args.optional("passphrase-file") {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(path).map_err(|error| format!("read passphrase file: {error}"))?.permissions().mode();
            if mode & 0o077 != 0 {
                return Err("passphrase file must not be readable by group or others".to_string());
            }
        }
        let value = fs::read_to_string(path).map_err(|error| format!("read passphrase file: {error}"))?;
        return Ok(Some(value.trim_end_matches(['\r', '\n']).to_string()));
    }
    Ok(None)
}

fn require_passphrase(args: &Args) -> NodeResult<String> {
    passphrase_option(args)?.ok_or_else(|| "missing --passphrase, --passphrase-env or --passphrase-file".to_string())
}

fn signed_handoff_bytes(node: &Node, at: i64) -> NodeResult<Vec<u8>> {
    let state = node.state.canonical_bytes().map_err(|error| format!("encode: {error}"))?;
    let mut message = Vec::with_capacity(HANDOFF_DOMAIN.len() + 8 + state.len());
    message.extend_from_slice(HANDOFF_DOMAIN);
    message.extend_from_slice(&at.to_be_bytes());
    message.extend_from_slice(&state);
    let signature = node.device.sign(&message)?;
    let spki = node.device.public_der();
    let mut envelope = Vec::new();
    envelope.extend_from_slice(HANDOFF_MAGIC);
    envelope.extend_from_slice(&at.to_be_bytes());
    envelope.extend_from_slice(&(spki.len() as u32).to_be_bytes());
    envelope.extend_from_slice(&spki);
    envelope.extend_from_slice(&(state.len() as u32).to_be_bytes());
    envelope.extend_from_slice(&state);
    envelope.extend_from_slice(&(signature.len() as u32).to_be_bytes());
    envelope.extend_from_slice(&signature);
    Ok(envelope)
}

fn sealed_handoff_bytes(node: &Node, passphrase: &str, at: i64) -> NodeResult<Vec<u8>> {
    let state = node.state.canonical_bytes().map_err(|error| format!("encode: {error}"))?;
    let mut message = Vec::with_capacity(HANDOFF_DOMAIN.len() + 8 + state.len());
    message.extend_from_slice(HANDOFF_DOMAIN);
    message.extend_from_slice(&at.to_be_bytes());
    message.extend_from_slice(&state);
    let signature = node.device.sign(&message)?;
    let spki = node.device.public_der();
    let salt = random_bytes::<SALT_LEN>()?;
    let nonce = random_bytes::<NONCE_LEN>()?;
    let mut header = Vec::new();
    header.extend_from_slice(SEALED_ARGON2_MAGIC);
    header.extend_from_slice(&at.to_be_bytes());
    header.extend_from_slice(&(spki.len() as u32).to_be_bytes());
    header.extend_from_slice(&spki);
    header.extend_from_slice(&(signature.len() as u32).to_be_bytes());
    header.extend_from_slice(&signature);
    header.extend_from_slice(&(SALT_LEN as u16).to_be_bytes());
    header.extend_from_slice(&salt);
    header.extend_from_slice(&(NONCE_LEN as u16).to_be_bytes());
    header.extend_from_slice(&nonce);
    let key = argon2_key(passphrase, &salt)?;
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|_| "cipher init".to_string())?;
    let ciphertext = cipher
        .encrypt(Nonce::from_slice(&nonce), Payload { msg: &state, aad: &header })
        .map_err(|_| "encryption failed".to_string())?;
    let mut envelope = header;
    envelope.extend_from_slice(&(ciphertext.len() as u32).to_be_bytes());
    envelope.extend_from_slice(&ciphertext);
    Ok(envelope)
}

fn command_sign_handoff(args: &Args) -> NodeResult<String> {
    let node = Node::open(Path::new(args.get("dir")?))?;
    let out = PathBuf::from(args.get("out")?);
    let at = now_millis(args)?;
    let envelope = signed_handoff_bytes(&node, at)?;
    fs::write(&out, &envelope).map_err(|error| format!("write {}: {error}", out.display()))?;
    Ok(serde_json::json!({
        "out": out.display().to_string(),
        "bytes": envelope.len(),
        "signed_at": at,
        "state_sha256": hex_encode(&Sha256::digest(node.state.canonical_bytes().map_err(|error| format!("encode: {error}"))?)),
    })
    .to_string())
}

fn identity_match_fields(node: &Node, incoming: &SubstrateState) -> (Option<String>, bool) {
    let incoming_root = incoming
        .identity
        .as_ref()
        .and_then(|book| book.current_root())
        .map(|root| fingerprint(&root.pubkey));
    let local_root = fingerprint(&node.identity.public_der());
    let matches = incoming_root.as_ref().map(|root| root == &local_root).unwrap_or(false);
    (incoming_root.map(|root| hex_encode(&root)), matches)
}

fn import_handoff_bytes(
    node: &mut Node,
    bytes: &[u8],
    passphrase: Option<&str>,
    accept_incoming: bool,
    expected_device: Option<&str>,
    expected_device_pubkey: Option<&str>,
    expected_audit_head: Option<&str>,
    expected_identity: Option<&str>,
    max_age_ms: Option<&str>,
    expected_policies: Option<&str>,
) -> NodeResult<serde_json::Value> {
    let sealed = bytes.len() >= 5
        && (&bytes[..5] == SEALED_HANDOFF_MAGIC || &bytes[..5] == SEALED_ARGON2_MAGIC);
    let signed_plain = bytes.len() >= 5 && &bytes[..5] == HANDOFF_MAGIC;
    let (spki, signed_at, state) = if sealed {
        let passphrase = passphrase.ok_or("sealed handoff needs --passphrase")?;
        open_sealed_handoff(bytes, passphrase)?
    } else if signed_plain {
        open_signed_handoff(bytes)?
    } else {
        return Err("not a signed or sealed handoff".to_string());
    };
    ensure_fresh_signed_at(signed_at, max_age_ms)?;
    let device_fingerprint = fingerprint(&spki);
    let identity_book = node.state.identity.clone();
    let device_id = identity_book
        .as_ref()
        .and_then(|book| book.device_for_fingerprint(&device_fingerprint))
        .map(|entry| entry.device_id.clone())
        .ok_or_else(|| format!("handoff device is not enrolled: {}", hex_encode(&device_fingerprint)))?;
    ensure_handoff_device_active(identity_book.as_ref(), &device_id, signed_at)?;
    if let Some(expected) = expected_device {
        if expected != device_id {
            return Err(format!(
                "handoff signer mismatch: expected {expected}, got {device_id}"
            ));
        }
    }
    if let Some(expected) = expected_device_pubkey {
        let actual = hex_encode(&spki);
        if !actual.eq_ignore_ascii_case(expected) {
            return Err(format!("handoff device key mismatch: expected {expected}, got {actual}"));
        }
    }
    let incoming = SubstrateState::from_bytes(&state)
        .map_err(|error| format!("incoming state: {error}"))?;
    if let Some(expected) = expected_identity {
        let root = incoming
            .identity
            .as_ref()
            .and_then(|book| book.current_root())
            .map(|root| hex_encode(&fingerprint(&root.pubkey)));
        if root.as_deref() != Some(expected) {
            return Err(format!(
                "handoff identity mismatch: expected {expected}, got {}",
                root.unwrap_or_else(|| "none".to_string())
            ));
        }
    }
    if let Some(expected) = expected_policies {
        let actual = policies_digest(&incoming.policies);
        if actual != expected {
            return Err(format!(
                "handoff policies mismatch: expected {expected}, got {actual}"
            ));
        }
    }
    if let Some(expected) = expected_audit_head {
        let actual = incoming
            .audit
            .entries()
            .last()
            .map(|entry| hex_encode(&entry.hash))
            .unwrap_or_else(|| "0".repeat(64));
        if !actual.eq_ignore_ascii_case(expected) {
            return Err(format!(
                "handoff audit head mismatch: expected {expected}, got {actual}"
            ));
        }
    }
    let incoming_root = incoming
        .identity
        .as_ref()
        .and_then(|book| book.current_root())
        .map(|root| fingerprint(&root.pubkey));
    let local_root = fingerprint(&node.identity.public_der());
    let identity_matches = incoming_root.as_ref().map(|root| root == &local_root).unwrap_or(false);
    let (memories, tasks, dropped, conflicts) =
        merge_incoming(node, &incoming, &device_id, signed_at, accept_incoming)?;
    node.save()?;
    Ok(serde_json::json!({
        "device_id": device_id,
        "signed_at": signed_at,
        "identity_fingerprint": incoming_root.map(|root| hex_encode(&root)),
        "identity_matches": identity_matches,
        "memories_merged": memories,
        "tasks_added": tasks,
        "grants_not_imported": dropped,
        "task_conflicts": conflicts,
    }))
}

/// Import signed/sealed handoffs from a mailbox directory once (dedup by file hash).
fn sync_once(
    node: &mut Node,
    mailbox: &Path,
    passphrase: Option<&str>,
    accept: bool,
) -> NodeResult<serde_json::Value> {
    let seen_path = node.dir.join("sync-seen.json");
    let mut seen: Vec<String> = if seen_path.exists() {
        serde_json::from_slice(&fs::read(&seen_path).map_err(|error| format!("read seen index: {error}"))?)
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let mut results = Vec::new();
    let mut entries: Vec<PathBuf> = fs::read_dir(mailbox)
        .map_err(|error| format!("read mailbox: {error}"))?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.is_file() && path.extension().map(|ext| ext == "twph" || ext == "twph3").unwrap_or(false))
        .collect();
    entries.sort();
    for path in entries {
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) => {
                results.push(serde_json::json!({"file": path.file_name().and_then(|n| n.to_str()), "status": "unreadable", "error": error.to_string()}));
                continue;
            }
        };
        if path
            .file_name()
            .map(|name| name.to_string_lossy().starts_with(&node.device_id))
            .unwrap_or(false)
        {
            results.push(serde_json::json!({"file": path.file_name().and_then(|n| n.to_str()), "status": "own_handoff"}));
            continue;
        }
        let digest = hex_encode(&Sha256::digest(&bytes));
        if seen.contains(&digest) {
            results.push(serde_json::json!({"file": path.file_name().and_then(|n| n.to_str()), "status": "already_seen"}));
            continue;
        }
        match import_handoff_bytes(node, &bytes, passphrase, accept, None, None, None, None, None, None) {
            Ok(imported) => {
                seen.push(digest);
                results.push(serde_json::json!({"file": path.file_name().and_then(|n| n.to_str()), "status": "imported", "result": imported}));
            }
            Err(error) => {
                results.push(serde_json::json!({"file": path.file_name().and_then(|n| n.to_str()), "status": "refused", "error": error}));
            }
        }
    }
    write_atomic(&seen_path, &serde_json::to_vec_pretty(&seen).map_err(|error| format!("seen: {error}"))?)
        .map_err(|error| format!("write seen index: {error}"))?;
    let imported = results.iter().filter(|row| row["status"] == "imported").count();
    Ok(serde_json::json!({
        "mailbox": mailbox.display().to_string(),
        "processed": results.len(),
        "imported": imported,
        "results": results,
    }))
}

fn command_sync(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let mailbox = PathBuf::from(args.get("mailbox")?);
    let passphrase = passphrase_option(args)?;
    let passphrase = passphrase.as_deref();
    let accept = args.optional("accept-incoming") == Some("true");
    let watch = args.optional("watch") == Some("true");
    let publish = args.optional("publish") == Some("true");
    let mut last_published: Option<[u8; 32]> = None;
    let mut published = 0usize;
    let publish_now = |node: &Node, last: &mut Option<[u8; 32]>, published: &mut usize| -> NodeResult<()> {
        let state = node.state.canonical_bytes().map_err(|error| format!("encode: {error}"))?;
        let digest: [u8; 32] = Sha256::digest(&state).into();
        if *last == Some(digest) {
            return Ok(());
        }
        let at = now_millis(args)?;
        let (bytes, extension) = match passphrase {
            Some(passphrase) => (sealed_handoff_bytes(node, passphrase, at)?, "twph3"),
            None => (signed_handoff_bytes(node, at)?, "twph"),
        };
        let name = format!("{}-{at}.{extension}", node.device_id);
        fs::write(mailbox.join(name), bytes).map_err(|error| format!("publish: {error}"))?;
        *last = Some(digest);
        *published += 1;
        Ok(())
    };
    if !watch {
        let report = sync_once(&mut node, &mailbox, passphrase, accept)?;
        if publish {
            publish_now(&node, &mut last_published, &mut published)?;
        }
        let mut value = report;
        value["published"] = serde_json::json!(published);
        return Ok(value.to_string());
    }
    let interval: u64 = args.optional("interval-seconds").unwrap_or("5").parse().map_err(|_| "--interval-seconds must be a number".to_string())?;
    let max_runs: u64 = args.optional("max-runs").unwrap_or("0").parse().map_err(|_| "--max-runs must be a number".to_string())?;
    let mut runs = 0u64;
    let mut imported = 0usize;
    loop {
        let report = sync_once(&mut node, &mailbox, passphrase, accept)?;
        imported += report["imported"].as_u64().unwrap_or(0) as usize;
        if publish {
            publish_now(&node, &mut last_published, &mut published)?;
        }
        runs += 1;
        if max_runs > 0 && runs >= max_runs {
            return Ok(serde_json::json!({
                "runs": runs,
                "imported": imported,
                "published": published,
                "last": report
            })
            .to_string());
        }
        std::thread::sleep(std::time::Duration::from_secs(interval));
    }
}

fn http_read_request<S: std::io::Read>(stream: &mut S, max_body: usize) -> NodeResult<(String, String, Vec<u8>)> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    let header_end;
    loop {
        let read = stream.read(&mut chunk).map_err(|error| format!("read request: {error}"))?;
        if read == 0 {
            return Err("connection closed before headers".to_string());
        }
        buffer.extend_from_slice(&chunk[..read]);
        if let Some(position) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            header_end = position + 4;
            break;
        }
        if buffer.len() > 64 * 1024 {
            return Err("request headers too large".to_string());
        }
    }
    let headers = String::from_utf8_lossy(&buffer[..header_end]).to_string();
    let request_line = headers.lines().next().unwrap_or("").to_string();
    let content_length = headers
        .lines()
        .find_map(|line| {
            let lower = line.to_ascii_lowercase();
            lower.strip_prefix("content-length:").map(|value| value.trim().parse::<usize>().unwrap_or(0))
        })
        .unwrap_or(0);
    if content_length > max_body {
        return Err(format!("request body too large: {content_length} bytes (max {max_body})"));
    }
    while buffer.len() < header_end + content_length {
        let read = stream.read(&mut chunk).map_err(|error| format!("read body: {error}"))?;
        if read == 0 {
            break;
        }
        buffer.extend_from_slice(&chunk[..read]);
    }
    let body = buffer[header_end..].to_vec();
    Ok((request_line, headers, body))
}

fn header_value(headers: &str, name: &str) -> Option<String> {
    headers.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        if key.trim().eq_ignore_ascii_case(name) {
            Some(value.trim().to_string())
        } else {
            None
        }
    })
}

fn http_write_response<S: std::io::Write>(stream: &mut S, status: &str, content_type: &str, body: &[u8]) -> NodeResult<()> {
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes()).map_err(|error| format!("write header: {error}"))?;
    stream.write_all(body).map_err(|error| format!("write body: {error}"))?;
    stream.flush().map_err(|error| format!("flush: {error}"))?;
    Ok(())
}

/// Serve a signed handoff over loopback HTTP (research transport, no authentication).
#[derive(Clone)]
struct ServeConfig {
    dir: PathBuf,
    tokens: Vec<(String, String, Option<String>)>,
    require_device: bool,
    seal_passphrase: Option<String>,
    max_body: usize,
    io_timeout: std::time::Duration,
    max_connections: usize,
    trpt: bool,
    bind: String,
    tls: bool,
}

const HANDOFF_FUTURE_SKEW_MS: i64 = 120_000;

fn ensure_fresh_signed_at(signed_at: i64, max_age_ms: Option<&str>) -> NodeResult<()> {
    let now = serve_now();
    if signed_at > now + HANDOFF_FUTURE_SKEW_MS {
        return Err(format!("handoff signed in the future: {signed_at} > {now}"));
    }
    if let Some(raw) = max_age_ms {
        let max: i64 = raw.parse().map_err(|_| "--max-age-ms must be an integer".to_string())?;
        if signed_at < now - max {
            return Err(format!("handoff too old: signed at {signed_at}, max age {max}ms"));
        }
    }
    Ok(())
}

fn serve_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

fn append_http_audit(dir: &Path, label: &str, method: &str, path: &str, remote: &str, body_sha256: Option<&str>) {
    let audit_path = dir.join("http-audit.json");
    let mut records: Vec<serde_json::Value> = if audit_path.exists() {
        serde_json::from_slice(&fs::read(&audit_path).unwrap_or_default()).unwrap_or_default()
    } else {
        Vec::new()
    };
    let state_audit_head = Node::open_readonly(dir)
        .ok()
        .and_then(|node| node.state.audit.entries().last().map(|entry| hex_encode(&entry.hash)));
    records.push(serde_json::json!({
        "at": serve_now(),
        "token_label": label,
        "method": method,
        "path": path,
        "remote": remote,
        "body_sha256": body_sha256,
        "state_audit_head": state_audit_head,
    }));
    let _ = write_atomic(&audit_path, &serde_json::to_vec_pretty(&records).unwrap_or_default());
}

fn record_handoff_audit(cfg: &ServeConfig, label: &str, method: &str, remote: &str, body: &[u8]) {
    let body_digest = if body.is_empty() {
        None
    } else {
        Some(hex_encode(&Sha256::digest(body)))
    };
    append_http_audit(&cfg.dir, label, method, "/handoff", remote, body_digest.as_deref());
}


const TRPT_VERSION: u64 = 1;
const TRPT_REQUEST_DOMAIN: &[u8] = b"traceweave-trpt-request-v1";
const TRPT_RESPONSE_DOMAIN: &[u8] = b"traceweave-trpt-response-v1";
const TRPT_CHANNEL_BINDING: &str = "loopback-no-tls";


#[derive(Debug)]

struct TrptNonceStore {
    path: PathBuf,
    entries: std::collections::HashMap<String, i64>,
}

impl TrptNonceStore {
    fn load(dir: &Path) -> NodeResult<Self> {
        let path = dir.join("trpt-nonces.json");
        let entries = if path.exists() {
            serde_json::from_slice(&fs::read(&path).map_err(|error| format!("trpt nonces: {error}"))?)
                .map_err(|error| format!("trpt-nonces.json: {error}"))?
        } else {
            std::collections::HashMap::new()
        };
        Ok(Self { path, entries })
    }

    fn insert(&mut self, nonce: String, at: i64) -> NodeResult<()> {
        self.entries.retain(|_, seen| at.saturating_sub(*seen) < 600_000);
        self.entries.insert(nonce, at);
        write_atomic(&self.path, &serde_json::to_vec(&self.entries).map_err(|error| format!("trpt nonces: {error}"))?)
            .map_err(|error| format!("write trpt nonces: {error}"))
    }

    fn contains(&self, nonce: &str) -> bool {
        self.entries.contains_key(nonce)
    }
}

#[derive(Debug)]
struct TrptServerVerifier {
    expected_spki: Vec<u8>,
    provider: std::sync::Arc<rustls::crypto::CryptoProvider>,
}

#[derive(Debug)]
struct TrptClientVerifier {
    dir: PathBuf,
    provider: std::sync::Arc<rustls::crypto::CryptoProvider>,
}

fn certificate_spki(cert: &rustls::pki_types::CertificateDer<'_>) -> Result<Vec<u8>, rustls::Error> {
    let (_, parsed) = x509_parser::parse_x509_certificate(cert.as_ref())
        .map_err(|_| rustls::Error::InvalidCertificate(rustls::CertificateError::BadEncoding))?;
    Ok(parsed.tbs_certificate.subject_pki.raw.to_vec())
}

fn tls_signature_error() -> rustls::Error {
    rustls::Error::InvalidCertificate(rustls::CertificateError::BadSignature)
}

impl rustls::client::danger::ServerCertVerifier for TrptServerVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &rustls::pki_types::CertificateDer<'_>,
        _intermediates: &[rustls::pki_types::CertificateDer<'_>],
        _server_name: &rustls::pki_types::ServerName<'_>,
        _ocsp_response: &[u8],
        _now: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        let spki = certificate_spki(end_entity)?;
        if spki != self.expected_spki {
            return Err(rustls::Error::General("trpt server key mismatch".to_string()));
        }
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &rustls::pki_types::CertificateDer<'_>,
        _dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General("TLS 1.2 is disabled for TRPT".to_string()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
        .map_err(|_| tls_signature_error())
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

impl rustls::server::danger::ClientCertVerifier for TrptClientVerifier {
    fn offer_client_auth(&self) -> bool {
        true
    }

    fn client_auth_mandatory(&self) -> bool {
        true
    }

    fn root_hint_subjects(&self) -> &[rustls::DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        end_entity: &rustls::pki_types::CertificateDer<'_>,
        _intermediates: &[rustls::pki_types::CertificateDer<'_>],
        _now: rustls::pki_types::UnixTime,
    ) -> Result<rustls::server::danger::ClientCertVerified, rustls::Error> {
        let spki = certificate_spki(end_entity)?;
        let node = Node::open_readonly(&self.dir)
            .map_err(|error| rustls::Error::General(format!("trpt trust store: {error}")))?;
        let book = node
            .state
            .identity
            .as_ref()
            .ok_or_else(|| rustls::Error::General("trpt node has no identity book".to_string()))?;
        let fingerprint = fingerprint(&spki);
        let device_id = book
            .device_for_fingerprint(&fingerprint)
            .map(|entry| entry.device_id.clone())
            .ok_or_else(|| rustls::Error::General("trpt client is not enrolled".to_string()))?;
        ensure_handoff_device_active(Some(book), &device_id, serve_now())
            .map_err(rustls::Error::General)?;
        Ok(rustls::server::danger::ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &rustls::pki_types::CertificateDer<'_>,
        _dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General("TLS 1.2 is disabled for TRPT".to_string()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
        .map_err(|_| tls_signature_error())
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

fn tls_self_signed(key: &NodeKey) -> NodeResult<(rustls::pki_types::CertificateDer<'static>, rustls::pki_types::PrivateKeyDer<'static>)> {
    let pkcs8 = key.pkcs8_der()?;
    let private = rustls::pki_types::PrivatePkcs8KeyDer::from(pkcs8);
    let key_pair = rcgen::KeyPair::from_der_and_sign_algo(
        &rustls::pki_types::PrivateKeyDer::Pkcs8(private.clone_key()),
        &rcgen::PKCS_ECDSA_P256_SHA256,
    )
    .map_err(|error| format!("tls key: {error}"))?;
    let mut params = rcgen::CertificateParams::new(vec!["traceweave".to_string()])
        .map_err(|error| format!("tls params: {error}"))?;
    params.distinguished_name.push(rcgen::DnType::CommonName, "traceweave-device");
    let cert = params.self_signed(&key_pair).map_err(|error| format!("tls cert: {error}"))?;
    Ok((
        cert.der().clone(),
        rustls::pki_types::PrivateKeyDer::Pkcs8(private),
    ))
}


fn trpt_server_config(dir: &Path, key: &NodeKey) -> NodeResult<std::sync::Arc<rustls::ServerConfig>> {
    let provider = std::sync::Arc::new(rustls::crypto::ring::default_provider());
    let (cert, private) = tls_self_signed(key)?;
    let verifier = std::sync::Arc::new(TrptClientVerifier {
        dir: dir.to_path_buf(),
        provider: provider.clone(),
    });
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|error| format!("tls versions: {error}"))?
        .with_client_cert_verifier(verifier)
        .with_single_cert(vec![cert], private)
        .map_err(|error| format!("tls server cert: {error}"))?;
    Ok(std::sync::Arc::new(config))
}

fn trpt_client_config(expected_spki: &[u8], key: &NodeKey) -> NodeResult<std::sync::Arc<rustls::ClientConfig>> {
    let provider = std::sync::Arc::new(rustls::crypto::ring::default_provider());
    let (cert, private) = tls_self_signed(key)?;
    let verifier = std::sync::Arc::new(TrptServerVerifier {
        expected_spki: expected_spki.to_vec(),
        provider: provider.clone(),
    });
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|error| format!("tls versions: {error}"))?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_client_auth_cert(vec![cert], private)
        .map_err(|error| format!("tls client cert: {error}"))?;
    Ok(std::sync::Arc::new(config))
}

fn trpt_require_str<'a>(value: &'a serde_json::Value, key: &str) -> Result<&'a str, String> {
    value
        .get(key)
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| format!("trpt envelope is missing {key}"))
}

fn trpt_canonical(value: &serde_json::Value) -> Result<Vec<u8>, String> {
    serde_json::to_vec(value).map_err(|error| format!("trpt canonical: {error}"))
}

fn trpt_signed_fields(fields: serde_json::Value, domain: &[u8], key: &NodeKey) -> Result<serde_json::Value, String> {
    let message = [domain, &trpt_canonical(&fields)?].concat();
    let signature = key.sign(&message)?;
    let mut object = fields.as_object().cloned().ok_or("trpt fields must be an object")?;
    object.insert("signature".to_string(), serde_json::Value::String(hex_encode(&signature)));
    Ok(serde_json::Value::Object(object))
}

fn trpt_verify_fields(
    spki: &[u8],
    domain: &[u8],
    value: &serde_json::Value,
    signature_hex: &str,
) -> Result<(), String> {
    let mut unsigned = value.as_object().cloned().ok_or("trpt envelope must be an object")?;
    unsigned.remove("signature");
    let message = [domain, &trpt_canonical(&serde_json::Value::Object(unsigned))?].concat();
    if !verify_der(spki, &message, &hex_decode(signature_hex)?) {
        return Err("trpt signature does not verify".to_string());
    }
    Ok(())
}

/// Server side of the TRPT/1 message layer. Transport confidentiality is intentionally not part of
/// this prototype (loopback only); the channel binding is a fixed placeholder.
fn trpt_handle_request(
    node: &Node,
    body: &[u8],
    nonces: &mut TrptNonceStore,
    channel_binding: &str,
) -> Result<String, String> {
    let value: serde_json::Value =
        serde_json::from_slice(body).map_err(|error| format!("trpt request: {error}"))?;
    let signature = trpt_require_str(&value, "signature")?.to_string();
    if value.get("version").and_then(serde_json::Value::as_u64) != Some(TRPT_VERSION) {
        return Err("unsupported trpt version".to_string());
    }
    if trpt_require_str(&value, "method")? != "POST" || trpt_require_str(&value, "path")? != "/trpt/handoff" {
        return Err("trpt request targets the wrong endpoint".to_string());
    }
    if trpt_require_str(&value, "channel_binding")? != channel_binding {
        return Err("trpt channel binding mismatch".to_string());
    }
    let expected_body = hex_encode(&Sha256::digest(b""));
    if trpt_require_str(&value, "body_sha256")? != expected_body {
        return Err("trpt body digest mismatch".to_string());
    }
    let timestamp = value
        .get("timestamp_ms")
        .and_then(serde_json::Value::as_i64)
        .ok_or("trpt envelope is missing timestamp_ms")?;
    let now = serve_now();
    if (now - timestamp).abs() > HANDOFF_FUTURE_SKEW_MS {
        return Err(format!("trpt timestamp outside the window: {timestamp} vs {now}"));
    }
    let nonce = trpt_require_str(&value, "nonce")?.to_string();
    if nonce.len() != 32 || !nonce.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("trpt nonce must be 32 hex characters".to_string());
    }
    if nonces.contains(&nonce) {
        return Err("trpt nonce replay".to_string());
    }
    let spki = hex_decode(trpt_require_str(&value, "signer_spki")?)?;
    let fingerprint = fingerprint(&spki);
    let book = node.state.identity.as_ref().ok_or("node has no identity book")?;
    let device_id = book
        .device_for_fingerprint(&fingerprint)
        .map(|entry| entry.device_id.clone())
        .ok_or_else(|| format!("trpt signer is not enrolled: {}", hex_encode(&fingerprint)))?;
    ensure_handoff_device_active(Some(book), &device_id, timestamp)?;
    // Revocation applies to the next protected request, not only to the next handshake.
    ensure_handoff_device_active(Some(book), &device_id, serve_now())?;
    trpt_verify_fields(&spki, TRPT_REQUEST_DOMAIN, &value, &signature)?;
    nonces.insert(nonce.clone(), serve_now())?;

    let handoff = signed_handoff_bytes(node, serve_now())?;
    let body_sha256 = hex_encode(&Sha256::digest(&handoff));
    let fields = serde_json::json!({
        "version": TRPT_VERSION,
        "status": 200,
        "request_nonce": nonce,
        "body_sha256": body_sha256,
        "body_hex": hex_encode(&handoff),
        "state_audit_head": node.state.audit.entries().last().map(|entry| hex_encode(&entry.hash)).unwrap_or_else(|| "0".repeat(64)),
        "server_spki": hex_encode(&node.device.public_der()),
    });
    let response = trpt_signed_fields(fields, TRPT_RESPONSE_DOMAIN, &node.device)?;
    Ok(response.to_string())
}

fn handle_http_connection(
    stream: std::net::TcpStream,
    cfg: &ServeConfig,
    challenges: &std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, std::time::Instant>>>,
    trpt_nonces: &std::sync::Arc<std::sync::Mutex<TrptNonceStore>>,
    node_lock: &std::sync::Arc<std::sync::Mutex<()>>,
) -> NodeResult<()> {
    let remote = stream
        .peer_addr()
        .map(|addr| addr.to_string())
        .unwrap_or_else(|_| "unknown".to_string());
    let _ = stream.set_read_timeout(Some(cfg.io_timeout));
    let _ = stream.set_write_timeout(Some(cfg.io_timeout));
    let mut stream = stream;
    let result = handle_http_stream(&mut stream, cfg, challenges, trpt_nonces, node_lock, remote, None);
    let _ = stream.shutdown(std::net::Shutdown::Both);
    result
}

fn handle_http_stream<S: std::io::Read + std::io::Write>(
    mut stream: S,
    cfg: &ServeConfig,
    challenges: &std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, std::time::Instant>>>,
    trpt_nonces: &std::sync::Arc<std::sync::Mutex<TrptNonceStore>>,
    node_lock: &std::sync::Arc<std::sync::Mutex<()>>,
    remote: String,
    channel_binding: Option<String>,
) -> NodeResult<()> {
    let (request_line, headers, body) = match http_read_request(&mut stream, cfg.max_body) {
        Ok(value) => value,
        Err(error) => {
            if error.contains("too large") {
                let _ = http_write_response(&mut stream, "413 Payload Too Large", "application/json", b"{\"error\":\"request body too large\"}");
            }
            return Ok(());
        }
    };
    if let Some(version) = header_value(&headers, "x-traceweave-protocol") {
        if version.parse::<u32>().ok() != Some(HTTP_PROTOCOL_VERSION) {
            let _ = http_write_response(&mut stream, "400 Bad Request", "application/json", b"{\"error\":\"unsupported http protocol version\"}");
            return Ok(());
        }
    }
    let authorized = headers
        .to_ascii_lowercase()
        .lines()
        .any(|line| {
            let line = line.trim();
            cfg.tokens.iter().any(|(_, token, _)| {
                line == format!("authorization: bearer {}", token.to_ascii_lowercase())
            })
        });
    let matched = headers.to_ascii_lowercase().lines().find_map(|line| {
        let line = line.trim();
        cfg.tokens.iter().find_map(|(label, token, device)| {
            (line == format!("authorization: bearer {}", token.to_ascii_lowercase()))
                .then(|| (label.clone(), device.clone()))
        })
    });
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let path = parts.next().unwrap_or("").to_string();
    let trpt_request = cfg.trpt && method == "POST" && path == "/trpt/handoff";
    if !authorized && !trpt_request {
        let _ = http_write_response(&mut stream, "401 Unauthorized", "application/json", b"{\"error\":\"unauthorized\"}");
        return Ok(());
    }
    let label = matched.as_ref().map(|(label, _)| label.clone());
    match (method.as_str(), path.as_str()) {
        ("POST", "/trpt/handoff") if cfg.trpt => {
            let _guard = node_lock.lock().map_err(|_| "node lock poisoned".to_string())?;
            let node = Node::open_unlocked(&cfg.dir)?;
            let mut nonces = trpt_nonces.lock().map_err(|_| "trpt nonce lock poisoned".to_string())?;
            let binding = channel_binding.as_deref().unwrap_or(TRPT_CHANNEL_BINDING);
            match trpt_handle_request(&node, &body, &mut nonces, binding) {
                Ok(response) => {
                    let _ = http_write_response(&mut stream, "200 OK", "application/json", response.as_bytes());
                }
                Err(error) => {
                    let value = serde_json::json!({"error": error}).to_string();
                    let _ = http_write_response(&mut stream, "403 Forbidden", "application/json", value.as_bytes());
                }
            }
        }
        ("GET", "/challenge") => {
            let nonce = hex_encode(&random_bytes::<32>()?);
            challenges
                .lock()
                .map_err(|_| "challenge lock poisoned".to_string())?
                .insert(nonce.clone(), std::time::Instant::now());
            let _ = http_write_response(&mut stream, "200 OK", "application/json", serde_json::json!({"nonce": nonce}).to_string().as_bytes());
        }
        ("GET", "/handoff") => {
            if cfg.require_device {
                let device_id = header_value(&headers, "x-traceweave-device");
                let nonce = header_value(&headers, "x-traceweave-nonce");
                let signature = header_value(&headers, "x-traceweave-signature")
                    .map(|value| hex_decode(&value))
                    .transpose();
                let valid = match (device_id, nonce, signature) {
                    (Some(device_id), Some(nonce), Ok(Some(signature))) => {
                        let fresh = challenges
                            .lock()
                            .map_err(|_| "challenge lock poisoned".to_string())?
                            .remove(&nonce)
                            .map(|created| created.elapsed().as_secs() < 60)
                            .unwrap_or(false);
                        let _guard = node_lock.lock().map_err(|_| "node lock poisoned".to_string())?;
                        let node = Node::open_unlocked(&cfg.dir)?;
                        let entry = node.state.identity.as_ref().and_then(|book| book.devices.get(&device_id).cloned());
                        let allowed_bound = matched
                            .as_ref()
                            .and_then(|(_, bound)| bound.clone())
                            .map(|bound| bound == device_id)
                            .unwrap_or(true);
                        let signature_ok = entry.as_ref().map(|entry| {
                            let mut message = b"traceweave-http-challenge-v1".to_vec();
                            message.extend_from_slice(nonce.as_bytes());
                            verify_der(&entry.device_pubkey, &message, &signature)
                        }).unwrap_or(false);
                        let active = node.state.identity.as_ref()
                            .map(|book| matches!(book.trust(&device_id), Trust::Active))
                            .unwrap_or(false);
                        fresh && allowed_bound && signature_ok && active
                    }
                    _ => false,
                };
                if !valid {
                    let _ = http_write_response(&mut stream, "403 Forbidden", "application/json", b"{\"error\":\"signed device request required\"}");
                    return Ok(());
                }
            }
            let _guard = node_lock.lock().map_err(|_| "node lock poisoned".to_string())?;
            let node = Node::open_unlocked(&cfg.dir)?;
            let bytes = match &cfg.seal_passphrase {
                Some(passphrase) => sealed_handoff_bytes(&node, passphrase, serve_now())?,
                None => signed_handoff_bytes(&node, serve_now())?,
            };
            drop(_guard);
            if let Some(label) = &label {
                let _guard = node_lock.lock().map_err(|_| "node lock poisoned".to_string())?;
                let _ = &_guard;
                record_handoff_audit(cfg, label, "GET", &remote, &[]);
            }
            let _ = http_write_response(&mut stream, "200 OK", "application/octet-stream", &bytes);
        }
        ("POST", "/handoff") => {
            let _guard = node_lock.lock().map_err(|_| "node lock poisoned".to_string())?;
            let mut node = Node::open_unlocked(&cfg.dir)?;
            let sealed_body = body.len() >= 5
                && (&body[..5] == SEALED_HANDOFF_MAGIC || &body[..5] == SEALED_ARGON2_MAGIC);
            let signer = if sealed_body {
                match cfg.seal_passphrase.as_deref() {
                    Some(passphrase) => match open_sealed_handoff(&body, passphrase) {
                        Ok((spki, _, _)) => Some(spki),
                        Err(error) => {
                            let _ = http_write_response(&mut stream, "400 Bad Request", "application/json", serde_json::json!({"error": error}).to_string().as_bytes());
                            return Ok(());
                        }
                    },
                    None => {
                        let _ = http_write_response(&mut stream, "403 Forbidden", "application/json", b"{\"error\":\"sealed push requires --seal-passphrase\"}");
                        return Ok(());
                    }
                }
            } else {
                open_signed_handoff(&body).ok().map(|(spki, _, _)| spki)
            };
            if let Some(bound) = matched.as_ref().and_then(|(_, device)| device.clone()) {
                let sender = signer.as_ref().and_then(|spki| {
                    let fingerprint = fingerprint(spki);
                    node.state
                        .identity
                        .as_ref()
                        .and_then(|book| book.device_for_fingerprint(&fingerprint))
                        .map(|entry| entry.device_id.clone())
                });
                if sender.as_deref() != Some(bound.as_str()) {
                    let _ = http_write_response(&mut stream, "403 Forbidden", "application/json", b"{\"error\":\"token is bound to another device\"}");
                    return Ok(());
                }
            }
            let imported = import_handoff_bytes(&mut node, &body, cfg.seal_passphrase.as_deref(), false, None, None, None, None, None, None);
            drop(_guard);
            if imported.is_ok() {
                if let Some(label) = &label {
                    let _guard = node_lock.lock().map_err(|_| "node lock poisoned".to_string())?;
                    let _ = &_guard;
                    record_handoff_audit(cfg, label, "POST", &remote, &body);
                }
            }
            match imported {
                Ok(value) => {
                    let _ = http_write_response(&mut stream, "200 OK", "application/json", value.to_string().as_bytes());
                }
                Err(error) => {
                    let _ = http_write_response(&mut stream, "400 Bad Request", "application/json", serde_json::json!({"error": error}).to_string().as_bytes());
                }
            }
        }
        ("GET", "/protocol") => {
            let _ = http_write_response(&mut stream, "200 OK", "application/json", protocol_value().to_string().as_bytes());
        }
        ("GET", p) if p == "/status" || p.starts_with("/status?") => {
            let _guard = node_lock.lock().map_err(|_| "node lock poisoned".to_string())?;
            let node = Node::open_unlocked(&cfg.dir)?;
            let (open_steps, retryable_effects, effects_needing_reconciliation, pending_tasks) =
                pending_summary(&node.state);
            let pending_only = p.contains("pending_only=1");
            let value = if pending_only {
                serde_json::json!({
                    "pending_only": true,
                    "state_version": node.state.version,
                    "policies_sha256": policies_digest(&node.state.policies),
                    "open_steps": open_steps,
                    "retryable_effects": retryable_effects,
                    "effects_needing_reconciliation": effects_needing_reconciliation,
                    "pending_tasks": pending_tasks,
                })
            } else {
                let audit_head = node
                    .state
                    .audit
                    .entries()
                    .last()
                    .map(|entry| hex_encode(&entry.hash));
                serde_json::json!({
                    "device_id": node.device_id,
                    "device_fingerprint": node.fingerprint_hex(),
                    "identity_fingerprint": hex_encode(&fingerprint(&node.identity.public_der())),
                    "state_sha256": hex_encode(&Sha256::digest(
                        node.state.canonical_bytes().map_err(|error| format!("encode: {error}"))?
                    )),
                    "memories": node.state.memories.len(),
                    "policies": node.state.policies,
                    "policies_sha256": policies_digest(&node.state.policies),
                    "tasks": node.state.tasks.len(),
                    "state_version": node.state.version,
                    "audit_head": audit_head,
                    "open_steps": open_steps,
                    "retryable_effects": retryable_effects,
                    "effects_needing_reconciliation": effects_needing_reconciliation,
                    "pending_tasks": pending_tasks,
                })
            };
            let _ = http_write_response(&mut stream, "200 OK", "application/json", value.to_string().as_bytes());
        }
        _ => {
            let _ = http_write_response(&mut stream, "404 Not Found", "application/json", b"{\"error\":\"not found\"}");
        }
    }
    Ok(())
}

#[cfg(unix)]
fn flock_file(file: &fs::File, exclusive: bool) -> std::io::Result<()> {
    use std::os::fd::AsRawFd;
    extern "C" {
        fn flock(fd: i32, operation: i32) -> i32;
    }
    const LOCK_EX: i32 = 2;
    const LOCK_SH: i32 = 1;
    const LOCK_NB: i32 = 4;
    let operation = if exclusive { LOCK_EX } else { LOCK_SH } | LOCK_NB;
    let rc = unsafe { flock(file.as_raw_fd(), operation) };
    if rc == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

/// Hold an advisory exclusive lock for the node directory while serving.
fn lock_node_directory(dir: &Path) -> NodeResult<fs::File> {
    let path = dir.join(".node.lock");
    let file = fs::OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .open(&path)
        .map_err(|error| format!("open node lock: {error}"))?;
    #[cfg(unix)]
    {
        if let Err(error) = flock_file(&file, true) {
            return Err(format!("another process is serving this node ({error})"));
        }
    }
    Ok(file)
}


fn handle_tls_connection(
    stream: std::net::TcpStream,
    config: std::sync::Arc<rustls::ServerConfig>,
    cfg: &ServeConfig,
    challenges: &std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, std::time::Instant>>>,
    trpt_nonces: &std::sync::Arc<std::sync::Mutex<TrptNonceStore>>,
    node_lock: &std::sync::Arc<std::sync::Mutex<()>>,
) -> NodeResult<()> {
    let mut tcp = stream;
    let mut conn = rustls::ServerConnection::new(config).map_err(|error| format!("tls: {error}"))?;
    conn.complete_io(&mut tcp).map_err(|error| format!("tls handshake: {error}"))?;
    let binding = conn
        .export_keying_material([0u8; 32], b"EXPORTER-traceweave-channel-v1", Some(b"trpt"))
        .map_err(|error| format!("channel binding: {error}"))?;
    let remote = tcp
        .peer_addr()
        .map(|addr| addr.to_string())
        .unwrap_or_else(|_| "unknown".to_string());
    let mut tls = rustls::StreamOwned::new(conn, tcp);
    handle_http_stream(
        &mut tls,
        cfg,
        challenges,
        trpt_nonces,
        node_lock,
        remote,
        Some(hex_encode(&binding)),
    )
}

fn command_serve(args: &Args) -> NodeResult<String> {
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};
    let port: u16 = args.get("port")?.parse().map_err(|_| "--port must be a number".to_string())?;
    let once = args.optional("once") == Some("true");
    let tokens = labeled_tokens(args)?;
    if tokens.is_empty() {
        return Err("missing --token/--tokens/--tokens-file".to_string());
    }
    let io_timeout_seconds: u64 = args
        .optional("io-timeout-seconds")
        .unwrap_or("10")
        .parse()
        .map_err(|_| "--io-timeout-seconds must be a number".to_string())?;
    let max_body: usize = args
        .optional("max-body-bytes")
        .unwrap_or("1048576")
        .parse()
        .map_err(|_| "--max-body-bytes must be a number".to_string())?;
    let seal_passphrase = match args.optional("seal-passphrase") {
        Some(value) => Some(value.to_string()),
        None => args
            .optional("seal-passphrase-env")
            .map(|name| std::env::var(name))
            .transpose()
            .map_err(|_| "seal passphrase environment variable is not set".to_string())?,
    };
    let max_connections: usize = args
        .optional("max-connections")
        .unwrap_or("32")
        .parse()
        .map_err(|_| "--max-connections must be a number".to_string())?;
    let cfg = ServeConfig {
        dir: PathBuf::from(args.get("dir")?),
        tokens,
        require_device: args.optional("require-device") == Some("true"),
        seal_passphrase,
        max_body,
        io_timeout: std::time::Duration::from_secs(io_timeout_seconds.max(1)),
        max_connections: max_connections.max(1),
        trpt: args.optional("trpt") == Some("true"),
        bind: args.optional("bind").unwrap_or("127.0.0.1").to_string(),
        tls: args.optional("tls") == Some("true"),
    };
    let _node_lock_file = lock_node_directory(&cfg.dir)?;
    let bind_address = format!("{}:{port}", cfg.bind);
    let listener = TcpListener::bind(&bind_address).map_err(|error| format!("bind: {error}"))?;
    let local = listener.local_addr().map_err(|error| format!("addr: {error}"))?;
    let challenges = Arc::new(Mutex::new(std::collections::HashMap::new()));
    let trpt_nonces = Arc::new(Mutex::new(TrptNonceStore::load(&cfg.dir)?));
    let node_lock = Arc::new(Mutex::new(()));
    let tls_config = if cfg.tls {
        let node = Node::open_readonly(&cfg.dir)?;
        Some(trpt_server_config(&cfg.dir, &node.device)?)
    } else {
        None
    };
    let active = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mut served = 0usize;
    for stream in listener.incoming() {
        let stream = match stream {
            Ok(stream) => stream,
            Err(error) => return Err(format!("accept: {error}")),
        };
        served += 1;
        if once {
            if let Some(config) = &tls_config {
                let _ = handle_tls_connection(stream, std::sync::Arc::clone(config), &cfg, &challenges, &trpt_nonces, &node_lock);
            } else {
                let _ = handle_http_connection(stream, &cfg, &challenges, &trpt_nonces, &node_lock);
            }
            break;
        }
        if active.load(std::sync::atomic::Ordering::SeqCst) >= cfg.max_connections {
            use std::io::Read;
            let mut stream = stream;
            // Drain the pending request so closing with a 503 does not turn into an RST.
            let _ = stream.set_read_timeout(Some(std::time::Duration::from_millis(200)));
            let mut discard = [0u8; 4096];
            let _ = stream.read(&mut discard);
            let _ = http_write_response(&mut stream, "503 Service Unavailable", "application/json", b"{\"error\":\"too many connections\"}");
            let _ = stream.shutdown(std::net::Shutdown::Both);
            continue;
        }
        active.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let cfg = cfg.clone();
        let challenges = Arc::clone(&challenges);
        let trpt_nonces = Arc::clone(&trpt_nonces);
        let node_lock = Arc::clone(&node_lock);
        let active_thread = Arc::clone(&active);
        let tls_config = tls_config.clone();
        std::thread::spawn(move || {
            if let Some(config) = tls_config {
                let _ = handle_tls_connection(stream, config, &cfg, &challenges, &trpt_nonces, &node_lock);
            } else {
                let _ = handle_http_connection(stream, &cfg, &challenges, &trpt_nonces, &node_lock);
            }
            active_thread.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
        });
    }
    Ok(serde_json::json!({"served": served, "port": local.port()}).to_string())
}



fn command_trpt_build(args: &Args) -> NodeResult<String> {
    let node = Node::open_readonly(Path::new(args.get("dir")?))?;
    let channel_binding = args.get("channel-binding")?;
    let nonce = args.get("nonce")?;
    let timestamp = now_millis(args)?;
    let fields = serde_json::json!({
        "version": TRPT_VERSION,
        "method": "POST",
        "path": "/trpt/handoff",
        "body_sha256": hex_encode(&Sha256::digest(b"")),
        "channel_binding": channel_binding,
        "nonce": nonce,
        "timestamp_ms": timestamp,
        "signer_spki": hex_encode(&node.device.public_der()),
    });
    let request = trpt_signed_fields(fields, TRPT_REQUEST_DOMAIN, &node.device)?;
    let out = args.get("out")?;
    write_atomic(Path::new(out), &serde_json::to_vec_pretty(&request).map_err(|error| format!("request: {error}"))?)
        .map_err(|error| format!("write {out}: {error}"))?;
    Ok(serde_json::json!({"out": out, "nonce": nonce, "timestamp_ms": timestamp}).to_string())
}

fn command_trpt_channel(args: &Args) -> NodeResult<String> {
    let node = Node::open_readonly(Path::new(args.get("dir")?))?;
    let endpoint = args
        .get("url")?
        .strip_prefix("http://")
        .ok_or("--url must be http://host:port")?;
    let (host, port) = endpoint.rsplit_once(':').ok_or("--url must include a port")?;
    let port: u16 = port.parse().map_err(|_| "--url port must be a number".to_string())?;
    let expected_server = hex_decode(args.get("expected-device-pubkey")?)?;
    let mut tcp = std::net::TcpStream::connect((host, port)).map_err(|error| format!("connect: {error}"))?;
    let config = trpt_client_config(&expected_server, &node.device)?;
    let server_name = rustls::pki_types::ServerName::try_from("traceweave")
        .map_err(|error| format!("server name: {error}"))?;
    let mut conn = rustls::ClientConnection::new(config, server_name)
        .map_err(|error| format!("tls: {error}"))?;
    conn.complete_io(&mut tcp).map_err(|error| format!("tls handshake: {error}"))?;
    let binding = conn
        .export_keying_material([0u8; 32], b"EXPORTER-traceweave-channel-v1", Some(b"trpt"))
        .map_err(|error| format!("channel binding: {error}"))?;
    Ok(serde_json::json!({
        "channel_binding": hex_encode(&binding),
        "server_spki": hex_encode(&expected_server),
    })
    .to_string())
}

fn command_trpt_send(args: &Args) -> NodeResult<String> {
    use std::io::{Read, Write};
    trait ReadWrite: Read + Write {}
    impl<T: Read + Write> ReadWrite for T {}
    let node = Node::open_readonly(Path::new(args.get("dir")?))?;
    let envelope = fs::read(args.get("envelope")?).map_err(|error| format!("read envelope: {error}"))?;
    let endpoint = args
        .get("url")?
        .strip_prefix("http://")
        .ok_or("--url must be http://host:port")?;
    let (host, port) = endpoint.rsplit_once(':').ok_or("--url must include a port")?;
    let port: u16 = port.parse().map_err(|_| "--url port must be a number".to_string())?;
    let tcp = std::net::TcpStream::connect((host, port)).map_err(|error| format!("connect: {error}"))?;
    tcp.set_read_timeout(Some(std::time::Duration::from_secs(10))).ok();
    let mut stream: Box<dyn ReadWrite> = if args.optional("tls") == Some("true") {
        let expected_server = hex_decode(args.get("expected-device-pubkey")?)?;
        let config = trpt_client_config(&expected_server, &node.device)?;
        let server_name = rustls::pki_types::ServerName::try_from("traceweave")
            .map_err(|error| format!("server name: {error}"))?;
        let mut conn = rustls::ClientConnection::new(config, server_name)
            .map_err(|error| format!("tls: {error}"))?;
        let mut tcp = tcp;
        conn.complete_io(&mut tcp).map_err(|error| format!("tls handshake: {error}"))?;
        Box::new(rustls::StreamOwned::new(conn, tcp))
    } else {
        Box::new(tcp)
    };
    let times: usize = args.optional("times").unwrap_or("1").parse().map_err(|_| "--times must be a number".to_string())?;
    let mut responses = Vec::new();
    for _ in 0..times {
        let request_line = format!(
            "POST /trpt/handoff HTTP/1.1\r\nHost: {host}:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            envelope.len()
        );
        if stream.write_all(request_line.as_bytes()).is_err() || stream.write_all(&envelope).is_err() {
            responses.push(serde_json::json!({"error": "send failed"}));
            break;
        }
        let mut response = Vec::new();
        if let Err(error) = stream.read_to_end(&mut response) {
            if error.kind() != std::io::ErrorKind::UnexpectedEof {
                responses.push(serde_json::json!({"error": format!("read: {error}")}));
                break;
            }
        }
        let split = response.windows(4).position(|window| window == b"\r\n\r\n");
        let (header, body) = match split {
            Some(index) => (&response[..index], &response[index + 4..]),
            None => (&response[..], &b""[..]),
        };
        let status = String::from_utf8_lossy(header).lines().next().unwrap_or("").to_string();
        responses.push(serde_json::json!({"status": status, "body": String::from_utf8_lossy(body)}));
        if !status.starts_with("HTTP/1.1 200") && !status.starts_with("HTTP/1.0 200") {
            break;
        }
    }
    Ok(serde_json::json!({"responses": responses}).to_string())
}

fn command_trpt_pull(args: &Args) -> NodeResult<String> {
    use std::io::{Read, Write};
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let endpoint = args
        .get("url")?
        .strip_prefix("http://")
        .ok_or("--url must be http://host:port (TRPT/1 prototype is loopback only)")?;
    let (host, port) = endpoint.rsplit_once(':').ok_or("--url must include a port")?;
    let port: u16 = port.parse().map_err(|_| "--url port must be a number".to_string())?;
    let expected_server = hex_decode(args.get("expected-device-pubkey")?)?;
    let tcp = std::net::TcpStream::connect((host, port)).map_err(|error| format!("connect: {error}"))?;
    tcp.set_read_timeout(Some(std::time::Duration::from_secs(30))).ok();
    trait ReadWrite: Read + Write {}
    impl<T: Read + Write> ReadWrite for T {}
    let (mut stream, channel_binding): (Box<dyn ReadWrite>, String) = if args.optional("tls") == Some("true") {
        let config = trpt_client_config(&expected_server, &node.device)?;
        let server_name = rustls::pki_types::ServerName::try_from("traceweave")
            .map_err(|error| format!("server name: {error}"))?;
        let mut conn = rustls::ClientConnection::new(config, server_name)
            .map_err(|error| format!("tls: {error}"))?;
        let mut tcp = tcp;
        conn.complete_io(&mut tcp).map_err(|error| format!("tls handshake: {error}"))?;
        let binding = conn
            .export_keying_material([0u8; 32], b"EXPORTER-traceweave-channel-v1", Some(b"trpt"))
            .map_err(|error| format!("channel binding: {error}"))?;
        (Box::new(rustls::StreamOwned::new(conn, tcp)), hex_encode(&binding))
    } else {
        (Box::new(tcp), TRPT_CHANNEL_BINDING.to_string())
    };
    let nonce = hex_encode(&random_bytes::<16>()?);
    let timestamp = now_millis(args)?;
    let fields = serde_json::json!({
        "version": TRPT_VERSION,
        "method": "POST",
        "path": "/trpt/handoff",
        "body_sha256": hex_encode(&Sha256::digest(b"")),
        "channel_binding": channel_binding.clone(),
        "nonce": nonce,
        "timestamp_ms": timestamp,
        "signer_spki": hex_encode(&node.device.public_der()),
    });
    let request = trpt_signed_fields(fields, TRPT_REQUEST_DOMAIN, &node.device)?;
    let body = serde_json::to_vec(&request).map_err(|error| format!("trpt request: {error}"))?;
    let request_line = format!(
        "POST /trpt/handoff HTTP/1.1\r\nHost: {host}:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(request_line.as_bytes()).map_err(|error| format!("send: {error}"))?;
    stream.write_all(&body).map_err(|error| format!("send body: {error}"))?;
    let mut response = Vec::new();
    if let Err(error) = stream.read_to_end(&mut response) {
        if error.kind() != std::io::ErrorKind::UnexpectedEof {
            return Err(format!("read: {error}"));
        }
    }
    let split = response.windows(4).position(|window| window == b"\r\n\r\n").ok_or("bad trpt response")?;
    let header = String::from_utf8_lossy(&response[..split]).to_string();
    let status_line = header.lines().next().unwrap_or("");
    let response_body = &response[split + 4..];
    if !status_line.starts_with("HTTP/1.1 200") && !status_line.starts_with("HTTP/1.0 200") {
        let raw = String::from_utf8_lossy(response_body);
        let detail = serde_json::from_str::<serde_json::Value>(&raw)
            .ok()
            .and_then(|value| value["error"].as_str().map(str::to_string))
            .unwrap_or_else(|| raw.trim().to_string());
        return Err(format!("trpt request rejected: {status_line}: {detail}"));
    }
    let value: serde_json::Value =
        serde_json::from_slice(response_body).map_err(|error| format!("trpt response: {error}"))?;
    if value.get("version").and_then(serde_json::Value::as_u64) != Some(TRPT_VERSION) {
        return Err("unsupported trpt response version".to_string());
    }
    if value.get("status").and_then(serde_json::Value::as_u64) != Some(200) {
        return Err("trpt response status is not 200".to_string());
    }
    if trpt_require_str(&value, "request_nonce")? != nonce {
        return Err("trpt response does not echo the request nonce".to_string());
    }
    let handoff = hex_decode(trpt_require_str(&value, "body_hex")?)?;
    if trpt_require_str(&value, "body_sha256")? != hex_encode(&Sha256::digest(&handoff)) {
        return Err("trpt response body digest mismatch".to_string());
    }
    if hex_decode(trpt_require_str(&value, "server_spki")?)? != expected_server {
        return Err("trpt server key mismatch".to_string());
    }
    trpt_verify_fields(
        &expected_server,
        TRPT_RESPONSE_DOMAIN,
        &value,
        trpt_require_str(&value, "signature")?,
    )?;
    let expected_head = args.optional("expected-audit-head");
    let expected_identity = args.optional("expected-identity");
    let expected_policies = args.optional("expected-policies-sha256");
    let expected_device_pubkey = hex_encode(&expected_server);
    let imported = import_handoff_bytes(
        &mut node,
        &handoff,
        None,
        args.optional("accept-incoming") == Some("true"),
        args.optional("expected-device-id"),
        Some(&expected_device_pubkey),
        expected_head,
        expected_identity,
        args.optional("max-age-ms"),
        expected_policies,
    )?;
    Ok(serde_json::json!({
        "imported": imported,
        "trpt": {
            "version": TRPT_VERSION,
            "channel_binding": channel_binding,
            "request_nonce": nonce,
            "server_spki": hex_encode(&expected_server),
            "state_audit_head": value["state_audit_head"],
        }
    })
    .to_string())
}

fn command_sync_url(args: &Args) -> NodeResult<String> {
    use std::io::{Read, Write};
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let address = args.get("url")?.to_string();
    let authority = address
        .strip_prefix("http://")
        .ok_or("--url must be http://127.0.0.1:PORT")?;
    let host_port = authority.split('/').next().unwrap_or(authority);
    let passphrase = passphrase_option(args)?;
    let passphrase = passphrase.as_deref();
    let token = token_option(args)?;
    let auth = match token.as_deref() {
        Some(token) => format!("Authorization: Bearer {token}\r\n"),
        None => String::new(),
    };
    let mut device_headers = String::new();
    if args.optional("sign-requests") == Some("true") {
        let mut stream = std::net::TcpStream::connect(host_port).map_err(|error| format!("connect: {error}"))?;
        stream.set_read_timeout(Some(std::time::Duration::from_secs(30))).ok();
        let request = format!("GET /challenge HTTP/1.1\r\nHost: {host_port}\r\n{auth}Connection: close\r\n\r\n");
        stream.write_all(request.as_bytes()).map_err(|error| format!("send: {error}"))?;
        let mut response = Vec::new();
        stream.read_to_end(&mut response).map_err(|error| format!("read: {error}"))?;
        let split = response.windows(4).position(|window| window == b"\r\n\r\n").ok_or("bad challenge response")?;
        let value: serde_json::Value = serde_json::from_slice(&response[split + 4..])
            .map_err(|error| format!("challenge json: {error}"))?;
        let nonce = value["nonce"].as_str().ok_or("missing nonce")?.to_string();
        let mut message = b"traceweave-http-challenge-v1".to_vec();
        message.extend_from_slice(nonce.as_bytes());
        let signature = hex_encode(&node.device.sign(&message)?);
        device_headers = format!(
            "X-Traceweave-Device: {}\r\nX-Traceweave-Nonce: {nonce}\r\nX-Traceweave-Signature: {signature}\r\n",
            node.device_id
        );
    }
    let mut protocol_checked = false;
    let mut protocol_pins: Option<Vec<String>> = None;
    if args.optional("check-protocol") == Some("true") {
        let mut probe = std::net::TcpStream::connect(host_port).map_err(|error| format!("connect: {error}"))?;
        probe.set_read_timeout(Some(std::time::Duration::from_secs(30))).ok();
        let request = format!("GET /protocol HTTP/1.1\r\nHost: {host_port}\r\nX-Traceweave-Protocol: {HTTP_PROTOCOL_VERSION}\r\n{auth}Connection: close\r\n\r\n");
        probe.write_all(request.as_bytes()).map_err(|error| format!("send: {error}"))?;
        let mut response = Vec::new();
        probe.read_to_end(&mut response).map_err(|error| format!("read: {error}"))?;
        let split = response.windows(4).position(|window| window == b"\r\n\r\n").ok_or("bad protocol response")?;
        let value: serde_json::Value = serde_json::from_slice(&response[split + 4..])
            .map_err(|error| format!("protocol json: {error}"))?;
        let version = value["state_format_version"].as_u64().unwrap_or(0);
        if version > u64::from(STATE_FORMAT_VERSION) {
            return Err(format!("remote state version {version} is newer than {STATE_FORMAT_VERSION}"));
        }
        let handoffs = value["handoffs"].as_array().cloned().unwrap_or_default();
        if !handoffs.iter().any(|item| item == "TWPH1") {
            return Err("remote does not advertise signed handoffs".to_string());
        }
        protocol_pins = value["trust_pins"]
            .as_array()
            .map(|pins| pins.iter().filter_map(|pin| pin.as_str().map(str::to_string)).collect());
        protocol_checked = true;
    }
    let pin: Option<serde_json::Value> = match args.optional("pin-file") {
        Some(path) => {
            let bytes = fs::read(path).map_err(|error| format!("read pin file: {error}"))?;
            let mut value: serde_json::Value =
                serde_json::from_slice(&bytes).map_err(|error| format!("pin file: {error}"))?;
            if value.get("pin").is_some() {
                let signer = value["signer_spki"]
                    .as_str()
                    .ok_or("signed pin file is missing signer_spki")?;
                let signature = value["signature"]
                    .as_str()
                    .ok_or("signed pin file is missing signature")?;
                let expected_signer = args
                    .optional("expected-pin-signer")
                    .ok_or("signed pin file requires --expected-pin-signer")?;
                if !signer.eq_ignore_ascii_case(expected_signer) {
                    return Err("pin signer mismatch".to_string());
                }
                let pin = value["pin"].clone();
                let encoded = serde_json::to_vec(&pin).map_err(|error| format!("pin encode: {error}"))?;
                let mut message = PIN_SIGNING_DOMAIN.to_vec();
                message.extend_from_slice(&encoded);
                if !verify_der(&hex_decode(signer)?, &message, &hex_decode(signature)?) {
                    return Err("pin signature does not verify".to_string());
                }
                value = pin;
            } else if args.optional("require-signed-pins") == Some("true") {
                return Err("pin file is not signed".to_string());
            }
            let object = value.as_object().ok_or("pin file must be a JSON object")?;
            for (key, item) in object {
                if !matches!(key.as_str(), "version" | "max_age_ms" | "expected_device_id" | "expected_device_pubkey" | "expected_identity" | "expected_audit_head" | "expected_policies_sha256" | "expected_state_sha256") {
                    return Err(format!("unknown pin key: {key}"));
                }
                if key == "version" {
                    if item.as_u64() != Some(1) {
                        return Err("pin version must be 1".to_string());
                    }
                    continue;
                }
                if key == "max_age_ms" {
                    if item.as_u64().filter(|value| *value > 0).is_none() {
                        return Err("pin max_age_ms must be a positive integer".to_string());
                    }
                    continue;
                }
                let text = item.as_str().ok_or_else(|| format!("pin {key} must be a string"))?;
                if matches!(key.as_str(), "expected_identity" | "expected_policies_sha256" | "expected_state_sha256")
                    && (text.len() != 64 || !text.chars().all(|c| c.is_ascii_hexdigit()))
                {
                    return Err(format!("pin {key} must be 64 hex characters"));
                }
                if key == "expected_device_pubkey"
                    && (text.is_empty() || text.len() % 2 != 0 || !text.chars().all(|c| c.is_ascii_hexdigit()))
                {
                    return Err("pin expected_device_pubkey must be even-length hex".to_string());
                }
            }
            Some(value)
        }
        None => None,
    };
    let pin_str = |key: &str| pin.as_ref().and_then(|value| value[key].as_str());
    let expected_head = args.optional("expected-audit-head").or_else(|| pin_str("expected_audit_head"));
    let expected_device = args.optional("expected-device-id").or_else(|| pin_str("expected_device_id"));
    let expected_device_pubkey = args
        .optional("expected-device-pubkey")
        .or_else(|| pin_str("expected_device_pubkey"));
    let expected_identity = args.optional("expected-identity").or_else(|| pin_str("expected_identity"));
    let expected_policies = args
        .optional("expected-policies-sha256")
        .or_else(|| pin_str("expected_policies_sha256"));
    let expected_state = args
        .optional("expected-state-sha256")
        .or_else(|| pin_str("expected_state_sha256"));
    let expected_max_age: Option<String> = args
        .optional("max-age-ms")
        .map(str::to_string)
        .or_else(|| pin.as_ref().and_then(|value| value["max_age_ms"].as_u64()).map(|value| value.to_string()));
    let mut protocol_warnings: Vec<String> = Vec::new();
    if let Some(advertised) = &protocol_pins {
        let mut required: Vec<&str> = Vec::new();
        if expected_device.is_some() {
            required.push("device");
        }
        if expected_identity.is_some() {
            required.push("identity");
        }
        if expected_head.is_some() {
            required.push("audit_head");
        }
        if expected_policies.is_some() {
            required.push("policies_sha256");
        }
        if expected_state.is_some() {
            required.push("state_sha256");
        }
        if expected_max_age.is_some() {
            required.push("max_age_ms");
        }
        for name in required {
            if !advertised.iter().any(|pin| pin == name) {
                protocol_warnings.push(format!("peer does not advertise the {name} pin"));
            }
        }
    }
    if expected_head.is_some() || expected_device.is_some() || expected_identity.is_some() || expected_policies.is_some() || expected_state.is_some() {
        let mut probe = std::net::TcpStream::connect(host_port).map_err(|error| format!("connect: {error}"))?;
        probe.set_read_timeout(Some(std::time::Duration::from_secs(30))).ok();
        let request = format!("GET /status HTTP/1.1\r\nHost: {host_port}\r\nX-Traceweave-Protocol: {HTTP_PROTOCOL_VERSION}\r\n{auth}Connection: close\r\n\r\n");
        probe.write_all(request.as_bytes()).map_err(|error| format!("send: {error}"))?;
        let mut response = Vec::new();
        probe.read_to_end(&mut response).map_err(|error| format!("read: {error}"))?;
        let split = response.windows(4).position(|window| window == b"\r\n\r\n").ok_or("bad status response")?;
        let value: serde_json::Value = serde_json::from_slice(&response[split + 4..])
            .map_err(|error| format!("status json: {error}"))?;
        if let Some(expected) = expected_head {
            let actual = value["audit_head"].as_str().unwrap_or("");
            if !actual.eq_ignore_ascii_case(expected) {
                return Err(format!("remote audit head mismatch: expected {expected}, got {actual}"));
            }
        }
        if let Some(expected) = expected_identity {
            if value["identity_fingerprint"].as_str() != Some(expected) {
                return Err(format!("remote identity mismatch: expected {expected}"));
            }
        }
        if let Some(expected) = expected_policies {
            if value["policies_sha256"].as_str() != Some(expected) {
                return Err(format!("remote policies mismatch: expected {expected}"));
            }
        }
        if let Some(expected) = expected_state {
            let actual = value["state_sha256"].as_str().unwrap_or("");
            if !actual.eq_ignore_ascii_case(expected) {
                return Err(format!("remote state mismatch: expected {expected}, got {actual}"));
            }
        }
        if let Some(expected) = expected_device {
            let actual = value["device_id"].as_str().unwrap_or("");
            if actual != expected {
                return Err(format!("remote device mismatch: expected {expected}, got {actual}"));
            }
        }
    }
    let mut stream = std::net::TcpStream::connect(host_port).map_err(|error| format!("connect: {error}"))?;
    stream.set_read_timeout(Some(std::time::Duration::from_secs(30))).ok();
    let request = format!("GET /handoff HTTP/1.1\r\nHost: {host_port}\r\nX-Traceweave-Protocol: {HTTP_PROTOCOL_VERSION}\r\n{auth}{device_headers}Connection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).map_err(|error| format!("send: {error}"))?;
    let mut response = Vec::new();
    stream.read_to_end(&mut response).map_err(|error| format!("read: {error}"))?;
    let split = response.windows(4).position(|window| window == b"\r\n\r\n").ok_or("bad response")?;
    let header = String::from_utf8_lossy(&response[..split]);
    let status_line = header.lines().next().unwrap_or("");
    let body = &response[split + 4..];
    if !status_line.starts_with("HTTP/1.1 200") && !status_line.starts_with("HTTP/1.0 200") {
        let raw = String::from_utf8_lossy(body);
        let detail = serde_json::from_str::<serde_json::Value>(&raw)
            .ok()
            .and_then(|value| value["error"].as_str().map(str::to_string))
            .unwrap_or_else(|| raw.trim().to_string());
        return Err(format!("handoff request rejected: {status_line}: {detail}"));
    }
    let imported = import_handoff_bytes(
        &mut node,
        body,
        passphrase,
        args.optional("accept-incoming") == Some("true"),
        expected_device,
        expected_device_pubkey,
        expected_head,
        expected_identity,
        expected_max_age.as_deref(),
        expected_policies,
    )?;
    let mut pushed = false;
    if args.optional("push") == Some("true") {
        let bytes = match passphrase {
            Some(passphrase) => sealed_handoff_bytes(&node, passphrase, now_millis(args)?)?,
            None => signed_handoff_bytes(&node, now_millis(args)?)?,
        };
        let mut stream = std::net::TcpStream::connect(host_port).map_err(|error| format!("connect: {error}"))?;
        let header = format!(
            "POST /handoff HTTP/1.1\r\nHost: {host_port}\r\n{auth}Content-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            bytes.len()
        );
        stream.write_all(header.as_bytes()).map_err(|error| format!("send: {error}"))?;
        stream.write_all(&bytes).map_err(|error| format!("send: {error}"))?;
        let mut reply = Vec::new();
        stream.read_to_end(&mut reply).ok();
        let text = String::from_utf8_lossy(&reply);
        if !text.starts_with("HTTP/1.1 200") && !text.starts_with("HTTP/1.0 200") {
            return Err(format!("push rejected: {}", text.lines().next().unwrap_or("no response")));
        }
        pushed = true;
    }
    Ok(serde_json::json!({
        "imported": imported,
        "pushed": pushed,
        "protocol_checked": protocol_checked,
        "protocol_pins": protocol_pins,
        "protocol_warnings": protocol_warnings,
    })
    .to_string())
}

fn command_seal_handoff(args: &Args) -> NodeResult<String> {
    let node = Node::open(Path::new(args.get("dir")?))?;
    let out = PathBuf::from(args.get("out")?);
    let passphrase = args.get("passphrase")?.to_string();
    let at = now_millis(args)?;
    let envelope = sealed_handoff_bytes(&node, &passphrase, at)?;
    fs::write(&out, &envelope).map_err(|error| format!("write {}: {error}", out.display()))?;
    Ok(serde_json::json!({
        "out": out.display().to_string(),
        "bytes": envelope.len(),
        "kdf": "argon2id",
        "magic": "TWPH3",
        "signed_at": at,
        "state_sha256": hex_encode(&Sha256::digest(node.state.canonical_bytes().map_err(|error| format!("encode: {error}"))?)),
    })
    .to_string())
}

fn open_sealed_handoff(bytes: &[u8], passphrase: &str) -> NodeResult<(Vec<u8>, i64, Vec<u8>)> {
    if bytes.len() < 5 + 8 + 4 + 4 + 2 + 2 + 4
        || (&bytes[..5] != SEALED_HANDOFF_MAGIC && &bytes[..5] != SEALED_ARGON2_MAGIC)
    {
        return Err("not a TWPH2/TWPH3 sealed handoff".to_string());
    }
    let argon2_sealed = &bytes[..5] == SEALED_ARGON2_MAGIC;
    let mut cursor = 5;
    let signed_at = i64::from_be_bytes(
        bytes.get(cursor..cursor + 8).ok_or("truncated signed_at")?.try_into().map_err(|_| "truncated")?,
    );
    cursor += 8;
    let spki_len = read_u32(bytes, &mut cursor)?;
    let spki = bytes.get(cursor..cursor + spki_len).ok_or("truncated spki")?.to_vec();
    cursor += spki_len;
    let sig_len = read_u32(bytes, &mut cursor)?;
    let signature = bytes.get(cursor..cursor + sig_len).ok_or("truncated signature")?.to_vec();
    cursor += sig_len;
    let salt_len = read_u16(bytes, &mut cursor)? as usize;
    let salt = bytes.get(cursor..cursor + salt_len).ok_or("truncated salt")?.to_vec();
    cursor += salt_len;
    let nonce_len = read_u16(bytes, &mut cursor)? as usize;
    let nonce = bytes.get(cursor..cursor + nonce_len).ok_or("truncated nonce")?.to_vec();
    cursor += nonce_len;
    let header = bytes[..cursor].to_vec();
    let ct_len = read_u32(bytes, &mut cursor)? as usize;
    let ciphertext = bytes.get(cursor..cursor + ct_len).ok_or("truncated ciphertext")?;
    cursor += ct_len;
    if cursor != bytes.len() {
        return Err("trailing bytes in sealed handoff".to_string());
    }
    if salt_len != 16 || nonce_len != 12 {
        return Err("unexpected sealed handoff parameters".to_string());
    }
    let key: [u8; 32] = if argon2_sealed {
        argon2_key(passphrase, &salt)?
    } else {
        let mut key = [0u8; 32];
        pbkdf2::pbkdf2_hmac::<Sha256>(passphrase.as_bytes(), &salt, ARCHIVE_ITERATIONS, &mut key);
        key
    };
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|_| "cipher init".to_string())?;
    let state = cipher
        .decrypt(Nonce::from_slice(&nonce), Payload { msg: ciphertext, aad: &header })
        .map_err(|_| "wrong passphrase or corrupted sealed handoff".to_string())?;
    let mut message = Vec::with_capacity(HANDOFF_DOMAIN.len() + 8 + state.len());
    message.extend_from_slice(HANDOFF_DOMAIN);
    message.extend_from_slice(&signed_at.to_be_bytes());
    message.extend_from_slice(&state);
    if !verify_der(&spki, &message, &signature) {
        return Err("sealed handoff signature does not verify".to_string());
    }
    Ok((spki, signed_at, state))
}

fn command_import_sealed(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let bytes = fs::read(args.get("in")?).map_err(|error| format!("read sealed handoff: {error}"))?;
    let (spki, signed_at, state) = open_sealed_handoff(&bytes, &require_passphrase(args)?)?;
    ensure_fresh_signed_at(signed_at, args.optional("max-age-ms"))?;
    let device_fingerprint = fingerprint(&spki);
    let identity_book = node.state.identity.clone();
    let device_id = identity_book
        .as_ref()
        .and_then(|book| book.device_for_fingerprint(&device_fingerprint))
        .map(|entry| entry.device_id.clone())
        .ok_or_else(|| format!("handoff device is not enrolled: {}", hex_encode(&device_fingerprint)))?;
    ensure_handoff_device_active(identity_book.as_ref(), &device_id, signed_at)?;
    let incoming = SubstrateState::from_bytes(&state)
        .map_err(|error| format!("incoming state: {error}"))?;
    if let Some(expected) = args.optional("expected-device-pubkey") {
        let actual = hex_encode(&spki);
        if !actual.eq_ignore_ascii_case(expected) {
            return Err(format!("device key mismatch: expected {expected}, got {actual}"));
        }
    }
    let (identity_fingerprint, identity_matches) = identity_match_fields(&node, &incoming);
    if let Some(expected) = args.optional("expected-audit-head") {
        let actual = incoming
            .audit
            .entries()
            .last()
            .map(|entry| hex_encode(&entry.hash))
            .unwrap_or_else(|| "0".repeat(64));
        if !actual.eq_ignore_ascii_case(expected) {
            return Err(format!("audit head mismatch: expected {expected}, got {actual}"));
        }
    }
    if let Some(expected) = args.optional("expected-policies-sha256") {
        let actual = policies_digest(&incoming.policies);
        if actual != expected {
            return Err(format!("policies mismatch: expected {expected}, got {actual}"));
        }
    }
    if let Some(expected) = args.optional("expected-state-sha256") {
        let bytes = incoming.canonical_bytes().map_err(|error| format!("encode: {error}"))?;
        let actual = hex_encode(&Sha256::digest(&bytes));
        if !actual.eq_ignore_ascii_case(expected) {
            return Err(format!("state mismatch: expected {expected}, got {actual}"));
        }
    }
    let (memories, tasks, dropped, conflicts) = merge_incoming(&mut node, &incoming, &device_id, signed_at, args.optional("accept-incoming") == Some("true"))?;
    node.save()?;
    Ok(serde_json::json!({
        "device_id": device_id,
        "device_fingerprint": hex_encode(&device_fingerprint),
        "signed_at": signed_at,
        "identity_fingerprint": identity_fingerprint,
        "identity_matches": identity_matches,
        "memories_merged": memories,
        "tasks_added": tasks,
        "grants_not_imported": dropped,
        "task_conflicts": conflicts,
    })
    .to_string())
}

fn command_audit_http(args: &Args) -> NodeResult<String> {
    let dir = PathBuf::from(args.get("dir")?);
    let path = dir.join("http-audit.json");
    let mut records: Vec<serde_json::Value> = if path.exists() {
        serde_json::from_slice(&fs::read(&path).map_err(|error| format!("read http audit: {error}"))?)
            .map_err(|error| format!("http-audit.json: {error}"))?
    } else {
        Vec::new()
    };
    let limit: usize = args.optional("limit").unwrap_or("50").parse().map_err(|_| "--limit must be a number".to_string())?;
    let mut per_label: BTreeMap<String, usize> = BTreeMap::new();
    for record in &records {
        let label = record["token_label"].as_str().unwrap_or("unknown").to_string();
        *per_label.entry(label).or_insert(0) += 1;
    }
    records.reverse();
    records.truncate(limit);
    Ok(serde_json::json!({
        "count": per_label.values().sum::<usize>(),
        "per_label": per_label,
        "recent": records,
    })
    .to_string())
}

fn command_conflicts(args: &Args) -> NodeResult<String> {
    let node = Node::open_readonly(Path::new(args.get("dir")?))?;
    let mut records = Vec::new();
    for task in node.state.tasks.values() {
        for conflict in &task.conflicts {
            records.push(serde_json::json!({
                "task_id": task.task_id,
                "kind": conflict.kind,
                "steps": conflict.steps,
                "from_device": conflict.from_device,
                "signed_at": conflict.signed_at,
                "local_updated_at": conflict.local_updated_at,
                "incoming_updated_at": conflict.incoming_updated_at,
            }));
        }
    }
    let count = records.len();
    Ok(serde_json::json!({"count": count, "conflicts": records}).to_string())
}

fn command_task_list(args: &Args) -> NodeResult<String> {
    let node = Node::open_readonly(Path::new(args.get("dir")?))?;
    let tasks: Vec<serde_json::Value> = node
        .state
        .tasks
        .values()
        .map(|task| {
            serde_json::json!({
                "task_id": task.task_id,
                "goal": task.goal,
                "status": serde_json::to_value(task.status).unwrap_or(serde_json::Value::Null),
                "open_steps": task.resume_view().open_steps,
                "needs_authorization": task.needs_authorization,
                "updated_at": task.updated_at,
                "conflicts": task.conflicts.len(),
            })
        })
        .collect();
    Ok(serde_json::json!({"tasks": tasks, "count": tasks.len()}).to_string())
}

fn policies_digest(policies: &BTreeMap<String, bool>) -> String {
    let bytes = serde_json::to_vec(policies).unwrap_or_default();
    hex_encode(&Sha256::digest(&bytes))
}

fn pending_summary(
    state: &SubstrateState,
) -> (usize, usize, usize, Vec<serde_json::Value>) {
    let mut open_steps = 0usize;
    let mut retryable_effects = 0usize;
    let mut effects_needing_reconciliation = 0usize;
    let mut pending_tasks = Vec::new();
    for (task_id, task) in &state.tasks {
        let view = task.resume_view();
        open_steps += view.open_steps.len();
        retryable_effects += view.retryable_effects.len();
        effects_needing_reconciliation += view.effects_needing_reconciliation.len();
        if !view.open_steps.is_empty()
            || !view.retryable_effects.is_empty()
            || !view.effects_needing_reconciliation.is_empty()
        {
            pending_tasks.push(serde_json::json!({
                "task_id": task_id,
                "open_steps": view.open_steps,
                "retryable_effects": view.retryable_effects,
                "effects_needing_reconciliation": view.effects_needing_reconciliation,
            }));
        }
    }
    (
        open_steps,
        retryable_effects,
        effects_needing_reconciliation,
        pending_tasks,
    )
}

fn command_status(args: &Args) -> NodeResult<String> {
    let node = Node::open_readonly(Path::new(args.get("dir")?))?;
    let live = node
        .state
        .memories
        .keys()
        .filter(|id| !node.state.is_tombstoned(id))
        .count();
    let head = node.state.audit.entries().last().map(|entry| hex_encode(&entry.hash));
    let conflicts_count: usize = node.state.tasks.values().map(|task| task.conflicts.len()).sum();
    let state_sha256 = hex_encode(&Sha256::digest(
        node.state.canonical_bytes().map_err(|error| format!("encode: {error}"))?,
    ));
    let (active_devices, revoked_devices) = node
        .state
        .identity
        .as_ref()
        .map(|book| {
            let active = book.devices.values().filter(|entry| matches!(book.trust(&entry.device_id), Trust::Active)).count();
            let revoked = book.devices.values().filter(|entry| entry.revoked_at.is_some()).count();
            (active, revoked)
        })
        .unwrap_or((0, 0));
    let mut open_steps = 0usize;
    let mut retryable_effects = 0usize;
    let mut effects_needing_reconciliation = 0usize;
    let mut pending_tasks = Vec::new();
    for (task_id, task) in &node.state.tasks {
        let view = task.resume_view();
        open_steps += view.open_steps.len();
        retryable_effects += view.retryable_effects.len();
        effects_needing_reconciliation += view.effects_needing_reconciliation.len();
        if !view.open_steps.is_empty()
            || !view.retryable_effects.is_empty()
            || !view.effects_needing_reconciliation.is_empty()
        {
            pending_tasks.push(serde_json::json!({
                "task_id": task_id,
                "open_steps": view.open_steps,
                "retryable_effects": view.retryable_effects,
                "effects_needing_reconciliation": view.effects_needing_reconciliation,
            }));
        }
    }
    let http_requests = fs::read(node.dir.join("http-audit.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Vec<serde_json::Value>>(&bytes).ok())
        .map(|records| records.len())
        .unwrap_or(0);
    let value = serde_json::json!({
        "device_id": node.device_id,
        "device_fingerprint": node.fingerprint_hex(),
        "identity_fingerprint": hex_encode(&fingerprint(&node.identity.public_der())),
        "state_sha256": state_sha256,
        "state_version": node.state.version,
        "memories": live,
        "tombstones": node.state.tombstone_count(),
        "open_steps": open_steps,
        "retryable_effects": retryable_effects,
        "effects_needing_reconciliation": effects_needing_reconciliation,
        "pending_tasks": pending_tasks,
        "tasks": node.state.tasks.len(),
        "policies": node.state.policies,
        "policies_sha256": policies_digest(&node.state.policies),
        "grants": node.state.grants.len(),
        "audit_entries": node.state.audit.len(),
        "audit_head": head,
        "conflicts": conflicts_count,
        "http_requests": http_requests,
        "active_devices": active_devices,
        "revoked_devices": revoked_devices,
        "capabilities": capability_specs().iter().filter(|spec| spec.available).count(),
    });
    if args.optional("pending-only") == Some("true") {
        return Ok(serde_json::json!({
            "state_version": value["state_version"],
            "policies_sha256": value["policies_sha256"],
            "open_steps": value["open_steps"],
            "retryable_effects": value["retryable_effects"],
            "effects_needing_reconciliation": value["effects_needing_reconciliation"],
            "pending_tasks": value["pending_tasks"],
        })
        .to_string());
    }
    Ok(value.to_string())
}

fn command_task(args: &Args) -> NodeResult<String> {
    let node = Node::open_readonly(Path::new(args.get("dir")?))?;
    let task_id = args.get("task")?.to_string();
    let checkpoint = node
        .state
        .tasks
        .get(&task_id)
        .ok_or_else(|| format!("unknown task: {task_id}"))?;
    serde_json::to_string(&checkpoint.resume_view()).map_err(|error| format!("view: {error}"))
}

fn command_session_create(args: &Args) -> NodeResult<String> {
    let dir = PathBuf::from(args.get("dir")?);
    let at = now_millis(args)?;
    let ttl: i64 = args.optional("ttl-ms").unwrap_or("600000").parse()
        .map_err(|_| "--ttl-ms must be milliseconds".to_string())?;
    let mut capabilities = Vec::new();
    if args.optional("capability").is_some() {
        capabilities.push(SessionScope {
            capability: args.get("capability")?.to_string(),
            scope: args.get("scope")?.to_string(),
        });
    }
    let id = hex_encode(&random_bytes::<8>()?);
    let session = AgentSession {
        id: id.clone(),
        agent_id: format!("session-{id}"),
        name: args.optional("agent").unwrap_or("agent-session").to_string(),
        capabilities,
        created_at: at,
        expires_at: at.saturating_add(ttl),
        revoked: false,
    };
    let mut sessions = load_sessions(&dir)?;
    sessions.push(session.clone());
    save_sessions(&dir, &sessions)?;
    let mut node = Node::open(&dir)?;
    node.state.audit.append(format!("session-created:{}", session.id).as_bytes());
    node.save()?;
    Ok(serde_json::to_string(&session).map_err(|error| format!("session: {error}"))?)
}

fn command_session_list(args: &Args) -> NodeResult<String> {
    let dir = PathBuf::from(args.get("dir")?);
    let at = now_millis(args)?;
    let sessions = load_sessions(&dir)?;
    let rows: Vec<serde_json::Value> = sessions
        .iter()
        .map(|session| {
            serde_json::json!({
                "id": session.id,
                "agent_id": session.agent_id,
                "name": session.name,
                "expires_at": session.expires_at,
                "revoked": session.revoked,
                "active": !session.revoked && at <= session.expires_at,
            })
        })
        .collect();
    Ok(serde_json::json!({ "sessions": rows }).to_string())
}

fn command_session_revoke(args: &Args) -> NodeResult<String> {
    let dir = PathBuf::from(args.get("dir")?);
    let at = now_millis(args)?;
    let mut sessions = load_sessions(&dir)?;
    let session_id = args.get("session")?.to_string();
    let agent_id = {
        let session = active_session(&sessions, &session_id, at)?;
        session.agent_id.clone()
    };
    let mut revoked_grants = 0usize;
    let mut node = Node::open(&dir)?;
    for grant in node.state.grants.iter_mut() {
        if grant.agent_id == agent_id && !grant.revoked {
            grant.revoked = true;
            revoked_grants += 1;
        }
    }
    if let Some(session) = sessions.iter_mut().find(|session| session.id == session_id) {
        session.revoked = true;
    }
    save_sessions(&dir, &sessions)?;
    node.state.audit.append(format!("session-revoked:{session_id}").as_bytes());
    node.save()?;
    Ok(serde_json::json!({
        "session": session_id,
        "revoked_grants": revoked_grants,
        "agent_id": agent_id,
    })
    .to_string())
}

fn command_authorize(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let at = now_millis(args)?;
    let task_id = args.get("task")?.to_string();
    if !node.state.tasks.contains_key(&task_id) {
        return Err(format!("unknown task: {task_id}"));
    }
    let ttl: i64 = args.optional("ttl-ms").unwrap_or("300000").parse()
        .map_err(|_| "--ttl-ms must be milliseconds".to_string())?;
    let capability = args.get("capability")?.to_string();
    let scope = args.get("scope")?.to_string();
    let (agent_id, mut expires_at) = match args.optional("session") {
        Some(session_id) => {
            let sessions = load_sessions(Path::new(args.get("dir")?))?;
            let session = active_session(&sessions, session_id, at)?;
            let allowed = session.capabilities.iter().any(|entry| {
                entry.capability == capability && (entry.scope == scope || entry.scope == "*")
            });
            if !allowed {
                return Err(format!("session {session_id} does not grant {capability}:{scope}"));
            }
            (session.agent_id.clone(), at.saturating_add(ttl).min(session.expires_at))
        }
        None => (args.optional("agent").unwrap_or("node-agent").to_string(), at.saturating_add(ttl)),
    };
    if expires_at < at {
        expires_at = at;
    }
    let grant = Grant {
        agent_id,
        task_id: task_id.clone(),
        capability: capability.clone(),
        scope: scope.clone(),
        expires_at,
        revoked: false,
    };
    let capability = grant.capability.clone();
    let scope = grant.scope.clone();
    let expires_at = grant.expires_at;
    node.state.add_grant(grant);
    if let Some(checkpoint) = node.state.tasks.get_mut(&task_id) {
        checkpoint.needs_authorization = false;
        checkpoint.refresh_status();
    }
    node.state.audit.append(format!("authorized:{task_id}:{capability}:{scope}").as_bytes());
    node.save()?;
    Ok(serde_json::json!({"task": task_id, "capability": capability, "scope": scope, "expires_at": expires_at}).to_string())
}

fn command_begin_effect(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let at = now_millis(args)?;
    let task_id = args.get("task")?.to_string();
    let operation = args.get("operation")?.to_string();
    let capability = args.get("capability")?.to_string();
    let scope = args.get("scope")?.to_string();
    let request = GrantRequest {
        agent_id: args.optional("agent").unwrap_or("node-agent"),
        task_id: &task_id,
        capability: &capability,
        scope: &scope,
    };
    match authorize(&node.state.grants, &request, at) {
        Decision::Allowed => {}
        other => return Err(format!("capability denied: {other:?}")),
    }
    {
        let checkpoint = task_mut(&mut node, &task_id)?;
        checkpoint
            .begin_effect(&operation, &capability, &scope, at)
            .map_err(|error| format!("begin effect: {error:?}"))?;
    }
    node.state.audit.append(format!("effect-started:{operation}").as_bytes());
    node.save()?;
    Ok(serde_json::json!({"task": task_id, "operation": operation, "started_at": at}).to_string())
}

fn command_finish_effect(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let at = now_millis(args)?;
    let task_id = args.get("task")?.to_string();
    let operation = args.get("operation")?.to_string();
    let outcome = match args.get("outcome")? {
        "succeeded" => EffectOutcome::Succeeded,
        "failed" => EffectOutcome::Failed,
        "unknown" => EffectOutcome::Unknown,
        other => return Err(format!("unknown outcome: {other}")),
    };
    {
        let checkpoint = task_mut(&mut node, &task_id)?;
        checkpoint
            .finish_effect(&operation, outcome, at)
            .map_err(|error| format!("finish effect: {error:?}"))?;
    }
    node.state.audit.append(format!("effect-finished:{operation}").as_bytes());
    node.save()?;
    Ok(serde_json::json!({"task": task_id, "operation": operation, "outcome": format!("{outcome:?}")}).to_string())
}

fn command_reconcile_effect(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let at = now_millis(args)?;
    let task_id = args.get("task")?.to_string();
    let operation = args.get("operation")?.to_string();
    let outcome = match args.get("outcome")? {
        "succeeded" => EffectOutcome::Succeeded,
        "failed" => EffectOutcome::Failed,
        other => return Err(format!("reconciliation needs succeeded/failed, got {other}")),
    };
    {
        let checkpoint = task_mut(&mut node, &task_id)?;
        checkpoint
            .reconcile_effect(&operation, outcome, at)
            .map_err(|error| format!("reconcile: {error:?}"))?;
    }
    node.state.audit.append(format!("effect-reconciled:{operation}").as_bytes());
    node.save()?;
    Ok(serde_json::json!({"task": task_id, "operation": operation, "outcome": format!("{outcome:?}")}).to_string())
}

fn command_complete_step(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let at = now_millis(args)?;
    let task_id = args.get("task")?.to_string();
    let index: u32 = args.get("index")?.parse().map_err(|_| "--index must be a step index".to_string())?;
    {
        let checkpoint = task_mut(&mut node, &task_id)?;
        checkpoint
            .mark_step(index, StepStatus::Completed, at)
            .map_err(|error| format!("complete step: {error:?}"))?;
    }
    node.save()?;
    Ok(serde_json::json!({"task": task_id, "step": index, "status": "completed"}).to_string())
}

/// Real capability adapter: writes a file exactly once under `D/effects/`. The substrate records
/// the operation id before the write and only marks it succeeded after the write, so a crash
/// between the two leaves an unknown/in-flight effect that must be reconciled, never re-run.
#[derive(serde::Deserialize, Clone)]
struct ExternalAdapter {
    id: String,
    command: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    scopes: String,
    /// Optional SHA-256 of the command file; a mismatch refuses the adapter.
    #[serde(default)]
    sha256: Option<String>,
    #[serde(default = "default_adapter_timeout")]
    timeout_ms: u64,
    #[serde(default = "default_adapter_output")]
    max_output_bytes: usize,
}

fn default_adapter_timeout() -> u64 { 5_000 }
fn default_adapter_output() -> usize { 65_536 }

fn run_adapter(adapter: &ExternalAdapter, args: &[String]) -> NodeResult<String> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    use std::sync::{Arc, Mutex};

    let mut child = Command::new(&adapter.command)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("adapter {} failed: {error}", adapter.id))?;
    let stdout = child.stdout.take().ok_or("adapter stdout")?;
    let stderr = child.stderr.take().ok_or("adapter stderr")?;
    let captured = Arc::new(Mutex::new(Vec::<u8>::new()));
    let sink = captured.clone();
    let cap = adapter.max_output_bytes;
    let reader = std::thread::spawn(move || {
        let mut stdout = stdout;
        let mut buffer = [0u8; 8192];
        loop {
            match stdout.read(&mut buffer) {
                Ok(0) => break,
                Ok(read) => {
                    let mut guard = sink.lock().unwrap();
                    if guard.len() < cap {
                        let take = (cap - guard.len()).min(read);
                        guard.extend_from_slice(&buffer[..take]);
                    }
                }
                Err(_) => break,
            }
        }
    });
    let stderr_sink = std::thread::spawn(move || {
        let mut stderr = stderr;
        let mut buffer = [0u8; 8192];
        while stderr.read(&mut buffer).map(|read| read > 0).unwrap_or(false) {}
    });

    let start = std::time::Instant::now();
    let status = loop {
        match child.try_wait().map_err(|error| format!("adapter {}: {error}", adapter.id))? {
            Some(status) => break status,
            None if start.elapsed().as_millis() as u64 >= adapter.timeout_ms => {
                let _ = child.kill();
                let _ = child.wait();
                // The reader threads are deliberately not joined here. `kill` only reaches the
                // adapter process itself; a shell that forked its command (a `sh -c` script whose
                // last command is not exec'd) leaves a child holding the pipe, and joining would then wait for that child to finish and
                // defeat the timeout. The threads end when the pipes close; the captured output
                // is discarded on this path anyway.
                drop((reader, stderr_sink));
                return Err(format!("adapter {} timed out after {} ms", adapter.id, adapter.timeout_ms));
            }
            None => std::thread::sleep(std::time::Duration::from_millis(10)),
        }
    };
    let _ = reader.join();
    let _ = stderr_sink.join();
    if !status.success() {
        return Err(format!("adapter {} exited with {status}", adapter.id));
    }
    let bytes = captured.lock().unwrap().clone();
    let truncated = bytes.len() >= adapter.max_output_bytes;
    let text = String::from_utf8_lossy(&bytes).trim().to_string();
    if truncated {
        return Ok(format!("(truncated){}", text));
    }
    Ok(text)
}

fn load_adapters(dir: &Path) -> NodeResult<(Vec<ExternalAdapter>, bool)> {
    let path = dir.join("adapters.json");
    if !path.exists() {
        return Ok((Vec::new(), false));
    }
    let bytes = fs::read(&path).map_err(|error| format!("read adapters.json: {error}"))?;
    let signature_path = dir.join("adapters.sig");
    let mut signed = false;
    if signature_path.exists() {
        let signature = fs::read(&signature_path).map_err(|error| format!("read adapters.sig: {error}"))?;
        let state_bytes = fs::read(dir.join("state.bin")).map_err(|error| format!("read state: {error}"))?;
        let state = SubstrateState::from_bytes(&state_bytes).map_err(|error| format!("state: {error}"))?;
        let root = state
            .identity
            .as_ref()
            .and_then(|book| book.current_root())
            .ok_or("signed adapters need an identity root")?;
        if !verify_der(&root.pubkey, &bytes, &signature) {
            return Err("adapters.sig does not verify against the identity root".to_string());
        }
        signed = true;
    }
    let adapters: Vec<ExternalAdapter> =
        serde_json::from_slice(&bytes).map_err(|error| format!("adapters.json: {error}"))?;
    let mut state_policy = false;
    if let Ok(state_bytes) = fs::read(dir.join("state.bin")) {
        if let Ok(state) = SubstrateState::from_bytes(&state_bytes) {
            state_policy = state
                .policies
                .get("require_signed_adapters")
                .copied()
                .unwrap_or(false);
        }
    }
    if (state_policy || dir.join(".require-signed-adapters").exists()) && !signed {
        return Err("this node requires a signed adapters.json (run sign-adapters)".to_string());
    }
    for adapter in &adapters {
        if adapter.id.is_empty() || !adapter.command.starts_with('/') {
            return Err("adapters need a non-empty id and an absolute command path".to_string());
        }
        if let Some(expected) = &adapter.sha256 {
            let bytes = fs::read(&adapter.command)
                .map_err(|error| format!("read adapter command {}: {error}", adapter.command))?;
            if hex_encode(&Sha256::digest(&bytes)) != expected.to_ascii_lowercase() {
                return Err(format!("adapter {} command checksum does not match", adapter.id));
            }
        }
    }
    Ok((adapters, signed))
}

fn adapter_denylist(policies: &BTreeMap<String, bool>) -> std::collections::BTreeSet<String> {
    policies
        .iter()
        .filter(|(name, value)| **value && name.starts_with("deny_adapter."))
        .map(|(name, _)| name["deny_adapter.".len()..].to_string())
        .collect()
}

fn adapter_allowlist(policies: &BTreeMap<String, bool>) -> Option<std::collections::BTreeSet<String>> {
    let allowed: std::collections::BTreeSet<String> = policies
        .iter()
        .filter(|(name, value)| **value && name.starts_with("allow_adapter."))
        .map(|(name, _)| name["allow_adapter.".len()..].to_string())
        .collect();
    if allowed.is_empty() { None } else { Some(allowed) }
}

struct CapabilitySpec {
    id: &'static str,
    scopes: &'static str,
    available: bool,
}

fn capability_specs() -> Vec<CapabilitySpec> {
    capability_specs_for(cfg!(target_os = "macos"))
}

/// The registry for one platform family. The three macOS-only entries (`pbcopy`, `osascript`)
/// are listed everywhere but only available on macOS, so `status.capabilities` counts 8 there
/// and 5 elsewhere (the Linux CI runner).
fn capability_specs_for(macos: bool) -> Vec<CapabilitySpec> {
    vec![
        CapabilitySpec { id: "file.write", scopes: "plain file name under the node effects/ directory", available: true },
        CapabilitySpec { id: "http.post", scopes: "loopback 127.0.0.1/localhost HTTP endpoints only", available: true },
        CapabilitySpec { id: "engine.run", scopes: "native, openssl", available: true },
        CapabilitySpec { id: "clipboard.write", scopes: "clipboard (macOS pbcopy)", available: macos },
        CapabilitySpec { id: "reminders.create", scopes: "Reminders (macOS osascript)", available: macos },
        CapabilitySpec { id: "calendar.create", scopes: "Calendar (macOS osascript)", available: macos },
        CapabilitySpec { id: "demo.note.read", scopes: "Android demo note capability, continued on the node with the step payload", available: true },
        CapabilitySpec { id: "builtin.synthesis", scopes: "Android builtin synthesis capability, continued on the node with the step payload", available: true },
    ]
}

fn capability_available(id: &str) -> bool {
    capability_specs().iter().any(|spec| spec.id == id && spec.available)
}

fn command_policy_set(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let name = args.get("name")?.to_string();
    let known = matches!(name.as_str(), "require_signed_adapters" | "strict_synthesis");
    let model_allow = name
        .strip_prefix("allow_model.")
        .map(|model| !model.is_empty())
        .unwrap_or(false);
    let adapter_allow = name
        .strip_prefix("allow_adapter.")
        .map(|id| !id.is_empty())
        .unwrap_or(false);
    let adapter_deny = name
        .strip_prefix("deny_adapter.")
        .map(|id| !id.is_empty())
        .unwrap_or(false);
    if !known && !model_allow && !adapter_allow && !adapter_deny {
        return Err("unknown policy name (use require_signed_adapters, strict_synthesis, allow_model.<model>, allow_adapter.<id> or deny_adapter.<id>)".to_string());
    }
    let value = args.get("value")?.parse::<bool>().map_err(|_| "--value must be true or false".to_string())?;
    let at = now_millis(args)?;
    let reason = args.optional("reason").unwrap_or("").to_string();
    node.state.policies.insert(name.clone(), value);
    node.state.policies.remove(&format!("policy_unset.{name}"));
    node.state.audit.append(format!("policy:{name}:{value}").as_bytes());
    let path = node.dir.join("policy-history.json");
    let mut history: Vec<serde_json::Value> = if path.exists() {
        serde_json::from_slice(&fs::read(&path).map_err(|error| format!("read policy history: {error}"))?)
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    history.push(serde_json::json!({"at": at, "policy": name, "value": value, "reason": reason}));
    write_atomic(&path, &serde_json::to_vec_pretty(&history).map_err(|error| format!("policy history: {error}"))?)
        .map_err(|error| format!("write policy history: {error}"))?;
    node.save()?;
    Ok(serde_json::json!({"policy": name, "value": value, "at": at}).to_string())
}

fn command_policy_unset(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let name = args.get("name")?.to_string();
    let at = now_millis(args)?;
    let reason = args.optional("reason").unwrap_or("").to_string();
    let removed = node.state.policies.remove(&name).is_some();
    node.state.policies.insert(format!("policy_unset.{name}"), true);
    node.state.audit.append(format!("policy-unset:{name}").as_bytes());
    let path = node.dir.join("policy-history.json");
    let mut history: Vec<serde_json::Value> = if path.exists() {
        serde_json::from_slice(&fs::read(&path).map_err(|error| format!("read policy history: {error}"))?)
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    history.push(serde_json::json!({"at": at, "policy": name, "value": null, "unset": true, "reason": reason}));
    write_atomic(&path, &serde_json::to_vec_pretty(&history).map_err(|error| format!("policy history: {error}"))?)
        .map_err(|error| format!("write policy history: {error}"))?;
    node.save()?;
    Ok(serde_json::json!({"policy": name, "removed": removed, "at": at}).to_string())
}

fn command_policy_history(args: &Args) -> NodeResult<String> {
    let dir = PathBuf::from(args.get("dir")?);
    let path = dir.join("policy-history.json");
    let history: Vec<serde_json::Value> = if path.exists() {
        serde_json::from_slice(&fs::read(&path).map_err(|error| format!("read policy history: {error}"))?)
            .map_err(|error| format!("policy-history.json: {error}"))?
    } else {
        Vec::new()
    };
    Ok(serde_json::json!({"count": history.len(), "history": history}).to_string())
}

fn command_policy_show(args: &Args) -> NodeResult<String> {
    let node = Node::open_readonly(Path::new(args.get("dir")?))?;
    let adapter_allow: Option<Vec<String>> = adapter_allowlist(&node.state.policies)
        .map(|set| set.into_iter().collect::<Vec<_>>());
    let adapter_deny: Vec<String> = adapter_denylist(&node.state.policies).into_iter().collect();
    Ok(serde_json::json!({
        "policies": node.state.policies,
        "adapter_allow": adapter_allow,
        "adapter_deny": adapter_deny,
        "markers": {
            "require_signed_adapters": node.dir.join(".require-signed-adapters").exists(),
            "strict_synthesis": node.dir.join(".strict-synthesis").exists()
        }
    })
    .to_string())
}

fn command_require_strict_synthesis(args: &Args) -> NodeResult<String> {
    let dir = PathBuf::from(args.get("dir")?);
    let marker = dir.join(".strict-synthesis");
    let required = args.optional("on").unwrap_or("true") != "false";
    if required {
        fs::write(&marker, b"1\n").map_err(|error| format!("write marker: {error}"))?;
    } else if marker.exists() {
        fs::remove_file(&marker).map_err(|error| format!("remove marker: {error}"))?;
    }
    Ok(serde_json::json!({"strict_synthesis": required}).to_string())
}

fn command_require_signed_adapters(args: &Args) -> NodeResult<String> {
    let dir = PathBuf::from(args.get("dir")?);
    let marker = dir.join(".require-signed-adapters");
    let required = args.optional("on").unwrap_or("true") != "false";
    if required {
        fs::write(&marker, b"1\n").map_err(|error| format!("write marker: {error}"))?;
    } else if marker.exists() {
        fs::remove_file(&marker).map_err(|error| format!("remove marker: {error}"))?;
    }
    Ok(serde_json::json!({"require_signed_adapters": required}).to_string())
}

fn command_sign_adapters(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let bytes = fs::read(node.dir.join("adapters.json"))
        .map_err(|error| format!("read adapters.json: {error}"))?;
    // Parse first so a malformed manifest is never signed.
    let _: Vec<ExternalAdapter> =
        serde_json::from_slice(&bytes).map_err(|error| format!("adapters.json: {error}"))?;
    let signature = node.identity.sign(&bytes)?;
    fs::write(node.dir.join("adapters.sig"), &signature)
        .map_err(|error| format!("write adapters.sig: {error}"))?;
    node.state.audit.append(b"signed-adapters");
    node.save()?;
    Ok(serde_json::json!({"signed": true, "bytes": bytes.len(), "signature_bytes": signature.len()}).to_string())
}

fn protocol_value() -> serde_json::Value {
    let capabilities: Vec<String> = capability_specs().into_iter().map(|spec| spec.id.to_string()).collect();
    serde_json::json!({
        "state_format_version": STATE_FORMAT_VERSION,
        "identity_format_version": IDENTITY_FORMAT_VERSION,
        "state_magic": "TWPN",
        "http_protocol_version": HTTP_PROTOCOL_VERSION,
        "envelopes": ["TWPN1", "TWPN2"],
        "handoffs": ["TWPH1", "TWPH2", "TWPH3"],
        "audit_segments": ["TWAS1"],
        "features": [
            "vector-clock-memory",
            "tombstones",
            "task-checkpoints",
            "effect-records",
            "policy-merge",
            "signed-handoffs",
            "sealed-handoffs",
            "audit-segments",
            "signed-http-challenge",
            "device-bound-tokens",
            "recovery-identity-root",
            "atomic-state-save",
            "policy-digest",
            "trust-pins",
            "timestamp-guards"
        ],
        "trust_pins": ["device", "identity", "audit_head", "policies_sha256", "state_sha256", "max_age_ms"],
        "http_response_headers": ["Cache-Control: no-store", "X-Content-Type-Options: nosniff"],
        "capabilities": capabilities,
    })
}

fn command_protocol(_args: &Args) -> NodeResult<String> {
    Ok(protocol_value().to_string())
}

fn command_capabilities(args: &Args) -> NodeResult<String> {
    let _ = args;
    let mut capabilities: Vec<serde_json::Value> = capability_specs()
        .into_iter()
        .map(|spec| {
            serde_json::json!({"id": spec.id, "scopes": spec.scopes, "available": spec.available})
        })
        .collect();
    let (adapters, adapters_signed) = load_adapters(Path::new(args.get("dir")?))?;
    let dir_state = SubstrateState::from_bytes(
        &fs::read(Path::new(args.get("dir")?).join("state.bin")).unwrap_or_default(),
    )
    .ok();
    let allowed_adapters = dir_state
        .as_ref()
        .and_then(|state| adapter_allowlist(&state.policies));
    let denied_adapters = dir_state
        .as_ref()
        .map(|state| adapter_denylist(&state.policies))
        .unwrap_or_default();
    for adapter in adapters.into_iter().filter(|adapter| {
        !denied_adapters.contains(&adapter.id)
            && allowed_adapters
                .as_ref()
                .map(|allowed| allowed.contains(&adapter.id))
                .unwrap_or(true)
    }) {
        capabilities.push(serde_json::json!({
            "id": adapter.id,
            "scopes": adapter.scopes,
            "available": Path::new(&adapter.command).is_file(),
            "external": true,
            "timeout_ms": adapter.timeout_ms,
            "checksum": adapter.sha256.is_some(),
            "signed": adapters_signed,
        }));
    }
    Ok(serde_json::json!({
        "device": "traceweave-node",
        "capabilities": capabilities,
        "refused_examples": ["mail.send", "payment.charge"]
    })
    .to_string())
}

fn command_effect_execute(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let at = now_millis(args)?;
    let task_id = args.get("task")?.to_string();
    let operation = args.get("operation")?.to_string();
    let capability = args.optional("capability").unwrap_or("file.write").to_string();
    if !capability_available(&capability) {
        return Err(format!("unsupported capability on this device: {capability}"));
    }
    let scope = args.get("scope")?.to_string();
    if scope.is_empty() || scope.contains('/') || scope.contains('\\') || scope == "." || scope == ".." {
        return Err("scope must be a plain file name inside the node effects directory".to_string());
    }
    let content = args.get("content")?.as_bytes().to_vec();

    let request = GrantRequest {
        agent_id: args.optional("agent").unwrap_or("node-agent"),
        task_id: &task_id,
        capability: &capability,
        scope: &scope,
    };
    match authorize(&node.state.grants, &request, at) {
        Decision::Allowed => {}
        other => return Err(format!("capability denied: {other:?}")),
    }

    // Persist the attempt before touching the outside world.
    {
        let checkpoint = task_mut(&mut node, &task_id)?;
        checkpoint
            .begin_effect(&operation, &capability, &scope, at)
            .map_err(|error| format!("begin effect: {error:?}"))?;
    }
    node.save()?;

    let effects = node.dir.join("effects");
    fs::create_dir_all(&effects).map_err(|error| format!("create effects dir: {error}"))?;
    let path = effects.join(&scope);
    if path.exists() {
        // A real duplicate would mean the substrate failed to stop a replay.
        return Err(format!("refusing to overwrite an existing effect file: {}", path.display()));
    }
    fs::write(&path, &content).map_err(|error| format!("write effect: {error}"))?;
    if let Ok(file) = fs::OpenOptions::new().read(true).write(true).open(&path) {
        let _ = file.sync_all();
    }
    let digest = hex_encode(&Sha256::digest(&content));

    if args.optional("crash-after-write") == Some("true") {
        node.state.audit.append(format!("effect-written-unfinished:{operation}:{digest}").as_bytes());
        node.save()?;
        return Err(format!("simulated crash after external write: {digest}"));
    }

    {
        let checkpoint = task_mut(&mut node, &task_id)?;
        checkpoint
            .finish_effect(&operation, EffectOutcome::Succeeded, at)
            .map_err(|error| format!("finish effect: {error:?}"))?;
    }
    node.state.audit.append(format!("effect-completed:{operation}:{digest}").as_bytes());
    node.save()?;
    Ok(serde_json::json!({
        "task": task_id,
        "operation": operation,
        "capability": capability,
        "path": path.display().to_string(),
        "bytes": content.len(),
        "sha256": digest,
    })
    .to_string())
}

/// Model/engine adapter: run one task step on a chosen engine. The task identity, goal and
/// evidence trail stay the same; only the executor changes, and each engine needs its own grant
/// scope so an engine swap cannot silently reuse another engine's authority.
fn decode_chunked(body: &str) -> String {
    let mut out = String::new();
    let mut rest = body;
    loop {
        let Some((size_line, tail)) = rest.split_once("\r\n") else { break };
        let Ok(size) = usize::from_str_radix(size_line.trim(), 16) else { break };
        if size == 0 {
            break;
        }
        if tail.len() < size {
            out.push_str(tail);
            break;
        }
        out.push_str(&tail[..size]);
        rest = tail[size..].strip_prefix("\r\n").unwrap_or(&tail[size..]);
    }
    out
}

fn ollama_generate(model: &str, prompt: &str) -> NodeResult<String> {
    ollama_generate_with_limit(model, prompt, 64)
}

fn ollama_generate_with_limit(model: &str, prompt: &str, num_predict: u32) -> NodeResult<String> {
    use std::io::{Read, Write};
    use std::net::TcpStream;
    let body = serde_json::json!({
        "model": model,
        "prompt": prompt,
        "stream": false,
        "options": {"num_predict": num_predict}
    })
    .to_string();
    let mut stream = TcpStream::connect("127.0.0.1:11434")
        .map_err(|error| format!("ollama is not running: {error}"))?;
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(120)))
        .map_err(|error| format!("timeout: {error}"))?;
    let request = format!(
        "POST /api/generate HTTP/1.1\r\nHost: 127.0.0.1:11434\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    stream.write_all(request.as_bytes()).map_err(|error| format!("ollama send: {error}"))?;
    let mut response = Vec::new();
    stream.read_to_end(&mut response).map_err(|error| format!("ollama read: {error}"))?;
    let text = String::from_utf8_lossy(&response);
    let (headers, raw_body) = text.split_once("\r\n\r\n").unwrap_or(("", ""));
    let body = if headers.to_ascii_lowercase().contains("transfer-encoding: chunked") {
        decode_chunked(raw_body)
    } else {
        raw_body.to_string()
    };
    let value: serde_json::Value = serde_json::from_str(&body)
        .map_err(|error| format!("ollama response: {error}"))?;
    value
        .get("response")
        .and_then(serde_json::Value::as_str)
        .map(|value| value.trim().to_string())
        .ok_or_else(|| "ollama response has no text".to_string())
}

/// Ask a local model to propose plan steps, then store them as a task checkpoint.
fn normalize_plan_step(capability: &str, scope: &str) -> (String, String) {
    match capability {
        "file.write" => {
            let mut name: String = scope
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') { c } else { '_' })
                .collect();
            name = name.trim_matches('_').to_string();
            if name.is_empty() || name == "." || name == ".." {
                name = "note".to_string();
            }
            if !name.contains('.') {
                name.push_str(".md");
            }
            ("file.write".to_string(), name)
        }
        other => (other.to_string(), scope.to_string()),
    }
}

/// Execute the file.write steps of a model-generated plan. Other capabilities are reported as
/// skipped instead of being silently treated as executed.
fn command_add_note(args: &Args) -> NodeResult<String> {
    let dir = PathBuf::from(args.get("dir")?);
    let name = args.get("name")?.to_string();
    if name.is_empty() || name.contains('/') || name == "." || name == ".." {
        return Err("note name must be a plain file name".to_string());
    }
    let notes = dir.join("notes");
    fs::create_dir_all(&notes).map_err(|error| format!("create notes dir: {error}"))?;
    let path = notes.join(&name);
    if path.exists() {
        return Err(format!("note already exists: {name}"));
    }
    let content = args.get("content")?.as_bytes().to_vec();
    let digest = hex_encode(&Sha256::digest(&content));
    fs::write(&path, &content).map_err(|error| format!("write note: {error}"))?;
    Ok(serde_json::json!({"note": name, "bytes": content.len(), "sha256": digest}).to_string())
}

fn command_set_payload(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let task_id = args.get("task")?.to_string();
    let index: u32 = args.get("index")?.parse().map_err(|_| "--index must be a step index".to_string())?;
    let text = args.get("text")?.to_string();
    {
        let checkpoint = task_mut(&mut node, &task_id)?;
        let step = checkpoint
            .steps
            .get_mut(index as usize)
            .ok_or_else(|| format!("unknown step: {index}"))?;
        step.payload = Some(text.clone());
    }
    node.state.audit.append(format!("payload:{task_id}:{index}").as_bytes());
    node.save()?;
    Ok(serde_json::json!({"task": task_id, "index": index, "bytes": text.len()}).to_string())
}

fn command_run_plan(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let at = now_millis(args)?;
    let task_id = args.get("task")?.to_string();
    let content = args.optional("content").unwrap_or("").as_bytes().to_vec();
    let indices: Vec<u32> = node
        .state
        .tasks
        .get(&task_id)
        .ok_or_else(|| format!("unknown task: {task_id}"))?
        .steps
        .iter()
        .filter(|step| matches!(step.status, StepStatus::Pending | StepStatus::Ready))
        .map(|step| step.index)
        .collect();
    let mut executed = Vec::new();
    let mut skipped = Vec::new();
    for index in indices {
        let (capability, scope) = {
            let step = &node.state.tasks[&task_id].steps[index as usize];
            (step.capability.clone(), step.scope.clone())
        };
        let (adapters, _) = load_adapters(&node.dir)?;
        let allowed_adapters = adapter_allowlist(&node.state.policies);
        let denied_adapters = adapter_denylist(&node.state.policies);
        let adapter = adapters
            .iter()
            .filter(|adapter| {
                !denied_adapters.contains(&adapter.id)
                    && allowed_adapters
                        .as_ref()
                        .map(|allowed| allowed.contains(&adapter.id))
                        .unwrap_or(true)
            })
            .find(|adapter| adapter.id == capability)
            .cloned();
        if (!capability_available(&capability) && adapter.is_none()) || capability == "http.post" {
            skipped.push(serde_json::json!({"index": index, "capability": capability, "reason": "not executable by run-plan"}));
            continue;
        }
        let custom_adapter = adapter.filter(|_| !capability_available(&capability));
        let request = GrantRequest {
            agent_id: args.optional("agent").unwrap_or("node-agent"),
            task_id: &task_id,
            capability: &capability,
            scope: &scope,
        };
        match authorize(&node.state.grants, &request, at) {
            Decision::Allowed => {}
            other => {
                skipped.push(serde_json::json!({"index": index, "capability": capability, "reason": format!("{other:?}")}));
                continue;
            }
        }
        let stored_payload = node.state.tasks[&task_id].steps[index as usize]
            .payload
            .clone();
        let step_text: String = args
            .optional(&format!("content-{index}"))
            .map(|value| value.to_string())
            .or(stored_payload)
            .unwrap_or_else(|| String::from_utf8_lossy(&content).to_string());
        let step_content: Vec<u8> = step_text.as_bytes().to_vec();
        if matches!(capability.as_str(), "clipboard.write" | "reminders.create" | "calendar.create")
            && step_content.is_empty()
        {
            skipped.push(serde_json::json!({"index": index, "capability": capability, "reason": "no content for this step"}));
            continue;
        }
        let file_path = if capability == "file.write" {
            let effects = node.dir.join("effects");
            fs::create_dir_all(&effects).map_err(|error| format!("create effects dir: {error}"))?;
            let path = effects.join(&scope);
            if path.exists() {
                skipped.push(serde_json::json!({"index": index, "capability": capability, "reason": "effect file already exists"}));
                continue;
            }
            Some(path)
        } else {
            None
        };
        let operation = format!("step-{index}");
        {
            let checkpoint = task_mut(&mut node, &task_id)?;
            checkpoint
                .begin_effect(&operation, &capability, &scope, at)
                .map_err(|error| format!("begin effect: {error:?}"))?;
        }
        node.save()?;
        let execution: NodeResult<(String, Option<String>)> = (|| match capability.as_str() {
            "file.write" => {
                fs::write(file_path.as_ref().ok_or("missing path")?, &step_content)
                    .map_err(|error| format!("write effect: {error}"))?;
                Ok((hex_encode(&Sha256::digest(&step_content)), None))
            }
            "clipboard.write" => {
                use std::io::Write;
                let mut child = std::process::Command::new("pbcopy")
                    .stdin(std::process::Stdio::piped())
                    .spawn()
                    .map_err(|error| format!("pbcopy: {error}"))?;
                child.stdin.as_mut().ok_or("pbcopy stdin")?.write_all(&step_content)
                    .map_err(|error| format!("pbcopy: {error}"))?;
                child.wait().map_err(|error| format!("pbcopy: {error}"))?;
                Ok((hex_encode(&Sha256::digest(&step_content)), None))
            }
            "reminders.create" | "calendar.create" => {
                let (app, body) = if capability == "reminders.create" {
                    ("Reminders", "tell application \"Reminders\"\n    make new reminder with properties {name:item 1 of argv}\n  end tell")
                } else {
                    ("Calendar", "tell application \"Calendar\"\n    tell calendar 1\n      set startDate to current date\n      make new event with properties {summary:item 1 of argv, start date:startDate, end date:startDate + 3600}\n    end tell\n  end tell")
                };
                let _ = app;
                let script = format!("on run argv\n  {}\nend run", body);
                let output = std::process::Command::new("osascript")
                    .args(["-e", &script, &String::from_utf8_lossy(&step_content)])
                    .output()
                    .map_err(|error| format!("osascript: {error}"))?;
                if !output.status.success() {
                    return Err(format!("osascript failed: {}", String::from_utf8_lossy(&output.stderr).trim()));
                }
                Ok((hex_encode(&Sha256::digest(&step_content)), None))
            }
            "demo.note.read" => {
                // A scope that names a note under notes/ is read for real; otherwise the step
                // payload is used (Android's synthetic scope has no local note).
                let note_path = node.dir.join("notes").join(&scope);
                if note_path.is_file() {
                    let bytes = fs::read(&note_path).map_err(|error| format!("read note: {error}"))?;
                    let digest = hex_encode(&Sha256::digest(&bytes));
                    Ok((digest.clone(), Some(format!("note:{scope}:sha256:{digest}"))))
                } else {
                    let text = String::from_utf8_lossy(&step_content).trim().to_string();
                    Ok((hex_encode(&Sha256::digest(&step_content)), Some(format!("note-payload:{text}"))))
                }
            }
            "builtin.synthesis" => {
                let text = String::from_utf8_lossy(&step_content).trim().to_string();
                // The step scope can name the model (`ollama:<model>`); otherwise use the node default.
                let model = match scope.strip_prefix("ollama:") {
                    Some(model) if !model.is_empty() => model.to_string(),
                    _ => std::env::var("TRACEWEAVE_SYNTHESIS_MODEL")
                        .unwrap_or_else(|_| "qwen2.5:1.5b".to_string()),
                };
                let model_grant = GrantRequest {
                    agent_id: args.optional("agent").unwrap_or("node-agent"),
                    task_id: &task_id,
                    capability: "engine.run",
                    scope: &format!("ollama:{model}"),
                };
                let model_allowed = matches!(
                    authorize(&node.state.grants, &model_grant, at),
                    Decision::Allowed
                );
                let ollama_up = std::net::TcpStream::connect("127.0.0.1:11434").is_ok();
                let strict = args.optional("strict") == Some("true")
                    || node.dir.join(".strict-synthesis").exists()
                    || node
                        .state
                        .policies
                        .get("strict_synthesis")
                        .copied()
                        .unwrap_or(false);
                let allowlist: Vec<String> = node
                    .state
                    .policies
                    .iter()
                    .filter(|(name, value)| **value && name.starts_with("allow_model."))
                    .map(|(name, _)| name["allow_model.".len()..].to_string())
                    .collect();
                let model_permitted = allowlist.is_empty() || allowlist.iter().any(|allowed| {
                    allowed == &model || allowed == &format!("ollama:{model}")
                });
                if !model_permitted {
                    if strict {
                        return Err(format!("model is not in the allowlist: {model}"));
                    }
                    return Ok((
                        hex_encode(&Sha256::digest(&step_content)),
                        Some(format!("synthesis:model-not-allowed:{model}")),
                    ));
                }
                if !model_allowed {
                    if strict {
                        return Err("builtin.synthesis requires an engine.run model grant".to_string());
                    }
                    Ok((
                        hex_encode(&Sha256::digest(&step_content)),
                        Some(format!("synthesis:model-grant-missing:{text}")),
                    ))
                } else if ollama_up {
                    match ollama_generate_with_limit(&model, &text, 128) {
                        Ok(response) => Ok((
                            hex_encode(&Sha256::digest(response.as_bytes())),
                            Some(format!("ollama:{model}:{response}")),
                        )),
                        Err(error) => Ok((
                            hex_encode(&Sha256::digest(&step_content)),
                            Some(format!("synthesis-fallback:{error}:{text}")),
                        )),
                    }
                } else {
                    Ok((
                        hex_encode(&Sha256::digest(&step_content)),
                        Some(format!("synthesis:{}", text)),
                    ))
                }
            }
            "engine.run" => {
                if scope == "native" {
                    Ok((hex_encode(&Sha256::digest(&step_content)), None))
                } else if let Some(model) = scope.strip_prefix("ollama:") {
                    let response = ollama_generate(model, &String::from_utf8_lossy(&step_content))?;
                    Ok((hex_encode(&Sha256::digest(response.as_bytes())), Some(response)))
                } else {
                    Err(format!("unsupported engine scope in run-plan: {scope}"))
                }
            }
            other => {
                let adapter = custom_adapter
                    .as_ref()
                    .ok_or_else(|| format!("unsupported capability in run-plan: {other}"))?;
                if !Path::new(&adapter.command).is_file() {
                    return Err(format!("adapter command missing: {}", adapter.command));
                }
                let text = String::from_utf8_lossy(&step_content).to_string();
                let args: Vec<String> = adapter
                    .args
                    .iter()
                    .map(|arg| arg.replace("{{content}}", &text).replace("{{scope}}", &scope))
                    .collect();
                let stdout = run_adapter(adapter, &args)?;
                Ok((hex_encode(&Sha256::digest(&step_content)), Some(stdout)))
            }
        })();
        match execution {
            Ok((digest, evidence)) => {
                {
                    let checkpoint = task_mut(&mut node, &task_id)?;
                    checkpoint
                        .finish_effect(&operation, EffectOutcome::Succeeded, at)
                        .map_err(|error| format!("finish effect: {error:?}"))?;
                    if let Some(step) = checkpoint.steps.get_mut(index as usize) {
                        if let Some(text) = evidence {
                            step.evidence.push(format!("plan:{scope}:{digest}:{}", text.chars().take(120).collect::<String>()));
                        }
                    }
                    if !step_text.is_empty() {
                        if let Some(step) = checkpoint.steps.get_mut(index as usize) {
                            step.payload = Some(step_text.clone());
                        }
                    }
                    checkpoint
                        .mark_step(index, StepStatus::Completed, at)
                        .map_err(|error| format!("complete step: {error:?}"))?;
                }
                node.state.audit.append(format!("plan-step:{index}:{digest}").as_bytes());
                node.save()?;
                executed.push(serde_json::json!({"index": index, "capability": capability, "scope": scope, "sha256": digest}));
            }
            Err(error) => {
                {
                    let checkpoint = task_mut(&mut node, &task_id)?;
                    checkpoint
                        .finish_effect(&operation, EffectOutcome::Failed, at)
                        .map_err(|finish| format!("finish effect: {finish:?}"))?;
                }
                node.save()?;
                skipped.push(serde_json::json!({"index": index, "capability": capability, "reason": error}));
            }
        }
    }
    if let Some(task) = node.state.tasks.get_mut(&task_id) {
        task.refresh_status();
    }
    node.save()?;
    let task = node.state.tasks.get(&task_id).ok_or("task vanished")?;
    Ok(serde_json::json!({
        "task_id": task_id,
        "executed": executed,
        "skipped": skipped,
        "status": serde_json::to_value(task.status).unwrap_or(serde_json::Value::Null),
    })
    .to_string())
}

fn command_plan_task(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let at = now_millis(args)?;
    let task_id = args.get("task")?.to_string();
    let goal = args.get("goal")?.to_string();
    let model = args.optional("model").unwrap_or("qwen2.5:1.5b").to_string();
    let capability = "engine.plan".to_string();
    let scope = format!("ollama:{model}");
    let request = GrantRequest {
        agent_id: args.optional("agent").unwrap_or("node-agent"),
        task_id: &task_id,
        capability: &capability,
        scope: &scope,
    };
    match authorize(&node.state.grants, &request, at) {
        Decision::Allowed => {}
        other => return Err(format!("capability denied: {other:?}")),
    }
    let available: Vec<&str> = capability_specs().iter().filter(|spec| spec.available).map(|spec| spec.id).collect();
    let prompt = format!(
        "Return ONLY a JSON array (max 8 entries) of steps for this goal. Each entry: {{\"capability\":\"name\",\"scope\":\"scope\"}}. Use only these capabilities: {}. Goal: {goal}",
        available.join(", ")
    );
    let response = ollama_generate_with_limit(&model, &prompt, 256)?;
    let start = response.find('[').ok_or("model returned no JSON array")?;
    let end = response.rfind(']').ok_or("model returned no JSON array")?;
    let steps: Vec<serde_json::Value> = serde_json::from_str(&response[start..=end])
        .map_err(|error| format!("model plan is not valid JSON: {error}"))?;
    if steps.is_empty() || steps.len() > 12 {
        return Err("model plan must contain 1..=12 steps".to_string());
    }
    let mut checkpoint_steps = Vec::new();
    for (index, step) in steps.iter().enumerate() {
        let capability = step.get("capability").and_then(serde_json::Value::as_str).unwrap_or("builtin.synthesis");
        let scope = step.get("scope").and_then(serde_json::Value::as_str).unwrap_or("default");
        let (capability, scope) = normalize_plan_step(capability, scope);
        checkpoint_steps.push(CheckpointStep {
            index: index as u32,
            capability,
            scope,
            status: StepStatus::Pending,
            evidence: Vec::new(),
            payload: None,
        });
    }
    let plan_digest = hex_encode(&Sha256::digest(response.as_bytes()));
    let mut checkpoint = TaskCheckpoint::new(task_id.clone(), goal, checkpoint_steps);
    checkpoint.updated_at = at;
    node.state.put_task(checkpoint).map_err(|error| format!("task: {error}"))?;
    if let Some(task) = node.state.tasks.get_mut(&task_id) {
        task.refresh_status();
    }
    node.state.audit.append(format!("planned:{model}:{plan_digest}").as_bytes());
    node.save()?;
    let task = node.state.tasks.get(&task_id).ok_or("task vanished")?;
    Ok(serde_json::json!({
        "task_id": task.task_id,
        "goal": task.goal,
        "model": model,
        "plan_sha256": plan_digest,
        "steps": task.steps.iter().map(|step| serde_json::json!({
            "index": step.index,
            "capability": step.capability,
            "scope": step.scope,
            "status": serde_json::to_value(step.status).unwrap_or(serde_json::Value::Null),
        })).collect::<Vec<_>>(),
        "status": serde_json::to_value(task.status).map_err(|error| format!("status: {error}"))?,
        "needs_authorization": task.needs_authorization,
    })
    .to_string())
}

fn command_engine_run(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let at = now_millis(args)?;
    let task_id = args.get("task")?.to_string();
    let engine = args.get("engine")?.to_string();
    if engine != "native" && engine != "openssl" && engine != "ollama" {
        return Err("engine must be native, openssl or ollama".to_string());
    }
    let model = args.optional("model").unwrap_or("qwen2.5:1.5b").to_string();
    let input = args.get("input")?.as_bytes().to_vec();
    let capability = "engine.run".to_string();
    let scope = if engine == "ollama" { format!("ollama:{model}") } else { engine.clone() };
    let request = GrantRequest {
        agent_id: args.optional("agent").unwrap_or("node-agent"),
        task_id: &task_id,
        capability: &capability,
        scope: &scope,
    };
    match authorize(&node.state.grants, &request, at) {
        Decision::Allowed => {}
        other => return Err(format!("capability denied: {other:?}")),
    }

    let mut evidence_value = String::new();
    let digest = match engine.as_str() {
        "native" => hex_encode(&Sha256::digest(&input)),
        "openssl" => {
            use std::io::Write;
            use std::process::{Command, Stdio};
            let mut child = Command::new("openssl")
                .args(["dgst", "-sha256"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .map_err(|error| format!("spawn openssl: {error}"))?;
            child
                .stdin
                .as_mut()
                .ok_or("openssl stdin")?
                .write_all(&input)
                .map_err(|error| format!("openssl stdin: {error}"))?;
            let output = child.wait_with_output().map_err(|error| format!("openssl: {error}"))?;
            if !output.status.success() {
                return Err(format!("openssl failed: {}", String::from_utf8_lossy(&output.stderr)));
            }
            String::from_utf8_lossy(&output.stdout)
                .split_whitespace()
                .last()
                .ok_or("openssl produced no digest")?
                .trim()
                .to_string()
        }
        "ollama" => {
            let response = ollama_generate(&model, &String::from_utf8_lossy(&input))?;
            evidence_value = response.clone();
            hex_encode(&Sha256::digest(response.as_bytes()))
        }
        _ => unreachable!(),
    };

    {
        let checkpoint = task_mut(&mut node, &task_id)?;
        let step = checkpoint.steps.get_mut(0).ok_or("task has no step 0")?;
        if step.evidence.len() >= 16 {
            return Err("too many evidence entries on step 0".to_string());
        }
        if evidence_value.is_empty() {
            step.evidence.push(format!("engine:{engine}:sha256:{digest}"));
        } else {
            step.evidence.push(format!("engine:ollama:{model}:sha256:{digest}:{}", &evidence_value.chars().take(120).collect::<String>()));
        }
        step.status = StepStatus::Completed;
        checkpoint.updated_at = at;
        checkpoint.refresh_status();
    }
    node.state.audit.append(format!("engine-run:{engine}:{digest}").as_bytes());
    node.save()?;
    let checkpoint = node.state.tasks.get(&task_id).ok_or("task vanished")?;
    Ok(serde_json::json!({
        "task_id": checkpoint.task_id,
        "goal": checkpoint.goal,
        "engine": engine,
        "digest": digest,
        "evidence": checkpoint.steps[0].evidence,
    })
    .to_string())
}

/// Real network capability for local fixtures: POST to a loopback HTTP endpoint. Used to prove
/// that a non-filesystem side effect also happens exactly once across a resume.
fn command_http_effect(args: &Args) -> NodeResult<String> {
    use std::io::{Read, Write};
    use std::net::TcpStream;

    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let at = now_millis(args)?;
    let task_id = args.get("task")?.to_string();
    let operation = args.get("operation")?.to_string();
    let url = args.get("url")?.to_string();
    let body = args.get("body")?.as_bytes().to_vec();
    let rest = url.strip_prefix("http://").ok_or("only http:// loopback URLs are allowed")?;
    let (authority, path) = match rest.split_once('/') {
        Some((authority, path)) => (authority.to_string(), format!("/{path}")),
        None => (rest.to_string(), "/".to_string()),
    };
    if !(authority.starts_with("127.0.0.1:") || authority.starts_with("localhost:")) {
        return Err("only 127.0.0.1/localhost endpoints are allowed".to_string());
    }
    let capability = "http.post".to_string();
    let request = GrantRequest {
        agent_id: args.optional("agent").unwrap_or("node-agent"),
        task_id: &task_id,
        capability: &capability,
        scope: &authority,
    };
    match authorize(&node.state.grants, &request, at) {
        Decision::Allowed => {}
        other => return Err(format!("capability denied: {other:?}")),
    }
    {
        let checkpoint = task_mut(&mut node, &task_id)?;
        checkpoint
            .begin_effect(&operation, &capability, &authority, at)
            .map_err(|error| format!("begin effect: {error:?}"))?;
    }
    node.save()?;

    let mut stream = TcpStream::connect(&authority).map_err(|error| format!("connect {authority}: {error}"))?;
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(5)))
        .map_err(|error| format!("timeout: {error}"))?;
    let request_text = format!(
        "POST {path} HTTP/1.1\r\nHost: {authority}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(request_text.as_bytes()).map_err(|error| format!("send headers: {error}"))?;
    stream.write_all(&body).map_err(|error| format!("send body: {error}"))?;
    let mut response = Vec::new();
    let _ = stream.read_to_end(&mut response);
    let status = String::from_utf8_lossy(&response).lines().next().unwrap_or("").to_string();
    let digest = hex_encode(&Sha256::digest(&body));

    if args.optional("crash-after-send") == Some("true") {
        node.state.audit.append(format!("http-sent-unfinished:{operation}:{digest}").as_bytes());
        node.save()?;
        return Err(format!("simulated crash after HTTP send: {status}"));
    }
    {
        let checkpoint = task_mut(&mut node, &task_id)?;
        checkpoint
            .finish_effect(&operation, EffectOutcome::Succeeded, at)
            .map_err(|error| format!("finish effect: {error:?}"))?;
    }
    node.state.audit.append(format!("http-completed:{operation}:{digest}").as_bytes());
    node.save()?;
    Ok(serde_json::json!({
        "task": task_id,
        "operation": operation,
        "url": url,
        "status": status,
        "bytes": body.len(),
        "sha256": digest,
    })
    .to_string())
}

/// macOS clipboard capability: a real OS side effect outside the filesystem.
fn command_clipboard_effect(args: &Args) -> NodeResult<String> {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let at = now_millis(args)?;
    let task_id = args.get("task")?.to_string();
    let operation = args.get("operation")?.to_string();
    let text = args.get("text")?.to_string();
    let capability = "clipboard.write".to_string();
    let scope = "clipboard".to_string();
    let request = GrantRequest {
        agent_id: args.optional("agent").unwrap_or("node-agent"),
        task_id: &task_id,
        capability: &capability,
        scope: &scope,
    };
    match authorize(&node.state.grants, &request, at) {
        Decision::Allowed => {}
        other => return Err(format!("capability denied: {other:?}")),
    }
    {
        let checkpoint = task_mut(&mut node, &task_id)?;
        checkpoint
            .begin_effect(&operation, &capability, &scope, at)
            .map_err(|error| format!("begin effect: {error:?}"))?;
    }
    node.save()?;

    let mut child = Command::new("pbcopy")
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|error| format!("pbcopy unavailable: {error}"))?;
    child
        .stdin
        .as_mut()
        .ok_or("pbcopy stdin")?
        .write_all(text.as_bytes())
        .map_err(|error| format!("pbcopy stdin: {error}"))?;
    let status = child.wait().map_err(|error| format!("pbcopy: {error}"))?;
    if !status.success() {
        return Err("pbcopy failed".to_string());
    }
    let digest = hex_encode(&Sha256::digest(text.as_bytes()));

    if args.optional("crash-after-send") == Some("true") {
        node.state.audit.append(format!("clipboard-written-unfinished:{operation}:{digest}").as_bytes());
        node.save()?;
        return Err(format!("simulated crash after clipboard write: {digest}"));
    }
    {
        let checkpoint = task_mut(&mut node, &task_id)?;
        checkpoint
            .finish_effect(&operation, EffectOutcome::Succeeded, at)
            .map_err(|error| format!("finish effect: {error:?}"))?;
    }
    node.state.audit.append(format!("clipboard-completed:{operation}:{digest}").as_bytes());
    node.save()?;
    Ok(serde_json::json!({
        "task": task_id,
        "operation": operation,
        "capability": capability,
        "bytes": text.len(),
        "sha256": digest,
    })
    .to_string())
}

/// macOS Reminders capability: a real application-level side effect.
fn command_reminder_effect(args: &Args) -> NodeResult<String> {
    use std::process::Command;

    const CREATE: &str = "on run argv\n  tell application \"Reminders\"\n    make new reminder with properties {name:item 1 of argv}\n  end tell\nend run";
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let at = now_millis(args)?;
    let task_id = args.get("task")?.to_string();
    let operation = args.get("operation")?.to_string();
    let name = args.get("name")?.to_string();
    let capability = "reminders.create".to_string();
    let scope = "reminders".to_string();
    let request = GrantRequest {
        agent_id: args.optional("agent").unwrap_or("node-agent"),
        task_id: &task_id,
        capability: &capability,
        scope: &scope,
    };
    match authorize(&node.state.grants, &request, at) {
        Decision::Allowed => {}
        other => return Err(format!("capability denied: {other:?}")),
    }
    {
        let checkpoint = task_mut(&mut node, &task_id)?;
        checkpoint
            .begin_effect(&operation, &capability, &scope, at)
            .map_err(|error| format!("begin effect: {error:?}"))?;
    }
    node.save()?;

    let output = Command::new("osascript")
        .args(["-e", CREATE, &name])
        .output()
        .map_err(|error| format!("osascript unavailable: {error}"))?;
    if !output.status.success() {
        return Err(format!("Reminders rejected the request: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    let digest = hex_encode(&Sha256::digest(name.as_bytes()));

    if args.optional("crash-after-send") == Some("true") {
        node.state.audit.append(format!("reminder-created-unfinished:{operation}:{digest}").as_bytes());
        node.save()?;
        return Err(format!("simulated crash after reminder creation: {digest}"));
    }
    {
        let checkpoint = task_mut(&mut node, &task_id)?;
        checkpoint
            .finish_effect(&operation, EffectOutcome::Succeeded, at)
            .map_err(|error| format!("finish effect: {error:?}"))?;
    }
    node.state.audit.append(format!("reminder-completed:{operation}:{digest}").as_bytes());
    node.save()?;
    Ok(serde_json::json!({
        "task": task_id,
        "operation": operation,
        "capability": capability,
        "name": name,
        "sha256": digest,
    })
    .to_string())
}

/// macOS Calendar capability: creates one event on the first calendar.
fn command_calendar_effect(args: &Args) -> NodeResult<String> {
    use std::process::Command;

    const CREATE: &str = "on run argv\n  tell application \"Calendar\"\n    tell calendar 1\n      set startDate to current date\n      make new event with properties {summary:item 1 of argv, start date:startDate, end date:startDate + 3600}\n    end tell\n  end tell\nend run";
    if !capability_available("calendar.create") {
        return Err("unsupported capability on this device: calendar.create".to_string());
    }
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let at = now_millis(args)?;
    let task_id = args.get("task")?.to_string();
    let operation = args.get("operation")?.to_string();
    let name = args.get("name")?.to_string();
    let capability = "calendar.create".to_string();
    let scope = "calendar".to_string();
    let request = GrantRequest {
        agent_id: args.optional("agent").unwrap_or("node-agent"),
        task_id: &task_id,
        capability: &capability,
        scope: &scope,
    };
    match authorize(&node.state.grants, &request, at) {
        Decision::Allowed => {}
        other => return Err(format!("capability denied: {other:?}")),
    }
    {
        let checkpoint = task_mut(&mut node, &task_id)?;
        checkpoint
            .begin_effect(&operation, &capability, &scope, at)
            .map_err(|error| format!("begin effect: {error:?}"))?;
    }
    node.save()?;

    let output = Command::new("osascript")
        .args(["-e", CREATE, &name])
        .output()
        .map_err(|error| format!("osascript unavailable: {error}"))?;
    if !output.status.success() {
        return Err(format!("Calendar rejected the request: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    let digest = hex_encode(&Sha256::digest(name.as_bytes()));
    if args.optional("crash-after-send") == Some("true") {
        node.state.audit.append(format!("calendar-created-unfinished:{operation}:{digest}").as_bytes());
        node.save()?;
        return Err(format!("simulated crash after calendar creation: {digest}"));
    }
    {
        let checkpoint = task_mut(&mut node, &task_id)?;
        checkpoint
            .finish_effect(&operation, EffectOutcome::Succeeded, at)
            .map_err(|error| format!("finish effect: {error:?}"))?;
    }
    node.state.audit.append(format!("calendar-completed:{operation}:{digest}").as_bytes());
    node.save()?;
    Ok(serde_json::json!({
        "task": task_id,
        "operation": operation,
        "capability": capability,
        "name": name,
        "sha256": digest,
    })
    .to_string())
}

fn command_resume(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let task_id = args.get("task")?.to_string();
    {
        let checkpoint = task_mut(&mut node, &task_id)?;
        checkpoint.needs_authorization = true;
    }
    node.state.audit.append(format!("resume-requested:{task_id}").as_bytes());
    node.save()?;
    let checkpoint = node.state.tasks.get(&task_id).ok_or("task vanished")?;
    Ok(serde_json::to_string(&checkpoint.resume_view()).map_err(|error| format!("view: {error}"))?)
}

fn command_init(args: &Args) -> NodeResult<String> {
    let dir = PathBuf::from(args.get("dir")?);
    fs::create_dir_all(&dir).map_err(|error| format!("create {}: {error}", dir.display()))?;
    if dir.join("state.bin").is_file() && args.optional("force").is_none() {
        return Err(format!("{} already initialized", dir.display()));
    }
    let at = now_millis(args)?;
    let (identity, device) = if let Some(secret) = args.optional("recovery-secret") {
        // PRS simulation: the personal identity root is derived from a high-entropy recovery
        // secret with a fixed domain salt, so the same secret rebuilds the same identity on a
        // new device. Production replaces this with a 24-word mnemonic + optional passphrase.
        let mut seed = [0u8; 32];
        pbkdf2::pbkdf2_hmac::<Sha256>(secret.as_bytes(), b"traceweave-recovery-v1", 200_000, &mut seed);
        let identity_path = dir.join("identity.key");
        if identity_path.is_file() {
            let stored = fs::read(&identity_path).map_err(|error| format!("read identity seed: {error}"))?;
            if stored != seed {
                return Err("this directory already has a different identity; use a fresh --dir".to_string());
            }
        } else {
            write_private(&identity_path, &seed)?;
        }
        let identity = NodeKey::Software(signing_key_from_seed(&seed)?);
        let device = NodeKey::Software(signing_key_from_seed(&load_or_create_seed(&dir.join("device.key"))?)?);
        (identity, device)
    } else if let Some(tag) = args.optional("key-agent-tag") {
        let identity_tag = format!("{tag}-identity");
        let device_tag = format!("{tag}-device");
        let identity = NodeKey::Agent { spki: key_agent_create(&identity_tag)?, tag: identity_tag };
        let device = NodeKey::Agent { spki: key_agent_create(&device_tag)?, tag: device_tag };
        fs::write(dir.join(KEY_AGENT_MARKER), format!("{tag}\n"))
            .map_err(|error| format!("write key-agent marker: {error}"))?;
        (identity, device)
    } else if let Some(service) = args.optional("secret-service") {
        let identity = NodeKey::Software(signing_key_from_seed(&secret_seed(service, "traceweave-identity")?)?);
        let device = NodeKey::Software(signing_key_from_seed(&secret_seed(service, "traceweave-device")?)?);
        fs::write(dir.join(SECRET_SERVICE_MARKER), format!("{service}\n"))
            .map_err(|error| format!("write secret-service marker: {error}"))?;
        (identity, device)
    } else {
        match args.optional("keychain-service") {
        Some(service) => {
            let identity = NodeKey::Software(signing_key_from_seed(&keychain_seed(service, KEYCHAIN_IDENTITY)?)?);
            let device = NodeKey::Software(signing_key_from_seed(&keychain_seed(service, KEYCHAIN_DEVICE)?)?);
            fs::write(dir.join(KEYCHAIN_MARKER), format!("{service}\n"))
                .map_err(|error| format!("write keychain marker: {error}"))?;
            (identity, device)
        }
        None => (
            NodeKey::Software(signing_key_from_seed(&load_or_create_seed(&dir.join("identity.key"))?)?),
            NodeKey::Software(signing_key_from_seed(&load_or_create_seed(&dir.join("device.key"))?)?),
        ),
        }
    };
    let device_id = format!("node-{}", &hex_encode(&fingerprint(&device.public_der()))[..16]);

    let mut book = IdentityBook::genesis(identity.public_der(), at).map_err(|error| format!("genesis: {error}"))?;
    book.enroll(enrollment(&identity, device.public_der(), &device_id, at)?)
        .map_err(|error| format!("enroll: {error}"))?;
    let mut state = SubstrateState::new();
    state.set_identity(book);
    let node = Node { dir, state, identity, device, device_id, _lock: None };
    node.save()?;

    Ok(serde_json::json!({
        "initialized": node.dir.display().to_string(),
        "device_id": node.device_id,
        "device_fingerprint": node.fingerprint_hex(),
        "identity_fingerprint": hex_encode(&fingerprint(&node.identity.public_der())),
    })
    .to_string())
}

fn command_show(args: &Args) -> NodeResult<String> {
    let node = Node::open_readonly(Path::new(args.get("dir")?))?;
    let bytes = node.state.canonical_bytes().map_err(|error| format!("encode: {error}"))?;
    let digest: String = Sha256::digest(&bytes).iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(serde_json::json!({
        "device_id": node.device_id,
        "device_fingerprint": node.fingerprint_hex(),
        "identity_fingerprint": hex_encode(&fingerprint(&node.identity.public_der())),
        "memories": node.state.live_memory_count(),
        "tombstones": node.state.tombstone_count(),
        "tasks": node.state.tasks.len(),
        "grants": node.state.grants.len(),
        "audit_entries": node.state.audit.len(),
        "state_bytes": bytes.len(),
        "state_sha256": digest,
    })
    .to_string())
}

fn command_from_archive(args: &Args) -> NodeResult<String> {
    let archive = fs::read(args.get("archive")?).map_err(|error| format!("read archive: {error}"))?;
    let state = archive_to_state(args.get("passphrase")?, &archive, args.get("from-device")?)?;
    let out = PathBuf::from(args.get("out")?);
    let bytes = state.canonical_bytes().map_err(|error| format!("encode: {error}"))?;
    fs::write(&out, &bytes).map_err(|error| format!("write {}: {error}", out.display()))?;
    Ok(serde_json::json!({
        "out": out.display().to_string(),
        "from_device": args.get("from-device")?,
        "memories": state.live_memory_count(),
        "tombstones": state.tombstone_count(),
        "tasks": state.tasks.len(),
        "grants": state.grants.len(),
        "bytes": bytes.len(),
    })
    .to_string())
}

fn command_merge_state(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let signed_at: i64 = args.get("signed-at")?.parse().map_err(|_| "--signed-at must be unix milliseconds".to_string())?;
    let bytes = fs::read(args.get("in")?).map_err(|error| format!("read state: {error}"))?;
    let incoming = SubstrateState::from_bytes(&bytes).map_err(|error| format!("incoming: {error}"))?;
    let from = args.get("from-device")?.to_string();
    let (memories, tasks, dropped, conflicts) = merge_incoming(&mut node, &incoming, &from, signed_at, args.optional("accept-incoming") == Some("true"))?;
    node.save()?;
    Ok(serde_json::json!({
        "from_device": from,
        "signed_at": signed_at,
        "memories_merged": memories,
        "tasks_added": tasks,
        "grants_not_imported": dropped,
        "task_conflicts": conflicts,
    })
    .to_string())
}

/// Import a device-signed handoff: `TWPH1 | u64 signed_at | u32 spki_len | spki |
/// u32 state_len | state | u32 sig_len | sig`. The signature covers
/// `domain || signed_at || state`; the device is resolved by SHA-256(spki), not by a caller label.
fn open_signed_handoff(bytes: &[u8]) -> NodeResult<(Vec<u8>, i64, Vec<u8>)> {
    if bytes.len() < 5 + 8 + 4 + 4 + 4 || &bytes[..5] != HANDOFF_MAGIC {
        return Err("not a TWPH1 signed handoff".to_string());
    }
    let mut cursor = 5;
    let signed_at = i64::from_be_bytes(
        bytes.get(cursor..cursor + 8).ok_or("truncated handoff")?.try_into().map_err(|_| "truncated signed_at")?,
    );
    cursor += 8;
    let spki_len = read_u32(bytes, &mut cursor)?;
    let spki = bytes.get(cursor..cursor + spki_len).ok_or("truncated spki")?.to_vec();
    cursor += spki_len;
    let state_len = read_u32(bytes, &mut cursor)?;
    let state = bytes.get(cursor..cursor + state_len).ok_or("truncated state")?.to_vec();
    cursor += state_len;
    let sig_len = read_u32(bytes, &mut cursor)?;
    let signature = bytes.get(cursor..cursor + sig_len).ok_or("truncated signature")?.to_vec();
    cursor += sig_len;
    if cursor != bytes.len() {
        return Err("trailing bytes in signed handoff".to_string());
    }
    let mut message = Vec::with_capacity(HANDOFF_DOMAIN.len() + 8 + state.len());
    message.extend_from_slice(HANDOFF_DOMAIN);
    message.extend_from_slice(&signed_at.to_be_bytes());
    message.extend_from_slice(&state);
    if !verify_der(&spki, &message, &signature) {
        return Err("handoff signature does not verify".to_string());
    }
    Ok((spki, signed_at, state))
}

fn command_import_signed(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let bytes = fs::read(args.get("in")?).map_err(|error| format!("read handoff: {error}"))?;
    let (spki, signed_at, state_bytes) = open_signed_handoff(&bytes)?;
    ensure_fresh_signed_at(signed_at, args.optional("max-age-ms"))?;
    let device_fingerprint = fingerprint(&spki);
    let identity_book = node.state.identity.clone();
    let device_id = identity_book
        .as_ref()
        .and_then(|book| book.device_for_fingerprint(&device_fingerprint))
        .map(|entry| entry.device_id.clone())
        .ok_or_else(|| format!("handoff device is not enrolled: {}", hex_encode(&device_fingerprint)))?;
    ensure_handoff_device_active(identity_book.as_ref(), &device_id, signed_at)?;

    ensure_fresh_signed_at(signed_at, args.optional("max-age-ms"))?;
    let incoming = SubstrateState::from_bytes(&state_bytes)
        .map_err(|error| format!("incoming state: {error}"))?;
    if let Some(expected) = args.optional("expected-device-pubkey") {
        let actual = hex_encode(&spki);
        if !actual.eq_ignore_ascii_case(expected) {
            return Err(format!("device key mismatch: expected {expected}, got {actual}"));
        }
    }
    let (identity_fingerprint, identity_matches) = identity_match_fields(&node, &incoming);
    if let Some(expected) = args.optional("expected-audit-head") {
        let actual = incoming
            .audit
            .entries()
            .last()
            .map(|entry| hex_encode(&entry.hash))
            .unwrap_or_else(|| "0".repeat(64));
        if !actual.eq_ignore_ascii_case(expected) {
            return Err(format!("audit head mismatch: expected {expected}, got {actual}"));
        }
    }
    if let Some(expected) = args.optional("expected-policies-sha256") {
        let actual = policies_digest(&incoming.policies);
        if actual != expected {
            return Err(format!("policies mismatch: expected {expected}, got {actual}"));
        }
    }
    if let Some(expected) = args.optional("expected-state-sha256") {
        let bytes = incoming.canonical_bytes().map_err(|error| format!("encode: {error}"))?;
        let actual = hex_encode(&Sha256::digest(&bytes));
        if !actual.eq_ignore_ascii_case(expected) {
            return Err(format!("state mismatch: expected {expected}, got {actual}"));
        }
    }
    let (memories, tasks, dropped, conflicts) = merge_incoming(&mut node, &incoming, &device_id, signed_at, args.optional("accept-incoming") == Some("true"))?;
    node.save()?;
    Ok(serde_json::json!({
        "device_id": device_id,
        "device_fingerprint": hex_encode(&device_fingerprint),
        "signed_at": signed_at,
        "identity_fingerprint": identity_fingerprint,
        "identity_matches": identity_matches,
        "memories_merged": memories,
        "tasks_added": tasks,
        "grants_not_imported": dropped,
        "task_conflicts": conflicts,
    })
    .to_string())
}

const PIN_SIGNING_DOMAIN: &[u8] = b"traceweave-pin-file-v1";

fn command_pin_sign(args: &Args) -> NodeResult<String> {
    let node = Node::open_readonly(Path::new(args.get("dir")?))?;
    let bytes = fs::read(args.get("in")?).map_err(|error| format!("read pin: {error}"))?;
    let pin: serde_json::Value = serde_json::from_slice(&bytes).map_err(|error| format!("pin: {error}"))?;
    if !pin.is_object() {
        return Err("pin file must be a JSON object".to_string());
    }
    let encoded = serde_json::to_vec(&pin).map_err(|error| format!("pin encode: {error}"))?;
    let mut message = PIN_SIGNING_DOMAIN.to_vec();
    message.extend_from_slice(&encoded);
    let signature = node.identity.sign(&message)?;
    let envelope = serde_json::json!({
        "version": 1,
        "pin": pin,
        "signer_spki": hex_encode(&node.identity.public_der()),
        "signature": hex_encode(&signature),
    });
    let out = args.get("out")?;
    write_atomic(Path::new(out), &serde_json::to_vec_pretty(&envelope).map_err(|error| format!("envelope: {error}"))?)
        .map_err(|error| format!("write {out}: {error}"))?;
    Ok(serde_json::json!({
        "out": out,
        "signer_fingerprint": hex_encode(&fingerprint(&node.identity.public_der())),
        "pin_keys": envelope["pin"].as_object().map(|object| object.len()).unwrap_or(0),
    })
    .to_string())
}

fn command_key(args: &Args) -> NodeResult<String> {
    let node = Node::open_readonly(Path::new(args.get("dir")?))?;
    Ok(serde_json::json!({
        "device_id": node.device_id,
        "device_pubkey": hex_encode(&node.device.public_der()),
        "device_fingerprint": node.fingerprint_hex(),
        "identity_pubkey": hex_encode(&node.identity.public_der()),
        "identity_fingerprint": hex_encode(&fingerprint(&node.identity.public_der())),
    })
    .to_string())
}

fn command_trust(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let at = now_millis(args)?;
    let peer_id = args.get("device-id")?.to_string();
    let peer_pubkey = hex_decode(args.get("device-pubkey")?)?;
    let record = enrollment(&node.identity, peer_pubkey, &peer_id, at)?;
    let mut book = current_identity_book(&node)?;
    book.enroll(record).map_err(|error| format!("enroll: {error}"))?;
    set_book(&mut node, book);
    node.state.audit.append(format!("trusted:{peer_id}").as_bytes());
    node.save()?;
    Ok(serde_json::json!({"trusted": peer_id, "at": at}).to_string())
}

fn command_revoke(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let at = now_millis(args)?;
    let peer_id = args.get("device-id")?.to_string();
    let reason = args.get("reason")?.to_string();
    let record = revocation(&node.identity, &peer_id, at, &reason)?;
    let mut book = current_identity_book(&node)?;
    book.revoke(record).map_err(|error| format!("revoke: {error}"))?;
    set_book(&mut node, book);
    node.state.audit.append(format!("revoked:{peer_id}").as_bytes());
    node.save()?;
    Ok(serde_json::json!({"revoked": peer_id, "at": at, "reason": reason}).to_string())
}

fn command_delete_memory(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let at = now_millis(args)?;
    let memory_id = args.get("memory-id")?.to_string();
    let actor = node.device_id.clone();
    let versions = node
        .state
        .memories
        .get(&memory_id)
        .ok_or_else(|| format!("unknown memory: {memory_id}"))?;
    let counter = versions
        .iter()
        .filter_map(|version| version.clock.0.get(&actor).copied())
        .max()
        .unwrap_or(0)
        + 1;
    let mut clock = BTreeMap::new();
    clock.insert(actor.clone(), counter);
    node.state
        .merge_memory_from_device(
            &actor,
            at,
            &memory_id,
            &[Version { clock: Clock(clock), value: None }],
        )
        .map_err(|error| format!("delete: {error}"))?;
    node.state.audit.append(format!("deleted-memory:{memory_id}").as_bytes());
    node.save()?;
    Ok(serde_json::json!({
        "memory_id": memory_id,
        "actor": actor,
        "counter": counter,
        "at": at,
        "tombstoned": node.state.is_tombstoned(&memory_id),
    })
    .to_string())
}

fn command_add_memory(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let at = now_millis(args)?;
    let content = args.get("content")?.to_string();
    let memory_id = args.optional("memory-id").unwrap_or("mem-1").to_string();
    let actor = node.device_id.clone();
    let mut counter = 1u64;
    if let Some(versions) = node.state.memories.get(&memory_id) {
        counter = versions
            .iter()
            .filter_map(|version| version.clock.0.get(&actor).copied())
            .max()
            .unwrap_or(0)
            + 1;
    }
    let mut clock = BTreeMap::new();
    clock.insert(actor.clone(), counter);
    let merged = node
        .state
        .merge_memory_from_device(&actor, at, &memory_id, &[Version { clock: Clock(clock), value: Some(content) }])
        .map_err(|error| format!("merge: {error}"))?;
    node.state.audit.append(format!("memory:{memory_id}").as_bytes());
    node.save()?;
    Ok(serde_json::json!({"memory_id": memory_id, "actor": actor, "counter": counter, "signed_at": at, "merged": format!("{merged:?}")}).to_string())
}

fn command_add_task(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let at = now_millis(args)?;
    let task_id = args.optional("task-id").unwrap_or("task-1").to_string();
    let goal = args.get("goal")?.to_string();
    let capability = args.optional("capability").unwrap_or("calendar").to_string();
    let scope = args.optional("scope").unwrap_or("write").to_string();
    // `--steps "capability:scope,capability:scope"` creates a multi-step task; the default is one
    // step built from --capability/--scope.
    let specs: Vec<(String, String)> = match args.optional("steps") {
        Some(steps) => steps
            .split(',')
            .map(|entry| {
                let (cap, scope) = entry.split_once(':').ok_or("--steps entries must be capability:scope")?;
                Ok((cap.trim().to_string(), scope.trim().to_string()))
            })
            .collect::<NodeResult<Vec<_>>>()?,
        None => vec![(capability, scope)],
    };
    if specs.is_empty() || specs.len() > 32 {
        return Err("--steps must list 1..=32 capability:scope entries".to_string());
    }
    let steps: Vec<CheckpointStep> = specs
        .into_iter()
        .enumerate()
        .map(|(index, (capability, scope))| CheckpointStep {
            index: index as u32,
            capability,
            scope,
            status: StepStatus::Pending,
            evidence: Vec::new(),
            payload: None,
        })
        .collect();
    let mut checkpoint = TaskCheckpoint::new(task_id.clone(), goal, steps);
    checkpoint.updated_at = at;
    node.state.put_task(checkpoint).map_err(|error| format!("task: {error}"))?;
    node.state.audit.append(format!("task:{task_id}").as_bytes());
    node.save()?;
    Ok(serde_json::json!({"task_id": task_id, "at": at}).to_string())
}

fn command_export(args: &Args) -> NodeResult<String> {
    let node = Node::open_readonly(Path::new(args.get("dir")?))?;
    let out = PathBuf::from(args.get("out")?);
    let passphrase = require_passphrase(args)?;
    let plaintext = node.state.canonical_bytes().map_err(|error| format!("encode: {error}"))?;
    let kdf = args.optional("kdf").unwrap_or("pbkdf2");
    let envelope = match kdf {
        "pbkdf2" => encrypt(&passphrase, &plaintext)?,
        "argon2" => encrypt_argon2(&passphrase, &plaintext)?,
        other => return Err(format!("unknown --kdf {other} (pbkdf2 or argon2)")),
    };
    fs::write(&out, &envelope).map_err(|error| format!("write {}: {error}", out.display()))?;
    Ok(serde_json::json!({
        "exported": out.display().to_string(),
        "bytes": envelope.len(),
        "plaintext_sha256": hex_encode(&Sha256::digest(&plaintext)),
        "kdf": kdf,
    })
    .to_string())
}

/// Show what an encrypted state would add, without applying it.
/// Verify an encrypted state envelope offline without applying it.
fn command_verify_state(args: &Args) -> NodeResult<String> {
    let bytes = fs::read(args.get("in")?).map_err(|error| format!("read handoff: {error}"))?;
    let passphrase_owned = passphrase_option(args)?;
    let passphrase = passphrase_owned.as_deref().unwrap_or("");
    let sealed = bytes.len() >= 5
        && (&bytes[..5] == SEALED_HANDOFF_MAGIC || &bytes[..5] == SEALED_ARGON2_MAGIC);
    let signed_plain = bytes.len() >= 5 && &bytes[..5] == HANDOFF_MAGIC;
    let (plaintext, signed, spki, signed_at) = if sealed {
        if passphrase.is_empty() {
            return Err("missing --passphrase for an encrypted envelope".to_string());
        }
        let (spki, signed_at, state) = open_sealed_handoff(&bytes, passphrase)?;
        (state, true, Some(spki), Some(signed_at))
    } else if signed_plain {
        let (spki, signed_at, state) = open_signed_handoff(&bytes)?;
        (state, true, Some(spki), Some(signed_at))
    } else {
        if passphrase.is_empty() {
            return Err("missing --passphrase for an encrypted envelope".to_string());
        }
        (decrypt_any(passphrase, &bytes)?, false, None, None)
    };
    let state = SubstrateState::from_bytes(&plaintext)
        .map_err(|error| format!("incoming state: {error}"))?;
    let live = state
        .memories
        .keys()
        .filter(|id| !state.is_tombstoned(id))
        .count();
    let audit_head = state.audit.entries().last().map(|entry| hex_encode(&entry.hash));
    let identity_fingerprint = state
        .identity
        .as_ref()
        .and_then(|book| book.current_root())
        .map(|root| hex_encode(&fingerprint(&root.pubkey)));
    let head_matches = match args.optional("expected-head") {
        Some(expected) => {
            let actual = audit_head.clone().unwrap_or_else(|| "0".repeat(64));
            if !actual.eq_ignore_ascii_case(expected) {
                return Err(format!("audit head mismatch: expected {expected}, got {actual}"));
            }
            Some(true)
        }
        None => None,
    };
    let device = spki.as_ref().and_then(|spki| {
        let fingerprint = fingerprint(spki);
        Some(serde_json::json!({
            "fingerprint": hex_encode(&fingerprint),
            "enrollment": args.optional("dir").and_then(|dir| {
                Node::open(Path::new(dir)).ok().and_then(|node| {
                    node.state.identity.as_ref().and_then(|book| {
                        book.device_for_fingerprint(&fingerprint).map(|entry| {
                            (
                                entry.device_id.clone(),
                                matches!(book.trust(&entry.device_id), Trust::Active),
                                matches!(book.trust(&entry.device_id), Trust::Revoked { .. }),
                            )
                        })
                    })
                }).map(|(device_id, active, revoked)| serde_json::json!({
                    "device_id": device_id,
                    "active": active,
                    "revoked": revoked,
                }))
            }),
        }))
    });
    Ok(serde_json::json!({
        "state_version": state.version,
        "plaintext_sha256": hex_encode(&Sha256::digest(&plaintext)),
        "memories": live,
        "tombstones": state.tombstone_count(),
        "tasks": state.tasks.len(),
        "grants": state.grants.len(),
        "policies": state.policies,
        "audit_entries": state.audit.len(),
        "audit_verified": state.audit.verify(),
        "audit_head": audit_head,
        "identity_fingerprint": identity_fingerprint,
        "head_matches": head_matches,
        "signed": signed,
        "signed_at": signed_at,
        "device": device,
        "note": if signed {
            "signed handoff: signature verified against the embedded device key"
        } else {
            "TWPN exports are encrypted but not signed; use sealed/signed handoffs for provenance"
        },
    })
    .to_string())
}

fn command_preview_import(args: &Args) -> NodeResult<String> {
    let node = Node::open_readonly(Path::new(args.get("dir")?))?;
    let bytes = fs::read(args.get("in")?).map_err(|error| format!("read handoff: {error}"))?;
    let passphrase = args.optional("passphrase");
    let signed = bytes.len() >= 5 && &bytes[..5] == HANDOFF_MAGIC;
    let sealed = bytes.len() >= 5
        && (&bytes[..5] == SEALED_HANDOFF_MAGIC || &bytes[..5] == SEALED_ARGON2_MAGIC);
    let (incoming, signed_at, signer_device_id) = if signed || sealed {
        let (spki, at, state) = if sealed {
            open_sealed_handoff(&bytes, passphrase.ok_or("sealed handoff needs --passphrase")?)?
        } else {
            open_signed_handoff(&bytes)?
        };
        let fp = fingerprint(&spki);
        let signer = node
            .state
            .identity
            .as_ref()
            .and_then(|book| book.device_for_fingerprint(&fp))
            .map(|entry| entry.device_id.clone());
        (
            SubstrateState::from_bytes(&state).map_err(|error| format!("incoming state: {error}"))?,
            Some(at),
            signer,
        )
    } else {
        let plaintext = decrypt_any(passphrase.ok_or("envelope needs --passphrase")?, &bytes)?;
        (
            SubstrateState::from_bytes(&plaintext)
                .map_err(|error| format!("incoming state: {error}"))?,
            None,
            None,
        )
    };
    let mut new_memories = Vec::new();
    let mut updated_memories = Vec::new();
    let mut tombstones = Vec::new();
    for (memory_id, versions) in &incoming.memories {
        let incoming_tombstone = versions.iter().all(|version| version.value.is_none());
        if incoming_tombstone {
            if !node.state.is_tombstoned(memory_id) {
                tombstones.push(memory_id.clone());
            }
        } else if !node.state.memories.contains_key(memory_id) {
            new_memories.push(memory_id.clone());
        } else {
            updated_memories.push(memory_id.clone());
        }
    }
    let mut policies_added = Vec::new();
    let mut policies_changed = Vec::new();
    let mut policies_unset = Vec::new();
    for (name, value) in &incoming.policies {
        if name.starts_with("policy_unset.") && *value {
            policies_unset.push(name["policy_unset.".len()..].to_string());
            continue;
        }
        match node.state.policies.get(name) {
            None => policies_added.push(name.clone()),
            Some(old) if old != value => policies_changed.push(name.clone()),
            Some(_) => {}
        }
    }
    let mut new_tasks = Vec::new();
    let mut newer_tasks = Vec::new();
    for (task_id, checkpoint) in &incoming.tasks {
        match node.state.tasks.get(task_id) {
            None => new_tasks.push(task_id.clone()),
            Some(local) if checkpoint.updated_at > local.updated_at => newer_tasks.push(task_id.clone()),
            Some(_) => {}
        }
    }
    let (signer_status, signer_would_be_refused) = match (
        node.state.identity.as_ref(),
        signer_device_id.as_deref(),
        signed_at,
    ) {
        (Some(book), Some(device), Some(at)) => match book.trust(device) {
            Trust::Active => ("active", false),
            Trust::Revoked { revoked_at } => {
                if at < revoked_at {
                    ("revoked_before_signed_at", false)
                } else {
                    ("revoked", true)
                }
            }
            Trust::Unknown => ("unknown", false),
        },
        (_, None, _) => ("not_enrolled", false),
        _ => ("unknown", false),
    };
    if args.optional("require-active-signer") == Some("true")
        && signer_status != "active"
    {
        return Err(format!(
            "signer is not active: {}",
            signer_device_id.as_deref().unwrap_or("not enrolled")
        ));
    }
    let incoming_root = incoming
        .identity
        .as_ref()
        .and_then(|book| book.current_root())
        .map(|root| fingerprint(&root.pubkey));
    let local_root = fingerprint(&node.identity.public_der());
    let identity_matches = incoming_root.as_ref().map(|root| root == &local_root).unwrap_or(false);
    Ok(serde_json::json!({
        "from_state_version": incoming.version,
        "signed": signed || sealed,
        "signed_at": signed_at,
        "signer_device_id": signer_device_id,
        "signer_status": signer_status,
        "signer_would_be_refused": signer_would_be_refused,
        "identity_fingerprint": incoming_root.map(|root| hex_encode(&root)),
        "identity_matches": identity_matches,
        "memories_new": new_memories,
        "memories_updated": updated_memories,
        "memories_tombstoned": tombstones,
        "tasks_new": new_tasks,
        "tasks_newer": newer_tasks,
        "grants_that_would_not_be_imported": incoming.grants.len(),
        "policies": incoming.policies,
        "policies_added": policies_added,
        "policies_changed": policies_changed,
        "policies_unset": policies_unset,
    })
    .to_string())
}

fn command_import(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let input = PathBuf::from(args.get("in")?);
    let passphrase = require_passphrase(args)?;
    let from_device = args.get("from-device")?.to_string();
    let signed_at: i64 = args.get("signed-at")?.parse().map_err(|_| "--signed-at must be unix milliseconds".to_string())?;

    let envelope = fs::read(&input).map_err(|error| format!("read {}: {error}", input.display()))?;
    let plaintext = decrypt_any(&passphrase, &envelope)?;
    let incoming = SubstrateState::from_bytes(&plaintext).map_err(|error| format!("incoming state: {error}"))?;
    let (memories, tasks, dropped_grants, conflicts) = merge_incoming(&mut node, &incoming, &from_device, signed_at, args.optional("accept-incoming") == Some("true"))?;
    node.save()?;
    Ok(serde_json::json!({
        "from_device": from_device,
        "signed_at": signed_at,
        "memories_merged": memories,
        "tasks_added": tasks,
        "grants_not_imported": dropped_grants,
        "task_conflicts": conflicts,
    })
    .to_string())
}

const AUDIT_SEGMENT_MAGIC: &[u8; 5] = b"TWAS1";
const AUDIT_SEGMENT_DOMAIN: &[u8] = b"traceweave-audit-segment-v1";

fn command_audit_export(args: &Args) -> NodeResult<String> {
    let node = Node::open_readonly(Path::new(args.get("dir")?))?;
    let out = PathBuf::from(args.get("out")?);
    let entries: Vec<serde_json::Value> = node
        .state
        .audit
        .entries()
        .iter()
        .map(|entry| {
            serde_json::json!({
                "seq": entry.seq,
                "hash": hex_encode(&entry.hash),
                "prev_hash": hex_encode(&entry.prev_hash),
                "payload_hash": hex_encode(&entry.payload_hash),
            })
        })
        .collect();
    let head = node.state.audit.entries().last().map(|entry| hex_encode(&entry.hash));
    let segment = serde_json::json!({
        "version": 1,
        "device_id": node.device_id,
        "entries": entries,
        "head": head,
    });
    let json = serde_json::to_vec(&segment).map_err(|error| format!("segment: {error}"))?;
    let mut message = AUDIT_SEGMENT_DOMAIN.to_vec();
    message.extend_from_slice(&json);
    let signature = node.identity.sign(&message)?;
    let spki = node.identity.public_der();
    let mut envelope = Vec::new();
    envelope.extend_from_slice(AUDIT_SEGMENT_MAGIC);
    envelope.extend_from_slice(&(spki.len() as u32).to_be_bytes());
    envelope.extend_from_slice(&spki);
    envelope.extend_from_slice(&(json.len() as u32).to_be_bytes());
    envelope.extend_from_slice(&json);
    envelope.extend_from_slice(&(signature.len() as u32).to_be_bytes());
    envelope.extend_from_slice(&signature);
    fs::write(&out, &envelope).map_err(|error| format!("write segment: {error}"))?;
    Ok(serde_json::json!({
        "out": out.display().to_string(),
        "entries": node.state.audit.len(),
        "head": head,
        "bytes": envelope.len(),
    })
    .to_string())
}

fn parse_audit_segment(bytes: &[u8]) -> NodeResult<(Vec<u8>, serde_json::Value, AuditChain, Vec<u8>)> {
    if bytes.len() < 5 + 4 + 4 + 4 || &bytes[..5] != AUDIT_SEGMENT_MAGIC {
        return Err("not a TWAS1 audit segment".to_string());
    }
    let mut cursor = 5;
    let spki_len = read_u32(bytes, &mut cursor)?;
    let spki = bytes.get(cursor..cursor + spki_len).ok_or("truncated spki")?.to_vec();
    cursor += spki_len;
    let json_len = read_u32(bytes, &mut cursor)?;
    let json = bytes.get(cursor..cursor + json_len).ok_or("truncated segment json")?.to_vec();
    cursor += json_len;
    let sig_len = read_u32(bytes, &mut cursor)?;
    let signature = bytes.get(cursor..cursor + sig_len).ok_or("truncated signature")?.to_vec();
    cursor += sig_len;
    if cursor != bytes.len() {
        return Err("trailing bytes in audit segment".to_string());
    }
    let mut message = AUDIT_SEGMENT_DOMAIN.to_vec();
    message.extend_from_slice(&json);
    if !verify_der(&spki, &message, &signature) {
        return Err("audit segment signature does not verify".to_string());
    }
    let value: serde_json::Value =
        serde_json::from_slice(&json).map_err(|error| format!("segment json: {error}"))?;
    let mut chain = AuditChain::new();
    for entry in value["entries"].as_array().ok_or("missing entries")? {
        let decode = |field: &str| -> NodeResult<[u8; 32]> {
            let bytes = hex_decode(entry[field].as_str().ok_or("missing field")?)?;
            bytes.try_into().map_err(|_| "expected 32 bytes".to_string())
        };
        chain.entries_mut().push(traceweave_portable::AuditEntry {
            seq: entry["seq"].as_u64().ok_or("missing seq")?,
            prev_hash: decode("prev_hash")?,
            payload_hash: decode("payload_hash")?,
            hash: decode("hash")?,
        });
    }
    Ok((spki, value, chain, json))
}

fn command_audit_import(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let bytes = fs::read(args.get("in")?).map_err(|error| format!("read segment: {error}"))?;
    let (spki, value, chain, _) = parse_audit_segment(&bytes)?;
    if !chain.verify() {
        return Err("audit segment chain does not verify".to_string());
    }
    let fingerprint = hex_encode(&fingerprint(&spki));
    let head = value["head"].as_str().unwrap_or("none").to_string();

    let index_path = node.dir.join("audit-segments.json");
    let mut imported: Vec<serde_json::Value> = if index_path.exists() {
        serde_json::from_slice(&fs::read(&index_path).map_err(|error| format!("read index: {error}"))?)
            .map_err(|error| format!("audit-segments.json: {error}"))?
    } else {
        Vec::new()
    };
    if imported.iter().any(|entry| {
        entry["fingerprint"] == fingerprint && entry["head"] == head
    }) {
        return Ok(serde_json::json!({
            "device_fingerprint": fingerprint,
            "entries": chain.len(),
            "head": head,
            "already_imported": true,
            "local_audit_entries": node.state.audit.len(),
        })
        .to_string());
    }
    let imported_seq = imported.len() as u64 + 1;
    let record = format!("audit-segment:{imported_seq}:{fingerprint}:{head}");
    node.state.audit.append(record.as_bytes());
    imported.push(serde_json::json!({
        "seq": imported_seq,
        "fingerprint": fingerprint,
        "head": head,
        "entries": chain.len(),
    }));
    write_atomic(&index_path, &serde_json::to_vec_pretty(&imported).map_err(|error| format!("index: {error}"))?)
        .map_err(|error| format!("write index: {error}"))?;
    node.save()?;
    Ok(serde_json::json!({
        "device_fingerprint": fingerprint,
        "entries": chain.len(),
        "head": head,
        "already_imported": false,
        "imported_seq": imported_seq,
        "local_audit_entries": node.state.audit.len(),
    })
    .to_string())
}

fn command_audit_verify(args: &Args) -> NodeResult<String> {
    let bytes = fs::read(args.get("in")?).map_err(|error| format!("read segment: {error}"))?;
    let (spki, value, chain, _) = parse_audit_segment(&bytes)?;
    Ok(serde_json::json!({
        "device_id": value["device_id"],
        "device_fingerprint": hex_encode(&fingerprint(&spki)),
        "entries": chain.len(),
        "head": value["head"],
        "chain_verified": chain.verify(),
    })
    .to_string())
}

fn command_audit(args: &Args) -> NodeResult<String> {
    let node = Node::open_readonly(Path::new(args.get("dir")?))?;
    let limit: usize = args.optional("limit").unwrap_or("50").parse().map_err(|_| "--limit must be a number".to_string())?;
    let entries: Vec<serde_json::Value> = node
        .state
        .audit
        .entries()
        .iter()
        .rev()
        .take(limit)
        .map(|entry| {
            serde_json::json!({
                "seq": entry.seq,
                "hash": hex_encode(&entry.hash),
                "prev_hash": hex_encode(&entry.prev_hash),
                "payload_hash": hex_encode(&entry.payload_hash),
            })
        })
        .collect();
    let head = node.state.audit.entries().last().map(|entry| hex_encode(&entry.hash));
    Ok(serde_json::json!({
        "entries": entries,
        "length": node.state.audit.len(),
        "head": head,
        "verified": node.state.audit.verify(),
        "note": "payloads are hashed, not stored",
    })
    .to_string())
}

fn command_verify(args: &Args) -> NodeResult<String> {
    let dir = PathBuf::from(args.get("dir")?);
    let bytes = fs::read(dir.join("state.bin")).map_err(|_| "missing state.bin".to_string())?;
    let state = SubstrateState::from_canonical_bytes(&bytes).map_err(|error| format!("canonical: {error}"))?;
    let audit_ok = state.audit.verify();
    let identity_ok = state
        .identity
        .as_ref()
        .map(|book| book.canonical_bytes().is_ok())
        .unwrap_or(true);
    if !audit_ok || !identity_ok {
        return Err(format!("verify failed: audit={audit_ok} identity={identity_ok}"));
    }
    let digest: String = Sha256::digest(&bytes).iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(serde_json::json!({"ok": true, "canonical_bytes": bytes.len(), "sha256": digest, "audit": audit_ok, "identity": identity_ok}).to_string())
}

fn run(args: Args) -> NodeResult<String> {
    match args.command.as_str() {
        "init" => command_init(&args),
        "show" => command_show(&args),
        "key" => command_key(&args),
        "pin-sign" => command_pin_sign(&args),
        "trust" => command_trust(&args),
        "revoke" => command_revoke(&args),
        "add-memory" => command_add_memory(&args),
        "delete-memory" => command_delete_memory(&args),
        "add-task" => command_add_task(&args),
        "task" => command_task(&args),
        "task-list" => command_task_list(&args),
        "conflicts" => command_conflicts(&args),
        "audit-http" => command_audit_http(&args),
        "status" => command_status(&args),
        "recover" => command_recover(&args),
        "authorize" => command_authorize(&args),
        "session-create" => command_session_create(&args),
        "session-list" => command_session_list(&args),
        "session-revoke" => command_session_revoke(&args),
        "begin-effect" => command_begin_effect(&args),
        "finish-effect" => command_finish_effect(&args),
        "reconcile-effect" => command_reconcile_effect(&args),
        "complete-step" => command_complete_step(&args),
        "capabilities" => command_capabilities(&args),
        "protocol" => command_protocol(&args),
        "sign-adapters" => command_sign_adapters(&args),
        "require-signed-adapters" => command_require_signed_adapters(&args),
        "require-strict-synthesis" => command_require_strict_synthesis(&args),
        "policy-set" => command_policy_set(&args),
        "policy-unset" => command_policy_unset(&args),
        "policy-show" => command_policy_show(&args),
        "policy-history" => command_policy_history(&args),
        "effect-execute" => command_effect_execute(&args),
        "http-effect" => command_http_effect(&args),
        "clipboard-effect" => command_clipboard_effect(&args),
        "reminder-effect" => command_reminder_effect(&args),
        "calendar-effect" => command_calendar_effect(&args),
        "engine-run" => command_engine_run(&args),
        "plan-task" => command_plan_task(&args),
        "run-plan" => command_run_plan(&args),
        "set-payload" => command_set_payload(&args),
        "add-note" => command_add_note(&args),
        "resume" => command_resume(&args),
        "export" => command_export(&args),
        "from-archive" => command_from_archive(&args),
        "merge-state" => command_merge_state(&args),
        "import-signed" => command_import_signed(&args),
        "import-sealed" => command_import_sealed(&args),
        "seal-handoff" => command_seal_handoff(&args),
        "sync" => command_sync(&args),
        "trpt-build" => command_trpt_build(&args),
        "trpt-send" => command_trpt_send(&args),
        "trpt-channel" => command_trpt_channel(&args),
        "trpt-pull" => command_trpt_pull(&args),
        "sync-url" => command_sync_url(&args),
        "serve" => command_serve(&args),
        "sign-handoff" => command_sign_handoff(&args),
        "import" => command_import(&args),
        "preview-import" => command_preview_import(&args),
        "verify-state" => command_verify_state(&args),
        "verify" => command_verify(&args),
        "audit" => command_audit(&args),
        "audit-export" => command_audit_export(&args),
        "audit-verify" => command_audit_verify(&args),
        "audit-import" => command_audit_import(&args),
        other => Err(format!("unknown command: {other}")),
    }
}

fn main() -> ExitCode {
    let args = Args::parse();
    if let Ok(parsed) = &args {
        if let Some(code) = weave::dispatch(parsed) {
            return code;
        }
    }
    match args.and_then(run) {
        Ok(output) => {
            println!("{output}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod capability_registry_tests {
    use super::capability_specs_for;

    fn available(macos: bool) -> Vec<&'static str> {
        capability_specs_for(macos)
            .into_iter()
            .filter(|spec| spec.available)
            .map(|spec| spec.id)
            .collect()
    }

    /// `status.capabilities` counts the available entries. The macOS-only three drop out on
    /// every other platform, which is what the Linux CI runner sees (5, not the 8 of a Mac).
    #[test]
    fn availability_follows_the_platform_family() {
        let others = available(false);
        assert_eq!(
            others,
            ["file.write", "http.post", "engine.run", "demo.note.read", "builtin.synthesis"]
        );
        let mac = available(true);
        assert_eq!(mac.len(), 8);
        for id in ["clipboard.write", "reminders.create", "calendar.create"] {
            assert!(mac.contains(&id) && !others.contains(&id), "{id}");
        }
    }
}
