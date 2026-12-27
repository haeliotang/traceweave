// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! `serve`, `sync-url` and `trpt-pull`: handoffs over the network.
//!
//! Everything runs inside the authenticated hybrid channel of `traceweave_crypto::tls`, where
//! both ends prove an enrolled device key. The one exception is `--insecure-loopback true`: plain
//! HTTP on this machine only, where handoffs must be sealed and a device signs a challenge.

use super::handoff::{self, Expected, FUTURE_SKEW_MS};
use super::identity::text;
use super::policy_files::{self, Pin};
use super::state::{encode, Node, STATE_FILE};
use super::{files, now_millis, pending_summary, policies_digest, protocol_value, secrets, system_now, Args, NodeResult, ZERO_HEAD};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use traceweave_crypto::encoding::{hex, unhex, Writer};
use traceweave_crypto::hash::{self, sha256, sha384};
use traceweave_crypto::policy::purpose;
use traceweave_crypto::sign::MAX_COMPOSITE_SIGNATURE;
use traceweave_crypto::tls::{self, PeerPolicy, Role, Timed};
use traceweave_crypto::{envelope, random, KeyId, PublicKey, SigningKey};
use traceweave_portable::{IdentityBook, STATE_FORMAT_VERSION};

pub const HTTP_PROTOCOL_VERSION: u32 = 2;
const TRPT_VERSION: u64 = 2;
const TRPT_PATH: &str = "/trpt/handoff";
/// Context of the channel binding.
const CHANNEL: &[u8] = b"traceweave/node/2";
const CHALLENGE_LIFETIME: Duration = Duration::from_secs(60);
const MAX_CHALLENGES: usize = 1024;
const MAX_HEADERS: usize = 64 * 1024;
const MAX_RESPONSE: u64 = 160 * 1024 * 1024;
/// For a whole exchange, not for one read.
const CLIENT_TIMEOUT: Duration = Duration::from_secs(120);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

// ---- channel -----------------------------------------------------------------------------------

/// The server lets in every device that is active in its own log at this moment.
///
/// Anyone can start a handshake, so the log is only read and verified again after the state file
/// was replaced. Every request checks the current log once more.
#[derive(Debug)]
struct Enrolled {
    dir: PathBuf,
    seen: Mutex<Option<(FileStamp, IdentityBook)>>,
}

/// Changes whenever a file is replaced by a new one.
type FileStamp = (u64, u64, u64, i64, i64, i64, i64);

fn stamp(path: &Path) -> NodeResult<FileStamp> {
    use std::os::unix::fs::MetadataExt;
    let data = std::fs::metadata(path).map_err(|error| format!("state: {error}"))?;
    Ok((data.dev(), data.ino(), data.size(), data.mtime(), data.mtime_nsec(), data.ctime(), data.ctime_nsec()))
}

impl PeerPolicy for Enrolled {
    fn allow(&self, key: &PublicKey) -> Result<(), String> {
        // The stamp is taken first: if the file changes while we read, the next handshake reads again.
        let now = stamp(&self.dir.join(STATE_FILE))?;
        let mut seen = guard(&self.seen);
        if seen.as_ref().is_none_or(|(old, _)| *old != now) {
            *seen = None;
            *seen = Some((now, Node::open_unlocked(&self.dir)?.book()?.clone()));
        }
        let (_, book) = seen.as_ref().ok_or("state: not loaded")?;
        book.authorize(key).map(|_| ()).map_err(text)
    }
}

/// The client talks to an active device of its own log, and to one particular key if it knows it.
#[derive(Debug)]
struct Pinned {
    book: IdentityBook,
    expected: Option<KeyId>,
}

impl PeerPolicy for Pinned {
    fn allow(&self, key: &PublicKey) -> Result<(), String> {
        if self.expected.as_ref().is_some_and(|expected| *expected != key.id()) {
            return Err("the server has another device key than expected".to_string());
        }
        self.book.authorize(key).map(|_| ()).map_err(text)
    }
}

/// What the handshake proved about the other end.
struct Peer {
    key: PublicKey,
    binding: [u8; 48],
}

fn peer_of<D>(connection: &rustls::ConnectionCommon<D>) -> NodeResult<Peer> {
    let certificate = connection.peer_certificates().and_then(|chain| chain.first()).ok_or("tls: no device certificate")?;
    Ok(Peer {
        key: tls::device_key(certificate).map_err(|error| format!("tls: {error}"))?,
        binding: tls::channel_binding(connection, CHANNEL).map_err(|error| format!("tls: {error}"))?,
    })
}

/// Before any request, both ends sign the channel with their hybrid device key. The handshake
/// alone would rest on ML-DSA only. The dialer goes first; nobody signs for a stranger's channel.
fn prove_both(stream: &mut (impl Read + Write), role: Role, key: &SigningKey, peer: &Peer) -> NodeResult<()> {
    let send = |stream: &mut dyn Write| -> NodeResult<()> {
        let signature = key.sign(purpose::NODE_CHANNEL, &tls::proof(role, &peer.binding)).map_err(text)?;
        let message = Writer::new().field(&signature).finish();
        stream.write_all(&message).and_then(|()| stream.flush()).map_err(|error| format!("channel proof: {error}"))
    };
    let check = |stream: &mut dyn Read| -> NodeResult<()> {
        let failed = |error: std::io::Error| format!("channel proof: {error}");
        let mut length = [0u8; 4];
        stream.read_exact(&mut length).map_err(failed)?;
        let length = u32::from_be_bytes(length) as usize;
        if length > MAX_COMPOSITE_SIGNATURE {
            return Err("channel proof is too long".to_string());
        }
        let mut signature = vec![0u8; length];
        stream.read_exact(&mut signature).map_err(failed)?;
        peer.key
            .verify(purpose::NODE_CHANNEL, &tls::proof(role.other(), &peer.binding), &signature)
            .map_err(|_| "the other device did not prove its key".to_string())
    };
    match role {
        Role::Dialer => send(stream).and_then(|()| check(stream)),
        Role::Listener => check(stream).and_then(|()| send(stream)),
    }
}

