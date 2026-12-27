// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! `serve`, `sync-url` and `trpt-pull`, over the encrypted channel and over plain loopback HTTP.

mod support;

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use support::*;
use traceweave_crypto::encoding::{hex, unhex, Writer};
use traceweave_crypto::policy::purpose;
use traceweave_crypto::tls::{self, PeerPolicy, Role};
use traceweave_crypto::{KeyId, PublicKey, SigningKey};

const TOKEN: &str = "token-test-1234567890";
const TLS: [&str; 4] = ["--tls", "true", "--tokens", "client:token-test-1234567890"];
const PLAIN: [&str; 6] = [
    "--insecure-loopback", "true", "--tokens", "client:token-test-1234567890", "--seal-passphrase", "channel",
];

/// Two nodes of one person; the first one has something to give.
fn pair(name: &str) -> (Sandbox, PathBuf, PathBuf) {
    let sandbox = Sandbox::new(name);
    let (a, b) = (sandbox.dir("a"), sandbox.dir("b"));
    init(&a, "1000");
    join(&a, &b, "1100");
    ok(&["add-memory", "--dir", text(&a), "--memory-id", "mem-a", "--content", "from A", "--at", "1200"]);
    (sandbox, a, b)
}

fn pull(dir: &Path, url: &str, extra: &[&str]) -> (bool, String) {
    let args = ["sync-url", "--dir", text(dir), "--url", url, "--token", TOKEN];
    node(&[&args[..], extra].concat())
}

fn pulled(dir: &Path, url: &str, extra: &[&str]) -> serde_json::Value {
    let (success, output) = pull(dir, url, extra);
    assert!(success, "{output}");
    json(&output)
}

fn pull_refused(dir: &Path, url: &str, extra: &[&str], reason: &str) {
    let (success, output) = pull(dir, url, extra);
    assert!(!success, "must be refused: {extra:?}");
    assert!(output.contains(reason), "expected {reason:?}, got: {output}");
}

// --- the channel ---

#[test]
fn sync_url_pulls_a_handoff() {
    let (_sandbox, a, b) = pair("sync-url");
    let server = Server::start(&a, &TLS);
    let result = pulled(&b, &server.url(), &[]);
    assert_eq!(result["imported"]["memories_merged"], 1);
    assert_eq!(result["encrypted_channel"], true);
    assert_eq!(result["protocol_checked"], false);
    assert_eq!(show(&b)["memories"], 1);
}

#[test]
fn a_device_outside_the_identity_log_gets_no_channel() {
    let (sandbox, a, b) = pair("tls-strangers");
    let mut server = Server::start(&a, &TLS);
    // The client refuses the server: its log does not know the key.
    let stranger = sandbox.dir("stranger");
    init(&stranger, "1000");
    pull_refused(&stranger, &server.url(), &[], "tls handshake");

    // The server refuses the client: in a client that would talk to anyone. TLS 1.3 lets the
    // client finish first, so the refusal may only show when it reads.
    let phone = Phone::new("android-1");
    let refused = match Channel::open(&server, &phone.key, None) {
        Ok(mut channel) => channel.get("/protocol").is_err(),
        Err(_) => true,
    };
    assert!(refused, "an unknown key must not reach the HTTP layer");
    assert!(server.running(), "the server goes on");
    assert_eq!(pulled(&b, &server.url(), &[])["imported"]["memories_merged"], 1);
}

/// The certificate alone is not enough: the hybrid key must sign this very channel.
#[test]
fn no_request_is_read_without_a_channel_proof() {
    let (_sandbox, a, _b) = pair("channel-proof");
    let phone = Phone::enroll(&a);
    let server = Server::start(&a, &TLS);
    let open = || Channel::handshake(&server, &phone.key, None).unwrap();
    let sign = |purpose, role, binding: &[u8; 48]| phone.key.sign(purpose, &tls::proof(role, binding)).unwrap();

    let earlier = open();
    let mut attempts: Vec<(&str, Channel, Vec<u8>)> = Vec::new();
    let channel = open();
    attempts.push(("empty", channel, Vec::new()));
    let channel = open();
    let proof = sign(purpose::NODE_CHANNEL, Role::Dialer, &earlier.binding);
    attempts.push(("of another connection", channel, proof));
    let channel = open();
    let proof = sign(purpose::NODE_CHANNEL, Role::Listener, &channel.binding);
    attempts.push(("of the other end", channel, proof));
    let channel = open();
    let proof = sign(purpose::SYNC_CHANNEL, Role::Dialer, &channel.binding);
    attempts.push(("for another protocol", channel, proof));
    let channel = open();
    let mut proof = sign(purpose::NODE_CHANNEL, Role::Dialer, &channel.binding);
    proof[100] ^= 1;
    attempts.push(("changed", channel, proof));
    let channel = open();
    attempts.push(("oversized", channel, vec![0; 5000]));
    for (name, mut channel, proof) in attempts {
        assert!(channel.prove(&proof).is_err(), "a proof that is {name} was accepted");
    }
    // Skipping the proof and asking right away.
    assert!(open().get("/status").is_err());

    let mut honest = Channel::open(&server, &phone.key, None).unwrap();
    assert!(honest.get("/status").unwrap().0.starts_with("HTTP/1.1 200"));
}

#[test]
fn a_revoked_device_is_cut_off_while_the_server_runs_again() {
    let (_sandbox, a, b) = pair("tls-revoked");
    let server = Server::start(&a, &TLS);
    pulled(&b, &server.url(), &[]);
    drop(server);
    revoke(&a, &device_id(&b));
    let server = Server::start(&a, &TLS);
    let (success, output) = pull(&b, &server.url(), &[]);
    assert!(!success && output.contains("alert"), "refused in the handshake: {output}");
}

#[test]
fn the_server_key_can_be_pinned() {
    let (_sandbox, a, b) = pair("tls-pin");
    let server = Server::start(&a, &TLS);
    let own = key(&b)["device_key_id"].as_str().unwrap().to_string();
    pull_refused(&b, &server.url(), &["--expected-device-key-id", &own], "tls handshake");
    pull_refused(&b, &server.url(), &["--expected-device-key-id", "abc"], "96 lowercase hex");
    let right = key(&a)["device_key_id"].as_str().unwrap().to_string();
    pulled(&b, &server.url(), &["--expected-device-key-id", &right]);
}

