// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! PC-1 acceptance: two headless nodes sign, exchange encrypted state, recover after restart and
//! reject records from a revoked device.

use std::path::{Path, PathBuf};
use std::process::Command;

struct Sandbox {
    root: PathBuf,
}

impl Sandbox {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "traceweave-node-{}-{}-{}",
            name,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        Self { root }
    }

    fn dir(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn node(args: &[&str]) -> (bool, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
        .args(args)
        .output()
        .expect("node binary runs");
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    (output.status.success(), format!("{stdout} {stderr}").trim().to_string())
}

fn node_with_env(args: &[&str], envs: &[(&str, &str)]) -> (bool, String) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_traceweave-node"));
    command.args(args);
    for (key, value) in envs {
        command.env(key, value);
    }
    let output = command.output().expect("node binary runs");
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    (output.status.success(), format!("{stdout} {stderr}").trim().to_string())
}

fn ok(args: &[&str]) -> String {
    let (success, output) = node(args);
    assert!(success, "command failed: {args:?}\n{output}");
    output
}

fn json(text: &str) -> serde_json::Value {
    serde_json::from_str(text).expect("node prints JSON")
}

fn init(dir: &Path, at: &str) -> serde_json::Value {
    json(&ok(&["init", "--dir", dir.to_str().unwrap(), "--at", at]))
}

fn init_with(dir: &Path, at: &str, extra: &[&str]) {
    let dir = dir.to_str().unwrap();
    let mut args = vec!["init", "--dir", dir, "--at", at];
    args.extend_from_slice(extra);
    ok(&args);
}

fn key(dir: &Path) -> serde_json::Value {
    json(&ok(&["key", "--dir", dir.to_str().unwrap()]))
}

fn share_identity(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    std::fs::copy(from.join("identity.key"), to.join("identity.key")).unwrap();
}

#[test]
fn two_nodes_exchange_encrypted_state_and_recover_after_restart() {
    let sandbox = Sandbox::new("exchange");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");

    let a = init(&a_dir, "1000");
    share_identity(&a_dir, &b_dir);
    let b = init(&b_dir, "2000");

    let a_key = key(&a_dir);
    let b_key = key(&b_dir);
    assert_eq!(
        a_key["identity_pubkey"], b_key["identity_pubkey"],
        "both nodes must share one personal identity"
    );
    assert_ne!(a["device_id"], b["device_id"]);

    ok(&[
        "trust", "--dir", a_dir.to_str().unwrap(),
        "--device-id", b_key["device_id"].as_str().unwrap(),
        "--device-pubkey", b_key["device_pubkey"].as_str().unwrap(),
        "--at", "3000",
    ]);
    ok(&[
        "trust", "--dir", b_dir.to_str().unwrap(),
        "--device-id", a_key["device_id"].as_str().unwrap(),
        "--device-pubkey", a_key["device_pubkey"].as_str().unwrap(),
        "--at", "3000",
    ]);

    ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--content", "holiday plan", "--at", "4000"]);
    ok(&[
        "add-task", "--dir", a_dir.to_str().unwrap(),
        "--goal", "book the train", "--capability", "calendar", "--scope", "write", "--at", "4001",
    ]);

    let envelope = sandbox.file("a.twpn");
    ok(&[
        "export", "--dir", a_dir.to_str().unwrap(),
        "--out", envelope.to_str().unwrap(), "--passphrase", "correct horse battery staple",
    ]);

    let imported = json(&ok(&[
        "import", "--dir", b_dir.to_str().unwrap(),
        "--in", envelope.to_str().unwrap(), "--passphrase", "correct horse battery staple",
        "--from-device", a_key["device_id"].as_str().unwrap(), "--signed-at", "4001",
    ]));
    assert_eq!(imported["memories_merged"], 1);
    assert_eq!(imported["tasks_added"], 1);

    let after = json(&ok(&["show", "--dir", b_dir.to_str().unwrap()]));
    assert_eq!(after["memories"], 1);
    assert_eq!(after["tasks"], 1);
    assert_eq!(after["grants"], 0);

    // Restart: every command is a new process, but run verify explicitly after a re-read.
    let verify = json(&ok(&["verify", "--dir", b_dir.to_str().unwrap()]));
    assert_eq!(verify["ok"], true);
}

#[test]
fn wrong_passphrase_and_tampered_envelope_are_rejected() {
    let sandbox = Sandbox::new("envelope");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    share_identity(&a_dir, &b_dir);
    init(&b_dir, "2000");
    let a_key = key(&a_dir);
    let b_key = key(&b_dir);
    ok(&[
        "trust", "--dir", a_dir.to_str().unwrap(),
        "--device-id", b_key["device_id"].as_str().unwrap(),
        "--device-pubkey", b_key["device_pubkey"].as_str().unwrap(), "--at", "3000",
    ]);
    ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--content", "secret", "--at", "4000"]);
    let envelope = sandbox.file("a.twpn");
    ok(&[
        "export", "--dir", a_dir.to_str().unwrap(),
        "--out", envelope.to_str().unwrap(), "--passphrase", "right",
    ]);

    let (success, output) = node(&[
        "import", "--dir", b_dir.to_str().unwrap(),
        "--in", envelope.to_str().unwrap(), "--passphrase", "wrong",
        "--from-device", a_key["device_id"].as_str().unwrap(), "--signed-at", "4000",
    ]);
    assert!(!success, "wrong passphrase must fail: {output}");

    let mut bytes = std::fs::read(&envelope).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    std::fs::write(&envelope, &bytes).unwrap();
    let (success, output) = node(&[
        "import", "--dir", b_dir.to_str().unwrap(),
        "--in", envelope.to_str().unwrap(), "--passphrase", "right",
        "--from-device", a_key["device_id"].as_str().unwrap(), "--signed-at", "4000",
    ]);
    assert!(!success, "tampered envelope must fail: {output}");
}

#[test]
fn revoked_device_cannot_be_imported_after_revocation_but_history_remains() {
    let sandbox = Sandbox::new("revocation");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    share_identity(&a_dir, &b_dir);
    init(&b_dir, "2000");
    let a_key = key(&a_dir);
    let b_key = key(&b_dir);
    ok(&[
        "trust", "--dir", a_dir.to_str().unwrap(),
        "--device-id", b_key["device_id"].as_str().unwrap(),
        "--device-pubkey", b_key["device_pubkey"].as_str().unwrap(), "--at", "3000",
    ]);
    ok(&[
        "trust", "--dir", b_dir.to_str().unwrap(),
        "--device-id", a_key["device_id"].as_str().unwrap(),
        "--device-pubkey", a_key["device_pubkey"].as_str().unwrap(), "--at", "3000",
    ]);

    ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--content", "before", "--at", "4000"]);
    let historical = sandbox.file("historical.twpn");
    ok(&[
        "export", "--dir", a_dir.to_str().unwrap(),
        "--out", historical.to_str().unwrap(), "--passphrase", "pw",
    ]);

    ok(&[
        "revoke", "--dir", b_dir.to_str().unwrap(),
        "--device-id", a_key["device_id"].as_str().unwrap(), "--reason", "lost phone", "--at", "5000",
    ]);

    // Records signed after revocation are refused.
    ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--content", "after", "--at", "6000"]);
    let later = sandbox.file("later.twpn");
    ok(&[
        "export", "--dir", a_dir.to_str().unwrap(),
        "--out", later.to_str().unwrap(), "--passphrase", "transport",
    ]);
    let (success, output) = node(&[
        "import", "--dir", b_dir.to_str().unwrap(),
        "--in", later.to_str().unwrap(), "--passphrase", "transport",
        "--from-device", a_key["device_id"].as_str().unwrap(), "--signed-at", "6000",
    ]);
    assert!(!success, "post-revocation import must fail: {output}");
    assert!(output.contains("untrusted"), "unexpected error: {output}");

    // A record signed before revocation is still historical data.
    let first = json(&ok(&["show", "--dir", b_dir.to_str().unwrap()]));
    assert_eq!(first["memories"], 0);
    ok(&[
        "import", "--dir", b_dir.to_str().unwrap(),
        "--in", historical.to_str().unwrap(), "--passphrase", "pw",
        "--from-device", a_key["device_id"].as_str().unwrap(), "--signed-at", "4000",
    ]);
    let after = json(&ok(&["show", "--dir", b_dir.to_str().unwrap()]));
    assert_eq!(after["memories"], 1);
}

// --- Android archive conversion (Proof H path) ---

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Build a `TAOS` archive exactly like `MemoryArchive.encrypt`: PBKDF2-HMAC-SHA256 600k +
/// AES-256-GCM with the 37-byte header as AAD.
fn make_archive(passphrase: &str, json: &str) -> Vec<u8> {
    use aes_gcm::aead::{Aead, KeyInit, Payload};
    use aes_gcm::{Aes256Gcm, Nonce};
    use sha2::Sha256;

    let salt = [7u8; 16];
    let nonce = [9u8; 12];
    let mut header = Vec::new();
    header.extend_from_slice(b"TAOS");
    header.push(3u8);
    header.extend_from_slice(&600_000u32.to_be_bytes());
    header.extend_from_slice(&salt);
    header.extend_from_slice(&nonce);

    let mut key = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<Sha256>(passphrase.as_bytes(), &salt, 600_000, &mut key);
    let cipher = Aes256Gcm::new_from_slice(&key).unwrap();
    let ciphertext = cipher
        .encrypt(
            Nonce::from_slice(&nonce),
            Payload { msg: json.as_bytes(), aad: &header },
        )
        .unwrap();
    let mut archive = header;
    archive.extend_from_slice(&ciphertext);
    archive
}

fn fake_device_spki_hex(seed: u8) -> String {
    use p256::pkcs8::EncodePublicKey;
    let signing = p256::ecdsa::SigningKey::from_slice(&[seed; 32]).unwrap();
    hex(signing.verifying_key().to_public_key_der().unwrap().as_bytes())
}

#[test]
fn android_archive_converts_and_merges_history_without_grants() {
    let sandbox = Sandbox::new("archive");
    let b_dir = sandbox.dir("b");
    init(&b_dir, "1000");
    ok(&[
        "trust", "--dir", b_dir.to_str().unwrap(),
        "--device-id", "android-1",
        "--device-pubkey", &fake_device_spki_hex(9),
        "--at", "2000",
    ]);

    let archive_json = r#"{
      "format": "com.inceptless.traceweave.memory",
      "schemaVersion": 6,
      "exportedAt": 4000,
      "memories": [
        {"id": "mem-1", "kind": "fact", "content": "from the phone"},
        {"id": "mem-old", "kind": "fact", "content": "should stay deleted"}
      ],
      "tasks": [
        {"id": "task-1", "title": "book the train", "status": "waiting_for_user"},
        {"id": "task-old", "title": "deleted task", "status": "completed"}
      ],
      "tombstones": [
        {"entityType": "memory", "entityId": "mem-old", "deletedAt": 3900},
        {"entityType": "task", "entityId": "task-old", "deletedAt": 3950}
      ],
      "audit": []
    }"#;
    let archive = sandbox.file("phone.taos");
    std::fs::write(&archive, make_archive("phone passphrase", archive_json)).unwrap();

    let plain = sandbox.file("phone-state.bin");
    let converted = json(&ok(&[
        "from-archive", "--archive", archive.to_str().unwrap(),
        "--passphrase", "phone passphrase", "--from-device", "android-1",
        "--out", plain.to_str().unwrap(),
    ]));
    assert_eq!(converted["memories"], 1, "only the live memory is counted");
    assert_eq!(converted["tombstones"], 1, "the tombstone is kept as history");

    let merged = json(&ok(&[
        "merge-state", "--dir", b_dir.to_str().unwrap(),
        "--in", plain.to_str().unwrap(), "--from-device", "android-1", "--signed-at", "4000",
    ]));
    // The live memory and the tombstone are both merged; only the live one is counted by show.
    assert_eq!(merged["memories_merged"], 2);
    assert_eq!(merged["tasks_added"], 1);
    assert_eq!(merged["grants_not_imported"], 0);

    let show = json(&ok(&["show", "--dir", b_dir.to_str().unwrap()]));
    assert_eq!(show["memories"], 1);
    assert_eq!(show["tombstones"], 1);
    assert_eq!(show["tasks"], 1);
    assert_eq!(show["grants"], 0);
    assert_eq!(json(&ok(&["verify", "--dir", b_dir.to_str().unwrap()]))["ok"], true);

    // Wrong archive passphrase must fail before anything is written.
    let (success, output) = node(&[
        "from-archive", "--archive", archive.to_str().unwrap(),
        "--passphrase", "wrong", "--from-device", "android-1",
        "--out", sandbox.file("wrong.bin").to_str().unwrap(),
    ]);
    assert!(!success, "wrong passphrase must fail: {output}");
}

#[test]
fn post_revocation_archive_is_refused_but_pre_revocation_history_is_accepted() {
    let sandbox = Sandbox::new("archive-revocation");
    let b_dir = sandbox.dir("b");
    init(&b_dir, "1000");
    ok(&[
        "trust", "--dir", b_dir.to_str().unwrap(),
        "--device-id", "android-1",
        "--device-pubkey", &fake_device_spki_hex(9),
        "--at", "2000",
    ]);
    let archive_json = r#"{
      "format": "com.inceptless.traceweave.memory",
      "schemaVersion": 6,
      "memories": [{"id": "mem-1", "kind": "fact", "content": "history"}],
      "tombstones": [],
      "tasks": [],
      "audit": []
    }"#;
    let archive = sandbox.file("phone.taos");
    std::fs::write(&archive, make_archive("pw", archive_json)).unwrap();
    let plain = sandbox.file("phone-state.bin");
    ok(&[
        "from-archive", "--archive", archive.to_str().unwrap(),
        "--passphrase", "pw", "--from-device", "android-1",
        "--out", plain.to_str().unwrap(),
    ]);

    ok(&[
        "revoke", "--dir", b_dir.to_str().unwrap(),
        "--device-id", "android-1", "--reason", "lost phone", "--at", "5000",
    ]);
    let (success, output) = node(&[
        "merge-state", "--dir", b_dir.to_str().unwrap(),
        "--in", plain.to_str().unwrap(), "--from-device", "android-1", "--signed-at", "6000",
    ]);
    assert!(!success, "post-revocation archive must be refused: {output}");
    assert!(output.contains("untrusted"), "unexpected error: {output}");

    ok(&[
        "merge-state", "--dir", b_dir.to_str().unwrap(),
        "--in", plain.to_str().unwrap(), "--from-device", "android-1", "--signed-at", "4000",
    ]);
    assert_eq!(json(&ok(&["show", "--dir", b_dir.to_str().unwrap()]))["memories"], 1);
}

// --- Signed handoff (Proof H v2) ---

fn fake_device_signing_key(seed: u8) -> p256::ecdsa::SigningKey {
    p256::ecdsa::SigningKey::from_slice(&[seed; 32]).unwrap()
}

fn fake_device_spki(seed: u8) -> Vec<u8> {
    use p256::pkcs8::EncodePublicKey;
    fake_device_signing_key(seed)
        .verifying_key()
        .to_public_key_der()
        .unwrap()
        .as_bytes()
        .to_vec()
}

fn make_signed_handoff(seed: u8, signed_at: i64, state: &[u8]) -> Vec<u8> {
    use p256::ecdsa::signature::Signer;
    let key = fake_device_signing_key(seed);
    let mut message = b"traceweave-portable-handoff-v1".to_vec();
    message.extend_from_slice(&signed_at.to_be_bytes());
    message.extend_from_slice(state);
    let signature: p256::ecdsa::Signature = key.sign(&message);
    let signature = signature.to_der().as_bytes().to_vec();
    let spki = fake_device_spki(seed);

    let mut envelope = Vec::new();
    envelope.extend_from_slice(b"TWPH1");
    envelope.extend_from_slice(&signed_at.to_be_bytes());
    envelope.extend_from_slice(&(spki.len() as u32).to_be_bytes());
    envelope.extend_from_slice(&spki);
    envelope.extend_from_slice(&(state.len() as u32).to_be_bytes());
    envelope.extend_from_slice(state);
    envelope.extend_from_slice(&(signature.len() as u32).to_be_bytes());
    envelope.extend_from_slice(&signature);
    envelope
}

fn portable_state_with_memory(id: &str, content: &str) -> Vec<u8> {
    use std::collections::BTreeMap;
    use traceweave_portable::{Clock, SubstrateState, Version};
    let mut state = SubstrateState::new();
    let mut clock = BTreeMap::new();
    clock.insert("android-phone".to_string(), 1u64);
    state
        .merge_memory(
            id,
            &[Version { clock: Clock(clock), value: Some(content.to_string()) }],
        )
        .unwrap();
    state.canonical_bytes().unwrap()
}

#[test]
fn signed_handoff_is_verified_against_the_enrolled_device_key() {
    let sandbox = Sandbox::new("signed-handoff");
    let node_dir = sandbox.dir("node");
    init(&node_dir, "1000");
    ok(&[
        "trust", "--dir", node_dir.to_str().unwrap(),
        "--device-id", "android-1", "--device-pubkey", &hex(&fake_device_spki(9)), "--at", "2000",
    ]);

    let state = portable_state_with_memory("mem-1", "signed from the phone");
    let handoff = sandbox.file("handoff.twph");
    std::fs::write(&handoff, make_signed_handoff(9, 4000, &state)).unwrap();
    let imported = json(&ok(&[
        "import-signed", "--dir", node_dir.to_str().unwrap(), "--in", handoff.to_str().unwrap(),
    ]));
    assert_eq!(imported["device_id"], "android-1");
    assert_eq!(imported["memories_merged"], 1);
    assert_eq!(json(&ok(&["show", "--dir", node_dir.to_str().unwrap()]))["memories"], 1);

    // A tampered signature must not import.
    let mut tampered = make_signed_handoff(9, 4000, &state);
    let last = tampered.len() - 1;
    tampered[last] ^= 1;
    let tampered_file = sandbox.file("tampered.twph");
    std::fs::write(&tampered_file, tampered).unwrap();
    let (success, output) = node(&[
        "import-signed", "--dir", node_dir.to_str().unwrap(), "--in", tampered_file.to_str().unwrap(),
    ]);
    assert!(!success, "tampered handoff must fail: {output}");
    assert!(output.contains("signature"), "unexpected error: {output}");

    // An unenrolled key is refused even with a valid signature.
    let stranger = sandbox.file("stranger.twph");
    std::fs::write(&stranger, make_signed_handoff(11, 4000, &state)).unwrap();
    let (success, output) = node(&[
        "import-signed", "--dir", node_dir.to_str().unwrap(), "--in", stranger.to_str().unwrap(),
    ]);
    assert!(!success, "unenrolled key must fail: {output}");
    assert!(output.contains("not enrolled"), "unexpected error: {output}");
}

#[test]
fn signed_handoff_respects_revocation_time() {
    let sandbox = Sandbox::new("signed-revocation");
    let node_dir = sandbox.dir("node");
    init(&node_dir, "1000");
    ok(&[
        "trust", "--dir", node_dir.to_str().unwrap(),
        "--device-id", "android-1", "--device-pubkey", &hex(&fake_device_spki(9)), "--at", "2000",
    ]);
    let state = portable_state_with_memory("mem-1", "history");
    ok(&[
        "revoke", "--dir", node_dir.to_str().unwrap(),
        "--device-id", "android-1", "--reason", "lost", "--at", "5000",
    ]);

    let after = sandbox.file("after.twph");
    std::fs::write(&after, make_signed_handoff(9, 6000, &state)).unwrap();
    let (success, output) = node(&[
        "import-signed", "--dir", node_dir.to_str().unwrap(), "--in", after.to_str().unwrap(),
    ]);
    assert!(!success, "post-revocation handoff must fail: {output}");
    assert!(output.contains("revoked"), "unexpected error: {output}");

    let before = sandbox.file("before.twph");
    std::fs::write(&before, make_signed_handoff(9, 4000, &state)).unwrap();
    ok(&[
        "import-signed", "--dir", node_dir.to_str().unwrap(), "--in", before.to_str().unwrap(),
    ]);
    assert_eq!(json(&ok(&["show", "--dir", node_dir.to_str().unwrap()]))["memories"], 1);
}

// --- PC-3: task continuity without replaying external effects ---

#[test]
fn task_continuity_resumes_on_another_node_without_replaying_effects() {
    let sandbox = Sandbox::new("pc3");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&[
        "add-task", "--dir", a_dir.to_str().unwrap(),
        "--task-id", "task-1", "--goal", "book the train",
        "--capability", "calendar", "--scope", "write", "--at", "2000",
    ]);

    // Without a grant the effect is denied before anything starts.
    let (success, output) = node(&[
        "begin-effect", "--dir", a_dir.to_str().unwrap(),
        "--task", "task-1", "--operation", "op-1",
        "--capability", "calendar", "--scope", "write", "--at", "3000",
    ]);
    assert!(!success, "effect must be denied without a grant: {output}");
    assert!(output.contains("denied"), "unexpected error: {output}");

    ok(&[
        "authorize", "--dir", a_dir.to_str().unwrap(),
        "--task", "task-1", "--capability", "calendar", "--scope", "write",
        "--ttl-ms", "600000", "--at", "3100",
    ]);
    ok(&[
        "begin-effect", "--dir", a_dir.to_str().unwrap(),
        "--task", "task-1", "--operation", "op-1",
        "--capability", "calendar", "--scope", "write", "--at", "3200",
    ]);
    // Crash-like outcome: the effect may have happened, but the result is unknown.
    ok(&[
        "finish-effect", "--dir", a_dir.to_str().unwrap(),
        "--task", "task-1", "--operation", "op-1", "--outcome", "unknown", "--at", "3300",
    ]);

    let a_key = key(&a_dir);
    ok(&[
        "trust", "--dir", b_dir.to_str().unwrap(),
        "--device-id", a_key["device_id"].as_str().unwrap(),
        "--device-pubkey", a_key["device_pubkey"].as_str().unwrap(), "--at", "3400",
    ]);
    let envelope = sandbox.file("a.twpn");
    ok(&[
        "export", "--dir", a_dir.to_str().unwrap(),
        "--out", envelope.to_str().unwrap(), "--passphrase", "pc3-pass",
    ]);
    let imported = json(&ok(&[
        "import", "--dir", b_dir.to_str().unwrap(),
        "--in", envelope.to_str().unwrap(), "--passphrase", "pc3-pass",
        "--from-device", a_key["device_id"].as_str().unwrap(), "--signed-at", "3300",
    ]));
    assert_eq!(imported["tasks_added"], 1);
    assert_eq!(imported["grants_not_imported"], 1);

    // The resumed task requires a fresh authorization; the old grant did not travel.
    let view = json(&ok(&["task", "--dir", b_dir.to_str().unwrap(), "--task", "task-1"]));
    assert_eq!(view["needs_authorization"], true);
    assert_eq!(view["effects_needing_reconciliation"][0], "op-1");

    let (success, output) = node(&[
        "begin-effect", "--dir", b_dir.to_str().unwrap(),
        "--task", "task-1", "--operation", "op-1",
        "--capability", "calendar", "--scope", "write", "--at", "3500",
    ]);
    assert!(!success, "no grant means no retry: {output}");
    assert!(output.contains("denied"), "unexpected error: {output}");

    ok(&[
        "authorize", "--dir", b_dir.to_str().unwrap(),
        "--task", "task-1", "--capability", "calendar", "--scope", "write",
        "--ttl-ms", "600000", "--at", "3600",
    ]);
    let (success, output) = node(&[
        "begin-effect", "--dir", b_dir.to_str().unwrap(),
        "--task", "task-1", "--operation", "op-1",
        "--capability", "calendar", "--scope", "write", "--at", "3700",
    ]);
    assert!(!success, "unknown outcome must be reconciled first: {output}");
    assert!(output.contains("NeedsReconciliation"), "unexpected error: {output}");

    ok(&[
        "reconcile-effect", "--dir", b_dir.to_str().unwrap(),
        "--task", "task-1", "--operation", "op-1", "--outcome", "succeeded", "--at", "3800",
    ]);
    let (success, output) = node(&[
        "begin-effect", "--dir", b_dir.to_str().unwrap(),
        "--task", "task-1", "--operation", "op-1",
        "--capability", "calendar", "--scope", "write", "--at", "3900",
    ]);
    assert!(!success, "a completed effect must never replay: {output}");
    assert!(output.contains("AlreadyPerformed"), "unexpected error: {output}");

    ok(&["complete-step", "--dir", b_dir.to_str().unwrap(), "--task", "task-1", "--index", "0", "--at", "4000"]);
    let view = json(&ok(&["task", "--dir", b_dir.to_str().unwrap(), "--task", "task-1"]));
    assert_eq!(view["open_steps"].as_array().unwrap().len(), 0);
    assert_eq!(view["effects_needing_reconciliation"].as_array().unwrap().len(), 0);
    assert_eq!(json(&ok(&["verify", "--dir", b_dir.to_str().unwrap()]))["ok"], true);
}

// --- PC-3 with a real capability: a file write must happen exactly once ---

#[test]
fn real_file_effect_is_written_once_and_never_replayed() {
    let sandbox = Sandbox::new("real-effect");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&[
        "add-task", "--dir", a_dir.to_str().unwrap(),
        "--task-id", "task-1", "--goal", "write the receipt",
        "--capability", "file.write", "--scope", "note.txt", "--at", "1200",
    ]);

    // No grant: the capability is denied before any file exists.
    let (success, output) = node(&[
        "effect-execute", "--dir", a_dir.to_str().unwrap(),
        "--task", "task-1", "--operation", "op-1",
        "--capability", "file.write", "--scope", "note.txt",
        "--content", "written exactly once", "--at", "1300",
    ]);
    assert!(!success, "effect must be denied without a grant: {output}");
    assert!(output.contains("denied"), "unexpected error: {output}");
    assert!(!a_dir.join("effects/note.txt").exists(), "denied effect must not write");

    ok(&[
        "authorize", "--dir", a_dir.to_str().unwrap(),
        "--task", "task-1", "--capability", "file.write", "--scope", "note.txt",
        "--ttl-ms", "600000", "--at", "1400",
    ]);
    // Real side effect happens, then a crash is simulated before the result is recorded.
    let (success, output) = node(&[
        "effect-execute", "--dir", a_dir.to_str().unwrap(),
        "--task", "task-1", "--operation", "op-1",
        "--capability", "file.write", "--scope", "note.txt",
        "--content", "written exactly once", "--crash-after-write", "true", "--at", "1500",
    ]);
    assert!(!success, "crash path must exit non-zero: {output}");
    assert!(output.contains("simulated crash"), "unexpected error: {output}");
    assert_eq!(
        std::fs::read_to_string(a_dir.join("effects/note.txt")).unwrap(),
        "written exactly once"
    );
    let view = json(&ok(&["task", "--dir", a_dir.to_str().unwrap(), "--task", "task-1"]));
    assert_eq!(view["effects_needing_reconciliation"][0], "op-1");

    // Move the checkpoint to B; the grant does not travel.
    let a_key = key(&a_dir);
    ok(&[
        "trust", "--dir", b_dir.to_str().unwrap(),
        "--device-id", a_key["device_id"].as_str().unwrap(),
        "--device-pubkey", a_key["device_pubkey"].as_str().unwrap(), "--at", "1600",
    ]);
    let envelope = sandbox.file("a.twpn");
    ok(&[
        "export", "--dir", a_dir.to_str().unwrap(),
        "--out", envelope.to_str().unwrap(), "--passphrase", "pc3-real",
    ]);
    ok(&[
        "import", "--dir", b_dir.to_str().unwrap(),
        "--in", envelope.to_str().unwrap(), "--passphrase", "pc3-real",
        "--from-device", a_key["device_id"].as_str().unwrap(), "--signed-at", "1500",
    ]);
    ok(&[
        "authorize", "--dir", b_dir.to_str().unwrap(),
        "--task", "task-1", "--capability", "file.write", "--scope", "note.txt",
        "--ttl-ms", "600000", "--at", "1700",
    ]);

    // Reconciliation is required before the effect may run again, and B's directory stays empty.
    let (success, output) = node(&[
        "effect-execute", "--dir", b_dir.to_str().unwrap(),
        "--task", "task-1", "--operation", "op-1",
        "--capability", "file.write", "--scope", "note.txt",
        "--content", "duplicate", "--at", "1800",
    ]);
    assert!(!success, "unknown outcome must block the retry: {output}");
    assert!(output.contains("NeedsReconciliation"), "unexpected error: {output}");
    assert!(!b_dir.join("effects/note.txt").exists(), "blocked retry must not write");

    ok(&[
        "reconcile-effect", "--dir", b_dir.to_str().unwrap(),
        "--task", "task-1", "--operation", "op-1", "--outcome", "succeeded", "--at", "1900",
    ]);
    let (success, output) = node(&[
        "effect-execute", "--dir", b_dir.to_str().unwrap(),
        "--task", "task-1", "--operation", "op-1",
        "--capability", "file.write", "--scope", "note.txt",
        "--content", "duplicate", "--at", "2000",
    ]);
    assert!(!success, "a succeeded effect must never replay: {output}");
    assert!(output.contains("AlreadyPerformed"), "unexpected error: {output}");
    assert!(!b_dir.join("effects/note.txt").exists(), "replay must not write");

    assert_eq!(json(&ok(&["verify", "--dir", b_dir.to_str().unwrap()]))["ok"], true);
}

// --- PC-3: swapping the execution engine keeps identity/history, authority is per engine ---

#[test]
fn engine_swap_preserves_task_identity_and_requires_its_own_grant() {
    let sandbox = Sandbox::new("engines");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    ok(&[
        "add-task", "--dir", dir.to_str().unwrap(),
        "--task-id", "task-native", "--goal", "hash the report",
        "--capability", "engine.run", "--scope", "native", "--at", "1100",
    ]);
    ok(&[
        "add-task", "--dir", dir.to_str().unwrap(),
        "--task-id", "task-openssl", "--goal", "hash the report",
        "--capability", "engine.run", "--scope", "openssl", "--at", "1200",
    ]);

    // No grant yet: the engine refuses to run.
    let (success, output) = node(&[
        "engine-run", "--dir", dir.to_str().unwrap(),
        "--task", "task-native", "--engine", "native", "--input", "same input", "--at", "1300",
    ]);
    assert!(!success, "engine must be denied without a grant: {output}");
    assert!(output.contains("denied"), "unexpected error: {output}");

    ok(&[
        "authorize", "--dir", dir.to_str().unwrap(),
        "--task", "task-native", "--capability", "engine.run", "--scope", "native",
        "--ttl-ms", "600000", "--at", "1400",
    ]);
    ok(&[
        "authorize", "--dir", dir.to_str().unwrap(),
        "--task", "task-openssl", "--capability", "engine.run", "--scope", "openssl",
        "--ttl-ms", "600000", "--at", "1500",
    ]);

    let native = json(&ok(&[
        "engine-run", "--dir", dir.to_str().unwrap(),
        "--task", "task-native", "--engine", "native", "--input", "same input", "--at", "1600",
    ]));
    let openssl = json(&ok(&[
        "engine-run", "--dir", dir.to_str().unwrap(),
        "--task", "task-openssl", "--engine", "openssl", "--input", "same input", "--at", "1700",
    ]));
    assert_eq!(native["goal"], openssl["goal"], "the task identity must not depend on the engine");
    assert_eq!(native["digest"], openssl["digest"], "both engines must produce the same result");
    assert_ne!(native["task_id"], openssl["task_id"]);

    // Authority is per engine: a native grant cannot run openssl on the same task.
    let (success, output) = node(&[
        "engine-run", "--dir", dir.to_str().unwrap(),
        "--task", "task-native", "--engine", "openssl", "--input", "same input", "--at", "1800",
    ]);
    assert!(!success, "engine swap must not reuse another engine's grant: {output}");
    assert!(output.contains("denied"), "unexpected error: {output}");

    // Evidence is recorded on the task and the work is complete.
    let view = json(&ok(&["task", "--dir", dir.to_str().unwrap(), "--task", "task-native"]));
    assert_eq!(view["open_steps"].as_array().unwrap().len(), 0);
    let evidence = &view["task_id"];
    assert_eq!(evidence, "task-native");
    assert_eq!(json(&ok(&["verify", "--dir", dir.to_str().unwrap()]))["ok"], true);
}

// --- PC-1: macOS Keychain backend keeps key material out of the state directory ---

struct KeychainCleanup {
    service: String,
}

impl Drop for KeychainCleanup {
    fn drop(&mut self) {
        for account in ["traceweave-identity", "traceweave-device"] {
            let _ = Command::new("security")
                .args(["delete-generic-password", "-a", account, "-s", &self.service])
                .output();
        }
    }
}