// ---- HTTP --------------------------------------------------------------------------------------

struct Request {
    method: String,
    path: String,
    headers: String,
    body: Vec<u8>,
}

/// Read up to the empty line. Returns the head and whatever followed it.
fn read_head(stream: &mut impl Read) -> NodeResult<(String, Vec<u8>)> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let read = stream.read(&mut chunk).map_err(|error| format!("read: {error}"))?;
        if read == 0 {
            return Err("connection closed before headers".to_string());
        }
        buffer.extend_from_slice(&chunk[..read]);
        if let Some(position) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            let rest = buffer.split_off(position + 4);
            return Ok((String::from_utf8_lossy(&buffer).to_string(), rest));
        }
        if buffer.len() > MAX_HEADERS {
            return Err("headers too large".to_string());
        }
    }
}

fn content_length(headers: &str) -> NodeResult<Option<usize>> {
    header_value(headers, "content-length")
        .map(|value| value.parse().map_err(|_| "bad content length".to_string()))
        .transpose()
}

/// Exactly `length` bytes, or an error: a cut-off message is not a short one.
fn read_body(stream: &mut impl Read, mut body: Vec<u8>, length: usize) -> NodeResult<Vec<u8>> {
    let mut chunk = [0u8; 16 * 1024];
    while body.len() < length {
        let read = stream.read(&mut chunk).map_err(|error| format!("read body: {error}"))?;
        if read == 0 {
            return Err("connection closed inside the body".to_string());
        }
        body.extend_from_slice(&chunk[..read]);
    }
    if body.len() > length {
        return Err("more data than announced".to_string());
    }
    Ok(body)
}

fn read_request(stream: &mut impl Read, max_body: usize) -> NodeResult<Request> {
    let (headers, rest) = read_head(stream)?;
    let length = content_length(&headers)?.unwrap_or(0);
    if length > max_body {
        return Err(format!("request body too large: {length} bytes (max {max_body})"));
    }
    let body = read_body(stream, rest, length)?;
    let mut line = headers.lines().next().unwrap_or_default().split_whitespace();
    let (method, path) = (line.next().unwrap_or_default().to_string(), line.next().unwrap_or_default().to_string());
    Ok(Request { method, path, headers, body })
}

fn header_value<'a>(headers: &'a str, name: &str) -> Option<&'a str> {
    headers.lines().skip(1).find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.trim().eq_ignore_ascii_case(name).then(|| value.trim())
    })
}

struct Response {
    status: &'static str,
    content_type: &'static str,
    body: Vec<u8>,
}

impl Response {
    fn json(value: &serde_json::Value) -> Self {
        Self { status: "200 OK", content_type: "application/json", body: value.to_string().into_bytes() }
    }
    fn error(status: &'static str, error: impl std::fmt::Display) -> Self {
        let body = serde_json::json!({"error": error.to_string()}).to_string().into_bytes();
        Self { status, content_type: "application/json", body }
    }
    fn write(&self, stream: &mut impl Write) -> std::io::Result<()> {
        write!(
            stream,
            "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
            self.status,
            self.content_type,
            self.body.len()
        )?;
        stream.write_all(&self.body)?;
        stream.flush()
    }
}

// ---- server ------------------------------------------------------------------------------------

/// A bearer token, kept only as a digest.
struct TokenEntry {
    label: String,
    digest: [u8; 48],
    device: Option<String>,
}

struct Server {
    dir: PathBuf,
    /// The directory lock, held as long as the server runs.
    lock: std::fs::File,
    tokens: Vec<TokenEntry>,
    seal_passphrase: Option<secrets::Text>,
    max_body: usize,
    trpt: bool,
    /// For the handshake and the proofs, and for a plain request.
    timeout: Duration,
    /// For one request and its answer after that.
    request_time: Duration,
    /// Signs channel proofs.
    key: SigningKey,
    challenges: Mutex<HashMap<String, Instant>>,
    nonces: Mutex<TrptNonceStore>,
    /// One request at a time touches the node.
    node: Mutex<()>,
}

/// A handler that panicked must not stop the others. Nothing here is left half changed: the node
/// is read from disk for every request, and both maps only gain or lose single entries.
fn guard<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One of the places for connections; given back however the handler ends.
struct Place(Arc<AtomicUsize>);

impl Drop for Place {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Server {
    fn token(&self, headers: &str) -> Option<&TokenEntry> {
        let (scheme, token) = header_value(headers, "authorization")?.split_once(' ')?;
        let digest = sha384(token.trim().as_bytes());
        self.tokens.iter().find(|entry| scheme.eq_ignore_ascii_case("bearer") && hash::equal(&entry.digest, &digest))
    }

