// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Where keys live, and what happens when the store, the disk or the process fails.

mod support;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use support::*;

fn add_memory(dir: &Path, id: &str) -> (bool, String) {
    node(&["add-memory", "--dir", text(dir), "--memory-id", id, "--content", "a private thought", "--at", "1200"])
}

fn files_in(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(files_in(&path));
        } else {
            found.push(path);
        }
    }
    found
}

fn kill_after(mut command: Command, delay: Duration) {
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    std::thread::sleep(delay);
    let _ = child.kill();
    let _ = child.wait();
}

// --- key files ---

#[test]
fn init_makes_the_user_choose_a_key_store() {
    let sandbox = Sandbox::new("choice");
    let dir = sandbox.dir("node");
    refused(&["init", "--dir", text(&dir)], "choose where the keys live");
    refused(&["init", "--dir", text(&dir), "--key-files", "true", "--keychain-service", "x"], "one key store only");
    refused(&["init", "--dir", text(&dir), "--keychain-service", ""], "");
    assert!(!dir.join("state.bin").exists() && !dir.join("keys").exists());
    init(&dir, "1000");
    refused(&["init", "--dir", text(&dir), "--key-files", "true"], "already initialized");
}

#[test]
fn everything_on_disk_is_private_and_the_state_is_sealed() {
    use std::os::unix::fs::PermissionsExt;
    let sandbox = Sandbox::new("private");
    let dir = sandbox.dir("node");
    let created = init(&dir, "1000");
    assert!(add_memory(&dir, "mem-1").0);
    let backup = sandbox.file("backup.twph");
    ok(&["export", "--dir", text(&dir), "--out", text(&backup), "--passphrase", "backup"]);
    let code = created["recovery_code"].as_str().unwrap();
    let mut files = files_in(&dir);
    assert!(files.iter().any(|path| path.ends_with("state.bin")));
    files.push(backup);
    for path in files {
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "{}", path.display());
        let bytes = std::fs::read(&path).unwrap();
        for secret in ["a private thought", code] {
            assert!(!bytes.windows(secret.len()).any(|window| window == secret.as_bytes()), "{}", path.display());
        }
    }
    assert_eq!(std::fs::metadata(dir.join("keys")).unwrap().permissions().mode() & 0o777, 0o700);
    assert!(opened(&dir).1.to_string().contains("a private thought"));
}

/// A key that is gone must never be replaced by a new one: that would be a different device.
#[test]
fn a_missing_or_damaged_key_stops_the_node() {
    use std::os::unix::fs::PermissionsExt;
    let sandbox = Sandbox::new("missing-key");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    let device = device_id(&dir);
    let state = std::fs::read(dir.join("state.bin")).unwrap();
    for (name, reason) in [("state", "the state key"), ("device-1", "device-1"), ("identity-1", "identity-1")] {
        let path = dir.join(format!("keys/{device}.{name}.key"));
        let key = std::fs::read(&path).unwrap();
        let command: &[&str] = match name {
            "identity-1" => &["rotate-identity-key", "--dir", text(&dir)],
            _ => &["key", "--dir", text(&dir)],
        };
        std::fs::remove_file(&path).unwrap();
        refused(command, "is missing");
        refused(command, reason);
        refused(&["init", "--dir", text(&dir), "--key-files", "true"], "already initialized");
        assert!(!path.exists(), "no new key was made");

        std::fs::write(&path, &key[..key.len() - 1]).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        refused(command, "key store");
        std::fs::write(&path, flipped(&key, 5)).unwrap();
        let (success, output) = node(command);
        assert!(!success, "another key under the same name: {output}");
        std::fs::write(&path, &key).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        refused(command, "must not be readable by group or others");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        if name != "identity-1" {
            ok(command);
        }
    }
    assert_eq!(std::fs::read(dir.join("state.bin")).unwrap(), state);
}