#[test]
fn keychain_backend_keeps_keys_out_of_the_state_directory() {
    if !cfg!(target_os = "macos") {
        return; // the security CLI is macOS-only; Linux CI skips this test
    }
    let sandbox = Sandbox::new("keychain");
    let dir = sandbox.dir("node");
    let service = format!(
        "traceweave-node-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    );
    let _cleanup = KeychainCleanup { service: service.clone() };

    let created = json(&ok(&[
        "init", "--dir", dir.to_str().unwrap(), "--at", "1000", "--keychain-service", &service,
    ]));
    assert!(created["device_id"].as_str().unwrap().starts_with("node-"));
    assert!(!dir.join("identity.key").exists(), "identity seed must not be a file");
    assert!(!dir.join("device.key").exists(), "device seed must not be a file");
    assert!(dir.join(".keychain").exists(), "the marker records which keychain service is used");

    // Every command is a new process, so this also proves the key can be reloaded from Keychain.
    ok(&["add-memory", "--dir", dir.to_str().unwrap(), "--content", "from keychain", "--at", "2000"]);
    let show = json(&ok(&["show", "--dir", dir.to_str().unwrap()]));
    assert_eq!(show["memories"], 1);
    assert_eq!(json(&ok(&["verify", "--dir", dir.to_str().unwrap()]))["ok"], true);

    // The device identity is stable across restarts.
    let first = json(&ok(&["key", "--dir", dir.to_str().unwrap()]));
    let second = json(&ok(&["key", "--dir", dir.to_str().unwrap()]));
    assert_eq!(first["device_pubkey"], second["device_pubkey"]);
}

// --- PC-2: non-exportable Keychain keys behind a key agent (macOS) ---

struct KeyAgentCleanup {
    helper: std::path::PathBuf,
    tags: Vec<String>,
}

impl Drop for KeyAgentCleanup {
    fn drop(&mut self) {
        for tag in &self.tags {
            let _ = Command::new(&self.helper).args(["delete", tag]).output();
        }
    }
}

fn build_key_agent() -> std::path::PathBuf {
    let helper = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/debug/traceweave-key-agent");
    if !helper.exists() {
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("macos/key_agent.c");
        let status = Command::new("clang")
            .args(["-framework", "Security", "-framework", "CoreFoundation"])
            .arg(&source)
            .arg("-o")
            .arg(&helper)
            .status()
            .expect("clang must be available on macOS");
        assert!(status.success(), "could not build the key agent");
    }
    helper
}

#[test]
fn key_agent_keeps_private_keys_non_exportable() {
    if !cfg!(target_os = "macos") {
        return; // key_agent.c uses Security.framework
    }
    let helper = build_key_agent();
    let sandbox = Sandbox::new("key-agent");
    let dir = sandbox.dir("node");
    let base = format!(
        "traceweave-node-agent-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    );
    let _cleanup = KeyAgentCleanup {
        helper: helper.clone(),
        tags: vec![format!("{base}-identity"), format!("{base}-device")],
    };

    let created = json(&ok(&[
        "init", "--dir", dir.to_str().unwrap(), "--at", "1000", "--key-agent-tag", &base,
    ]));
    assert!(created["device_id"].as_str().unwrap().starts_with("node-"));
    assert!(!dir.join("identity.key").exists(), "no identity seed file");
    assert!(!dir.join("device.key").exists(), "no device seed file");
    assert!(!dir.join(".keychain").exists(), "the key agent backend is not the seed backend");
    assert!(dir.join(".key-agent").exists(), "the marker records the key agent tag");

    // init enrolled the device with an identity-agent signature; revoke signs and verifies too.
    ok(&["add-memory", "--dir", dir.to_str().unwrap(), "--content", "agent-backed", "--at", "2000"]);
    let key = json(&ok(&["key", "--dir", dir.to_str().unwrap()]));
    let device_id = key["device_id"].as_str().unwrap().to_string();
    ok(&[
        "revoke", "--dir", dir.to_str().unwrap(), "--device-id", &device_id,
        "--reason", "test", "--at", "3000",
    ]);
    let show = json(&ok(&["show", "--dir", dir.to_str().unwrap()]));
    assert_eq!(show["memories"], 1);
    assert_eq!(json(&ok(&["verify", "--dir", dir.to_str().unwrap()]))["ok"], true);

    // The public key is stable across processes, and no private key material is on disk.
    let first = json(&ok(&["key", "--dir", dir.to_str().unwrap()]));
    let second = json(&ok(&["key", "--dir", dir.to_str().unwrap()]));
    assert_eq!(first["identity_pubkey"], second["identity_pubkey"]);
}

// --- PC-2: recovery secret rebuilds identity on a new device and revokes the lost ones ---

#[test]
fn recovery_secret_rebuilds_identity_and_revokes_lost_devices() {
    let sandbox = Sandbox::new("recovery");
    let old = sandbox.dir("old");
    let new = sandbox.dir("new");
    let stranger = sandbox.dir("stranger");
    let secret = "correct horse battery staple recovery";
    init_with(&old, "1000", &["--recovery-secret", secret]);
    init_with(&new, "1100", &["--recovery-secret", secret]);
    init_with(&stranger, "1200", &["--recovery-secret", "a different recovery secret"]);

    let old_key = json(&ok(&["key", "--dir", old.to_str().unwrap()]));
    let new_key = json(&ok(&["key", "--dir", new.to_str().unwrap()]));
    let stranger_key = json(&ok(&["key", "--dir", stranger.to_str().unwrap()]));
    assert_eq!(old_key["identity_fingerprint"], new_key["identity_fingerprint"]);
    assert_ne!(old_key["identity_fingerprint"], stranger_key["identity_fingerprint"]);
    assert_ne!(old_key["device_id"], new_key["device_id"]);

    ok(&["add-memory", "--dir", old.to_str().unwrap(), "--content", "survives recovery", "--at", "2000"]);
    ok(&[
        "add-task", "--dir", old.to_str().unwrap(), "--task-id", "task-1",
        "--goal", "finish after recovery", "--capability", "file.write", "--scope", "note.txt", "--at", "2100",
    ]);
    ok(&[
        "trust", "--dir", old.to_str().unwrap(), "--device-id", "phone",
        "--device-pubkey", &fake_device_spki_hex(9), "--at", "2200",
    ]);
    let backup = sandbox.file("backup.twpn");
    ok(&[
        "export", "--dir", old.to_str().unwrap(), "--out", backup.to_str().unwrap(),
        "--passphrase", "backup-pass",
    ]);

    let recovered = json(&ok(&[
        "recover", "--dir", new.to_str().unwrap(), "--in", backup.to_str().unwrap(),
        "--passphrase", "backup-pass", "--revoke-others", "true", "--at", "3000",
    ]));
    assert_eq!(recovered["memories"], 1);
    assert_eq!(recovered["tasks"], 1);
    assert_eq!(recovered["devices_revoked"], 2, "old node and phone must be revoked");
    assert_eq!(recovered["grants"], 0);

    let show = json(&ok(&["show", "--dir", new.to_str().unwrap()]));
    assert_eq!(show["memories"], 1);
    assert_eq!(show["tasks"], 1);
    assert_eq!(show["grants"], 0);
    let view = json(&ok(&["task", "--dir", new.to_str().unwrap(), "--task", "task-1"]));
    assert_eq!(view["needs_authorization"], true);
    assert_eq!(json(&ok(&["verify", "--dir", new.to_str().unwrap()]))["ok"], true);

    // The identity book now has the new device active and both old devices revoked.
    use traceweave_portable::SubstrateState;
    let state = SubstrateState::from_bytes(&std::fs::read(new.join("state.bin")).unwrap()).unwrap();
    let book = state.identity.expect("recovered identity book");
    let new_device = new_key["device_id"].as_str().unwrap();
    assert!(book.devices[new_device].revoked_at.is_none());
    assert!(book.devices[old_key["device_id"].as_str().unwrap()].revoked_at.is_some());
    assert!(book.devices["phone"].revoked_at.is_some());

    // A different recovery secret cannot adopt this backup.
    let (success, output) = node(&[
        "recover", "--dir", stranger.to_str().unwrap(), "--in", backup.to_str().unwrap(),
        "--passphrase", "backup-pass", "--at", "3100",
    ]);
    assert!(!success, "wrong recovery secret must fail: {output}");
    assert!(output.contains("does not match"), "unexpected error: {output}");

    // Wrong backup passphrase fails before adoption.
    let (success, output) = node(&[
        "recover", "--dir", new.to_str().unwrap(), "--in", backup.to_str().unwrap(),
        "--passphrase", "wrong", "--at", "3200",
    ]);
    assert!(!success, "wrong backup passphrase must fail: {output}");
}

// --- PC-2: Agent Sessions are short-lived and never migrate ---

#[test]
fn agent_sessions_are_short_lived_and_are_not_migrated() {
    let sandbox = Sandbox::new("sessions");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&[
        "add-task", "--dir", a_dir.to_str().unwrap(), "--task-id", "task-1",
        "--goal", "session work", "--capability", "file.write", "--scope", "note.txt", "--at", "1200",
    ]);
    let session = json(&ok(&[
        "session-create", "--dir", a_dir.to_str().unwrap(), "--agent", "claude-run",
        "--capability", "file.write", "--scope", "note.txt", "--ttl-ms", "5000", "--at", "2000",
    ]));
    let session_id = session["id"].as_str().unwrap().to_string();
    let agent_id = session["agent_id"].as_str().unwrap().to_string();
    assert!(agent_id.starts_with("session-"));

    // A session cannot grant a scope it was not created for.
    let (success, output) = node(&[
        "authorize", "--dir", a_dir.to_str().unwrap(), "--session", &session_id,
        "--task", "task-1", "--capability", "file.write", "--scope", "other.txt", "--at", "2100",
    ]);
    assert!(!success, "session scope must be enforced: {output}");
    assert!(output.contains("does not grant"), "unexpected error: {output}");

    ok(&[
        "authorize", "--dir", a_dir.to_str().unwrap(), "--session", &session_id,
        "--task", "task-1", "--capability", "file.write", "--scope", "note.txt",
        "--ttl-ms", "999999", "--at", "2100",
    ]);
    // The grant is capped by the session lifetime, not the requested TTL.
    ok(&[
        "effect-execute", "--dir", a_dir.to_str().unwrap(), "--agent", &agent_id,
        "--task", "task-1", "--operation", "op-1", "--capability", "file.write",
        "--scope", "note.txt", "--content", "session write", "--at", "2200",
    ]);
    let listed = json(&ok(&["session-list", "--dir", a_dir.to_str().unwrap(), "--at", "2300"]));
    assert_eq!(listed["sessions"][0]["active"], true);

    // Revoking the session revokes its grants.
    let revoked = json(&ok(&[
        "session-revoke", "--dir", a_dir.to_str().unwrap(), "--session", &session_id, "--at", "2500",
    ]));
    assert_eq!(revoked["revoked_grants"], 1);
    let (success, output) = node(&[
        "effect-execute", "--dir", a_dir.to_str().unwrap(), "--agent", &agent_id,
        "--task", "task-1", "--operation", "op-2", "--capability", "file.write",
        "--scope", "note.txt", "--content", "must not happen", "--at", "2600",
    ]);
    assert!(!success, "revoked session must not act: {output}");
    assert!(output.contains("denied"), "unexpected error: {output}");

    // An expired session cannot authorize new work.
    let short = json(&ok(&[
        "session-create", "--dir", a_dir.to_str().unwrap(), "--agent", "short",
        "--capability", "file.write", "--scope", "note.txt", "--ttl-ms", "1000", "--at", "3000",
    ]));
    let short_id = short["id"].as_str().unwrap().to_string();
    let (success, output) = node(&[
        "authorize", "--dir", a_dir.to_str().unwrap(), "--session", &short_id,
        "--task", "task-1", "--capability", "file.write", "--scope", "note.txt", "--at", "4500",
    ]);
    assert!(!success, "expired session must not authorize: {output}");
    assert!(output.contains("expired"), "unexpected error: {output}");

    // Sessions are node-local: an exported state does not carry them.
    let a_key = key(&a_dir);
    ok(&[
        "trust", "--dir", b_dir.to_str().unwrap(),
        "--device-id", a_key["device_id"].as_str().unwrap(),
        "--device-pubkey", a_key["device_pubkey"].as_str().unwrap(), "--at", "2700",
    ]);
    let envelope = sandbox.file("a.twpn");
    ok(&[
        "export", "--dir", a_dir.to_str().unwrap(), "--out", envelope.to_str().unwrap(),
        "--passphrase", "sessions",
    ]);
    ok(&[
        "import", "--dir", b_dir.to_str().unwrap(), "--in", envelope.to_str().unwrap(),
        "--passphrase", "sessions", "--from-device", a_key["device_id"].as_str().unwrap(),
        "--signed-at", "2600",
    ]);
    let b_sessions = json(&ok(&["session-list", "--dir", b_dir.to_str().unwrap(), "--at", "2800"]));
    assert_eq!(b_sessions["sessions"].as_array().unwrap().len(), 0, "sessions must not migrate");
}

// --- PC-1: Linux Secret Service backend (exercised through a stub on macOS) ---

fn secret_tool_stub(sandbox: &Sandbox) -> (std::path::PathBuf, std::path::PathBuf) {
    let store = sandbox.dir("secret-store");
    std::fs::create_dir_all(&store).unwrap();
    let stub = sandbox.file("secret-tool");
    let script = format!(
        "#!/bin/bash\nset -e\nstore=\"{}\"\ncmd=\"$1\"; shift\nif [ \"$cmd\" = store ]; then\n  service=\"\"; account=\"\"\n  while [ $# -gt 0 ]; do\n    case \"$1\" in --label) shift 2;; service) service=\"$2\"; shift 2;; account) account=\"$2\"; shift 2;; *) shift;; esac\n  done\n  secret=\"$(cat)\"\n  printf '%s' \"$secret\" > \"$store/$service.$account\"\nelif [ \"$cmd\" = lookup ]; then\n  service=\"$2\"; account=\"$4\"\n  cat \"$store/$service.$account\"\nfi\n",
        store.display()
    );
    std::fs::write(&stub, script).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
    (stub, store)
}

#[test]
fn secret_service_backend_keeps_keys_out_of_the_state_directory() {
    let sandbox = Sandbox::new("secret-service");
    let dir = sandbox.dir("node");
    let (stub, store) = secret_tool_stub(&sandbox);
    let stub = stub.to_str().unwrap().to_string();
    let store_env = store.to_str().unwrap().to_string();
    let envs: Vec<(&str, &str)> = vec![("TRACEWEAVE_SECRET_TOOL", &stub), ("STORE_DIR", &store_env)];
    let service = "traceweave-node-secret-test";

    let (success, output) = node_with_env(
        &["init", "--dir", dir.to_str().unwrap(), "--at", "1000", "--secret-service", service],
        &envs,
    );
    assert!(success, "init failed: {output}");
    assert!(!dir.join("identity.key").exists(), "no identity seed file");
    assert!(!dir.join("device.key").exists(), "no device seed file");
    assert!(!dir.join(".keychain").exists());
    assert!(dir.join(".secret-service").exists(), "marker records the service");

    let (success, output) = node_with_env(
        &["add-memory", "--dir", dir.to_str().unwrap(), "--content", "secret service", "--at", "2000"],
        &envs,
    );
    assert!(success, "add-memory failed: {output}");
    let (success, output) = node_with_env(&["show", "--dir", dir.to_str().unwrap()], &envs);
    assert!(success, "show failed: {output}");
    assert_eq!(json(&output)["memories"], 1);
    let (success, output) = node_with_env(&["verify", "--dir", dir.to_str().unwrap()], &envs);
    assert!(success, "verify failed: {output}");
    assert_eq!(json(&output)["ok"], true);

    // Both seeds went through the Secret Service tool.
    assert!(store.join(format!("{service}.traceweave-identity")).exists());
    assert!(store.join(format!("{service}.traceweave-device")).exists());
}

// --- PC-1: real Secret Service round-trip when secret-tool is installed (Linux CI/container) ---

#[test]
fn real_secret_service_roundtrip_when_available() {
    // Skip where secret-tool is not installed (e.g. the macOS dev host); the stub test covers the
    // CLI contract there.
    if std::env::var("TRACEWEAVE_SECRET_TOOL").is_ok() {
        return;
    }
    if Command::new("secret-tool").arg("lookup").arg("service").arg("traceweave-probe").output().is_err() {
        return;
    }
    let sandbox = Sandbox::new("secret-real");
    let dir = sandbox.dir("node");
    let service = format!("traceweave-real-{}", std::process::id());
    let _cleanup = SecretServiceCleanup { service: service.clone() };

    let created = json(&ok(&[
        "init", "--dir", dir.to_str().unwrap(), "--at", "1000", "--secret-service", &service,
    ]));
    assert!(created["device_id"].as_str().unwrap().starts_with("node-"));
    assert!(!dir.join("identity.key").exists());
    assert!(dir.join(".secret-service").exists());
    ok(&["add-memory", "--dir", dir.to_str().unwrap(), "--content", "real service", "--at", "2000"]);
    assert_eq!(json(&ok(&["show", "--dir", dir.to_str().unwrap()]))["memories"], 1);
    assert_eq!(json(&ok(&["verify", "--dir", dir.to_str().unwrap()]))["ok"], true);
}

struct SecretServiceCleanup {
    service: String,
}

impl Drop for SecretServiceCleanup {
    fn drop(&mut self) {
        for account in ["traceweave-identity", "traceweave-device"] {
            let _ = Command::new("secret-tool")
                .args(["clear", "service", &self.service, "account", account])
                .output();
        }
    }
}

// --- Proof H v5: encrypted, device-signed handoff ---

fn make_sealed_handoff(seed: u8, passphrase: &str, signed_at: i64, state: &[u8]) -> Vec<u8> {
    use aes_gcm::aead::{Aead, KeyInit, Payload};
    use aes_gcm::{Aes256Gcm, Nonce};
    use p256::ecdsa::signature::Signer;
    use sha2::Sha256;

    let key_signing = fake_device_signing_key(seed);
    let mut message = b"traceweave-portable-handoff-v1".to_vec();
    message.extend_from_slice(&signed_at.to_be_bytes());
    message.extend_from_slice(state);
    let signature: p256::ecdsa::Signature = key_signing.sign(&message);
    let signature = signature.to_der().as_bytes().to_vec();
    let spki = fake_device_spki(seed);

    let salt = [3u8; 16];
    let nonce = [5u8; 12];
    let mut header = Vec::new();
    header.extend_from_slice(b"TWPH2");
    header.extend_from_slice(&signed_at.to_be_bytes());
    header.extend_from_slice(&(spki.len() as u32).to_be_bytes());
    header.extend_from_slice(&spki);
    header.extend_from_slice(&(signature.len() as u32).to_be_bytes());
    header.extend_from_slice(&signature);
    header.extend_from_slice(&16u16.to_be_bytes());
    header.extend_from_slice(&salt);
    header.extend_from_slice(&12u16.to_be_bytes());
    header.extend_from_slice(&nonce);

    let mut key = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<Sha256>(passphrase.as_bytes(), &salt, 600_000, &mut key);
    let cipher = Aes256Gcm::new_from_slice(&key).unwrap();
    let ciphertext = cipher
        .encrypt(Nonce::from_slice(&nonce), Payload { msg: state, aad: &header })
        .unwrap();
    let mut envelope = header;
    envelope.extend_from_slice(&(ciphertext.len() as u32).to_be_bytes());
    envelope.extend_from_slice(&ciphertext);
    envelope
}

#[test]
fn sealed_handoff_is_encrypted_and_verified() {
    let sandbox = Sandbox::new("sealed");
    let node_dir = sandbox.dir("node");
    init(&node_dir, "1000");
    ok(&[
        "trust", "--dir", node_dir.to_str().unwrap(),
        "--device-id", "android-1", "--device-pubkey", &hex(&fake_device_spki(9)), "--at", "2000",
    ]);
    let state = portable_state_with_memory("mem-1", "sealed from the phone");
    let sealed = sandbox.file("sealed.twph");
    std::fs::write(&sealed, make_sealed_handoff(9, "sealed-pass", 4000, &state)).unwrap();
    let imported = json(&ok(&[
        "import-sealed", "--dir", node_dir.to_str().unwrap(), "--in", sealed.to_str().unwrap(),
        "--passphrase", "sealed-pass",
    ]));
    assert_eq!(imported["device_id"], "android-1");
    assert_eq!(imported["memories_merged"], 1);

    // Wrong passphrase fails at decryption.
    let (success, output) = node(&[
        "import-sealed", "--dir", node_dir.to_str().unwrap(), "--in", sealed.to_str().unwrap(),
        "--passphrase", "wrong",
    ]);
    assert!(!success, "wrong passphrase must fail: {output}");
    assert!(output.contains("wrong passphrase"), "unexpected error: {output}");

    // A flipped ciphertext byte fails authentication.
    let mut tampered = make_sealed_handoff(9, "sealed-pass", 4000, &state);
    let last = tampered.len() - 1;
    tampered[last] ^= 1;
    let tampered_file = sandbox.file("sealed-tampered.twph");
    std::fs::write(&tampered_file, tampered).unwrap();
    let (success, output) = node(&[
        "import-sealed", "--dir", node_dir.to_str().unwrap(), "--in", tampered_file.to_str().unwrap(),
        "--passphrase", "sealed-pass",
    ]);
    assert!(!success, "tampered ciphertext must fail: {output}");

    // A signature over the plaintext cannot be forged even with the right passphrase.
    let mut unsigned = make_sealed_handoff(9, "sealed-pass", 4000, &state);
    let sig_offset = 5 + 8 + 4 + 91 + 4;
    unsigned[sig_offset] ^= 1;
    let unsigned_file = sandbox.file("sealed-unsigned.twph");
    std::fs::write(&unsigned_file, unsigned).unwrap();
    let (success, output) = node(&[
        "import-sealed", "--dir", node_dir.to_str().unwrap(), "--in", unsigned_file.to_str().unwrap(),
        "--passphrase", "sealed-pass",
    ]);
    // The header (including the signature) is the AES-GCM AAD, so tampering is caught by
    // authenticated decryption before the ECDSA check ever runs.
    assert!(!success, "tampered signature must fail: {output}");
    assert!(output.contains("signature") || output.contains("corrupted"), "unexpected error: {output}");
}

#[test]
fn sealed_handoff_carries_resumable_task_steps() {
    let sandbox = Sandbox::new("sealed-task");
    let node_dir = sandbox.dir("node");
    init(&node_dir, "1000");
    ok(&[
        "trust", "--dir", node_dir.to_str().unwrap(),
        "--device-id", "android-1", "--device-pubkey", &hex(&fake_device_spki(9)), "--at", "2000",
    ]);
    // Exactly the shape the Track B exporter emits for a real task with one plan step.
    let state = br#"{"version":2,"memories":{},"tasks":{"task-1":{"task_id":"task-1","goal":"finish the file task","status":"waiting_for_user","steps":[{"index":0,"capability":"system.document.write_verified","scope":"user_selected_document","status":"awaiting_approval","evidence":["draft ready"]}],"effects":{},"updated_at":42,"needs_authorization":true}},"grants":[],"audit":{"entries":[]}}"#;
    let sealed = sandbox.file("sealed-task.twph");
    std::fs::write(&sealed, make_sealed_handoff(9, "task-pass", 4000, state)).unwrap();
    let imported = json(&ok(&[
        "import-sealed", "--dir", node_dir.to_str().unwrap(), "--in", sealed.to_str().unwrap(),
        "--passphrase", "task-pass",
    ]));
    assert_eq!(imported["tasks_added"], 1);
    let view = json(&ok(&["task", "--dir", node_dir.to_str().unwrap(), "--task", "task-1"]));
    assert_eq!(view["task_id"], "task-1");
    assert_eq!(view["open_steps"][0], 0);
    assert_eq!(view["needs_authorization"], true);
    assert_eq!(view["status"], "waiting_for_user");
    assert_eq!(json(&ok(&["verify", "--dir", node_dir.to_str().unwrap()]))["ok"], true);
}

// --- PC-3 end-to-end: task steps + a real file effect across nodes ---

#[test]
fn task_with_real_effect_resumes_across_nodes_without_replay() {
    let sandbox = Sandbox::new("pc3-e2e");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&[
        "add-task", "--dir", a_dir.to_str().unwrap(), "--task-id", "task-1",
        "--goal", "write the report", "--steps", "file.write:report.md,file.write:summary.md",
        "--at", "1200",
    ]);
    ok(&[
        "authorize", "--dir", a_dir.to_str().unwrap(), "--task", "task-1",
        "--capability", "file.write", "--scope", "report.md", "--ttl-ms", "600000", "--at", "1300",
    ]);
    // Step 0 writes a real file and then "crashes" before recording the outcome.
    let (success, output) = node(&[
        "effect-execute", "--dir", a_dir.to_str().unwrap(), "--task", "task-1",
        "--operation", "write-report", "--capability", "file.write", "--scope", "report.md",
        "--content", "one real write", "--crash-after-write", "true", "--at", "1400",
    ]);
    assert!(!success, "crash path must fail: {output}");
    assert_eq!(std::fs::read_to_string(a_dir.join("effects/report.md")).unwrap(), "one real write");

    // Move the task to B: the grant and the effect outcome are not inherited.
    let a_key = key(&a_dir);
    ok(&[
        "trust", "--dir", b_dir.to_str().unwrap(),
        "--device-id", a_key["device_id"].as_str().unwrap(),
        "--device-pubkey", a_key["device_pubkey"].as_str().unwrap(), "--at", "1500",
    ]);
    let envelope = sandbox.file("a.twpn");
    ok(&[
        "export", "--dir", a_dir.to_str().unwrap(), "--out", envelope.to_str().unwrap(),
        "--passphrase", "pc3-e2e",
    ]);
    ok(&[
        "import", "--dir", b_dir.to_str().unwrap(), "--in", envelope.to_str().unwrap(),
        "--passphrase", "pc3-e2e", "--from-device", a_key["device_id"].as_str().unwrap(),
        "--signed-at", "1400",
    ]);
    let view = json(&ok(&["task", "--dir", b_dir.to_str().unwrap(), "--task", "task-1"]));
    assert_eq!(view["open_steps"][0], 0);
    assert_eq!(view["open_steps"][1], 1);
    assert_eq!(view["effects_needing_reconciliation"][0], "write-report");

    // Fresh authorization, reconciliation, then no replay of the finished effect.
    ok(&[
        "authorize", "--dir", b_dir.to_str().unwrap(), "--task", "task-1",
        "--capability", "file.write", "--scope", "report.md", "--ttl-ms", "600000", "--at", "1600",
    ]);
    let (success, output) = node(&[
        "effect-execute", "--dir", b_dir.to_str().unwrap(), "--task", "task-1",
        "--operation", "write-report", "--capability", "file.write", "--scope", "report.md",
        "--content", "duplicate", "--at", "1700",
    ]);
    assert!(!success, "unknown outcome must block: {output}");
    assert!(!b_dir.join("effects/report.md").exists());
    ok(&[
        "reconcile-effect", "--dir", b_dir.to_str().unwrap(), "--task", "task-1",
        "--operation", "write-report", "--outcome", "succeeded", "--at", "1800",
    ]);
    let (success, output) = node(&[
        "effect-execute", "--dir", b_dir.to_str().unwrap(), "--task", "task-1",
        "--operation", "write-report", "--capability", "file.write", "--scope", "report.md",
        "--content", "duplicate", "--at", "1900",
    ]);
    assert!(!success, "succeeded effect must not replay: {output}");
    assert!(!b_dir.join("effects/report.md").exists());

    // Finish step 0 and run a second, new effect as a successful write.
    ok(&["complete-step", "--dir", b_dir.to_str().unwrap(), "--task", "task-1", "--index", "0", "--at", "2000"]);
    ok(&[
        "authorize", "--dir", b_dir.to_str().unwrap(), "--task", "task-1",
        "--capability", "file.write", "--scope", "summary.md", "--ttl-ms", "600000", "--at", "2050",
    ]);
    ok(&[
        "effect-execute", "--dir", b_dir.to_str().unwrap(), "--task", "task-1",
        "--operation", "write-summary", "--capability", "file.write", "--scope", "summary.md",
        "--content", "summary", "--at", "2100",
    ]);
    ok(&["complete-step", "--dir", b_dir.to_str().unwrap(), "--task", "task-1", "--index", "1", "--at", "2200"]); // complete step 1
    let view = json(&ok(&["task", "--dir", b_dir.to_str().unwrap(), "--task", "task-1"]));
    assert_eq!(view["open_steps"].as_array().unwrap().len(), 0);
    assert_eq!(view["effects_needing_reconciliation"].as_array().unwrap().len(), 0);
    assert_eq!(json(&ok(&["verify", "--dir", b_dir.to_str().unwrap()]))["ok"], true);
}

// --- PC-3: a loopback HTTP side effect also happens exactly once across a resume ---

#[test]
fn http_effect_is_sent_once_across_nodes() {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let authority = listener.local_addr().unwrap().to_string();
    let requests = Arc::new(AtomicUsize::new(0));
    let counter = requests.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut buffer = [0u8; 4096];
            let _ = stream.read(&mut buffer);
            counter.fetch_add(1, Ordering::SeqCst);
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok");
        }
    });

    let sandbox = Sandbox::new("http-effect");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&[
        "add-task", "--dir", a_dir.to_str().unwrap(), "--task-id", "task-1",
        "--goal", "notify the fixture", "--steps", &format!("http.post:{authority}"), "--at", "1200",
    ]);
    ok(&[
        "authorize", "--dir", a_dir.to_str().unwrap(), "--task", "task-1",
        "--capability", "http.post", "--scope", &authority, "--ttl-ms", "600000", "--at", "1300",
    ]);
    let (success, output) = node(&[
        "http-effect", "--dir", a_dir.to_str().unwrap(), "--task", "task-1",
        "--operation", "notify", "--url", &format!("http://{authority}/inbox"),
        "--body", "hello once", "--crash-after-send", "true", "--at", "1400",
    ]);
    assert!(!success, "crash path must fail: {output}");
    assert_eq!(requests.load(Ordering::SeqCst), 1, "one request must have reached the fixture");

    let a_key = key(&a_dir);
    ok(&[
        "trust", "--dir", b_dir.to_str().unwrap(),
        "--device-id", a_key["device_id"].as_str().unwrap(),
        "--device-pubkey", a_key["device_pubkey"].as_str().unwrap(), "--at", "1500",
    ]);
    let envelope = sandbox.file("a.twpn");
    ok(&[
        "export", "--dir", a_dir.to_str().unwrap(), "--out", envelope.to_str().unwrap(),
        "--passphrase", "http-effect",
    ]);
    ok(&[
        "import", "--dir", b_dir.to_str().unwrap(), "--in", envelope.to_str().unwrap(),
        "--passphrase", "http-effect", "--from-device", a_key["device_id"].as_str().unwrap(),
        "--signed-at", "1400",
    ]);
    let view = json(&ok(&["task", "--dir", b_dir.to_str().unwrap(), "--task", "task-1"]));
    assert_eq!(view["effects_needing_reconciliation"][0], "notify");

    ok(&[
        "authorize", "--dir", b_dir.to_str().unwrap(), "--task", "task-1",
        "--capability", "http.post", "--scope", &authority, "--ttl-ms", "600000", "--at", "1600",
    ]);
    let (success, output) = node(&[
        "http-effect", "--dir", b_dir.to_str().unwrap(), "--task", "task-1",
        "--operation", "notify", "--url", &format!("http://{authority}/inbox"),
        "--body", "duplicate", "--at", "1700",
    ]);
    assert!(!success, "unknown outcome must block: {output}");
    assert_eq!(requests.load(Ordering::SeqCst), 1, "blocked retry must not reach the fixture");
    ok(&[
        "reconcile-effect", "--dir", b_dir.to_str().unwrap(), "--task", "task-1",
        "--operation", "notify", "--outcome", "succeeded", "--at", "1800",
    ]);
    let (success, output) = node(&[
        "http-effect", "--dir", b_dir.to_str().unwrap(), "--task", "task-1",
        "--operation", "notify", "--url", &format!("http://{authority}/inbox"),
        "--body", "duplicate", "--at", "1900",
    ]);
    assert!(!success, "succeeded effect must not replay: {output}");
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert_eq!(requests.load(Ordering::SeqCst), 1, "the fixture must have seen exactly one request");
    ok(&["complete-step", "--dir", b_dir.to_str().unwrap(), "--task", "task-1", "--index", "0", "--at", "2000"]);
    assert_eq!(json(&ok(&["verify", "--dir", b_dir.to_str().unwrap()]))["ok"], true);
}

// --- Capability replaceability: a missing adapter is refused, never bypassed ---