    fn answer(&self, request: &Request, remote: &str, peer: Option<&Peer>) -> NodeResult<Response> {
        const FORBIDDEN: &str = "403 Forbidden";
        if let Some(version) = header_value(&request.headers, "x-traceweave-protocol") {
            if version.parse() != Ok(HTTP_PROTOCOL_VERSION) {
                return Ok(Response::error("400 Bad Request", "unsupported http protocol version"));
            }
        }
        // TRPT authenticates its own requests, inside the channel only.
        if self.trpt && request.method == "POST" && request.path == TRPT_PATH {
            let Some(peer) = peer else {
                return Ok(Response::error(FORBIDDEN, "trpt needs the encrypted channel"));
            };
            let _node = guard(&self.node);
            let node = Node::open_unlocked(&self.dir)?;
            return Ok(match self.trpt(&node, &request.body, peer) {
                Ok(response) => Response::json(&response),
                Err(error) => Response::error(FORBIDDEN, error),
            });
        }
        let Some(token) = self.token(&request.headers) else {
            return Ok(Response::error("401 Unauthorized", "unauthorized"));
        };
        let _node = guard(&self.node);
        let mut node = Node::open_unlocked(&self.dir)?;
        // Inside the channel the device is known, and a token works only for its own device.
        let mut device = match peer {
            Some(peer) => Some(node.book()?.authorize(&peer.key).map_err(text)?.device_id.clone()),
            None => None,
        };
        let bound_elsewhere = |device: &str| token.device.as_deref().is_some_and(|bound| bound != device);
        if device.as_deref().is_some_and(bound_elsewhere) {
            return Ok(Response::error(FORBIDDEN, "token is bound to another device"));
        }
        match (request.method.as_str(), request.path.as_str()) {
            ("GET", "/challenge") => {
                let nonce = hex(&random::bytes::<32>().map_err(text)?);
                let mut challenges = guard(&self.challenges);
                challenges.retain(|_, created| created.elapsed() < CHALLENGE_LIFETIME);
                if challenges.len() >= MAX_CHALLENGES {
                    return Ok(Response::error("503 Service Unavailable", "too many open challenges"));
                }
                challenges.insert(nonce.clone(), Instant::now());
                Ok(Response::json(&serde_json::json!({"nonce": nonce})))
            }
            ("GET", "/handoff") => {
                if device.is_none() {
                    device = self.challenged_device(&node, &request.headers)?;
                }
                let Some(device) = device else {
                    return Ok(Response::error(FORBIDDEN, "signed device request required"));
                };
                if bound_elsewhere(&device) {
                    return Ok(Response::error(FORBIDDEN, "token is bound to another device"));
                }
                if peer.is_none() && self.seal_passphrase.is_none() {
                    return Ok(Response::error(FORBIDDEN, "a handoff outside the encrypted channel needs --seal-passphrase-env"));
                }
                let recipient = handoff::recipient(&node, &device)?;
                let content = handoff::content(&node, Some(&recipient), system_now()?)?;
                let body = match &self.seal_passphrase {
                    Some(passphrase) => handoff::seal(passphrase, &content)?,
                    None => content.to_vec(),
                };
                self.log(&node, &token.label, "GET", remote, &[])?;
                Ok(Response { status: "200 OK", content_type: "application/octet-stream", body })
            }
            ("POST", "/handoff") => {
                node = Node::open_locked(&self.dir, &self.lock)?;
                let imported = self.push(&mut node, &request.body, token, peer);
                if let Ok(report) = &imported {
                    // Without this note the answer is an error that no longer names the records.
                    self.log(&node, &token.label, "POST", remote, &request.body).inspect_err(|_| handoff::log_refused(report))?;
                }
                Ok(match imported {
                    Ok(value) => Response::json(&value),
                    Err((status, error)) => Response::error(status, error),
                })
            }
            ("GET", "/protocol") => Ok(Response::json(&protocol_value())),
            ("GET", path) if path == "/status" || path.starts_with("/status?") => {
                Ok(Response::json(&status(&node, path.contains("pending_only=1"))?))
            }
            _ => Ok(Response::error("404 Not Found", "not found")),
        }
    }

    /// The device that signed a challenge of ours for this request.
    fn challenged_device(&self, node: &Node, headers: &str) -> NodeResult<Option<String>> {
        let field = |name| header_value(headers, name);
        let (Some(device_id), Some(nonce), Some(signature)) =
            (field("x-traceweave-device"), field("x-traceweave-nonce"), field("x-traceweave-signature"))
        else {
            return Ok(None);
        };
        // Taken out before anything is checked: one challenge, one try.
        let fresh = guard(&self.challenges).remove(nonce).is_some_and(|created| created.elapsed() < CHALLENGE_LIFETIME);
        let entry = node.book()?.device(device_id).filter(|entry| entry.revoked.is_none());
        let valid = signature.len() <= 2 * MAX_COMPOSITE_SIGNATURE
            && entry.zip(unhex(signature).ok()).is_some_and(|(entry, signature)| {
                entry.key.verify(purpose::HTTP_CHALLENGE, &challenge_message(nonce), &signature).is_ok()
            });
        Ok((fresh && valid).then(|| device_id.to_string()))
    }

    fn push(&self, node: &mut Node, body: &[u8], token: &TokenEntry, peer: Option<&Peer>) -> Result<serde_json::Value, (&'static str, String)> {
        const BAD: &str = "400 Bad Request";
        const FORBIDDEN: &str = "403 Forbidden";
        let content = if envelope::is_envelope(body) {
            let passphrase = self
                .seal_passphrase
                .as_ref()
                .ok_or((FORBIDDEN, "sealed push requires --seal-passphrase-env".to_string()))?;
            handoff::unseal(passphrase, body).map_err(|error| (BAD, error))?
        } else if peer.is_some() {
            zeroize::Zeroizing::new(body.to_vec())
        } else {
            return Err((FORBIDDEN, "a handoff outside the encrypted channel must be sealed".to_string()));
        };
        let parsed = handoff::parse(&content).map_err(|error| (BAD, error))?;
        // The name inside is only a claim until the import has checked it; a wrong one fails there.
        if token.device.as_ref().is_some_and(|bound| *bound != parsed.sender_id) {
            return Err((FORBIDDEN, "token is bound to another device".to_string()));
        }
        if peer.is_some_and(|peer| peer.key != parsed.sender_key) {
            return Err((FORBIDDEN, "the handoff was made by another device than the one connected".to_string()));
        }
        handoff::import(node, &content, &Expected::default()).map_err(|error| (BAD, error))
    }