#[test]
fn a_changed_state_file_is_refused() {
    let sandbox = Sandbox::new("state-tampered");
    let (dir, other) = (sandbox.dir("node"), sandbox.dir("other"));
    init(&dir, "1000");
    init(&other, "1000");
    let path = dir.join("state.bin");
    let state = std::fs::read(&path).unwrap();
    let old = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/legacy/state-v5.json")).unwrap();
    let variants = [
        ("a flipped bit", flipped(&state, state.len() / 2)),
        ("another version", flipped(&state, 4)),
        ("a cut file", state[..state.len() - 1].to_vec()),
        ("an empty file", Vec::new()),
        ("the state of another node", std::fs::read(other.join("state.bin")).unwrap()),
        ("a plain state of an older version", old),
    ];
    for (what, bytes) in variants {
        std::fs::write(&path, &bytes).unwrap();
        for args in [vec!["show", "--dir", text(&dir)], vec!["key", "--dir", text(&dir)]] {
            let (success, output) = node(&args);
            assert!(!success, "{what}: {output}");
        }
        assert!(!add_memory(&dir, "mem-1").0, "{what}");
        assert_eq!(std::fs::read(&path).unwrap(), bytes, "{what}: a refused file is not overwritten");
    }
    refused(&["show", "--dir", text(&dir)], "migrate");
    std::fs::write(&path, &state).unwrap();
    ok(&["verify", "--dir", text(&dir)]);

    // node.json only says where to look; a changed one cannot lead to another identity.
    let config = std::fs::read_to_string(dir.join("node.json")).unwrap();
    std::fs::write(dir.join("node.json"), config.replace(&device_id(&dir), &device_id(&other))).unwrap();
    refused(&["key", "--dir", text(&dir)], "is missing");
}

// --- interruption ---

/// Kill `init` at many moments. Whatever it left behind, running it again must end in one
/// working node, and must not leave keys that the node does not use.
#[test]
fn an_interrupted_init_can_be_repeated() {
    let sandbox = Sandbox::new("init-crash");
    for step in 0..24u64 {
        let dir = sandbox.dir(&format!("node-{step}"));
        let args = ["init", "--dir", text(&dir), "--key-files", "true"];
        kill_after(command(&args), Duration::from_millis(step * 6));
        let (success, output) = node(&args);
        assert!(success || output.contains("already initialized"), "after {step}: {output}");
        // The next change also clears a copy of a key that was cut off before its removal.
        assert!(add_memory(&dir, "mem-1").0);
        assert_eq!(json(&ok(&["verify", "--dir", text(&dir)]))["ok"], true);
        assert_eq!(std::fs::read_dir(dir.join("keys")).unwrap().count(), 3, "after {step}");
    }
}

/// The step the timing test cannot hit on purpose: keys exist, the state does not.
#[test]
fn init_continues_with_the_keys_of_an_interrupted_attempt() {
    let sandbox = Sandbox::new("init-keys");
    let dir = sandbox.dir("node");
    let first = init(&dir, "1000");
    std::fs::remove_file(dir.join("state.bin")).unwrap();
    refused(&["show", "--dir", text(&dir)], "if init was interrupted run it again");
    refused(&["init", "--dir", text(&dir), "--keychain-service", "x"], "chose another key store");
    let second = init(&dir, "2000");
    assert_eq!(first["device_id"], second["device_id"]);
    assert_eq!(first["device_key_id"], second["device_key_id"]);
    assert_ne!(first["recovery_code"], second["recovery_code"], "a code is shown once");

    // Only one of the three keys was written.
    let dir = sandbox.dir("partial");
    init(&dir, "1000");
    std::fs::remove_file(dir.join("state.bin")).unwrap();
    std::fs::remove_file(dir.join(format!("keys/{}.identity-1.key", device_id(&dir)))).unwrap();
    init(&dir, "2000");
    ok(&["verify", "--dir", text(&dir)]);
}

/// If the recovery code cannot be shown there must be no identity that depends on it.
#[test]
fn init_fails_if_the_recovery_code_cannot_be_shown() {
    let sandbox = Sandbox::new("no-stdout");
    let dir = sandbox.dir("node");
    let mut command = command(&["init", "--dir", text(&dir), "--key-files", "true"]);
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let output = command.stdin(Stdio::null()).stdout(writer).output().unwrap();
    assert!(!output.status.success());
    assert!(!dir.join("state.bin").exists());
    init(&dir, "1000");
}

