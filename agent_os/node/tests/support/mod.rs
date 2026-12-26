// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Shared by the integration tests: running the node, a second device in this process, and a
//! look inside sealed files.

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use traceweave_crypto::encoding::{hex, Reader, Writer};
use traceweave_crypto::envelope::{self, Unlock};
use traceweave_crypto::policy::purpose;
use traceweave_crypto::{KeyUsage, PublicKey, SigningKey};
use traceweave_portable::{Clock, DeviceKeyRequest, IdentityBook, SubstrateState, Version};

pub struct Sandbox {
    root: PathBuf,
}

impl Sandbox {
    pub fn new(name: &str) -> Self {
        let tag = hex(&traceweave_crypto::random::bytes::<8>().unwrap());
        let root = std::env::temp_dir().join(format!("traceweave-node-{name}-{tag}"));
        std::fs::create_dir_all(&root).unwrap();
        Self { root }
    }

    pub fn dir(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    pub fn file(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

pub fn text(path: &Path) -> &str {
    path.to_str().unwrap()
}

/// Passphrases must have twelve characters; the tests use short names for them.
pub fn passphrase(name: &str) -> String {
    format!("{name} for this test")
}

/// The node refuses secrets in its arguments, so `--passphrase X` in a test becomes an
/// environment variable and `--passphrase-env`.
pub fn command(args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_traceweave-node"));
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        let secret = match *arg {
            "--passphrase" | "--seal-passphrase" => rest.next().map(|name| passphrase(name)),
            "--token" | "--tokens" | "--recovery-code" => rest.next().map(ToString::to_string),
            _ => None,
        };
        match secret {
            Some(secret) => {
                let variable = format!("TW_TEST_{}", arg[2..].to_uppercase().replace('-', "_"));
                command.arg(format!("{arg}-env")).arg(&variable).env(&variable, secret);
            }
            None => {
                command.arg(arg);
            }
        }
    }
    command
}

pub fn run(mut command: Command) -> (bool, String) {
    let output = command.stdin(Stdio::null()).output().expect("node binary runs");
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    (output.status.success(), format!("{stdout} {stderr}").trim().to_string())
}

pub fn node(args: &[&str]) -> (bool, String) {
    run(command(args))
}

pub fn node_with_env(args: &[&str], envs: &[(&str, &str)]) -> (bool, String) {
    let mut command = command(args);
    command.envs(envs.iter().copied());
    run(command)
}

pub fn ok(args: &[&str]) -> String {
    let (success, output) = node(args);
    assert!(success, "command failed: {args:?}\n{output}");
    output
}

/// The command must fail, and say `reason`.
pub fn refused(args: &[&str], reason: &str) {
    let (success, output) = node(args);
    assert!(!success, "must be refused: {args:?}\n{output}");
    assert!(output.contains(reason), "expected {reason:?}, got: {output}");
}

/// The report of a command that may also write notes to stderr.
pub fn report(args: &[&str]) -> serde_json::Value {
    let output = command(args).output().unwrap();
    assert!(output.status.success(), "{args:?}: {}", String::from_utf8_lossy(&output.stderr));
    json(&String::from_utf8(output.stdout).unwrap())
}

pub fn json(text: &str) -> serde_json::Value {
    serde_json::from_str(text).expect("node prints JSON")
}

pub fn init(dir: &Path, at: &str) -> serde_json::Value {
    json(&ok(&["init", "--dir", text(dir), "--key-files", "true", "--at", at]))
}

pub fn key(dir: &Path) -> serde_json::Value {
    json(&ok(&["key", "--dir", text(dir)]))
}

pub fn show(dir: &Path) -> serde_json::Value {
    json(&ok(&["show", "--dir", text(dir)]))
}

pub fn status(dir: &Path) -> serde_json::Value {
    json(&ok(&["status", "--dir", text(dir)]))
}

pub fn device_id(dir: &Path) -> String {
    json(&std::fs::read_to_string(dir.join("node.json")).unwrap())["device_id"].as_str().unwrap().to_string()
}

pub fn identity_id(dir: &Path) -> String {
    key(dir)["identity_id"].as_str().unwrap().to_string()
}

/// Let `owner` enrol the device behind a request file.
pub fn trust(owner: &Path, request: &Path, extra: &[&str]) {
    let parsed: DeviceKeyRequest = serde_json::from_slice(&std::fs::read(request).unwrap()).unwrap();
    let key_id = PublicKey::from_hex(&parsed.key).unwrap().id().to_hex();
    let mut args =
        vec!["trust", "--dir", text(owner), "--request", text(request), "--device-key-id", &key_id, "--at", "1500"];
    args.extend_from_slice(extra);
    ok(&args);
}

pub fn identity_log(owner: &Path) -> PathBuf {
    let out = owner.join("identity-log.test");
    ok(&["identity-export", "--dir", text(owner), "--out", text(&out)]);
    out
}

/// A new node that belongs to the same person as `owner`.
pub fn join(owner: &Path, dir: &Path, at: &str) {
    ok(&["init", "--dir", text(dir), "--key-files", "true", "--join", "true", "--at", at]);
    let request = dir.join("request.test");
    ok(&["key-request", "--dir", text(dir), "--out", text(&request)]);
    trust(owner, &request, &[]);
    let log = identity_log(owner);
    ok(&["identity-import", "--dir", text(dir), "--in", text(&log), "--identity-id", &identity_id(owner)]);
}

pub fn revoke(owner: &Path, device: &str) {
    ok(&["revoke", "--dir", text(owner), "--device-id", device, "--reason", "lost", "--at", "5000"]);
}

/// Write a handoff from one node to another and return the file.
pub fn sealed(sandbox: &Sandbox, from: &Path, to: &Path, at: &str) -> PathBuf {
    let out = sandbox.file(&format!("{}-{at}.twph", hex(&traceweave_crypto::random::bytes::<4>().unwrap())));
    ok(&[
        "seal-handoff", "--dir", text(from), "--to", &device_id(to), "--out", text(&out),
        "--passphrase", "handoff", "--at", at,
    ]);
    out
}

pub fn import_args<'a>(dir: &'a Path, file: &'a Path) -> [&'a str; 7] {
    ["import-handoff", "--dir", text(dir), "--in", text(file), "--passphrase", "handoff"]
}

/// What is inside `state.bin` of a node with key files: the device part and the state.
pub fn opened(dir: &Path) -> (serde_json::Value, serde_json::Value) {
    let device = device_id(dir);
    let key: [u8; 32] =
        std::fs::read(dir.join(format!("keys/{device}.state.key"))).unwrap().as_slice().try_into().unwrap();
    let bytes = std::fs::read(dir.join("state.bin")).unwrap();
    let content = envelope::unseal(Unlock::Key(&key), purpose::SEALED_STATE, device.as_bytes(), &bytes).unwrap();
    let mut reader = Reader::new(&content, "state");
    reader.expect(b"TWNS1").unwrap();
    let local = serde_json::from_slice(reader.field(usize::MAX).unwrap()).unwrap();
    let state = serde_json::from_slice(reader.field(usize::MAX).unwrap()).unwrap();
    reader.finish().unwrap();
    (local, state)
}

pub fn state_text(dir: &Path) -> String {
    opened(dir).1.to_string()
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64
}

pub fn state_with_memory(id: &str, content: &str) -> SubstrateState {
    let mut state = SubstrateState::new();
    let clock = Clock(std::iter::once(("android-1".to_string(), 1u64)).collect());
    state.merge_memory(id, &[Version { clock, value: Some(content.to_string()) }]).unwrap();
    state
}

/// Another device of the same person, played by the test. It writes handoffs with its own code,
/// so these tests also pin the wire format.
pub struct Phone {
    pub key: SigningKey,
    pub id: String,
    pub book: IdentityBook,
    pub sequence: u64,
}

/// The parts of a handoff that a test may want to forge.
pub struct Draft {
    pub identity_id: [u8; 48],
    pub sender_id: String,
    pub recipient: [u8; 48],
    pub sequence: u64,
    pub at: i64,
    pub state: Vec<u8>,
}

impl Draft {
    pub fn sign(&self, key: &SigningKey) -> Vec<u8> {
        let unsigned = Writer::new()
            .raw(b"TWPH4")
            .raw(&self.identity_id)
            .field(self.sender_id.as_bytes())
            .field(key.public().encode())
            .raw(&self.recipient)
            .u64(self.sequence)
            .i64(self.at)
            .field(&self.state)
            .finish();
        let signature = key.sign(purpose::HANDOFF, &unsigned).unwrap();
        Writer::new().raw(&unsigned).field(&signature).finish()
    }
}

pub fn seal(name: &str, content: &[u8]) -> Vec<u8> {
    envelope::seal(Unlock::Passphrase(&passphrase(name)), purpose::SEALED_HANDOFF, b"TWPH4", content).unwrap()
}

pub fn key_id_of(dir: &Path) -> [u8; 48] {
    let id = key(dir)["device_key_id"].as_str().unwrap().to_string();
    traceweave_crypto::encoding::unhex(&id).unwrap().try_into().unwrap()
}

impl Phone {
    pub fn new(id: &str) -> Self {
        let secret = SigningKey::generate_secret(KeyUsage::Device).unwrap();
        let key = SigningKey::from_secret(KeyUsage::Device, &secret).unwrap();
        let other = SigningKey::from_secret(KeyUsage::Identity, &SigningKey::generate_secret(KeyUsage::Identity).unwrap()).unwrap();
        let recovery = traceweave_crypto::recovery::RecoveryCode::generate().unwrap().signing_key().unwrap();
        // Until it is enrolled it has a log of its own, as a stranger would.
        let mut book = IdentityBook::genesis(&other, &recovery, 1).unwrap();
        book.enroll(&other, DeviceKeyRequest::new(id, &key).unwrap(), 2).unwrap();
        Self { key, id: id.to_string(), book, sequence: 0 }
    }

