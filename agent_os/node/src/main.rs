// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! PC-1 reference node: a headless, one-shot host for the portable substrate.
//!
//! It proves that a non-Android operating system can hold the same state, sign with a device
//! key, exchange a sealed handoff, and recover after a restart. It is deliberately not a daemon:
//! every command loads the state, does one thing, saves canonical bytes and exits.
//!
//! What protects the node, one subject per module:
//! - `keys`: where keys live, and how a missing key differs from a failed lookup;
//! - `files`, `state`: atomic private files, the directory lock, the sealed state;
//! - `secrets`: how passphrases, tokens and recovery codes come in (never as arguments);
//! - `identity`: init, enrolment, rotation, revocation, recovery;
//! - `handoff`, `audit`, `policy_files`: signed data that leaves or enters the node;
//! - `net`: the authenticated channel;
//! - `migrate`: the only reader of old formats.
//!
//! This file holds the command table and the commands that work on the content of the state.

mod audit;
mod files;
mod handoff;
mod identity;
mod keys;
mod migrate;
mod net;
mod policy_files;
mod secrets;
mod state;
mod weave;
mod weave2;

use files::write_atomic;
use state::Node;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use traceweave_crypto::encoding::hex;
use traceweave_crypto::hash::sha256;
use traceweave_portable::{
    authorize, CheckpointError, CheckpointStep, Clock, Decision, EffectOutcome, Grant, GrantRequest, StepStatus, SubstrateState,
    TaskCheckpoint, Trust, Version, IDENTITY_FORMAT_VERSION, STATE_FORMAT_VERSION,
};

type NodeResult<T> = Result<T, String>;

/// What stands for the head of an empty audit chain.
const ZERO_HEAD: &str = "0000000000000000000000000000000000000000000000000000000000000000";
/// Larger than any file this node writes.
const MAX_INPUT_BYTES: u64 = 80 * 1024 * 1024;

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
                if flags.insert(name.to_string(), value).is_some() {
                    return Err(format!("--{name} is given twice"));
                }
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

    /// `true`, `false`, or absent, which means false. Anything else is a mistake.
    fn flag(&self, name: &str) -> NodeResult<bool> {
        match self.optional(name) {
            None | Some("false") => Ok(false),
            Some("true") => Ok(true),
            Some(_) => Err(format!("--{name} must be true or false")),
        }
    }

    fn number(&self, name: &str, default: u64) -> NodeResult<u64> {
        self.optional(name).map_or(Ok(default), |value| value.parse().map_err(|_| format!("--{name} must be a number")))
    }
}

fn now_millis(args: &Args) -> NodeResult<i64> {
    if let Some(at) = args.optional("at") {
        return at.parse::<i64>().map_err(|_| "--at must be unix milliseconds".to_string());
    }
    system_now()
}

fn system_now() -> NodeResult<i64> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .map_err(|_| "system clock before epoch".to_string())
}

fn read_file(path: &str) -> NodeResult<Vec<u8>> {
    let length = fs::metadata(path).map_err(|error| format!("read {path}: {error}"))?.len();
    if length > MAX_INPUT_BYTES {
        return Err(format!("read {path}: the file is too large"));
    }
    fs::read(path).map_err(|error| format!("read {path}: {error}"))
}

fn write_file(path: &str, bytes: &[u8]) -> NodeResult<()> {
    write_atomic(Path::new(path), bytes).map_err(|error| format!("write {path}: {error}"))
}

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
    write_atomic(&dir.join(SESSIONS_FILE), &bytes).map_err(|error| format!("write sessions: {error}"))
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