#[test]
fn a_kill_during_a_write_leaves_the_old_or_the_new_state() {
    let sandbox = Sandbox::new("write-crash");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    let mut before = 0;
    for step in 0..40u64 {
        let id = format!("mem-{step}");
        let args = ["add-memory", "--dir", text(&dir), "--memory-id", &id, "--content", "x", "--at", "1200"];
        kill_after(command(&args), Duration::from_millis(step));
        assert_eq!(json(&ok(&["verify", "--dir", text(&dir)]))["ok"], true, "after {step}");
        let now = show(&dir)["memories"].as_u64().unwrap();
        assert!(now == before || now == before + 1, "after {step}: {before} then {now}");
        before = now;
    }
    // What a killed writer left is removed by the next one.
    let stale = dir.join(".state.bin.tmp.0011223344556677");
    let stale_key = dir.join("keys/.node.device-1.key.tmp.0011223344556677");
    std::fs::write(&stale, b"half a file").unwrap();
    std::fs::write(&stale_key, b"half a key").unwrap();
    assert!(add_memory(&dir, "last").0);
    assert!(!stale.exists() && !stale_key.exists());
    assert!(files_in(&dir).iter().all(|path| !path.to_string_lossy().contains(".tmp.")));
}

/// Two processes that change the state at once: one wins, the other is told, no change is lost.
#[test]
fn concurrent_writers_do_not_lose_changes() {
    let sandbox = Sandbox::new("writers");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    std::thread::scope(|scope| {
        for writer in 0..6 {
            let dir = &dir;
            scope.spawn(move || {
                for item in 0..4 {
                    let id = format!("mem-{writer}-{item}");
                    loop {
                        let (success, output) = add_memory(dir, &id);
                        if success {
                            break;
                        }
                        assert!(output.contains("another process is serving this node"), "{output}");
                        std::thread::sleep(Duration::from_millis(20));
                    }
                }
            });
        }
    });
    let state = status(&dir);
    assert_eq!((&state["memories"], &state["audit_entries"]), (&24.into(), &24.into()));
    ok(&["verify", "--dir", text(&dir)]);
}

/// While a node changes its device id, `node.json` names both; the state may be sealed for
/// either one.
#[test]
fn an_interrupted_change_of_device_id_is_finished_or_undone() {
    let sandbox = Sandbox::new("device-id-crash");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    let device = device_id(&dir);
    let config = json(&std::fs::read_to_string(dir.join("node.json")).unwrap());
    let other = "node-0123456789abcdef01234567";
    for (now, next) in [(device.as_str(), other), (other, device.as_str())] {
        let mut changed = config.clone();
        changed["device_id"] = now.into();
        changed["next_device_id"] = next.into();
        std::fs::write(dir.join("node.json"), changed.to_string()).unwrap();
        assert_eq!(key(&dir)["device_id"], device, "reading works at any moment");
        assert!(add_memory(&dir, "mem-1").0);
        let settled = json(&std::fs::read_to_string(dir.join("node.json")).unwrap());
        assert_eq!(settled["device_id"], device);
        assert!(settled.get("next_device_id").is_none());
    }
}

// --- Linux Secret Service, through a stand-in for `secret-tool` ---

/// Behaves like the real tool, with a switch for each way it can fail.
fn secret_tool(sandbox: &Sandbox) -> (PathBuf, PathBuf) {
    use std::os::unix::fs::PermissionsExt;
    let store = sandbox.dir("secret-store");
    std::fs::create_dir_all(&store).unwrap();
    let tool = sandbox.file("secret-tool");
    let script = format!(
        r#"#!/bin/bash
store="{}"
mode="$(cat "$store/mode" 2>/dev/null)"
[ "$mode" = broken ] && {{ echo "Cannot autolaunch D-Bus" >&2; exit 1; }}
command="$1"; shift
[ "$command" = store ] && shift 2
[ "$1" = --all ] && shift
item="$store/$2.$4"
case "$command" in
  store) [ "$mode" = readonly ] && {{ echo "denied" >&2; exit 1; }}; cat > "$item" ;;
  lookup) [ "$mode" = locked ] && exit 1; [ -e "$item" ] || exit 1; cat "$item" ;;
  search) [ -e "$item" ] && echo "[/org/freedesktop/secrets/collection/login/1]"; exit 0 ;;
  clear) rm -f "$item" ;;
esac
"#,
        store.display()
    );
    std::fs::write(&tool, script).unwrap();
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
    (tool, store)
}