#[test]
fn unsupported_capability_is_refused_before_any_effect() {
    let sandbox = Sandbox::new("capability");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    let caps = json(&ok(&["capabilities", "--dir", dir.to_str().unwrap()]));
    let ids: Vec<&str> = caps["capabilities"].as_array().unwrap().iter()
        .map(|entry| entry["id"].as_str().unwrap()).collect();
    assert!(ids.contains(&"file.write"));
    assert!(!ids.contains(&"calendar.write"), "generic calendar.write has no adapter");
    assert_eq!(caps["refused_examples"][0], "mail.send");

    ok(&[
        "add-task", "--dir", dir.to_str().unwrap(), "--task-id", "task-1",
        "--goal", "add a calendar event", "--steps", "calendar.write:user_calendar", "--at", "1100",
    ]);
    ok(&[
        "authorize", "--dir", dir.to_str().unwrap(), "--task", "task-1",
        "--capability", "calendar.write", "--scope", "user_calendar",
        "--ttl-ms", "600000", "--at", "1200",
    ]);
    let (success, output) = node(&[
        "effect-execute", "--dir", dir.to_str().unwrap(), "--task", "task-1",
        "--operation", "calendar-write", "--capability", "calendar.write",
        "--scope", "user_calendar", "--content", "never", "--at", "1300",
    ]);
    assert!(!success, "unsupported capability must fail: {output}");
    assert!(output.contains("unsupported capability"), "unexpected error: {output}");
    let view = json(&ok(&["task", "--dir", dir.to_str().unwrap(), "--task", "task-1"]));
    assert!(view["effects_needing_reconciliation"].as_array().unwrap().is_empty());
    assert!(!dir.join("effects").exists(), "a refused capability must not touch the effects dir");
    assert_eq!(json(&ok(&["verify", "--dir", dir.to_str().unwrap()]))["ok"], true);
}

// --- macOS clipboard capability: a real OS side effect outside the filesystem ---

fn clipboard_write(text: &str) {
    use std::io::Write;
    let mut child = Command::new("pbcopy").stdin(std::process::Stdio::piped()).spawn().unwrap();
    child.stdin.as_mut().unwrap().write_all(text.as_bytes()).unwrap();
    child.wait().unwrap();
}

fn clipboard_read() -> String {
    let output = Command::new("pbpaste").output().unwrap();
    String::from_utf8_lossy(&output.stdout).to_string()
}

#[test]
fn clipboard_effect_is_written_once_across_nodes() {
    if Command::new("pbcopy").arg("--help").output().is_err() {
        return; // macOS-only; Linux CI skips
    }
    let sandbox = Sandbox::new("clipboard");
    let original = clipboard_read();
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&[
        "add-task", "--dir", a_dir.to_str().unwrap(), "--task-id", "task-1",
        "--goal", "copy the receipt", "--steps", "clipboard.write:clipboard", "--at", "1200",
    ]);
    ok(&[
        "authorize", "--dir", a_dir.to_str().unwrap(), "--task", "task-1",
        "--capability", "clipboard.write", "--scope", "clipboard", "--ttl-ms", "600000", "--at", "1300",
    ]);
    clipboard_write("sentinel-before");
    let (success, output) = node(&[
        "clipboard-effect", "--dir", a_dir.to_str().unwrap(), "--task", "task-1",
        "--operation", "copy", "--text", "one clipboard write", "--crash-after-send", "true", "--at", "1400",
    ]);
    assert!(!success, "crash path must fail: {output}");
    assert_eq!(clipboard_read(), "one clipboard write");

    let a_key = key(&a_dir);
    ok(&[
        "trust", "--dir", b_dir.to_str().unwrap(),
        "--device-id", a_key["device_id"].as_str().unwrap(),
        "--device-pubkey", a_key["device_pubkey"].as_str().unwrap(), "--at", "1500",
    ]);
    let envelope = sandbox.file("a.twpn");
    ok(&[
        "export", "--dir", a_dir.to_str().unwrap(), "--out", envelope.to_str().unwrap(),
        "--passphrase", "clipboard",
    ]);
    ok(&[
        "import", "--dir", b_dir.to_str().unwrap(), "--in", envelope.to_str().unwrap(),
        "--passphrase", "clipboard", "--from-device", a_key["device_id"].as_str().unwrap(),
        "--signed-at", "1400",
    ]);
    ok(&[
        "authorize", "--dir", b_dir.to_str().unwrap(), "--task", "task-1",
        "--capability", "clipboard.write", "--scope", "clipboard", "--ttl-ms", "600000", "--at", "1600",
    ]);
    clipboard_write("sentinel-during-retry");
    let (success, output) = node(&[
        "clipboard-effect", "--dir", b_dir.to_str().unwrap(), "--task", "task-1",
        "--operation", "copy", "--text", "duplicate", "--at", "1700",
    ]);
    assert!(!success, "unknown outcome must block: {output}");
    assert_eq!(clipboard_read(), "sentinel-during-retry", "blocked retry must not write");
    ok(&[
        "reconcile-effect", "--dir", b_dir.to_str().unwrap(), "--task", "task-1",
        "--operation", "copy", "--outcome", "succeeded", "--at", "1800",
    ]);
    let (success, output) = node(&[
        "clipboard-effect", "--dir", b_dir.to_str().unwrap(), "--task", "task-1",
        "--operation", "copy", "--text", "duplicate", "--at", "1900",
    ]);
    assert!(!success, "succeeded effect must not replay: {output}");
    assert_eq!(clipboard_read(), "sentinel-during-retry", "replay must not write");
    ok(&["complete-step", "--dir", b_dir.to_str().unwrap(), "--task", "task-1", "--index", "0", "--at", "2000"]);
    assert_eq!(json(&ok(&["verify", "--dir", b_dir.to_str().unwrap()]))["ok"], true);
    clipboard_write(&original);
}

// --- macOS Reminders capability: an application-level side effect ---

const REMINDER_COUNT: &str = "on run argv\n  tell application \"Reminders\"\n    count (reminders whose name = item 1 of argv)\n  end tell\nend run";
const REMINDER_DELETE: &str = "on run argv\n  tell application \"Reminders\"\n    delete (reminders whose name = item 1 of argv)\n  end tell\nend run";

fn reminder_count(name: &str) -> i64 {
    let output = Command::new("osascript").args(["-e", REMINDER_COUNT, name]).output().unwrap();
    String::from_utf8_lossy(&output.stdout).trim().parse().unwrap_or(-1)
}

fn reminder_delete(name: &str) {
    let _ = Command::new("osascript").args(["-e", REMINDER_DELETE, name]).output();
}

#[test]
fn reminder_effect_is_created_once_across_nodes() {
    if Command::new("osascript")
        .args(["-e", "tell application \"Reminders\" to count lists"])
        .output()
        .map(|output| !output.status.success())
        .unwrap_or(true)
    {
        return; // macOS with Reminders access only
    }
    let name = format!(
        "traceweave pc3 {} {}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    );
    let sandbox = Sandbox::new("reminders");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&[
        "add-task", "--dir", a_dir.to_str().unwrap(), "--task-id", "task-1",
        "--goal", "create a reminder", "--steps", "reminders.create:reminders", "--at", "1200",
    ]);
    ok(&[
        "authorize", "--dir", a_dir.to_str().unwrap(), "--task", "task-1",
        "--capability", "reminders.create", "--scope", "reminders", "--ttl-ms", "600000", "--at", "1300",
    ]);
    let (success, output) = node(&[
        "reminder-effect", "--dir", a_dir.to_str().unwrap(), "--task", "task-1",
        "--operation", "create-reminder", "--name", &name, "--crash-after-send", "true", "--at", "1400",
    ]);
    assert!(!success, "crash path must fail: {output}");
    assert_eq!(reminder_count(&name), 1, "exactly one reminder after A");

    let a_key = key(&a_dir);
    ok(&[
        "trust", "--dir", b_dir.to_str().unwrap(),
        "--device-id", a_key["device_id"].as_str().unwrap(),
        "--device-pubkey", a_key["device_pubkey"].as_str().unwrap(), "--at", "1500",
    ]);
    let envelope = sandbox.file("a.twpn");
    ok(&[
        "export", "--dir", a_dir.to_str().unwrap(), "--out", envelope.to_str().unwrap(),
        "--passphrase", "reminders",
    ]);
    ok(&[
        "import", "--dir", b_dir.to_str().unwrap(), "--in", envelope.to_str().unwrap(),
        "--passphrase", "reminders", "--from-device", a_key["device_id"].as_str().unwrap(),
        "--signed-at", "1400",
    ]);
    ok(&[
        "authorize", "--dir", b_dir.to_str().unwrap(), "--task", "task-1",
        "--capability", "reminders.create", "--scope", "reminders", "--ttl-ms", "600000", "--at", "1600",
    ]);
    let (success, output) = node(&[
        "reminder-effect", "--dir", b_dir.to_str().unwrap(), "--task", "task-1",
        "--operation", "create-reminder", "--name", &name, "--at", "1700",
    ]);
    assert!(!success, "unknown outcome must block: {output}");
    assert_eq!(reminder_count(&name), 1, "blocked retry must not create a second reminder");
    ok(&[
        "reconcile-effect", "--dir", b_dir.to_str().unwrap(), "--task", "task-1",
        "--operation", "create-reminder", "--outcome", "succeeded", "--at", "1800",
    ]);
    let (success, output) = node(&[
        "reminder-effect", "--dir", b_dir.to_str().unwrap(), "--task", "task-1",
        "--operation", "create-reminder", "--name", &name, "--at", "1900",
    ]);
    assert!(!success, "succeeded effect must not replay: {output}");
    assert_eq!(reminder_count(&name), 1, "replay must not create a second reminder");
    ok(&["complete-step", "--dir", b_dir.to_str().unwrap(), "--task", "task-1", "--index", "0", "--at", "2000"]);
    assert_eq!(json(&ok(&["verify", "--dir", b_dir.to_str().unwrap()]))["ok"], true);
    reminder_delete(&name);
}

// --- macOS Calendar capability: an application-level side effect ---

const CALENDAR_COUNT: &str = "on run argv\n  tell application \"Calendar\"\n    tell calendar 1\n      count (every event whose summary = item 1 of argv)\n    end tell\n  end tell\nend run";
const CALENDAR_DELETE: &str = "on run argv\n  tell application \"Calendar\"\n    tell calendar 1\n      delete (every event whose summary = item 1 of argv)\n    end tell\n  end tell\nend run";

fn calendar_count(name: &str) -> i64 {
    let output = Command::new("osascript").args(["-e", CALENDAR_COUNT, name]).output().unwrap();
    String::from_utf8_lossy(&output.stdout).trim().parse().unwrap_or(-1)
}

fn calendar_delete(name: &str) {
    let _ = Command::new("osascript").args(["-e", CALENDAR_DELETE, name]).output();
}

#[test]
fn calendar_effect_is_created_once_across_nodes() {
    if Command::new("osascript")
        .args(["-e", "tell application \"Calendar\" to count calendars"])
        .output()
        .map(|output| !output.status.success())
        .unwrap_or(true)
    {
        return; // macOS with Calendar access only
    }
    let name = format!(
        "traceweave calendar {} {}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    );
    let sandbox = Sandbox::new("calendar");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&[
        "add-task", "--dir", a_dir.to_str().unwrap(), "--task-id", "task-1",
        "--goal", "create an event", "--steps", "calendar.create:calendar", "--at", "1200",
    ]);
    ok(&[
        "authorize", "--dir", a_dir.to_str().unwrap(), "--task", "task-1",
        "--capability", "calendar.create", "--scope", "calendar", "--ttl-ms", "600000", "--at", "1300",
    ]);
    let (success, output) = node(&[
        "calendar-effect", "--dir", a_dir.to_str().unwrap(), "--task", "task-1",
        "--operation", "create-event", "--name", &name, "--crash-after-send", "true", "--at", "1400",
    ]);
    assert!(!success, "crash path must fail: {output}");
    assert_eq!(calendar_count(&name), 1, "exactly one event after A");

    let a_key = key(&a_dir);
    ok(&[
        "trust", "--dir", b_dir.to_str().unwrap(),
        "--device-id", a_key["device_id"].as_str().unwrap(),
        "--device-pubkey", a_key["device_pubkey"].as_str().unwrap(), "--at", "1500",
    ]);
    let envelope = sandbox.file("a.twpn");
    ok(&[
        "export", "--dir", a_dir.to_str().unwrap(), "--out", envelope.to_str().unwrap(),
        "--passphrase", "calendar",
    ]);
    ok(&[
        "import", "--dir", b_dir.to_str().unwrap(), "--in", envelope.to_str().unwrap(),
        "--passphrase", "calendar", "--from-device", a_key["device_id"].as_str().unwrap(),
        "--signed-at", "1400",
    ]);
    ok(&[
        "authorize", "--dir", b_dir.to_str().unwrap(), "--task", "task-1",
        "--capability", "calendar.create", "--scope", "calendar", "--ttl-ms", "600000", "--at", "1600",
    ]);
    let (success, output) = node(&[
        "calendar-effect", "--dir", b_dir.to_str().unwrap(), "--task", "task-1",
        "--operation", "create-event", "--name", &name, "--at", "1700",
    ]);
    assert!(!success, "unknown outcome must block: {output}");
    assert_eq!(calendar_count(&name), 1, "blocked retry must not create a second event");
    ok(&[
        "reconcile-effect", "--dir", b_dir.to_str().unwrap(), "--task", "task-1",
        "--operation", "create-event", "--outcome", "succeeded", "--at", "1800",
    ]);
    let (success, output) = node(&[
        "calendar-effect", "--dir", b_dir.to_str().unwrap(), "--task", "task-1",
        "--operation", "create-event", "--name", &name, "--at", "1900",
    ]);
    assert!(!success, "succeeded effect must not replay: {output}");
    assert_eq!(calendar_count(&name), 1, "replay must not create a second event");
    ok(&["complete-step", "--dir", b_dir.to_str().unwrap(), "--task", "task-1", "--index", "0", "--at", "2000"]);
    assert_eq!(json(&ok(&["verify", "--dir", b_dir.to_str().unwrap()]))["ok"], true);
    calendar_delete(&name);
}

// --- Real local model: Ollama engine, model swap keeps task identity and per-model authority ---

#[test]
fn ollama_engine_swaps_models_without_changing_task_identity() {
    use std::net::TcpStream;
    if TcpStream::connect("127.0.0.1:11434").is_err() {
        return; // Ollama not running; CI without it skips
    }
    let sandbox = Sandbox::new("ollama");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    for (task, model) in [("task-small", "qwen2.5:1.5b"), ("task-large", "qwen2.5:3b")] {
        ok(&[
            "add-task", "--dir", dir.to_str().unwrap(), "--task-id", task,
            "--goal", "greet the user", "--capability", "engine.run",
            "--scope", &format!("ollama:{model}"), "--at", "1100",
        ]);
        ok(&[
            "authorize", "--dir", dir.to_str().unwrap(), "--task", task,
            "--capability", "engine.run", "--scope", &format!("ollama:{model}"),
            "--ttl-ms", "600000", "--at", "1200",
        ]);
    }
    let small = json(&ok(&[
        "engine-run", "--dir", dir.to_str().unwrap(), "--task", "task-small",
        "--engine", "ollama", "--model", "qwen2.5:1.5b", "--input", "Say hello in one word.", "--at", "1300",
    ]));
    let large = json(&ok(&[
        "engine-run", "--dir", dir.to_str().unwrap(), "--task", "task-large",
        "--engine", "ollama", "--model", "qwen2.5:3b", "--input", "Say hello in one word.", "--at", "1400",
    ]));
    assert_eq!(small["goal"], "greet the user");
    assert_eq!(large["goal"], "greet the user");
    assert!(small["evidence"][0].as_str().unwrap().contains("qwen2.5:1.5b"));
    assert!(large["evidence"][0].as_str().unwrap().contains("qwen2.5:3b"));

    // Model authority is per model: the 1.5b grant cannot run 3b on the same task.
    let (success, output) = node(&[
        "engine-run", "--dir", dir.to_str().unwrap(), "--task", "task-small",
        "--engine", "ollama", "--model", "qwen2.5:3b", "--input", "hi", "--at", "1500",
    ]);
    assert!(!success, "model swap must not reuse another model's grant: {output}");
    assert!(output.contains("denied"), "unexpected error: {output}");
    assert_eq!(json(&ok(&["verify", "--dir", dir.to_str().unwrap()]))["ok"], true);
}

// --- Real models propose plans; swapping the model keeps task identity ---

#[test]
fn ollama_plan_keeps_task_identity_across_models() {
    use std::net::TcpStream;
    if TcpStream::connect("127.0.0.1:11434").is_err() {
        return;
    }
    let sandbox = Sandbox::new("ollama-plan");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    for (task, model) in [("plan-small", "qwen2.5:1.5b"), ("plan-large", "qwen2.5:3b")] {
        ok(&[
            "add-task", "--dir", dir.to_str().unwrap(), "--task-id", task,
            "--goal", "plan a note workflow", "--capability", "engine.plan",
            "--scope", &format!("ollama:{model}"), "--at", "1100",
        ]);
        ok(&[
            "authorize", "--dir", dir.to_str().unwrap(), "--task", task,
            "--capability", "engine.plan", "--scope", &format!("ollama:{model}"),
            "--ttl-ms", "600000", "--at", "1200",
        ]);
    }
    let small = json(&ok(&[
        "plan-task", "--dir", dir.to_str().unwrap(), "--task", "plan-small",
        "--goal", "plan a note workflow", "--model", "qwen2.5:1.5b", "--at", "1300",
    ]));
    let large = json(&ok(&[
        "plan-task", "--dir", dir.to_str().unwrap(), "--task", "plan-large",
        "--goal", "plan a note workflow", "--model", "qwen2.5:3b", "--at", "1400",
    ]));
    assert_eq!(small["goal"], "plan a note workflow");
    assert_eq!(large["goal"], "plan a note workflow");
    assert!(!small["steps"].as_array().unwrap().is_empty());
    assert!(!large["steps"].as_array().unwrap().is_empty());
    assert_eq!(small["status"], "waiting_for_user");
    assert_eq!(small["needs_authorization"], true);
    assert_ne!(small["plan_sha256"], large["plan_sha256"]);

    // Plan authority is per model too.
    let (success, output) = node(&[
        "plan-task", "--dir", dir.to_str().unwrap(), "--task", "plan-small",
        "--goal", "plan a note workflow", "--model", "qwen2.5:3b", "--at", "1500",
    ]);
    assert!(!success, "model swap must not reuse another model's plan grant: {output}");
    assert!(output.contains("denied"), "unexpected error: {output}");
    assert_eq!(json(&ok(&["verify", "--dir", dir.to_str().unwrap()]))["ok"], true);
}

// --- Versioned envelopes: Argon2id (TWPN2) alongside PBKDF2 (TWPN1) ---

#[test]
fn argon2_envelope_roundtrips_and_rejects_tampering() {
    let sandbox = Sandbox::new("argon2");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--content", "argon2 memory", "--at", "1200"]);
    let a_key = key(&a_dir);
    ok(&[
        "trust", "--dir", b_dir.to_str().unwrap(),
        "--device-id", a_key["device_id"].as_str().unwrap(),
        "--device-pubkey", a_key["device_pubkey"].as_str().unwrap(), "--at", "1300",
    ]);
    let envelope = sandbox.file("a-argon2.twpn");
    let exported = json(&ok(&[
        "export", "--dir", a_dir.to_str().unwrap(), "--out", envelope.to_str().unwrap(),
        "--passphrase", "argon2-pass", "--kdf", "argon2",
    ]));
    assert_eq!(exported["kdf"], "argon2");
    let bytes = std::fs::read(&envelope).unwrap();
    assert_eq!(&bytes[..5], b"TWPN2");

    ok(&[
        "import", "--dir", b_dir.to_str().unwrap(), "--in", envelope.to_str().unwrap(),
        "--passphrase", "argon2-pass", "--from-device", a_key["device_id"].as_str().unwrap(),
        "--signed-at", "1200",
    ]);
    assert_eq!(json(&ok(&["show", "--dir", b_dir.to_str().unwrap()]))["memories"], 1);

    let (success, output) = node(&[
        "import", "--dir", b_dir.to_str().unwrap(), "--in", envelope.to_str().unwrap(),
        "--passphrase", "wrong", "--from-device", a_key["device_id"].as_str().unwrap(),
        "--signed-at", "1200",
    ]);
    assert!(!success, "wrong passphrase must fail: {output}");

    let mut tampered = bytes.clone();
    let last = tampered.len() - 1;
    tampered[last] ^= 1;
    let tampered_file = sandbox.file("tampered.twpn");
    std::fs::write(&tampered_file, tampered).unwrap();
    let (success, output) = node(&[
        "import", "--dir", b_dir.to_str().unwrap(), "--in", tampered_file.to_str().unwrap(),
        "--passphrase", "argon2-pass", "--from-device", a_key["device_id"].as_str().unwrap(),
        "--signed-at", "1200",
    ]);
    assert!(!success, "tampered envelope must fail: {output}");
}

// --- Executing the file.write steps of a plan, reporting the rest as skipped ---

#[test]
fn run_plan_executes_file_steps_and_reports_skips() {
    let sandbox = Sandbox::new("run-plan");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    ok(&[
        "add-task", "--dir", dir.to_str().unwrap(), "--task-id", "task-1",
        "--goal", "write two notes", "--steps",
        "file.write:report.md,clipboard.write:clipboard,file.write:summary.md", "--at", "1100",
    ]);
    for scope in ["report.md", "summary.md"] {
        ok(&[
            "authorize", "--dir", dir.to_str().unwrap(), "--task", "task-1",
            "--capability", "file.write", "--scope", scope, "--ttl-ms", "600000", "--at", "1200",
        ]);
    }
    let result = json(&ok(&[
        "run-plan", "--dir", dir.to_str().unwrap(), "--task", "task-1",
        "--content", "plan output", "--at", "1300",
    ]));
    assert_eq!(result["executed"].as_array().unwrap().len(), 2);
    assert_eq!(result["skipped"].as_array().unwrap().len(), 1);
    assert_eq!(result["skipped"][0]["capability"], "clipboard.write");
    assert_eq!(std::fs::read_to_string(dir.join("effects/report.md")).unwrap(), "plan output");
    assert_eq!(std::fs::read_to_string(dir.join("effects/summary.md")).unwrap(), "plan output");
    let view = json(&ok(&["task", "--dir", dir.to_str().unwrap(), "--task", "task-1"]));
    assert_eq!(view["open_steps"][0], 1);
    assert_eq!(json(&ok(&["verify", "--dir", dir.to_str().unwrap()]))["ok"], true);
}

// --- Per-step payloads for plan execution ---

#[test]
fn run_plan_uses_per_step_payloads() {
    let sandbox = Sandbox::new("run-plan-payload");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    ok(&[
        "add-task", "--dir", dir.to_str().unwrap(), "--task-id", "task-1",
        "--goal", "write two different notes", "--steps", "file.write:first.md,file.write:second.md",
        "--at", "1100",
    ]);
    for scope in ["first.md", "second.md"] {
        ok(&[
            "authorize", "--dir", dir.to_str().unwrap(), "--task", "task-1",
            "--capability", "file.write", "--scope", scope, "--ttl-ms", "600000", "--at", "1200",
        ]);
    }
    let result = json(&ok(&[
        "run-plan", "--dir", dir.to_str().unwrap(), "--task", "task-1",
        "--content-0", "first payload", "--content-1", "second payload", "--at", "1300",
    ]));
    assert_eq!(result["executed"].as_array().unwrap().len(), 2);
    assert_eq!(std::fs::read_to_string(dir.join("effects/first.md")).unwrap(), "first payload");
    assert_eq!(std::fs::read_to_string(dir.join("effects/second.md")).unwrap(), "second payload");
    assert_eq!(json(&ok(&["task", "--dir", dir.to_str().unwrap(), "--task", "task-1"]))["status"], "completed");
}

// --- Step payloads persist in the checkpoint (state format v3) ---

#[test]
fn step_payload_travels_with_the_checkpoint() {
    let sandbox = Sandbox::new("payload-migration");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&[
        "add-task", "--dir", a_dir.to_str().unwrap(), "--task-id", "task-1",
        "--goal", "write the report", "--steps", "file.write:report.md", "--at", "1200",
    ]);
    ok(&[
        "set-payload", "--dir", a_dir.to_str().unwrap(), "--task", "task-1",
        "--index", "0", "--text", "payload from A", "--at", "1250",
    ]);
    let a_key = key(&a_dir);
    ok(&[
        "trust", "--dir", b_dir.to_str().unwrap(),
        "--device-id", a_key["device_id"].as_str().unwrap(),
        "--device-pubkey", a_key["device_pubkey"].as_str().unwrap(), "--at", "1300",
    ]);
    let envelope = sandbox.file("a.twpn");
    ok(&[
        "export", "--dir", a_dir.to_str().unwrap(), "--out", envelope.to_str().unwrap(),
        "--passphrase", "payload", "--kdf", "argon2",
    ]);
    ok(&[
        "import", "--dir", b_dir.to_str().unwrap(), "--in", envelope.to_str().unwrap(),
        "--passphrase", "payload", "--from-device", a_key["device_id"].as_str().unwrap(),
        "--signed-at", "1200",
    ]);
    ok(&[
        "authorize", "--dir", b_dir.to_str().unwrap(), "--task", "task-1",
        "--capability", "file.write", "--scope", "report.md", "--ttl-ms", "600000", "--at", "1400",
    ]);
    // No --content: the checkpoint's stored payload is used.
    ok(&["run-plan", "--dir", b_dir.to_str().unwrap(), "--task", "task-1", "--at", "1500"]);
    assert_eq!(std::fs::read_to_string(b_dir.join("effects/report.md")).unwrap(), "payload from A");
    let view = json(&ok(&["task", "--dir", b_dir.to_str().unwrap(), "--task", "task-1"]));
    assert_eq!(view["status"], "completed");
    assert_eq!(std::fs::read_to_string(b_dir.join("state.bin")).unwrap().contains("payload from A"), true);
}

// --- External adapters: new capabilities without recompiling the node ---

#[test]
fn external_adapter_runs_through_run_plan() {
    let sandbox = Sandbox::new("adapter");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    std::fs::write(
        dir.join("adapters.json"),
        r#"[{"id":"custom.echo","command":"/bin/echo","args":["custom:{{content}}"],"scopes":"text"}]"#,
    )
    .unwrap();
    let caps = json(&ok(&["capabilities", "--dir", dir.to_str().unwrap()]));
    let ids: Vec<&str> = caps["capabilities"].as_array().unwrap().iter()
        .map(|entry| entry["id"].as_str().unwrap()).collect();
    assert!(ids.contains(&"custom.echo"));

    ok(&[
        "add-task", "--dir", dir.to_str().unwrap(), "--task-id", "task-1",
        "--goal", "echo through an adapter", "--steps", "custom.echo:text", "--at", "1100",
    ]);
    ok(&[
        "authorize", "--dir", dir.to_str().unwrap(), "--task", "task-1",
        "--capability", "custom.echo", "--scope", "text", "--ttl-ms", "600000", "--at", "1200",
    ]);
    let result = json(&ok(&[
        "run-plan", "--dir", dir.to_str().unwrap(), "--task", "task-1",
        "--content", "hello adapter", "--at", "1300",
    ]));
    assert_eq!(result["executed"].as_array().unwrap().len(), 1);
    assert_eq!(result["executed"][0]["capability"], "custom.echo");
    let state = std::fs::read_to_string(dir.join("state.bin")).unwrap();
    assert!(state.contains("custom:hello adapter"), "adapter stdout must be recorded as evidence");
    assert_eq!(json(&ok(&["task", "--dir", dir.to_str().unwrap(), "--task", "task-1"]))["status"], "completed");
    assert_eq!(json(&ok(&["verify", "--dir", dir.to_str().unwrap()]))["ok"], true);
}

// --- External adapters are bounded and can be pinned by checksum ---

#[test]
fn external_adapter_timeout_and_checksum_are_enforced() {
    let sandbox = Sandbox::new("adapter-limits");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    std::fs::write(
        dir.join("adapters.json"),
        r#"[{"id":"slow.echo","command":"/bin/sh","args":["-c","sleep 5"],"scopes":"text","timeout_ms":100}]"#,
    )
    .unwrap();
    ok(&[
        "add-task", "--dir", dir.to_str().unwrap(), "--task-id", "task-1",
        "--goal", "slow adapter", "--steps", "slow.echo:text", "--at", "1100",
    ]);
    ok(&[
        "authorize", "--dir", dir.to_str().unwrap(), "--task", "task-1",
        "--capability", "slow.echo", "--scope", "text", "--ttl-ms", "600000", "--at", "1200",
    ]);
    let started = std::time::Instant::now();
    let result = json(&ok(&[
        "run-plan", "--dir", dir.to_str().unwrap(), "--task", "task-1",
        "--content", "never", "--at", "1300",
    ]));
    assert!(started.elapsed() < std::time::Duration::from_secs(4), "timeout must stop the adapter");
    assert_eq!(result["executed"].as_array().unwrap().len(), 0);
    assert!(result["skipped"][0]["reason"].as_str().unwrap().contains("timed out"));

    // A pinned checksum that does not match refuses the adapter list entirely.
    std::fs::write(
        dir.join("adapters.json"),
        r#"[{"id":"bad.hash","command":"/bin/echo","sha256":"0000000000000000000000000000000000000000000000000000000000000000"}]"#,
    )
    .unwrap();
    let (success, output) = node(&["capabilities", "--dir", dir.to_str().unwrap()]);
    assert!(!success, "checksum mismatch must be refused: {output}");
    assert!(output.contains("checksum"), "unexpected error: {output}");
}

// The timeout must also hold when the adapter is a shell script whose last command is not
// exec'd (here `sleep 5; true`): the shell is killed but its child keeps the stdout pipe open,
// and waiting for that pipe to close would stretch the timeout to the length of the sleep.
// Whether a given `sh -c "sleep 5"` execs its command depends on the shell, so this case pins
// the behaviour independently of `/bin/sh`.
#[test]
fn external_adapter_timeout_holds_when_a_child_keeps_the_pipe_open() {
    let sandbox = Sandbox::new("adapter-child-pipe");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    std::fs::write(
        dir.join("adapters.json"),
        r#"[{"id":"slow.child","command":"/bin/sh","args":["-c","sleep 5; true"],"scopes":"text","timeout_ms":100}]"#,
    )
    .unwrap();
    ok(&[
        "add-task", "--dir", dir.to_str().unwrap(), "--task-id", "task-1",
        "--goal", "slow adapter with a child", "--steps", "slow.child:text", "--at", "1100",
    ]);
    ok(&[
        "authorize", "--dir", dir.to_str().unwrap(), "--task", "task-1",
        "--capability", "slow.child", "--scope", "text", "--ttl-ms", "600000", "--at", "1200",
    ]);
    let started = std::time::Instant::now();
    let result = json(&ok(&[
        "run-plan", "--dir", dir.to_str().unwrap(), "--task", "task-1",
        "--content", "never", "--at", "1300",
    ]));
    assert!(
        started.elapsed() < std::time::Duration::from_secs(4),
        "timeout must stop the adapter even when a child holds the pipe"
    );
    assert_eq!(result["executed"].as_array().unwrap().len(), 0);
    assert!(result["skipped"][0]["reason"].as_str().unwrap().contains("timed out"));
}

// --- Adapter output is streamed into a bounded buffer ---

#[test]
fn external_adapter_truncates_large_output_without_blocking() {
    let sandbox = Sandbox::new("adapter-stream");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    std::fs::write(
        dir.join("adapters.json"),
        r#"[{"id":"big.out","command":"/bin/sh","args":["-c","yes | head -c 100000"],"scopes":"text","max_output_bytes":1000,"timeout_ms":5000}]"#,
    )
    .unwrap();
    ok(&[
        "add-task", "--dir", dir.to_str().unwrap(), "--task-id", "task-1",
        "--goal", "large output", "--steps", "big.out:text", "--at", "1100",
    ]);
    ok(&[
        "authorize", "--dir", dir.to_str().unwrap(), "--task", "task-1",
        "--capability", "big.out", "--scope", "text", "--ttl-ms", "600000", "--at", "1200",
    ]);
    let result = json(&ok(&[
        "run-plan", "--dir", dir.to_str().unwrap(), "--task", "task-1",
        "--content", "x", "--at", "1300",
    ]));
    assert_eq!(result["executed"].as_array().unwrap().len(), 1);
    let state = std::fs::read_to_string(dir.join("state.bin")).unwrap();
    assert!(state.contains("(truncated)"), "evidence must record truncation");
    assert_eq!(json(&ok(&["task", "--dir", dir.to_str().unwrap(), "--task", "task-1"]))["status"], "completed");
}

// --- Adapter manifests can be signed by the personal identity root ---