    fn log(&self, node: &Node, label: &str, method: &str, remote: &str, body: &[u8]) -> NodeResult<()> {
        let path = self.dir.join("http-audit.json");
        let mut records: Vec<serde_json::Value> = match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|error| format!("http-audit.json: {error}"))?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(format!("read http-audit.json: {error}")),
        };
        records.push(serde_json::json!({
            "at": system_now()?,
            "token_label": label,
            "method": method,
            "path": "/handoff",
            "remote": remote,
            "body_sha256": (!body.is_empty()).then(|| hex(&sha256(body))),
            "state_audit_head": node.audit_head(),
        }));
        let bytes = serde_json::to_vec_pretty(&records).map_err(text)?;
        files::write_atomic(&path, &bytes).map_err(|error| format!("write http-audit.json: {error}"))
    }

    /// Answers one request. True if the answer went out before the whole request was read.
    fn serve_stream(&self, stream: &mut (impl Read + Write), remote: &str, peer: Option<&Peer>) -> bool {
        let mut unread = false;
        let response = match read_request(stream, self.max_body) {
            Ok(request) => {
                let response = self.answer(&request, remote, peer).unwrap_or_else(|error| {
                    // The detail concerns this node, not the caller.
                    eprintln!("request failed: {}", crate::printable_text(&error));
                    Response::error("500 Internal Server Error", "the node could not answer")
                });
                // Here and not in the import: a log that is not read must not stop the other requests.
                if (request.method.as_str(), request.path.as_str()) == ("POST", "/handoff") {
                    handoff::log_refused(&serde_json::from_slice(&response.body).unwrap_or_default());
                }
                response
            }
            Err(error) if error.contains("too large") => {
                unread = true;
                Response::error("413 Payload Too Large", "request body too large")
            }
            Err(_) => return false,
        };
        let _ = response.write(stream);
        unread
    }

    /// Closing a socket with unread data resets the connection, and the peer may lose the answer that
    /// says why. So take what still comes and throw it away, for a limited time.
    fn discard(&self, tcp: &mut Timed) {
        tcp.deadline = tcp.deadline.min(Instant::now() + self.timeout);
        let mut chunk = [0u8; 16 * 1024];
        while matches!(tcp.read(&mut chunk), Ok(read) if read > 0) {}
    }

    fn serve_connection(&self, tcp: TcpStream, config: Option<Arc<rustls::ServerConfig>>) -> NodeResult<()> {
        let remote = tcp.peer_addr().map(|address| address.to_string()).unwrap_or_else(|_| "unknown".to_string());
        let mut tcp = Timed { socket: tcp, deadline: Instant::now() + self.timeout };
        if let Some(config) = config {
            let mut connection = rustls::ServerConnection::new(config).map_err(|error| format!("tls: {error}"))?;
            while connection.is_handshaking() {
                if let Err(error) = connection.complete_io(&mut tcp) {
                    // Tell the client why, if it still listens.
                    let _ = connection.write_tls(&mut tcp);
                    return Err(format!("tls handshake: {error}"));
                }
            }
            let peer = peer_of(&connection)?;
            let mut stream = rustls::StreamOwned::new(connection, tcp);
            prove_both(&mut stream, Role::Listener, &self.key, &peer)?;
            // The device is known now; a large body on a slow line gets its own time.
            stream.sock.deadline = Instant::now() + self.request_time;
            let unread = self.serve_stream(&mut stream, &remote, Some(&peer));
            stream.conn.send_close_notify();
            let _ = stream.flush();
            let _ = stream.sock.socket.shutdown(std::net::Shutdown::Write);
            if unread {
                self.discard(&mut stream.sock);
            }
        } else {
            if self.serve_stream(&mut tcp, &remote, None) {
                let _ = tcp.socket.shutdown(std::net::Shutdown::Write);
                self.discard(&mut tcp);
            }
            let _ = tcp.socket.shutdown(std::net::Shutdown::Both);
        }
        Ok(())
    }
}

fn challenge_message(nonce: &str) -> Vec<u8> {
    Writer::new().field(b"GET /handoff").field(b"insecure-loopback").field(nonce.as_bytes()).finish()
}

fn status(node: &Node, pending_only: bool) -> NodeResult<serde_json::Value> {
    let (open_steps, retryable_effects, effects_needing_reconciliation, pending_tasks) = pending_summary(&node.state);
    let mut value = serde_json::json!({
        "state_version": node.state.version,
        "policies_sha256": policies_digest(&node.state.policies),
        "open_steps": open_steps,
        "retryable_effects": retryable_effects,
        "effects_needing_reconciliation": effects_needing_reconciliation,
        "pending_tasks": pending_tasks,
    });
    if pending_only {
        value["pending_only"] = serde_json::json!(true);
        return Ok(value);
    }
    value["device_id"] = serde_json::json!(node.device_id);
    value["device_key_id"] = serde_json::json!(node.local.device.key_id);
    value["identity_id"] = serde_json::json!(node.identity_id_hex());
    value["state_sha256"] = serde_json::json!(hex(&sha256(&encode(&node.state)?)));
    value["memories"] = serde_json::json!(node.state.memories.len());
    value["policies"] = serde_json::json!(node.state.policies);
    value["tasks"] = serde_json::json!(node.state.tasks.len());
    value["audit_head"] = serde_json::json!(node.audit_head());
    Ok(value)
}