#[test]
fn secret_service_backend_keeps_keys_out_of_the_state_directory() {
    let sandbox = Sandbox::new("secret-service");
    let dir = sandbox.dir("node");
    let (tool, store) = secret_tool(&sandbox);
    let run = |args: &[&str]| node_with_env(args, &[("TRACEWEAVE_SECRET_TOOL", text(&tool))]);
    let (success, output) = run(&["init", "--dir", text(&dir), "--secret-service", "traceweave-test"]);
    assert!(success, "{output}");
    assert!(!dir.join("keys").exists(), "no key files");
    let (success, output) = run(&["add-memory", "--dir", text(&dir), "--content", "secret service", "--at", "2000"]);
    assert!(success, "{output}");
    assert_eq!(json(&run(&["show", "--dir", text(&dir)]).1)["memories"], 1);
    assert_eq!(json(&run(&["verify", "--dir", text(&dir)]).1)["ok"], true);
    let items: Vec<String> =
        std::fs::read_dir(&store).unwrap().map(|entry| entry.unwrap().file_name().to_string_lossy().to_string()).collect();
    assert_eq!(items.len(), 3, "state, device and identity key: {items:?}");
}

/// Only a definite "not found" may lead to a new key.
#[test]
fn a_failing_key_store_is_not_an_empty_one() {
    let sandbox = Sandbox::new("secret-service-fails");
    let (tool, store) = secret_tool(&sandbox);
    let run = |args: &[&str]| node_with_env(args, &[("TRACEWEAVE_SECRET_TOOL", text(&tool))]);
    let mode = |mode: &str| std::fs::write(store.join("mode"), mode).unwrap();
    let count = || std::fs::read_dir(&store).unwrap().count() - 1;

    let dir = sandbox.dir("never");
    for (kind, reason) in [("broken", "D-Bus"), ("readonly", "denied")] {
        mode(kind);
        let (success, output) = run(&["init", "--dir", text(&dir), "--secret-service", "traceweave-test"]);
        assert!(!success && output.contains(reason), "{kind}: {output}");
        assert!(!output.contains("recovery_code"), "{kind}: no identity was made");
        assert!(!dir.join("state.bin").exists());
        assert_eq!(count(), 0, "{kind}");
    }

    let dir = sandbox.dir("node");
    mode("");
    assert!(run(&["init", "--dir", text(&dir), "--secret-service", "traceweave-test"]).0);
    let state = std::fs::read(dir.join("state.bin")).unwrap();
    let made = count();
    for (kind, reason) in [("broken", "D-Bus"), ("locked", "exists but cannot be read")] {
        mode(kind);
        for args in [&["show", "--dir", text(&dir)][..], &["rotate-device-key", "--dir", text(&dir)]] {
            let (success, output) = run(args);
            assert!(!success && output.contains(reason), "{kind}: {output}");
        }
        assert_eq!(count(), made, "{kind}: no key was made or lost");
    }
    // The store breaks between reading the old keys and writing a new one.
    mode("readonly");
    assert!(!run(&["rotate-device-key", "--dir", text(&dir)]).0);
    assert_eq!(std::fs::read(dir.join("state.bin")).unwrap(), state);
    mode("");
    assert!(run(&["rotate-device-key", "--dir", text(&dir)]).0);
}

/// Linux with `secret-tool` and an unlocked session only.
#[test]
fn real_secret_service_roundtrip_when_available() {
    if !cfg!(target_os = "linux")
        || Command::new("secret-tool").args(["lookup", "service", "traceweave-probe"]).output().is_err()
    {
        return;
    }
    let sandbox = Sandbox::new("secret-real");
    let dir = sandbox.dir("node");
    let service = format!("traceweave-real-{}", std::process::id());
    let created = json(&ok(&["init", "--dir", text(&dir), "--secret-service", &service]));
    let (added, output) = add_memory(&dir, "mem-1");
    let verified = node(&["verify", "--dir", text(&dir)]);
    for name in ["state", "device-1", "identity-1"] {
        let account = format!("{}.{name}", created["device_id"].as_str().unwrap());
        let _ = Command::new("secret-tool").args(["clear", "service", &service, "account", &account]).output();
    }
    assert!(added, "{output}");
    assert!(verified.0, "{}", verified.1);
    assert!(!dir.join("keys").exists());
}

// --- macOS, always with a keychain file of the test and never the login keychain ---