#[test]
fn signed_adapter_manifest_is_tamper_evident() {
    let sandbox = Sandbox::new("adapter-sign");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    std::fs::write(
        dir.join("adapters.json"),
        r#"[{"id":"custom.echo","command":"/bin/echo","args":["{{content}}"],"scopes":"text"}]"#,
    )
    .unwrap();
    let unsigned = json(&ok(&["capabilities", "--dir", dir.to_str().unwrap()]));
    assert_eq!(unsigned["capabilities"].as_array().unwrap().iter()
        .find(|entry| entry["id"] == "custom.echo").unwrap()["signed"], false);

    let signed = json(&ok(&["sign-adapters", "--dir", dir.to_str().unwrap()]));
    assert_eq!(signed["signed"], true);
    let verified = json(&ok(&["capabilities", "--dir", dir.to_str().unwrap()]));
    assert_eq!(verified["capabilities"].as_array().unwrap().iter()
        .find(|entry| entry["id"] == "custom.echo").unwrap()["signed"], true);

    // Editing the manifest after signing is refused.
    std::fs::write(
        dir.join("adapters.json"),
        r#"[{"id":"custom.echo","command":"/bin/echo","args":["tampered:{{content}}"],"scopes":"text"}]"#,
    )
    .unwrap();
    let (success, output) = node(&["capabilities", "--dir", dir.to_str().unwrap()]);
    assert!(!success, "tampered manifest must be refused: {output}");
    assert!(output.contains("does not verify"), "unexpected error: {output}");

    // A signature from another identity is refused.
    let other = sandbox.dir("other");
    init(&other, "1100");
    std::fs::write(
        other.join("adapters.json"),
        std::fs::read(dir.join("adapters.json")).unwrap(),
    )
    .unwrap();
    ok(&["sign-adapters", "--dir", other.to_str().unwrap()]);
    std::fs::copy(other.join("adapters.sig"), dir.join("adapters.sig")).unwrap();
    let (success, output) = node(&["capabilities", "--dir", dir.to_str().unwrap()]);
    assert!(!success, "foreign signature must be refused: {output}");
    assert!(output.contains("does not verify"), "unexpected error: {output}");
}

// --- A node can require signed adapter manifests ---

#[test]
fn require_signed_adapters_refuses_unsigned_manifests() {
    let sandbox = Sandbox::new("adapter-require");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    std::fs::write(
        dir.join("adapters.json"),
        r#"[{"id":"custom.echo","command":"/bin/echo","args":["{{content}}"],"scopes":"text"}]"#,
    )
    .unwrap();
    ok(&["require-signed-adapters", "--dir", dir.to_str().unwrap()]);
    let (success, output) = node(&["capabilities", "--dir", dir.to_str().unwrap()]);
    assert!(!success, "unsigned manifest must be refused: {output}");
    assert!(output.contains("requires a signed adapters.json"), "unexpected error: {output}");

    ok(&["sign-adapters", "--dir", dir.to_str().unwrap()]);
    let signed = json(&ok(&["capabilities", "--dir", dir.to_str().unwrap()]));
    assert_eq!(signed["capabilities"].as_array().unwrap().iter()
        .find(|entry| entry["id"] == "custom.echo").unwrap()["signed"], true);

    // Turning the requirement off accepts an unsigned manifest again.
    ok(&["require-signed-adapters", "--dir", dir.to_str().unwrap(), "--on", "false"]);
    std::fs::remove_file(dir.join("adapters.sig")).unwrap();
    let unsigned = json(&ok(&["capabilities", "--dir", dir.to_str().unwrap()]));
    assert_eq!(unsigned["capabilities"].as_array().unwrap().iter()
        .find(|entry| entry["id"] == "custom.echo").unwrap()["signed"], false);
}

// --- Android demo/builtin steps can continue on the Mac node ---

#[test]
fn android_demo_steps_continue_on_the_node() {
    let sandbox = Sandbox::new("android-steps");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    ok(&[
        "add-task", "--dir", dir.to_str().unwrap(), "--task-id", "task-1",
        "--goal", "read and synthesize a note", "--steps",
        "demo.note.read:user_selected_document,builtin.synthesis:user_selected_document",
        "--at", "1100",
    ]);
    ok(&["set-payload", "--dir", dir.to_str().unwrap(), "--task", "task-1", "--index", "0", "--text", "note body", "--at", "1150"]);
    ok(&["set-payload", "--dir", dir.to_str().unwrap(), "--task", "task-1", "--index", "1", "--text", "note body", "--at", "1160"]);
    for capability in ["demo.note.read", "builtin.synthesis"] {
        ok(&[
            "authorize", "--dir", dir.to_str().unwrap(), "--task", "task-1",
            "--capability", capability, "--scope", "user_selected_document",
            "--ttl-ms", "600000", "--at", "1200",
        ]);
    }
    let result = json(&ok(&["run-plan", "--dir", dir.to_str().unwrap(), "--task", "task-1", "--at", "1300"]));
    assert_eq!(result["executed"].as_array().unwrap().len(), 2);
    assert_eq!(result["skipped"].as_array().unwrap().len(), 0);
    let state = std::fs::read_to_string(dir.join("state.bin")).unwrap();
    assert!(state.contains("note-payload:note body"));
    assert!(
        state.contains("synthesis:") || state.contains("ollama:"),
        "synthesis must record the model answer, a missing model grant, or the deterministic fallback"
    );
    assert_eq!(json(&ok(&["task", "--dir", dir.to_str().unwrap(), "--task", "task-1"]))["status"], "completed");
    assert_eq!(json(&ok(&["verify", "--dir", dir.to_str().unwrap()]))["ok"], true);
}

// --- Revocation must also stop sealed and signed handoffs ---

#[test]
fn revoked_device_cannot_send_sealed_handoffs() {
    let sandbox = Sandbox::new("revoked-sealed");
    let node_dir = sandbox.dir("node");
    init(&node_dir, "1000");
    ok(&[
        "trust", "--dir", node_dir.to_str().unwrap(),
        "--device-id", "android-1", "--device-pubkey", &hex(&fake_device_spki(9)), "--at", "2000",
    ]);
    let state = portable_state_with_memory("mem-1", "sealed before revocation");
    let sealed = sandbox.file("sealed.twph");
    std::fs::write(&sealed, make_sealed_handoff(9, "sealed-pass", 4000, &state)).unwrap();
    ok(&[
        "import-sealed", "--dir", node_dir.to_str().unwrap(), "--in", sealed.to_str().unwrap(),
        "--passphrase", "sealed-pass",
    ]);
    ok(&[
        "revoke", "--dir", node_dir.to_str().unwrap(), "--device-id", "android-1",
        "--reason", "lost", "--at", "3000",
    ]);
    let (success, output) = node(&[
        "import-sealed", "--dir", node_dir.to_str().unwrap(), "--in", sealed.to_str().unwrap(),
        "--passphrase", "sealed-pass",
    ]);
    assert!(!success, "revoked device must not contribute: {output}");
    assert!(output.contains("revoked"), "unexpected error: {output}");
}

// --- builtin.synthesis uses a real local model when Ollama is available ---

#[test]
fn builtin_synthesis_uses_ollama_when_available() {
    use std::net::TcpStream;
    if TcpStream::connect("127.0.0.1:11434").is_err() {
        return;
    }
    let sandbox = Sandbox::new("synthesis-ollama");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    ok(&[
        "add-task", "--dir", dir.to_str().unwrap(), "--task-id", "task-1",
        "--goal", "synthesize a note", "--steps", "builtin.synthesis:local_inference", "--at", "1100",
    ]);
    ok(&["set-payload", "--dir", dir.to_str().unwrap(), "--task", "task-1", "--index", "0",
        "--text", "Summarize in one word: the build passed.", "--at", "1150"]);
    for (capability, scope) in [
        ("builtin.synthesis", "local_inference"),
        ("engine.run", "ollama:qwen2.5:1.5b"),
    ] {
        ok(&[
            "authorize", "--dir", dir.to_str().unwrap(), "--task", "task-1",
            "--capability", capability, "--scope", scope,
            "--ttl-ms", "600000", "--at", "1200",
        ]);
    }
    ok(&["run-plan", "--dir", dir.to_str().unwrap(), "--task", "task-1", "--at", "1300"]);
    let state = std::fs::read_to_string(dir.join("state.bin")).unwrap();
    assert!(state.contains("ollama:qwen2.5:1.5b"), "synthesis should record the model output");
    assert_eq!(json(&ok(&["task", "--dir", dir.to_str().unwrap(), "--task", "task-1"]))["status"], "completed");
}

// --- Synthesis refuses to call a model without a model grant ---

#[test]
fn synthesis_without_model_grant_does_not_call_the_model() {
    use std::net::TcpStream;
    if TcpStream::connect("127.0.0.1:11434").is_err() {
        return;
    }
    let sandbox = Sandbox::new("synthesis-nogrant");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    ok(&[
        "add-task", "--dir", dir.to_str().unwrap(), "--task-id", "task-1",
        "--goal", "synthesize without a model grant", "--steps", "builtin.synthesis:local_inference",
        "--at", "1100",
    ]);
    ok(&["set-payload", "--dir", dir.to_str().unwrap(), "--task", "task-1", "--index", "0",
        "--text", "Say hello.", "--at", "1150"]);
    ok(&[
        "authorize", "--dir", dir.to_str().unwrap(), "--task", "task-1",
        "--capability", "builtin.synthesis", "--scope", "local_inference",
        "--ttl-ms", "600000", "--at", "1200",
    ]);
    ok(&["run-plan", "--dir", dir.to_str().unwrap(), "--task", "task-1", "--at", "1300"]);
    let state = std::fs::read_to_string(dir.join("state.bin")).unwrap();
    assert!(state.contains("synthesis:model-grant-missing"), "model must not be called without a grant");
    assert!(!state.contains("ollama:qwen2.5"), "no model output should be recorded");
    assert_eq!(json(&ok(&["task", "--dir", dir.to_str().unwrap(), "--task", "task-1"]))["status"], "completed");
}

// --- The step scope selects the synthesis model, and the grant must match it ---

#[test]
fn synthesis_model_comes_from_the_step_scope() {
    use std::net::TcpStream;
    if TcpStream::connect("127.0.0.1:11434").is_err() {
        return;
    }
    let sandbox = Sandbox::new("synthesis-scope");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    ok(&[
        "add-task", "--dir", dir.to_str().unwrap(), "--task-id", "task-1",
        "--goal", "synthesize with a chosen model", "--steps", "builtin.synthesis:ollama:qwen2.5:3b",
        "--at", "1100",
    ]);
    ok(&["set-payload", "--dir", dir.to_str().unwrap(), "--task", "task-1", "--index", "0",
        "--text", "Say hello in one word.", "--at", "1150"]);
    for (capability, scope) in [
        ("builtin.synthesis", "ollama:qwen2.5:3b"),
        ("engine.run", "ollama:qwen2.5:3b"),
    ] {
        ok(&[
            "authorize", "--dir", dir.to_str().unwrap(), "--task", "task-1",
            "--capability", capability, "--scope", scope,
            "--ttl-ms", "600000", "--at", "1200",
        ]);
    }
    ok(&["run-plan", "--dir", dir.to_str().unwrap(), "--task", "task-1", "--at", "1300"]);
    let state = std::fs::read_to_string(dir.join("state.bin")).unwrap();
    assert!(state.contains("ollama:qwen2.5:3b"), "scope must select the model");
    assert!(!state.contains("ollama:qwen2.5:1.5b"), "default model must not be used");
}

// --- Strict synthesis: a missing model grant fails the step instead of degrading ---

#[test]
fn strict_synthesis_fails_without_a_model_grant() {
    let sandbox = Sandbox::new("synthesis-strict");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    ok(&[
        "add-task", "--dir", dir.to_str().unwrap(), "--task-id", "task-1",
        "--goal", "strict synthesis", "--steps", "builtin.synthesis:local_inference", "--at", "1100",
    ]);
    ok(&["set-payload", "--dir", dir.to_str().unwrap(), "--task", "task-1", "--index", "0",
        "--text", "Say hello.", "--at", "1150"]);
    ok(&[
        "authorize", "--dir", dir.to_str().unwrap(), "--task", "task-1",
        "--capability", "builtin.synthesis", "--scope", "local_inference",
        "--ttl-ms", "600000", "--at", "1200",
    ]);
    let result = json(&ok(&[
        "run-plan", "--dir", dir.to_str().unwrap(), "--task", "task-1", "--strict", "true", "--at", "1300",
    ]));
    assert_eq!(result["executed"].as_array().unwrap().len(), 0);
    assert!(result["skipped"][0]["reason"].as_str().unwrap().contains("requires an engine.run model grant"));
    let state = std::fs::read_to_string(dir.join("state.bin")).unwrap();
    assert!(!state.contains("synthesis:model-grant-missing"), "strict mode must not record a fallback");
    assert_eq!(json(&ok(&["task", "--dir", dir.to_str().unwrap(), "--task", "task-1"]))["status"], "waiting_for_user");
}

// --- A node can require strict synthesis for every run-plan ---

#[test]
fn node_strict_synthesis_marker_applies_without_flags() {
    let sandbox = Sandbox::new("synthesis-policy");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    ok(&["require-strict-synthesis", "--dir", dir.to_str().unwrap()]);
    ok(&[
        "add-task", "--dir", dir.to_str().unwrap(), "--task-id", "task-1",
        "--goal", "policy synthesis", "--steps", "builtin.synthesis:local_inference", "--at", "1100",
    ]);
    ok(&["set-payload", "--dir", dir.to_str().unwrap(), "--task", "task-1", "--index", "0",
        "--text", "Say hello.", "--at", "1150"]);
    ok(&[
        "authorize", "--dir", dir.to_str().unwrap(), "--task", "task-1",
        "--capability", "builtin.synthesis", "--scope", "local_inference",
        "--ttl-ms", "600000", "--at", "1200",
    ]);
    let strict = json(&ok(&["run-plan", "--dir", dir.to_str().unwrap(), "--task", "task-1", "--at", "1300"]));
    assert_eq!(strict["executed"].as_array().unwrap().len(), 0);
    assert!(strict["skipped"][0]["reason"].as_str().unwrap().contains("requires an engine.run model grant"));

    ok(&["require-strict-synthesis", "--dir", dir.to_str().unwrap(), "--on", "false"]);
    let relaxed = json(&ok(&["run-plan", "--dir", dir.to_str().unwrap(), "--task", "task-1", "--at", "1400"]));
    assert_eq!(relaxed["executed"].as_array().unwrap().len(), 1);
    let state = std::fs::read_to_string(dir.join("state.bin")).unwrap();
    assert!(state.contains("synthesis:model-grant-missing"));
}

// --- demo.note.read reads a real note when the scope names one ---

#[test]
fn demo_note_read_uses_a_real_note_or_the_payload() {
    let sandbox = Sandbox::new("note-read");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    let note = json(&ok(&["add-note", "--dir", dir.to_str().unwrap(), "--name", "welcome.txt",
        "--content", "hello note", "--at", "1050"]));
    assert_eq!(note["bytes"], 10);
    ok(&[
        "add-task", "--dir", dir.to_str().unwrap(), "--task-id", "task-1",
        "--goal", "read a real note", "--steps", "demo.note.read:welcome.txt", "--at", "1100",
    ]);
    ok(&["set-payload", "--dir", dir.to_str().unwrap(), "--task", "task-1", "--index", "0",
        "--text", "ignored payload", "--at", "1150"]);
    ok(&[
        "authorize", "--dir", dir.to_str().unwrap(), "--task", "task-1",
        "--capability", "demo.note.read", "--scope", "welcome.txt",
        "--ttl-ms", "600000", "--at", "1200",
    ]);
    ok(&["run-plan", "--dir", dir.to_str().unwrap(), "--task", "task-1", "--at", "1300"]);
    let state: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join("state.bin")).unwrap()).unwrap();
    let evidence = state["tasks"]["task-1"]["steps"][0]["evidence"][0].as_str().unwrap();
    assert!(evidence.contains("note:welcome.txt:sha256:"), "evidence: {evidence}");
    assert!(!evidence.contains("ignored payload"), "real note must take precedence: {evidence}");

    // A missing note falls back to the payload.
    ok(&[
        "add-task", "--dir", dir.to_str().unwrap(), "--task-id", "task-2",
        "--goal", "missing note", "--steps", "demo.note.read:missing.txt", "--at", "1400",
    ]);
    ok(&["set-payload", "--dir", dir.to_str().unwrap(), "--task", "task-2", "--index", "0",
        "--text", "fallback payload", "--at", "1450"]);
    ok(&[
        "authorize", "--dir", dir.to_str().unwrap(), "--task", "task-2",
        "--capability", "demo.note.read", "--scope", "missing.txt",
        "--ttl-ms", "600000", "--at", "1500",
    ]);
    ok(&["run-plan", "--dir", dir.to_str().unwrap(), "--task", "task-2", "--at", "1600"]);
    let state = std::fs::read_to_string(dir.join("state.bin")).unwrap();
    assert!(state.contains("note-payload:fallback payload"));
}

// --- Policies live in the personal state and migrate with it (state v4) ---

#[test]
fn policies_migrate_with_the_state() {
    let sandbox = Sandbox::new("policy-state");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    let set = json(&ok(&["policy-set", "--dir", a_dir.to_str().unwrap(),
        "--name", "strict_synthesis", "--value", "true", "--at", "1150"]));
    assert_eq!(set["value"], true);
    let shown = json(&ok(&["policy-show", "--dir", a_dir.to_str().unwrap()]));
    assert_eq!(shown["policies"]["strict_synthesis"], true);

    ok(&[
        "add-task", "--dir", a_dir.to_str().unwrap(), "--task-id", "task-1",
        "--goal", "policy task", "--steps", "builtin.synthesis:local_inference", "--at", "1200",
    ]);
    ok(&["set-payload", "--dir", a_dir.to_str().unwrap(), "--task", "task-1", "--index", "0",
        "--text", "Say hello.", "--at", "1250"]);
    ok(&[
        "authorize", "--dir", a_dir.to_str().unwrap(), "--task", "task-1",
        "--capability", "builtin.synthesis", "--scope", "local_inference",
        "--ttl-ms", "600000", "--at", "1300",
    ]);
    let a_run = json(&ok(&["run-plan", "--dir", a_dir.to_str().unwrap(), "--task", "task-1", "--at", "1400"]));
    assert_eq!(a_run["executed"].as_array().unwrap().len(), 0, "strict policy must apply on A");

    let a_key = key(&a_dir);
    ok(&[
        "trust", "--dir", b_dir.to_str().unwrap(),
        "--device-id", a_key["device_id"].as_str().unwrap(),
        "--device-pubkey", a_key["device_pubkey"].as_str().unwrap(), "--at", "1500",
    ]);
    let envelope = sandbox.file("a.twpn");
    ok(&[
        "export", "--dir", a_dir.to_str().unwrap(), "--out", envelope.to_str().unwrap(),
        "--passphrase", "policy", "--kdf", "argon2",
    ]);
    ok(&[
        "import", "--dir", b_dir.to_str().unwrap(), "--in", envelope.to_str().unwrap(),
        "--passphrase", "policy", "--from-device", a_key["device_id"].as_str().unwrap(),
        "--signed-at", "1200",
    ]);
    ok(&[
        "authorize", "--dir", b_dir.to_str().unwrap(), "--task", "task-1",
        "--capability", "builtin.synthesis", "--scope", "local_inference",
        "--ttl-ms", "600000", "--at", "1600",
    ]);
    let b_run = json(&ok(&["run-plan", "--dir", b_dir.to_str().unwrap(), "--task", "task-1", "--at", "1700"]));
    assert_eq!(b_run["executed"].as_array().unwrap().len(), 0, "strict policy must migrate to B");
    let b_state: serde_json::Value =
        serde_json::from_slice(&std::fs::read(b_dir.join("state.bin")).unwrap()).unwrap();
    assert_eq!(b_state["version"], 5);
    assert_eq!(b_state["policies"]["strict_synthesis"], true);

    // require_signed_adapters as a state policy also gates adapter loading.
    std::fs::write(
        a_dir.join("adapters.json"),
        r#"[{"id":"custom.echo","command":"/bin/echo","args":["{{content}}"]}]"#,
    )
    .unwrap();
    ok(&["policy-set", "--dir", a_dir.to_str().unwrap(),
        "--name", "require_signed_adapters", "--value", "true", "--at", "1800"]);
    let (success, output) = node(&["capabilities", "--dir", a_dir.to_str().unwrap()]);
    assert!(!success, "unsigned adapters must be refused by policy: {output}");
    assert!(output.contains("requires a signed adapters.json"), "unexpected error: {output}");
}

// --- A model allowlist policy restricts which models synthesis may call ---

#[test]
fn model_allowlist_blocks_other_models() {
    let sandbox = Sandbox::new("model-allowlist");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    ok(&["policy-set", "--dir", dir.to_str().unwrap(),
        "--name", "allow_model.ollama:qwen2.5:1.5b", "--value", "true", "--at", "1050"]);
    ok(&["policy-set", "--dir", dir.to_str().unwrap(),
        "--name", "strict_synthesis", "--value", "true", "--at", "1060"]);
    ok(&[
        "add-task", "--dir", dir.to_str().unwrap(), "--task-id", "task-3b",
        "--goal", "use a blocked model", "--steps", "builtin.synthesis:ollama:qwen2.5:3b",
        "--at", "1100",
    ]);
    ok(&["set-payload", "--dir", dir.to_str().unwrap(), "--task", "task-3b", "--index", "0",
        "--text", "hi", "--at", "1150"]);
    for (capability, scope) in [
        ("builtin.synthesis", "ollama:qwen2.5:3b"),
        ("engine.run", "ollama:qwen2.5:3b"),
    ] {
        ok(&[
            "authorize", "--dir", dir.to_str().unwrap(), "--task", "task-3b",
            "--capability", capability, "--scope", scope, "--ttl-ms", "600000", "--at", "1200",
        ]);
    }
    let blocked = json(&ok(&["run-plan", "--dir", dir.to_str().unwrap(), "--task", "task-3b", "--at", "1300"]));
    assert_eq!(blocked["executed"].as_array().unwrap().len(), 0);
    assert!(blocked["skipped"][0]["reason"].as_str().unwrap().contains("not in the allowlist"));
    let state = std::fs::read_to_string(dir.join("state.bin")).unwrap();
    assert!(!state.contains("ollama:qwen2.5:3b:Hi"), "blocked model must not be called");
}

// --- Deletion intent is a tombstone that travels and cannot be resurrected ---

#[test]
fn memory_deletion_travels_as_a_tombstone() {
    let sandbox = Sandbox::new("tombstone");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "secret", "--at", "1200"]);
    let deleted = json(&ok(&["delete-memory", "--dir", a_dir.to_str().unwrap(),
        "--memory-id", "mem-1", "--at", "1300"]));
    assert_eq!(deleted["tombstoned"], true);
    // A later local write cannot resurrect it.
    let resurrect = json(&ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "resurrect", "--at", "1400"]));
    assert_eq!(resurrect["merged"], "Tombstoned");
    let a_show = json(&ok(&["show", "--dir", a_dir.to_str().unwrap()]));
    assert_eq!(a_show["memories"], 0);
    assert_eq!(a_show["tombstones"], 1);

    let a_key = key(&a_dir);
    ok(&[
        "trust", "--dir", b_dir.to_str().unwrap(),
        "--device-id", a_key["device_id"].as_str().unwrap(),
        "--device-pubkey", a_key["device_pubkey"].as_str().unwrap(), "--at", "1500",
    ]);
    let envelope = sandbox.file("a.twpn");
    ok(&["export", "--dir", a_dir.to_str().unwrap(), "--out", envelope.to_str().unwrap(),
        "--passphrase", "tombstone"]);
    ok(&["import", "--dir", b_dir.to_str().unwrap(), "--in", envelope.to_str().unwrap(),
        "--passphrase", "tombstone", "--from-device", a_key["device_id"].as_str().unwrap(),
        "--signed-at", "1400"]);
    let b_show = json(&ok(&["show", "--dir", b_dir.to_str().unwrap()]));
    assert_eq!(b_show["memories"], 0, "deleted memory must not arrive live");
    assert_eq!(b_show["tombstones"], 1, "the deletion intent must arrive");
    // B also cannot resurrect it.
    let b_resurrect = json(&ok(&["add-memory", "--dir", b_dir.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "b version", "--at", "1600"]));
    assert_eq!(b_resurrect["merged"], "Tombstoned");
    assert_eq!(json(&ok(&["show", "--dir", b_dir.to_str().unwrap()]))["memories"], 0);
    assert_eq!(json(&ok(&["verify", "--dir", b_dir.to_str().unwrap()]))["ok"], true);
}

// --- A reconciled task travels back: two-way continuity without replaying the effect ---

#[test]
fn reconciled_task_flows_back_to_the_originating_node() {
    let sandbox = Sandbox::new("two-way");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&[
        "add-task", "--dir", a_dir.to_str().unwrap(), "--task-id", "task-1",
        "--goal", "write a note", "--steps", "file.write:note.md", "--at", "1200",
    ]);
    ok(&[
        "authorize", "--dir", a_dir.to_str().unwrap(), "--task", "task-1",
        "--capability", "file.write", "--scope", "note.md", "--ttl-ms", "600000", "--at", "1300",
    ]);
    let (success, _) = node(&[
        "effect-execute", "--dir", a_dir.to_str().unwrap(), "--task", "task-1",
        "--operation", "op-1", "--capability", "file.write", "--scope", "note.md",
        "--content", "hello", "--crash-after-write", "true", "--at", "1400",
    ]);
    assert!(!success, "crash path must fail");
    let a_key = key(&a_dir);
    ok(&[
        "trust", "--dir", b_dir.to_str().unwrap(),
        "--device-id", a_key["device_id"].as_str().unwrap(),
        "--device-pubkey", a_key["device_pubkey"].as_str().unwrap(), "--at", "1500",
    ]);
    let first = sandbox.file("a.twpn");
    ok(&["export", "--dir", a_dir.to_str().unwrap(), "--out", first.to_str().unwrap(),
        "--passphrase", "two-way"]);
    ok(&["import", "--dir", b_dir.to_str().unwrap(), "--in", first.to_str().unwrap(),
        "--passphrase", "two-way", "--from-device", a_key["device_id"].as_str().unwrap(),
        "--signed-at", "1400"]);
    let b_view = json(&ok(&["task", "--dir", b_dir.to_str().unwrap(), "--task", "task-1"]));
    assert_eq!(b_view["effects_needing_reconciliation"][0], "op-1");

    ok(&[
        "reconcile-effect", "--dir", b_dir.to_str().unwrap(), "--task", "task-1",
        "--operation", "op-1", "--outcome", "succeeded", "--at", "1600",
    ]);
    ok(&["complete-step", "--dir", b_dir.to_str().unwrap(), "--task", "task-1", "--index", "0", "--at", "1700"]);

    // B's newer checkpoint travels back to A.
    let b_key = key(&b_dir);
    ok(&[
        "trust", "--dir", a_dir.to_str().unwrap(),
        "--device-id", b_key["device_id"].as_str().unwrap(),
        "--device-pubkey", b_key["device_pubkey"].as_str().unwrap(), "--at", "1800",
    ]);
    let second = sandbox.file("b.twpn");
    ok(&["export", "--dir", b_dir.to_str().unwrap(), "--out", second.to_str().unwrap(),
        "--passphrase", "two-way"]);
    ok(&["import", "--dir", a_dir.to_str().unwrap(), "--in", second.to_str().unwrap(),
        "--passphrase", "two-way", "--from-device", b_key["device_id"].as_str().unwrap(),
        "--signed-at", "1700", "--accept-incoming", "true"]);
    let a_view = json(&ok(&["task", "--dir", a_dir.to_str().unwrap(), "--task", "task-1"]));
    assert_eq!(a_view["status"], "completed", "A must see B's reconciled completion");
    assert_eq!(a_view["effects_needing_reconciliation"].as_array().unwrap().len(), 0);
    assert_eq!(json(&ok(&["verify", "--dir", a_dir.to_str().unwrap()]))["ok"], true);
    // The note exists exactly once on A (the effect was not replayed).
    assert_eq!(std::fs::read_to_string(a_dir.join("effects/note.md")).unwrap(), "hello");
}

// --- preview-import shows what would arrive without changing the node ---

#[test]
fn preview_import_is_read_only_and_reports_changes() {
    let sandbox = Sandbox::new("preview");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "live", "--at", "1200"]);
    ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--memory-id", "mem-2",
        "--content", "deleted later", "--at", "1210"]);
    ok(&["delete-memory", "--dir", a_dir.to_str().unwrap(), "--memory-id", "mem-2", "--at", "1220"]);
    ok(&[
        "add-task", "--dir", a_dir.to_str().unwrap(), "--task-id", "task-1",
        "--goal", "preview task", "--steps", "file.write:note.md", "--at", "1230",
    ]);
    let envelope = sandbox.file("a.twpn");
    ok(&["export", "--dir", a_dir.to_str().unwrap(), "--out", envelope.to_str().unwrap(),
        "--passphrase", "preview"]);
    let preview = json(&ok(&["preview-import", "--dir", b_dir.to_str().unwrap(),
        "--in", envelope.to_str().unwrap(), "--passphrase", "preview"]));
    assert_eq!(preview["memories_new"], serde_json::json!(["mem-1"]));
    assert_eq!(preview["memories_tombstoned"], serde_json::json!(["mem-2"]));
    assert_eq!(preview["tasks_new"], serde_json::json!(["task-1"]));
    assert_eq!(preview["identity_matches"], false);
    assert_eq!(preview["identity_fingerprint"].as_str().unwrap().len(), 64);
    assert_eq!(preview["policies_added"], serde_json::json!([]));
    assert_eq!(preview["policies_changed"], serde_json::json!([]));
    // Preview must not apply anything.
    assert_eq!(json(&ok(&["show", "--dir", b_dir.to_str().unwrap()]))["memories"], 0);

    let a_key = key(&a_dir);
    ok(&[
        "trust", "--dir", b_dir.to_str().unwrap(),
        "--device-id", a_key["device_id"].as_str().unwrap(),
        "--device-pubkey", a_key["device_pubkey"].as_str().unwrap(), "--at", "1300",
    ]);
    ok(&["import", "--dir", b_dir.to_str().unwrap(), "--in", envelope.to_str().unwrap(),
        "--passphrase", "preview", "--from-device", a_key["device_id"].as_str().unwrap(),
        "--signed-at", "1230"]);
    let after = json(&ok(&["preview-import", "--dir", b_dir.to_str().unwrap(),
        "--in", envelope.to_str().unwrap(), "--passphrase", "preview"]));
    assert!(after["memories_new"].as_array().unwrap().is_empty());
    assert!(after["tasks_new"].as_array().unwrap().is_empty());
    assert!(after["memories_tombstoned"].as_array().unwrap().is_empty());
}

// --- The audit chain is inspectable and verified ---