pub fn command_serve(args: &Args) -> NodeResult<String> {
    let port: u16 = args.get("port")?.parse().map_err(|_| "--port must be a number".to_string())?;
    let bind: IpAddr =
        args.optional("bind").unwrap_or("127.0.0.1").parse().map_err(|_| "--bind must be an IP address".to_string())?;
    let encrypted = args.flag("tls")?;
    if encrypted == args.flag("insecure-loopback")? {
        return Err("choose --tls true, or --insecure-loopback true for plain HTTP on this machine".to_string());
    }
    if !encrypted && !bind.is_loopback() {
        return Err("--insecure-loopback only binds to a loopback address".to_string());
    }
    let trpt = args.flag("trpt")?;
    if trpt && !encrypted {
        return Err("--trpt needs --tls true".to_string());
    }
    let once = args.flag("once")?;
    let tokens: Vec<TokenEntry> = secrets::accepted_tokens(args)?
        .into_iter()
        .map(|(label, token, device)| TokenEntry { label, digest: sha384(token.as_bytes()), device })
        .collect();
    if tokens.is_empty() {
        return Err("missing tokens: use --token-env, --token-file, --tokens-env or --tokens-file".to_string());
    }
    let timeout = Duration::from_secs(args.number("io-timeout-seconds", 10)?.max(1));
    let max_connections = args.number("max-connections", 32)?.max(1) as usize;
    let max_body = args.number("max-body-bytes", 4 * 1024 * 1024)? as usize;
    let seal_passphrase = secrets::optional(args, "seal-passphrase")?;

    let dir = PathBuf::from(args.get("dir")?);
    // Opening once shows that the node is usable, and cleans up after an interrupted command.
    let lock = files::lock_directory(&dir)?;
    let (key, config) = {
        let node = Node::open_locked(&dir, &lock)?;
        node.book()?;
        let key = node.device_key()?;
        let config =
            if encrypted { Some(tls::server_config(&key, Arc::new(Enrolled { dir: dir.clone(), seen: Mutex::new(None) }))?) } else { None };
        (key, config)
    };
    let server = Arc::new(Server {
        lock,
        nonces: Mutex::new(TrptNonceStore::load(&dir)?),
        dir,
        tokens,
        seal_passphrase,
        max_body,
        trpt,
        timeout,
        request_time: timeout.max(CLIENT_TIMEOUT),
        key,
        challenges: Mutex::new(HashMap::new()),
        node: Mutex::new(()),
    });
    let listener = TcpListener::bind((bind, port)).map_err(|error| format!("bind: {error}"))?;
    let local = listener.local_addr().map_err(|error| format!("addr: {error}"))?;
    let active = Arc::new(AtomicUsize::new(0));
    let mut served = 0usize;
    for stream in listener.incoming() {
        let mut stream = match stream {
            Ok(stream) => stream,
            Err(error) => {
                // A client that hung up, or no free descriptors for the moment.
                eprintln!("accept: {error}");
                std::thread::sleep(Duration::from_millis(50));
                continue;
            }
        };
        served += 1;
        if once {
            if let Err(error) = server.serve_connection(stream, config.clone()) {
                eprintln!("connection refused: {}", crate::printable_text(&error.to_string()));
            }
            break;
        }
        if active.load(Ordering::SeqCst) >= max_connections {
            if !encrypted {
                // Drain the pending request so closing with a 503 does not turn into an RST.
                let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
                let _ = stream.read(&mut [0u8; 4096]);
                let _ = stream.set_write_timeout(Some(Duration::from_millis(200)));
                let _ = Response::error("503 Service Unavailable", "too many connections").write(&mut stream);
            }
            let _ = stream.shutdown(std::net::Shutdown::Both);
            continue;
        }
        active.fetch_add(1, Ordering::SeqCst);
        let (server, place, config) = (Arc::clone(&server), Place(Arc::clone(&active)), config.clone());
        let started = std::thread::Builder::new().name("tw-connection".into()).spawn(move || {
            let _place = place;
            if let Err(error) = server.serve_connection(stream, config) {
                eprintln!("connection refused: {}", crate::printable_text(&error.to_string()));
            }
        });
        if let Err(error) = started {
            eprintln!("connection refused: {}", crate::printable_text(&error.to_string()));
        }
    }
    Ok(serde_json::json!({"served": served, "port": local.port()}).to_string())
}

// ---- TRPT --------------------------------------------------------------------------------------

/// Nonces of the last minutes. The channel binding already ties a request to one connection.
struct TrptNonceStore {
    path: PathBuf,
    entries: HashMap<String, i64>,
}

impl TrptNonceStore {
    fn load(dir: &Path) -> NodeResult<Self> {
        let path = dir.join("trpt-nonces.json");
        let entries = match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|error| format!("trpt-nonces.json: {error}"))?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => HashMap::new(),
            Err(error) => return Err(format!("trpt-nonces.json: {error}")),
        };
        Ok(Self { path, entries })
    }

    /// Record a nonce; an error means that it was used before or could not be recorded.
    fn use_once(&mut self, nonce: &str, now: i64) -> NodeResult<()> {
        if self.entries.contains_key(nonce) {
            return Err("trpt nonce replay".to_string());
        }
        self.entries.retain(|_, seen| now.saturating_sub(*seen) < 5 * FUTURE_SKEW_MS);
        self.entries.insert(nonce.to_string(), now);
        let bytes = serde_json::to_vec(&self.entries).map_err(text)?;
        files::write_atomic(&self.path, &bytes).map_err(|error| format!("write trpt nonces: {error}"))
    }
}

fn str_field<'a>(value: &'a serde_json::Value, key: &str) -> NodeResult<&'a str> {
    value.get(key).and_then(serde_json::Value::as_str).ok_or_else(|| format!("trpt message is missing {key}"))
}

/// The signed bytes: this connection, then every field but the signature. Object keys are sorted
/// by `serde_json`, so both ends build the same text.
fn trpt_message(fields: &serde_json::Value, binding: &[u8; 48]) -> NodeResult<Vec<u8>> {
    let mut unsigned = fields.as_object().cloned().ok_or("trpt message must be an object")?;
    unsigned.remove("signature");
    Ok(Writer::new().raw(binding).field(&serde_json::to_vec(&unsigned).map_err(text)?).finish())
}