#[cfg(target_os = "macos")]
mod macos {
    use super::*;

    struct TestKeychain(PathBuf);

    impl TestKeychain {
        fn new(sandbox: &Sandbox) -> Self {
            let path = sandbox.file("test.keychain-db");
            let security = |args: &[&str]| {
                let output = Command::new("/usr/bin/security").args(args).arg(&path).output().unwrap();
                assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
            };
            security(&["create-keychain", "-p", "throwaway"]);
            security(&["set-keychain-settings"]);
            security(&["unlock-keychain", "-p", "throwaway"]);
            Self(path)
        }

        fn items(&self) -> usize {
            let output = Command::new("/usr/bin/security").arg("dump-keychain").arg(&self.0).output().unwrap();
            String::from_utf8_lossy(&output.stdout).matches("class: \"genp\"").count()
        }

        fn lock(&self) {
            assert!(Command::new("/usr/bin/security").arg("lock-keychain").arg(&self.0).status().unwrap().success());
        }
    }

    impl Drop for TestKeychain {
        fn drop(&mut self) {
            let _ = Command::new("/usr/bin/security").arg("delete-keychain").arg(&self.0).output();
        }
    }

    #[test]
    fn keychain_backend_keeps_keys_out_of_the_state_directory() {
        let sandbox = Sandbox::new("keychain");
        let dir = sandbox.dir("node");
        let keychain = TestKeychain::new(&sandbox);
        let run = |args: &[&str]| node_with_env(args, &[("TRACEWEAVE_KEYCHAIN", text(&keychain.0))]);
        let (success, output) = run(&["init", "--dir", text(&dir), "--keychain-service", "traceweave-test"]);
        assert!(success, "{output}");
        assert!(!dir.join("keys").exists(), "no key files");
        assert_eq!(keychain.items(), 3);
        let (success, output) = run(&["add-memory", "--dir", text(&dir), "--content", "from the keychain", "--at", "2000"]);
        assert!(success, "{output}");
        assert_eq!(json(&run(&["show", "--dir", text(&dir)]).1)["memories"], 1);
        let first = json(&run(&["key", "--dir", text(&dir)]).1);
        assert_eq!(first["device_key_id"], json(&run(&["key", "--dir", text(&dir)]).1)["device_key_id"]);
        let (success, output) = run(&["rotate-device-key", "--dir", text(&dir)]);
        assert!(success, "{output}");
        assert_eq!(keychain.items(), 3, "the replaced key is deleted");

        // Locked is not empty.
        keychain.lock();
        let (success, output) = run(&["show", "--dir", text(&dir)]);
        assert!(!success && !output.contains("is missing"), "{output}");
        let other = sandbox.dir("other");
        assert!(!run(&["init", "--dir", text(&other), "--keychain-service", "traceweave-test"]).0);
        assert!(!other.join("state.bin").exists());
    }

    fn build_key_agent(sandbox: &Sandbox) -> PathBuf {
        let agent = sandbox.file("key-agent");
        let status = Command::new("clang")
            .args(["-Wall", "-Wextra", "-framework", "Security", "-framework", "CoreFoundation"])
            .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/macos/key_agent.c"))
            .arg("-o")
            .arg(&agent)
            .status()
            .expect("clang must be available on macOS");
        assert!(status.success(), "could not build the key agent");
        agent
    }