fn task_mut<'a>(node: &'a mut Node, task_id: &str) -> NodeResult<&'a mut TaskCheckpoint> {
    node.state
        .tasks
        .get_mut(task_id)
        .ok_or_else(|| format!("unknown task: {task_id}"))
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
    let node = Node::open_unlocked(Path::new(args.get("dir")?))?;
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
    let node = Node::open_unlocked(Path::new(args.get("dir")?))?;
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
    hex(&sha256(&bytes))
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
    let node = Node::open_unlocked(Path::new(args.get("dir")?))?;
    let (open_steps, retryable_effects, effects_needing_reconciliation, pending_tasks) = pending_summary(&node.state);
    let mut value = serde_json::json!({
        "state_version": node.state.version,
        "policies_sha256": policies_digest(&node.state.policies),
        "open_steps": open_steps,
        "retryable_effects": retryable_effects,
        "effects_needing_reconciliation": effects_needing_reconciliation,
        "pending_tasks": pending_tasks,
    });
    if args.flag("pending-only")? {
        return Ok(value.to_string());
    }
    let (mut active_devices, mut revoked_devices) = (0usize, 0usize);
    if let Some(book) = &node.state.identity {
        for entry in book.devices() {
            match entry.revoked {
                None => active_devices += 1,
                Some(_) => revoked_devices += 1,
            }
        }
    }
    let http_requests = fs::read(node.dir.join("http-audit.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Vec<serde_json::Value>>(&bytes).ok())
        .map_or(0, |records| records.len());
    let conflicts: usize = node.state.tasks.values().map(|task| task.conflicts.len()).sum();
    let rest = serde_json::json!({
        "device_id": node.device_id,
        "device_key_id": node.local.device.key_id,
        "device_status": identity::trust_name(node.trust()),
        "identity_id": node.identity_id_hex(),
        "holds_identity_key": node.local.identity.is_some(),
        "state_sha256": hex(&sha256(&state::encode(&node.state)?)),
        "memories": node.state.live_memory_count(),
        "tombstones": node.state.tombstone_count(),
        "tasks": node.state.tasks.len(),
        "policies": node.state.policies,
        "grants": node.state.grants.len(),
        "audit_entries": node.state.audit.len(),
        "audit_head": node.audit_head(),
        "conflicts": conflicts,
        "http_requests": http_requests,
        "active_devices": active_devices,
        "revoked_devices": revoked_devices,
        "capabilities": capability_specs().iter().filter(|spec| spec.available).count(),
    });
    if let (Some(value), serde_json::Value::Object(rest)) = (value.as_object_mut(), rest) {
        value.extend(rest);
    }
    Ok(value.to_string())
}

fn command_task(args: &Args) -> NodeResult<String> {
    let node = Node::open_unlocked(Path::new(args.get("dir")?))?;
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
    let id = hex(&traceweave_crypto::random::bytes::<8>().map_err(|error| error.to_string())?);
    let session = AgentSession {
        id: id.clone(),
        agent_id: format!("session-{id}"),
        name: args.optional("agent").unwrap_or("agent-session").to_string(),
        capabilities,
        created_at: at,
        expires_at: at.saturating_add(ttl),
        revoked: false,
    };
    // The lock covers the session list too.
    let mut node = Node::open(&dir)?;
    let mut sessions = load_sessions(&dir)?;
    sessions.push(session.clone());
    save_sessions(&dir, &sessions)?;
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
    let mut node = Node::open(&dir)?;
    let mut sessions = load_sessions(&dir)?;
    let session_id = args.get("session")?.to_string();
    let agent_id = {
        let session = active_session(&sessions, &session_id, at)?;
        session.agent_id.clone()
    };
    let mut revoked_grants = 0usize;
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

fn check_adapters(adapters: &[ExternalAdapter]) -> NodeResult<()> {
    for adapter in adapters {
        if adapter.id.is_empty() || !adapter.command.starts_with('/') {
            return Err("adapters need a non-empty id and an absolute command path".to_string());
        }
        if let Some(expected) = &adapter.sha256 {
            let bytes = fs::read(&adapter.command)
                .map_err(|error| format!("read adapter command {}: {error}", adapter.command))?;
            if hex(&sha256(&bytes)) != expected.to_ascii_lowercase() {
                return Err(format!("adapter {} command checksum does not match", adapter.id));
            }
        }
    }
    Ok(())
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
    let node = Node::open_unlocked(Path::new(args.get("dir")?))?;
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

fn protocol_value() -> serde_json::Value {
    let capabilities: Vec<String> = capability_specs().into_iter().map(|spec| spec.id.to_string()).collect();
    serde_json::json!({
        "state_format_version": STATE_FORMAT_VERSION,
        "identity_format_version": IDENTITY_FORMAT_VERSION,
        "http_protocol_version": net::HTTP_PROTOCOL_VERSION,
        "handoffs": [handoff::FORMAT],
        "audit_segments": ["TWAS2"],
        "features": [
            "vector-clock-memory",
            "tombstones",
            "task-checkpoints",
            "effect-records",
            "policy-merge",
            "signed-handoffs",
            "sealed-handoffs",
            "sealed-state",
            "identity-log",
            "audit-segments",
            "signed-http-challenge",
            "device-bound-tokens",
            "recovery-code",
            "atomic-state-save",
            "policy-digest",
            "trust-pins",
            "handoff-sequence"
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
    let mut capabilities: Vec<serde_json::Value> = capability_specs()
        .into_iter()
        .map(|spec| {
            serde_json::json!({"id": spec.id, "scopes": spec.scopes, "available": spec.available})
        })
        .collect();
    let node = Node::open_unlocked(Path::new(args.get("dir")?))?;
    let adapters = policy_files::load_adapters(&node)?;
    let allowed_adapters = adapter_allowlist(&node.state.policies);
    let denied_adapters = adapter_denylist(&node.state.policies);
    for adapter in adapters.list.into_iter().filter(|adapter| {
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
            "signed": adapters.signed,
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
    let digest = hex(&sha256(&content));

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
    let digest = hex(&sha256(&content));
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
            let step = step_of(&node.state, &task_id, index)?;
            (step.capability.clone(), step.scope.clone())
        };
        let adapters = policy_files::load_adapters(&node)?;
        adapters.remember(&mut node);
        let adapters = adapters.list;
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
        let stored_payload = step_of(&node.state, &task_id, index)?.payload.clone();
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
            match checkpoint.begin_effect(&operation, &capability, &scope, at) {
                Ok(()) => {}
                Err(CheckpointError::AlreadyPerformed(_)) => {
                    skipped.push(serde_json::json!({"index": index, "capability": capability,
                        "reason": "already performed; confirm it with complete-step"}));
                    continue;
                }
                Err(error) => return Err(format!("begin effect: {error:?}")),
            }
        }
        node.save()?;
        let execution: NodeResult<(String, Option<String>)> = (|| match capability.as_str() {
            "file.write" => {
                fs::write(file_path.as_ref().ok_or("missing path")?, &step_content)
                    .map_err(|error| format!("write effect: {error}"))?;
                Ok((hex(&sha256(&step_content)), None))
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
                Ok((hex(&sha256(&step_content)), None))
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
                Ok((hex(&sha256(&step_content)), None))
            }
            "demo.note.read" => {
                // A scope that names a note under notes/ is read for real; otherwise the step
                // payload is used (Android's synthetic scope has no local note).
                let note_path = node.dir.join("notes").join(&scope);
                if note_path.is_file() {
                    let bytes = fs::read(&note_path).map_err(|error| format!("read note: {error}"))?;
                    let digest = hex(&sha256(&bytes));
                    Ok((digest.clone(), Some(format!("note:{scope}:sha256:{digest}"))))
                } else {
                    let text = String::from_utf8_lossy(&step_content).trim().to_string();
                    Ok((hex(&sha256(&step_content)), Some(format!("note-payload:{text}"))))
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
                        hex(&sha256(&step_content)),
                        Some(format!("synthesis:model-not-allowed:{model}")),
                    ));
                }
                if !model_allowed {
                    if strict {
                        return Err("builtin.synthesis requires an engine.run model grant".to_string());
                    }
                    Ok((
                        hex(&sha256(&step_content)),
                        Some(format!("synthesis:model-grant-missing:{text}")),
                    ))
                } else if ollama_up {
                    match ollama_generate_with_limit(&model, &text, 128) {
                        Ok(response) => Ok((
                            hex(&sha256(response.as_bytes())),
                            Some(format!("ollama:{model}:{response}")),
                        )),
                        Err(error) => Ok((
                            hex(&sha256(&step_content)),
                            Some(format!("synthesis-fallback:{error}:{text}")),
                        )),
                    }
                } else {
                    Ok((
                        hex(&sha256(&step_content)),
                        Some(format!("synthesis:{}", text)),
                    ))
                }
            }
            "engine.run" => {
                if scope == "native" {
                    Ok((hex(&sha256(&step_content)), None))
                } else if let Some(model) = scope.strip_prefix("ollama:") {
                    let response = ollama_generate(model, &String::from_utf8_lossy(&step_content))?;
                    Ok((hex(&sha256(response.as_bytes())), Some(response)))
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
                Ok((hex(&sha256(&step_content)), Some(stdout)))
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
    replaceable(&node.state, &task_id)?;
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
    let plan_digest = hex(&sha256(response.as_bytes()));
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
        "native" => hex(&sha256(&input)),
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
            hex(&sha256(response.as_bytes()))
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
    let digest = hex(&sha256(&body));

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
    let digest = hex(&sha256(text.as_bytes()));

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
    let digest = hex(&sha256(name.as_bytes()));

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
    let digest = hex(&sha256(name.as_bytes()));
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

fn command_show(args: &Args) -> NodeResult<String> {
    let node = Node::open_unlocked(Path::new(args.get("dir")?))?;
    let bytes = state::encode(&node.state)?;
    Ok(serde_json::json!({
        "device_id": node.device_id,
        "device_key_id": node.local.device.key_id,
        "identity_id": node.identity_id_hex(),
        "memories": node.state.live_memory_count(),
        "tombstones": node.state.tombstone_count(),
        "tasks": node.state.tasks.len(),
        "grants": node.state.grants.len(),
        "audit_entries": node.state.audit.len(),
        "state_bytes": bytes.len(),
        "state_sha256": hex(&sha256(&bytes)),
    })
    .to_string())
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
    let counter = match handoff::next_counter(versions, &actor) {
        Some(counter) => counter,
        None => handoff::unused_counter()?,
    };
    let mut clock = BTreeMap::new();
    clock.insert(actor.clone(), counter);
    node.state
        .merge_memory_from_device(
            &actor,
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

const COUNTER_END: &str = "the version counter of this memory is used up; delete the memory and add it under a new id";

/// Effects are known by task id and step, here and on other devices. A new task under an old id would
/// take the effects of the old one for its own.
fn replaceable(state: &SubstrateState, task_id: &str) -> NodeResult<()> {
    match state.tasks.get(task_id) {
        Some(task) if !task.effects.is_empty() => {
            Err(format!("task {task_id} has already performed or started a step; use a new task id"))
        }
        _ => Ok(()),
    }
}

fn step_of<'a>(state: &'a SubstrateState, task_id: &str, index: u32) -> NodeResult<&'a CheckpointStep> {
    state
        .tasks
        .get(task_id)
        .and_then(|task| task.steps.iter().find(|step| step.index == index))
        .ok_or_else(|| format!("task {task_id} has no step {index}"))
}

fn command_add_memory(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let at = now_millis(args)?;
    let content = args.get("content")?.to_string();
    let memory_id = args.optional("memory-id").unwrap_or("mem-1").to_string();
    let actor = node.device_id.clone();
    let mut counter = 1u64;
    if let Some(versions) = node.state.memories.get(&memory_id) {
        counter = handoff::next_counter(versions, &actor).ok_or(COUNTER_END)?;
    }
    let mut clock = BTreeMap::new();
    clock.insert(actor.clone(), counter);
    let merged = node
        .state
        .merge_memory_from_device(&actor, &memory_id, &[Version { clock: Clock(clock), value: Some(content) }])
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
    replaceable(&node.state, &task_id)?;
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

fn command_audit(args: &Args) -> NodeResult<String> {
    let node = Node::open_unlocked(Path::new(args.get("dir")?))?;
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
                "hash": hex(&entry.hash),
                "prev_hash": hex(&entry.prev_hash),
                "payload_hash": hex(&entry.payload_hash),
            })
        })
        .collect();
    let head = node.state.audit.entries().last().map(|entry| hex(&entry.hash));
    Ok(serde_json::json!({
        "entries": entries,
        "length": node.state.audit.len(),
        "head": head,
        "verified": node.state.audit.verify(),
        "note": "payloads are hashed, not stored",
    })
    .to_string())
}

/// Opening the node already checks the seal, the canonical form and every identity record. This
/// adds the audit chain and that the keys are the ones the state names.
fn command_verify(args: &Args) -> NodeResult<String> {
    let node = Node::open_unlocked(Path::new(args.get("dir")?))?;
    if !node.state.audit.verify() {
        return Err("verify failed: the audit chain does not verify".to_string());
    }
    node.device_key()?;
    if node.local.identity.is_some() {
        node.identity_key()?;
    }
    if let Some(book) = &node.state.identity {
        let ours = book.device(&node.device_id).is_some_and(|entry| entry.key.id().to_hex() == node.local.device.key_id);
        if node.trust() == Trust::Active && !ours {
            return Err("verify failed: the identity log names another key for this device".to_string());
        }
    }
    let bytes = state::encode(&node.state)?;
    Ok(serde_json::json!({
        "ok": true,
        "canonical_bytes": bytes.len(),
        "sha256": hex(&sha256(&bytes)),
        "audit": true,
        "identity": true,
        "keys": true,
        "device_status": identity::trust_name(node.trust()),
    })
    .to_string())
}

fn run(args: Args) -> NodeResult<String> {
    secrets::refuse_in_arguments(&args)?;
    match args.command.as_str() {
        "init" => identity::command_init(&args),
        "key" => identity::command_key(&args),
        "key-request" => identity::command_key_request(&args),
        "trust" => identity::command_trust(&args),
        "revoke" => identity::command_revoke(&args),
        "rotate-device-key" => identity::command_rotate_device_key(&args),
        "rotate-identity-key" => identity::command_rotate_identity_key(&args),
        "rotate-recovery-key" => identity::command_rotate_recovery_key(&args),
        "identity-export" => identity::command_identity_export(&args),
        "identity-import" => identity::command_identity_import(&args),
        "identity-log" => identity::command_identity_log(&args),
        "recover" => identity::command_recover(&args),
        "migrate" => migrate::command_migrate(&args),
        "import-archive" => migrate::command_import_archive(&args),
        "seal-handoff" => handoff::command_seal_handoff(&args),
        "import-handoff" => handoff::command_import_handoff(&args),
        "export" => handoff::command_export(&args),
        "preview-import" => handoff::command_preview_import(&args),
        "verify-state" => handoff::command_verify_state(&args),
        "sync" => handoff::command_sync(&args),
        "serve" => net::command_serve(&args),
        "sync-url" => net::command_sync_url(&args),
        "trpt-pull" => net::command_trpt_pull(&args),
        "audit-export" => audit::command_export(&args),
        "audit-verify" => audit::command_verify(&args),
        "audit-import" => audit::command_import(&args),
        "pin-sign" => policy_files::command_pin_sign(&args),
        "sign-adapters" => policy_files::command_sign_adapters(&args),
        "show" => command_show(&args),
        "verify" => command_verify(&args),
        "status" => command_status(&args),
        "audit" => command_audit(&args),
        "audit-http" => command_audit_http(&args),
        "add-memory" => command_add_memory(&args),
        "delete-memory" => command_delete_memory(&args),
        "add-task" => command_add_task(&args),
        "task" => command_task(&args),
        "task-list" => command_task_list(&args),
        "conflicts" => command_conflicts(&args),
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
        other => Err(format!("unknown command: {other}")),
    }
}

/// The reports are JSON, and names in them may come from other devices. serde_json escapes the
/// controls below U+0020 only; the others and the marks that turn the direction of the text could
/// still act on a terminal. Outside of strings none of them occurs, so this changes no value.
fn printable(output: &str) -> String {
    if output.starts_with(['{', '[']) { escape(output, acts_on_terminal) } else { output.to_string() }
}

/// The same for messages, which are not JSON: here the controls below U+0020 count too.
fn printable_text(message: &str) -> String {
    escape(message, |c| acts_on_terminal(c) || (c < ' ' && !matches!(c, '\n' | '\t')))
}

fn acts_on_terminal(c: char) -> bool {
    matches!(c, '\u{7f}'..='\u{9f}' | '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn escape(text: &str, acts: impl Fn(char) -> bool) -> String {
    text.chars().map(|c| if acts(c) { format!("\\u{:04x}", c as u32) } else { c.to_string() }).collect()
}

fn main() -> ExitCode {
    let args = Args::parse();
    if let Ok(parsed) = &args {
        if let Some(code) = weave::dispatch(parsed).or_else(|| weave2::dispatch(parsed)) {
            return code;
        }
    }
    match args.and_then(run) {
        // A command that showed its result itself returns nothing more.
        Ok(output) => {
            if !output.is_empty() {
                println!("{}", printable(&output));
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("error: {}", printable_text(&error));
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