fn trpt_sign(mut fields: serde_json::Value, purpose: traceweave_crypto::Purpose, key: &SigningKey, binding: &[u8; 48]) -> NodeResult<serde_json::Value> {
    let signature = key.sign(purpose, &trpt_message(&fields, binding)?).map_err(text)?;
    fields["signature"] = serde_json::json!(hex(&signature));
    Ok(fields)
}

fn trpt_verify(value: &serde_json::Value, purpose: traceweave_crypto::Purpose, peer: &Peer) -> NodeResult<()> {
    let signature = str_field(value, "signature")?;
    if signature.len() > 2 * MAX_COMPOSITE_SIGNATURE {
        return Err("trpt signature is too long".to_string());
    }
    peer.key
        .verify(purpose, &trpt_message(value, &peer.binding)?, &unhex(signature).map_err(text)?)
        .map_err(|_| "trpt signature does not verify".to_string())
}

impl Server {
    fn trpt(&self, node: &Node, body: &[u8], peer: &Peer) -> NodeResult<serde_json::Value> {
        let value: serde_json::Value = serde_json::from_slice(body).map_err(|error| format!("trpt request: {error}"))?;
        if value.get("version").and_then(serde_json::Value::as_u64) != Some(TRPT_VERSION) {
            return Err("unsupported trpt version".to_string());
        }
        if str_field(&value, "method")? != "POST" || str_field(&value, "path")? != TRPT_PATH {
            return Err("trpt request targets the wrong endpoint".to_string());
        }
        if str_field(&value, "signer_key_id")? != peer.key.id().to_hex() {
            return Err("trpt signer is not the connected device".to_string());
        }
        // Again, after the handshake: a revocation may have arrived in between.
        node.book()?.authorize(&peer.key).map_err(|error| format!("trpt refused: {error}"))?;
        trpt_verify(&value, purpose::TRPT_REQUEST, peer)?;
        let now = system_now()?;
        let timestamp = value.get("timestamp_ms").and_then(serde_json::Value::as_i64).ok_or("trpt message is missing timestamp_ms")?;
        if now.abs_diff(timestamp) > FUTURE_SKEW_MS as u64 {
            return Err(format!("trpt timestamp outside the window: {timestamp} vs {now}"));
        }
        let nonce = str_field(&value, "nonce")?;
        if nonce.len() != 32 || unhex(nonce).is_err() {
            return Err("trpt nonce must be 32 hex characters".to_string());
        }
        guard(&self.nonces).use_once(nonce, now)?;

        let handoff = handoff::content(node, Some(&peer.key.id()), now)?;
        let key = node.device_key()?;
        let fields = serde_json::json!({
            "version": TRPT_VERSION,
            "status": 200,
            "request_sha384": hex(&sha384(body)),
            "body_hex": hex(&handoff),
            "state_audit_head": node.audit_head().unwrap_or_else(|| ZERO_HEAD.to_string()),
            "signer_key_id": key.public().id().to_hex(),
        });
        trpt_sign(fields, purpose::TRPT_RESPONSE, &key, &peer.binding)
    }
}

pub fn command_trpt_pull(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let server_key = args.get("expected-device-key-id")?;
    let client = Client::new(args, &node, Some(server_key))?;
    if client.config.is_none() {
        return Err("trpt needs an https:// url".to_string());
    }
    let mut channel = client.connect()?;
    let peer = channel.peer.take().ok_or("trpt needs the encrypted channel")?;
    let key = node.device_key()?;
    let nonce = hex(&random::bytes::<16>().map_err(text)?);
    let fields = serde_json::json!({
        "version": TRPT_VERSION,
        "method": "POST",
        "path": TRPT_PATH,
        "nonce": nonce,
        "timestamp_ms": now_millis(args)?,
        "signer_key_id": key.public().id().to_hex(),
    });
    let request = trpt_sign(fields, purpose::TRPT_REQUEST, &key, &peer.binding)?.to_string().into_bytes();
    let response = channel.exchange(&client.authority, "POST", TRPT_PATH, "", &request, "trpt request")?;
    let value: serde_json::Value = serde_json::from_slice(&response).map_err(|error| format!("trpt response: {error}"))?;
    if value.get("version").and_then(serde_json::Value::as_u64) != Some(TRPT_VERSION) {
        return Err("unsupported trpt response version".to_string());
    }
    trpt_verify(&value, purpose::TRPT_RESPONSE, &peer)?;
    if value.get("status").and_then(serde_json::Value::as_u64) != Some(200) {
        return Err("trpt response status is not 200".to_string());
    }
    if str_field(&value, "request_sha384")? != hex(&sha384(&request)) {
        return Err("trpt response answers another request".to_string());
    }
    let content = zeroize::Zeroizing::new(unhex(str_field(&value, "body_hex")?).map_err(text)?);
    let mut expected = Expected::from_args(args)?;
    // The peer hands over its own state, not somebody else's.
    expected.device_key_id = Some(server_key);
    let imported = handoff::import(&mut node, &content, &expected)?;
    Ok(serde_json::json!({
        "imported": imported,
        "trpt": {
            "version": TRPT_VERSION,
            "channel_binding": hex(&peer.binding),
            "request_nonce": nonce,
            "server_key_id": server_key,
            "state_audit_head": value["state_audit_head"],
        }
    })
    .to_string())
}

// ---- client ------------------------------------------------------------------------------------

trait ReadWrite: Read + Write {}
impl<T: Read + Write> ReadWrite for T {}

struct Client {
    host: String,
    port: u16,
    authority: String,
    /// `None` for plain HTTP on this machine.
    config: Option<Arc<rustls::ClientConfig>>,
    /// Signs channel proofs.
    key: SigningKey,
}

/// One connection, for one request.
struct Channel {
    stream: Box<dyn ReadWrite>,
    peer: Option<Peer>,
}

