// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Enrolment, key changes and recovery.

mod support;

use std::path::{Path, PathBuf};
use support::*;
use traceweave_crypto::recovery::RecoveryCode;
use traceweave_crypto::{KeyUsage, SigningKey};
use traceweave_portable::{DeviceKeyRequest, IdentityBook, RecoveryReason};

fn add_memory(dir: &Path, id: &str) {
    ok(&["add-memory", "--dir", text(dir), "--memory-id", id, "--content", id, "--at", "1200"]);
}

fn write(sandbox: &Sandbox, name: &str, bytes: &[u8]) -> PathBuf {
    let path = sandbox.file(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

fn code(init: &serde_json::Value) -> String {
    init["recovery_code"].as_str().unwrap().to_string()
}

fn backup(sandbox: &Sandbox, dir: &Path, name: &str) -> PathBuf {
    let out = sandbox.file(name);
    ok(&["export", "--dir", text(dir), "--out", text(&out), "--passphrase", "backup"]);
    out
}

fn records(dir: &Path) -> usize {
    json(&ok(&["identity-log", "--dir", text(dir)]))["records"].as_array().unwrap().len()
}

// --- enrolment ---

#[test]
fn enrolment_needs_the_signed_request_and_the_confirmed_key() {
    let sandbox = Sandbox::new("enrol");
    let (owner, new) = (sandbox.dir("owner"), sandbox.dir("new"));
    init(&owner, "1000");
    ok(&["init", "--dir", text(&new), "--key-files", "true", "--join", "true"]);
    let file = sandbox.file("request.json");
    let request = json(&ok(&["key-request", "--dir", text(&new), "--out", text(&file)]));
    let key_id = request["device_key_id"].as_str().unwrap();
    let trust = |file: &Path, key_id: &str| {
        node(&["trust", "--dir", text(&owner), "--request", text(file), "--device-key-id", key_id])
    };

    // The user has to repeat the key id; the file alone is not enough.
    refused(&["trust", "--dir", text(&owner), "--request", text(&file)], "compare it with the device");
    let (success, output) = trust(&file, &"0".repeat(96));
    assert!(!success && output.contains("device key id mismatch"), "{output}");

    // The proof of possession covers the device id and the key.
    let parsed: DeviceKeyRequest = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let mut renamed = parsed.clone();
    renamed.device_id = "somebody-else".to_string();
    let other = DeviceKeyRequest::new(&parsed.device_id, &Phone::new("x").key).unwrap();
    let mut swapped = parsed.clone();
    swapped.key = other.key;
    for bad in [renamed, swapped] {
        let file = write(&sandbox, "bad.json", &serde_json::to_vec(&bad).unwrap());
        let (success, output) = trust(&file, key_id);
        assert!(!success && output.contains("device request"), "{output}");
    }
    let bytes = std::fs::read(&file).unwrap();
    assert!(!trust(&write(&sandbox, "short.json", &bytes[..bytes.len() - 5]), key_id).0);
    assert_eq!(status(&owner)["active_devices"], 1);

    // Until it is enrolled the new node can neither send nor receive.
    refused(&["identity-import", "--dir", text(&new), "--in", text(&identity_log(&owner)), "--identity-id", &identity_id(&owner)], "does not enrol this device");
    refused(&["export", "--dir", text(&new), "--out", text(&file), "--passphrase", "x"], "no identity log yet");

    assert!(trust(&file, key_id).0);
    let log = identity_log(&owner);
    refused(&["identity-import", "--dir", text(&new), "--in", text(&log)], "repeat it as --identity-id");
    refused(&["identity-import", "--dir", text(&new), "--in", text(&log), "--identity-id", &"0".repeat(96)], "identity id mismatch");
    let bytes = std::fs::read(&log).unwrap();
    for at in [bytes.len() / 3, bytes.len() / 2, bytes.len() - 20] {
        let bad = write(&sandbox, "bad.log", &flipped(&bytes, at));
        let (success, output) =
            node(&["identity-import", "--dir", text(&new), "--in", text(&bad), "--identity-id", &identity_id(&owner)]);
        assert!(!success, "byte {at} of the log must be covered: {output}");
    }
    ok(&["identity-import", "--dir", text(&new), "--in", text(&log), "--identity-id", &identity_id(&owner)]);
    assert_eq!(status(&new)["device_status"], "active");
}

#[test]
fn only_the_owner_changes_the_identity_log() {
    let sandbox = Sandbox::new("owner-only");
    let (owner, other) = (sandbox.dir("owner"), sandbox.dir("other"));
    init(&owner, "1000");
    join(&owner, &other, "1100");
    let request = sandbox.file("third.json");
    let third = Phone::new("android-3");
    std::fs::write(&request, serde_json::to_vec(&DeviceKeyRequest::new("android-3", &third.key).unwrap()).unwrap()).unwrap();
    let key_id = third.key.public().id().to_hex();
    let reason = "does not hold the identity key";
    refused(&["trust", "--dir", text(&other), "--request", text(&request), "--device-key-id", &key_id], reason);
    refused(&["revoke", "--dir", text(&other), "--device-id", &device_id(&owner), "--reason", "x"], reason);
    refused(&["rotate-identity-key", "--dir", text(&other)], reason);
    refused(&["revoke", "--dir", text(&owner), "--device-id", &device_id(&owner), "--reason", "x"], "cannot revoke itself");
}

// --- key changes ---

#[test]
fn a_device_key_is_replaced_without_changing_the_device() {
    let sandbox = Sandbox::new("rotate-device");
    let (a, b) = (sandbox.dir("a"), sandbox.dir("b"));
    init(&a, "1000");
    join(&a, &b, "1100");

    // The owner signs the change itself.
    let before = key(&a);
    let stale = sealed(&sandbox, &a, &b, "1500");
    ok(&["rotate-device-key", "--dir", text(&a), "--at", "2000"]);
    let after = key(&a);
    assert_eq!(before["device_id"], after["device_id"]);
    assert_ne!(before["device_key_id"], after["device_key_id"]);
    assert_eq!(std::fs::read_dir(a.join("keys")).unwrap().count(), 3, "the old key is deleted");
    ok(&import_args(&b, &sealed(&sandbox, &a, &b, "2100")));
    refused(&import_args(&b, &stale), "device key was replaced");

    // The other node asks, keeps using its old key until the owner agreed, and then switches.
    let request = sandbox.file("new-key.json");
    let old = key(&b)["device_key_id"].clone();
    refused(&["rotate-device-key", "--dir", text(&b)], "--request-out");
    let asked = json(&ok(&["rotate-device-key", "--dir", text(&b), "--request-out", text(&request)]));
    assert_eq!(key(&b)["device_key_id"], old);
    ok(&import_args(&a, &sealed(&sandbox, &b, &a, "2200")));
    let key_id = asked["device_key_id"].as_str().unwrap();
    let args = ["trust", "--dir", text(&a), "--request", text(&request), "--device-key-id", key_id];
    refused(&args, "already enrolled");
    ok(&[&args[..], &["--replace", "true"]].concat());

    // Asking again after the owner agreed names the same key; a new one would lock the device out.
    let again = json(&ok(&["rotate-device-key", "--dir", text(&b), "--request-out", text(&sandbox.file("again.json"))]));
    assert_eq!(again["device_key_id"], asked["device_key_id"]);
    assert!(again["next"].as_str().unwrap().contains("identity-import"));

    let from_a = sealed(&sandbox, &a, &b, "2300");
    refused(&import_args(&b, &from_a), "addressed to another device");
    refused(&import_args(&a, &sealed(&sandbox, &b, &a, "2350")), "device key was replaced");
    ok(&["identity-import", "--dir", text(&b), "--in", text(&identity_log(&a))]);
    assert_eq!(key(&b)["device_key_id"], asked["device_key_id"]);
    ok(&import_args(&b, &from_a));
    ok(&import_args(&a, &sealed(&sandbox, &b, &a, "2400")));
    assert_eq!(std::fs::read_dir(b.join("keys")).unwrap().count(), 2);
}

#[test]
fn the_identity_key_is_replaced_and_the_identity_stays() {
    let sandbox = Sandbox::new("rotate-identity");
    let (a, b) = (sandbox.dir("a"), sandbox.dir("b"));
    init(&a, "1000");
    join(&a, &b, "1100");
    let log = json(&ok(&["identity-log", "--dir", text(&a)]));
    refused(&["rotate-identity-key", "--dir", text(&a), "--reason", "key-compromised"], "use recover");
    let rotated = json(&ok(&["rotate-identity-key", "--dir", text(&a), "--reason", "scheduled"]));
    assert_eq!(rotated["identity_id"], log["identity_id"]);
    assert_ne!(rotated["identity_key_id"], log["identity_key_id"]);
    ok(&import_args(&b, &sealed(&sandbox, &a, &b, "2100")));
    let learned = json(&ok(&["identity-log", "--dir", text(&b)]));
    assert_eq!(learned["identity_key_id"], rotated["identity_key_id"]);
    // The new key works.
    revoke(&a, &device_id(&b));
}

#[test]
fn a_new_recovery_code_replaces_the_old_one() {
    let sandbox = Sandbox::new("rotate-recovery");
    let dir = sandbox.dir("node");
    let old = code(&init(&dir, "1000"));
    let before = std::fs::read(dir.join("state.bin")).unwrap();
    let other = code(&init(&sandbox.dir("other"), "1000"));
    refused(&["rotate-recovery-key", "--dir", text(&dir), "--recovery-code", &other], "not the current recovery code");
    refused(&["rotate-recovery-key", "--dir", text(&dir), "--recovery-code", "ABCD"], "recovery code");
    refused(&["rotate-recovery-key", "--dir", text(&dir)], "missing recovery-code");
    assert_eq!(std::fs::read(dir.join("state.bin")).unwrap(), before);
    let new = code(&json(&ok(&["rotate-recovery-key", "--dir", text(&dir), "--recovery-code", &old])));
    assert_ne!(old, new);

    let file = backup(&sandbox, &dir, "backup.twph");
    let fresh = sandbox.dir("fresh");
    let id = identity_id(&dir);
    let args = [
        "recover", "--dir", text(&fresh), "--key-files", "true", "--in", text(&file), "--passphrase", "backup",
        "--reason", "key-lost", "--identity-id", &id, "--recovery-code",
    ];
    refused(&[&args[..], &[&old]].concat(), "recovery code does not match");
    ok(&[&args[..], &[&new]].concat());
}

/// Whoever found the old code also has the public log from before the change.
#[test]
fn a_replaced_recovery_code_cannot_take_the_identity_over() {
    let sandbox = Sandbox::new("old-code");
    let dir = sandbox.dir("node");
    let old = code(&init(&dir, "1000"));
    let read = || IdentityBook::from_canonical_bytes(&std::fs::read(identity_log(&dir)).unwrap()).unwrap();
    let mut fork = read();
    ok(&["rotate-recovery-key", "--dir", text(&dir), "--recovery-code", &old]);
    let truth = read();

    let stolen = SigningKey::from_secret(KeyUsage::Identity, &SigningKey::generate_secret(KeyUsage::Identity).unwrap()).unwrap();
    let recovery = RecoveryCode::parse(&old).unwrap().signing_key().unwrap();
    fork.recover_identity(&recovery, &stolen, RecoveryReason::KeyLost, 2000).unwrap();
    let mut finder = Phone::new("android-1");
    fork.enroll(&stolen, DeviceKeyRequest::new(&finder.id, &finder.key).unwrap(), 2001).unwrap();
    let file = write(&sandbox, "fork.json", &fork.canonical_bytes().unwrap());
    refused(&["identity-import", "--dir", text(&dir), "--in", text(&file)], "two conflicting continuations");
    // The same log inside a handoff that it would make valid.
    finder.book = fork;
    let file = write(&sandbox, "fork.twph", &finder.handoff(&dir, 4000, &state_with_memory("mem-1", "planted")));
    refused(&import_args(&dir, &file), "two conflicting continuations");

    let id = identity_id(&dir);
    refused(
        &["recover", "--dir", text(&dir), "--identity-id", &id, "--recovery-code", &old, "--reason", "key-compromised", "--keep-records", "1"],
        "recovery key was replaced",
    );
    assert_eq!(read(), truth);
    assert_eq!(show(&dir)["memories"], 0);
}

// --- recovery ---

#[test]
fn recovery_code_rebuilds_the_identity_and_revokes_lost_devices() {
    let sandbox = Sandbox::new("recovery");
    let (old, new) = (sandbox.dir("old"), sandbox.dir("new"));
    let secret = code(&init(&old, "1000"));
    let id = identity_id(&old);
    let mut phone = Phone::enroll(&old);
    add_memory(&old, "survives");
    ok(&[
        "add-task", "--dir", text(&old), "--task-id", "task-1", "--goal", "finish after recovery", "--capability",
        "file.write", "--scope", "note.txt", "--at", "2100",
    ]);
    ok(&["authorize", "--dir", text(&old), "--task", "task-1", "--capability", "file.write", "--scope", "note.txt", "--at", "2200"]);
    let file = backup(&sandbox, &old, "backup.twph");
    let old_entries = status(&old)["audit_entries"].as_u64().unwrap();

    let base = |passphrase: &'static str, id: &str, secret: &str| {
        [
            "recover", "--dir", text(&new), "--key-files", "true", "--in", text(&file), "--passphrase", passphrase,
            "--reason", "key-lost", "--at", "3000", "--identity-id", id, "--recovery-code", secret,
        ]
        .map(str::to_string)
    };
    let run = |args: &[String]| node(&args.iter().map(String::as_str).collect::<Vec<_>>());
    let stranger = code(&init(&sandbox.dir("stranger"), "1200"));
    for (args, reason) in [
        (base("other", &id, &secret), "wrong passphrase"),
        (base("backup", &"0".repeat(96), &secret), "identity id mismatch"),
        (base("backup", &id, &stranger), "recovery code does not match"),
    ] {
        let (success, output) = run(&args);
        assert!(!success && output.contains(reason), "{reason}: {output}");
        assert!(!output.contains(&secret) && !output.contains(&stranger), "a code must not be repeated");
        assert!(!new.exists(), "a refused recovery leaves nothing behind");
    }
    // One mistyped character is caught before anything is derived from it.
    let mut typo = secret.clone().into_bytes();
    typo[3] = if typo[3] == b'A' { b'B' } else { b'A' };
    assert!(!run(&base("backup", &id, std::str::from_utf8(&typo).unwrap())).0);

    let recovered = json(&run(&base("backup", &id, &secret)).1);
    assert_eq!((&recovered["memories"], &recovered["tasks"], &recovered["grants"]), (&1.into(), &1.into(), &0.into()));
    assert_eq!(recovered["devices_revoked"], 2, "the old node and the phone");
    assert_eq!(recovered["identity_id"], id);
    assert!(recovered["audit_entries"].as_u64().unwrap() > old_entries, "the backup's chain continues");
    let view = json(&ok(&["task", "--dir", text(&new), "--task", "task-1"]));
    assert_eq!(view["needs_authorization"], true);
    assert_eq!(json(&ok(&["verify", "--dir", text(&new)]))["ok"], true);
    let segment = sandbox.file("recovered.twas");
    ok(&["audit-export", "--dir", text(&new), "--out", text(&segment)]);
    let checked = json(&ok(&["audit-verify", "--dir", text(&new), "--in", text(&segment)]));
    assert_eq!((&checked["chain_verified"], &checked["entries"]), (&true.into(), &recovered["audit_entries"]), "{checked}");
    let status = status(&new);
    assert_eq!((&status["active_devices"], &status["revoked_devices"]), (&1.into(), &2.into()));

    // Neither lost device can deliver anything here, and a node that learns of the recovery
    // stops believing them too.
    phone.learn(&new);
    phone.sequence = 1000;
    let late = write(&sandbox, "late.twph", &phone.handoff(&new, 4000, &state_with_memory("mem-9", "late")));
    refused(&import_args(&new, &late), "device is revoked");
    let adopted = json(&ok(&["identity-import", "--dir", text(&old), "--in", text(&identity_log(&new))]));
    assert_eq!(adopted["device_status"], "revoked");
    // The old identity key is worth nothing any more.
    refused(&["revoke", "--dir", text(&old), "--device-id", &device_id(&new), "--reason", "x"], "was replaced");
}

#[test]
fn recovery_reads_backups_only() {
    let sandbox = Sandbox::new("recover-only-backups");
    let (dir, other) = (sandbox.dir("node"), sandbox.dir("other"));
    let secret = code(&init(&dir, "1000"));
    join(&dir, &other, "1100");
    let id = identity_id(&dir);
    let recover = |file: &Path| {
        let new = sandbox.dir("new");
        let args = [
            "recover", "--dir", text(&new), "--key-files", "true", "--in", text(file), "--passphrase", "handoff",
            "--reason", "key-lost", "--identity-id", &id, "--recovery-code", &secret,
        ];
        let result = node(&args);
        assert!(!new.exists());
        result
    };
    // A handoff was made for one device by one device; it is not a full backup of the owner.
    let (success, output) = recover(&sealed(&sandbox, &dir, &other, "1500"));
    assert!(!success && output.contains("not a backup"), "{output}");

    // A backup whose signer its own log does not know.
    let mut stranger = Phone::new("android-1");
    stranger.learn(&dir);
    let mut draft = stranger.draft(&dir, 1500, &state_with_memory("mem-1", "planted"));
    draft.recipient = [0; 48];
    let forged = write(&sandbox, "forged.twph", &seal("handoff", &draft.sign(&stranger.key)));
    let (success, output) = recover(&forged);
    assert!(!success && output.contains("backup signer: device key is not enrolled"), "{output}");

    // A complete backup of another person, with a valid signature of its own.
    let mut draft = Phone::new("android-1").draft(&dir, 1500, &state_with_memory("mem-1", "planted"));
    draft.recipient = [0; 48];
    let mut other_person = Phone::new("android-1");
    let mut own = other_person.draft(&dir, 1500, &state_with_memory("mem-1", "planted"));
    own.recipient = [0; 48];
    let foreign = write(&sandbox, "foreign.twph", &seal("handoff", &own.sign(&other_person.key)));
    let (success, output) = recover(&foreign);
    assert!(!success && output.contains("identity id mismatch"), "{output}");
}

/// Someone took the identity key and enrolled a device of their own.
#[test]
fn recovery_after_a_theft_discards_what_the_thief_signed() {
    let sandbox = Sandbox::new("theft");
    let (dir, other) = (sandbox.dir("node"), sandbox.dir("other"));
    let secret = code(&init(&dir, "1000"));
    join(&dir, &other, "1100");
    let id = identity_id(&dir);
    let good = records(&dir);
    let mut thief = Phone::enroll(&dir);
    ok(&import_args(&other, &sealed(&sandbox, &dir, &other, "1600")));
    assert_eq!(records(&other), good + 1, "the other node believed it");

    let base = ["recover", "--dir", text(&dir), "--identity-id", &id, "--recovery-code", &secret, "--reason"];
    refused(&[&base[..], &["key-compromised"]].concat(), "--keep-records N");
    refused(&[&base[..], &["key-lost", "--keep-records", "1"]].concat(), "belongs to --reason key-compromised");
    refused(&[&base[..], &["key-compromised", "--keep-records", "99"]].concat(), "has only");
    refused(&[&base[..], &["because"]].concat(), "--reason must be");
    let before = device_id(&dir);
    let keep = good.to_string();
    let recovered = json(&ok(&[&base[..], &["key-compromised", "--keep-records", &keep]].concat()));
    assert_eq!(recovered["records_discarded"], 1);
    assert_ne!(device_id(&dir), before, "the node continues under a new device id");
    assert_eq!(std::fs::read_dir(dir.join("keys")).unwrap().count(), 3, "the old keys are gone");
    let log = ok(&["identity-log", "--dir", text(&dir)]);
    assert!(!log.contains("android-1"), "the thief's device never existed: {log}");

    // The other node follows the recovery although it had seen the thief's record.
    let adopted = json(&ok(&["identity-import", "--dir", text(&other), "--in", text(&identity_log(&dir))]));
    assert_eq!(adopted["result"], serde_json::json!({"kind": "recovered", "discarded": 1}));
    assert_eq!(adopted["device_status"], "revoked", "every device has to be enrolled again");
    let file = write(&sandbox, "thief.twph", &thief.handoff(&dir, 4000, &state_with_memory("mem-1", "planted")));
    let (success, output) = node(&import_args(&dir, &file));
    assert!(!success, "{output}");

    // The other node comes back as a new device and keeps what it had.
    let request = sandbox.file("again.json");
    ok(&["key-request", "--dir", text(&other), "--out", text(&request), "--new-device", "true"]);
    trust(&dir, &request, &[]);
    ok(&["identity-import", "--dir", text(&other), "--in", text(&identity_log(&dir))]);
    add_memory(&other, "still-here");
    ok(&import_args(&dir, &sealed(&sandbox, &other, &dir, "4500")));
    assert_eq!(show(&dir)["memories"], 1);
}

/// The whole way: a node with history leaves the suite that failed. The id, the memories and the
/// other node's trust in the log survive, and every signed file works with the new kind of key.
#[test]
fn recovery_from_a_broken_algorithm_moves_to_a_stronger_one() {
    let sandbox = Sandbox::new("algorithm-failure");
    let (dir, other) = (sandbox.dir("node"), sandbox.dir("other"));
    let secret = code(&init(&dir, "1000"));
    let id = identity_id(&dir);
    join(&dir, &other, "1100");
    add_memory(&dir, "mem-1");
    let suite = |dir: &Path| json(&ok(&["identity-log", "--dir", text(dir)]))["identity_suite"].as_str().unwrap().to_string();
    let (first, second) = ("mldsa65-ecdsa-p256-sha512", "mldsa65-ecdsa-p256-sha512+slhdsa-sha2-192s");
    assert_eq!(suite(&dir), first);
    let args = [
        "recover", "--dir", text(&dir), "--identity-id", &id, "--recovery-code", &secret, "--reason", "algorithm-failure",
    ];
    assert_eq!(json(&ok(&args))["identity_suite"], second);
    assert_eq!((suite(&dir), identity_id(&dir), show(&dir)["memories"].as_u64()), (second.to_string(), id.clone(), Some(1)));
    let log = ok(&["identity-log", "--dir", text(&dir)]);
    assert!(log.contains("AlgorithmFailure"), "the reason is part of the signed record: {log}");

    // The other node follows, comes back as a new device and exchanges content.
    let adopted = json(&ok(&["identity-import", "--dir", text(&other), "--in", text(&identity_log(&dir))]));
    assert_eq!(adopted["device_status"], "revoked");
    let request = sandbox.file("again.json");
    ok(&["key-request", "--dir", text(&other), "--out", text(&request), "--new-device", "true"]);
    trust(&dir, &request, &[]);
    ok(&["identity-import", "--dir", text(&other), "--in", text(&identity_log(&dir))]);
    ok(&import_args(&other, &sealed(&sandbox, &dir, &other, "4500")));
    assert_eq!(show(&other)["memories"], 1);

    // Files signed by the identity key are larger now and still checked.
    let (plain, signed) = (write(&sandbox, "pin.json", br#"{"version":1,"max_age_ms":1000}"#), sandbox.file("pin.signed"));
    ok(&["pin-sign", "--dir", text(&dir), "--in", text(&plain), "--out", text(&signed)]);
    // Nothing listens there: the pin was accepted if the connection is what fails.
    let pull = ["sync-url", "--dir", text(&other), "--url", "https://127.0.0.1:1", "--token", "token-test-1234567890",
        "--require-signed-pins", "true", "--pin-file"];
    refused(&[&pull[..], &[text(&signed)]].concat(), "connect");
    refused(&[&pull[..], &[text(&plain)]].concat(), "sign");

    // A planned change stays with the stronger suite, and there is none after it.
    assert_eq!(json(&ok(&["rotate-identity-key", "--dir", text(&dir)]))["identity_suite"], second);
    refused(&["rotate-identity-key", "--dir", text(&dir), "--reason", "algorithm-migration"], "no stronger algorithm suite");
    refused(&args, "no stronger algorithm suite");
    assert_eq!(status(&dir)["active_devices"], 2, "nothing changed");
    assert_eq!(json(&ok(&[&args[..], &["--accept-same-suite", "true"]].concat()))["identity_suite"], second);
}

/// Neither a log cut before the move nor a backup from before it brings the weaker suite back.
#[test]
fn a_recovery_never_leads_back_to_the_weaker_suite() {
    let sandbox = Sandbox::new("no-way-back");
    let (dir, other, new) = (sandbox.dir("node"), sandbox.dir("other"), sandbox.dir("new"));
    let secret = code(&init(&dir, "1000"));
    let id = identity_id(&dir);
    join(&dir, &other, "1100");
    let keep = records(&dir).to_string();
    let old = backup(&sandbox, &dir, "old.twph");
    ok(&["rotate-identity-key", "--dir", text(&dir), "--reason", "algorithm-migration"]);
    ok(&["identity-import", "--dir", text(&other), "--in", text(&identity_log(&dir))]);
    let strong = "mldsa65-ecdsa-p256-sha512+slhdsa-sha2-192s";
    let base = ["--identity-id", &id, "--recovery-code", &secret, "--reason"];
    let stolen = ["recover", "--dir", text(&dir)];
    let recovered = json(&ok(&[&stolen[..], &base[..], &["key-compromised", "--keep-records", &keep]].concat()));
    assert_eq!((&recovered["identity_suite"], &recovered["records_discarded"]), (&strong.into(), &1.into()));
    let adopted = json(&ok(&["identity-import", "--dir", text(&other), "--in", text(&identity_log(&dir))]));
    assert_eq!(adopted["result"], serde_json::json!({"kind": "recovered", "discarded": 1}));
    let lost = ["recover", "--dir", text(&new), "--key-files", "true", "--in", text(&old), "--passphrase", "backup"];
    assert_eq!(json(&ok(&[&lost[..], &base[..], &["key-lost"]].concat()))["identity_suite"], strong);
}

#[test]
fn a_planned_migration_keeps_the_devices() {
    let sandbox = Sandbox::new("algorithm-migration");
    let (dir, other) = (sandbox.dir("node"), sandbox.dir("other"));
    init(&dir, "1000");
    join(&dir, &other, "1100");
    let rotated = json(&ok(&["rotate-identity-key", "--dir", text(&dir), "--reason", "algorithm-migration"]));
    assert_eq!(rotated["identity_suite"], "mldsa65-ecdsa-p256-sha512+slhdsa-sha2-192s");
    ok(&["identity-import", "--dir", text(&other), "--in", text(&identity_log(&dir))]);
    add_memory(&other, "mem-1");
    ok(&import_args(&dir, &sealed(&sandbox, &other, &dir, "4500")));
    assert_eq!((status(&dir)["active_devices"].clone(), show(&dir)["memories"].clone()), (2.into(), 1.into()));
}