/// Plain HTTP exists for this machine only, has to be asked for on both ends, and never carries
/// an unsealed handoff.
#[test]
fn plain_http_is_loopback_only_and_always_sealed() {
    let (_sandbox, a, b) = pair("plain");
    let serve = |extra: &[&str], reason: &str| {
        let args = ["serve", "--dir", text(&a), "--port", "0", "--tokens", TOKEN];
        refused(&[&args[..], extra].concat(), reason);
    };
    serve(&[], "choose --tls true");
    serve(&["--tls", "true", "--insecure-loopback", "true"], "choose --tls true");
    serve(&["--insecure-loopback", "true", "--bind", "0.0.0.0"], "loopback address");
    serve(&["--insecure-loopback", "true", "--trpt", "true"], "--trpt needs --tls true");
    pull_refused(&b, "http://127.0.0.1:1", &[], "plain http is refused");
    pull_refused(&b, "http://192.0.2.1:80", &["--insecure-loopback", "true"], "loopback address");
    pull_refused(&b, "http://localhost:80", &["--insecure-loopback", "true"], "loopback address");

    let server = Server::start(&a, &PLAIN);
    let args = ["--insecure-loopback", "true", "--passphrase", "channel"];
    let result = pulled(&b, &server.plain_url(), &args);
    assert_eq!(result["imported"]["memories_merged"], 1);
    assert_eq!(result["encrypted_channel"], false);
    drop(server);

    let server = Server::start(&a, &PLAIN[..4]);
    pull_refused(&b, &server.plain_url(), &args, "needs --seal-passphrase");
}

#[test]
fn sealed_push_is_accepted() {
    let (_sandbox, a, b) = pair("sealed-push");
    ok(&["add-memory", "--dir", text(&b), "--memory-id", "mem-b", "--content", "from B", "--at", "1300"]);
    let tokens = format!("b:{TOKEN}:{}", device_id(&b));
    for (name, mode) in [("plain", "--insecure-loopback"), ("encrypted", "--tls")] {
        let server = Server::start(&a, &[mode, "true", "--tokens", &tokens, "--seal-passphrase", "channel"]);
        let url = if mode == "--tls" { server.url() } else { server.plain_url() };
        let extra: &[&str] = if mode == "--tls" { &[] } else { &["--insecure-loopback", "true"] };
        pull_refused(&b, &url, &[extra, &["--passphrase", "other", "--push", "true"]].concat(), "wrong passphrase");
        let result = pulled(&b, &url, &[extra, &["--passphrase", "channel", "--push", "true"]].concat());
        assert_eq!(result["pushed"], true, "{name}");
        assert_eq!(show(&a)["memories"], 2);
        drop(server);
        for dir in [&a, &b] {
            ok(&["add-memory", "--dir", text(dir), "--memory-id", &format!("{name}-more"), "--content", "x", "--at", "1400"]);
        }
        ok(&["delete-memory", "--dir", text(&a), "--memory-id", &format!("{name}-more"), "--at", "1500"]);
    }
}

/// Both nodes hold another text under the same clock, so each refuses the record of the other. The
/// one that pushes learns what the peer left out.
#[test]
fn a_push_reports_what_the_peer_left_out() {
    let sandbox = Sandbox::new("push-report");
    let (a, b) = (sandbox.dir("a"), sandbox.dir("b"));
    init(&a, "1000");
    let mut phone = Phone::enroll(&a);
    join(&a, &b, "1100");
    for (dir, content) in [(&a, "one"), (&b, "two")] {
        let file = sandbox.file("phone.twph");
        std::fs::write(&file, phone.handoff(dir, 1200, &state_with_memory("mem", content))).unwrap();
        ok(&import_args(dir, &file));
    }
    ok(&["add-memory", "--dir", text(&b), "--memory-id", "mem-b", "--content", "from B", "--at", "1300"]);
    let server = Server::start(&a, &TLS);
    let refused = serde_json::json!(["memory mem: invalid state: One clock identifies conflicting content"]);
    let url = server.url();
    let result = report(&["sync-url", "--dir", text(&b), "--url", &url, "--token", TOKEN, "--push", "true"]);
    assert_eq!(result["imported"]["records_refused"], refused, "{result}");
    assert_eq!(result["push_result"]["records_refused"], refused, "{result}");
    assert_eq!(result["push_result"]["memories_merged"], 1, "{result}");
    assert!(result["push_result"].get("device_id").is_none(), "only the known fields: {result}");
    assert_eq!(show(&a)["memories"], 2);
    drop(server);
    ok(&["add-memory", "--dir", text(&a), "--memory-id", "mem-c", "--content", "x", "--at", "1400"]);
    let server = Server::start(&a, &TLS);
    let url = server.url();
    let result = report(&["sync-url", "--dir", text(&b), "--url", &url, "--token", TOKEN]);
    drop(server);
    // The pull is saved, then the push fails: the refused record is named all the same.
    ok(&["add-memory", "--dir", text(&a), "--memory-id", "mem-d", "--content", "x", "--at", "1500"]);
    let server = Server::start(&a, &[&TLS[..], &["--max-body-bytes", "100"]].concat());
    let (success, output) = node(&["sync-url", "--dir", text(&b), "--url", &server.url(), "--token", TOKEN, "--push", "true"]);
    assert!(!success && output.contains("too large") && output.contains("left out \"memory mem:"), "{output}");
    assert_eq!((&result["pushed"], &result["push_result"]), (&false.into(), &serde_json::Value::Null), "{result}");
}

// --- tokens ---

#[test]
fn sync_url_sends_a_token_from_a_file() {
    use std::os::unix::fs::PermissionsExt;
    let (sandbox, a, b) = pair("token-file");
    let file = sandbox.file("token.txt");
    std::fs::write(&file, format!("{TOKEN}\n")).unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
    let server = Server::start(&a, &TLS);
    let url = server.url();
    let args = ["sync-url", "--dir", text(&b), "--url", &url, "--token-file", text(&file)];
    assert_eq!(json(&ok(&args))["imported"]["memories_merged"], 1);
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    refused(&args, "must not be readable");
}

#[test]
fn serve_accepts_multiple_tokens() {
    let (_sandbox, a, b) = pair("multi-token");
    let tokens = format!("token-other-1234567890,{TOKEN}");
    let server = Server::start(&a, &["--tls", "true", "--once", "true", "--tokens", &tokens]);
    assert_eq!(pulled(&b, &server.url(), &[])["imported"]["memories_merged"], 1);
    server.finish();
    refused(&["serve", "--dir", text(&a), "--port", "0", "--tls", "true"], "missing tokens");
    refused(&["serve", "--dir", text(&a), "--port", "0", "--tls", "true", "--tokens", "short"], "at least 16 characters");
}