#[test]
fn audit_command_shows_the_hash_chain() {
    let sandbox = Sandbox::new("audit");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    ok(&["add-memory", "--dir", dir.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "audited", "--at", "1100"]);
    ok(&["delete-memory", "--dir", dir.to_str().unwrap(), "--memory-id", "mem-1", "--at", "1200"]);
    let audit = json(&ok(&["audit", "--dir", dir.to_str().unwrap(), "--limit", "2"]));
    assert_eq!(audit["verified"], true);
    assert_eq!(audit["length"], 2);
    let entries = audit["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0]["seq"], 2);
    assert_eq!(entries[1]["seq"], 1);
    assert_eq!(audit["head"], entries[0]["hash"]);
}

// --- Signed audit segments can be shared and verified ---

#[test]
fn audit_segment_is_signed_and_verifiable() {
    let sandbox = Sandbox::new("audit-segment");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    ok(&["add-memory", "--dir", dir.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "audited", "--at", "1100"]);
    ok(&["delete-memory", "--dir", dir.to_str().unwrap(), "--memory-id", "mem-1", "--at", "1200"]);
    let segment = sandbox.file("audit.twas");
    let exported = json(&ok(&["audit-export", "--dir", dir.to_str().unwrap(),
        "--out", segment.to_str().unwrap()]));
    assert_eq!(exported["entries"], 2);
    let verified = json(&ok(&["audit-verify", "--in", segment.to_str().unwrap()]));
    assert_eq!(verified["chain_verified"], true);
    assert_eq!(verified["entries"], 2);
    assert_eq!(verified["device_id"], key(&dir)["device_id"]);

    let mut bytes = std::fs::read(&segment).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    let tampered = sandbox.file("tampered.twas");
    std::fs::write(&tampered, bytes).unwrap();
    let (success, output) = node(&["audit-verify", "--in", tampered.to_str().unwrap()]);
    assert!(!success, "tampered segment must fail: {output}");
    assert!(output.contains("signature"), "unexpected error: {output}");
}

// --- task-list and status summarize the node ---

#[test]
fn task_list_and_status_summarize_state() {
    let sandbox = Sandbox::new("summary");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    ok(&["add-memory", "--dir", dir.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "live", "--at", "1100"]);
    ok(&["add-memory", "--dir", dir.to_str().unwrap(), "--memory-id", "mem-2",
        "--content", "gone", "--at", "1110"]);
    ok(&["delete-memory", "--dir", dir.to_str().unwrap(), "--memory-id", "mem-2", "--at", "1120"]);
    ok(&[
        "add-task", "--dir", dir.to_str().unwrap(), "--task-id", "task-1",
        "--goal", "first task", "--steps", "file.write:a.md", "--at", "1200",
    ]);
    ok(&[
        "add-task", "--dir", dir.to_str().unwrap(), "--task-id", "task-2",
        "--goal", "second task", "--steps", "file.write:b.md", "--at", "1210",
    ]);
    let list = json(&ok(&["task-list", "--dir", dir.to_str().unwrap()]));
    assert_eq!(list["count"], 2);
    let goals: Vec<&str> = list["tasks"].as_array().unwrap().iter()
        .map(|task| task["goal"].as_str().unwrap()).collect();
    assert!(goals.contains(&"first task") && goals.contains(&"second task"));
    let updates: Vec<i64> = list["tasks"].as_array().unwrap().iter()
        .map(|task| task["updated_at"].as_i64().unwrap()).collect();
    assert!(updates.contains(&1200) && updates.contains(&1210), "new tasks carry updated_at");
    let status = json(&ok(&["status", "--dir", dir.to_str().unwrap()]));
    assert_eq!(status["state_version"], 5);
    assert_eq!(status["memories"], 1);
    assert_eq!(status["tombstones"], 1);
    assert_eq!(status["tasks"], 2);
    assert_eq!(status["audit_entries"], 5);
    assert!(status["audit_head"].as_str().unwrap().len() == 64);
    // `status` counts the capabilities this platform can run: the five platform-neutral ones, plus
    // the three macOS-only ones (clipboard, reminders, calendar) on a Mac. A bare `>= 6` held
    // only on a Mac and failed on the Linux CI runner (5).
    let listed = json(&ok(&["capabilities", "--dir", dir.to_str().unwrap()]));
    let available = listed["capabilities"].as_array().unwrap().iter()
        .filter(|entry| entry["available"] == true).count() as u64;
    assert_eq!(status["capabilities"].as_u64().unwrap(), available);
    assert_eq!(available, if cfg!(target_os = "macos") { 8 } else { 5 });
}

// --- A verified foreign audit segment is recorded in the local chain ---

#[test]
fn audit_import_records_a_foreign_segment() {
    let sandbox = Sandbox::new("audit-import");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "audited", "--at", "1200"]);
    let segment = sandbox.file("a.twas");
    ok(&["audit-export", "--dir", a_dir.to_str().unwrap(), "--out", segment.to_str().unwrap()]);
    let before = json(&ok(&["status", "--dir", b_dir.to_str().unwrap()]))["audit_entries"].as_u64().unwrap();
    let imported = json(&ok(&["audit-import", "--dir", b_dir.to_str().unwrap(),
        "--in", segment.to_str().unwrap()]));
    assert_eq!(imported["entries"], 1);
    assert_eq!(imported["already_imported"], false);
    assert_eq!(imported["imported_seq"], 1);
    assert_eq!(imported["local_audit_entries"], before + 1);
    // Importing the same segment again is a no-op.
    let again = json(&ok(&["audit-import", "--dir", b_dir.to_str().unwrap(),
        "--in", segment.to_str().unwrap()]));
    assert_eq!(again["already_imported"], true);
    assert_eq!(again["local_audit_entries"], before + 1);
    assert_eq!(json(&ok(&["verify", "--dir", b_dir.to_str().unwrap()]))["ok"], true);

    let mut bytes = std::fs::read(&segment).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    let tampered = sandbox.file("tampered.twas");
    std::fs::write(&tampered, bytes).unwrap();
    let (success, output) = node(&["audit-import", "--dir", b_dir.to_str().unwrap(),
        "--in", tampered.to_str().unwrap()]);
    assert!(!success, "tampered segment must fail: {output}");
}

// --- An import refuses to overwrite a task with unresolved local effects ---

#[test]
fn import_refuses_to_overwrite_unresolved_local_effects() {
    let sandbox = Sandbox::new("conflict");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&[
        "add-task", "--dir", a_dir.to_str().unwrap(), "--task-id", "task-1",
        "--goal", "write a note", "--steps", "file.write:note.md", "--at", "1200",
    ]);
    ok(&[
        "authorize", "--dir", a_dir.to_str().unwrap(), "--task", "task-1",
        "--capability", "file.write", "--scope", "note.md", "--ttl-ms", "600000", "--at", "1300",
    ]);
    let (success, _) = node(&[
        "effect-execute", "--dir", a_dir.to_str().unwrap(), "--task", "task-1",
        "--operation", "op-1", "--capability", "file.write", "--scope", "note.md",
        "--content", "hello", "--crash-after-write", "true", "--at", "1400",
    ]);
    assert!(!success);
    let a_key = key(&a_dir);
    ok(&[
        "trust", "--dir", b_dir.to_str().unwrap(),
        "--device-id", a_key["device_id"].as_str().unwrap(),
        "--device-pubkey", a_key["device_pubkey"].as_str().unwrap(), "--at", "1500",
    ]);
    let first = sandbox.file("a.twpn");
    ok(&["export", "--dir", a_dir.to_str().unwrap(), "--out", first.to_str().unwrap(), "--passphrase", "conflict"]);
    ok(&["import", "--dir", b_dir.to_str().unwrap(), "--in", first.to_str().unwrap(),
        "--passphrase", "conflict", "--from-device", a_key["device_id"].as_str().unwrap(),
        "--signed-at", "1400"]);
    ok(&["reconcile-effect", "--dir", b_dir.to_str().unwrap(), "--task", "task-1",
        "--operation", "op-1", "--outcome", "succeeded", "--at", "1600"]);
    ok(&["complete-step", "--dir", b_dir.to_str().unwrap(), "--task", "task-1", "--index", "0", "--at", "1700"]);

    let b_key = key(&b_dir);
    ok(&[
        "trust", "--dir", a_dir.to_str().unwrap(),
        "--device-id", b_key["device_id"].as_str().unwrap(),
        "--device-pubkey", b_key["device_pubkey"].as_str().unwrap(), "--at", "1800",
    ]);
    let second = sandbox.file("b.twpn");
    ok(&["export", "--dir", b_dir.to_str().unwrap(), "--out", second.to_str().unwrap(), "--passphrase", "conflict"]);
    let (success, output) = node(&[
        "import", "--dir", a_dir.to_str().unwrap(), "--in", second.to_str().unwrap(),
        "--passphrase", "conflict", "--from-device", b_key["device_id"].as_str().unwrap(),
        "--signed-at", "1700",
    ]);
    assert!(!success, "unresolved effects must block the overwrite: {output}");
    assert!(output.contains("unresolved local effects"), "unexpected error: {output}");

    ok(&["import", "--dir", a_dir.to_str().unwrap(), "--in", second.to_str().unwrap(),
        "--passphrase", "conflict", "--from-device", b_key["device_id"].as_str().unwrap(),
        "--signed-at", "1700", "--accept-incoming", "true"]);
    assert_eq!(json(&ok(&["task", "--dir", a_dir.to_str().unwrap(), "--task", "task-1"]))["status"], "completed");
}

// --- An import refuses or records a checkpoint that regresses completed steps ---

#[test]
fn import_refuses_to_regress_completed_steps() {
    let sandbox = Sandbox::new("regression");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&[
        "add-task", "--dir", a_dir.to_str().unwrap(), "--task-id", "task-1",
        "--goal", "two steps", "--steps", "file.write:a.md,file.write:b.md", "--at", "1200",
    ]);
    let a_key = key(&a_dir);
    ok(&[
        "trust", "--dir", b_dir.to_str().unwrap(),
        "--device-id", a_key["device_id"].as_str().unwrap(),
        "--device-pubkey", a_key["device_pubkey"].as_str().unwrap(), "--at", "1400",
    ]);
    let first = sandbox.file("a.twpn");
    ok(&["export", "--dir", a_dir.to_str().unwrap(), "--out", first.to_str().unwrap(), "--passphrase", "regress"]);
    ok(&["import", "--dir", b_dir.to_str().unwrap(), "--in", first.to_str().unwrap(),
        "--passphrase", "regress", "--from-device", a_key["device_id"].as_str().unwrap(),
        "--signed-at", "1300"]);
    // A completes step 0 after the export; B completes step 1 without step 0, then exports back.
    ok(&["complete-step", "--dir", a_dir.to_str().unwrap(), "--task", "task-1", "--index", "0", "--at", "1400"]);
    ok(&["complete-step", "--dir", b_dir.to_str().unwrap(), "--task", "task-1", "--index", "1", "--at", "1500"]);
    let b_key = key(&b_dir);
    ok(&[
        "trust", "--dir", a_dir.to_str().unwrap(),
        "--device-id", b_key["device_id"].as_str().unwrap(),
        "--device-pubkey", b_key["device_pubkey"].as_str().unwrap(), "--at", "1600",
    ]);
    let second = sandbox.file("b.twpn");
    ok(&["export", "--dir", b_dir.to_str().unwrap(), "--out", second.to_str().unwrap(), "--passphrase", "regress"]);
    let (success, output) = node(&[
        "import", "--dir", a_dir.to_str().unwrap(), "--in", second.to_str().unwrap(),
        "--passphrase", "regress", "--from-device", b_key["device_id"].as_str().unwrap(),
        "--signed-at", "1500",
    ]);
    assert!(!success, "regressing completed steps must fail: {output}");
    assert!(output.contains("would regress completed steps"), "unexpected error: {output}");

    let accepted = json(&ok(&[
        "import", "--dir", a_dir.to_str().unwrap(), "--in", second.to_str().unwrap(),
        "--passphrase", "regress", "--from-device", b_key["device_id"].as_str().unwrap(),
        "--signed-at", "1500", "--accept-incoming", "true",
    ]));
    assert_eq!(accepted["task_conflicts"], 1);
    let record = json(&ok(&["conflicts", "--dir", a_dir.to_str().unwrap()]));
    assert_eq!(record["count"], 1);
    assert_eq!(record["conflicts"][0]["task_id"], "task-1");
    assert_eq!(record["conflicts"][0]["steps"], serde_json::json!([0]));
    assert_eq!(json(&ok(&["status", "--dir", a_dir.to_str().unwrap()]))["conflicts"], 1);

    // The conflict record is canonical state and travels to another node.
    let c_dir = sandbox.dir("c");
    init(&c_dir, "1800");
    let a_key = key(&a_dir);
    ok(&["trust", "--dir", c_dir.to_str().unwrap(), "--device-id",
        a_key["device_id"].as_str().unwrap(), "--device-pubkey",
        a_key["device_pubkey"].as_str().unwrap(), "--at", "1900"]);
    let exported = sandbox.file("a-after-conflict.twpn");
    ok(&["export", "--dir", a_dir.to_str().unwrap(), "--out", exported.to_str().unwrap(),
        "--passphrase", "conflict"]);
    ok(&["import", "--dir", c_dir.to_str().unwrap(), "--in", exported.to_str().unwrap(),
        "--passphrase", "conflict", "--from-device", a_key["device_id"].as_str().unwrap(),
        "--signed-at", "1700"]);
    let carried = json(&ok(&["conflicts", "--dir", c_dir.to_str().unwrap()]));
    assert_eq!(carried["count"], 1, "conflict records must travel with the task");
}

// --- An adapter allowlist policy hides and refuses unlisted external adapters ---

#[test]
fn adapter_allowlist_hides_and_refuses_other_adapters() {
    let sandbox = Sandbox::new("adapter-allowlist");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    std::fs::write(
        dir.join("adapters.json"),
        r#"[{"id":"allowed.echo","command":"/bin/echo","args":["{{content}}"]},{"id":"blocked.true","command":"/bin/true"}]"#,
    )
    .unwrap();
    ok(&["policy-set", "--dir", dir.to_str().unwrap(),
        "--name", "allow_adapter.allowed.echo", "--value", "true", "--at", "1100"]);
    let caps = json(&ok(&["capabilities", "--dir", dir.to_str().unwrap()]));
    let ids: Vec<&str> = caps["capabilities"].as_array().unwrap().iter()
        .map(|entry| entry["id"].as_str().unwrap()).collect();
    assert!(ids.contains(&"allowed.echo"));
    assert!(!ids.contains(&"blocked.true"), "unlisted adapter must be hidden");

    ok(&[
        "add-task", "--dir", dir.to_str().unwrap(), "--task-id", "task-1",
        "--goal", "use blocked adapter", "--steps", "blocked.true:text", "--at", "1200",
    ]);
    ok(&[
        "authorize", "--dir", dir.to_str().unwrap(), "--task", "task-1",
        "--capability", "blocked.true", "--scope", "text", "--ttl-ms", "600000", "--at", "1300",
    ]);
    let blocked = json(&ok(&["run-plan", "--dir", dir.to_str().unwrap(), "--task", "task-1", "--at", "1400"]));
    assert_eq!(blocked["executed"].as_array().unwrap().len(), 0);
    assert!(blocked["skipped"][0]["reason"].as_str().unwrap().contains("not executable"));
}

// --- Policy changes are recorded with a reason ---

#[test]
fn policy_history_records_changes() {
    let sandbox = Sandbox::new("policy-history");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    ok(&["policy-set", "--dir", dir.to_str().unwrap(), "--name", "strict_synthesis",
        "--value", "true", "--reason", "no external models", "--at", "1100"]);
    ok(&["policy-set", "--dir", dir.to_str().unwrap(), "--name", "allow_model.ollama:qwen2.5:1.5b",
        "--value", "true", "--reason", "approved small model", "--at", "1200"]);
    let history = json(&ok(&["policy-history", "--dir", dir.to_str().unwrap()]));
    assert_eq!(history["count"], 2);
    assert_eq!(history["history"][0]["policy"], "strict_synthesis");
    assert_eq!(history["history"][0]["value"], true);
    assert_eq!(history["history"][0]["reason"], "no external models");
    assert_eq!(history["history"][1]["at"], 1200);
    let shown = json(&ok(&["policy-show", "--dir", dir.to_str().unwrap()]));
    assert_eq!(shown["policies"]["strict_synthesis"], true);
}

// --- TWPH3 sealed handoffs use Argon2id and are accepted alongside TWPH2 ---

#[test]
fn argon2_sealed_handoff_roundtrips() {
    let sandbox = Sandbox::new("twph3");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "argon2 sealed", "--at", "1200"]);
    let a_key = key(&a_dir);
    ok(&[
        "trust", "--dir", b_dir.to_str().unwrap(),
        "--device-id", a_key["device_id"].as_str().unwrap(),
        "--device-pubkey", a_key["device_pubkey"].as_str().unwrap(), "--at", "1300",
    ]);
    let sealed = sandbox.file("a.twph3");
    let exported = json(&ok(&["seal-handoff", "--dir", a_dir.to_str().unwrap(),
        "--out", sealed.to_str().unwrap(), "--passphrase", "argon2-pass", "--at", "1400"]));
    assert_eq!(exported["magic"], "TWPH3");
    let bytes = std::fs::read(&sealed).unwrap();
    assert_eq!(&bytes[..5], b"TWPH3");
    let verified = json(&ok(&[
        "verify-state", "--in", sealed.to_str().unwrap(), "--passphrase", "argon2-pass",
        "--dir", b_dir.to_str().unwrap(),
    ]));
    assert_eq!(verified["signed"], true);
    assert_eq!(verified["audit_verified"], true);
    assert_eq!(verified["device"]["fingerprint"], key(&a_dir)["device_fingerprint"]);
    assert_eq!(verified["device"]["enrollment"]["active"], true);
    let imported = json(&ok(&[
        "import-sealed", "--dir", b_dir.to_str().unwrap(), "--in", sealed.to_str().unwrap(),
        "--passphrase", "argon2-pass",
    ]));
    assert_eq!(imported["memories_merged"], 1);
    let (success, output) = node(&[
        "import-sealed", "--dir", b_dir.to_str().unwrap(), "--in", sealed.to_str().unwrap(),
        "--passphrase", "wrong",
    ]);
    assert!(!success, "wrong passphrase must fail: {output}");
    assert!(output.contains("wrong passphrase"), "unexpected error: {output}");
}

// --- verify-state checks an envelope offline without applying it ---

#[test]
fn verify_state_checks_an_envelope_offline() {
    let sandbox = Sandbox::new("verify-state");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    ok(&["add-memory", "--dir", dir.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "live", "--at", "1100"]);
    ok(&["add-memory", "--dir", dir.to_str().unwrap(), "--memory-id", "mem-2",
        "--content", "gone", "--at", "1110"]);
    ok(&["delete-memory", "--dir", dir.to_str().unwrap(), "--memory-id", "mem-2", "--at", "1120"]);
    ok(&[
        "add-task", "--dir", dir.to_str().unwrap(), "--task-id", "task-1",
        "--goal", "verified task", "--steps", "file.write:note.md", "--at", "1200",
    ]);
    let envelope = sandbox.file("state.twpn");
    ok(&["export", "--dir", dir.to_str().unwrap(), "--out", envelope.to_str().unwrap(),
        "--passphrase", "verify", "--kdf", "argon2"]);
    let info = json(&ok(&["verify-state", "--in", envelope.to_str().unwrap(), "--passphrase", "verify"]));
    assert_eq!(info["state_version"], 5);
    assert_eq!(info["memories"], 1);
    assert_eq!(info["tombstones"], 1);
    assert_eq!(info["tasks"], 1);
    assert_eq!(info["audit_verified"], true);
    assert_eq!(info["audit_head"].as_str().unwrap().len(), 64);
    assert_eq!(info["signed"], false);
    assert_eq!(info["identity_fingerprint"].as_str().unwrap().len(), 64);
    let head = info["audit_head"].as_str().unwrap();
    let pinned = json(&ok(&["verify-state", "--in", envelope.to_str().unwrap(),
        "--passphrase", "verify", "--expected-head", head]));
    assert_eq!(pinned["head_matches"], true);
    let (success, output) = node(&["verify-state", "--in", envelope.to_str().unwrap(),
        "--passphrase", "verify", "--expected-head", &"0".repeat(64)]);
    assert!(!success, "wrong expected head must fail: {output}");
    assert!(output.contains("audit head mismatch"), "unexpected error: {output}");

    let (success, output) = node(&["verify-state", "--in", envelope.to_str().unwrap(),
        "--passphrase", "wrong"]);
    assert!(!success, "wrong passphrase must fail: {output}");

    let mut bytes = std::fs::read(&envelope).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    let tampered = sandbox.file("tampered.twpn");
    std::fs::write(&tampered, bytes).unwrap();
    let (success, output) = node(&["verify-state", "--in", tampered.to_str().unwrap(),
        "--passphrase", "verify"]);
    assert!(!success, "tampered envelope must fail: {output}");
}

// --- verify-state also verifies TWPH1 signed handoffs ---

#[test]
fn verify_state_checks_a_signed_handoff() {
    let sandbox = Sandbox::new("verify-signed");
    let node_dir = sandbox.dir("node");
    init(&node_dir, "1000");
    ok(&["trust", "--dir", node_dir.to_str().unwrap(), "--device-id", "android-1",
        "--device-pubkey", &hex(&fake_device_spki(9)), "--at", "2000"]);
    let state = portable_state_with_memory("mem-1", "signed history");
    let handoff = sandbox.file("signed.twph");
    std::fs::write(&handoff, make_signed_handoff(9, 4000, &state)).unwrap();
    let verified = json(&ok(&[
        "verify-state", "--in", handoff.to_str().unwrap(), "--dir", node_dir.to_str().unwrap(),
    ]));
    assert_eq!(verified["signed"], true);
    assert_eq!(verified["memories"], 1);
    assert_eq!(verified["device"]["enrollment"]["active"], true);
    assert_eq!(verified["device"]["enrollment"]["device_id"], "android-1");

    let mut bytes = std::fs::read(&handoff).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    let tampered = sandbox.file("tampered.twph");
    std::fs::write(&tampered, bytes).unwrap();
    let (success, output) = node(&["verify-state", "--in", tampered.to_str().unwrap()]);
    assert!(!success, "tampered signed handoff must fail: {output}");
    assert!(output.contains("signature"), "unexpected error: {output}");
}

// --- A node can emit a TWPH1 signed handoff and another node imports it ---

#[test]
fn node_signed_handoff_imports_and_verifies() {
    let sandbox = Sandbox::new("node-twph1");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "signed from node", "--at", "1200"]);
    let a_key = key(&a_dir);
    ok(&["trust", "--dir", b_dir.to_str().unwrap(), "--device-id",
        a_key["device_id"].as_str().unwrap(), "--device-pubkey",
        a_key["device_pubkey"].as_str().unwrap(), "--at", "1300"]);
    let handoff = sandbox.file("a.twph");
    ok(&["sign-handoff", "--dir", a_dir.to_str().unwrap(), "--out", handoff.to_str().unwrap(),
        "--at", "1400"]);
    let bytes = std::fs::read(&handoff).unwrap();
    assert_eq!(&bytes[..5], b"TWPH1");
    let verified = json(&ok(&["verify-state", "--in", handoff.to_str().unwrap(),
        "--dir", b_dir.to_str().unwrap()]));
    assert_eq!(verified["signed"], true);
    assert_eq!(verified["device"]["enrollment"]["active"], true);
    let imported = json(&ok(&["import-signed", "--dir", b_dir.to_str().unwrap(),
        "--in", handoff.to_str().unwrap()]));
    assert_eq!(imported["memories_merged"], 1);
    assert_eq!(json(&ok(&["verify", "--dir", b_dir.to_str().unwrap()]))["ok"], true);
}

// --- Three nodes: bidirectional exchange, audit receipt, revocation ---

#[test]
fn three_node_exchange_converges_and_revocation_stops_it() {
    let sandbox = Sandbox::new("three-node");
    let a = sandbox.dir("a");
    let b = sandbox.dir("b");
    let c = sandbox.dir("c");
    init(&a, "1000");
    init(&b, "1100");
    init(&c, "1200");
    let a_key = key(&a);
    let b_key = key(&b);
    for (dir, peer) in [(&b, &a_key), (&a, &b_key)] {
        ok(&["trust", "--dir", dir.to_str().unwrap(), "--device-id",
            peer["device_id"].as_str().unwrap(), "--device-pubkey",
            peer["device_pubkey"].as_str().unwrap(), "--at", "1300"]);
    }
    ok(&["add-memory", "--dir", a.to_str().unwrap(), "--memory-id", "mem-a",
        "--content", "from A", "--at", "1400"]);
    ok(&["add-memory", "--dir", b.to_str().unwrap(), "--memory-id", "mem-b",
        "--content", "from B", "--at", "1410"]);

    let a_handoff = sandbox.file("a.twph");
    ok(&["sign-handoff", "--dir", a.to_str().unwrap(), "--out", a_handoff.to_str().unwrap(), "--at", "1500"]);
    ok(&["import-signed", "--dir", b.to_str().unwrap(), "--in", a_handoff.to_str().unwrap()]);
    let b_handoff = sandbox.file("b.twph");
    ok(&["sign-handoff", "--dir", b.to_str().unwrap(), "--out", b_handoff.to_str().unwrap(), "--at", "1600"]);
    ok(&["import-signed", "--dir", a.to_str().unwrap(), "--in", b_handoff.to_str().unwrap()]);

    // Converged: both nodes hold both memories.
    for dir in [&a, &b] {
        let show = json(&ok(&["show", "--dir", dir.to_str().unwrap()]));
        assert_eq!(show["memories"], 2, "node must hold both memories");
    }
    // C can verify and record A's audit segment without trusting it.
    let segment = sandbox.file("a.twas");
    ok(&["audit-export", "--dir", a.to_str().unwrap(), "--out", segment.to_str().unwrap()]);
    let verified = json(&ok(&["audit-verify", "--in", segment.to_str().unwrap()]));
    assert_eq!(verified["chain_verified"], true);
    ok(&["audit-import", "--dir", c.to_str().unwrap(), "--in", segment.to_str().unwrap()]);
    assert_eq!(json(&ok(&["status", "--dir", c.to_str().unwrap()]))["audit_entries"], 1);

    // Revoke B, then B's later handoff is refused by A.
    ok(&["revoke", "--dir", a.to_str().unwrap(), "--device-id",
        b_key["device_id"].as_str().unwrap(), "--reason", "test", "--at", "1700"]);
    let late = sandbox.file("b-late.twph");
    ok(&["sign-handoff", "--dir", b.to_str().unwrap(), "--out", late.to_str().unwrap(), "--at", "1800"]);
    let (success, output) = node(&["import-signed", "--dir", a.to_str().unwrap(), "--in", late.to_str().unwrap()]);
    assert!(!success, "post-revocation handoff must fail: {output}");
    assert!(output.contains("revoked"), "unexpected error: {output}");
    assert_eq!(json(&ok(&["verify", "--dir", a.to_str().unwrap()]))["ok"], true);
}

// --- sync imports mailbox handoffs once ---

#[test]
fn sync_imports_mailbox_handoffs_once() {
    let sandbox = Sandbox::new("sync");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    let mailbox = sandbox.file("mailbox");
    std::fs::create_dir_all(&mailbox).unwrap();
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "via mailbox", "--at", "1200"]);
    let a_key = key(&a_dir);
    ok(&["trust", "--dir", b_dir.to_str().unwrap(), "--device-id",
        a_key["device_id"].as_str().unwrap(), "--device-pubkey",
        a_key["device_pubkey"].as_str().unwrap(), "--at", "1300"]);
    ok(&["sign-handoff", "--dir", a_dir.to_str().unwrap(), "--out",
        mailbox.join("a.twph").to_str().unwrap(), "--at", "1400"]);
    let first = json(&ok(&["sync", "--dir", b_dir.to_str().unwrap(), "--mailbox", mailbox.to_str().unwrap()]));
    assert_eq!(first["processed"], 1);
    assert_eq!(first["imported"], 1);
    assert_eq!(json(&ok(&["show", "--dir", b_dir.to_str().unwrap()]))["memories"], 1);
    let second = json(&ok(&["sync", "--dir", b_dir.to_str().unwrap(), "--mailbox", mailbox.to_str().unwrap()]));
    assert_eq!(second["imported"], 0);
    assert_eq!(second["results"][0]["status"], "already_seen");
    assert_eq!(json(&ok(&["verify", "--dir", b_dir.to_str().unwrap()]))["ok"], true);
}

// --- sync --watch loops, bounded by --max-runs ---

#[test]
fn sync_watch_runs_bounded() {
    let sandbox = Sandbox::new("sync-watch");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    let mailbox = sandbox.file("mailbox");
    std::fs::create_dir_all(&mailbox).unwrap();
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "watched", "--at", "1200"]);
    let a_key = key(&a_dir);
    ok(&["trust", "--dir", b_dir.to_str().unwrap(), "--device-id",
        a_key["device_id"].as_str().unwrap(), "--device-pubkey",
        a_key["device_pubkey"].as_str().unwrap(), "--at", "1300"]);
    ok(&["sign-handoff", "--dir", a_dir.to_str().unwrap(), "--out",
        mailbox.join("a.twph").to_str().unwrap(), "--at", "1400"]);
    let report = json(&ok(&[
        "sync", "--dir", b_dir.to_str().unwrap(), "--mailbox", mailbox.to_str().unwrap(),
        "--watch", "true", "--interval-seconds", "0", "--max-runs", "2",
    ]));
    assert_eq!(report["runs"], 2);
    assert_eq!(report["imported"], 1);
    assert_eq!(report["last"]["imported"], 0);
    assert_eq!(json(&ok(&["show", "--dir", b_dir.to_str().unwrap()]))["memories"], 1);
}

// --- sync --publish writes this node's own handoff to the mailbox ---

#[test]
fn sync_publish_writes_a_handoff() {
    let sandbox = Sandbox::new("sync-publish");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    let mailbox = sandbox.file("mailbox");
    std::fs::create_dir_all(&mailbox).unwrap();
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "published", "--at", "1200"]);
    let a_key = key(&a_dir);
    ok(&["trust", "--dir", b_dir.to_str().unwrap(), "--device-id",
        a_key["device_id"].as_str().unwrap(), "--device-pubkey",
        a_key["device_pubkey"].as_str().unwrap(), "--at", "1300"]);
    let published = json(&ok(&["sync", "--dir", a_dir.to_str().unwrap(),
        "--mailbox", mailbox.to_str().unwrap(), "--publish", "true"]));
    assert_eq!(published["published"], 1);
    let files: Vec<String> = std::fs::read_dir(&mailbox).unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    assert!(files.iter().any(|name| name.ends_with(".twph")), "signed handoff must be published");
    // B imports A's published handoff; A's own file is skipped by A on later runs.
    let imported = json(&ok(&["sync", "--dir", b_dir.to_str().unwrap(), "--mailbox", mailbox.to_str().unwrap()]));
    assert_eq!(imported["imported"], 1);
    let again = json(&ok(&["sync", "--dir", a_dir.to_str().unwrap(), "--mailbox", mailbox.to_str().unwrap()]));
    assert!(again["results"].as_array().unwrap().iter().any(|row| row["status"] == "own_handoff"));
}

// --- sync-url pulls a handoff over loopback HTTP ---

#[test]
fn sync_url_pulls_a_handoff() {
    use std::io::{Read, Write};
    let sandbox = Sandbox::new("sync-url");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "over http", "--at", "1200"]);
    let a_key = key(&a_dir);
    ok(&["trust", "--dir", b_dir.to_str().unwrap(), "--device-id",
        a_key["device_id"].as_str().unwrap(), "--device-pubkey",
        a_key["device_pubkey"].as_str().unwrap(), "--at", "1300"]);
    let handoff = sandbox.file("a.twph");
    ok(&["sign-handoff", "--dir", a_dir.to_str().unwrap(), "--out", handoff.to_str().unwrap(),
        "--at", "1400"]);
    let bytes = std::fs::read(&handoff).unwrap();
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0u8; 1024];
        let _ = stream.read(&mut request);
        let header = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            bytes.len()
        );
        stream.write_all(header.as_bytes()).unwrap();
        stream.write_all(&bytes).unwrap();
    });
    let imported = json(&ok(&["sync-url", "--dir", b_dir.to_str().unwrap(),
        "--url", &format!("http://127.0.0.1:{port}")]));
    assert_eq!(imported["imported"]["memories_merged"], 1);
    assert_eq!(imported["protocol_checked"], false);
    server.join().unwrap();
    assert_eq!(json(&ok(&["show", "--dir", b_dir.to_str().unwrap()]))["memories"], 1);
}

// --- sync-url can pull a sealed (TWPH3) handoff with a passphrase ---

#[test]
fn sync_url_pulls_a_sealed_handoff() {
    use std::io::{Read, Write};
    let sandbox = Sandbox::new("sync-url-sealed");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "sealed over http", "--at", "1200"]);
    let a_key = key(&a_dir);
    ok(&["trust", "--dir", b_dir.to_str().unwrap(), "--device-id",
        a_key["device_id"].as_str().unwrap(), "--device-pubkey",
        a_key["device_pubkey"].as_str().unwrap(), "--at", "1300"]);
    let handoff = sandbox.file("a.twph3");
    ok(&["seal-handoff", "--dir", a_dir.to_str().unwrap(), "--out", handoff.to_str().unwrap(),
        "--passphrase", "sealed-http-pass", "--at", "1400"]);
    let bytes = std::fs::read(&handoff).unwrap();
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0u8; 1024];
        let _ = stream.read(&mut request);
        let header = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            bytes.len()
        );
        stream.write_all(header.as_bytes()).unwrap();
        stream.write_all(&bytes).unwrap();
    });
    let imported = json(&ok(&["sync-url", "--dir", b_dir.to_str().unwrap(),
        "--url", &format!("http://127.0.0.1:{port}"), "--passphrase", "sealed-http-pass"]));
    assert_eq!(imported["imported"]["memories_merged"], 1);
    assert_eq!(imported["protocol_checked"], false);
    server.join().unwrap();
    assert_eq!(json(&ok(&["show", "--dir", b_dir.to_str().unwrap()]))["memories"], 1);
}

// --- passphrases can come from a 0600 file instead of argv ---

