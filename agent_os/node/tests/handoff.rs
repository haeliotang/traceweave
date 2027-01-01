// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! State between devices: what a handoff proves, and everything that must be refused.

mod support;

use support::*;
use traceweave_portable::{CheckpointStep, Clock, EffectOutcome, StepStatus, SubstrateState, TaskCheckpoint, Version};

fn write(sandbox: &Sandbox, name: &str, bytes: &[u8]) -> std::path::PathBuf {
    let path = sandbox.file(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

fn add_memory(dir: &std::path::Path, id: &str, content: &str) {
    ok(&["add-memory", "--dir", text(dir), "--memory-id", id, "--content", content, "--at", "1200"]);
}

/// Two nodes of one person.
fn pair(name: &str) -> (Sandbox, std::path::PathBuf, std::path::PathBuf) {
    let sandbox = Sandbox::new(name);
    let (a, b) = (sandbox.dir("a"), sandbox.dir("b"));
    init(&a, "1000");
    join(&a, &b, "1100");
    (sandbox, a, b)
}

/// One node and an enrolled phone.
fn with_phone(name: &str) -> (Sandbox, std::path::PathBuf, Phone) {
    let sandbox = Sandbox::new(name);
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    let phone = Phone::enroll(&dir);
    (sandbox, dir, phone)
}

#[test]
fn two_nodes_exchange_encrypted_state_and_recover_after_restart() {
    let (sandbox, a, b) = pair("exchange");
    let (a_key, b_key) = (key(&a), key(&b));
    assert_eq!(a_key["identity_id"], b_key["identity_id"], "both nodes must share one personal identity");
    assert_ne!(a_key["device_id"], b_key["device_id"]);
    assert_ne!(a_key["device_key_id"], b_key["device_key_id"]);
    assert_eq!(a_key["holds_identity_key"], true);
    assert_eq!(b_key["holds_identity_key"], false, "the identity key stays on one node");

    add_memory(&a, "mem-1", "holiday plan");
    ok(&[
        "add-task", "--dir", text(&a), "--goal", "book the train", "--capability", "calendar", "--scope", "write",
        "--at", "4001",
    ]);
    let file = sealed(&sandbox, &a, &b, "4002");
    let bytes = std::fs::read(&file).unwrap();
    assert!(!bytes.windows(12).any(|window| window == b"holiday plan"), "a handoff file is encrypted");
    let imported = json(&ok(&import_args(&b, &file)));
    assert_eq!(imported["memories_merged"], 1);
    assert_eq!(imported["tasks_added"], 1);
    assert_eq!(imported["device_id"], a_key["device_id"]);
    assert_eq!(imported["device_key_id"], a_key["device_key_id"]);

    let after = show(&b);
    assert_eq!((&after["memories"], &after["tasks"], &after["grants"]), (&1.into(), &1.into(), &0.into()));
    assert_eq!(json(&ok(&["verify", "--dir", text(&b)]))["ok"], true);
}

#[test]
fn wrong_passphrase_and_tampered_envelope_are_rejected() {
    let (sandbox, a, b) = pair("envelope");
    add_memory(&a, "mem-1", "secret");
    let file = sealed(&sandbox, &a, &b, "4000");
    let bytes = std::fs::read(&file).unwrap();
    refused(&["import-handoff", "--dir", text(&b), "--in", text(&file), "--passphrase", "other"], "wrong passphrase");

    // Magic, version, suite, profile, a label, the wrapped key, the content and its tag.
    let positions = [0, 4, 6, 7, 12, 120, 170, bytes.len() / 2, bytes.len() - 1];
    let mut broken: Vec<Vec<u8>> = positions.iter().map(|at| flipped(&bytes, *at)).collect();
    broken.push(bytes[..bytes.len() - 1].to_vec());
    broken.push(bytes[..40].to_vec());
    broken.push([bytes.as_slice(), b"x"].concat());
    broken.push(Vec::new());
    for (index, content) in broken.iter().enumerate() {
        let file = write(&sandbox, "broken.twph", content);
        let (success, output) = node(&import_args(&b, &file));
        assert!(!success, "variant {index} must be refused: {output}");
    }
    let mut suite = bytes.clone();
    suite[5..7].copy_from_slice(&0x02ffu16.to_be_bytes());
    refused(&import_args(&b, &write(&sandbox, "suite.twph", &suite)), "unknown cryptographic suite 0x02ff");

    let large = sandbox.file("large.twph");
    std::fs::File::create(&large).unwrap().set_len(200 * 1024 * 1024).unwrap();
    refused(&import_args(&b, &large), "too large");
    assert_eq!(show(&b)["memories"], 0, "a refused file changes nothing");
    ok(&import_args(&b, &file));
}

#[test]
fn files_of_older_versions_are_not_handoffs() {
    let (sandbox, dir, _) = with_phone("old-formats");
    let fixtures = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/legacy/");
    for name in ["handoff.twph1", "handoff.twph2", "handoff.twph3", "export.twpn1", "export.twpn2"] {
        let file = write(&sandbox, name, &std::fs::read(format!("{fixtures}{name}")).unwrap());
        for command in ["import-handoff", "preview-import"] {
            refused(&[command, "--dir", text(&dir), "--in", text(&file), "--passphrase", "x"], "read by migrate");
        }
        refused(&["verify-state", "--in", text(&file), "--passphrase", "x"], "read by migrate");
    }
    assert_eq!(show(&dir)["memories"], 0);
}

#[test]
fn signed_handoff_is_verified_against_the_enrolled_device_key() {
    let (sandbox, dir, mut phone) = with_phone("signed-handoff");
    let state = state_with_memory("mem-1", "signed on the phone");
    let file = write(&sandbox, "good.twph", &phone.handoff(&dir, 4000, &state));
    let imported = json(&ok(&import_args(&dir, &file)));
    assert_eq!(imported["device_id"], "android-1");
    assert_eq!(imported["memories_merged"], 1);

    // The envelope is intact, the signature inside is not.
    let content = phone.draft(&dir, 4000, &state).sign(&phone.key);
    for at in [content.len() - 1, content.len() - 100, 60, content.len() / 2] {
        let file = write(&sandbox, "tampered.twph", &seal("handoff", &flipped(&content, at)));
        let (success, output) = node(&import_args(&dir, &file));
        assert!(!success, "byte {at} must be covered: {output}");
    }
    let last = flipped(&content, content.len() - 1);
    refused(&import_args(&dir, &write(&sandbox, "t.twph", &seal("handoff", &last))), "signature does not verify");
    let longer = [content.as_slice(), b"x"].concat();
    refused(&import_args(&dir, &write(&sandbox, "t.twph", &seal("handoff", &longer))), "handoff");
    let shorter = &content[..content.len() - 1];
    refused(&import_args(&dir, &write(&sandbox, "t.twph", &seal("handoff", shorter))), "handoff");

    // A stranger with a valid signature: with a log of its own, and with a copy of ours.
    let mut stranger = Phone::new("android-1");
    let file = write(&sandbox, "stranger.twph", &stranger.handoff(&dir, 4000, &state));
    refused(&import_args(&dir, &file), "another identity");
    stranger.learn(&dir);
    let file = write(&sandbox, "stranger.twph", &stranger.handoff(&dir, 4000, &state));
    refused(&import_args(&dir, &file), "handoff refused: device key is not enrolled");
}

#[test]
fn a_handoff_is_bound_to_its_recipient_sender_and_identity() {
    let (sandbox, dir, mut phone) = with_phone("bound");
    let other = sandbox.dir("other");
    join(&dir, &other, "1300");
    phone.learn(&dir);
    let state = state_with_memory("mem-1", "for one device");

    let file = write(&sandbox, "other.twph", &phone.handoff(&other, 4000, &state));
    refused(&import_args(&dir, &file), "addressed to another device");

    let mut draft = phone.draft(&dir, 4000, &state);
    draft.recipient = [0; 48];
    let backup = write(&sandbox, "backup.twph", &seal("handoff", &draft.sign(&phone.key)));
    refused(&import_args(&dir, &backup), "only recover reads it");

    let mut draft = phone.draft(&dir, 4000, &state);
    draft.sender_id = device_id(&other);
    let file = write(&sandbox, "name.twph", &seal("handoff", &draft.sign(&phone.key)));
    refused(&import_args(&dir, &file), "sender mismatch");

    let mut draft = phone.draft(&dir, 4000, &state);
    draft.identity_id = [7; 48];
    let file = write(&sandbox, "identity.twph", &seal("handoff", &draft.sign(&phone.key)));
    refused(&import_args(&dir, &file), "another identity");

    let mut draft = phone.draft(&dir, 4000, &state);
    draft.sequence += 1000;
    let file = write(&sandbox, "sequence.twph", &seal("handoff", &draft.sign(&phone.key)));
    refused(&import_args(&dir, &file), "sequence does not match");

    // The sealed form is one of several with the same magic; a sealed state is not a handoff.
    refused(&import_args(&dir, &dir.join("state.bin")), "sealed handoff");
    assert_eq!(show(&dir)["memories"], 0);
}

#[test]
fn a_replayed_or_older_handoff_is_refused() {
    let (sandbox, a, b) = pair("replay");
    add_memory(&a, "mem-1", "first");
    let first = sealed(&sandbox, &a, &b, "2000");
    // Same state, sealed again: a new file with the same number.
    let twin = sealed(&sandbox, &a, &b, "2100");
    ok(&["delete-memory", "--dir", text(&a), "--memory-id", "mem-1", "--at", "2200"]);
    let second = sealed(&sandbox, &a, &b, "2300");
    ok(&import_args(&b, &second));
    assert_eq!(show(&b)["tombstones"], 1);
    for old in [&first, &twin, &second] {
        refused(&import_args(&b, old), "not newer than the last one accepted");
    }
    assert_eq!(show(&b)["memories"], 0);

    // The counter is sealed with the state, so it cannot be reset by deleting a file.
    assert_eq!(opened(&b).0["handoffs"][device_id(&a)].as_u64().unwrap(), status(&a)["audit_entries"].as_u64().unwrap());

    // Every change of the sender's state gives a new number, whatever command made it.
    ok(&["policy-set", "--dir", text(&a), "--name", "strict_synthesis", "--value", "true", "--at", "2400"]);
    ok(&import_args(&b, &sealed(&sandbox, &a, &b, "2500")));
}

/// Before the migration a revoked device could still deliver anything it dated before its own
/// revocation. The date is the sender's claim, so now it changes nothing.
#[test]
fn a_revoked_device_is_refused_whatever_date_it_claims() {
    let (sandbox, dir, mut phone) = with_phone("revocation");
    let state = state_with_memory("mem-1", "history");
    let earlier = write(&sandbox, "earlier.twph", &phone.handoff(&dir, 2000, &state));
    revoke(&dir, "android-1");
    refused(&import_args(&dir, &earlier), "device is revoked");
    for at in [1, 4000, 6000, now_ms()] {
        // Still with the log in which it is active: our own log is the newer one.
        let file = write(&sandbox, "late.twph", &phone.handoff(&dir, at, &state));
        refused(&import_args(&dir, &file), "device is revoked");
    }
    // Enrolling the same id or the same key again is not possible either.
    let request = dir.join("phone-request.test");
    refused(
        &["trust", "--dir", text(&dir), "--request", text(&request), "--device-key-id", &phone.key.public().id().to_hex()],
        "already enrolled",
    );
    let status = status(&dir);
    assert_eq!((&status["active_devices"], &status["revoked_devices"]), (&1.into(), &1.into()));
    assert_eq!(show(&dir)["memories"], 0);
}

#[test]
fn a_revocation_reaches_the_other_nodes() {
    let (sandbox, a, b) = pair("revocation-travels");
    let mut phone = Phone::enroll(&a);
    ok(&import_args(&b, &sealed(&sandbox, &a, &b, "2000")));
    let state = state_with_memory("mem-1", "from the phone");
    ok(&import_args(&b, &write(&sandbox, "one.twph", &phone.handoff(&b, 2100, &state))));

    revoke(&a, "android-1");
    let news = sealed(&sandbox, &a, &b, "2200");
    let imported = json(&ok(&import_args(&b, &news)));
    assert_eq!(imported["identity_log"], serde_json::json!({"kind": "extended", "records": 1}));
    refused(&import_args(&b, &write(&sandbox, "two.twph", &phone.handoff(&b, 2300, &state))), "device is revoked");
    // An older log cannot bring the device back.
    let log = write(&sandbox, "old.log", &phone.book.canonical_bytes().unwrap());
    let result = json(&ok(&["identity-import", "--dir", text(&b), "--in", text(&log)]));
    assert_eq!(result["result"]["kind"], "unchanged");
    assert_eq!(status(&b)["revoked_devices"], 1);
}

#[test]
fn sealed_handoff_carries_resumable_task_steps() {
    let (sandbox, dir, mut phone) = with_phone("sealed-task");
    let state = SubstrateState::from_bytes(
        br#"{"version":6,"memories":{},"tasks":{"task-1":{"task_id":"task-1","goal":"finish the file task","status":"waiting_for_user","steps":[{"index":0,"capability":"system.document.write_verified","scope":"user_selected_document","status":"awaiting_approval","evidence":["draft ready"]}],"effects":{},"updated_at":42,"needs_authorization":false}},"grants":[],"audit":{"entries":[]}}"#,
    )
    .unwrap();
    let file = write(&sandbox, "task.twph", &phone.handoff(&dir, 4000, &state));
    assert_eq!(json(&ok(&import_args(&dir, &file)))["tasks_added"], 1);
    let view = json(&ok(&["task", "--dir", text(&dir), "--task", "task-1"]));
    assert_eq!(view["open_steps"][0], 0);
    assert_eq!(view["needs_authorization"], true, "authority does not travel, whatever the sender says");
    assert_eq!(view["status"], "waiting_for_user");
    assert_eq!(json(&ok(&["verify", "--dir", text(&dir)]))["ok"], true);
}

#[test]
fn three_node_exchange_converges_and_revocation_stops_it() {
    let sandbox = Sandbox::new("three-node");
    let (a, b, c) = (sandbox.dir("a"), sandbox.dir("b"), sandbox.dir("c"));
    init(&a, "1000");
    join(&a, &b, "1100");
    join(&a, &c, "1200");
    add_memory(&a, "mem-a", "from A");
    add_memory(&b, "mem-b", "from B");
    ok(&import_args(&b, &sealed(&sandbox, &a, &b, "1500")));
    ok(&import_args(&a, &sealed(&sandbox, &b, &a, "1600")));
    ok(&import_args(&c, &sealed(&sandbox, &b, &c, "1650")));
    for dir in [&a, &b, &c] {
        assert_eq!(show(dir)["memories"], 2, "every node must hold both memories");
    }

    let segment = sandbox.file("a.twas");
    ok(&["audit-export", "--dir", text(&a), "--out", text(&segment)]);
    let witnessed = json(&ok(&["audit-import", "--dir", text(&c), "--in", text(&segment)]));
    assert_eq!(witnessed["signer_status"], "active");

    revoke(&a, &device_id(&b));
    refused(&import_args(&a, &sealed(&sandbox, &b, &a, "1800")), "revoked");
    refused(
        &["seal-handoff", "--dir", text(&a), "--to", &device_id(&b), "--out", "/dev/null", "--passphrase", "handoff"],
        "not an active device: revoked",
    );
    assert_eq!(json(&ok(&["verify", "--dir", text(&a)]))["ok"], true);
}

#[test]
fn import_checks_handoff_timestamps() {
    let (sandbox, dir, mut phone) = with_phone("freshness");
    let state = state_with_memory("mem-1", "timestamped");
    let future = write(&sandbox, "future.twph", &phone.handoff(&dir, now_ms() + 600_000, &state));
    refused(&import_args(&dir, &future), "signed in the future");
    let old = write(&sandbox, "old.twph", &phone.handoff(&dir, now_ms() - 600_000, &state));
    let mut args = import_args(&dir, &old).to_vec();
    args.extend(["--max-age-ms", "1000"]);
    refused(&args, "too old");
    assert_eq!(show(&dir)["memories"], 0);
}

/// Each expectation: a wrong value stops the import, the right one does not.
#[test]
fn import_checks_what_the_user_expects() {
    let (sandbox, dir, mut phone) = with_phone("expectations");
    let state = state_with_memory("mem-1", "expected");
    let file = write(&sandbox, "handoff.twph", &phone.handoff(&dir, 4000, &state));
    let info = json(&ok(&["verify-state", "--in", text(&file), "--passphrase", "handoff"]));
    let policies = status(&dir)["policies_sha256"].clone();
    let expectations = [
        ("--expected-state-sha256", "state", info["state_sha256"].clone(), "0".repeat(64)),
        ("--expected-audit-head", "audit head", info["audit_head"].clone(), "0".repeat(64)),
        ("--expected-policies-sha256", "policies", policies, "0".repeat(64)),
        ("--expected-device-key-id", "device key", phone.key.public().id().to_hex().into(), "0".repeat(96)),
        ("--expected-identity", "identity", identity_id(&dir).into(), "0".repeat(96)),
        ("--expected-device-id", "signer", "android-1".into(), device_id(&dir)),
    ];
    let mut args = import_args(&dir, &file).to_vec();
    for (option, what, right, wrong) in &expectations {
        let mut wrong_args = import_args(&dir, &file).to_vec();
        wrong_args.extend([*option, wrong.as_str()]);
        refused(&wrong_args, &format!("handoff {what} mismatch"));
        args.extend([*option, right.as_str().unwrap()]);
    }
    assert_eq!(show(&dir)["memories"], 0);
    assert_eq!(json(&ok(&args))["memories_merged"], 1);
}

// --- looking without importing ---

#[test]
fn preview_import_is_read_only_and_reports_changes() {
    let (sandbox, a, b) = pair("preview");
    add_memory(&a, "mem-1", "live");
    add_memory(&a, "mem-2", "deleted later");
    ok(&["delete-memory", "--dir", text(&a), "--memory-id", "mem-2", "--at", "1220"]);
    ok(&["add-task", "--dir", text(&a), "--task-id", "task-1", "--goal", "preview task", "--steps", "file.write:note.md", "--at", "1230"]);
    ok(&["policy-set", "--dir", text(&a), "--name", "strict_synthesis", "--value", "true", "--at", "1240"]);
    let file = sealed(&sandbox, &a, &b, "1300");
    let before = std::fs::read(b.join("state.bin")).unwrap();
    let args = ["preview-import", "--dir", text(&b), "--in", text(&file), "--passphrase", "handoff"];
    let preview = json(&ok(&args));
    assert_eq!(preview["memories_new"], serde_json::json!(["mem-1"]));
    assert_eq!(preview["memories_tombstoned"], serde_json::json!(["mem-2"]));
    assert_eq!(preview["tasks_new"], serde_json::json!(["task-1"]));
    assert_eq!(preview["identity_matches"], true);
    assert_eq!(preview["addressed_to_this_device"], true);
    assert_eq!(preview["signer_status"], "active");
    assert_eq!(preview["policies_added"], serde_json::json!(["strict_synthesis"]));
    assert_eq!(preview["policies_changed"], serde_json::json!([]));
    assert_eq!(std::fs::read(b.join("state.bin")).unwrap(), before, "a preview changes nothing");

    ok(&import_args(&b, &file));
    let after = json(&ok(&args));
    for list in ["memories_new", "tasks_new", "memories_tombstoned", "policies_added"] {
        assert_eq!(after[list], serde_json::json!([]), "{list}");
    }
    assert_eq!(after["last_sequence_accepted"], after["sequence"]);
}

#[test]
fn preview_import_reports_who_signed() {
    let (sandbox, dir, mut phone) = with_phone("preview-signer");
    let state = state_with_memory("mem-1", "preview");
    let file = write(&sandbox, "phone.twph", &phone.handoff(&dir, 4000, &state));
    let args = ["preview-import", "--dir", text(&dir), "--in", text(&file), "--passphrase", "handoff"];
    let preview = json(&ok(&args));
    assert_eq!(preview["signer_device_id"], "android-1");
    assert_eq!(preview["signer_would_be_refused"], false);

    revoke(&dir, "android-1");
    let preview = json(&ok(&args));
    assert_eq!(preview["signer_status"], "revoked");
    assert_eq!(preview["signer_would_be_refused"], true);
    refused(&[&args[..], &["--require-active-signer", "true"]].concat(), "signer is not active");

    let mut stranger = Phone::new("android-9");
    let file = write(&sandbox, "stranger.twph", &stranger.handoff(&dir, 4000, &state));
    let preview =
        json(&ok(&["preview-import", "--dir", text(&dir), "--in", text(&file), "--passphrase", "handoff"]));
    assert_eq!(preview["identity_matches"], false);
    assert_eq!(preview["signer_status"], "not_enrolled");
}

#[test]
fn verify_state_checks_a_backup_offline() {
    let sandbox = Sandbox::new("verify-state");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    add_memory(&dir, "mem-1", "live");
    add_memory(&dir, "mem-2", "gone");
    ok(&["delete-memory", "--dir", text(&dir), "--memory-id", "mem-2", "--at", "1120"]);
    let file = sandbox.file("backup.twph");
    ok(&["export", "--dir", text(&dir), "--out", text(&file), "--passphrase", "verify"]);
    let args = ["verify-state", "--in", text(&file), "--passphrase", "verify"];
    let info = json(&ok(&args));
    assert_eq!((&info["kind"], &info["state_version"]), (&"backup".into(), &6.into()));
    assert_eq!((&info["memories"], &info["tombstones"]), (&1.into(), &1.into()));
    assert_eq!(info["signature_verified"], true);
    assert_eq!(info["audit_verified"], true);
    assert_eq!(info["identity"]["identity_id"], identity_id(&dir));
    assert_eq!(info["sender"]["status_in_our_log"], serde_json::Value::Null, "nobody vouches without a node");
    let known = json(&ok(&[&args[..], &["--dir", text(&dir)]].concat()));
    assert_eq!(known["sender"]["status_in_our_log"], "active");

    let head = info["audit_head"].as_str().unwrap();
    ok(&[&args[..], &["--expected-head", head]].concat());
    refused(&[&args[..], &["--expected-head", &"0".repeat(64)]].concat(), "audit head mismatch");
    refused(&["verify-state", "--in", text(&file), "--passphrase", "other"], "wrong passphrase");
    let bytes = std::fs::read(&file).unwrap();
    let tampered = write(&sandbox, "tampered.twph", &flipped(&bytes, bytes.len() - 1));
    refused(&["verify-state", "--in", text(&tampered), "--passphrase", "verify"], "failed authentication");
}

// --- policies: a handoff can make a node stricter, never looser ---

fn policy(dir: &std::path::Path, name: &str, value: &str) {
    ok(&["policy-set", "--dir", text(dir), "--name", name, "--value", value, "--reason", "test", "--at", "1200"]);
}

#[test]
fn policy_true_wins_in_both_directions() {
    let (sandbox, a, b) = pair("policy-merge");
    policy(&a, "require_signed_adapters", "true");
    policy(&b, "require_signed_adapters", "false");
    ok(&import_args(&b, &sealed(&sandbox, &a, &b, "1500")));
    ok(&import_args(&a, &sealed(&sandbox, &b, &a, "1600")));
    for dir in [&a, &b] {
        assert_eq!(status(dir)["policies"]["require_signed_adapters"], true);
    }
}

/// An allowlist restricts everything outside it, so a node without one takes it over, and a node
/// with one does not let another device make it longer.
#[test]
fn an_allowlist_travels_but_is_never_extended_by_a_handoff() {
    let sandbox = Sandbox::new("allowlist-merge");
    let (a, b, c) = (sandbox.dir("a"), sandbox.dir("b"), sandbox.dir("c"));
    init(&a, "1000");
    join(&a, &b, "1100");
    join(&a, &c, "1150");
    policy(&a, "allow_adapter.alpha", "true");
    policy(&b, "allow_adapter.beta", "true");
    ok(&import_args(&c, &sealed(&sandbox, &a, &c, "1500")));
    assert_eq!(status(&c)["policies"]["allow_adapter.alpha"], true);

    let imported = json(&ok(&import_args(&b, &sealed(&sandbox, &a, &b, "1500"))));
    assert_eq!(imported["policies_not_applied"], serde_json::json!(["allow_adapter.alpha"]));
    let policies = status(&b)["policies"].clone();
    assert_eq!(policies["allow_adapter.beta"], true);
    assert!(policies.get("allow_adapter.alpha").is_none(), "{policies}");
}

#[test]
fn adapter_denylist_overrides_allow_after_merge() {
    let (sandbox, a, b) = pair("denylist-merge");
    std::fs::write(
        a.join("adapters.json"),
        r#"[{"id":"alpha","command":"/bin/echo","args":["{{content}}"]},{"id":"beta","command":"/bin/true"}]"#,
    )
    .unwrap();
    policy(&a, "allow_adapter.alpha", "true");
    policy(&b, "deny_adapter.alpha", "true");
    ok(&import_args(&a, &sealed(&sandbox, &b, &a, "1500")));
    let listed = json(&ok(&["capabilities", "--dir", text(&a)]));
    let ids: Vec<&str> =
        listed["capabilities"].as_array().unwrap().iter().map(|entry| entry["id"].as_str().unwrap()).collect();
    assert!(!ids.contains(&"alpha"), "denied adapter must stay hidden");
    assert!(!ids.contains(&"beta"), "the allowlist still restricts other adapters");
}

/// Before the migration, `policy_unset` markers travelled, so any device could remove a
/// restriction everywhere. Now a marker counts only where the user set it.
#[test]
fn a_handoff_cannot_unset_a_restriction() {
    let (sandbox, a, b) = pair("unset");
    for dir in [&a, &b] {
        policy(dir, "deny_adapter.alpha", "true");
        policy(dir, "strict_synthesis", "true");
    }
    for name in ["deny_adapter.alpha", "strict_synthesis"] {
        ok(&["policy-unset", "--dir", text(&b), "--name", name, "--reason", "test", "--at", "1400"]);
    }
    let imported = json(&ok(&import_args(&a, &sealed(&sandbox, &b, &a, "1600"))));
    let left_out = imported["policies_not_applied"].as_array().unwrap();
    assert_eq!(left_out.len(), 2, "{imported}");
    let policies = status(&a)["policies"].clone();
    assert_eq!(policies["deny_adapter.alpha"], true);
    assert_eq!(policies["strict_synthesis"], true);
    assert!(!policies.to_string().contains("policy_unset"), "{policies}");

    // Where the user removed it, it stays removed.
    ok(&import_args(&b, &sealed(&sandbox, &a, &b, "1700")));
    assert!(status(&b)["policies"].get("deny_adapter.alpha").is_none());
}

/// A device that writes the marker directly instead of through the CLI.
#[test]
fn a_forged_unset_marker_is_ignored() {
    let (sandbox, dir, mut phone) = with_phone("unset-forged");
    policy(&dir, "strict_synthesis", "true");
    let mut state = state_with_memory("mem-1", "x");
    state.policies.insert("policy_unset.strict_synthesis".to_string(), true);
    state.policies.insert("strict_synthesis".to_string(), false);
    ok(&import_args(&dir, &write(&sandbox, "unset.twph", &phone.handoff(&dir, 4000, &state))));
    assert_eq!(status(&dir)["policies"], serde_json::json!({"strict_synthesis": true}));
}

// --- what an enrolled but hostile device can send ---

fn task(id: &str, index: u32, goal: &str, at: i64) -> TaskCheckpoint {
    let step = CheckpointStep {
        index,
        capability: "file.write".to_string(),
        scope: "note.txt".to_string(),
        status: StepStatus::Pending,
        evidence: Vec::new(),
        payload: None,
    };
    let mut task = TaskCheckpoint::new(id, goal, vec![step]);
    task.updated_at = at;
    task
}

/// Neither a newer nor an older copy of a task lets an external action run twice.
#[test]
fn a_handoff_never_makes_a_finished_effect_unknown() {
    let (sandbox, dir, mut phone) = with_phone("effects");
    let effect = |command: &str, operation: &str, extra: &[&str]| {
        let args = [command, "--dir", text(&dir), "--task", "task-1", "--operation", operation];
        node(&[&args[..], extra].concat())
    };
    let begin = |operation: &str, at: &str| {
        effect("begin-effect", operation, &["--capability", "file.write", "--scope", "note.txt", "--at", at])
    };
    let allow = |at: &str| {
        ok(&["authorize", "--dir", text(&dir), "--task", "task-1", "--capability", "file.write", "--scope", "note.txt", "--at", at]);
    };
    ok(&["add-task", "--dir", text(&dir), "--task-id", "task-1", "--goal", "write", "--capability", "file.write", "--scope", "note.txt", "--at", "2000"]);
    allow("2010");
    assert!(begin("op-1", "2020").0);
    assert!(effect("finish-effect", "op-1", &["--outcome", "succeeded", "--at", "2030"]).0);

    // The phone's newer copy does not know the effect.
    let mut state = SubstrateState::new();
    state.put_task(task("task-1", 0, "changed on the phone", 3000)).unwrap();
    ok(&import_args(&dir, &write(&sandbox, "newer.twph", &phone.handoff(&dir, 3000, &state))));
    allow("3010");
    let (success, output) = begin("op-1", "3020");
    assert!(!success && output.contains("AlreadyPerformed"), "{output}");

    // An older copy does not replace ours, but it knows of another effect.
    let mut older = task("task-1", 0, "old", 2500);
    older.begin_effect("op-2", "file.write", "note.txt", 2400).unwrap();
    older.finish_effect("op-2", EffectOutcome::Succeeded, 2450).unwrap();
    older.updated_at = 2500;
    state.put_task(older).unwrap();
    ok(&import_args(&dir, &write(&sandbox, "older.twph", &phone.handoff(&dir, 3100, &state))));
    assert!(state_text(&dir).contains("changed on the phone"));
    let (success, output) = begin("op-2", "3200");
    assert!(!success && output.contains("AlreadyPerformed"), "{output}");
}

#[test]
fn a_completed_step_cannot_simply_be_left_out() {
    let (sandbox, dir, mut phone) = with_phone("left-out");
    let mut done = task("task-1", 0, "g", 2000);
    done.steps.extend(task("task-1", 1, "g", 2000).steps);
    done.steps[1].status = StepStatus::Completed;
    let mut state = SubstrateState::new();
    state.put_task(done).unwrap();
    ok(&import_args(&dir, &write(&sandbox, "one.twph", &phone.handoff(&dir, 2100, &state))));
    state.put_task(task("task-1", 0, "g", 3000)).unwrap();
    let file = write(&sandbox, "two.twph", &phone.handoff(&dir, 3100, &state));
    refused(&import_args(&dir, &file), "would regress completed steps [1]");
    // Nor by numbering the steps in another way.
    state.put_task(task("task-1", 1, "g", 3000)).unwrap();
    let file = write(&sandbox, "three.twph", &phone.handoff(&dir, 3200, &state));
    assert_eq!(report(&import_args(&dir, &file))["records_refused"].as_array().unwrap().len(), 1);
    let view = json(&ok(&["task", "--dir", text(&dir), "--task", "task-1"]));
    assert_eq!(view["open_steps"], serde_json::json!([0]), "{view}");
}

/// Other devices cannot fill a state so far that revoking them does not fit any more.
#[test]
fn space_for_a_revocation_is_kept_free() {
    let (sandbox, dir, mut phone) = with_phone("full");
    let mut state = SubstrateState::new();
    let part = "x".repeat(3 * 1024 * 1024);
    for index in 0..5 {
        state.tasks.clear();
        state.put_task(task(&format!("task-{index}"), 0, &part, 2000)).unwrap();
        let file = write(&sandbox, "part.twph", &phone.handoff(&dir, 3000 + index, &state));
        // The fifth part would fit into 16 MiB, but it ends inside the last one.
        if index < 4 {
            ok(&import_args(&dir, &file));
        } else {
            refused(&import_args(&dir, &file), "reserved for revocations");
        }
    }
    // Handoffs without content are not free either: each one adds to the audit chain.
    state.tasks.clear();
    let room = (15 << 20) - show(&dir)["state_bytes"].as_u64().unwrap();
    assert!(room > 1 << 20, "{room}");
    state.put_task(task("rest", 0, &"x".repeat(room as usize - 2000), 2000)).unwrap();
    ok(&import_args(&dir, &write(&sandbox, "rest.twph", &phone.handoff(&dir, 3100, &state))));
    state.tasks.clear();
    let file = sandbox.file("empty.twph");
    let accepted = (0..20).take_while(|index| {
        std::fs::write(&file, phone.handoff(&dir, 3200 + index, &state)).unwrap();
        node(&import_args(&dir, &file)).0
    });
    assert!((1..10).contains(&accepted.count()));
    revoke(&dir, "android-1");
    assert_eq!(status(&dir)["revoked_devices"], 1);
}

#[test]
fn absurd_numbers_in_a_handoff_do_no_harm() {
    let (sandbox, dir, mut phone) = with_phone("numbers");
    let own = device_id(&dir);
    let version = |device: &str, counter: u64, value: Option<&str>| Version {
        clock: Clock(std::iter::once((device.to_string(), counter)).collect()),
        value: value.map(str::to_string),
    };
    let last = 1 << 53;

    // Steps that are not at their position, and counters that no device reached by counting,
    // also those of a third device. The rest of the same handoff counts.
    let mut state = SubstrateState::new();
    state.put_task(task("task-1", 999, "g", 2000)).unwrap();
    state.put_task(task("task-2", 0, "g", 2000)).unwrap();
    state.merge_memory("bad-1", &[version(&own, u64::MAX, Some("x"))]).unwrap();
    state.merge_memory("bad-2", &[version(&own, last + 1, Some("x"))]).unwrap();
    state.merge_memory("bad-3", &[version("node-third", u64::MAX, None)]).unwrap();
    state.merge_memory("good", &[version("android-1", 1, Some("x"))]).unwrap();
    state.merge_memory("last", &[version(&own, last, Some("x"))]).unwrap();
    let report = report(&import_args(&dir, &write(&sandbox, "all.twph", &phone.handoff(&dir, 3000, &state))));
    let refused_records = report["records_refused"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect::<Vec<_>>();
    assert_eq!(refused_records, [
        "memory bad-1: impossible counter",
        "memory bad-2: impossible counter",
        "memory bad-3: impossible counter",
        "task task-1: its steps are not numbered in order",
    ]);
    assert_eq!((&report["memories_merged"], &report["tasks_added"]), (&2.into(), &1.into()));
    assert_eq!((&show(&dir)["memories"], &show(&dir)["tombstones"], &show(&dir)["tasks"]), (&2.into(), &0.into(), &1.into()));

    // The user can still delete the memory with the used-up counter, and a device that has the
    // same version takes the deletion.
    let third = sandbox.dir("third");
    join(&dir, &third, "3100");
    let exchange = |from: &std::path::Path, to: &std::path::Path, at: &str| {
        let report = json(&ok(&import_args(to, &sealed(&sandbox, from, to, at))));
        assert_eq!(report["records_refused"].as_array().unwrap().len(), 0, "{report}");
    };
    exchange(&dir, &third, "3200");
    refused(&["add-memory", "--dir", text(&dir), "--memory-id", "last", "--content", "y"], "used up");
    ok(&["delete-memory", "--dir", text(&dir), "--memory-id", "last", "--at", "3300"]);
    exchange(&dir, &third, "3400");
    assert_eq!((&show(&third)["memories"], &show(&third)["tombstones"]), (&1.into(), &1.into()));
    exchange(&third, &dir, "3500");
}

/// A new task under an old id would take over the effects of the old one.
#[test]
fn a_task_that_did_something_is_not_replaced() {
    let sandbox = Sandbox::new("replace");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    let add = |goal: &str| {
        node(&["add-task", "--dir", text(&dir), "--task-id", "t", "--goal", goal, "--steps", "file.write:a.md,file.write:b.md", "--at", "1100"])
    };
    assert!(add("one").0 && add("two").0);
    ok(&["authorize", "--dir", text(&dir), "--task", "t", "--capability", "file.write", "--scope", "a.md", "--at", "1200"]);
    let run = || json(&ok(&["run-plan", "--dir", text(&dir), "--task", "t", "--content", "x", "--at", "1300"]));
    assert_eq!(run()["executed"].as_array().unwrap().len(), 1);
    let (success, output) = add("three");
    assert!(!success && output.contains("use a new task id"), "{output}");

    // A step whose effect ran, but which was not marked as done, does not stop the others.
    ok(&["authorize", "--dir", text(&dir), "--task", "t", "--capability", "file.write", "--scope", "b.md", "--at", "1400"]);
    for command in [&["begin-effect", "--capability", "file.write", "--scope", "b.md"][..], &["finish-effect", "--outcome", "succeeded"]] {
        ok(&[command, &["--dir", text(&dir), "--task", "t", "--operation", "step-1", "--at", "1400"]].concat());
    }
    let report = run();
    assert!(report["skipped"][0]["reason"].as_str().unwrap().contains("already performed"), "{report}");
    assert!(!dir.join("effects/b.md").exists());
}

// --- the shared directory ---

fn sync(dir: &std::path::Path, mailbox: &std::path::Path, extra: &[&str]) -> serde_json::Value {
    let args = ["sync", "--dir", text(dir), "--mailbox", text(mailbox), "--passphrase", "handoff"];
    json(&ok(&[&args[..], extra].concat()))
}

#[test]
fn sync_imports_mailbox_handoffs_once() {
    let (sandbox, a, b) = pair("sync");
    let mailbox = sandbox.file("mailbox");
    std::fs::create_dir_all(&mailbox).unwrap();
    add_memory(&a, "mem-1", "via mailbox");
    std::fs::rename(sealed(&sandbox, &a, &b, "1400"), mailbox.join("a.twph")).unwrap();
    std::fs::write(mailbox.join("b.twph"), b"garbage").unwrap();
    let first = sync(&b, &mailbox, &[]);
    assert_eq!((&first["processed"], &first["imported"]), (&2.into(), &1.into()));
    assert_eq!(first["results"][1]["status"], "refused");
    assert_eq!(show(&b)["memories"], 1);
    let second = sync(&b, &mailbox, &[]);
    assert_eq!(second["imported"], 0);
    assert_eq!(second["results"][0]["status"], "already_seen");

    // The list of seen files is only a shortcut: without it the sequence still refuses.
    std::fs::remove_file(b.join("sync-seen.json")).unwrap();
    let third = sync(&b, &mailbox, &[]);
    assert_eq!(third["imported"], 0);
    assert!(third["results"][0]["error"].as_str().unwrap().contains("not newer"));
    assert_eq!(json(&ok(&["verify", "--dir", text(&b)]))["ok"], true);
}

#[test]
fn sync_watch_runs_bounded() {
    let (sandbox, a, b) = pair("sync-watch");
    let mailbox = sandbox.file("mailbox");
    std::fs::create_dir_all(&mailbox).unwrap();
    add_memory(&a, "mem-1", "watched");
    std::fs::rename(sealed(&sandbox, &a, &b, "1400"), mailbox.join("a.twph")).unwrap();
    let report = sync(&b, &mailbox, &["--watch", "true", "--interval-seconds", "0", "--max-runs", "2"]);
    assert_eq!((&report["runs"], &report["imported"]), (&2.into(), &1.into()));
    assert_eq!(report["last"]["imported"], 0);
    assert_eq!(show(&b)["memories"], 1);
}

#[test]
fn text_from_another_device_does_not_act_on_the_terminal() {
    let (sandbox, dir, mut phone) = with_phone("terminal");
    let name = "task-\u{9b}2J\u{202e}\u{7f}é";
    let mut state = SubstrateState::new();
    state.put_task(task(name, 7, "g", 2000)).unwrap();
    let file = write(&sandbox, "one.twph", &phone.handoff(&dir, 3000, &state));
    let output = ok(&import_args(&dir, &file));
    assert!(!output.contains(['\u{9b}', '\u{202e}', '\u{7f}']) && output.contains('é'), "{output:?}");
    assert_eq!(json(&output)["records_refused"][0], format!("task {name}: its steps are not numbered in order"), "the value is the same");

    // An error message is not JSON; it shows escape sequences as text too.
    let name = "task-\u{1b}[2J\u{202e}";
    let mut done = task(name, 0, "g", 3100);
    done.steps[0].status = StepStatus::Completed;
    let mut state = SubstrateState::new();
    state.put_task(done).unwrap();
    ok(&import_args(&dir, &write(&sandbox, "two.twph", &phone.handoff(&dir, 3200, &state))));
    state.put_task(task(name, 0, "g", 3300)).unwrap();
    let (success, output) = node(&import_args(&dir, &write(&sandbox, "three.twph", &phone.handoff(&dir, 3400, &state))));
    assert!(!success && output.contains("task-\\u001b[2J\\u202e would regress"), "{output:?}");
    assert!(!output.contains(['\u{1b}', '\u{202e}']), "{output:?}");
}

/// The run that finds a bad record is not the last one, so the report of all runs names it.
#[test]
fn sync_watch_names_every_refused_record() {
    let (sandbox, dir, mut phone) = with_phone("sync-refused");
    let mailbox = sandbox.file("mailbox");
    std::fs::create_dir_all(&mailbox).unwrap();
    let mut state = SubstrateState::new();
    state.put_task(task("task-\u{1b}[2J", 7, "g", 2000)).unwrap();
    std::fs::write(mailbox.join("p.twph"), phone.handoff(&dir, 3000, &state)).unwrap();
    let args = ["sync", "--dir", text(&dir), "--mailbox", text(&mailbox), "--passphrase", "handoff", "--watch", "true",
        "--interval-seconds", "0", "--max-runs", "2"];
    let output = command(&args).output().unwrap();
    assert!(output.status.success());
    let report = json(&String::from_utf8(output.stdout).unwrap());
    let expected = "task task-\u{1b}[2J: its steps are not numbered in order";
    assert_eq!(report["records_refused"], serde_json::json!([{"file": "p.twph", "record": expected}]), "{report}");
    assert_eq!(report["last"]["records_refused"], serde_json::json!([]));
    // A server or an endless watch has only this line, and it cannot control the terminal.
    let line = String::from_utf8(output.stderr).unwrap();
    assert!(line.contains("left out") && line.contains("not numbered in order"), "{line}");
    assert!(!line.contains('\u{1b}'), "{line:?}");
}

#[test]
fn sync_publish_writes_one_file_for_each_device() {
    let sandbox = Sandbox::new("sync-publish");
    let (a, b, c) = (sandbox.dir("a"), sandbox.dir("b"), sandbox.dir("c"));
    let mailbox = sandbox.file("mailbox");
    std::fs::create_dir_all(&mailbox).unwrap();
    init(&a, "1000");
    join(&a, &b, "1100");
    join(&a, &c, "1150");
    add_memory(&a, "mem-1", "published");
    assert_eq!(sync(&a, &mailbox, &["--publish", "true"])["published"], 2);
    let published = sync(&b, &mailbox, &[]);
    assert_eq!(published["imported"], 1, "only the file for this device");
    assert_eq!(sync(&c, &mailbox, &[])["imported"], 1);
    let again = sync(&a, &mailbox, &[]);
    assert!(again["results"].as_array().unwrap().iter().all(|row| row["status"] == "own_handoff"));
}

// --- audit segments ---

fn segment(sandbox: &Sandbox, dir: &std::path::Path, name: &str) -> std::path::PathBuf {
    let out = sandbox.file(name);
    ok(&["audit-export", "--dir", text(dir), "--out", text(&out)]);
    out
}

#[test]
fn audit_segment_is_signed_and_verifiable() {
    let sandbox = Sandbox::new("audit-segment");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    add_memory(&dir, "mem-1", "audited");
    ok(&["delete-memory", "--dir", text(&dir), "--memory-id", "mem-1", "--at", "1200"]);
    let file = segment(&sandbox, &dir, "audit.twas");
    let verified = json(&ok(&["audit-verify", "--in", text(&file)]));
    assert_eq!((&verified["chain_verified"], &verified["entries"]), (&true.into(), &2.into()));
    assert_eq!(verified["device_id"], key(&dir)["device_id"]);
    assert_eq!(verified["head"], status(&dir)["audit_head"]);
    let bytes = std::fs::read(&file).unwrap();
    for at in [0, 4, 20, bytes.len() / 2, bytes.len() - 1] {
        let tampered = write(&sandbox, "tampered.twas", &flipped(&bytes, at));
        let (success, output) = node(&["audit-verify", "--in", text(&tampered)]);
        assert!(!success, "byte {at} must be covered: {output}");
    }
    let last = write(&sandbox, "tampered.twas", &flipped(&bytes, bytes.len() - 1));
    refused(&["audit-verify", "--in", text(&last)], "signature does not verify");
    let short = write(&sandbox, "short.twas", &bytes[..bytes.len() - 1]);
    refused(&["audit-verify", "--in", text(&short)], "audit segment");
}

/// A device's segments must continue each other. Someone with an older copy, or a device that
/// rewrote its history, is noticed.
#[test]
fn audit_import_holds_a_device_to_its_history() {
    let (sandbox, a, b) = pair("audit-import");
    add_memory(&a, "mem-1", "audited");
    let copy = sandbox.dir("copy");
    let first = segment(&sandbox, &a, "one.twas");
    assert!(std::process::Command::new("cp").args(["-R", text(&a), text(&copy)]).status().unwrap().success());
    let entries = status(&a)["audit_entries"].as_u64().unwrap();
    let before = status(&b)["audit_entries"].as_u64().unwrap();
    let args = |file: &std::path::Path| ["audit-import", "--dir", text(&b), "--in", text(file)].map(str::to_string);
    let run = |file: &std::path::Path| {
        let args = args(file);
        node(&args.iter().map(String::as_str).collect::<Vec<_>>())
    };
    let imported = json(&run(&first).1);
    assert_eq!((&imported["entries"], &imported["already_imported"]), (&entries.into(), &false.into()));
    assert_eq!(imported["local_audit_entries"], before + 1);
    let again = json(&run(&first).1);
    assert_eq!((&again["already_imported"], &again["local_audit_entries"]), (&true.into(), &(before + 1).into()));

    add_memory(&a, "mem-2", "more");
    let longer = segment(&sandbox, &a, "two.twas");
    assert_eq!(json(&run(&longer).1)["new_entries"], 1);
    let (success, output) = run(&first);
    assert!(!success && output.contains("does not continue"), "an older segment: {output}");

    // The same key, but another history of at least the same length.
    add_memory(&copy, "mem-3", "other");
    add_memory(&copy, "mem-4", "other");
    let (success, output) = run(&segment(&sandbox, &copy, "forked.twas"));
    assert!(!success && output.contains("does not continue"), "a rewritten history: {output}");
    assert_eq!(json(&ok(&["verify", "--dir", text(&b)]))["ok"], true);
}

#[test]
fn audit_import_needs_a_signer_from_our_own_log() {
    let (sandbox, a, b) = pair("audit-signer");
    let stranger = sandbox.dir("stranger");
    init(&stranger, "1000");
    let foreign = segment(&sandbox, &stranger, "foreign.twas");
    refused(&["audit-import", "--dir", text(&a), "--in", text(&foreign)], "another identity");
    refused(&["audit-verify", "--dir", text(&a), "--in", text(&foreign)], "another identity");

    // A revoked device stays a witness of what it did; the answer says what it is now.
    let witness = segment(&sandbox, &b, "b.twas");
    revoke(&a, &device_id(&b));
    let imported = json(&ok(&["audit-import", "--dir", text(&a), "--in", text(&witness)]));
    assert_eq!(imported["signer_status"], "revoked");
}

// --- secrets on the command line ---

#[test]
fn passphrase_file_must_be_private() {
    use std::os::unix::fs::PermissionsExt;
    let (sandbox, a, b) = pair("passphrase-file");
    add_memory(&a, "mem-1", "from a file passphrase");
    let passphrase = write(&sandbox, "pass.txt", b"a passphrase from a file\n");
    std::fs::set_permissions(&passphrase, std::fs::Permissions::from_mode(0o600)).unwrap();
    let out = sandbox.file("a.twph");
    let seal = [
        "seal-handoff", "--dir", text(&a), "--to", &device_id(&b), "--out", text(&out), "--passphrase-file",
        text(&passphrase),
    ];
    ok(&seal);
    ok(&["import-handoff", "--dir", text(&b), "--in", text(&out), "--passphrase-file", text(&passphrase)]);
    assert_eq!(show(&b)["memories"], 1);
    for mode in [0o644, 0o640, 0o604] {
        std::fs::set_permissions(&passphrase, std::fs::Permissions::from_mode(mode)).unwrap();
        refused(&seal, "must not be readable by group or others");
    }
}

#[test]
fn secrets_are_refused_as_arguments_and_accepted_on_stdin() {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let sandbox = Sandbox::new("arguments");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    let out = sandbox.file("backup.twph");
    let direct = |args: &[&str]| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_traceweave-node"));
        command.args(args);
        command
    };
    for name in ["passphrase", "seal-passphrase", "token", "tokens", "recovery-code", "recovery-secret"] {
        let option = format!("--{name}");
        let (success, output) =
            run(direct(&["export", "--dir", text(&dir), "--out", text(&out), &option, "a secret in the arguments"]));
        assert!(!success && output.contains(&format!("{option} is refused")), "{output}");
        assert!(!output.contains("a secret in the arguments"), "the secret must not be repeated: {output}");
    }
    assert!(!out.exists());

    let with_stdin = |secret: &str| {
        let mut child = direct(&["export", "--dir", text(&dir), "--out", text(&out), "--passphrase-stdin", "true"])
            .stdin(Stdio::piped())
            .stderr(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(secret.as_bytes()).unwrap();
        let output = child.wait_with_output().unwrap();
        (output.status.success(), String::from_utf8_lossy(&output.stderr).to_string())
    };
    let (success, output) = with_stdin("short\n");
    assert!(!success, "a short passphrase must be refused: {output}");
    assert!(!with_stdin("").0, "no passphrase is not an empty one");
    assert!(with_stdin(&passphrase("handoff")).0);
    ok(&["verify-state", "--in", text(&out), "--passphrase", "handoff"]);
    refused(
        &["verify-state", "--in", text(&out), "--passphrase", "handoff", "--passphrase-stdin", "true"],
        "one way only",
    );
}