#[test]
fn serve_audits_token_labels() {
    use std::os::unix::fs::PermissionsExt;
    let (sandbox, a, b) = pair("token-labels");
    let file = sandbox.file("tokens.txt");
    std::fs::write(&file, format!("phone:{TOKEN}\nlaptop:token-laptop-123456\n")).unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
    let server = Server::start(&a, &["--tls", "true", "--once", "true", "--tokens-file", text(&file)]);
    pulled(&b, &server.url(), &[]);
    server.finish();
    let query = json(&ok(&["audit-http", "--dir", text(&a)]));
    assert_eq!((&query["count"], &query["per_label"]["phone"]), (&1.into(), &1.into()));
    let row = &query["recent"][0];
    assert_eq!(row["path"], "/handoff");
    assert_eq!(row["state_audit_head"], status(&a)["audit_head"]);
    assert!(row["remote"].as_str().unwrap().starts_with("127.0.0.1:"));
    assert!(!query.to_string().contains(TOKEN), "a token is never written down");
    assert_eq!(status(&a)["http_requests"], 1);
    assert_eq!(json(&ok(&["verify", "--dir", text(&a)]))["ok"], true);
}

#[test]
fn token_device_binding_guards_every_request() {
    let (_sandbox, a, b) = pair("token-binding");
    let server = Server::start(&a, &["--tls", "true", "--tokens", &format!("b:{TOKEN}:{}", device_id(&b))]);
    assert_eq!(pulled(&b, &server.url(), &["--push", "true"])["pushed"], true);
    drop(server);
    let query = json(&ok(&["audit-http", "--dir", text(&a)]));
    let post = query["recent"].as_array().unwrap().iter().find(|row| row["method"] == "POST").unwrap().clone();
    assert_eq!(post["body_sha256"].as_str().unwrap().len(), 64);

    let server = Server::start(&a, &["--tls", "true", "--tokens", &format!("b:{TOKEN}:node-somebody-else")]);
    pull_refused(&b, &server.url(), &[], "token is bound to another device");
    pull_refused(&b, &server.url(), &["--push", "true"], "token is bound to another device");
}

/// Over plain HTTP nothing proves which device asks, except a signature over a fresh challenge.
#[test]
fn signed_challenge_guards_get_handoff() {
    let (_sandbox, a, _b) = pair("challenge");
    let phone = Phone::enroll(&a);
    let server = Server::start(&a, &PLAIN);
    let nonce = || server.get("/challenge", TOKEN).1["nonce"].as_str().unwrap().to_string();
    let ask = |device: &str, nonce: &str, signature: &str| {
        server.raw(&format!(
            "GET /handoff HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {TOKEN}\r\nX-Traceweave-Device: {device}\r\nX-Traceweave-Nonce: {nonce}\r\nX-Traceweave-Signature: {signature}\r\n\r\n"
        ))
    };
    let sign = |key: &SigningKey, nonce: &str| {
        let message = Writer::new().field(b"GET /handoff").field(b"insecure-loopback").field(nonce.as_bytes()).finish();
        hex(&key.sign(purpose::HTTP_CHALLENGE, &message).unwrap())
    };
    let forbidden = |answer: (String, serde_json::Value), what: &str| {
        assert!(answer.0.starts_with("HTTP/1.1 403"), "{what}: {}", answer.0);
    };
    forbidden(server.get("/handoff", TOKEN), "no signature");
    let used = nonce();
    let signature = sign(&phone.key, &used);
    let answer = ask("android-1", &used, &signature);
    assert!(answer.0.starts_with("HTTP/1.1 200"), "{}", answer.0);
    forbidden(ask("android-1", &used, &signature), "a challenge works once");
    let own = "ab".repeat(32);
    forbidden(ask("android-1", &own, &sign(&phone.key, &own)), "a nonce the server did not make");
    let fresh = nonce();
    forbidden(ask("android-1", &fresh, &sign(&Phone::new("x").key, &fresh)), "another key");
    let fresh = nonce();
    forbidden(ask(&device_id(&a), &fresh, &sign(&phone.key, &fresh)), "another device's name");
    let (one, two) = (nonce(), nonce());
    forbidden(ask("android-1", &one, &sign(&phone.key, &two)), "a signature for another challenge");
    // The right key, but a signature made for something else.
    let fresh = nonce();
    let message = Writer::new().field(b"GET /handoff").field(b"insecure-loopback").field(fresh.as_bytes()).finish();
    forbidden(ask("android-1", &fresh, &hex(&phone.key.sign(purpose::HANDOFF, &message).unwrap())), "another purpose");
}

// --- the server under load and misuse ---

#[test]
fn an_idle_connection_blocks_nobody() {
    let (_sandbox, a, b) = pair("idle");
    let server = Server::start(&a, &[&TLS[..], &["--io-timeout-seconds", "2"]].concat());
    let mut idle = std::net::TcpStream::connect(("127.0.0.1", server.port)).unwrap();
    let started = Instant::now();
    pulled(&b, &server.url(), &[]);
    assert!(started.elapsed() < Duration::from_secs(2), "the request waited for the idle connection");
    // The idle connection itself ends.
    idle.set_read_timeout(Some(Duration::from_secs(8))).unwrap();
    let mut rest = Vec::new();
    let _ = idle.read_to_end(&mut rest);
    assert!(started.elapsed() < Duration::from_secs(8), "the server did not give up on the idle connection");
}