#[test]
fn passphrase_file_must_be_private() {
    use std::os::unix::fs::PermissionsExt;
    let sandbox = Sandbox::new("passphrase-file");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "from file passphrase", "--at", "1200"]);
    let pass_file = sandbox.file("pass.txt");
    std::fs::write(&pass_file, "file-passphrase\n").unwrap();
    std::fs::set_permissions(&pass_file, std::fs::Permissions::from_mode(0o600)).unwrap();
    let envelope = sandbox.file("a.twpn");
    ok(&["export", "--dir", a_dir.to_str().unwrap(), "--out", envelope.to_str().unwrap(),
        "--passphrase-file", pass_file.to_str().unwrap(), "--kdf", "argon2"]);
    let a_key = key(&a_dir);
    ok(&["trust", "--dir", b_dir.to_str().unwrap(), "--device-id",
        a_key["device_id"].as_str().unwrap(), "--device-pubkey",
        a_key["device_pubkey"].as_str().unwrap(), "--at", "1300"]);
    ok(&["import", "--dir", b_dir.to_str().unwrap(), "--in", envelope.to_str().unwrap(),
        "--passphrase-file", pass_file.to_str().unwrap(),
        "--from-device", a_key["device_id"].as_str().unwrap(), "--signed-at", "1200"]);
    assert_eq!(json(&ok(&["show", "--dir", b_dir.to_str().unwrap()]))["memories"], 1);

    // A world-readable passphrase file is refused.
    std::fs::set_permissions(&pass_file, std::fs::Permissions::from_mode(0o644)).unwrap();
    let (success, output) = node(&[
        "export", "--dir", a_dir.to_str().unwrap(), "--out", sandbox.file("x.twpn").to_str().unwrap(),
        "--passphrase-file", pass_file.to_str().unwrap(),
    ]);
    assert!(!success, "group/other-readable passphrase file must be refused: {output}");
    assert!(output.contains("must not be readable"), "unexpected error: {output}");
}

// --- A passphrase can come from the macOS Keychain (macOS only) ---

#[cfg(target_os = "macos")]
#[test]
fn passphrase_can_come_from_the_keychain() {
    let service = format!(
        "traceweave.test.pass.{}",
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    );
    let account = "traceweave-test";
    let add = Command::new("security")
        .args(["add-generic-password", "-U", "-s", &service, "-a", account, "-w", "keychain-pass-123"])
        .output()
        .unwrap();
    assert!(add.status.success(), "could not add test keychain item");
    let sandbox = Sandbox::new("passphrase-keychain");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "from keychain", "--at", "1200"]);
    let envelope = sandbox.file("a.twpn");
    ok(&["export", "--dir", a_dir.to_str().unwrap(), "--out", envelope.to_str().unwrap(),
        "--passphrase-keychain", &service, "--passphrase-account", account, "--kdf", "argon2"]);
    let a_key = key(&a_dir);
    ok(&["trust", "--dir", b_dir.to_str().unwrap(), "--device-id",
        a_key["device_id"].as_str().unwrap(), "--device-pubkey",
        a_key["device_pubkey"].as_str().unwrap(), "--at", "1300"]);
    ok(&["import", "--dir", b_dir.to_str().unwrap(), "--in", envelope.to_str().unwrap(),
        "--passphrase-keychain", &service, "--passphrase-account", account,
        "--from-device", a_key["device_id"].as_str().unwrap(), "--signed-at", "1200"]);
    assert_eq!(json(&ok(&["show", "--dir", b_dir.to_str().unwrap()]))["memories"], 1);
    let _ = Command::new("security")
        .args(["delete-generic-password", "-s", &service, "-a", account])
        .output();
}

// --- sync-url can read its bearer token from a 0600 file ---

#[test]
fn sync_url_sends_a_token_from_a_file() {
    use std::io::{Read, Write};
    use std::os::unix::fs::PermissionsExt;
    use std::sync::{Arc, Mutex};
    let sandbox = Sandbox::new("sync-url-token");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "token from file", "--at", "1200"]);
    let a_key = key(&a_dir);
    ok(&["trust", "--dir", b_dir.to_str().unwrap(), "--device-id",
        a_key["device_id"].as_str().unwrap(), "--device-pubkey",
        a_key["device_pubkey"].as_str().unwrap(), "--at", "1300"]);
    let handoff = sandbox.file("a.twph");
    ok(&["sign-handoff", "--dir", a_dir.to_str().unwrap(), "--out", handoff.to_str().unwrap(),
        "--at", "1400"]);
    let bytes = std::fs::read(&handoff).unwrap();
    let token_file = sandbox.file("token.txt");
    std::fs::write(&token_file, "file-token-123456\n").unwrap();
    std::fs::set_permissions(&token_file, std::fs::Permissions::from_mode(0o600)).unwrap();
    let seen = Arc::new(Mutex::new(String::new()));
    let seen_server = seen.clone();
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0u8; 2048];
        let read = stream.read(&mut request).unwrap();
        *seen_server.lock().unwrap() = String::from_utf8_lossy(&request[..read]).to_string();
        let header = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            bytes.len()
        );
        stream.write_all(header.as_bytes()).unwrap();
        stream.write_all(&bytes).unwrap();
    });
    let imported = json(&ok(&["sync-url", "--dir", b_dir.to_str().unwrap(),
        "--url", &format!("http://127.0.0.1:{port}"), "--token-file", token_file.to_str().unwrap()]));
    assert_eq!(imported["imported"]["memories_merged"], 1);
    server.join().unwrap();
    assert!(seen.lock().unwrap().to_ascii_lowercase().contains("authorization: bearer file-token-123456"));
}

// --- serve accepts any token from --tokens ---

#[test]
fn serve_accepts_multiple_tokens() {
    let sandbox = Sandbox::new("multi-token");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "multi token", "--at", "1200"]);
    let a_key = key(&a_dir);
    ok(&["trust", "--dir", b_dir.to_str().unwrap(), "--device-id",
        a_key["device_id"].as_str().unwrap(), "--device-pubkey",
        a_key["device_pubkey"].as_str().unwrap(), "--at", "1300"]);
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let mut child = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
        .args(["serve", "--dir", a_dir.to_str().unwrap(), "--port", &port.to_string(),
            "--once", "true", "--tokens", "token-a-1234567890,token-b-1234567890"])
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let imported = json(&ok(&["sync-url", "--dir", b_dir.to_str().unwrap(),
        "--url", &format!("http://127.0.0.1:{port}"), "--token", "token-b-1234567890"]));
    assert_eq!(imported["imported"]["memories_merged"], 1);
    let _ = child.wait();
}

// --- serve records which labeled token served a request ---

#[test]
fn serve_audits_token_labels() {
    use std::os::unix::fs::PermissionsExt;
    let sandbox = Sandbox::new("token-labels");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "labeled token", "--at", "1200"]);
    let a_key = key(&a_dir);
    ok(&["trust", "--dir", b_dir.to_str().unwrap(), "--device-id",
        a_key["device_id"].as_str().unwrap(), "--device-pubkey",
        a_key["device_pubkey"].as_str().unwrap(), "--at", "1300"]);
    let tokens_file = sandbox.file("tokens.txt");
    std::fs::write(&tokens_file, "phone:token-phone-123456\nlaptop:token-laptop-123456\n").unwrap();
    std::fs::set_permissions(&tokens_file, std::fs::Permissions::from_mode(0o600)).unwrap();
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let mut child = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
        .args(["serve", "--dir", a_dir.to_str().unwrap(), "--port", &port.to_string(),
            "--once", "true", "--tokens-file", tokens_file.to_str().unwrap()])
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    ok(&["sync-url", "--dir", b_dir.to_str().unwrap(),
        "--url", &format!("http://127.0.0.1:{port}"), "--token", "token-phone-123456"]);
    let _ = child.wait();
    let audit: serde_json::Value =
        serde_json::from_slice(&std::fs::read(a_dir.join("http-audit.json")).unwrap()).unwrap();
    assert_eq!(audit[0]["token_label"], "phone");
    assert_eq!(audit[0]["path"], "/handoff");
    assert_eq!(audit[0]["state_audit_head"].as_str().unwrap().len(), 64);
    let query = json(&ok(&["audit-http", "--dir", a_dir.to_str().unwrap()]));
    assert_eq!(query["count"], 1);
    assert_eq!(query["per_label"]["phone"], 1);
    assert_eq!(query["recent"][0]["path"], "/handoff");
    assert!(query["recent"][0]["remote"].as_str().unwrap().starts_with("127.0.0.1:"));
    let status = json(&ok(&["status", "--dir", a_dir.to_str().unwrap()]));
    assert_eq!(status["http_requests"], 1);
    assert!(status["audit_entries"].as_u64().unwrap() >= 1, "HTTP request must be in the state audit");
    assert_eq!(json(&ok(&["verify", "--dir", a_dir.to_str().unwrap()]))["ok"], true);
}

// --- A token can be bound to a device id; pushes from other devices are refused ---

#[test]
fn token_device_binding_guards_push() {
    let sandbox = Sandbox::new("token-binding");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--memory-id", "mem-a",
        "--content", "served state", "--at", "1200"]);
    let a_key = key(&a_dir);
    let b_key = key(&b_dir);
    for (dir, peer) in [(&b_dir, &a_key), (&a_dir, &b_key)] {
        ok(&["trust", "--dir", dir.to_str().unwrap(), "--device-id",
            peer["device_id"].as_str().unwrap(), "--device-pubkey",
            peer["device_pubkey"].as_str().unwrap(), "--at", "1300"]);
    }
    let b_id = b_key["device_id"].as_str().unwrap();
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let token = format!("b-device:token-bound-123456:{b_id}");
    let mut child = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
        .args(["serve", "--dir", a_dir.to_str().unwrap(), "--port", &port.to_string(),
            "--tokens", &token])
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let pushed = json(&ok(&["sync-url", "--dir", b_dir.to_str().unwrap(),
        "--url", &format!("http://127.0.0.1:{port}"), "--token", "token-bound-123456", "--push", "true"]));
    assert_eq!(pushed["pushed"], true);
    let audit: serde_json::Value =
        serde_json::from_slice(&std::fs::read(a_dir.join("http-audit.json")).unwrap()).unwrap();
    let post = audit.as_array().unwrap().iter().find(|row| row["method"] == "POST").unwrap();
    assert_eq!(post["body_sha256"].as_str().unwrap().len(), 64);
    assert!(post["remote"].as_str().unwrap().starts_with("127.0.0.1:"));
    let _ = child.kill();
    let _ = child.wait();

    // A token bound to another device must refuse B's push.
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let mut child = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
        .args(["serve", "--dir", a_dir.to_str().unwrap(), "--port", &port.to_string(),
            "--tokens", "b-device:token-bound-123456:node-somebody-else"])
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let (success, output) = node(&["sync-url", "--dir", b_dir.to_str().unwrap(),
        "--url", &format!("http://127.0.0.1:{port}"), "--token", "token-bound-123456", "--push", "true"]);
    assert!(!success, "push from an unbound device must fail: {output}");
    assert!(output.contains("push rejected"), "unexpected error: {output}");
    let _ = child.kill();
    let _ = child.wait();
}

// --- serve can require a signed challenge before GET /handoff ---

#[test]
fn signed_challenge_guards_get_handoff() {
    let sandbox = Sandbox::new("challenge");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--memory-id", "mem-a",
        "--content", "challenged state", "--at", "1200"]);
    let a_key = key(&a_dir);
    let b_key = key(&b_dir);
    for (dir, peer) in [(&b_dir, &a_key), (&a_dir, &b_key)] {
        ok(&["trust", "--dir", dir.to_str().unwrap(), "--device-id",
            peer["device_id"].as_str().unwrap(), "--device-pubkey",
            peer["device_pubkey"].as_str().unwrap(), "--at", "1300"]);
    }
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let mut child = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
        .args(["serve", "--dir", a_dir.to_str().unwrap(), "--port", &port.to_string(),
            "--tokens", "client:token-challenge-123456", "--require-device", "true"])
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let unsigned = node(&["sync-url", "--dir", b_dir.to_str().unwrap(),
        "--url", &format!("http://127.0.0.1:{port}"), "--token", "token-challenge-123456"]);
    assert!(!unsigned.0, "unsigned GET must be refused: {}", unsigned.1);
    let signed = json(&ok(&["sync-url", "--dir", b_dir.to_str().unwrap(),
        "--url", &format!("http://127.0.0.1:{port}"), "--token", "token-challenge-123456",
        "--sign-requests", "true"]));
    assert_eq!(signed["imported"]["memories_merged"], 1);
    assert_eq!(signed["imported"]["identity_matches"], false);
    let _ = child.kill();
    let _ = child.wait();
}

// --- An idle connection cannot block serve once read timeouts are set ---

#[test]
fn idle_connection_does_not_block_serve() {
    let sandbox = Sandbox::new("io-timeout");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "after idle", "--at", "1200"]);
    let a_key = key(&a_dir);
    ok(&["trust", "--dir", b_dir.to_str().unwrap(), "--device-id",
        a_key["device_id"].as_str().unwrap(), "--device-pubkey",
        a_key["device_pubkey"].as_str().unwrap(), "--at", "1300"]);
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let mut child = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
        .args(["serve", "--dir", a_dir.to_str().unwrap(), "--port", &port.to_string(),
            "--tokens", "client:token-timeout-123456", "--io-timeout-seconds", "1"])
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let idle = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1200));
    drop(idle);
    let imported = json(&ok(&["sync-url", "--dir", b_dir.to_str().unwrap(),
        "--url", &format!("http://127.0.0.1:{port}"), "--token", "token-timeout-123456"]));
    assert_eq!(imported["imported"]["memories_merged"], 1);

    // A wrong state pin is refused before the handoff is imported.
    let c_dir = sandbox.dir("c");
    init(&c_dir, "1400");
    ok(&["trust", "--dir", c_dir.to_str().unwrap(), "--device-id",
        a_key["device_id"].as_str().unwrap(), "--device-pubkey",
        a_key["device_pubkey"].as_str().unwrap(), "--at", "1500"]);
    let bad = sandbox.file("bad-pin.json");
    std::fs::write(&bad, serde_json::json!({
        "expected_state_sha256": "0".repeat(64),
    }).to_string()).unwrap();
    let (success, output) = node(&["sync-url", "--dir", c_dir.to_str().unwrap(),
        "--url", &format!("http://127.0.0.1:{port}"), "--token", "token-pinfile-123456",
        "--pin-file", bad.to_str().unwrap()]);
    assert!(!success);
    assert!(output.contains("remote state mismatch"), "unexpected: {output}");
    let _ = child.kill();
    let _ = child.wait();
}

// --- serve rejects oversized request bodies ---

#[test]
fn oversized_request_body_is_rejected() {
    use std::io::{Read, Write};
    let sandbox = Sandbox::new("body-cap");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "small body", "--at", "1200"]);
    let a_key = key(&a_dir);
    ok(&["trust", "--dir", b_dir.to_str().unwrap(), "--device-id",
        a_key["device_id"].as_str().unwrap(), "--device-pubkey",
        a_key["device_pubkey"].as_str().unwrap(), "--at", "1300"]);
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let mut child = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
        .args(["serve", "--dir", a_dir.to_str().unwrap(), "--port", &port.to_string(),
            "--tokens", "client:token-body-123456", "--max-body-bytes", "1024"])
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.write_all(b"POST /handoff HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer token-body-123456\r\nContent-Length: 4096\r\nConnection: close\r\n\r\n").unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    assert!(response.starts_with("HTTP/1.1 413"), "unexpected response: {response}");
    let imported = json(&ok(&["sync-url", "--dir", b_dir.to_str().unwrap(),
        "--url", &format!("http://127.0.0.1:{port}"), "--token", "token-body-123456"]));
    assert_eq!(imported["imported"]["memories_merged"], 1);
    let _ = child.kill();
    let _ = child.wait();
}

// --- serve handles connections concurrently, so an idle client no longer blocks it ---

#[test]
fn serve_handles_connections_concurrently() {
    let sandbox = Sandbox::new("concurrent");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "concurrent", "--at", "1200"]);
    let a_key = key(&a_dir);
    ok(&["trust", "--dir", b_dir.to_str().unwrap(), "--device-id",
        a_key["device_id"].as_str().unwrap(), "--device-pubkey",
        a_key["device_pubkey"].as_str().unwrap(), "--at", "1300"]);
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let mut child = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
        .args(["serve", "--dir", a_dir.to_str().unwrap(), "--port", &port.to_string(),
            "--tokens", "client:token-concurrent-123456"])
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    // Hold an idle connection with the default 10s timeout.
    let idle = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    let started = std::time::Instant::now();
    let imported = json(&ok(&["sync-url", "--dir", b_dir.to_str().unwrap(),
        "--url", &format!("http://127.0.0.1:{port}"), "--token", "token-concurrent-123456"]));
    let elapsed = started.elapsed();
    assert_eq!(imported["imported"]["memories_merged"], 1);
    assert!(elapsed.as_secs() < 5, "request was serialized behind the idle connection: {elapsed:?}");
    drop(idle);
    let _ = child.kill();
    let _ = child.wait();
}

// --- Only one serve process may hold a node directory ---

#[test]
fn serve_takes_an_exclusive_node_lock() {
    let sandbox = Sandbox::new("node-lock");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let mut first = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
        .args(["serve", "--dir", dir.to_str().unwrap(), "--port", &port.to_string(),
            "--tokens", "client:token-lock-123456"])
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let other_port = probe.local_addr().unwrap().port();
    drop(probe);
    let (success, output) = node(&["serve", "--dir", dir.to_str().unwrap(),
        "--port", &other_port.to_string(), "--tokens", "client:token-lock-123456"]);
    assert!(!success, "second serve must be refused: {output}");
    assert!(output.contains("another process is serving"), "unexpected error: {output}");
    let _ = first.kill();
    let _ = first.wait();
    // After the first process exits the lock is released.
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let third_port = probe.local_addr().unwrap().port();
    drop(probe);
    let mut third = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
        .args(["serve", "--dir", dir.to_str().unwrap(), "--port", &third_port.to_string(),
            "--tokens", "client:token-lock-123456"])
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert!(third.try_wait().unwrap().is_none(), "serve did not start after the lock was released");
    let _ = third.kill();
    let _ = third.wait();
}

// --- The canonical HTTP audit payload does not embed the ephemeral port ---

#[test]
fn http_audit_payload_is_reproducible() {
    let sandbox = Sandbox::new("audit-repro");
    let base = sandbox.dir("base");
    init(&base, "1000");
    ok(&["add-memory", "--dir", base.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "reproducible", "--at", "1200"]);
    let a_key = key(&base);
    let b_dir = sandbox.dir("b");
    init(&b_dir, "1100");
    ok(&["trust", "--dir", b_dir.to_str().unwrap(), "--device-id",
        a_key["device_id"].as_str().unwrap(), "--device-pubkey",
        a_key["device_pubkey"].as_str().unwrap(), "--at", "1300"]);
    let mut hashes = Vec::new();
    for tag in ["one", "two"] {
        let copy = sandbox.dir(&format!("copy-{tag}"));
        let status = Command::new("cp").args(["-R", base.to_str().unwrap(), copy.to_str().unwrap()]).status().unwrap();
        assert!(status.success());
        let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = probe.local_addr().unwrap().port();
        drop(probe);
        let mut child = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
            .args(["serve", "--dir", copy.to_str().unwrap(), "--port", &port.to_string(),
                "--tokens", "client:token-repro-123456"])
            .spawn()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(500));
        ok(&["sync-url", "--dir", b_dir.to_str().unwrap(),
            "--url", &format!("http://127.0.0.1:{port}"), "--token", "token-repro-123456"]);
        let _ = child.kill();
        let _ = child.wait();
        hashes.push(json(&ok(&["verify", "--dir", copy.to_str().unwrap()]))["sha256"].as_str().unwrap().to_string());
    }
    assert_eq!(hashes[0], hashes[1], "HTTP audit payload must not include the ephemeral port");
}

// --- Other commands respect the directory lock held by serve ---

#[test]
fn commands_cannot_write_a_served_node() {
    let sandbox = Sandbox::new("served-lock");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let mut child = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
        .args(["serve", "--dir", dir.to_str().unwrap(), "--port", &port.to_string(),
            "--tokens", "client:token-served-123456"])
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let (success, output) = node(&["add-memory", "--dir", dir.to_str().unwrap(),
        "--memory-id", "mem-1", "--content", "blocked", "--at", "1200"]);
    assert!(!success, "add-memory against a served node must be refused: {output}");
    assert!(output.contains("another process is serving"), "unexpected error: {output}");
    // Read-only commands use the atomic snapshot and do not take the lock.
    assert_eq!(json(&ok(&["show", "--dir", dir.to_str().unwrap()]))["memories"], 0);
    assert_eq!(json(&ok(&["status", "--dir", dir.to_str().unwrap()]))["memories"], 0);
    let exported = sandbox.file("served.twpn");
    ok(&["export", "--dir", dir.to_str().unwrap(), "--out", exported.to_str().unwrap(),
        "--passphrase", "served-pass"]);
    ok(&["audit", "--dir", dir.to_str().unwrap()]);
    let _ = child.kill();
    let _ = child.wait();
    ok(&["add-memory", "--dir", dir.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "after stop", "--at", "1300"]);
    assert_eq!(json(&ok(&["show", "--dir", dir.to_str().unwrap()]))["memories"], 1);
}

// --- protocol introspection lists the wire contracts this node implements ---

#[test]
fn protocol_lists_wire_contracts() {
    let value = json(&ok(&["protocol"]));
    assert_eq!(value["state_format_version"], 5);
    assert_eq!(value["http_protocol_version"], 1);
    let handoffs: Vec<&str> = value["handoffs"].as_array().unwrap().iter().map(|item| item.as_str().unwrap()).collect();
    assert_eq!(handoffs, ["TWPH1", "TWPH2", "TWPH3"]);
    assert!(value["envelopes"].as_array().unwrap().iter().any(|item| item == "TWPN2"));
    assert!(value["features"].as_array().unwrap().iter().any(|item| item == "atomic-state-save"));
    assert!(value["capabilities"].as_array().unwrap().iter().any(|item| item == "file.write"));
}

// --- serve rejects an unsupported HTTP protocol version ---

#[test]
fn serve_rejects_unknown_protocol() {
    use std::io::{Read, Write};
    let sandbox = Sandbox::new("protocol-version");
    let a_dir = sandbox.dir("a");
    init(&a_dir, "1000");
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let mut child = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
        .args(["serve", "--dir", a_dir.to_str().unwrap(), "--port", &port.to_string(),
            "--tokens", "client:token-protocol-123456"])
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.write_all(b"GET /handoff HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer token-protocol-123456\r\nX-Traceweave-Protocol: 999\r\nConnection: close\r\n\r\n").unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    assert!(response.starts_with("HTTP/1.1 400"), "unexpected response: {response}");
    assert!(response.contains("unsupported http protocol version"));
    let _ = child.kill();
    let _ = child.wait();
}

// --- serve refuses connections beyond --max-connections ---

#[test]
fn serve_caps_concurrent_connections() {
    use std::io::{Read, Write};
    let sandbox = Sandbox::new("conn-cap");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "capped", "--at", "1200"]);
    let a_key = key(&a_dir);
    ok(&["trust", "--dir", b_dir.to_str().unwrap(), "--device-id",
        a_key["device_id"].as_str().unwrap(), "--device-pubkey",
        a_key["device_pubkey"].as_str().unwrap(), "--at", "1300"]);
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let mut child = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
        .args(["serve", "--dir", a_dir.to_str().unwrap(), "--port", &port.to_string(),
            "--tokens", "client:token-cap-123456", "--max-connections", "1",
            "--io-timeout-seconds", "1"])
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let idle = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(200));
    let mut second = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    second.write_all(b"GET /status HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer token-cap-123456\r\nConnection: close\r\n\r\n").unwrap();
    let mut response = String::new();
    second.read_to_string(&mut response).unwrap();
    assert!(response.starts_with("HTTP/1.1 503"), "unexpected response: {response}");
    drop(idle);
    drop(second);
    std::thread::sleep(std::time::Duration::from_millis(1300));
    let imported = json(&ok(&["sync-url", "--dir", b_dir.to_str().unwrap(),
        "--url", &format!("http://127.0.0.1:{port}"), "--token", "token-cap-123456"]));
    assert_eq!(imported["imported"]["memories_merged"], 1);
    let _ = child.kill();
    let _ = child.wait();
}

// --- Recovery can adopt a signed handoff, not only an encrypted envelope ---

#[test]
fn recovery_accepts_a_signed_handoff() {
    let sandbox = Sandbox::new("recover-handoff");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    let secret = "recovery-secret-for-handoff-test";
    ok(&["init", "--dir", a_dir.to_str().unwrap(), "--at", "1000", "--recovery-secret", secret]);
    ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "recover me", "--at", "1100"]);
    let handoff = sandbox.file("a.twph");
    ok(&["sign-handoff", "--dir", a_dir.to_str().unwrap(), "--out", handoff.to_str().unwrap(),
        "--at", "1200"]);
    ok(&["init", "--dir", b_dir.to_str().unwrap(), "--at", "2000", "--recovery-secret", secret]);
    let recovered = json(&ok(&["recover", "--dir", b_dir.to_str().unwrap(),
        "--in", handoff.to_str().unwrap(), "--revoke-others", "true", "--at", "3000"]));
    assert_eq!(recovered["memories"], 1);
    assert_eq!(recovered["devices_revoked"], 1);
    assert!(recovered["audit_entries"].as_u64().unwrap() >= 2, "recovery must keep the backup chain");
    assert_eq!(json(&ok(&["verify", "--dir", b_dir.to_str().unwrap()]))["ok"], true);
    let segment = sandbox.file("b.twas");
    ok(&["audit-export", "--dir", b_dir.to_str().unwrap(), "--out", segment.to_str().unwrap()]);
    assert_eq!(json(&ok(&["audit-verify", "--in", segment.to_str().unwrap()]))["chain_verified"], true);
    let late = sandbox.file("a-late.twph");
    ok(&["sign-handoff", "--dir", a_dir.to_str().unwrap(), "--out", late.to_str().unwrap(),
        "--at", "4000"]);
    let (success, output) = node(&["import-signed", "--dir", b_dir.to_str().unwrap(),
        "--in", late.to_str().unwrap()]);
    assert!(!success, "post-recovery handoff must be refused: {output}");
    assert!(output.contains("revoked"), "unexpected error: {output}");
}

// --- Recovery refuses a handoff whose signer is not in the backup's identity book ---

#[test]
fn recovery_refuses_an_unenrolled_signer() {
    let sandbox = Sandbox::new("recover-unenrolled");
    let b_dir = sandbox.dir("b");
    let secret = "recovery-secret-for-unenrolled-test";
    let state = portable_state_with_memory("mem-1", "foreign state");
    let handoff = sandbox.file("foreign.twph");
    std::fs::write(&handoff, make_signed_handoff(9, 3000, &state)).unwrap();
    ok(&["init", "--dir", b_dir.to_str().unwrap(), "--at", "2000", "--recovery-secret", secret]);
    let (success, output) = node(&["recover", "--dir", b_dir.to_str().unwrap(),
        "--in", handoff.to_str().unwrap(), "--at", "4000"]);
    assert!(!success, "recovery must refuse an unenrolled signer: {output}");
    assert!(output.contains("not an active device"), "unexpected error: {output}");
}

// --- A push can be sealed and is decrypted by serve's seal passphrase ---

#[test]
fn sealed_push_is_accepted() {
    let sandbox = Sandbox::new("sealed-push");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--memory-id", "mem-a",
        "--content", "served", "--at", "1200"]);
    let a_key = key(&a_dir);
    let b_key = key(&b_dir);
    for (dir, peer) in [(&b_dir, &a_key), (&a_dir, &b_key)] {
        ok(&["trust", "--dir", dir.to_str().unwrap(), "--device-id",
            peer["device_id"].as_str().unwrap(), "--device-pubkey",
            peer["device_pubkey"].as_str().unwrap(), "--at", "1300"]);
    }
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let token = format!("b:token-sealed-123456:{}", b_key["device_id"].as_str().unwrap());
    let mut child = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
        .args(["serve", "--dir", a_dir.to_str().unwrap(), "--port", &port.to_string(),
            "--tokens", &token, "--seal-passphrase", "seal-push-pass"])
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let pushed = json(&ok(&["sync-url", "--dir", b_dir.to_str().unwrap(),
        "--url", &format!("http://127.0.0.1:{port}"), "--token", "token-sealed-123456",
        "--passphrase", "seal-push-pass", "--push", "true"]));
    assert_eq!(pushed["pushed"], true);
    let (success, output) = node(&["sync-url", "--dir", b_dir.to_str().unwrap(),
        "--url", &format!("http://127.0.0.1:{port}"), "--token", "token-sealed-123456",
        "--passphrase", "wrong-push-pass", "--push", "true"]);
    assert!(!success, "wrong seal passphrase must fail: {output}");
    assert!(output.contains("wrong passphrase"), "unexpected error: {output}");
    let _ = child.kill();
    let _ = child.wait();
}

// --- sync-url reports an HTTP error instead of trying to import the error body ---

#[test]
fn sync_url_reports_http_errors() {
    let sandbox = Sandbox::new("sync-url-errors");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let mut child = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
        .args(["serve", "--dir", a_dir.to_str().unwrap(), "--port", &port.to_string(),
            "--tokens", "client:token-errors-123456"])
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let (success, output) = node(&["sync-url", "--dir", b_dir.to_str().unwrap(),
        "--url", &format!("http://127.0.0.1:{port}"), "--token", "wrong-token-123456"]);
    assert!(!success, "wrong token must fail: {output}");
    assert!(output.contains("handoff request rejected"), "unexpected error: {output}");
    assert!(output.contains("401"), "unexpected error: {output}");
    assert!(output.contains("unauthorized"), "unexpected error: {output}");
    assert!(!output.contains("{\"error\""), "error body should be unwrapped: {output}");
    let _ = child.kill();
    let _ = child.wait();
}

// --- Recovery can adopt a sealed handoff with the right passphrase ---

#[test]
fn recovery_accepts_a_sealed_handoff() {
    let sandbox = Sandbox::new("recover-sealed");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    let secret = "recovery-secret-for-sealed-test";
    ok(&["init", "--dir", a_dir.to_str().unwrap(), "--at", "1000", "--recovery-secret", secret]);
    ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "sealed recover", "--at", "1100"]);
    let handoff = sandbox.file("a.twph3");
    ok(&["seal-handoff", "--dir", a_dir.to_str().unwrap(), "--out", handoff.to_str().unwrap(),
        "--passphrase", "sealed-recover-pass", "--at", "1200"]);
    ok(&["init", "--dir", b_dir.to_str().unwrap(), "--at", "2000", "--recovery-secret", secret]);
    let (success, output) = node(&["recover", "--dir", b_dir.to_str().unwrap(),
        "--in", handoff.to_str().unwrap(), "--passphrase", "wrong-pass", "--at", "3000"]);
    assert!(!success, "wrong passphrase must fail: {output}");
    let recovered = json(&ok(&["recover", "--dir", b_dir.to_str().unwrap(),
        "--in", handoff.to_str().unwrap(), "--passphrase", "sealed-recover-pass",
        "--revoke-others", "true", "--at", "3000"]));
    assert_eq!(recovered["memories"], 1);
    assert_eq!(recovered["devices_revoked"], 1);
    assert_eq!(json(&ok(&["verify", "--dir", b_dir.to_str().unwrap()]))["ok"], true);
}

// --- status reports the substrate summary ---

#[test]
fn status_reports_substrate_summary() {
    let sandbox = Sandbox::new("status-summary");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    ok(&["add-memory", "--dir", dir.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "alive", "--at", "1100"]);
    ok(&["add-memory", "--dir", dir.to_str().unwrap(), "--memory-id", "mem-2",
        "--content", "gone", "--at", "1200"]);
    ok(&["delete-memory", "--dir", dir.to_str().unwrap(), "--memory-id", "mem-2", "--at", "1300"]);
    ok(&["policy-set", "--dir", dir.to_str().unwrap(), "--name", "require_signed_adapters",
        "--value", "true", "--reason", "test", "--at", "1400"]);
    let status = json(&ok(&["status", "--dir", dir.to_str().unwrap()]));
    assert_eq!(status["state_version"], 5);
    assert_eq!(status["tombstones"], 1);
    assert_eq!(status["policies"]["require_signed_adapters"], true);
    assert_eq!(status["active_devices"], 1);
    assert_eq!(status["revoked_devices"], 0);
}

// --- sync-url can pin the remote audit head before importing ---