    pub fn enroll(owner: &Path) -> Self {
        let mut phone = Self::new("android-1");
        let request = owner.join("phone-request.test");
        std::fs::write(&request, serde_json::to_vec(&DeviceKeyRequest::new(&phone.id, &phone.key).unwrap()).unwrap()).unwrap();
        trust(owner, &request, &[]);
        phone.learn(owner);
        phone
    }

    /// Take over the identity log of a node.
    pub fn learn(&mut self, owner: &Path) {
        self.book = IdentityBook::from_canonical_bytes(&std::fs::read(identity_log(owner)).unwrap()).unwrap();
    }

    pub fn draft(&mut self, to: &Path, at: i64, state: &SubstrateState) -> Draft {
        let mut state = state.clone();
        self.sequence += 1;
        while (state.audit.len() as u64) < self.sequence {
            state.audit.append(b"phone");
        }
        self.sequence = state.audit.len() as u64;
        state.set_identity(self.book.clone());
        Draft {
            identity_id: *self.book.id().as_bytes(),
            sender_id: self.id.clone(),
            recipient: key_id_of(to),
            sequence: self.sequence,
            at,
            state: state.canonical_bytes().unwrap(),
        }
    }

    pub fn handoff(&mut self, to: &Path, at: i64, state: &SubstrateState) -> Vec<u8> {
        seal("handoff", &self.draft(to, at, state).sign(&self.key))
    }
}

/// A running `serve`.
pub struct Server {
    child: Child,
    pub port: u16,
}

impl Server {
    pub fn start(dir: &Path, args: &[&str]) -> Self {
        let port = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port();
        let port_text = port.to_string();
        let mut all = vec!["serve", "--dir", text(dir), "--port", &port_text];
        all.extend_from_slice(args);
        let child = command(&all).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        let mut server = Self { child, port };
        for _ in 0..200 {
            assert!(server.running(), "serve stopped");
            if server.listening() {
                return server;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        panic!("serve does not listen");
    }

    /// Whether the port is taken, found out without making a connection.
    fn listening(&self) -> bool {
        std::net::TcpListener::bind(("127.0.0.1", self.port)).is_err()
    }

    pub fn running(&mut self) -> bool {
        self.child.try_wait().unwrap().is_none()
    }

    /// Wait for a server that was started with `--once true`.
    pub fn finish(mut self) {
        assert!(self.child.wait().unwrap().success());
    }

    pub fn url(&self) -> String {
        format!("https://127.0.0.1:{}", self.port)
    }

    pub fn plain_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// Send raw bytes over plain HTTP and read everything that comes back.
    pub fn raw(&self, request: &str) -> (String, serde_json::Value) {
        use std::io::{Read, Write};
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        let mut response = Vec::new();
        stream.read_to_end(&mut response).unwrap();
        let response = String::from_utf8_lossy(&response).to_string();
        let (head, body) = response.split_once("\r\n\r\n").unwrap_or((&response, ""));
        (head.to_string(), serde_json::from_str(body).unwrap_or(serde_json::Value::Null))
    }

    pub fn get(&self, path: &str, token: &str) -> (String, serde_json::Value) {
        self.raw(&format!("GET {path} HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {token}\r\nConnection: close\r\n\r\n"))
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Flip one bit.
pub fn flipped(bytes: &[u8], at: usize) -> Vec<u8> {
    let mut bytes = bytes.to_vec();
    bytes[at] ^= 1;
    bytes
}