/// One byte now and then must not keep a place: the time limit is for the whole setup.
#[test]
fn a_dripping_client_is_cut_at_the_deadline() {
    let (_sandbox, a, _b) = pair("drip");
    for (mode, first) in [(&TLS[..], &b"\x16\x03\x01\x40\x00"[..]), (&PLAIN[..], b"GET /status HTTP/1.1\r\nX: ")] {
        let server = Server::start(&a, &[mode, &["--io-timeout-seconds", "2"]].concat());
        let mut slow = std::net::TcpStream::connect(("127.0.0.1", server.port)).unwrap();
        let started = Instant::now();
        slow.write_all(first).unwrap();
        while slow.write_all(b"a").is_ok() {
            assert!(started.elapsed() < Duration::from_secs(8), "the server still listens to the slow client");
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(started.elapsed() >= Duration::from_secs(1), "cut too early");
    }
}

#[test]
fn oversized_request_body_is_rejected() {
    let (_sandbox, a, b) = pair("body-cap");
    let server = Server::start(&a, &[&PLAIN[..], &["--max-body-bytes", "1024"]].concat());
    let post = |length: &str, body: &str| {
        server.raw(&format!("POST /handoff HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {TOKEN}\r\nContent-Length: {length}\r\n\r\n{body}"))
    };
    assert!(post("4096", "").0.starts_with("HTTP/1.1 413"));
    // No answer at all to a message that is not well formed.
    assert_eq!(post("many", "").0, "");
    assert_eq!(post("2", "four").0, "");
    assert!(post("7", "garbage").0.starts_with("HTTP/1.1 403"), "unsealed content over plain HTTP");
    pulled(&b, &server.plain_url(), &["--insecure-loopback", "true", "--passphrase", "channel"]);
}

/// The body is larger than the buffers of the sockets, so the client is still writing when the server
/// refuses. It must get the answer and not only a broken connection.
#[test]
fn a_client_that_is_still_sending_learns_why_it_was_refused() {
    let (_sandbox, a, _b) = pair("body-cap-large");
    let server = Server::start(&a, &[&PLAIN[..], &["--max-body-bytes", "1024", "--io-timeout-seconds", "2"]].concat());
    let connect = || std::net::TcpStream::connect(("127.0.0.1", server.port)).unwrap();
    let head = |length: usize| format!("POST /handoff HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {TOKEN}\r\nContent-Length: {length}\r\n\r\n");
    let body = vec![b'x'; 32 * 1024 * 1024];
    let mut client = connect();
    client.write_all(head(body.len()).as_bytes()).unwrap();
    client.write_all(&body).unwrap();
    let mut answer = String::new();
    client.read_to_string(&mut answer).unwrap();
    assert!(answer.starts_with("HTTP/1.1 413") && answer.contains("too large"), "{answer}");

    // One that never stops does not hold the server.
    let mut endless = connect();
    endless.write_all(head(usize::MAX / 2).as_bytes()).unwrap();
    let started = Instant::now();
    while endless.write_all(&body[..64 * 1024]).is_ok() {
        assert!(started.elapsed() < Duration::from_secs(10), "the server still takes data");
    }
}

#[test]
fn serve_caps_concurrent_connections() {
    let (_sandbox, a, b) = pair("conn-cap");
    let server = Server::start(&a, &[&PLAIN[..], &["--max-connections", "1", "--io-timeout-seconds", "1"]].concat());
    let idle = std::net::TcpStream::connect(("127.0.0.1", server.port)).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    assert!(server.get("/status", TOKEN).0.starts_with("HTTP/1.1 503"));
    drop(idle);
    std::thread::sleep(Duration::from_millis(1300));
    pulled(&b, &server.plain_url(), &["--insecure-loopback", "true", "--passphrase", "channel"]);
}

#[test]
fn serve_takes_an_exclusive_node_lock() {
    let sandbox = Sandbox::new("node-lock");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    let first = Server::start(&dir, &TLS);
    let port = ["serve", "--dir", text(&dir), "--port", "0"];
    refused(&[&port[..], &TLS[..]].concat(), "another process is serving");
    drop(first);
    // Killed, not closed: the lock goes with the process.
    drop(Server::start(&dir, &TLS));
}

#[test]
fn commands_cannot_write_a_served_node() {
    let sandbox = Sandbox::new("served-lock");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    let server = Server::start(&dir, &TLS);
    let add = ["add-memory", "--dir", text(&dir), "--memory-id", "mem-1", "--content", "x", "--at", "1200"];
    refused(&add, "another process is serving");
    // Reading takes no lock.
    assert_eq!(show(&dir)["memories"], 0);
    assert_eq!(status(&dir)["memories"], 0);
    ok(&["export", "--dir", text(&dir), "--out", text(&sandbox.file("served.twph")), "--passphrase", "served"]);
    ok(&["audit", "--dir", text(&dir)]);
    drop(server);
    ok(&add);
    assert_eq!(show(&dir)["memories"], 1);
}

#[test]
fn a_get_changes_nothing_in_the_state() {
    let (_sandbox, a, b) = pair("get-audit");
    let before = std::fs::read(a.join("state.bin")).unwrap();
    let server = Server::start(&a, &TLS);
    pulled(&b, &server.url(), &[]);
    // The same state again is not newer, and the server did not make it look newer.
    pull_refused(&b, &server.url(), &[], "not newer than the last one accepted");
    drop(server);
    assert_eq!(std::fs::read(a.join("state.bin")).unwrap(), before);
    assert_eq!(status(&a)["http_requests"], 2);
}

// --- status and protocol ---

#[test]
fn serve_rejects_unknown_protocol() {
    let sandbox = Sandbox::new("protocol-version");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    let server = Server::start(&dir, &PLAIN);
    for version in ["1", "3", "999", "x"] {
        let (head, body) = server.raw(&format!(
            "GET /status HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {TOKEN}\r\nX-Traceweave-Protocol: {version}\r\n\r\n"
        ));
        assert!(head.starts_with("HTTP/1.1 400"), "{head}");
        assert_eq!(body["error"], "unsupported http protocol version");
    }
    assert!(server.get("/status", "token-wrong-1234567890").0.starts_with("HTTP/1.1 401"));
    assert!(server.get("/nothing", TOKEN).0.starts_with("HTTP/1.1 404"));
}

#[test]
fn serve_status_supports_pending_only() {
    let sandbox = Sandbox::new("serve-pending");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    ok(&["add-task", "--dir", text(&dir), "--task-id", "task-1", "--goal", "effect", "--steps", "file.write:note.md", "--at", "1100"]);
    ok(&["authorize", "--dir", text(&dir), "--task", "task-1", "--capability", "file.write", "--scope", "note.md", "--at", "1200"]);
    let crash = node(&[
        "effect-execute", "--dir", text(&dir), "--task", "task-1", "--operation", "write-note", "--capability",
        "file.write", "--scope", "note.md", "--content", "x", "--crash-after-write", "true", "--at", "1300",
    ]);
    assert!(!crash.0);
    let server = Server::start(&dir, &PLAIN);
    let (head, value) = server.get("/status?pending_only=1", TOKEN);
    assert!(head.contains("Cache-Control: no-store") && head.contains("X-Content-Type-Options: nosniff"), "{head}");
    assert_eq!(value["pending_only"], true);
    assert_eq!(value["pending_tasks"][0]["task_id"], "task-1");
    assert_eq!(value["effects_needing_reconciliation"], 1);
    assert_eq!(value["policies_sha256"].as_str().unwrap().len(), 64);
    assert!(value.get("memories").is_none());
    let (_, full) = server.get("/status", TOKEN);
    let key = key(&dir);
    assert_eq!((&full["device_key_id"], &full["identity_id"]), (&key["device_key_id"], &key["identity_id"]));
    assert_ne!(full["device_key_id"], full["identity_id"]);
    let shown = show(&dir);
    assert_eq!(full["state_sha256"], shown["state_sha256"]);
    assert_eq!(status(&dir)["state_sha256"], shown["state_sha256"]);
}

#[test]
fn serve_protocol_endpoint() {
    let sandbox = Sandbox::new("serve-protocol");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    let server = Server::start(&dir, &PLAIN);
    let (_, value) = server.get("/protocol", TOKEN);
    assert_eq!(value, json(&ok(&["protocol"])));
    assert_eq!(value["handoffs"], serde_json::json!(["TWPH4"]));
    assert!(value["trust_pins"].as_array().unwrap().iter().any(|pin| pin == "policies_sha256"));
}

#[test]
fn sync_url_checks_protocol() {
    let (_sandbox, a, b) = pair("sync-protocol");
    let server = Server::start(&a, &TLS);
    let result = pulled(&b, &server.url(), &["--check-protocol", "true"]);
    assert_eq!(result["protocol_checked"], true);
    assert_eq!(result["protocol_warnings"], serde_json::json!([]));
}

#[test]
fn sync_url_reports_http_errors() {
    let (_sandbox, a, b) = pair("sync-url-errors");
    let server = Server::start(&a, &TLS);
    let url = server.url();
    let (success, output) = node(&["sync-url", "--dir", text(&b), "--url", &url, "--token", "wrong-token-123456"]);
    assert!(!success);
    for part in ["handoff request rejected", "401", "unauthorized"] {
        assert!(output.contains(part), "{output}");
    }
    assert!(!output.contains("{\"error\""), "the error body should be unwrapped: {output}");
}

// --- pins ---

#[test]
fn sync_url_checks_every_pin_before_importing() {
    let (_sandbox, a, b) = pair("pins");
    ok(&["policy-set", "--dir", text(&a), "--name", "strict_synthesis", "--value", "true", "--at", "1200"]);
    let server = Server::start(&a, &TLS);
    let remote = status(&a);
    let field = |name: &str| remote[name].as_str().unwrap().to_string();
    let pins = [
        ("--expected-audit-head", "remote audit head mismatch", field("audit_head"), "1".repeat(64)),
        ("--expected-device-id", "remote device mismatch", field("device_id"), "node-wrong-device".to_string()),
        ("--expected-identity", "remote identity mismatch", field("identity_id"), "0".repeat(96)),
        ("--expected-policies-sha256", "remote policies mismatch", field("policies_sha256"), "0".repeat(64)),
        ("--expected-state-sha256", "remote state mismatch", field("state_sha256"), "0".repeat(64)),
    ];
    let mut right = Vec::new();
    for (option, reason, good, bad) in &pins {
        pull_refused(&b, &server.url(), &[option, bad], reason);
        right.extend([*option, good.as_str()]);
    }
    assert_eq!(show(&b)["memories"], 0);
    assert_eq!(status(&a)["audit_head"], remote["audit_head"], "asking for the status changes nothing");
    assert_eq!(pulled(&b, &server.url(), &right)["imported"]["memories_merged"], 1);
}

fn pin_for(dir: &Path) -> serde_json::Value {
    let status = status(dir);
    serde_json::json!({
        "version": 1,
        "max_age_ms": 600_000,
        "expected_device_id": status["device_id"],
        "expected_device_key_id": status["device_key_id"],
        "expected_identity": status["identity_id"],
        "expected_audit_head": status["audit_head"],
        "expected_state_sha256": status["state_sha256"],
    })
}

#[test]
fn sync_url_reads_pins_from_a_file() {
    let (sandbox, a, b) = pair("pin-file");
    let mut pin = pin_for(&a);
    let file = sandbox.file("pin.json");
    std::fs::write(&file, pin.to_string()).unwrap();
    let server = Server::start(&a, &TLS);
    assert_eq!(pulled(&b, &server.url(), &["--pin-file", text(&file)])["imported"]["memories_merged"], 1);
    pin["expected_state_sha256"] = "0".repeat(64).into();
    std::fs::write(&file, pin.to_string()).unwrap();
    pull_refused(&b, &server.url(), &["--pin-file", text(&file)], "remote state mismatch");
}

#[test]
fn pin_files_are_checked_before_any_network_access() {
    let (sandbox, a, _) = pair("pin-bad");
    let file = sandbox.file("pin.json");
    for (pin, reason) in [
        (r#"{"version": 1, "expected_device_id": 1}"#, "must be a string"),
        (r#"{"version": 1, "surprise": "x"}"#, "unknown pin key"),
        (r#"{"version": 1, "expected_identity": "not-hex"}"#, "96 lowercase hex"),
        (r#"{"version": 1, "expected_audit_head": "AB"}"#, "64 lowercase hex"),
        (r#"{"version": 1, "max_age_ms": 0}"#, "positive integer"),
        (r#"{"version": 2, "expected_device_id": "node-x"}"#, "pin version must be 1"),
        (r#"{"expected_device_id": "node-x"}"#, "pin version must be 1"),
        ("[]", "pin"),
        ("", "pin file"),
    ] {
        std::fs::write(&file, pin).unwrap();
        pull_refused(&a, "https://127.0.0.1:1", &["--pin-file", text(&file)], reason);
    }
    std::fs::write(&file, r#"{"version": 1, "max_age_ms": 60000, "expected_device_id": "node-x"}"#).unwrap();
    pull_refused(&a, "https://127.0.0.1:1", &["--pin-file", text(&file)], "connect");
}

#[test]
fn sync_url_verifies_signed_pin_files() {
    let (sandbox, a, b) = pair("signed-pin");
    let plain = sandbox.file("pin.json");
    std::fs::write(&plain, pin_for(&a).to_string()).unwrap();
    let (first, second) = (sandbox.file("first.json"), sandbox.file("second.json"));
    for out in [&first, &second] {
        ok(&["pin-sign", "--dir", text(&a), "--in", text(&plain), "--out", text(out)]);
    }
    refused(&["pin-sign", "--dir", text(&b), "--in", text(&plain), "--out", "/dev/null"], "does not hold the identity key");
    // Signing changed the state of A, so both pins expect an older one. They still show that the
    // signature is checked first.
    let mut pin = pin_for(&a);
    pin.as_object_mut().unwrap().remove("expected_audit_head");
    pin.as_object_mut().unwrap().remove("expected_state_sha256");
    std::fs::write(&plain, pin.to_string()).unwrap();
    let third = sandbox.file("third.json");
    ok(&["pin-sign", "--dir", text(&a), "--in", text(&plain), "--out", text(&third)]);

    let server = Server::start(&a, &TLS);
    let url = server.url();
    let signed = std::fs::read_to_string(&third).unwrap();
    let bad = sandbox.file("bad.json");
    let mut changed = json(&signed);
    changed["pin"] = changed["pin"].as_str().unwrap().replace("600000", "600001").into();
    let mut renumbered = json(&signed);
    renumbered["signature"]["sequence"] = 99.into();
    let mut other_purpose = json(&signed);
    other_purpose["signature"]["purpose"] = "traceweave/adapters".into();
    let mut signature = json(&signed);
    let text_signature = signature["signature"]["signature"].as_str().unwrap().to_string();
    signature["signature"]["signature"] = hex(&flipped(&unhex(&text_signature).unwrap(), 40)).into();
    for value in [changed, renumbered, other_purpose, signature] {
        std::fs::write(&bad, value.to_string()).unwrap();
        pull_refused(&b, &url, &["--pin-file", text(&bad)], "pin signature does not verify");
    }
    pull_refused(&b, &url, &["--pin-file", text(&plain), "--require-signed-pins", "true"], "pin file is not signed");
    pulled(&b, &url, &["--pin-file", text(&third), "--require-signed-pins", "true"]);
    // After the third pin the earlier ones are out of date.
    for old in [&first, &second] {
        pull_refused(&b, &url, &["--pin-file", text(old)], "which this node already accepted");
    }
    drop(server);

    // Another identity's signature is worth nothing here.
    let stranger = sandbox.dir("stranger");
    init(&stranger, "1000");
    let foreign = sandbox.file("foreign.json");
    ok(&["pin-sign", "--dir", text(&stranger), "--in", text(&plain), "--out", text(&foreign)]);
    pull_refused(&b, "https://127.0.0.1:1", &["--pin-file", text(&foreign)], "not signed by the current identity key");
}

// --- TRPT: signed requests and answers, tied to one connection ---

const TRPT: [&str; 6] = ["--tls", "true", "--trpt", "true", "--tokens", "client:token-test-1234567890"];

#[test]
fn trpt_pull_uses_a_device_bound_channel() {
    let (_sandbox, a, b) = pair("trpt");
    let server = Server::start(&a, &TRPT);
    let (server_key, own_key) = (key(&a)["device_key_id"].clone(), key(&b)["device_key_id"].clone());
    let url = server.url();
    let args = ["trpt-pull", "--dir", text(&b), "--url", &url];
    refused(&args, "expected-device-key-id");
    let run = |key: &serde_json::Value| {
        node(&[&args[..], &["--expected-device-key-id", key.as_str().unwrap()]].concat())
    };
    let (success, output) = run(&own_key);
    assert!(!success && output.contains("tls handshake"), "{output}");
    let (success, output) = run(&server_key);
    assert!(success, "{output}");
    let result = json(&output);
    assert_eq!(result["imported"]["memories_merged"], 1);
    assert_eq!(result["trpt"]["version"], 2);
    assert_eq!(result["trpt"]["server_key_id"], server_key);
    assert_eq!(result["trpt"]["channel_binding"].as_str().unwrap().len(), 96);
    assert_eq!(show(&b)["memories"], 1);
    refused(
        &["trpt-pull", "--dir", text(&b), "--url", &server.plain_url(), "--insecure-loopback", "true",
          "--expected-device-key-id", server_key.as_str().unwrap()],
        "trpt needs an https:// url",
    );
}

#[test]
fn trpt_pull_of_a_stranger_stops_at_a_server_it_does_not_know() {
    let (sandbox, a, _b) = pair("trpt-unenrolled");
    let stranger = sandbox.dir("stranger");
    init(&stranger, "1100");
    let mut server = Server::start(&a, &TRPT);
    let key_id = key(&a)["device_key_id"].as_str().unwrap().to_string();
    refused(
        &["trpt-pull", "--dir", text(&stranger), "--url", &server.url(), "--expected-device-key-id", &key_id],
        "tls handshake",
    );
    assert!(server.running());
}

/// A client that trusts any server, so that a test can choose what to send.
struct Channel {
    stream: rustls::StreamOwned<rustls::ClientConnection, std::net::TcpStream>,
    binding: [u8; 48],
}

#[derive(Debug)]
struct Anyone(Option<KeyId>);

impl PeerPolicy for Anyone {
    fn allow(&self, key: &PublicKey) -> Result<(), String> {
        match &self.0 {
            Some(expected) if *expected != key.id() => Err("another key".to_string()),
            _ => Ok(()),
        }
    }
}

impl Channel {
    /// Handshake and proofs, as the real client does it.
    fn open(server: &Server, key: &SigningKey, expected: Option<KeyId>) -> Result<Self, String> {
        let mut channel = Self::handshake(server, key, expected)?;
        let proof = tls::proof(Role::Dialer, &channel.binding);
        channel.prove(&key.sign(purpose::NODE_CHANNEL, &proof).unwrap())?;
        Ok(channel)
    }

    /// Send this as our proof; an error means that the server hung up instead of proving itself.
    fn prove(&mut self, signature: &[u8]) -> Result<(), String> {
        let answer = (|| {
            self.stream.write_all(&Writer::new().field(signature).finish())?;
            let mut length = [0u8; 4];
            self.stream.read_exact(&mut length)?;
            let mut signature = vec![0u8; u32::from_be_bytes(length) as usize];
            self.stream.read_exact(&mut signature)?;
            Ok(signature)
        })();
        let signature = answer.map_err(|error: std::io::Error| error.to_string())?;
        let server = tls::device_key(&self.stream.conn.peer_certificates().unwrap()[0]).unwrap();
        server.verify(purpose::NODE_CHANNEL, &tls::proof(Role::Listener, &self.binding), &signature).map_err(|error| error.to_string())
    }

    fn handshake(server: &Server, key: &SigningKey, expected: Option<KeyId>) -> Result<Self, String> {
        let config = tls::client_config(key, Arc::new(Anyone(expected)))?;
        let name = rustls::pki_types::ServerName::try_from("traceweave").unwrap();
        let mut connection = rustls::ClientConnection::new(config, name).unwrap();
        let mut tcp = std::net::TcpStream::connect(("127.0.0.1", server.port)).unwrap();
        while connection.is_handshaking() {
            connection.complete_io(&mut tcp).map_err(|error| error.to_string())?;
        }
        let binding = tls::channel_binding(&connection, b"traceweave/node/2").map_err(|error| error.to_string())?;
        Ok(Self { stream: rustls::StreamOwned::new(connection, tcp), binding })
    }

    fn send(&mut self, method: &str, path: &str, body: &[u8]) -> Result<(String, serde_json::Value), String> {
        let head = format!("{method} {path} HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {TOKEN}\r\nContent-Length: {}\r\n\r\n", body.len());
        self.stream.write_all(&[head.as_bytes(), body].concat()).map_err(|error| error.to_string())?;
        let mut response = String::new();
        self.stream.read_to_string(&mut response).map_err(|error| error.to_string())?;
        let (head, body) = response.split_once("\r\n\r\n").ok_or("no answer")?;
        Ok((head.to_string(), serde_json::from_str(body).unwrap()))
    }

    fn get(&mut self, path: &str) -> Result<(String, serde_json::Value), String> {
        self.send("GET", path, b"")
    }

    /// Send a TRPT request and return the error the server answers with, or `None`.
    fn trpt(mut self, request: &serde_json::Value) -> Option<String> {
        let (head, body) = self.send("POST", "/trpt/handoff", request.to_string().as_bytes()).unwrap();
        assert_eq!(head.starts_with("HTTP/1.1 200"), body.get("error").is_none(), "{head} {body}");
        body["error"].as_str().map(str::to_string)
    }
}

fn trpt_request(key: &SigningKey, binding: &[u8; 48], nonce: &str, change: &[(&str, serde_json::Value)]) -> serde_json::Value {
    let mut request = serde_json::json!({
        "version": 2, "method": "POST", "path": "/trpt/handoff", "nonce": nonce, "timestamp_ms": now_ms(),
        "signer_key_id": key.public().id().to_hex(),
    });
    for (field, value) in change {
        request[*field] = value.clone();
    }
    let message = Writer::new().raw(binding).field(request.to_string().as_bytes()).finish();
    request["signature"] = hex(&key.sign(purpose::TRPT_REQUEST, &message).unwrap()).into();
    request
}

fn nonce() -> String {
    hex(&traceweave_crypto::random::bytes::<16>().unwrap())
}

#[test]
fn trpt_rejects_changed_misdirected_and_replayed_requests() {
    let (_sandbox, a, _b) = pair("trpt-attacks");
    let phone = Phone::enroll(&a);
    let server = Server::start(&a, &TRPT);
    let open = |server: &Server| Channel::open(server, &phone.key, None).unwrap();
    let expect = |error: Option<String>, reason: &str| {
        let error = error.unwrap_or_else(|| panic!("must be refused: {reason}"));
        assert!(error.contains(reason), "expected {reason:?}, got {error:?}");
    };

    // The request of one connection, carried to another one.
    let (first, second) = (open(&server), open(&server));
    assert_ne!(first.binding, second.binding);
    let request = trpt_request(&phone.key, &first.binding, &nonce(), &[]);
    expect(second.trpt(&request), "signature does not verify");
    // In its own connection it is fine.
    assert_eq!(first.trpt(&request), None);

    for (field, value, reason) in [
        ("version", 1.into(), "unsupported trpt version"),
        ("version", 3.into(), "unsupported trpt version"),
        ("path", "/handoff".into(), "wrong endpoint"),
        ("method", "GET".into(), "wrong endpoint"),
        ("signer_key_id", "0".repeat(96).into(), "not the connected device"),
        ("timestamp_ms", (now_ms() - 700_000).into(), "timestamp outside the window"),
        ("timestamp_ms", (now_ms() + 700_000).into(), "timestamp outside the window"),
        ("timestamp_ms", "now".into(), "missing timestamp_ms"),
        ("nonce", "short".into(), "32 hex characters"),
    ] {
        let channel = open(&server);
        let request = trpt_request(&phone.key, &channel.binding, &nonce(), &[(field, value)]);
        expect(channel.trpt(&request), reason);
    }

    // Changed after signing, a field the server does not know, and no signature.
    let channel = open(&server);
    let mut request = trpt_request(&phone.key, &channel.binding, &nonce(), &[]);
    request["timestamp_ms"] = now_ms().wrapping_add(1).into();
    expect(channel.trpt(&request), "signature does not verify");
    let channel = open(&server);
    let mut request = trpt_request(&phone.key, &channel.binding, &nonce(), &[]);
    request["extra"] = true.into();
    expect(channel.trpt(&request), "signature does not verify");
    let channel = open(&server);
    let mut request = trpt_request(&phone.key, &channel.binding, &nonce(), &[]);
    request.as_object_mut().unwrap().remove("signature");
    expect(channel.trpt(&request), "missing signature");

    // A nonce works once, also after a restart.
    let used = nonce();
    let channel = open(&server);
    let request = trpt_request(&phone.key, &channel.binding, &used, &[]);
    assert_eq!(channel.trpt(&request), None);
    drop(server);
    let server = Server::start(&a, &TRPT);
    let channel = open(&server);
    let request = trpt_request(&phone.key, &channel.binding, &used, &[]);
    expect(channel.trpt(&request), "nonce replay");
}

/// A paired device that answers with something else than what was asked for.
#[test]
fn trpt_pull_checks_the_answer() {
    let (_sandbox, a, b) = pair("trpt-answers");
    let mut phone = Phone::enroll(&a);
    ok(&["identity-import", "--dir", text(&b), "--in", text(&identity_log(&a))]);
    let key_id = phone.key.public().id().to_hex();
    type Change = dyn Fn(&mut serde_json::Value, &mut [u8; 48]) + Sync;
    let mut round = |change: &Change, after: &(dyn Fn(&mut serde_json::Value) + Sync)| {
        let state = state_with_memory("mem-9", "from the phone");
        let handoff = phone.draft(&b, now_ms(), &state).sign(&phone.key);
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let url = format!("https://{}", listener.local_addr().unwrap());
        let config = tls::server_config(&phone.key, Arc::new(Anyone(None))).unwrap();
        std::thread::scope(|scope| {
            let key = &phone.key;
            scope.spawn(move || {
                let mut tcp = listener.accept().unwrap().0;
                tcp.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
                let mut connection = rustls::ServerConnection::new(config).unwrap();
                while connection.is_handshaking() {
                    connection.complete_io(&mut tcp).unwrap();
                }
                let mut binding = tls::channel_binding(&connection, b"traceweave/node/2").unwrap();
                let mut stream = rustls::StreamOwned::new(connection, tcp);
                let mut length = [0; 4];
                stream.read_exact(&mut length).unwrap();
                stream.read_exact(&mut vec![0; u32::from_be_bytes(length) as usize]).unwrap();
                let proof = key.sign(purpose::NODE_CHANNEL, &tls::proof(Role::Listener, &binding)).unwrap();
                stream.write_all(&Writer::new().field(&proof).finish()).unwrap();
                let mut request = Vec::new();
                let body = loop {
                    let mut chunk = [0; 4096];
                    let count = stream.read(&mut chunk).unwrap();
                    assert!(count > 0, "the request was cut");
                    request.extend_from_slice(&chunk[..count]);
                    let Some(head) = request.windows(4).position(|part| part == b"\r\n\r\n") else { continue };
                    let text = String::from_utf8_lossy(&request[..head]).to_string();
                    let length: usize = text.lines().find_map(|line| line.strip_prefix("Content-Length: ")).unwrap().parse().unwrap();
                    if request.len() == head + 4 + length {
                        break request[head + 4..].to_vec();
                    }
                };
                let mut answer = serde_json::json!({
                    "version": 2, "status": 200, "body_hex": hex(&handoff), "state_audit_head": "0".repeat(64),
                    "request_sha384": hex(&traceweave_crypto::hash::sha384(&body)), "signer_key_id": key.public().id().to_hex(),
                });
                change(&mut answer, &mut binding);
                let message = Writer::new().raw(&binding).field(answer.to_string().as_bytes()).finish();
                answer["signature"] = hex(&key.sign(purpose::TRPT_RESPONSE, &message).unwrap()).into();
                after(&mut answer);
                let answer = answer.to_string();
                let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", answer.len());
                stream.write_all(&[head.as_bytes(), answer.as_bytes()].concat()).unwrap();
                stream.conn.send_close_notify();
                let _ = stream.flush();
            });
            node(&["trpt-pull", "--dir", text(&b), "--url", &url, "--expected-device-key-id", &key_id])
        })
    };
    let same = |_: &mut serde_json::Value| {};
    let as_is = |_: &mut serde_json::Value, _: &mut [u8; 48]| {};
    let cases: [(&str, (bool, String)); 6] = [
        ("signature does not verify", round(&|_, binding| binding[0] ^= 1, &same)),
        ("signature does not verify", round(&as_is, &|answer| answer["body_hex"] = "00".into())),
        ("missing signature", round(&as_is, &|answer| drop(answer.as_object_mut().unwrap().remove("signature")))),
        ("answers another request", round(&|answer, _| answer["request_sha384"] = "0".repeat(96).into(), &same)),
        ("status is not 200", round(&|answer, _| answer["status"] = 500.into(), &same)),
        ("unsupported trpt response version", round(&|answer, _| answer["version"] = 1.into(), &same)),
    ];
    for (reason, (success, output)) in cases {
        assert!(!success && output.contains(reason), "expected {reason:?}: {output}");
    }
    assert!(!state_text(&b).contains("mem-9"));
    let (success, output) = round(&as_is, &same);
    assert!(success, "{output}");
    assert!(state_text(&b).contains("mem-9"));
}

#[test]
fn trpt_closes_the_connection_after_one_request() {
    let (_sandbox, a, _b) = pair("trpt-once");
    let phone = Phone::enroll(&a);
    let server = Server::start(&a, &TRPT);
    let mut channel = Channel::open(&server, &phone.key, None).unwrap();
    let request = trpt_request(&phone.key, &channel.binding, &nonce(), &[]).to_string();
    assert!(channel.send("POST", "/trpt/handoff", request.as_bytes()).unwrap().0.starts_with("HTTP/1.1 200"));
    let request = trpt_request(&phone.key, &channel.binding, &nonce(), &[]).to_string();
    assert!(channel.send("POST", "/trpt/handoff", request.as_bytes()).is_err());
}

/// The connection is open, then a push brings the news that its device was revoked.
#[test]
fn a_revocation_counts_for_connections_that_are_already_open() {
    let (sandbox, a, b) = pair("trpt-revoke");
    let phone = Phone::enroll(&a);
    // B learns the phone from A, serves, and later learns from A that it was revoked.
    ok(&import_args(&b, &sealed(&sandbox, &a, &b, "2000")));
    let server = Server::start(&b, &TRPT);
    let trpt = Channel::open(&server, &phone.key, None).unwrap();
    let mut http = Channel::open(&server, &phone.key, None).unwrap();
    revoke(&a, "android-1");
    let url = server.url();
    assert!(Channel::open(&server, &phone.key, None).is_ok(), "B does not know it yet");
    // B made no change since, so there is nothing newer to pull; the push goes first.
    ok(&["sync-url", "--dir", text(&a), "--url", &url, "--token", TOKEN, "--push", "true"]);
    assert!(Channel::open(&server, &phone.key, None).is_err(), "no new channel for a revoked device");
    let request = trpt_request(&phone.key, &trpt.binding, &nonce(), &[]);
    let error = trpt.trpt(&request).expect("a revoked device must be refused");
    assert!(error.contains("revoked"), "{error}");
    let (head, _) = http.get("/handoff").unwrap();
    assert!(!head.starts_with("HTTP/1.1 200"), "{head}");
}

// --- documentation ---

/// The table in the README lists messages that the binary really prints.
#[test]
fn troubleshooting_table_matches_emitted_errors() {
    let readme = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/README.md")).unwrap();
    let (sandbox, a, _b) = pair("docs-errors");
    let documented = |args: &[&str], message: &str| {
        refused(args, message);
        assert!(readme.contains(message), "the README does not explain {message:?}");
    };
    let pin = sandbox.file("pin.json");
    let pull = ["sync-url", "--dir", text(&a), "--url", "https://127.0.0.1:1", "--pin-file", text(&pin)];
    std::fs::write(&pin, r#"{"version": 2}"#).unwrap();
    documented(&pull, "pin version must be 1");
    std::fs::write(&pin, r#"{"version": 1, "surprise": "x"}"#).unwrap();
    documented(&pull, "unknown pin key");

    let mut stranger = Phone::new("android-1");
    stranger.learn(&a);
    let file = sandbox.file("stranger.twph");
    std::fs::write(&file, stranger.handoff(&a, 4000, &state_with_memory("mem-1", "docs"))).unwrap();
    documented(&import_args(&a, &file), "handoff refused: device key is not enrolled");
    let _server = Server::start(&a, &TLS);
    documented(&["add-memory", "--dir", text(&a), "--content", "x"], "another process is serving this node");
}