    #[test]
    fn key_agent_keeps_private_keys_non_exportable() {
        let sandbox = Sandbox::new("key-agent");
        let (dir, peer) = (sandbox.dir("node"), sandbox.dir("peer"));
        let keychain = TestKeychain::new(&sandbox);
        let agent = build_key_agent(&sandbox);
        let envs = [("TRACEWEAVE_KEYCHAIN", text(&keychain.0)), ("TRACEWEAVE_KEY_AGENT", text(&agent))];
        let run = |args: &[&str]| {
            let (success, output) = node_with_env(args, &envs);
            assert!(success, "{args:?}: {output}");
            output
        };
        run(&["init", "--dir", text(&dir), "--key-agent-tag", "traceweave-test"]);
        assert!(!dir.join("keys").exists(), "no key files");
        let id = json(&run(&["key", "--dir", text(&dir)]))["identity_id"].as_str().unwrap().to_string();

        // Both keys work with real signatures, checked by a node that has only the public log.
        ok(&["init", "--dir", text(&peer), "--key-files", "true", "--join", "true"]);
        let (request, log, file) = (sandbox.file("request"), sandbox.file("log"), sandbox.file("handoff"));
        let asked = json(&ok(&["key-request", "--dir", text(&peer), "--out", text(&request)]));
        run(&[
            "trust", "--dir", text(&dir), "--request", text(&request), "--device-key-id",
            asked["device_key_id"].as_str().unwrap(),
        ]);
        run(&["identity-export", "--dir", text(&dir), "--out", text(&log)]);
        ok(&["identity-import", "--dir", text(&peer), "--in", text(&log), "--identity-id", &id]);
        run(&["add-memory", "--dir", text(&dir), "--content", "agent-backed", "--at", "2000"]);
        run(&["seal-handoff", "--dir", text(&dir), "--to", &device_id(&peer), "--out", text(&file), "--passphrase", "handoff"]);
        assert_eq!(json(&ok(&import_args(&peer, &file)))["memories_merged"], 1);
        run(&["rotate-device-key", "--dir", text(&dir)]);

        // Without the agent the other half of the key is useless.
        let missing = sandbox.file("no-agent");
        let (success, output) = node_with_env(
            &["key", "--dir", text(&dir)],
            &[("TRACEWEAVE_KEYCHAIN", text(&keychain.0)), ("TRACEWEAVE_KEY_AGENT", text(&missing))],
        );
        assert!(!success, "{output}");
    }

    /// The agent takes the message on standard input and tells "no such key" from a failure.
    #[test]
    fn key_agent_reports_exact_results() {
        use std::io::Write;
        let sandbox = Sandbox::new("key-agent-cli");
        let keychain = TestKeychain::new(&sandbox);
        let agent = build_key_agent(&sandbox);
        let run = |args: &[&str], input: &[u8]| {
            let mut child = Command::new(&agent)
                .args(args)
                .env("TRACEWEAVE_KEYCHAIN", &keychain.0)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            let _ = child.stdin.take().unwrap().write_all(input);
            let output = child.wait_with_output().unwrap();
            (output.status.code(), String::from_utf8_lossy(&output.stdout).to_string())
        };
        assert_eq!(run(&["public", "absent"], b"").0, Some(3));
        assert_eq!(run(&["create", "one"], b"").0, Some(0));
        assert_eq!(run(&["create", "one"], b"").0, Some(4), "an existing key is never replaced");
        let public = run(&["public", "one"], b"");
        assert_eq!(public.0, Some(0));
        assert!(public.1.starts_with("twka2 "), "{}", public.1);
        assert_eq!(run(&["sign", "one"], b"message").0, Some(0));
        assert_eq!(run(&["sign", "one"], b"").0, Some(2), "nothing to sign");
        assert_eq!(run(&["sign", "one", "00"], b"message").0, Some(2), "the message is not an argument");
        assert_eq!(run(&["delete", "one"], b"").0, Some(0));
        assert_eq!(run(&["public", "one"], b"").0, Some(3));
        keychain.lock();
        assert_eq!(run(&["public", "one"], b"").0.filter(|code| *code == 0), None);
    }

    #[test]
    fn passphrase_can_come_from_the_keychain() {
        let sandbox = Sandbox::new("passphrase-keychain");
        let dir = sandbox.dir("node");
        let keychain = TestKeychain::new(&sandbox);
        let added = Command::new("/usr/bin/security")
            .args(["add-generic-password", "-s", "traceweave.test", "-a", "tester", "-w", &passphrase("keychain")])
            .arg(&keychain.0)
            .status()
            .unwrap();
        assert!(added.success());
        init(&dir, "1000");
        let out = sandbox.file("backup.twph");
        let args = [
            "export", "--dir", text(&dir), "--out", text(&out), "--passphrase-keychain", "traceweave.test",
            "--passphrase-account",
        ];
        let envs = [("TRACEWEAVE_KEYCHAIN", text(&keychain.0))];
        let (success, output) = node_with_env(&[&args[..], &["tester"]].concat(), &envs);
        assert!(success, "{output}");
        ok(&["verify-state", "--in", text(&out), "--passphrase", "keychain"]);
        assert!(!node_with_env(&[&args[..], &["nobody"]].concat(), &envs).0);
    }
}
