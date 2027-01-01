// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! `migrate` and `import-archive`: content comes over, authority does not, the source stays.

mod support;

use std::path::{Path, PathBuf};
use support::*;
use traceweave_crypto::envelope::{self, Unlock};
use traceweave_crypto::policy::purpose;

/// Every old file of a node, all with the same content.
const OLD: [(&str, &str); 6] = [
    ("state-v5.json", "state"),
    ("export.twpn1", "TWPN1"),
    ("export.twpn2", "TWPN2"),
    ("handoff.twph1", "TWPH1"),
    ("handoff.twph2", "TWPH2"),
    ("handoff.twph3", "TWPH3"),
];

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/tests/fixtures/legacy/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

/// The fixtures have a passphrase of their own, so it goes in without the test's suffix.
fn migrate(dir: &Path, file: &Path, passphrase: &str, extra: &[&str]) -> (bool, String) {
    let args = ["migrate", "--dir", text(dir), "--in", text(file), "--passphrase-env", "TW_OLD", "--at", "9000"];
    node_with_env(&[&args[..], extra].concat(), &[("TW_OLD", passphrase)])
}

const PASSPHRASE: &str = "correct horse battery";

fn write(sandbox: &Sandbox, name: &str, bytes: &[u8]) -> PathBuf {
    let path = sandbox.file(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

#[test]
fn every_old_node_file_migrates_and_stays_untouched() {
    let sandbox = Sandbox::new("migrate");
    for (name, format) in OLD {
        let dir = sandbox.dir(&format!("node-{name}"));
        let created = init(&dir, "1000");
        let source = write(&sandbox, name, &fixture(name));
        let (success, output) = migrate(&dir, &source, PASSPHRASE, &[]);
        assert!(success, "{name}: {output}");
        let result = json(&output);
        assert_eq!(result["from_format"], format, "{name}");
        assert_eq!(result["audit_chain_kept"], true);
        let dropped = result["dropped"].to_string();
        for what in ["1 grants", "old identity and its device list"] {
            assert!(dropped.contains(what), "{name}: the user is told: {dropped}");
        }
        assert_eq!(dropped.contains("old signature"), format.starts_with("TWPH"), "{name}: {dropped}");
        assert_eq!(std::fs::read(&source).unwrap(), fixture(name), "{name}: the source is only read");

        let state = opened(&dir).1;
        assert!(state["memories"].to_string().contains("tea before coffee"));
        assert_eq!(state["tasks"]["task-1"]["needs_authorization"], true);
        assert_eq!(state["grants"], serde_json::json!([]));
        assert_eq!(state["policies"], serde_json::json!({"strict_synthesis": true}), "{name}");
        let show = show(&dir);
        assert_eq!((&show["memories"], &show["tombstones"], &show["tasks"]), (&1.into(), &1.into(), &1.into()));
        // The identity is the one this node made, with this node as its only device.
        assert_eq!(key(&dir)["identity_id"], created["identity_id"]);
        assert_eq!(status(&dir)["active_devices"], 1);
        assert_eq!(json(&ok(&["verify", "--dir", text(&dir)]))["ok"], true);
    }
}

#[test]
fn migrate_merges_into_a_node_that_already_has_content() {
    let sandbox = Sandbox::new("migrate-merge");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    ok(&["add-memory", "--dir", text(&dir), "--memory-id", "mine", "--content", "kept", "--at", "1100"]);
    let source = write(&sandbox, "old.json", &fixture("state-v5.json"));
    let (success, output) = migrate(&dir, &source, PASSPHRASE, &[]);
    assert!(success, "{output}");
    let result = json(&output);
    assert_eq!(result["audit_chain_kept"], false);
    assert!(result["dropped"].to_string().contains("the old audit chain (8 entries)"), "{result}");
    assert_eq!(show(&dir)["memories"], 2);
    // A second time adds nothing.
    assert!(migrate(&dir, &source, PASSPHRASE, &[]).0);
    assert_eq!((&show(&dir)["memories"], &show(&dir)["tasks"]), (&2.into(), &1.into()));
}

/// An old state may hold what a handoff could not bring. It is left out by name, also on a new node.
#[test]
fn impossible_old_records_are_left_out() {
    let sandbox = Sandbox::new("migrate-impossible");
    let mut old: serde_json::Value = serde_json::from_slice(&fixture("state-v5.json")).unwrap();
    let mut wrong = old["tasks"]["task-1"].clone();
    wrong["task_id"] = "task-2".into();
    wrong["steps"][0]["index"] = 7.into();
    old["tasks"]["task-2"] = wrong;
    for (id, counter) in [("last", 1u64 << 53), ("beyond", (1 << 53) + 1)] {
        old["memories"][id] = serde_json::json!([{"clock": {"node-old": counter}, "value": "x"}]);
    }
    // A deletion in a memory with such a counter still is one.
    old["memories"]["deleted"] = serde_json::json!([{"clock": {"node-old": (1u64 << 60) + 1}, "value": null}]);
    let source = write(&sandbox, "old.json", old.to_string().as_bytes());
    for used in [false, true] {
        let dir = sandbox.dir(if used { "used" } else { "new" });
        init(&dir, "1000");
        if used {
            ok(&["add-memory", "--dir", text(&dir), "--memory-id", "mine", "--content", "kept", "--at", "1100"]);
        }
        let (success, output) = migrate(&dir, &source, PASSPHRASE, &[]);
        assert!(success, "{output}");
        let merged = &json(&output)["merged"];
        assert_eq!(merged["records_refused"], serde_json::json!([
            "memory beyond: impossible counter", "task task-2: its steps are not numbered in order",
        ]), "{output}");
        assert_eq!((&merged["memories_merged"], &merged["tasks_added"]), (&4.into(), &1.into()), "{output}");
        assert!(output.contains("keep it: some of its records are nowhere else") && !output.contains("destroy"), "{output}");
        assert_eq!(show(&dir)["tombstones"], 2, "the fixture has one deletion of its own");
        let state = opened(&dir).1;
        assert!(state["memories"].get("beyond").is_none() && state["memories"].get("last").is_some());
        assert!(state["tasks"].get("task-2").is_none() && state["tasks"].get("task-1").is_some());
    }
}

#[test]
fn a_damaged_old_file_or_wrong_passphrase_changes_nothing() {
    let sandbox = Sandbox::new("migrate-bad");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    let before = std::fs::read(dir.join("state.bin")).unwrap();
    for (name, format) in OLD {
        let good = fixture(name);
        if format != "state" && format != "TWPH1" {
            let (success, output) = migrate(&dir, &write(&sandbox, name, &good), "another passphrase", &[]);
            assert!(!success, "{name}: {output}");
            let (success, output) = migrate(&dir, &write(&sandbox, name, &flipped(&good, good.len() - 1)), PASSPHRASE, &[]);
            assert!(!success, "{name}, changed: {output}");
        }
        for (what, bytes) in [
            ("cut", good[..good.len() - 1].to_vec()),
            ("longer", [good.as_slice(), b"x"].concat()),
            ("another magic", flipped(&good, 0)),
        ] {
            let (success, output) = migrate(&dir, &write(&sandbox, name, &bytes), PASSPHRASE, &[]);
            assert!(!success, "{name}, {what}: {output}");
        }
    }
    // An old state with a broken audit chain is not taken over.
    let mut state: serde_json::Value = serde_json::from_slice(&fixture("state-v5.json")).unwrap();
    state["audit"]["entries"].as_array_mut().unwrap().remove(2);
    assert!(!migrate(&dir, &write(&sandbox, "chain.json", state.to_string().as_bytes()), PASSPHRASE, &[]).0);
    state["version"] = 99.into();
    assert!(!migrate(&dir, &write(&sandbox, "version.json", state.to_string().as_bytes()), PASSPHRASE, &[]).0);
    // Current files do not belong here.
    let (success, output) = migrate(&dir, &dir.join("state.bin"), PASSPHRASE, &[]);
    assert!(!success && output.contains("current format"), "{output}");
    assert_eq!(std::fs::read(dir.join("state.bin")).unwrap(), before);
}

/// An old node directory is never written to: not by init, not by any other command.
#[test]
fn an_old_node_directory_is_left_alone() {
    let sandbox = Sandbox::new("old-directory");
    let dir = sandbox.dir("old");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("state.bin"), fixture("state-v5.json")).unwrap();
    std::fs::write(dir.join("device.key"), [7u8; 32]).unwrap();
    refused(&["show", "--dir", text(&dir)], "migrate --dir NEW --in OLD/state.bin");
    refused(&["add-memory", "--dir", text(&dir), "--content", "x"], "migrate --dir NEW --in OLD/state.bin");
    refused(&["init", "--dir", text(&dir), "--key-files", "true"], "an older version");
    std::fs::remove_file(dir.join("state.bin")).unwrap();
    refused(&["init", "--dir", text(&dir), "--key-files", "true"], "device.key of an older version");
    assert_eq!(std::fs::read(dir.join("device.key")).unwrap(), [7u8; 32]);
}

// --- archives from the phone ---

#[test]
fn an_old_phone_archive_merges_history_without_grants() {
    let sandbox = Sandbox::new("old-archive");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    let source = write(&sandbox, "phone.taos", &fixture("archive-v3.taos"));
    let label = ["--from-device", "old-phone"];
    assert!(!migrate(&dir, &source, "another passphrase", &label).0);
    let bytes = fixture("archive-v3.taos");
    // Version, iteration count and content: all of the header is authenticated.
    for at in [4, 6, 12, bytes.len() - 1] {
        let bad = write(&sandbox, "bad.taos", &flipped(&bytes, at));
        assert!(!migrate(&dir, &bad, PASSPHRASE, &label).0, "byte {at}");
    }
    assert_eq!(show(&dir)["memories"], 0);
    let (success, output) = migrate(&dir, &source, PASSPHRASE, &label);
    assert!(success, "{output}");
    let show = show(&dir);
    assert_eq!((&show["memories"], &show["tombstones"], &show["tasks"], &show["grants"]), (&1.into(), &1.into(), &1.into(), &0.into()));
    assert!(state_text(&dir).contains("call the dentist"));
    assert_eq!(json(&ok(&["verify", "--dir", text(&dir)]))["ok"], true);
}

const ARCHIVE: &str = r#"{
  "format": "com.inceptless.traceweave.memory", "schemaVersion": 6, "exportedAt": 4000,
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

/// Written as the phone writes it: the same envelope, purpose and context.
fn archive(content: &str) -> Vec<u8> {
    envelope::seal(Unlock::Passphrase(&passphrase("phone")), purpose::SEALED_ARCHIVE, b"TAOS4", content.as_bytes()).unwrap()
}

#[test]
fn a_phone_archive_converts_and_merges_history_without_grants() {
    let sandbox = Sandbox::new("archive");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    let file = write(&sandbox, "phone.archive", &archive(ARCHIVE));
    let args = ["import-archive", "--dir", text(&dir), "--in", text(&file), "--from-device", "my-phone", "--passphrase"];
    refused(&[&args[..], &["other"]].concat(), "wrong passphrase");
    let merged = json(&ok(&[&args[..], &["phone"]].concat()));
    assert_eq!((&merged["memories"], &merged["tombstones"]), (&1.into(), &1.into()));
    assert_eq!((&merged["memories_merged"], &merged["tasks_added"]), (&2.into(), &1.into()));
    let show = show(&dir);
    assert_eq!((&show["memories"], &show["tombstones"], &show["tasks"], &show["grants"]), (&1.into(), &1.into(), &1.into(), &0.into()));
    assert!(!state_text(&dir).contains("should stay deleted"));
    assert_eq!(json(&ok(&["verify", "--dir", text(&dir)]))["ok"], true);
}

/// The current phone app writes digest version 3 with an origin, and says how many records it left out.
#[test]
fn an_incomplete_archive_says_so() {
    let sandbox = Sandbox::new("archive-incomplete");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    let row = r#"{"id": "a", "occurredAt": 1, "event": "x", "prevHash": "", "hash": "00", "digestVersion": 3, "origin": "local"}"#;
    let current = ARCHIVE.replace(r#""audit": []"#, &format!(r#""audit": [{row}], "auditReason": "rows_unverified", "omittedRecords": 2"#))
        .replace(r#""schemaVersion": 6"#, r#""schemaVersion": 7"#);
    let import = |content: &str, name: &str| {
        let file = write(&sandbox, name, &archive(content));
        node(&["import-archive", "--dir", text(&dir), "--in", text(&file), "--from-device", "my-phone", "--passphrase", "phone"])
    };
    let (success, output) = import(&current.replace("Records\": 2", "Records\": -2"), "bad");
    assert!(!success && output.contains("omitted records"), "{output}");
    assert_eq!(show(&dir)["memories"], 0);
    for (what, changed) in [
        ("unknown reason", current.replace("rows_unverified", "all_good")),
        ("data version", current.replace("Version\": 7", "Version\": 8")),
        ("data version", current.replace("\"schemaVersion\": 7,", "")),
        ("does not know", current.replace("Version\": 7", "Version\": 6")),
    ] {
        assert_ne!(changed, current);
        let (success, output) = import(&changed, "refused");
        assert!(!success && output.contains(what), "{output}");
    }
    let (success, output) = import(&current, "incomplete");
    assert!(success, "{output}");
    assert_eq!((&json(&output)["left_out_by_phone"], &json(&output)["memories"]), (&2.into(), &1.into()));
    assert_eq!(json(&output)["audit_trail_incomplete_by_phone"], "rows_unverified");
    let (_, output) = import(ARCHIVE, "complete");
    assert_eq!(json(&output)["left_out_by_phone"], 0);
}

/// An archive carries no signature, only a passphrase, so it cannot speak for a device.
#[test]
fn an_archive_cannot_claim_to_be_an_enrolled_device() {
    let sandbox = Sandbox::new("archive-label");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    Phone::enroll(&dir);
    let file = write(&sandbox, "phone.archive", &archive(ARCHIVE));
    let run = |label: &str| {
        node(&["import-archive", "--dir", text(&dir), "--in", text(&file), "--passphrase", "phone", "--from-device", label])
    };
    for label in ["android-1", &device_id(&dir), "", "a b"] {
        let (success, output) = run(label);
        assert!(!success, "{label:?}: {output}");
    }
    // Revoked is still taken: its records would be mistaken for the device's.
    revoke(&dir, "android-1");
    assert!(!run("android-1").0);
    // Another sealed file with the same passphrase is not an archive.
    let backup = sandbox.file("backup.twph");
    ok(&["export", "--dir", text(&dir), "--out", text(&backup), "--passphrase", "phone"]);
    refused(
        &["import-archive", "--dir", text(&dir), "--in", text(&backup), "--passphrase", "phone", "--from-device", "p"],
        "memory archive",
    );
    let old = write(&sandbox, "old.taos", &fixture("archive-v3.taos"));
    refused(
        &["import-archive", "--dir", text(&dir), "--in", text(&old), "--passphrase", "phone", "--from-device", "p"],
        "read it with migrate",
    );
    assert_eq!(show(&dir)["memories"], 0);
}