#[test]
fn sync_url_pins_the_remote_audit_head() {
    let sandbox = Sandbox::new("remote-head");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "pinned", "--at", "1200"]);
    let a_key = key(&a_dir);
    ok(&["trust", "--dir", b_dir.to_str().unwrap(), "--device-id",
        a_key["device_id"].as_str().unwrap(), "--device-pubkey",
        a_key["device_pubkey"].as_str().unwrap(), "--at", "1300"]);
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let mut child = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
        .args(["serve", "--dir", a_dir.to_str().unwrap(), "--port", &port.to_string(),
            "--tokens", "client:token-head-123456"])
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let head = json(&ok(&["status", "--dir", a_dir.to_str().unwrap()]))["audit_head"]
        .as_str().unwrap().to_string();
    let (success, output) = node(&["sync-url", "--dir", b_dir.to_str().unwrap(),
        "--url", &format!("http://127.0.0.1:{port}"), "--token", "token-head-123456",
        "--expected-audit-head", &"1".repeat(64)]);
    assert!(!success, "wrong remote head must fail: {output}");
    assert!(output.contains("remote audit head mismatch"), "unexpected error: {output}");
    assert_eq!(json(&ok(&["show", "--dir", b_dir.to_str().unwrap()]))["memories"], 0);
    let head_after = json(&ok(&["status", "--dir", a_dir.to_str().unwrap()]))["audit_head"]
        .as_str().unwrap().to_string();
    assert_eq!(head_after, head, "a status probe must not change the audit head");
    let device = a_key["device_id"].as_str().unwrap().to_string();
    let (success, output) = node(&["sync-url", "--dir", b_dir.to_str().unwrap(),
        "--url", &format!("http://127.0.0.1:{port}"), "--token", "token-head-123456",
        "--expected-device-id", "node-wrong-device"]);
    assert!(!success, "wrong remote device must fail: {output}");
    assert!(output.contains("remote device mismatch"), "unexpected error: {output}");
    let imported = json(&ok(&["sync-url", "--dir", b_dir.to_str().unwrap(),
        "--url", &format!("http://127.0.0.1:{port}"), "--token", "token-head-123456",
        "--expected-audit-head", &head, "--expected-device-id", &device]));
    assert_eq!(imported["imported"]["memories_merged"], 1);
    let _ = child.kill();
    let _ = child.wait();
}

// --- Policy merge is true-wins in both directions ---

#[test]
fn policy_true_wins_in_both_directions() {
    let sandbox = Sandbox::new("policy-merge");
    let a = sandbox.dir("a");
    let b = sandbox.dir("b");
    init(&a, "1000");
    init(&b, "1100");
    ok(&["policy-set", "--dir", a.to_str().unwrap(), "--name", "require_signed_adapters",
        "--value", "true", "--reason", "test", "--at", "1200"]);
    ok(&["policy-set", "--dir", b.to_str().unwrap(), "--name", "require_signed_adapters",
        "--value", "false", "--reason", "test", "--at", "1300"]);
    let a_key = key(&a);
    let b_key = key(&b);
    for (dir, peer) in [(&b, &a_key), (&a, &b_key)] {
        ok(&["trust", "--dir", dir.to_str().unwrap(), "--device-id",
            peer["device_id"].as_str().unwrap(), "--device-pubkey",
            peer["device_pubkey"].as_str().unwrap(), "--at", "1400"]);
    }
    let from_a = sandbox.file("a.twph");
    ok(&["sign-handoff", "--dir", a.to_str().unwrap(), "--out", from_a.to_str().unwrap(), "--at", "1500"]);
    ok(&["import-signed", "--dir", b.to_str().unwrap(), "--in", from_a.to_str().unwrap()]);
    let from_b = sandbox.file("b.twph");
    ok(&["sign-handoff", "--dir", b.to_str().unwrap(), "--out", from_b.to_str().unwrap(), "--at", "1600"]);
    ok(&["import-signed", "--dir", a.to_str().unwrap(), "--in", from_b.to_str().unwrap()]);
    for dir in [&a, &b] {
        let status = json(&ok(&["status", "--dir", dir.to_str().unwrap()]));
        assert_eq!(status["policies"]["require_signed_adapters"], true);
    }
}

// --- Adapter allowlist entries travel with policy merge ---

#[test]
fn adapter_allowlists_merge_across_nodes() {
    let sandbox = Sandbox::new("allowlist-merge");
    let a = sandbox.dir("a");
    let b = sandbox.dir("b");
    init(&a, "1000");
    init(&b, "1100");
    ok(&["policy-set", "--dir", a.to_str().unwrap(), "--name", "allow_adapter.alpha",
        "--value", "true", "--reason", "test", "--at", "1200"]);
    ok(&["policy-set", "--dir", b.to_str().unwrap(), "--name", "allow_adapter.beta",
        "--value", "true", "--reason", "test", "--at", "1300"]);
    let a_key = key(&a);
    let b_key = key(&b);
    for (dir, peer) in [(&b, &a_key), (&a, &b_key)] {
        ok(&["trust", "--dir", dir.to_str().unwrap(), "--device-id",
            peer["device_id"].as_str().unwrap(), "--device-pubkey",
            peer["device_pubkey"].as_str().unwrap(), "--at", "1400"]);
    }
    let from_a = sandbox.file("a.twph");
    ok(&["sign-handoff", "--dir", a.to_str().unwrap(), "--out", from_a.to_str().unwrap(), "--at", "1500"]);
    ok(&["import-signed", "--dir", b.to_str().unwrap(), "--in", from_a.to_str().unwrap()]);
    let from_b = sandbox.file("b.twph");
    ok(&["sign-handoff", "--dir", b.to_str().unwrap(), "--out", from_b.to_str().unwrap(), "--at", "1600"]);
    ok(&["import-signed", "--dir", a.to_str().unwrap(), "--in", from_b.to_str().unwrap()]);
    for dir in [&a, &b] {
        let policies = json(&ok(&["status", "--dir", dir.to_str().unwrap()]))["policies"].clone();
        assert_eq!(policies["allow_adapter.alpha"], true);
        assert_eq!(policies["allow_adapter.beta"], true);
    }
}

// --- A traveling adapter deny overrides an allow ---

#[test]
fn adapter_denylist_overrides_allow_after_merge() {
    let sandbox = Sandbox::new("denylist-merge");
    let a = sandbox.dir("a");
    let b = sandbox.dir("b");
    init(&a, "1000");
    init(&b, "1100");
    std::fs::write(
        a.join("adapters.json"),
        r#"[{"id":"alpha","command":"/bin/echo","args":["{{content}}"]},{"id":"beta","command":"/bin/true"}]"#,
    )
    .unwrap();
    ok(&["policy-set", "--dir", a.to_str().unwrap(), "--name", "allow_adapter.alpha",
        "--value", "true", "--reason", "test", "--at", "1200"]);
    ok(&["policy-set", "--dir", b.to_str().unwrap(), "--name", "deny_adapter.alpha",
        "--value", "true", "--reason", "test", "--at", "1300"]);
    let a_key = key(&a);
    let b_key = key(&b);
    for (dir, peer) in [(&b, &a_key), (&a, &b_key)] {
        ok(&["trust", "--dir", dir.to_str().unwrap(), "--device-id",
            peer["device_id"].as_str().unwrap(), "--device-pubkey",
            peer["device_pubkey"].as_str().unwrap(), "--at", "1400"]);
    }
    let from_b = sandbox.file("b.twph");
    ok(&["sign-handoff", "--dir", b.to_str().unwrap(), "--out", from_b.to_str().unwrap(), "--at", "1500"]);
    ok(&["import-signed", "--dir", a.to_str().unwrap(), "--in", from_b.to_str().unwrap()]);
    let caps = json(&ok(&["capabilities", "--dir", a.to_str().unwrap()]));
    let ids: Vec<&str> = caps["capabilities"].as_array().unwrap().iter()
        .map(|entry| entry["id"].as_str().unwrap()).collect();
    assert!(!ids.contains(&"alpha"), "denied adapter must stay hidden");
    assert!(!ids.contains(&"beta"), "allowlist still restricts other adapters");
}

// --- policy-unset removes a local deny so a denied adapter can return ---

#[test]
fn policy_unset_removes_a_local_deny() {
    let sandbox = Sandbox::new("policy-unset");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    std::fs::write(
        dir.join("adapters.json"),
        r#"[{"id":"alpha","command":"/bin/echo","args":["{{content}}"]}]"#,
    )
    .unwrap();
    ok(&["policy-set", "--dir", dir.to_str().unwrap(), "--name", "allow_adapter.alpha",
        "--value", "true", "--reason", "test", "--at", "1100"]);
    ok(&["policy-set", "--dir", dir.to_str().unwrap(), "--name", "deny_adapter.alpha",
        "--value", "true", "--reason", "test", "--at", "1200"]);
    let hidden = json(&ok(&["capabilities", "--dir", dir.to_str().unwrap()]));
    assert!(!hidden["capabilities"].as_array().unwrap().iter().any(|c| c["id"] == "alpha"));
    let unset = json(&ok(&["policy-unset", "--dir", dir.to_str().unwrap(),
        "--name", "deny_adapter.alpha", "--reason", "test", "--at", "1300"]));
    assert_eq!(unset["removed"], true);
    let visible = json(&ok(&["capabilities", "--dir", dir.to_str().unwrap()]));
    assert!(visible["capabilities"].as_array().unwrap().iter().any(|c| c["id"] == "alpha"));
    let status = json(&ok(&["status", "--dir", dir.to_str().unwrap()]));
    assert!(status["policies"].get("deny_adapter.alpha").is_none());
    let history = json(&ok(&["policy-history", "--dir", dir.to_str().unwrap()]));
    assert!(history["history"].as_array().unwrap().iter().any(|entry| entry["unset"] == true));
}

// --- A policy unset tombstone survives a later merge of the true policy ---

#[test]
fn policy_unset_tombstone_survives_merge() {
    let sandbox = Sandbox::new("unset-tombstone");
    let a = sandbox.dir("a");
    let b = sandbox.dir("b");
    init(&a, "1000");
    init(&b, "1100");
    std::fs::write(
        a.join("adapters.json"),
        r#"[{"id":"alpha","command":"/bin/echo","args":["{{content}}"]}]"#,
    )
    .unwrap();
    ok(&["policy-set", "--dir", a.to_str().unwrap(), "--name", "deny_adapter.alpha",
        "--value", "true", "--reason", "test", "--at", "1200"]);
    ok(&["policy-set", "--dir", b.to_str().unwrap(), "--name", "deny_adapter.alpha",
        "--value", "true", "--reason", "test", "--at", "1300"]);
    ok(&["policy-unset", "--dir", b.to_str().unwrap(), "--name", "deny_adapter.alpha",
        "--reason", "test", "--at", "1400"]);
    let a_key = key(&a);
    let b_key = key(&b);
    for (dir, peer) in [(&b, &a_key), (&a, &b_key)] {
        ok(&["trust", "--dir", dir.to_str().unwrap(), "--device-id",
            peer["device_id"].as_str().unwrap(), "--device-pubkey",
            peer["device_pubkey"].as_str().unwrap(), "--at", "1500"]);
    }
    let from_b = sandbox.file("b.twph");
    ok(&["sign-handoff", "--dir", b.to_str().unwrap(), "--out", from_b.to_str().unwrap(), "--at", "1600"]);
    ok(&["import-signed", "--dir", a.to_str().unwrap(), "--in", from_b.to_str().unwrap()]);
    let policies = json(&ok(&["status", "--dir", a.to_str().unwrap()]))["policies"].clone();
    assert!(policies.get("deny_adapter.alpha").is_none(), "the deny must be removed");
    assert_eq!(policies["policy_unset.deny_adapter.alpha"], true);
    let caps = json(&ok(&["capabilities", "--dir", a.to_str().unwrap()]));
    assert!(caps["capabilities"].as_array().unwrap().iter().any(|c| c["id"] == "alpha"));
}

// --- policy-show summarizes the effective adapter sets ---

#[test]
fn policy_show_summarizes_adapter_sets() {
    let sandbox = Sandbox::new("policy-show");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    ok(&["policy-set", "--dir", dir.to_str().unwrap(), "--name", "allow_adapter.alpha",
        "--value", "true", "--reason", "test", "--at", "1100"]);
    ok(&["policy-set", "--dir", dir.to_str().unwrap(), "--name", "deny_adapter.beta",
        "--value", "true", "--reason", "test", "--at", "1200"]);
    let show = json(&ok(&["policy-show", "--dir", dir.to_str().unwrap()]));
    assert_eq!(show["adapter_allow"], serde_json::json!(["alpha"]));
    assert_eq!(show["adapter_deny"], serde_json::json!(["beta"]));
}

// --- status surfaces effects that need reconciliation ---

#[test]
fn status_counts_effects_needing_reconciliation() {
    let sandbox = Sandbox::new("status-effects");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    ok(&["add-task", "--dir", dir.to_str().unwrap(), "--task-id", "task-1",
        "--goal", "effect", "--steps", "file.write:note.md", "--at", "1100"]);
    ok(&["authorize", "--dir", dir.to_str().unwrap(), "--task", "task-1",
        "--capability", "file.write", "--scope", "note.md", "--at", "1200"]);
    let (success, _) = node(&["effect-execute", "--dir", dir.to_str().unwrap(),
        "--task", "task-1", "--operation", "write-note", "--capability", "file.write",
        "--scope", "note.md", "--content", "x", "--crash-after-write", "true", "--at", "1300"]);
    assert!(!success, "the simulated crash must fail the command");
    let status = json(&ok(&["status", "--dir", dir.to_str().unwrap()]));
    assert_eq!(status["effects_needing_reconciliation"], 1);
    assert_eq!(status["retryable_effects"], 0);
    assert_eq!(status["pending_tasks"][0]["task_id"], "task-1");
    assert_eq!(status["pending_tasks"][0]["effects_needing_reconciliation"][0], "write-note");
    let compact = json(&ok(&["status", "--dir", dir.to_str().unwrap(), "--pending-only", "true"]));
    assert_eq!(compact["pending_tasks"][0]["task_id"], "task-1");
    assert_eq!(compact["policies_sha256"].as_str().unwrap().len(), 64);
    assert!(compact.get("memories").is_none());
}

// --- /status?pending_only=1 returns the compact reconciliation view ---

#[test]
fn serve_status_supports_pending_only() {
    use std::io::{Read, Write};
    let sandbox = Sandbox::new("serve-pending");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    ok(&["add-task", "--dir", dir.to_str().unwrap(), "--task-id", "task-1",
        "--goal", "effect", "--steps", "file.write:note.md", "--at", "1100"]);
    ok(&["authorize", "--dir", dir.to_str().unwrap(), "--task", "task-1",
        "--capability", "file.write", "--scope", "note.md", "--at", "1200"]);
    let _ = node(&["effect-execute", "--dir", dir.to_str().unwrap(),
        "--task", "task-1", "--operation", "write-note", "--capability", "file.write",
        "--scope", "note.md", "--content", "x", "--crash-after-write", "true", "--at", "1300"]);
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let mut child = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
        .args(["serve", "--dir", dir.to_str().unwrap(), "--port", &port.to_string(),
            "--tokens", "client:token-pending-123456"])
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.write_all(b"GET /status?pending_only=1 HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer token-pending-123456\r\nConnection: close\r\n\r\n").unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).unwrap();
    let header = String::from_utf8_lossy(&response).to_string();
    assert!(header.contains("Cache-Control: no-store"), "missing cache header");
    assert!(header.contains("X-Content-Type-Options: nosniff"), "missing nosniff header");
    let split = response.windows(4).position(|window| window == b"\r\n\r\n").unwrap();
    let value: serde_json::Value = serde_json::from_slice(&response[split + 4..]).unwrap();
    assert_eq!(value["pending_only"], true);
    assert_eq!(value["policies_sha256"].as_str().unwrap().len(), 64);
    let mut full = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    full.write_all(b"GET /status HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer token-pending-123456\r\nConnection: close\r\n\r\n").unwrap();
    let mut full_response = Vec::new();
    full.read_to_end(&mut full_response).unwrap();
    let full_split = full_response.windows(4).position(|window| window == b"\r\n\r\n").unwrap();
    let full_value: serde_json::Value = serde_json::from_slice(&full_response[full_split + 4..]).unwrap();
    assert_eq!(full_value["device_fingerprint"].as_str().unwrap().len(), 64);
    assert_eq!(full_value["identity_fingerprint"].as_str().unwrap().len(), 64);
    assert_eq!(full_value["state_sha256"].as_str().unwrap().len(), 64);
    let shown = json(&ok(&["show", "--dir", dir.to_str().unwrap()]));
    assert_eq!(full_value["state_sha256"], shown["state_sha256"]);
    assert_eq!(value["pending_tasks"][0]["task_id"], "task-1");
    assert_eq!(value["effects_needing_reconciliation"], 1);
    let _ = child.kill();
    let _ = child.wait();
}

// --- /protocol advertises the wire contracts without a node directory ---

#[test]
fn serve_protocol_endpoint() {
    use std::io::{Read, Write};
    let sandbox = Sandbox::new("serve-protocol");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let mut child = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
        .args(["serve", "--dir", dir.to_str().unwrap(), "--port", &port.to_string(),
            "--tokens", "client:token-protocol-123456"])
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.write_all(b"GET /protocol HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer token-protocol-123456\r\nConnection: close\r\n\r\n").unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).unwrap();
    let split = response.windows(4).position(|window| window == b"\r\n\r\n").unwrap();
    let value: serde_json::Value = serde_json::from_slice(&response[split + 4..]).unwrap();
    assert_eq!(value["state_format_version"], 5);
    assert_eq!(value["http_protocol_version"], 1);
    assert_eq!(value["handoffs"], serde_json::json!(["TWPH1", "TWPH2", "TWPH3"]));
    assert!(value["trust_pins"].as_array().unwrap().iter().any(|pin| pin == "policies_sha256"));
    assert!(value["http_response_headers"].as_array().unwrap().iter().any(|h| h == "Cache-Control: no-store"));
    let _ = child.kill();
    let _ = child.wait();
}

// --- sync-url can verify the peer's protocol before pulling ---

#[test]
fn sync_url_checks_protocol() {
    let sandbox = Sandbox::new("sync-protocol");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "protocol checked", "--at", "1200"]);
    let a_key = key(&a_dir);
    ok(&["trust", "--dir", b_dir.to_str().unwrap(), "--device-id",
        a_key["device_id"].as_str().unwrap(), "--device-pubkey",
        a_key["device_pubkey"].as_str().unwrap(), "--at", "1300"]);
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let mut child = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
        .args(["serve", "--dir", a_dir.to_str().unwrap(), "--port", &port.to_string(),
            "--tokens", "client:token-proto-123456"])
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let imported = json(&ok(&["sync-url", "--dir", b_dir.to_str().unwrap(),
        "--url", &format!("http://127.0.0.1:{port}"), "--token", "token-proto-123456",
        "--check-protocol", "true"]));
    assert_eq!(imported["imported"]["memories_merged"], 1);
    let _ = child.kill();
    let _ = child.wait();
}

// --- status separates the device key fingerprint from the identity root ---

#[test]
fn status_separates_device_and_identity_fingerprints() {
    let sandbox = Sandbox::new("status-fingerprints");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    let status = json(&ok(&["status", "--dir", dir.to_str().unwrap()]));
    let key = key(&dir);
    assert_eq!(status["device_fingerprint"].as_str().unwrap(), key["device_fingerprint"].as_str().unwrap());
    assert_eq!(status["identity_fingerprint"].as_str().unwrap().len(), 64);
    assert_eq!(status["policies_sha256"].as_str().unwrap().len(), 64);
    assert_eq!(status["state_sha256"].as_str().unwrap().len(), 64);
    let shown = json(&ok(&["show", "--dir", dir.to_str().unwrap()]));
    assert_eq!(status["state_sha256"], shown["state_sha256"]);
    assert_ne!(status["device_fingerprint"], status["identity_fingerprint"]);
}

// --- preview-import reports whether the source shares the local identity root ---

#[test]
fn preview_import_reports_identity_match() {
    let sandbox = Sandbox::new("preview-identity");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    let secret = "shared-recovery-secret-for-preview";
    ok(&["init", "--dir", a_dir.to_str().unwrap(), "--at", "1000", "--recovery-secret", secret]);
    ok(&["init", "--dir", b_dir.to_str().unwrap(), "--at", "1100", "--recovery-secret", secret]);
    ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "same root", "--at", "1200"]);
    let envelope = sandbox.file("a.twpn");
    ok(&["export", "--dir", a_dir.to_str().unwrap(), "--out", envelope.to_str().unwrap(),
        "--passphrase", "preview"]);
    let preview = json(&ok(&["preview-import", "--dir", b_dir.to_str().unwrap(),
        "--in", envelope.to_str().unwrap(), "--passphrase", "preview"]));
    assert_eq!(preview["identity_matches"], true);
    assert_eq!(preview["memories_new"], serde_json::json!(["mem-1"]));
}

// --- sync-url pins the remote identity root ---

#[test]
fn sync_url_pins_the_remote_identity() {
    let sandbox = Sandbox::new("sync-identity");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "pinned root", "--at", "1200"]);
    let identity = json(&ok(&["status", "--dir", a_dir.to_str().unwrap()]))["identity_fingerprint"]
        .as_str()
        .unwrap()
        .to_string();
    let a_key = key(&a_dir);
    ok(&["trust", "--dir", b_dir.to_str().unwrap(), "--device-id",
        a_key["device_id"].as_str().unwrap(), "--device-pubkey",
        a_key["device_pubkey"].as_str().unwrap(), "--at", "1300"]);
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let mut child = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
        .args(["serve", "--dir", a_dir.to_str().unwrap(), "--port", &port.to_string(),
            "--tokens", "client:token-ident-123456"])
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let url = format!("http://127.0.0.1:{port}");
    let (wrong_ok, _) = node(&["sync-url", "--dir", b_dir.to_str().unwrap(), "--url", &url,
        "--token", "token-ident-123456", "--expected-identity", &"0".repeat(64)]);
    assert!(!wrong_ok);
    let imported = json(&ok(&["sync-url", "--dir", b_dir.to_str().unwrap(), "--url", &url,
        "--token", "token-ident-123456", "--expected-identity", &identity]));
    assert_eq!(imported["imported"]["memories_merged"], 1);
    let _ = child.kill();
    let _ = child.wait();
}

// --- sync-url reads all pins from one JSON file ---

#[test]
fn sync_url_reads_pins_from_a_file() {
    let sandbox = Sandbox::new("sync-pin-file");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "pin file", "--at", "1200"]);
    let status = json(&ok(&["status", "--dir", a_dir.to_str().unwrap()]));
    let identity = status["identity_fingerprint"].as_str().unwrap().to_string();
    let head = status["audit_head"].as_str().unwrap().to_string();
    let state_hash = status["state_sha256"].as_str().unwrap().to_string();
    let a_key = key(&a_dir);
    ok(&["trust", "--dir", b_dir.to_str().unwrap(), "--device-id",
        a_key["device_id"].as_str().unwrap(), "--device-pubkey",
        a_key["device_pubkey"].as_str().unwrap(), "--at", "1300"]);
    let pin = sandbox.file("pin.json");
    std::fs::write(
        &pin,
        serde_json::json!({
            "expected_device_id": a_key["device_id"],
            "expected_identity": identity,
            "expected_audit_head": head,
            "expected_state_sha256": state_hash,
        })
        .to_string(),
    )
    .unwrap();
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let mut child = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
        .args(["serve", "--dir", a_dir.to_str().unwrap(), "--port", &port.to_string(),
            "--tokens", "client:token-pinfile-123456"])
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let imported = json(&ok(&["sync-url", "--dir", b_dir.to_str().unwrap(),
        "--url", &format!("http://127.0.0.1:{port}"), "--token", "token-pinfile-123456",
        "--pin-file", pin.to_str().unwrap()]));
    assert_eq!(imported["imported"]["memories_merged"], 1);
    let _ = child.kill();
    let _ = child.wait();
}

// --- pin files are validated before any network access ---