impl Client {
    fn new(args: &Args, node: &Node, expected_key: Option<&str>) -> NodeResult<Self> {
        let url = args.get("url")?;
        let (encrypted, rest) = match (url.strip_prefix("https://"), url.strip_prefix("http://")) {
            (Some(rest), _) => (true, rest),
            (_, Some(rest)) => (false, rest),
            _ => return Err("--url must be https://HOST:PORT".to_string()),
        };
        let authority = rest.trim_end_matches('/').to_string();
        let (host, port) = authority.rsplit_once(':').ok_or("--url must include a port")?;
        let host = host.trim_start_matches('[').trim_end_matches(']').to_string();
        let port = port.parse().map_err(|_| "--url port must be a number".to_string())?;
        if !encrypted {
            if !args.flag("insecure-loopback")? {
                return Err("plain http is refused; use https://, or --insecure-loopback true on this machine".to_string());
            }
            if !host.parse::<IpAddr>().is_ok_and(|address| address.is_loopback()) {
                return Err("--insecure-loopback only connects to a loopback address".to_string());
            }
        }
        let key = node.device_key()?;
        let config = if encrypted {
            let expected = expected_key
                .map(|id| KeyId::from_hex(id).map_err(|_| "the expected device key id must be 96 lowercase hex characters"))
                .transpose()?;
            let policy = Pinned { book: node.book()?.clone(), expected };
            Some(tls::client_config(&key, Arc::new(policy))?)
        } else {
            None
        };
        Ok(Self { host, port, authority, config, key })
    }

    fn connect(&self) -> NodeResult<Channel> {
        let failed = |error: std::io::Error| format!("connect: {error}");
        let mut last = "connect: the name has no address".to_string();
        let socket = (self.host.as_str(), self.port)
            .to_socket_addrs()
            .map_err(failed)?
            .find_map(|address| TcpStream::connect_timeout(&address, CONNECT_TIMEOUT).map_err(|error| last = failed(error)).ok());
        let mut tcp = Timed { socket: socket.ok_or(last)?, deadline: Instant::now() + CLIENT_TIMEOUT };
        let Some(config) = &self.config else {
            return Ok(Channel { stream: Box::new(tcp), peer: None });
        };
        // Devices are known by key, not by name.
        let name = rustls::pki_types::ServerName::try_from("traceweave").map_err(|error| format!("server name: {error}"))?;
        let mut connection =
            rustls::ClientConnection::new(Arc::clone(config), name).map_err(|error| format!("tls: {error}"))?;
        while connection.is_handshaking() {
            connection.complete_io(&mut tcp).map_err(|error| format!("tls handshake: {error}"))?;
        }
        let peer = peer_of(&connection)?;
        let mut stream = rustls::StreamOwned::new(connection, tcp);
        prove_both(&mut stream, Role::Dialer, &self.key, &peer)?;
        Ok(Channel { stream: Box::new(stream), peer: Some(peer) })
    }
}

impl Channel {
    /// Send one request and return the body of a 200 answer.
    fn exchange(&mut self, host: &str, method: &str, path: &str, headers: &str, body: &[u8], what: &str) -> NodeResult<Vec<u8>> {
        let head = format!(
            "{method} {path} HTTP/1.1\r\nHost: {host}\r\nX-Traceweave-Protocol: {HTTP_PROTOCOL_VERSION}\r\n{headers}Content-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        // The server may refuse and close while we still write; what it said comes first.
        let sent = self
            .stream
            .write_all(head.as_bytes())
            .and_then(|()| self.stream.write_all(body))
            .and_then(|()| self.stream.flush());
        let (headers, rest) = match read_head(&mut self.stream) {
            Ok(answer) => answer,
            Err(error) => return Err(format!("{what} failed: {}", sent.err().map_or(error, |error| format!("send: {error}")))),
        };
        let length = content_length(&headers)?.ok_or("the answer has no length")?;
        if length as u64 > MAX_RESPONSE {
            return Err("the answer is too large".to_string());
        }
        let body = read_body(&mut self.stream, rest, length)?;
        let status = headers.lines().next().unwrap_or_default();
        if status.split_whitespace().nth(1) != Some("200") {
            let detail = serde_json::from_slice::<serde_json::Value>(&body)
                .ok()
                .and_then(|value| value["error"].as_str().map(str::to_string))
                .unwrap_or_else(|| String::from_utf8_lossy(&body).trim().to_string());
            return Err(format!("{what} rejected: {status}: {detail}"));
        }
        Ok(body)
    }
}

/// What the peer says about our handoff. Only the known fields, with their types: the rest of the
/// answer is the peer's text and has no place in our report.
fn push_report(answer: &[u8]) -> NodeResult<serde_json::Value> {
    #[derive(serde::Deserialize, serde::Serialize)]
    struct Report {
        memories_merged: u64,
        tasks_added: u64,
        task_conflicts: u64,
        records_refused: Vec<String>,
        policies_not_applied: Vec<String>,
    }
    let report: Report = serde_json::from_slice(answer)
        .map_err(|error| format!("the peer took the push, but its answer is not understood: {error}"))?;
    serde_json::to_value(report).map_err(text)
}

pub fn command_sync_url(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let pin = match args.optional("pin-file") {
        Some(path) => policy_files::load_pin(&mut node, path, args.flag("require-signed-pins")?)?,
        None => Pin::default(),
    };
    let max_age = pin.max_age_ms.map(|value| value.to_string());
    let given = Expected::from_args(args)?;
    let expected = Expected {
        device_id: given.device_id.or(pin.expected_device_id.as_deref()),
        device_key_id: given.device_key_id.or(pin.expected_device_key_id.as_deref()),
        identity_id: given.identity_id.or(pin.expected_identity.as_deref()),
        audit_head: given.audit_head.or(pin.expected_audit_head.as_deref()),
        policies: given.policies.or(pin.expected_policies_sha256.as_deref()),
        state: given.state.or(pin.expected_state_sha256.as_deref()),
        max_age_ms: given.max_age_ms.or(max_age.as_deref()),
        accept_incoming: given.accept_incoming,
    };
    let client = Client::new(args, &node, expected.device_key_id)?;
    let passphrase = secrets::optional(args, "passphrase")?;
    let auth = match secrets::token(args)? {
        Some(token) => format!("Authorization: Bearer {}\r\n", token.as_str()),
        None => String::new(),
    };
    let get = |path: &str, headers: &str, what: &str| {
        client.connect()?.exchange(&client.authority, "GET", path, &format!("{auth}{headers}"), b"", what)
    };
    let get_json = |path: &str, what: &str| -> NodeResult<serde_json::Value> {
        serde_json::from_slice(&get(path, "", what)?).map_err(|error| format!("{what}: {error}"))
    };

    let mut protocol_pins: Option<Vec<String>> = None;
    let mut warnings: Vec<String> = Vec::new();
    let protocol_checked = args.flag("check-protocol")?;
    if protocol_checked {
        let value = get_json("/protocol", "protocol request")?;
        let version = value["state_format_version"].as_u64().unwrap_or(0);
        if version != u64::from(STATE_FORMAT_VERSION) {
            return Err(format!("remote state version is {version}, not {STATE_FORMAT_VERSION}"));
        }
        if !value["handoffs"].as_array().is_some_and(|formats| formats.iter().any(|format| format == handoff::FORMAT)) {
            return Err("remote does not advertise signed handoffs".to_string());
        }
        protocol_pins = value["trust_pins"]
            .as_array()
            .map(|pins| pins.iter().filter_map(|pin| pin.as_str().map(str::to_string)).collect());
        for (name, wanted) in [
            ("device", expected.device_id.is_some()),
            ("identity", expected.identity_id.is_some()),
            ("audit_head", expected.audit_head.is_some()),
            ("policies_sha256", expected.policies.is_some()),
            ("state_sha256", expected.state.is_some()),
            ("max_age_ms", expected.max_age_ms.is_some()),
        ] {
            if wanted && protocol_pins.as_ref().is_some_and(|pins| !pins.iter().any(|pin| pin == name)) {
                warnings.push(format!("peer does not advertise the {name} pin"));
            }
        }
    }

    // The status only saves a download; the import checks the same values in the signed handoff.
    let push = args.flag("push")?;
    let mut remote_device = None;
    let pinned = [
        ("audit head", "audit_head", expected.audit_head),
        ("identity", "identity_id", expected.identity_id),
        ("policies", "policies_sha256", expected.policies),
        ("state", "state_sha256", expected.state),
        ("device", "device_id", expected.device_id),
    ];
    if push || pinned.iter().any(|(_, _, expected)| expected.is_some()) {
        let value = get_json("/status", "status request")?;
        for (what, field, expected) in pinned {
            let actual = value[field].as_str().unwrap_or("");
            if expected.is_some_and(|expected| expected != actual) {
                return Err(format!("remote {what} mismatch: expected {}, got {actual}", expected.unwrap_or_default()));
            }
        }
        remote_device = value["device_id"].as_str().map(str::to_string);
    }

    let mut device_headers = String::new();
    if client.config.is_none() {
        let nonce = get_json("/challenge", "challenge request")?["nonce"].as_str().ok_or("missing nonce")?.to_string();
        if nonce.len() != 64 || unhex(&nonce).is_err() {
            return Err("bad challenge".to_string());
        }
        let signature = node.device_key()?.sign(purpose::HTTP_CHALLENGE, &challenge_message(&nonce)).map_err(text)?;
        device_headers = format!(
            "X-Traceweave-Device: {}\r\nX-Traceweave-Nonce: {nonce}\r\nX-Traceweave-Signature: {}\r\n",
            node.device_id,
            hex(&signature)
        );
    }
    let body = get("/handoff", &device_headers, "handoff request")?;
    let content = if envelope::is_envelope(&body) {
        handoff::unseal(passphrase.as_ref().ok_or("the peer seals its handoffs: use --passphrase-env or --passphrase-file")?, &body)?
    } else if client.config.is_some() {
        zeroize::Zeroizing::new(body)
    } else {
        return Err("the peer sent an unsealed handoff outside the encrypted channel".to_string());
    };
    let imported = handoff::import(&mut node, &content, &expected)?;
    // The import is saved. If the push fails, no report follows that could name these records.
    handoff::log_refused(&imported);

    let mut push_result = serde_json::Value::Null;
    if push {
        let mut channel = client.connect()?;
        let recipient = match (&channel.peer, &remote_device) {
            (Some(peer), _) => peer.key.id(),
            (None, Some(device)) => handoff::recipient(&node, device)?,
            (None, None) => return Err("the peer did not say which device it is".to_string()),
        };
        let content = handoff::content(&node, Some(&recipient), now_millis(args)?)?;
        let body = match &passphrase {
            Some(passphrase) => handoff::seal(passphrase, &content)?,
            None if channel.peer.is_some() => content.to_vec(),
            None => return Err("a push outside the encrypted channel needs --passphrase-env or --passphrase-file".to_string()),
        };
        let answer = channel.exchange(&client.authority, "POST", "/handoff", &auth, &body, "push")?;
        // The peer took the handoff, but it may have left out some of its records.
        push_result = push_report(&answer)?;
    }
    Ok(serde_json::json!({
        "imported": imported,
        "pushed": push,
        "push_result": push_result,
        "encrypted_channel": client.config.is_some(),
        "protocol_checked": protocol_checked,
        "protocol_pins": protocol_pins,
        "protocol_warnings": warnings,
    })
    .to_string())
}