#[test]
fn sync_url_rejects_bad_pin_files() {
    let sandbox = Sandbox::new("sync-pin-bad");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    let unknown = sandbox.file("unknown.json");
    std::fs::write(&unknown, r#"{"expected_device_id": 1}"#).unwrap();
    let (ok, _) = node(&["sync-url", "--dir", dir.to_str().unwrap(),
        "--url", "http://127.0.0.1:1", "--token", "token-pinbad-123456",
        "--pin-file", unknown.to_str().unwrap()]);
    assert!(!ok, "non-string pin must be rejected");
    let unknown_key = sandbox.file("unknown-key.json");
    std::fs::write(&unknown_key, r#"{"surprise": "x"}"#).unwrap();
    let (ok, _) = node(&["sync-url", "--dir", dir.to_str().unwrap(),
        "--url", "http://127.0.0.1:1", "--token", "token-pinbad-123456",
        "--pin-file", unknown_key.to_str().unwrap()]);
    assert!(!ok, "unknown pin key must be rejected");
    let bad_identity = sandbox.file("bad-identity.json");
    std::fs::write(&bad_identity, r#"{"expected_identity": "not-hex"}"#).unwrap();
    let (ok, _) = node(&["sync-url", "--dir", dir.to_str().unwrap(),
        "--url", "http://127.0.0.1:1", "--token", "token-pinbad-123456",
        "--pin-file", bad_identity.to_str().unwrap()]);
    assert!(!ok, "malformed identity pin must be rejected");
}

// --- pin files accept version 1 and reject other versions ---

#[test]
fn sync_url_checks_the_pin_file_version() {
    let sandbox = Sandbox::new("sync-pin-version");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    let good = sandbox.file("good.json");
    std::fs::write(&good, r#"{"version": 1, "expected_device_id": "node-x"}"#).unwrap();
    let (_, output) = node(&["sync-url", "--dir", dir.to_str().unwrap(),
        "--url", "http://127.0.0.1:1", "--token", "token-pinver-123456",
        "--pin-file", good.to_str().unwrap()]);
    assert!(!output.contains("pin version"), "version 1 must pass validation: {output}");
    let bad = sandbox.file("bad.json");
    std::fs::write(&bad, r#"{"version": 2, "expected_device_id": "node-x"}"#).unwrap();
    let (ok, _) = node(&["sync-url", "--dir", dir.to_str().unwrap(),
        "--url", "http://127.0.0.1:1", "--token", "token-pinver-123456",
        "--pin-file", bad.to_str().unwrap()]);
    assert!(!ok, "version 2 must be rejected");
}

// --- handoff timestamps are checked for future and stale values ---

#[test]
fn import_signed_checks_handoff_timestamps() {
    let sandbox = Sandbox::new("signed-freshness");
    let node_dir = sandbox.dir("node");
    init(&node_dir, "1000");
    ok(&["trust", "--dir", node_dir.to_str().unwrap(),
        "--device-id", "android-1", "--device-pubkey", &hex(&fake_device_spki(9)), "--at", "2000"]);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let state = portable_state_with_memory("mem-1", "timestamped");

    let future = sandbox.file("future.twph");
    std::fs::write(&future, make_signed_handoff(9, now + 600_000, &state)).unwrap();
    let (success, output) = node(&["import-signed", "--dir", node_dir.to_str().unwrap(),
        "--in", future.to_str().unwrap()]);
    assert!(!success, "future handoff must fail: {output}");
    assert!(output.contains("future"), "unexpected error: {output}");

    let old = sandbox.file("old.twph");
    std::fs::write(&old, make_signed_handoff(9, now - 600_000, &state)).unwrap();
    let (success, output) = node(&["import-signed", "--dir", node_dir.to_str().unwrap(),
        "--in", old.to_str().unwrap(), "--max-age-ms", "1000"]);
    assert!(!success, "stale handoff must fail: {output}");
    assert!(output.contains("too old"), "unexpected error: {output}");
    assert_eq!(json(&ok(&["show", "--dir", node_dir.to_str().unwrap()]))["memories"], 0);
}

// --- pin files can carry max_age_ms ---

#[test]
fn sync_url_accepts_max_age_in_pin_files() {
    let sandbox = Sandbox::new("sync-pin-age");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    let good = sandbox.file("good.json");
    std::fs::write(&good, r#"{"version": 1, "max_age_ms": 60000}"#).unwrap();
    let (_, output) = node(&["sync-url", "--dir", dir.to_str().unwrap(),
        "--url", "http://127.0.0.1:1", "--token", "token-pinage-123456",
        "--pin-file", good.to_str().unwrap()]);
    assert!(!output.contains("pin"), "max_age_ms must be accepted: {output}");
    let bad = sandbox.file("bad.json");
    std::fs::write(&bad, r#"{"max_age_ms": 0}"#).unwrap();
    let (ok, output) = node(&["sync-url", "--dir", dir.to_str().unwrap(),
        "--url", "http://127.0.0.1:1", "--token", "token-pinage-123456",
        "--pin-file", bad.to_str().unwrap()]);
    assert!(!ok);
    assert!(output.contains("positive integer"), "unexpected error: {output}");
}

// --- the troubleshooting table documents errors the binary actually emits ---

#[test]
fn troubleshooting_table_matches_emitted_errors() {
    let readme = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/README.md")).unwrap();
    let sandbox = Sandbox::new("docs-errors");
    let node_dir = sandbox.dir("node");
    init(&node_dir, "1000");

    let bad_pin = sandbox.file("bad-pin.json");
    std::fs::write(&bad_pin, r#"{"version": 2}"#).unwrap();
    let (_, output) = node(&["sync-url", "--dir", node_dir.to_str().unwrap(),
        "--url", "http://127.0.0.1:1", "--token", "token-docs-1234567890",
        "--pin-file", bad_pin.to_str().unwrap()]);
    assert!(output.contains("pin version must be 1"), "unexpected: {output}");
    assert!(readme.contains("pin version must be 1"));

    let state = portable_state_with_memory("mem-1", "docs");
    let handoff = sandbox.file("stranger.twph");
    std::fs::write(&handoff, make_signed_handoff(11, 4000, &state)).unwrap();
    let (_, output) = node(&["import-signed", "--dir", node_dir.to_str().unwrap(),
        "--in", handoff.to_str().unwrap()]);
    assert!(output.contains("not enrolled"), "unexpected: {output}");
    assert!(readme.contains("handoff device is not enrolled"));

    let unknown = sandbox.file("unknown.json");
    std::fs::write(&unknown, r#"{"surprise": "x"}"#).unwrap();
    let (_, output) = node(&["sync-url", "--dir", node_dir.to_str().unwrap(),
        "--url", "http://127.0.0.1:1", "--token", "token-docs-1234567890",
        "--pin-file", unknown.to_str().unwrap()]);
    assert!(output.contains("unknown pin key"), "unexpected: {output}");
    assert!(readme.contains("unknown pin key"));

    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let mut child = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
        .args(["serve", "--dir", node_dir.to_str().unwrap(), "--port", &port.to_string(),
            "--tokens", "client:token-docs-1234567890"])
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let (_, output) = node(&["add-memory", "--dir", node_dir.to_str().unwrap(),
        "--memory-id", "mem-locked", "--content", "x", "--at", "2000"]);
    assert!(output.contains("another process is serving this node"), "unexpected: {output}");
    assert!(readme.contains("another process is serving this node"));
    let _ = child.kill();
    let _ = child.wait();
}

// --- sync-url pins the remote policy digest ---

#[test]
fn sync_url_pins_the_remote_policies() {
    let sandbox = Sandbox::new("sync-policies");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&["policy-set", "--dir", a_dir.to_str().unwrap(), "--name", "allow_adapter.alpha",
        "--value", "true", "--reason", "test", "--at", "1200"]);
    ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "policy pinned", "--at", "1210"]);
    let digest = json(&ok(&["status", "--dir", a_dir.to_str().unwrap()]))["policies_sha256"]
        .as_str()
        .unwrap()
        .to_string();
    let a_key = key(&a_dir);
    ok(&["trust", "--dir", b_dir.to_str().unwrap(), "--device-id",
        a_key["device_id"].as_str().unwrap(), "--device-pubkey",
        a_key["device_pubkey"].as_str().unwrap(), "--at", "1300"]);
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let mut child = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
        .args(["serve", "--dir", a_dir.to_str().unwrap(), "--port", &port.to_string(),
            "--tokens", "client:token-policy-123456"])
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let url = format!("http://127.0.0.1:{port}");
    let (success, output) = node(&["sync-url", "--dir", b_dir.to_str().unwrap(), "--url", &url,
        "--token", "token-policy-123456", "--expected-policies-sha256", &"0".repeat(64)]);
    assert!(!success);
    assert!(output.contains("remote policies mismatch"), "unexpected: {output}");
    let imported = json(&ok(&["sync-url", "--dir", b_dir.to_str().unwrap(), "--url", &url,
        "--token", "token-policy-123456", "--expected-policies-sha256", &digest]));
    assert_eq!(imported["imported"]["memories_merged"], 1);
    let _ = child.kill();
    let _ = child.wait();
}

// --- import-signed can pin the incoming policy digest ---

#[test]
fn import_signed_checks_the_policy_digest() {
    let sandbox = Sandbox::new("signed-policies");
    let node_dir = sandbox.dir("node");
    init(&node_dir, "1000");
    ok(&["trust", "--dir", node_dir.to_str().unwrap(),
        "--device-id", "android-1", "--device-pubkey", &hex(&fake_device_spki(9)), "--at", "2000"]);
    let digest = json(&ok(&["status", "--dir", node_dir.to_str().unwrap()]))["policies_sha256"]
        .as_str()
        .unwrap()
        .to_string();
    let state = portable_state_with_memory("mem-1", "policies");
    let handoff = sandbox.file("handoff.twph");
    std::fs::write(&handoff, make_signed_handoff(9, 4000, &state)).unwrap();
    let (success, output) = node(&["import-signed", "--dir", node_dir.to_str().unwrap(),
        "--in", handoff.to_str().unwrap(), "--expected-policies-sha256", &"0".repeat(64)]);
    assert!(!success);
    assert!(output.contains("policies mismatch"), "unexpected: {output}");
    let imported = json(&ok(&["import-signed", "--dir", node_dir.to_str().unwrap(),
        "--in", handoff.to_str().unwrap(), "--expected-policies-sha256", &digest]));
    assert_eq!(imported["memories_merged"], 1);
}

// --- import-signed can pin the signer's public key ---

#[test]
fn import_signed_checks_the_device_public_key() {
    let sandbox = Sandbox::new("signed-device-key");
    let node_dir = sandbox.dir("node");
    init(&node_dir, "1000");
    ok(&["trust", "--dir", node_dir.to_str().unwrap(),
        "--device-id", "android-1", "--device-pubkey", &hex(&fake_device_spki(9)), "--at", "2000"]);
    let state = portable_state_with_memory("mem-1", "key pinned");
    let handoff = sandbox.file("handoff.twph");
    std::fs::write(&handoff, make_signed_handoff(9, 4000, &state)).unwrap();
    let (success, output) = node(&["import-signed", "--dir", node_dir.to_str().unwrap(),
        "--in", handoff.to_str().unwrap(), "--expected-device-pubkey", &hex(&fake_device_spki(11))]);
    assert!(!success);
    assert!(output.contains("device key mismatch"), "unexpected: {output}");
    let imported = json(&ok(&["import-signed", "--dir", node_dir.to_str().unwrap(),
        "--in", handoff.to_str().unwrap(), "--expected-device-pubkey", &hex(&fake_device_spki(9))]));
    assert_eq!(imported["memories_merged"], 1);
}

// --- GET /handoff is recorded in http-audit but does not advance the canonical chain ---

#[test]
fn handoff_get_does_not_advance_the_audit_head() {
    use std::io::{Read, Write};
    let sandbox = Sandbox::new("handoff-head");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    ok(&["add-memory", "--dir", dir.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "head", "--at", "1100"]);
    let head = json(&ok(&["status", "--dir", dir.to_str().unwrap()]))["audit_head"]
        .as_str()
        .unwrap()
        .to_string();
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let mut child = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
        .args(["serve", "--dir", dir.to_str().unwrap(), "--port", &port.to_string(),
            "--tokens", "client:token-head-1234567890"])
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.write_all(b"GET /handoff HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer token-head-1234567890\r\nConnection: close\r\n\r\n").unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).unwrap();
    assert!(response.starts_with(b"HTTP/1.1 200"), "handoff GET must succeed");
    let after = json(&ok(&["status", "--dir", dir.to_str().unwrap()]));
    assert_eq!(after["audit_head"], head);
    let audit: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join("http-audit.json")).unwrap()).unwrap();
    assert_eq!(audit[0]["path"], "/handoff");
    assert_eq!(audit[0]["state_audit_head"].as_str().unwrap().len(), 64);
    let _ = child.kill();
    let _ = child.wait();
}

// --- preview-import understands signed handoffs and names the signer ---

#[test]
fn preview_import_reads_a_signed_handoff() {
    let sandbox = Sandbox::new("preview-signed");
    let node_dir = sandbox.dir("node");
    init(&node_dir, "1000");
    ok(&["trust", "--dir", node_dir.to_str().unwrap(),
        "--device-id", "android-1", "--device-pubkey", &hex(&fake_device_spki(9)), "--at", "2000"]);
    let state = portable_state_with_memory("mem-1", "preview signed");
    let handoff = sandbox.file("handoff.twph");
    std::fs::write(&handoff, make_signed_handoff(9, 4000, &state)).unwrap();
    let preview = json(&ok(&["preview-import", "--dir", node_dir.to_str().unwrap(),
        "--in", handoff.to_str().unwrap()]));
    assert_eq!(preview["signed"], true);
    assert_eq!(preview["signed_at"], 4000);
    assert_eq!(preview["signer_device_id"], "android-1");
    assert_eq!(preview["signer_status"], "active");
    assert_eq!(preview["signer_would_be_refused"], false);
    assert_eq!(preview["memories_new"], serde_json::json!(["mem-1"]));
    assert_eq!(json(&ok(&["show", "--dir", node_dir.to_str().unwrap()]))["memories"], 0);
    ok(&["preview-import", "--dir", node_dir.to_str().unwrap(),
        "--in", handoff.to_str().unwrap(), "--require-active-signer", "true"]);

    // Revoked signers are flagged in the preview.
    ok(&["revoke", "--dir", node_dir.to_str().unwrap(), "--device-id", "android-1",
        "--reason", "test", "--at", "3000"]);
    let later = sandbox.file("later.twph");
    std::fs::write(&later, make_signed_handoff(9, 4000, &state)).unwrap();
    let preview = json(&ok(&["preview-import", "--dir", node_dir.to_str().unwrap(),
        "--in", later.to_str().unwrap()]));
    assert_eq!(preview["signer_status"], "revoked");
    assert_eq!(preview["signer_would_be_refused"], true);
    let (success, output) = node(&["preview-import", "--dir", node_dir.to_str().unwrap(),
        "--in", later.to_str().unwrap(), "--require-active-signer", "true"]);
    assert!(!success);
    assert!(output.contains("not active"), "unexpected: {output}");
    let before = sandbox.file("before.twph");
    std::fs::write(&before, make_signed_handoff(9, 2500, &state)).unwrap();
    let preview = json(&ok(&["preview-import", "--dir", node_dir.to_str().unwrap(),
        "--in", before.to_str().unwrap()]));
    assert_eq!(preview["signer_status"], "revoked_before_signed_at");
    assert_eq!(preview["signer_would_be_refused"], false);
}

// --- TWPH3 layout: Argon2id sealing with the header bound as AAD ---

fn make_sealed_handoff_argon2(seed: u8, passphrase: &str, signed_at: i64, state: &[u8]) -> Vec<u8> {
    use aes_gcm::aead::{Aead, KeyInit, Payload};
    use aes_gcm::{Aes256Gcm, Nonce};
    use argon2::{Algorithm, Argon2, Params, Version};
    use p256::ecdsa::signature::Signer;

    let key_signing = fake_device_signing_key(seed);
    let mut message = b"traceweave-portable-handoff-v1".to_vec();
    message.extend_from_slice(&signed_at.to_be_bytes());
    message.extend_from_slice(state);
    let signature: p256::ecdsa::Signature = key_signing.sign(&message);
    let signature = signature.to_der().as_bytes().to_vec();
    let spki = fake_device_spki(seed);

    let salt = [7u8; 16];
    let nonce = [9u8; 12];
    let mut header = Vec::new();
    header.extend_from_slice(b"TWPH3");
    header.extend_from_slice(&signed_at.to_be_bytes());
    header.extend_from_slice(&(spki.len() as u32).to_be_bytes());
    header.extend_from_slice(&spki);
    header.extend_from_slice(&(signature.len() as u32).to_be_bytes());
    header.extend_from_slice(&signature);
    header.extend_from_slice(&16u16.to_be_bytes());
    header.extend_from_slice(&salt);
    header.extend_from_slice(&12u16.to_be_bytes());
    header.extend_from_slice(&nonce);

    let params = Params::new(19_456, 2, 1, Some(32)).unwrap();
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = [0u8; 32];
    argon.hash_password_into(passphrase.as_bytes(), &salt, &mut key).unwrap();
    let cipher = Aes256Gcm::new_from_slice(&key).unwrap();
    let ciphertext = cipher
        .encrypt(Nonce::from_slice(&nonce), Payload { msg: state, aad: &header })
        .unwrap();
    let mut envelope = header;
    envelope.extend_from_slice(&(ciphertext.len() as u32).to_be_bytes());
    envelope.extend_from_slice(&ciphertext);
    envelope
}

#[test]
fn twph3_layout_roundtrips_and_binds_the_header() {
    let sandbox = Sandbox::new("twph3-layout");
    let node_dir = sandbox.dir("node");
    init(&node_dir, "1000");
    ok(&["trust", "--dir", node_dir.to_str().unwrap(),
        "--device-id", "android-1", "--device-pubkey", &hex(&fake_device_spki(9)), "--at", "2000"]);
    let state = portable_state_with_memory("mem-1", "twph3");
    let handoff = sandbox.file("handoff.twph3");
    std::fs::write(&handoff, make_sealed_handoff_argon2(9, "argon2-pass", 4000, &state)).unwrap();
    let imported = json(&ok(&["import-sealed", "--dir", node_dir.to_str().unwrap(),
        "--in", handoff.to_str().unwrap(), "--passphrase", "argon2-pass"]));
    assert_eq!(imported["memories_merged"], 1);

    let mut tampered = std::fs::read(&handoff).unwrap();
    assert_eq!(&tampered[..5], b"TWPH3");
    tampered[10] ^= 1; // inside signed_at, covered by the header AAD
    let tampered_file = sandbox.file("tampered.twph3");
    std::fs::write(&tampered_file, tampered).unwrap();
    let (success, output) = node(&["import-sealed", "--dir", node_dir.to_str().unwrap(),
        "--in", tampered_file.to_str().unwrap(), "--passphrase", "argon2-pass"]);
    assert!(!success);
    assert!(output.contains("wrong passphrase or corrupted"), "unexpected: {output}");
}

// --- preview-import reports policy additions and unsets ---

#[test]
fn preview_import_reports_policy_deltas() {
    let sandbox = Sandbox::new("preview-policies");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&["policy-set", "--dir", a_dir.to_str().unwrap(), "--name", "strict_synthesis",
        "--value", "true", "--reason", "test", "--at", "1200"]);
    ok(&["policy-unset", "--dir", a_dir.to_str().unwrap(), "--name", "allow_adapter.gone",
        "--reason", "test", "--at", "1300"]);
    let envelope = sandbox.file("a.twpn");
    ok(&["export", "--dir", a_dir.to_str().unwrap(), "--out", envelope.to_str().unwrap(),
        "--passphrase", "preview"]);
    let preview = json(&ok(&["preview-import", "--dir", b_dir.to_str().unwrap(),
        "--in", envelope.to_str().unwrap(), "--passphrase", "preview"]));
    assert!(preview["policies_added"].as_array().unwrap().iter().any(|p| p == "strict_synthesis"));
    assert!(preview["policies_unset"].as_array().unwrap().iter().any(|p| p == "allow_adapter.gone"));
    assert_eq!(preview["policies_changed"], serde_json::json!([]));
}

// --- import-signed can pin the incoming audit head ---

#[test]
fn import_signed_checks_the_audit_head() {
    let sandbox = Sandbox::new("signed-audit-head");
    let node_dir = sandbox.dir("node");
    init(&node_dir, "1000");
    ok(&["trust", "--dir", node_dir.to_str().unwrap(),
        "--device-id", "android-1", "--device-pubkey", &hex(&fake_device_spki(9)), "--at", "2000"]);
    let state = portable_state_with_memory("mem-1", "audit head");
    let handoff = sandbox.file("handoff.twph");
    std::fs::write(&handoff, make_signed_handoff(9, 4000, &state)).unwrap();
    let zeros = "0".repeat(64);
    let (success, output) = node(&["import-signed", "--dir", node_dir.to_str().unwrap(),
        "--in", handoff.to_str().unwrap(), "--expected-audit-head", &"1".repeat(64)]);
    assert!(!success);
    assert!(output.contains("audit head mismatch"), "unexpected: {output}");
    let imported = json(&ok(&["import-signed", "--dir", node_dir.to_str().unwrap(),
        "--in", handoff.to_str().unwrap(), "--expected-audit-head", &zeros]));
    assert_eq!(imported["memories_merged"], 1);
}

// --- signed pin files are verified before any network access ---

#[test]
fn sync_url_verifies_signed_pin_files() {
    let sandbox = Sandbox::new("sync-signed-pin");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "signed pin", "--at", "1200"]);
    let status = json(&ok(&["status", "--dir", a_dir.to_str().unwrap()]));
    let a_key = key(&a_dir);
    let identity_pubkey = a_key["identity_pubkey"].as_str().unwrap().to_string();
    ok(&["trust", "--dir", b_dir.to_str().unwrap(), "--device-id",
        a_key["device_id"].as_str().unwrap(), "--device-pubkey",
        a_key["device_pubkey"].as_str().unwrap(), "--at", "1300"]);
    let plain = sandbox.file("pin.json");
    std::fs::write(&plain, serde_json::json!({
        "version": 1,
        "max_age_ms": 600000,
        "expected_device_id": a_key["device_id"],
        "expected_identity": status["identity_fingerprint"],
        "expected_state_sha256": status["state_sha256"],
    }).to_string()).unwrap();
    let signed = sandbox.file("pin.signed.json");
    ok(&["pin-sign", "--dir", a_dir.to_str().unwrap(), "--in", plain.to_str().unwrap(),
        "--out", signed.to_str().unwrap()]);
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let mut child = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
        .args(["serve", "--dir", a_dir.to_str().unwrap(), "--port", &port.to_string(),
            "--tokens", "client:token-signed-pin-123456"])
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let url = format!("http://127.0.0.1:{port}");
    let imported = json(&ok(&["sync-url", "--dir", b_dir.to_str().unwrap(),
        "--url", &url, "--token", "token-signed-pin-123456",
        "--pin-file", signed.to_str().unwrap(), "--expected-pin-signer", &identity_pubkey]));
    assert_eq!(imported["imported"]["memories_merged"], 1);

    // A different announced signer is refused before the handoff is requested.
    let (success, output) = node(&["sync-url", "--dir", b_dir.to_str().unwrap(),
        "--url", &url, "--token", "token-signed-pin-123456",
        "--pin-file", signed.to_str().unwrap(), "--expected-pin-signer", &"0".repeat(130)]);
    assert!(!success);
    assert!(output.contains("pin signer mismatch"), "unexpected: {output}");

    // A tampered signed pin fails signature verification.
    let mut tampered: serde_json::Value = serde_json::from_slice(&std::fs::read(&signed).unwrap()).unwrap();
    tampered["pin"]["expected_identity"] = serde_json::json!("1".repeat(64));
    let tampered_path = sandbox.file("pin.tampered.json");
    std::fs::write(&tampered_path, tampered.to_string()).unwrap();
    let (success, output) = node(&["sync-url", "--dir", b_dir.to_str().unwrap(),
        "--url", &url, "--token", "token-signed-pin-123456",
        "--pin-file", tampered_path.to_str().unwrap(), "--expected-pin-signer", &identity_pubkey]);
    assert!(!success);
    assert!(output.contains("pin signature does not verify"), "unexpected: {output}");

    // Unsigned pins can be refused explicitly.
    let (success, output) = node(&["sync-url", "--dir", b_dir.to_str().unwrap(),
        "--url", &url, "--token", "token-signed-pin-123456",
        "--pin-file", plain.to_str().unwrap(), "--require-signed-pins", "true"]);
    assert!(!success);
    assert!(output.contains("pin file is not signed"), "unexpected: {output}");
    let _ = child.kill();
    let _ = child.wait();
}

// --- import-signed can pin the whole incoming state ---

#[test]
fn import_signed_checks_the_state_hash() {
    let sandbox = Sandbox::new("signed-state-pin");
    let node_dir = sandbox.dir("node");
    init(&node_dir, "1000");
    ok(&["trust", "--dir", node_dir.to_str().unwrap(),
        "--device-id", "android-1", "--device-pubkey", &hex(&fake_device_spki(9)), "--at", "2000"]);
    let state = portable_state_with_memory("mem-1", "state pin");
    let handoff = sandbox.file("handoff.twph");
    std::fs::write(&handoff, make_signed_handoff(9, 4000, &state)).unwrap();
    let verified = json(&ok(&["verify-state", "--in", handoff.to_str().unwrap()]));
    let digest = verified["plaintext_sha256"].as_str().unwrap().to_string();
    let (success, output) = node(&["import-signed", "--dir", node_dir.to_str().unwrap(),
        "--in", handoff.to_str().unwrap(), "--expected-state-sha256", &"0".repeat(64)]);
    assert!(!success);
    assert!(output.contains("state mismatch"), "unexpected: {output}");
    let imported = json(&ok(&["import-signed", "--dir", node_dir.to_str().unwrap(),
        "--in", handoff.to_str().unwrap(), "--expected-state-sha256", &digest]));
    assert_eq!(imported["memories_merged"], 1);
}

// --- import-sealed can pin the whole incoming state too ---

#[test]
fn import_sealed_checks_the_state_hash() {
    let sandbox = Sandbox::new("sealed-state-pin");
    let node_dir = sandbox.dir("node");
    init(&node_dir, "1000");
    ok(&["trust", "--dir", node_dir.to_str().unwrap(),
        "--device-id", "android-1", "--device-pubkey", &hex(&fake_device_spki(9)), "--at", "2000"]);
    let state = portable_state_with_memory("mem-1", "sealed state pin");
    let handoff = sandbox.file("handoff.twph3");
    std::fs::write(&handoff, make_sealed_handoff_argon2(9, "state-pass", 4000, &state)).unwrap();
    let verified = json(&ok(&["verify-state", "--in", handoff.to_str().unwrap(),
        "--passphrase", "state-pass"]));
    let digest = verified["plaintext_sha256"].as_str().unwrap().to_string();
    let (success, output) = node(&["import-sealed", "--dir", node_dir.to_str().unwrap(),
        "--in", handoff.to_str().unwrap(), "--passphrase", "state-pass",
        "--expected-state-sha256", &"0".repeat(64)]);
    assert!(!success);
    assert!(output.contains("state mismatch"), "unexpected: {output}");
    let imported = json(&ok(&["import-sealed", "--dir", node_dir.to_str().unwrap(),
        "--in", handoff.to_str().unwrap(), "--passphrase", "state-pass",
        "--expected-state-sha256", &digest]));
    assert_eq!(imported["memories_merged"], 1);
}

// --- TRPT/1 message layer over loopback: signed request, signed response ---

#[test]
fn trpt_pull_imports_over_signed_messages() {
    let sandbox = Sandbox::new("trpt-pull");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "trpt memory", "--at", "1200"]);
    let a_key = key(&a_dir);
    let b_key = key(&b_dir);
    let a_pub = a_key["device_pubkey"].as_str().unwrap().to_string();
    let b_pub = b_key["device_pubkey"].as_str().unwrap().to_string();
    ok(&["trust", "--dir", a_dir.to_str().unwrap(), "--device-id",
        b_key["device_id"].as_str().unwrap(), "--device-pubkey", &b_pub, "--at", "1300"]);
    ok(&["trust", "--dir", b_dir.to_str().unwrap(), "--device-id",
        a_key["device_id"].as_str().unwrap(), "--device-pubkey", &a_pub, "--at", "1400"]);
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let mut child = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
        .args(["serve", "--dir", a_dir.to_str().unwrap(), "--port", &port.to_string(),
            "--tokens", "client:token-trpt-123456", "--trpt", "true"])
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let pulled = json(&ok(&["trpt-pull", "--dir", b_dir.to_str().unwrap(),
        "--url", &format!("http://127.0.0.1:{port}"),
        "--expected-device-pubkey", &a_pub]));
    assert_eq!(pulled["imported"]["memories_merged"], 1);
    assert_eq!(pulled["trpt"]["version"], 1);
    assert_eq!(pulled["trpt"]["channel_binding"], "loopback-no-tls");
    let shown = json(&ok(&["show", "--dir", b_dir.to_str().unwrap()]));
    assert_eq!(shown["memories"], 1);
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn trpt_pull_refuses_an_unenrolled_signer() {
    let sandbox = Sandbox::new("trpt-unenrolled");
    let a_dir = sandbox.dir("a");
    let c_dir = sandbox.dir("c");
    init(&a_dir, "1000");
    init(&c_dir, "1100");
    let a_key = key(&a_dir);
    let a_pub = a_key["device_pubkey"].as_str().unwrap().to_string();
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let mut child = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
        .args(["serve", "--dir", a_dir.to_str().unwrap(), "--port", &port.to_string(),
            "--tokens", "client:token-trpt-123456", "--trpt", "true"])
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let (success, output) = node(&["trpt-pull", "--dir", c_dir.to_str().unwrap(),
        "--url", &format!("http://127.0.0.1:{port}"),
        "--expected-device-pubkey", &a_pub]);
    assert!(!success);
    assert!(output.contains("not enrolled"), "unexpected: {output}");
    let _ = child.kill();
    let _ = child.wait();
}

// --- TRPT/1 over TLS 1.3 with device-key certificates and channel binding ---

#[test]
fn trpt_pull_over_tls_uses_a_device_bound_channel() {
    let sandbox = Sandbox::new("trpt-tls");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    ok(&["add-memory", "--dir", a_dir.to_str().unwrap(), "--memory-id", "mem-1",
        "--content", "tls trpt memory", "--at", "1200"]);
    let a_key = key(&a_dir);
    let b_key = key(&b_dir);
    let a_pub = a_key["device_pubkey"].as_str().unwrap().to_string();
    let b_pub = b_key["device_pubkey"].as_str().unwrap().to_string();
    ok(&["trust", "--dir", a_dir.to_str().unwrap(), "--device-id",
        b_key["device_id"].as_str().unwrap(), "--device-pubkey", &b_pub, "--at", "1300"]);
    ok(&["trust", "--dir", b_dir.to_str().unwrap(), "--device-id",
        a_key["device_id"].as_str().unwrap(), "--device-pubkey", &a_pub, "--at", "1400"]);
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let mut child = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
        .args(["serve", "--dir", a_dir.to_str().unwrap(), "--port", &port.to_string(),
            "--tokens", "client:token-trpt-123456", "--trpt", "true", "--tls", "true"])
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let pulled = json(&ok(&["trpt-pull", "--dir", b_dir.to_str().unwrap(),
        "--url", &format!("http://127.0.0.1:{port}"),
        "--expected-device-pubkey", &a_pub, "--tls", "true"]));
    assert_eq!(pulled["imported"]["memories_merged"], 1);
    let binding = pulled["trpt"]["channel_binding"].as_str().unwrap();
    assert_eq!(binding.len(), 64);
    assert_ne!(binding, "loopback-no-tls");
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn trpt_tls_refuses_a_server_key_mismatch() {
    let sandbox = Sandbox::new("trpt-tls-pin");
    let a_dir = sandbox.dir("a");
    let c_dir = sandbox.dir("c");
    init(&a_dir, "1000");
    init(&c_dir, "1100");
    let c_key = key(&c_dir);
    let c_pub = c_key["device_pubkey"].as_str().unwrap().to_string();
    ok(&["trust", "--dir", a_dir.to_str().unwrap(), "--device-id",
        c_key["device_id"].as_str().unwrap(), "--device-pubkey", &c_pub, "--at", "1300"]);
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let mut child = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
        .args(["serve", "--dir", a_dir.to_str().unwrap(), "--port", &port.to_string(),
            "--tokens", "client:token-trpt-123456", "--trpt", "true", "--tls", "true"])
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let (success, output) = node(&["trpt-pull", "--dir", c_dir.to_str().unwrap(),
        "--url", &format!("http://127.0.0.1:{port}"),
        "--expected-device-pubkey", &c_pub, "--tls", "true"]);
    assert!(!success);
    assert!(output.contains("tls") || output.contains("certificate") || output.contains("handshake"),
        "unexpected: {output}");
    let _ = child.kill();
    let _ = child.wait();
}

// --- TRPT adversarial checks: binding, replay, persistence, revocation ---

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

#[test]
fn trpt_rejects_a_request_carried_to_another_connection() {
    let sandbox = Sandbox::new("trpt-binding");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    let a_key = key(&a_dir);
    let b_key = key(&b_dir);
    let a_pub = a_key["device_pubkey"].as_str().unwrap().to_string();
    let b_pub = b_key["device_pubkey"].as_str().unwrap().to_string();
    ok(&["trust", "--dir", a_dir.to_str().unwrap(), "--device-id",
        b_key["device_id"].as_str().unwrap(), "--device-pubkey", &b_pub, "--at", "1300"]);
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let mut child = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
        .args(["serve", "--dir", a_dir.to_str().unwrap(), "--port", &port.to_string(),
            "--tokens", "client:token-trpt-123456", "--trpt", "true", "--tls", "true"])
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let url = format!("http://127.0.0.1:{port}");
    let channel = json(&ok(&["trpt-channel", "--dir", b_dir.to_str().unwrap(),
        "--url", &url, "--expected-device-pubkey", &a_pub]));
    let binding = channel["channel_binding"].as_str().unwrap().to_string();
    assert_eq!(binding.len(), 64);
    let envelope = sandbox.file("request.json");
    ok(&["trpt-build", "--dir", b_dir.to_str().unwrap(), "--channel-binding", &binding,
        "--nonce", "abababababababababababababababab", "--at", &now_ms().to_string(),
        "--out", envelope.to_str().unwrap()]);
    let sent = json(&ok(&["trpt-send", "--dir", b_dir.to_str().unwrap(), "--url", &url,
        "--expected-device-pubkey", &a_pub, "--envelope", envelope.to_str().unwrap(),
        "--tls", "true"]));
    assert!(sent["responses"][0]["status"].as_str().unwrap().contains("403"));
    assert!(sent["responses"][0]["body"].as_str().unwrap().contains("channel binding mismatch"));
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn trpt_rejects_replays_across_restarts_and_old_timestamps() {
    let sandbox = Sandbox::new("trpt-replay");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    let b_key = key(&b_dir);
    let b_pub = b_key["device_pubkey"].as_str().unwrap().to_string();
    ok(&["trust", "--dir", a_dir.to_str().unwrap(), "--device-id",
        b_key["device_id"].as_str().unwrap(), "--device-pubkey", &b_pub, "--at", "1300"]);
    let envelope = sandbox.file("request.json");
    ok(&["trpt-build", "--dir", b_dir.to_str().unwrap(), "--channel-binding", "loopback-no-tls",
        "--nonce", "cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd", "--at", &now_ms().to_string(),
        "--out", envelope.to_str().unwrap()]);
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let mut child = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
        .args(["serve", "--dir", a_dir.to_str().unwrap(), "--port", &port.to_string(),
            "--tokens", "client:token-trpt-123456", "--trpt", "true"])
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let url = format!("http://127.0.0.1:{port}");
    let first = json(&ok(&["trpt-send", "--dir", b_dir.to_str().unwrap(), "--url", &url,
        "--envelope", envelope.to_str().unwrap()]));
    assert!(first["responses"][0]["status"].as_str().unwrap().contains("200"));
    let _ = child.kill();
    let _ = child.wait();

    // Restart the same node directory; the persisted nonce still blocks the request.
    let second_port = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port();
    let mut child = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
        .args(["serve", "--dir", a_dir.to_str().unwrap(), "--port", &second_port.to_string(),
            "--tokens", "client:token-trpt-123456", "--trpt", "true"])
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let second_url = format!("http://127.0.0.1:{second_port}");
    let replayed = json(&ok(&["trpt-send", "--dir", b_dir.to_str().unwrap(), "--url", &second_url,
        "--envelope", envelope.to_str().unwrap()]));
    assert!(replayed["responses"][0]["body"].as_str().unwrap().contains("nonce replay"));

    // Past the 600 s nonce window the timestamp guard still refuses the old request.
    let old = sandbox.file("old-request.json");
    ok(&["trpt-build", "--dir", b_dir.to_str().unwrap(), "--channel-binding", "loopback-no-tls",
        "--nonce", "efefefefefefefefefefefefefefefef", "--at", &(now_ms() - 700_000).to_string(),
        "--out", old.to_str().unwrap()]);
    let old_sent = json(&ok(&["trpt-send", "--dir", b_dir.to_str().unwrap(), "--url", &second_url,
        "--envelope", old.to_str().unwrap()]));
    assert!(old_sent["responses"][0]["body"].as_str().unwrap().contains("timestamp outside the window"));
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn trpt_rechecks_revocation_on_every_request() {
    let sandbox = Sandbox::new("trpt-revoke");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    let b_key = key(&b_dir);
    let b_pub = b_key["device_pubkey"].as_str().unwrap().to_string();
    ok(&["trust", "--dir", a_dir.to_str().unwrap(), "--device-id",
        b_key["device_id"].as_str().unwrap(), "--device-pubkey", &b_pub, "--at", "1300"]);
    let envelope = sandbox.file("request.json");
    ok(&["trpt-build", "--dir", b_dir.to_str().unwrap(), "--channel-binding", "loopback-no-tls",
        "--nonce", "01010101010101010101010101010101", "--at", &(now_ms() - 1000).to_string(),
        "--out", envelope.to_str().unwrap()]);
    ok(&["revoke", "--dir", a_dir.to_str().unwrap(), "--device-id",
        b_key["device_id"].as_str().unwrap(), "--reason", "test", "--at", &now_ms().to_string()]);
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let mut child = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
        .args(["serve", "--dir", a_dir.to_str().unwrap(), "--port", &port.to_string(),
            "--tokens", "client:token-trpt-123456", "--trpt", "true"])
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let sent = json(&ok(&["trpt-send", "--dir", b_dir.to_str().unwrap(),
        "--url", &format!("http://127.0.0.1:{port}"), "--envelope", envelope.to_str().unwrap()]));
    assert!(sent["responses"][0]["body"].as_str().unwrap().contains("revoked"));
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn trpt_tls_rejects_an_unregistered_client() {
    let sandbox = Sandbox::new("trpt-tls-unregistered");
    let a_dir = sandbox.dir("a");
    let c_dir = sandbox.dir("c");
    init(&a_dir, "1000");
    init(&c_dir, "1100");
    let a_key = key(&a_dir);
    let a_pub = a_key["device_pubkey"].as_str().unwrap().to_string();
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let mut child = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
        .args(["serve", "--dir", a_dir.to_str().unwrap(), "--port", &port.to_string(),
            "--tokens", "client:token-trpt-123456", "--trpt", "true", "--tls", "true"])
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let (success, output) = node(&["trpt-pull", "--dir", c_dir.to_str().unwrap(),
        "--url", &format!("http://127.0.0.1:{port}"),
        "--expected-device-pubkey", &a_pub, "--tls", "true"]);
    assert!(!success);
    let lowered = output.to_ascii_lowercase();
    // In TLS 1.3 the client finishes its handshake before the server rejects the certificate, so
    // depending on timing it sees the alert, a connection reset or a broken pipe.
    assert!(lowered.contains("tls") || lowered.contains("handshake") || lowered.contains("certificate")
        || lowered.contains("connection") || lowered.contains("broken pipe"), "unexpected: {output}");
    assert!(!lowered.contains("refused"), "the server was not listening: {output}");
    assert!(child.try_wait().unwrap().is_none(), "the server exited instead of rejecting the client");
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn trpt_closes_the_connection_after_one_request() {
    let sandbox = Sandbox::new("trpt-same-connection");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    init(&b_dir, "1100");
    let b_key = key(&b_dir);
    let b_pub = b_key["device_pubkey"].as_str().unwrap().to_string();
    ok(&["trust", "--dir", a_dir.to_str().unwrap(), "--device-id",
        b_key["device_id"].as_str().unwrap(), "--device-pubkey", &b_pub, "--at", "1300"]);
    let envelope = sandbox.file("request.json");
    ok(&["trpt-build", "--dir", b_dir.to_str().unwrap(), "--channel-binding", "loopback-no-tls",
        "--nonce", "02020202020202020202020202020202", "--at", &now_ms().to_string(),
        "--out", envelope.to_str().unwrap()]);
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let mut child = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
        .args(["serve", "--dir", a_dir.to_str().unwrap(), "--port", &port.to_string(),
            "--tokens", "client:token-trpt-123456", "--trpt", "true"])
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let sent = json(&ok(&["trpt-send", "--dir", b_dir.to_str().unwrap(),
        "--url", &format!("http://127.0.0.1:{port}"), "--envelope", envelope.to_str().unwrap(),
        "--times", "2"]));
    let responses = sent["responses"].as_array().unwrap();
    assert_eq!(responses.len(), 2);
    assert!(responses[0]["status"].as_str().unwrap().contains("200"));
    assert!(!responses[1]["status"].as_str().unwrap_or("").contains("200"));
    let _ = child.kill();
    let _ = child.wait();
}
