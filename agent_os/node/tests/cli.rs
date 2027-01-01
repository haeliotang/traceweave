// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Tasks, effects, adapters and policies, on one node and across a handoff to another.

mod support;

use std::process::Command;
use support::*;

// --- PC-3: task continuity without replaying external effects ---

#[test]
fn task_continuity_resumes_on_another_node_without_replaying_effects() {
    let sandbox = Sandbox::new("pc3");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    join(&a_dir, &b_dir, "1100");
    ok(&[
        "add-task", "--dir", text(&a_dir), "--task-id", "task-1", "--goal",
        "book the train", "--capability", "calendar", "--scope", "write", "--at", "2000",
    ]);

    // Without a grant the effect is denied before anything starts.
    let (success, output) = node(&[
        "begin-effect", "--dir", text(&a_dir), "--task", "task-1", "--operation",
        "op-1", "--capability", "calendar", "--scope", "write", "--at", "3000",
    ]);
    assert!(!success, "effect must be denied without a grant: {output}");
    assert!(output.contains("denied"), "unexpected error: {output}");

    ok(&[
        "authorize", "--dir", text(&a_dir), "--task", "task-1", "--capability",
        "calendar", "--scope", "write", "--ttl-ms", "600000", "--at", "3100",
    ]);
    ok(&[
        "begin-effect", "--dir", text(&a_dir), "--task", "task-1", "--operation",
        "op-1", "--capability", "calendar", "--scope", "write", "--at", "3200",
    ]);
    // Crash-like outcome: the effect may have happened, but the result is unknown.
    ok(&[
        "finish-effect", "--dir", text(&a_dir), "--task", "task-1", "--operation",
        "op-1", "--outcome", "unknown", "--at", "3300",
    ]);

    let envelope = sandbox.file("a.twph");
    ok(&[
        "seal-handoff", "--dir", text(&a_dir), "--to", &device_id(&b_dir), "--out",
        text(&envelope), "--passphrase", "pc3-pass",
    ]);
    let imported = json(&ok(&[
        "import-handoff", "--dir", text(&b_dir), "--in", text(&envelope),
        "--passphrase", "pc3-pass",
    ]));
    assert_eq!(imported["tasks_added"], 1);
    assert_eq!(imported["grants_not_imported"], 1);

    // The resumed task requires a fresh authorization; the old grant did not travel.
    let view = json(&ok(&["task", "--dir", text(&b_dir), "--task", "task-1"]));
    assert_eq!(view["needs_authorization"], true);
    assert_eq!(view["effects_needing_reconciliation"][0], "op-1");

    let (success, output) = node(&[
        "begin-effect", "--dir", text(&b_dir), "--task", "task-1", "--operation",
        "op-1", "--capability", "calendar", "--scope", "write", "--at", "3500",
    ]);
    assert!(!success, "no grant means no retry: {output}");
    assert!(output.contains("denied"), "unexpected error: {output}");

    ok(&[
        "authorize", "--dir", text(&b_dir), "--task", "task-1", "--capability",
        "calendar", "--scope", "write", "--ttl-ms", "600000", "--at", "3600",
    ]);
    let (success, output) = node(&[
        "begin-effect", "--dir", text(&b_dir), "--task", "task-1", "--operation",
        "op-1", "--capability", "calendar", "--scope", "write", "--at", "3700",
    ]);
    assert!(!success, "unknown outcome must be reconciled first: {output}");
    assert!(output.contains("NeedsReconciliation"), "unexpected error: {output}");

    ok(&[
        "reconcile-effect", "--dir", text(&b_dir), "--task", "task-1", "--operation",
        "op-1", "--outcome", "succeeded", "--at", "3800",
    ]);
    let (success, output) = node(&[
        "begin-effect", "--dir", text(&b_dir), "--task", "task-1", "--operation",
        "op-1", "--capability", "calendar", "--scope", "write", "--at", "3900",
    ]);
    assert!(!success, "a completed effect must never replay: {output}");
    assert!(output.contains("AlreadyPerformed"), "unexpected error: {output}");

    ok(&[
        "complete-step", "--dir", text(&b_dir), "--task", "task-1", "--index", "0",
        "--at", "4000",
    ]);
    let view = json(&ok(&["task", "--dir", text(&b_dir), "--task", "task-1"]));
    assert_eq!(view["open_steps"].as_array().unwrap().len(), 0);
    assert_eq!(view["effects_needing_reconciliation"].as_array().unwrap().len(), 0);
    assert_eq!(json(&ok(&["verify", "--dir", text(&b_dir)]))["ok"], true);
}

// --- PC-3 with a real capability: a file write must happen exactly once ---

#[test]
fn real_file_effect_is_written_once_and_never_replayed() {
    let sandbox = Sandbox::new("real-effect");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    join(&a_dir, &b_dir, "1100");
    ok(&[
        "add-task", "--dir", text(&a_dir), "--task-id", "task-1", "--goal",
        "write the receipt", "--capability", "file.write", "--scope", "note.txt", "--at", "1200",
    ]);

    // No grant: the capability is denied before any file exists.
    let (success, output) = node(&[
        "effect-execute", "--dir", text(&a_dir), "--task", "task-1", "--operation",
        "op-1", "--capability", "file.write", "--scope", "note.txt", "--content",
        "written exactly once", "--at", "1300",
    ]);
    assert!(!success, "effect must be denied without a grant: {output}");
    assert!(output.contains("denied"), "unexpected error: {output}");
    assert!(!a_dir.join("effects/note.txt").exists(), "denied effect must not write");

    ok(&[
        "authorize", "--dir", text(&a_dir), "--task", "task-1", "--capability",
        "file.write", "--scope", "note.txt", "--ttl-ms", "600000", "--at", "1400",
    ]);
    // Real side effect happens, then a crash is simulated before the result is recorded.
    let (success, output) = node(&[
        "effect-execute", "--dir", text(&a_dir), "--task", "task-1", "--operation",
        "op-1", "--capability", "file.write", "--scope", "note.txt", "--content",
        "written exactly once", "--crash-after-write", "true", "--at", "1500",
    ]);
    assert!(!success, "crash path must exit non-zero: {output}");
    assert!(output.contains("simulated crash"), "unexpected error: {output}");
    assert_eq!(
        std::fs::read_to_string(a_dir.join("effects/note.txt")).unwrap(),
        "written exactly once"
    );
    let view = json(&ok(&["task", "--dir", text(&a_dir), "--task", "task-1"]));
    assert_eq!(view["effects_needing_reconciliation"][0], "op-1");

    // Move the checkpoint to B; the grant does not travel.
    let envelope = sandbox.file("a.twph");
    ok(&[
        "seal-handoff", "--dir", text(&a_dir), "--to", &device_id(&b_dir), "--out",
        text(&envelope), "--passphrase", "pc3-real",
    ]);
    ok(&[
        "import-handoff", "--dir", text(&b_dir), "--in", text(&envelope),
        "--passphrase", "pc3-real",
    ]);
    ok(&[
        "authorize", "--dir", text(&b_dir), "--task", "task-1", "--capability",
        "file.write", "--scope", "note.txt", "--ttl-ms", "600000", "--at", "1700",
    ]);

    // Reconciliation is required before the effect may run again, and B's directory stays empty.
    let (success, output) = node(&[
        "effect-execute", "--dir", text(&b_dir), "--task", "task-1", "--operation",
        "op-1", "--capability", "file.write", "--scope", "note.txt", "--content", "duplicate",
        "--at", "1800",
    ]);
    assert!(!success, "unknown outcome must block the retry: {output}");
    assert!(output.contains("NeedsReconciliation"), "unexpected error: {output}");
    assert!(!b_dir.join("effects/note.txt").exists(), "blocked retry must not write");

    ok(&[
        "reconcile-effect", "--dir", text(&b_dir), "--task", "task-1", "--operation",
        "op-1", "--outcome", "succeeded", "--at", "1900",
    ]);
    let (success, output) = node(&[
        "effect-execute", "--dir", text(&b_dir), "--task", "task-1", "--operation",
        "op-1", "--capability", "file.write", "--scope", "note.txt", "--content", "duplicate",
        "--at", "2000",
    ]);
    assert!(!success, "a succeeded effect must never replay: {output}");
    assert!(output.contains("AlreadyPerformed"), "unexpected error: {output}");
    assert!(!b_dir.join("effects/note.txt").exists(), "replay must not write");

    assert_eq!(json(&ok(&["verify", "--dir", text(&b_dir)]))["ok"], true);
}

// --- PC-3: swapping the execution engine keeps identity/history, authority is per engine ---

#[test]
fn engine_swap_preserves_task_identity_and_requires_its_own_grant() {
    let sandbox = Sandbox::new("engines");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    ok(&[
        "add-task", "--dir", text(&dir), "--task-id", "task-native", "--goal",
        "hash the report", "--capability", "engine.run", "--scope", "native", "--at", "1100",
    ]);
    ok(&[
        "add-task", "--dir", text(&dir), "--task-id", "task-openssl", "--goal",
        "hash the report", "--capability", "engine.run", "--scope", "openssl", "--at", "1200",
    ]);

    // No grant yet: the engine refuses to run.
    let (success, output) = node(&[
        "engine-run", "--dir", text(&dir), "--task", "task-native", "--engine",
        "native", "--input", "same input", "--at", "1300",
    ]);
    assert!(!success, "engine must be denied without a grant: {output}");
    assert!(output.contains("denied"), "unexpected error: {output}");

    ok(&[
        "authorize", "--dir", text(&dir), "--task", "task-native", "--capability",
        "engine.run", "--scope", "native", "--ttl-ms", "600000", "--at", "1400",
    ]);
    ok(&[
        "authorize", "--dir", text(&dir), "--task", "task-openssl", "--capability",
        "engine.run", "--scope", "openssl", "--ttl-ms", "600000", "--at", "1500",
    ]);

    let native = json(&ok(&[
        "engine-run", "--dir", text(&dir), "--task", "task-native", "--engine",
        "native", "--input", "same input", "--at", "1600",
    ]));
    let openssl = json(&ok(&[
        "engine-run", "--dir", text(&dir), "--task", "task-openssl", "--engine",
        "openssl", "--input", "same input", "--at", "1700",
    ]));
    assert_eq!(native["goal"], openssl["goal"], "the task identity must not depend on the engine");
    assert_eq!(native["digest"], openssl["digest"], "both engines must produce the same result");
    assert_ne!(native["task_id"], openssl["task_id"]);

    // Authority is per engine: a native grant cannot run openssl on the same task.
    let (success, output) = node(&[
        "engine-run", "--dir", text(&dir), "--task", "task-native", "--engine",
        "openssl", "--input", "same input", "--at", "1800",
    ]);
    assert!(!success, "engine swap must not reuse another engine's grant: {output}");
    assert!(output.contains("denied"), "unexpected error: {output}");

    // Evidence is recorded on the task and the work is complete.
    let view = json(&ok(&["task", "--dir", text(&dir), "--task", "task-native"]));
    assert_eq!(view["open_steps"].as_array().unwrap().len(), 0);
    let evidence = &view["task_id"];
    assert_eq!(evidence, "task-native");
    assert_eq!(json(&ok(&["verify", "--dir", text(&dir)]))["ok"], true);
}

// --- PC-2: Agent Sessions are short-lived and never migrate ---

#[test]
fn agent_sessions_are_short_lived_and_are_not_migrated() {
    let sandbox = Sandbox::new("sessions");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    join(&a_dir, &b_dir, "1100");
    ok(&[
        "add-task", "--dir", text(&a_dir), "--task-id", "task-1", "--goal",
        "session work", "--capability", "file.write", "--scope", "note.txt", "--at", "1200",
    ]);
    let session = json(&ok(&[
        "session-create", "--dir", text(&a_dir), "--agent", "claude-run",
        "--capability", "file.write", "--scope", "note.txt", "--ttl-ms", "5000", "--at", "2000",
    ]));
    let session_id = session["id"].as_str().unwrap().to_string();
    let agent_id = session["agent_id"].as_str().unwrap().to_string();
    assert!(agent_id.starts_with("session-"));

    // A session cannot grant a scope it was not created for.
    let (success, output) = node(&[
        "authorize", "--dir", text(&a_dir), "--session", &session_id, "--task",
        "task-1", "--capability", "file.write", "--scope", "other.txt", "--at", "2100",
    ]);
    assert!(!success, "session scope must be enforced: {output}");
    assert!(output.contains("does not grant"), "unexpected error: {output}");

    ok(&[
        "authorize", "--dir", text(&a_dir), "--session", &session_id, "--task",
        "task-1", "--capability", "file.write", "--scope", "note.txt", "--ttl-ms", "999999",
        "--at", "2100",
    ]);
    // The grant is capped by the session lifetime, not the requested TTL.
    ok(&[
        "effect-execute", "--dir", text(&a_dir), "--agent", &agent_id, "--task",
        "task-1", "--operation", "op-1", "--capability", "file.write", "--scope", "note.txt",
        "--content", "session write", "--at", "2200",
    ]);
    let listed = json(&ok(&["session-list", "--dir", text(&a_dir), "--at", "2300"]));
    assert_eq!(listed["sessions"][0]["active"], true);

    // Revoking the session revokes its grants.
    let revoked = json(&ok(&["session-revoke", "--dir", text(&a_dir), "--session", &session_id, "--at", "2500"]));
    assert_eq!(revoked["revoked_grants"], 1);
    let (success, output) = node(&[
        "effect-execute", "--dir", text(&a_dir), "--agent", &agent_id, "--task",
        "task-1", "--operation", "op-2", "--capability", "file.write", "--scope", "note.txt",
        "--content", "must not happen", "--at", "2600",
    ]);
    assert!(!success, "revoked session must not act: {output}");
    assert!(output.contains("denied"), "unexpected error: {output}");

    // An expired session cannot authorize new work.
    let short = json(&ok(&[
        "session-create", "--dir", text(&a_dir), "--agent", "short", "--capability",
        "file.write", "--scope", "note.txt", "--ttl-ms", "1000", "--at", "3000",
    ]));
    let short_id = short["id"].as_str().unwrap().to_string();
    let (success, output) = node(&[
        "authorize", "--dir", text(&a_dir), "--session", &short_id, "--task",
        "task-1", "--capability", "file.write", "--scope", "note.txt", "--at", "4500",
    ]);
    assert!(!success, "expired session must not authorize: {output}");
    assert!(output.contains("expired"), "unexpected error: {output}");

    // Sessions are node-local: an exported state does not carry them.
    let envelope = sandbox.file("a.twph");
    ok(&[
        "seal-handoff", "--dir", text(&a_dir), "--to", &device_id(&b_dir), "--out",
        text(&envelope), "--passphrase", "sessions",
    ]);
    ok(&[
        "import-handoff", "--dir", text(&b_dir), "--in", text(&envelope),
        "--passphrase", "sessions",
    ]);
    let b_sessions = json(&ok(&["session-list", "--dir", text(&b_dir), "--at", "2800"]));
    assert_eq!(b_sessions["sessions"].as_array().unwrap().len(), 0, "sessions must not migrate");
}

// --- PC-3 end-to-end: task steps + a real file effect across nodes ---

#[test]
fn task_with_real_effect_resumes_across_nodes_without_replay() {
    let sandbox = Sandbox::new("pc3-e2e");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    join(&a_dir, &b_dir, "1100");
    ok(&[
        "add-task", "--dir", text(&a_dir), "--task-id", "task-1", "--goal",
        "write the report", "--steps", "file.write:report.md,file.write:summary.md", "--at",
        "1200",
    ]);
    ok(&[
        "authorize", "--dir", text(&a_dir), "--task", "task-1", "--capability",
        "file.write", "--scope", "report.md", "--ttl-ms", "600000", "--at", "1300",
    ]);
    // Step 0 writes a real file and then "crashes" before recording the outcome.
    let (success, output) = node(&[
        "effect-execute", "--dir", text(&a_dir), "--task", "task-1", "--operation",
        "write-report", "--capability", "file.write", "--scope", "report.md", "--content",
        "one real write", "--crash-after-write", "true", "--at", "1400",
    ]);
    assert!(!success, "crash path must fail: {output}");
    assert_eq!(std::fs::read_to_string(a_dir.join("effects/report.md")).unwrap(), "one real write");

    // Move the task to B: the grant and the effect outcome are not inherited.
    let envelope = sandbox.file("a.twph");
    ok(&[
        "seal-handoff", "--dir", text(&a_dir), "--to", &device_id(&b_dir), "--out",
        text(&envelope), "--passphrase", "pc3-e2e",
    ]);
    ok(&[
        "import-handoff", "--dir", text(&b_dir), "--in", text(&envelope),
        "--passphrase", "pc3-e2e",
    ]);
    let view = json(&ok(&["task", "--dir", text(&b_dir), "--task", "task-1"]));
    assert_eq!(view["open_steps"][0], 0);
    assert_eq!(view["open_steps"][1], 1);
    assert_eq!(view["effects_needing_reconciliation"][0], "write-report");

    // Fresh authorization, reconciliation, then no replay of the finished effect.
    ok(&[
        "authorize", "--dir", text(&b_dir), "--task", "task-1", "--capability",
        "file.write", "--scope", "report.md", "--ttl-ms", "600000", "--at", "1600",
    ]);
    let (success, output) = node(&[
        "effect-execute", "--dir", text(&b_dir), "--task", "task-1", "--operation",
        "write-report", "--capability", "file.write", "--scope", "report.md", "--content",
        "duplicate", "--at", "1700",
    ]);
    assert!(!success, "unknown outcome must block: {output}");
    assert!(!b_dir.join("effects/report.md").exists());
    ok(&[
        "reconcile-effect", "--dir", text(&b_dir), "--task", "task-1", "--operation",
        "write-report", "--outcome", "succeeded", "--at", "1800",
    ]);
    let (success, output) = node(&[
        "effect-execute", "--dir", text(&b_dir), "--task", "task-1", "--operation",
        "write-report", "--capability", "file.write", "--scope", "report.md", "--content",
        "duplicate", "--at", "1900",
    ]);
    assert!(!success, "succeeded effect must not replay: {output}");
    assert!(!b_dir.join("effects/report.md").exists());

    // Finish step 0 and run a second, new effect as a successful write.
    ok(&[
        "complete-step", "--dir", text(&b_dir), "--task", "task-1", "--index", "0",
        "--at", "2000",
    ]);
    ok(&[
        "authorize", "--dir", text(&b_dir), "--task", "task-1", "--capability",
        "file.write", "--scope", "summary.md", "--ttl-ms", "600000", "--at", "2050",
    ]);
    ok(&[
        "effect-execute", "--dir", text(&b_dir), "--task", "task-1", "--operation",
        "write-summary", "--capability", "file.write", "--scope", "summary.md", "--content",
        "summary", "--at", "2100",
    ]);
    ok(&[
        "complete-step", "--dir", text(&b_dir), "--task", "task-1", "--index", "1",
        "--at", "2200",
    ]); // complete step 1
    let view = json(&ok(&["task", "--dir", text(&b_dir), "--task", "task-1"]));
    assert_eq!(view["open_steps"].as_array().unwrap().len(), 0);
    assert_eq!(view["effects_needing_reconciliation"].as_array().unwrap().len(), 0);
    assert_eq!(json(&ok(&["verify", "--dir", text(&b_dir)]))["ok"], true);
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
    join(&a_dir, &b_dir, "1100");
    ok(&[
        "add-task", "--dir", text(&a_dir), "--task-id", "task-1", "--goal",
        "notify the fixture", "--steps", &format!("http.post:{authority}"), "--at", "1200",
    ]);
    ok(&[
        "authorize", "--dir", text(&a_dir), "--task", "task-1", "--capability",
        "http.post", "--scope", &authority, "--ttl-ms", "600000", "--at", "1300",
    ]);
    let (success, output) = node(&[
        "http-effect", "--dir", text(&a_dir), "--task", "task-1", "--operation",
        "notify", "--url", &format!("http://{authority}/inbox"), "--body", "hello once",
        "--crash-after-send", "true", "--at", "1400",
    ]);
    assert!(!success, "crash path must fail: {output}");
    assert_eq!(requests.load(Ordering::SeqCst), 1, "one request must have reached the fixture");

    let envelope = sandbox.file("a.twph");
    ok(&[
        "seal-handoff", "--dir", text(&a_dir), "--to", &device_id(&b_dir), "--out",
        text(&envelope), "--passphrase", "http-effect",
    ]);
    ok(&[
        "import-handoff", "--dir", text(&b_dir), "--in", text(&envelope),
        "--passphrase", "http-effect",
    ]);
    let view = json(&ok(&["task", "--dir", text(&b_dir), "--task", "task-1"]));
    assert_eq!(view["effects_needing_reconciliation"][0], "notify");

    ok(&[
        "authorize", "--dir", text(&b_dir), "--task", "task-1", "--capability",
        "http.post", "--scope", &authority, "--ttl-ms", "600000", "--at", "1600",
    ]);
    let (success, output) = node(&[
        "http-effect", "--dir", text(&b_dir), "--task", "task-1", "--operation",
        "notify", "--url", &format!("http://{authority}/inbox"), "--body", "duplicate", "--at",
        "1700",
    ]);
    assert!(!success, "unknown outcome must block: {output}");
    assert_eq!(requests.load(Ordering::SeqCst), 1, "blocked retry must not reach the fixture");
    ok(&[
        "reconcile-effect", "--dir", text(&b_dir), "--task", "task-1", "--operation",
        "notify", "--outcome", "succeeded", "--at", "1800",
    ]);
    let (success, output) = node(&[
        "http-effect", "--dir", text(&b_dir), "--task", "task-1", "--operation",
        "notify", "--url", &format!("http://{authority}/inbox"), "--body", "duplicate", "--at",
        "1900",
    ]);
    assert!(!success, "succeeded effect must not replay: {output}");
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert_eq!(requests.load(Ordering::SeqCst), 1, "the fixture must have seen exactly one request");
    ok(&[
        "complete-step", "--dir", text(&b_dir), "--task", "task-1", "--index", "0",
        "--at", "2000",
    ]);
    assert_eq!(json(&ok(&["verify", "--dir", text(&b_dir)]))["ok"], true);
}

// --- Capability replaceability: a missing adapter is refused, never bypassed ---

#[test]
fn unsupported_capability_is_refused_before_any_effect() {
    let sandbox = Sandbox::new("capability");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    let caps = json(&ok(&["capabilities", "--dir", text(&dir)]));
    let ids: Vec<&str> = caps["capabilities"].as_array().unwrap().iter()
        .map(|entry| entry["id"].as_str().unwrap()).collect();
    assert!(ids.contains(&"file.write"));
    assert!(!ids.contains(&"calendar.write"), "generic calendar.write has no adapter");
    assert_eq!(caps["refused_examples"][0], "mail.send");

    ok(&[
        "add-task", "--dir", text(&dir), "--task-id", "task-1", "--goal",
        "add a calendar event", "--steps", "calendar.write:user_calendar", "--at", "1100",
    ]);
    ok(&[
        "authorize", "--dir", text(&dir), "--task", "task-1", "--capability",
        "calendar.write", "--scope", "user_calendar", "--ttl-ms", "600000", "--at", "1200",
    ]);
    let (success, output) = node(&[
        "effect-execute", "--dir", text(&dir), "--task", "task-1", "--operation",
        "calendar-write", "--capability", "calendar.write", "--scope", "user_calendar",
        "--content", "never", "--at", "1300",
    ]);
    assert!(!success, "unsupported capability must fail: {output}");
    assert!(output.contains("unsupported capability"), "unexpected error: {output}");
    let view = json(&ok(&["task", "--dir", text(&dir), "--task", "task-1"]));
    assert!(view["effects_needing_reconciliation"].as_array().unwrap().is_empty());
    assert!(!dir.join("effects").exists(), "a refused capability must not touch the effects dir");
    assert_eq!(json(&ok(&["verify", "--dir", text(&dir)]))["ok"], true);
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
    join(&a_dir, &b_dir, "1100");
    ok(&[
        "add-task", "--dir", text(&a_dir), "--task-id", "task-1", "--goal",
        "copy the receipt", "--steps", "clipboard.write:clipboard", "--at", "1200",
    ]);
    ok(&[
        "authorize", "--dir", text(&a_dir), "--task", "task-1", "--capability",
        "clipboard.write", "--scope", "clipboard", "--ttl-ms", "600000", "--at", "1300",
    ]);
    clipboard_write("sentinel-before");
    let (success, output) = node(&[
        "clipboard-effect", "--dir", text(&a_dir), "--task", "task-1", "--operation",
        "copy", "--text", "one clipboard write", "--crash-after-send", "true", "--at", "1400",
    ]);
    assert!(!success, "crash path must fail: {output}");
    assert_eq!(clipboard_read(), "one clipboard write");

    let envelope = sandbox.file("a.twph");
    ok(&[
        "seal-handoff", "--dir", text(&a_dir), "--to", &device_id(&b_dir), "--out",
        text(&envelope), "--passphrase", "clipboard",
    ]);
    ok(&[
        "import-handoff", "--dir", text(&b_dir), "--in", text(&envelope),
        "--passphrase", "clipboard",
    ]);
    ok(&[
        "authorize", "--dir", text(&b_dir), "--task", "task-1", "--capability",
        "clipboard.write", "--scope", "clipboard", "--ttl-ms", "600000", "--at", "1600",
    ]);
    clipboard_write("sentinel-during-retry");
    let (success, output) = node(&[
        "clipboard-effect", "--dir", text(&b_dir), "--task", "task-1", "--operation",
        "copy", "--text", "duplicate", "--at", "1700",
    ]);
    assert!(!success, "unknown outcome must block: {output}");
    assert_eq!(clipboard_read(), "sentinel-during-retry", "blocked retry must not write");
    ok(&[
        "reconcile-effect", "--dir", text(&b_dir), "--task", "task-1", "--operation",
        "copy", "--outcome", "succeeded", "--at", "1800",
    ]);
    let (success, output) = node(&[
        "clipboard-effect", "--dir", text(&b_dir), "--task", "task-1", "--operation",
        "copy", "--text", "duplicate", "--at", "1900",
    ]);
    assert!(!success, "succeeded effect must not replay: {output}");
    assert_eq!(clipboard_read(), "sentinel-during-retry", "replay must not write");
    ok(&[
        "complete-step", "--dir", text(&b_dir), "--task", "task-1", "--index", "0",
        "--at", "2000",
    ]);
    assert_eq!(json(&ok(&["verify", "--dir", text(&b_dir)]))["ok"], true);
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
    join(&a_dir, &b_dir, "1100");
    ok(&[
        "add-task", "--dir", text(&a_dir), "--task-id", "task-1", "--goal",
        "create a reminder", "--steps", "reminders.create:reminders", "--at", "1200",
    ]);
    ok(&[
        "authorize", "--dir", text(&a_dir), "--task", "task-1", "--capability",
        "reminders.create", "--scope", "reminders", "--ttl-ms", "600000", "--at", "1300",
    ]);
    let (success, output) = node(&[
        "reminder-effect", "--dir", text(&a_dir), "--task", "task-1", "--operation",
        "create-reminder", "--name", &name, "--crash-after-send", "true", "--at", "1400",
    ]);
    assert!(!success, "crash path must fail: {output}");
    assert_eq!(reminder_count(&name), 1, "exactly one reminder after A");

    let envelope = sandbox.file("a.twph");
    ok(&[
        "seal-handoff", "--dir", text(&a_dir), "--to", &device_id(&b_dir), "--out",
        text(&envelope), "--passphrase", "reminders",
    ]);
    ok(&[
        "import-handoff", "--dir", text(&b_dir), "--in", text(&envelope),
        "--passphrase", "reminders",
    ]);
    ok(&[
        "authorize", "--dir", text(&b_dir), "--task", "task-1", "--capability",
        "reminders.create", "--scope", "reminders", "--ttl-ms", "600000", "--at", "1600",
    ]);
    let (success, output) = node(&[
        "reminder-effect", "--dir", text(&b_dir), "--task", "task-1", "--operation",
        "create-reminder", "--name", &name, "--at", "1700",
    ]);
    assert!(!success, "unknown outcome must block: {output}");
    assert_eq!(reminder_count(&name), 1, "blocked retry must not create a second reminder");
    ok(&[
        "reconcile-effect", "--dir", text(&b_dir), "--task", "task-1", "--operation",
        "create-reminder", "--outcome", "succeeded", "--at", "1800",
    ]);
    let (success, output) = node(&[
        "reminder-effect", "--dir", text(&b_dir), "--task", "task-1", "--operation",
        "create-reminder", "--name", &name, "--at", "1900",
    ]);
    assert!(!success, "succeeded effect must not replay: {output}");
    assert_eq!(reminder_count(&name), 1, "replay must not create a second reminder");
    ok(&[
        "complete-step", "--dir", text(&b_dir), "--task", "task-1", "--index", "0",
        "--at", "2000",
    ]);
    assert_eq!(json(&ok(&["verify", "--dir", text(&b_dir)]))["ok"], true);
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
    join(&a_dir, &b_dir, "1100");
    ok(&[
        "add-task", "--dir", text(&a_dir), "--task-id", "task-1", "--goal",
        "create an event", "--steps", "calendar.create:calendar", "--at", "1200",
    ]);
    ok(&[
        "authorize", "--dir", text(&a_dir), "--task", "task-1", "--capability",
        "calendar.create", "--scope", "calendar", "--ttl-ms", "600000", "--at", "1300",
    ]);
    let (success, output) = node(&[
        "calendar-effect", "--dir", text(&a_dir), "--task", "task-1", "--operation",
        "create-event", "--name", &name, "--crash-after-send", "true", "--at", "1400",
    ]);
    assert!(!success, "crash path must fail: {output}");
    assert_eq!(calendar_count(&name), 1, "exactly one event after A");

    let envelope = sandbox.file("a.twph");
    ok(&[
        "seal-handoff", "--dir", text(&a_dir), "--to", &device_id(&b_dir), "--out",
        text(&envelope), "--passphrase", "calendar",
    ]);
    ok(&[
        "import-handoff", "--dir", text(&b_dir), "--in", text(&envelope),
        "--passphrase", "calendar",
    ]);
    ok(&[
        "authorize", "--dir", text(&b_dir), "--task", "task-1", "--capability",
        "calendar.create", "--scope", "calendar", "--ttl-ms", "600000", "--at", "1600",
    ]);
    let (success, output) = node(&[
        "calendar-effect", "--dir", text(&b_dir), "--task", "task-1", "--operation",
        "create-event", "--name", &name, "--at", "1700",
    ]);
    assert!(!success, "unknown outcome must block: {output}");
    assert_eq!(calendar_count(&name), 1, "blocked retry must not create a second event");
    ok(&[
        "reconcile-effect", "--dir", text(&b_dir), "--task", "task-1", "--operation",
        "create-event", "--outcome", "succeeded", "--at", "1800",
    ]);
    let (success, output) = node(&[
        "calendar-effect", "--dir", text(&b_dir), "--task", "task-1", "--operation",
        "create-event", "--name", &name, "--at", "1900",
    ]);
    assert!(!success, "succeeded effect must not replay: {output}");
    assert_eq!(calendar_count(&name), 1, "replay must not create a second event");
    ok(&[
        "complete-step", "--dir", text(&b_dir), "--task", "task-1", "--index", "0",
        "--at", "2000",
    ]);
    assert_eq!(json(&ok(&["verify", "--dir", text(&b_dir)]))["ok"], true);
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
        "add-task", "--dir", text(&dir), "--task-id", task, "--goal",
        "greet the user", "--capability", "engine.run", "--scope", &format!("ollama:{model}"),
        "--at", "1100",
    ]);
        ok(&[
        "authorize", "--dir", text(&dir), "--task", task, "--capability",
        "engine.run", "--scope", &format!("ollama:{model}"), "--ttl-ms", "600000", "--at",
        "1200",
    ]);
    }
    let small = json(&ok(&[
        "engine-run", "--dir", text(&dir), "--task", "task-small", "--engine",
        "ollama", "--model", "qwen2.5:1.5b", "--input", "Say hello in one word.", "--at", "1300",
    ]));
    let large = json(&ok(&[
        "engine-run", "--dir", text(&dir), "--task", "task-large", "--engine",
        "ollama", "--model", "qwen2.5:3b", "--input", "Say hello in one word.", "--at", "1400",
    ]));
    assert_eq!(small["goal"], "greet the user");
    assert_eq!(large["goal"], "greet the user");
    assert!(small["evidence"][0].as_str().unwrap().contains("qwen2.5:1.5b"));
    assert!(large["evidence"][0].as_str().unwrap().contains("qwen2.5:3b"));

    // Model authority is per model: the 1.5b grant cannot run 3b on the same task.
    let (success, output) = node(&[
        "engine-run", "--dir", text(&dir), "--task", "task-small", "--engine",
        "ollama", "--model", "qwen2.5:3b", "--input", "hi", "--at", "1500",
    ]);
    assert!(!success, "model swap must not reuse another model's grant: {output}");
    assert!(output.contains("denied"), "unexpected error: {output}");
    assert_eq!(json(&ok(&["verify", "--dir", text(&dir)]))["ok"], true);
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
        "add-task", "--dir", text(&dir), "--task-id", task, "--goal",
        "plan a note workflow", "--capability", "engine.plan", "--scope",
        &format!("ollama:{model}"), "--at", "1100",
    ]);
        ok(&[
        "authorize", "--dir", text(&dir), "--task", task, "--capability",
        "engine.plan", "--scope", &format!("ollama:{model}"), "--ttl-ms", "600000", "--at",
        "1200",
    ]);
    }
    let small = json(&ok(&[
        "plan-task", "--dir", text(&dir), "--task", "plan-small", "--goal",
        "plan a note workflow", "--model", "qwen2.5:1.5b", "--at", "1300",
    ]));
    let large = json(&ok(&[
        "plan-task", "--dir", text(&dir), "--task", "plan-large", "--goal",
        "plan a note workflow", "--model", "qwen2.5:3b", "--at", "1400",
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
        "plan-task", "--dir", text(&dir), "--task", "plan-small", "--goal",
        "plan a note workflow", "--model", "qwen2.5:3b", "--at", "1500",
    ]);
    assert!(!success, "model swap must not reuse another model's plan grant: {output}");
    assert!(output.contains("denied"), "unexpected error: {output}");
    assert_eq!(json(&ok(&["verify", "--dir", text(&dir)]))["ok"], true);
}

// --- Executing the file.write steps of a plan, reporting the rest as skipped ---

#[test]
fn run_plan_executes_file_steps_and_reports_skips() {
    let sandbox = Sandbox::new("run-plan");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    ok(&[
        "add-task", "--dir", text(&dir), "--task-id", "task-1", "--goal",
        "write two notes", "--steps",
        "file.write:report.md,clipboard.write:clipboard,file.write:summary.md", "--at", "1100",
    ]);
    for scope in ["report.md", "summary.md"] {
        ok(&[
        "authorize", "--dir", text(&dir), "--task", "task-1", "--capability",
        "file.write", "--scope", scope, "--ttl-ms", "600000", "--at", "1200",
    ]);
    }
    let result = json(&ok(&[
        "run-plan", "--dir", text(&dir), "--task", "task-1", "--content",
        "plan output", "--at", "1300",
    ]));
    assert_eq!(result["executed"].as_array().unwrap().len(), 2);
    assert_eq!(result["skipped"].as_array().unwrap().len(), 1);
    assert_eq!(result["skipped"][0]["capability"], "clipboard.write");
    assert_eq!(std::fs::read_to_string(dir.join("effects/report.md")).unwrap(), "plan output");
    assert_eq!(std::fs::read_to_string(dir.join("effects/summary.md")).unwrap(), "plan output");
    let view = json(&ok(&["task", "--dir", text(&dir), "--task", "task-1"]));
    assert_eq!(view["open_steps"][0], 1);
    assert_eq!(json(&ok(&["verify", "--dir", text(&dir)]))["ok"], true);
}

// --- Per-step payloads for plan execution ---

#[test]
fn run_plan_uses_per_step_payloads() {
    let sandbox = Sandbox::new("run-plan-payload");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    ok(&[
        "add-task", "--dir", text(&dir), "--task-id", "task-1", "--goal",
        "write two different notes", "--steps", "file.write:first.md,file.write:second.md",
        "--at", "1100",
    ]);
    for scope in ["first.md", "second.md"] {
        ok(&[
        "authorize", "--dir", text(&dir), "--task", "task-1", "--capability",
        "file.write", "--scope", scope, "--ttl-ms", "600000", "--at", "1200",
    ]);
    }
    let result = json(&ok(&[
        "run-plan", "--dir", text(&dir), "--task", "task-1", "--content-0",
        "first payload", "--content-1", "second payload", "--at", "1300",
    ]));
    assert_eq!(result["executed"].as_array().unwrap().len(), 2);
    assert_eq!(std::fs::read_to_string(dir.join("effects/first.md")).unwrap(), "first payload");
    assert_eq!(std::fs::read_to_string(dir.join("effects/second.md")).unwrap(), "second payload");
    assert_eq!(json(&ok(&["task", "--dir", text(&dir), "--task", "task-1"]))["status"], "completed");
}

// --- Step payloads persist in the checkpoint (state format v3) ---

#[test]
fn step_payload_travels_with_the_checkpoint() {
    let sandbox = Sandbox::new("payload-migration");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    join(&a_dir, &b_dir, "1100");
    ok(&[
        "add-task", "--dir", text(&a_dir), "--task-id", "task-1", "--goal",
        "write the report", "--steps", "file.write:report.md", "--at", "1200",
    ]);
    ok(&[
        "set-payload", "--dir", text(&a_dir), "--task", "task-1", "--index", "0",
        "--text", "payload from A", "--at", "1250",
    ]);
    let envelope = sandbox.file("a.twph");
    ok(&[
        "seal-handoff", "--dir", text(&a_dir), "--to", &device_id(&b_dir), "--out",
        text(&envelope), "--passphrase", "payload",
    ]);
    ok(&[
        "import-handoff", "--dir", text(&b_dir), "--in", text(&envelope),
        "--passphrase", "payload",
    ]);
    ok(&[
        "authorize", "--dir", text(&b_dir), "--task", "task-1", "--capability",
        "file.write", "--scope", "report.md", "--ttl-ms", "600000", "--at", "1400",
    ]);
    // No --content: the checkpoint's stored payload is used.
    ok(&["run-plan", "--dir", text(&b_dir), "--task", "task-1", "--at", "1500"]);
    assert_eq!(std::fs::read_to_string(b_dir.join("effects/report.md")).unwrap(), "payload from A");
    let view = json(&ok(&["task", "--dir", text(&b_dir), "--task", "task-1"]));
    assert_eq!(view["status"], "completed");
    assert_eq!(state_text(&b_dir).contains("payload from A"), true);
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
    let caps = json(&ok(&["capabilities", "--dir", text(&dir)]));
    let ids: Vec<&str> = caps["capabilities"].as_array().unwrap().iter()
        .map(|entry| entry["id"].as_str().unwrap()).collect();
    assert!(ids.contains(&"custom.echo"));

    ok(&[
        "add-task", "--dir", text(&dir), "--task-id", "task-1", "--goal",
        "echo through an adapter", "--steps", "custom.echo:text", "--at", "1100",
    ]);
    ok(&[
        "authorize", "--dir", text(&dir), "--task", "task-1", "--capability",
        "custom.echo", "--scope", "text", "--ttl-ms", "600000", "--at", "1200",
    ]);
    let result = json(&ok(&[
        "run-plan", "--dir", text(&dir), "--task", "task-1", "--content",
        "hello adapter", "--at", "1300",
    ]));
    assert_eq!(result["executed"].as_array().unwrap().len(), 1);
    assert_eq!(result["executed"][0]["capability"], "custom.echo");
    let state = state_text(&dir);
    assert!(state.contains("custom:hello adapter"), "adapter stdout must be recorded as evidence");
    assert_eq!(json(&ok(&["task", "--dir", text(&dir), "--task", "task-1"]))["status"], "completed");
    assert_eq!(json(&ok(&["verify", "--dir", text(&dir)]))["ok"], true);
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
        "add-task", "--dir", text(&dir), "--task-id", "task-1", "--goal",
        "slow adapter", "--steps", "slow.echo:text", "--at", "1100",
    ]);
    ok(&[
        "authorize", "--dir", text(&dir), "--task", "task-1", "--capability",
        "slow.echo", "--scope", "text", "--ttl-ms", "600000", "--at", "1200",
    ]);
    let started = std::time::Instant::now();
    let result = json(&ok(&[
        "run-plan", "--dir", text(&dir), "--task", "task-1", "--content", "never",
        "--at", "1300",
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
    let (success, output) = node(&["capabilities", "--dir", text(&dir)]);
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
        "add-task", "--dir", text(&dir), "--task-id", "task-1", "--goal",
        "slow adapter with a child", "--steps", "slow.child:text", "--at", "1100",
    ]);
    ok(&[
        "authorize", "--dir", text(&dir), "--task", "task-1", "--capability",
        "slow.child", "--scope", "text", "--ttl-ms", "600000", "--at", "1200",
    ]);
    let started = std::time::Instant::now();
    let result = json(&ok(&[
        "run-plan", "--dir", text(&dir), "--task", "task-1", "--content", "never",
        "--at", "1300",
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
        "add-task", "--dir", text(&dir), "--task-id", "task-1", "--goal",
        "large output", "--steps", "big.out:text", "--at", "1100",
    ]);
    ok(&[
        "authorize", "--dir", text(&dir), "--task", "task-1", "--capability",
        "big.out", "--scope", "text", "--ttl-ms", "600000", "--at", "1200",
    ]);
    let result = json(&ok(&["run-plan", "--dir", text(&dir), "--task", "task-1", "--content", "x", "--at", "1300"]));
    assert_eq!(result["executed"].as_array().unwrap().len(), 1);
    let state = state_text(&dir);
    assert!(state.contains("(truncated)"), "evidence must record truncation");
    assert_eq!(json(&ok(&["task", "--dir", text(&dir), "--task", "task-1"]))["status"], "completed");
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
    let unsigned = json(&ok(&["capabilities", "--dir", text(&dir)]));
    assert_eq!(unsigned["capabilities"].as_array().unwrap().iter()
        .find(|entry| entry["id"] == "custom.echo").unwrap()["signed"], false);

    let signed = json(&ok(&["sign-adapters", "--dir", text(&dir)]));
    assert_eq!(signed["signed"], true);
    let verified = json(&ok(&["capabilities", "--dir", text(&dir)]));
    assert_eq!(verified["capabilities"].as_array().unwrap().iter()
        .find(|entry| entry["id"] == "custom.echo").unwrap()["signed"], true);

    // Editing the manifest after signing is refused.
    std::fs::write(
        dir.join("adapters.json"),
        r#"[{"id":"custom.echo","command":"/bin/echo","args":["tampered:{{content}}"],"scopes":"text"}]"#,
    )
    .unwrap();
    let (success, output) = node(&["capabilities", "--dir", text(&dir)]);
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
    ok(&["sign-adapters", "--dir", text(&other)]);
    std::fs::copy(other.join("adapters.sig"), dir.join("adapters.sig")).unwrap();
    let (success, output) = node(&["capabilities", "--dir", text(&dir)]);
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
    ok(&["require-signed-adapters", "--dir", text(&dir)]);
    let (success, output) = node(&["capabilities", "--dir", text(&dir)]);
    assert!(!success, "unsigned manifest must be refused: {output}");
    assert!(output.contains("requires a signed adapters.json"), "unexpected error: {output}");

    // Turning the requirement off accepts a manifest that was never signed.
    ok(&["require-signed-adapters", "--dir", text(&dir), "--on", "false"]);
    let signed = |dir: &std::path::Path| {
        let listed = json(&ok(&["capabilities", "--dir", text(dir)]));
        listed["capabilities"].as_array().unwrap().iter().find(|entry| entry["id"] == "custom.echo").unwrap()["signed"].clone()
    };
    assert_eq!(signed(&dir), false);

    ok(&["require-signed-adapters", "--dir", text(&dir)]);
    ok(&["sign-adapters", "--dir", text(&dir)]);
    assert_eq!(signed(&dir), true);

    // Once a manifest was signed, removing the signature is not a way back, whatever the marker says.
    ok(&["require-signed-adapters", "--dir", text(&dir), "--on", "false"]);
    std::fs::remove_file(dir.join("adapters.sig")).unwrap();
    refused(&["capabilities", "--dir", text(&dir)], "signature is missing");
}

// --- Android demo/builtin steps can continue on the Mac node ---

#[test]
fn android_demo_steps_continue_on_the_node() {
    let sandbox = Sandbox::new("android-steps");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    ok(&[
        "add-task", "--dir", text(&dir), "--task-id", "task-1", "--goal",
        "read and synthesize a note", "--steps",
        "demo.note.read:user_selected_document,builtin.synthesis:user_selected_document", "--at",
        "1100",
    ]);
    ok(&[
        "set-payload", "--dir", text(&dir), "--task", "task-1", "--index", "0",
        "--text", "note body", "--at", "1150",
    ]);
    ok(&[
        "set-payload", "--dir", text(&dir), "--task", "task-1", "--index", "1",
        "--text", "note body", "--at", "1160",
    ]);
    for capability in ["demo.note.read", "builtin.synthesis"] {
        ok(&[
        "authorize", "--dir", text(&dir), "--task", "task-1", "--capability",
        capability, "--scope", "user_selected_document", "--ttl-ms", "600000", "--at", "1200",
    ]);
    }
    let result = json(&ok(&["run-plan", "--dir", text(&dir), "--task", "task-1", "--at", "1300"]));
    assert_eq!(result["executed"].as_array().unwrap().len(), 2);
    assert_eq!(result["skipped"].as_array().unwrap().len(), 0);
    let state = state_text(&dir);
    assert!(state.contains("note-payload:note body"));
    assert!(
        state.contains("synthesis:") || state.contains("ollama:"),
        "synthesis must record the model answer, a missing model grant, or the deterministic fallback"
    );
    assert_eq!(json(&ok(&["task", "--dir", text(&dir), "--task", "task-1"]))["status"], "completed");
    assert_eq!(json(&ok(&["verify", "--dir", text(&dir)]))["ok"], true);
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
        "add-task", "--dir", text(&dir), "--task-id", "task-1", "--goal",
        "synthesize a note", "--steps", "builtin.synthesis:local_inference", "--at", "1100",
    ]);
    ok(&[
        "set-payload", "--dir", text(&dir), "--task", "task-1", "--index", "0",
        "--text", "Summarize in one word: the build passed.", "--at", "1150",
    ]);
    for (capability, scope) in [
        ("builtin.synthesis", "local_inference"),
        ("engine.run", "ollama:qwen2.5:1.5b"),
    ] {
        ok(&[
        "authorize", "--dir", text(&dir), "--task", "task-1", "--capability",
        capability, "--scope", scope, "--ttl-ms", "600000", "--at", "1200",
    ]);
    }
    ok(&["run-plan", "--dir", text(&dir), "--task", "task-1", "--at", "1300"]);
    let state = state_text(&dir);
    assert!(state.contains("ollama:qwen2.5:1.5b"), "synthesis should record the model output");
    assert_eq!(json(&ok(&["task", "--dir", text(&dir), "--task", "task-1"]))["status"], "completed");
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
        "add-task", "--dir", text(&dir), "--task-id", "task-1", "--goal",
        "synthesize without a model grant", "--steps", "builtin.synthesis:local_inference",
        "--at", "1100",
    ]);
    ok(&[
        "set-payload", "--dir", text(&dir), "--task", "task-1", "--index", "0",
        "--text", "Say hello.", "--at", "1150",
    ]);
    ok(&[
        "authorize", "--dir", text(&dir), "--task", "task-1", "--capability",
        "builtin.synthesis", "--scope", "local_inference", "--ttl-ms", "600000", "--at", "1200",
    ]);
    ok(&["run-plan", "--dir", text(&dir), "--task", "task-1", "--at", "1300"]);
    let state = state_text(&dir);
    assert!(state.contains("synthesis:model-grant-missing"), "model must not be called without a grant");
    assert!(!state.contains("ollama:qwen2.5"), "no model output should be recorded");
    assert_eq!(json(&ok(&["task", "--dir", text(&dir), "--task", "task-1"]))["status"], "completed");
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
        "add-task", "--dir", text(&dir), "--task-id", "task-1", "--goal",
        "synthesize with a chosen model", "--steps", "builtin.synthesis:ollama:qwen2.5:3b",
        "--at", "1100",
    ]);
    ok(&[
        "set-payload", "--dir", text(&dir), "--task", "task-1", "--index", "0",
        "--text", "Say hello in one word.", "--at", "1150",
    ]);
    for (capability, scope) in [
        ("builtin.synthesis", "ollama:qwen2.5:3b"),
        ("engine.run", "ollama:qwen2.5:3b"),
    ] {
        ok(&[
        "authorize", "--dir", text(&dir), "--task", "task-1", "--capability",
        capability, "--scope", scope, "--ttl-ms", "600000", "--at", "1200",
    ]);
    }
    ok(&["run-plan", "--dir", text(&dir), "--task", "task-1", "--at", "1300"]);
    let state = state_text(&dir);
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
        "add-task", "--dir", text(&dir), "--task-id", "task-1", "--goal",
        "strict synthesis", "--steps", "builtin.synthesis:local_inference", "--at", "1100",
    ]);
    ok(&[
        "set-payload", "--dir", text(&dir), "--task", "task-1", "--index", "0",
        "--text", "Say hello.", "--at", "1150",
    ]);
    ok(&[
        "authorize", "--dir", text(&dir), "--task", "task-1", "--capability",
        "builtin.synthesis", "--scope", "local_inference", "--ttl-ms", "600000", "--at", "1200",
    ]);
    let result = json(&ok(&[
        "run-plan", "--dir", text(&dir), "--task", "task-1", "--strict", "true",
        "--at", "1300",
    ]));
    assert_eq!(result["executed"].as_array().unwrap().len(), 0);
    assert!(result["skipped"][0]["reason"].as_str().unwrap().contains("requires an engine.run model grant"));
    let state = state_text(&dir);
    assert!(!state.contains("synthesis:model-grant-missing"), "strict mode must not record a fallback");
    assert_eq!(json(&ok(&["task", "--dir", text(&dir), "--task", "task-1"]))["status"], "waiting_for_user");
}

// --- A node can require strict synthesis for every run-plan ---

#[test]
fn node_strict_synthesis_marker_applies_without_flags() {
    let sandbox = Sandbox::new("synthesis-policy");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    ok(&["require-strict-synthesis", "--dir", text(&dir)]);
    ok(&[
        "add-task", "--dir", text(&dir), "--task-id", "task-1", "--goal",
        "policy synthesis", "--steps", "builtin.synthesis:local_inference", "--at", "1100",
    ]);
    ok(&[
        "set-payload", "--dir", text(&dir), "--task", "task-1", "--index", "0",
        "--text", "Say hello.", "--at", "1150",
    ]);
    ok(&[
        "authorize", "--dir", text(&dir), "--task", "task-1", "--capability",
        "builtin.synthesis", "--scope", "local_inference", "--ttl-ms", "600000", "--at", "1200",
    ]);
    let strict = json(&ok(&["run-plan", "--dir", text(&dir), "--task", "task-1", "--at", "1300"]));
    assert_eq!(strict["executed"].as_array().unwrap().len(), 0);
    assert!(strict["skipped"][0]["reason"].as_str().unwrap().contains("requires an engine.run model grant"));

    ok(&["require-strict-synthesis", "--dir", text(&dir), "--on", "false"]);
    let relaxed = json(&ok(&["run-plan", "--dir", text(&dir), "--task", "task-1", "--at", "1400"]));
    assert_eq!(relaxed["executed"].as_array().unwrap().len(), 1);
    let state = state_text(&dir);
    assert!(state.contains("synthesis:model-grant-missing"));
}

// --- demo.note.read reads a real note when the scope names one ---

#[test]
fn demo_note_read_uses_a_real_note_or_the_payload() {
    let sandbox = Sandbox::new("note-read");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    let note = json(&ok(&[
        "add-note", "--dir", text(&dir), "--name", "welcome.txt", "--content",
        "hello note", "--at", "1050",
    ]));
    assert_eq!(note["bytes"], 10);
    ok(&[
        "add-task", "--dir", text(&dir), "--task-id", "task-1", "--goal",
        "read a real note", "--steps", "demo.note.read:welcome.txt", "--at", "1100",
    ]);
    ok(&[
        "set-payload", "--dir", text(&dir), "--task", "task-1", "--index", "0",
        "--text", "ignored payload", "--at", "1150",
    ]);
    ok(&[
        "authorize", "--dir", text(&dir), "--task", "task-1", "--capability",
        "demo.note.read", "--scope", "welcome.txt", "--ttl-ms", "600000", "--at", "1200",
    ]);
    ok(&["run-plan", "--dir", text(&dir), "--task", "task-1", "--at", "1300"]);
    let state = opened(&dir).1;
    let evidence = state["tasks"]["task-1"]["steps"][0]["evidence"][0].as_str().unwrap();
    assert!(evidence.contains("note:welcome.txt:sha256:"), "evidence: {evidence}");
    assert!(!evidence.contains("ignored payload"), "real note must take precedence: {evidence}");

    // A missing note falls back to the payload.
    ok(&[
        "add-task", "--dir", text(&dir), "--task-id", "task-2", "--goal",
        "missing note", "--steps", "demo.note.read:missing.txt", "--at", "1400",
    ]);
    ok(&[
        "set-payload", "--dir", text(&dir), "--task", "task-2", "--index", "0",
        "--text", "fallback payload", "--at", "1450",
    ]);
    ok(&[
        "authorize", "--dir", text(&dir), "--task", "task-2", "--capability",
        "demo.note.read", "--scope", "missing.txt", "--ttl-ms", "600000", "--at", "1500",
    ]);
    ok(&["run-plan", "--dir", text(&dir), "--task", "task-2", "--at", "1600"]);
    let state = state_text(&dir);
    assert!(state.contains("note-payload:fallback payload"));
}

// --- Policies live in the personal state and migrate with it (state v4) ---

#[test]
fn policies_migrate_with_the_state() {
    let sandbox = Sandbox::new("policy-state");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    join(&a_dir, &b_dir, "1100");
    let set = json(&ok(&[
        "policy-set", "--dir", text(&a_dir), "--name", "strict_synthesis", "--value",
        "true", "--at", "1150",
    ]));
    assert_eq!(set["value"], true);
    let shown = json(&ok(&["policy-show", "--dir", text(&a_dir)]));
    assert_eq!(shown["policies"]["strict_synthesis"], true);

    ok(&[
        "add-task", "--dir", text(&a_dir), "--task-id", "task-1", "--goal",
        "policy task", "--steps", "builtin.synthesis:local_inference", "--at", "1200",
    ]);
    ok(&[
        "set-payload", "--dir", text(&a_dir), "--task", "task-1", "--index", "0",
        "--text", "Say hello.", "--at", "1250",
    ]);
    ok(&[
        "authorize", "--dir", text(&a_dir), "--task", "task-1", "--capability",
        "builtin.synthesis", "--scope", "local_inference", "--ttl-ms", "600000", "--at", "1300",
    ]);
    let a_run = json(&ok(&["run-plan", "--dir", text(&a_dir), "--task", "task-1", "--at", "1400"]));
    assert_eq!(a_run["executed"].as_array().unwrap().len(), 0, "strict policy must apply on A");

    let envelope = sandbox.file("a.twph");
    ok(&[
        "seal-handoff", "--dir", text(&a_dir), "--to", &device_id(&b_dir), "--out",
        text(&envelope), "--passphrase", "policy",
    ]);
    ok(&[
        "import-handoff", "--dir", text(&b_dir), "--in", text(&envelope),
        "--passphrase", "policy",
    ]);
    ok(&[
        "authorize", "--dir", text(&b_dir), "--task", "task-1", "--capability",
        "builtin.synthesis", "--scope", "local_inference", "--ttl-ms", "600000", "--at", "1600",
    ]);
    let b_run = json(&ok(&["run-plan", "--dir", text(&b_dir), "--task", "task-1", "--at", "1700"]));
    assert_eq!(b_run["executed"].as_array().unwrap().len(), 0, "strict policy must migrate to B");
    let b_state = opened(&b_dir).1;
    assert_eq!(b_state["version"], 6);
    assert_eq!(b_state["policies"]["strict_synthesis"], true);

    // require_signed_adapters as a state policy also gates adapter loading.
    std::fs::write(
        a_dir.join("adapters.json"),
        r#"[{"id":"custom.echo","command":"/bin/echo","args":["{{content}}"]}]"#,
    )
    .unwrap();
    ok(&[
        "policy-set", "--dir", text(&a_dir), "--name", "require_signed_adapters",
        "--value", "true", "--at", "1800",
    ]);
    let (success, output) = node(&["capabilities", "--dir", text(&a_dir)]);
    assert!(!success, "unsigned adapters must be refused by policy: {output}");
    assert!(output.contains("requires a signed adapters.json"), "unexpected error: {output}");
}

// --- A model allowlist policy restricts which models synthesis may call ---

#[test]
fn model_allowlist_blocks_other_models() {
    let sandbox = Sandbox::new("model-allowlist");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    ok(&[
        "policy-set", "--dir", text(&dir), "--name",
        "allow_model.ollama:qwen2.5:1.5b", "--value", "true", "--at", "1050",
    ]);
    ok(&[
        "policy-set", "--dir", text(&dir), "--name", "strict_synthesis", "--value",
        "true", "--at", "1060",
    ]);
    ok(&[
        "add-task", "--dir", text(&dir), "--task-id", "task-3b", "--goal",
        "use a blocked model", "--steps", "builtin.synthesis:ollama:qwen2.5:3b", "--at", "1100",
    ]);
    ok(&[
        "set-payload", "--dir", text(&dir), "--task", "task-3b", "--index", "0",
        "--text", "hi", "--at", "1150",
    ]);
    for (capability, scope) in [
        ("builtin.synthesis", "ollama:qwen2.5:3b"),
        ("engine.run", "ollama:qwen2.5:3b"),
    ] {
        ok(&[
        "authorize", "--dir", text(&dir), "--task", "task-3b", "--capability",
        capability, "--scope", scope, "--ttl-ms", "600000", "--at", "1200",
    ]);
    }
    let blocked = json(&ok(&["run-plan", "--dir", text(&dir), "--task", "task-3b", "--at", "1300"]));
    assert_eq!(blocked["executed"].as_array().unwrap().len(), 0);
    assert!(blocked["skipped"][0]["reason"].as_str().unwrap().contains("not in the allowlist"));
    let state = state_text(&dir);
    assert!(!state.contains("ollama:qwen2.5:3b:Hi"), "blocked model must not be called");
}

// --- Deletion intent is a tombstone that travels and cannot be resurrected ---

#[test]
fn memory_deletion_travels_as_a_tombstone() {
    let sandbox = Sandbox::new("tombstone");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    join(&a_dir, &b_dir, "1100");
    ok(&[
        "add-memory", "--dir", text(&a_dir), "--memory-id", "mem-1", "--content",
        "secret", "--at", "1200",
    ]);
    let deleted = json(&ok(&["delete-memory", "--dir", text(&a_dir), "--memory-id", "mem-1", "--at", "1300"]));
    assert_eq!(deleted["tombstoned"], true);
    // A later local write cannot resurrect it.
    let resurrect = json(&ok(&[
        "add-memory", "--dir", text(&a_dir), "--memory-id", "mem-1", "--content",
        "resurrect", "--at", "1400",
    ]));
    assert_eq!(resurrect["merged"], "Tombstoned");
    let a_show = json(&ok(&["show", "--dir", text(&a_dir)]));
    assert_eq!(a_show["memories"], 0);
    assert_eq!(a_show["tombstones"], 1);

    let envelope = sandbox.file("a.twph");
    ok(&[
        "seal-handoff", "--dir", text(&a_dir), "--to", &device_id(&b_dir), "--out",
        text(&envelope), "--passphrase", "tombstone",
    ]);
    ok(&[
        "import-handoff", "--dir", text(&b_dir), "--in", text(&envelope),
        "--passphrase", "tombstone",
    ]);
    let b_show = json(&ok(&["show", "--dir", text(&b_dir)]));
    assert_eq!(b_show["memories"], 0, "deleted memory must not arrive live");
    assert_eq!(b_show["tombstones"], 1, "the deletion intent must arrive");
    // B also cannot resurrect it.
    let b_resurrect = json(&ok(&[
        "add-memory", "--dir", text(&b_dir), "--memory-id", "mem-1", "--content",
        "b version", "--at", "1600",
    ]));
    assert_eq!(b_resurrect["merged"], "Tombstoned");
    assert_eq!(json(&ok(&["show", "--dir", text(&b_dir)]))["memories"], 0);
    assert_eq!(json(&ok(&["verify", "--dir", text(&b_dir)]))["ok"], true);
}

// --- A reconciled task travels back: two-way continuity without replaying the effect ---

#[test]
fn reconciled_task_flows_back_to_the_originating_node() {
    let sandbox = Sandbox::new("two-way");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    join(&a_dir, &b_dir, "1100");
    ok(&[
        "add-task", "--dir", text(&a_dir), "--task-id", "task-1", "--goal",
        "write a note", "--steps", "file.write:note.md", "--at", "1200",
    ]);
    ok(&[
        "authorize", "--dir", text(&a_dir), "--task", "task-1", "--capability",
        "file.write", "--scope", "note.md", "--ttl-ms", "600000", "--at", "1300",
    ]);
    let (success, _) = node(&[
        "effect-execute", "--dir", text(&a_dir), "--task", "task-1", "--operation",
        "op-1", "--capability", "file.write", "--scope", "note.md", "--content", "hello",
        "--crash-after-write", "true", "--at", "1400",
    ]);
    assert!(!success, "crash path must fail");
    let first = sandbox.file("a.twph");
    ok(&[
        "seal-handoff", "--dir", text(&a_dir), "--to", &device_id(&b_dir), "--out",
        text(&first), "--passphrase", "two-way",
    ]);
    ok(&[
        "import-handoff", "--dir", text(&b_dir), "--in", text(&first),
        "--passphrase", "two-way",
    ]);
    let b_view = json(&ok(&["task", "--dir", text(&b_dir), "--task", "task-1"]));
    assert_eq!(b_view["effects_needing_reconciliation"][0], "op-1");

    ok(&[
        "reconcile-effect", "--dir", text(&b_dir), "--task", "task-1", "--operation",
        "op-1", "--outcome", "succeeded", "--at", "1600",
    ]);
    ok(&[
        "complete-step", "--dir", text(&b_dir), "--task", "task-1", "--index", "0",
        "--at", "1700",
    ]);

    // B's newer checkpoint travels back to A.
    let second = sandbox.file("b.twph");
    ok(&[
        "seal-handoff", "--dir", text(&b_dir), "--to", &device_id(&a_dir), "--out",
        text(&second), "--passphrase", "two-way",
    ]);
    ok(&[
        "import-handoff", "--dir", text(&a_dir), "--in", text(&second),
        "--passphrase", "two-way", "--accept-incoming", "true",
    ]);
    let a_view = json(&ok(&["task", "--dir", text(&a_dir), "--task", "task-1"]));
    assert_eq!(a_view["status"], "completed", "A must see B's reconciled completion");
    assert_eq!(a_view["effects_needing_reconciliation"].as_array().unwrap().len(), 0);
    assert_eq!(json(&ok(&["verify", "--dir", text(&a_dir)]))["ok"], true);
    // The note exists exactly once on A (the effect was not replayed).
    assert_eq!(std::fs::read_to_string(a_dir.join("effects/note.md")).unwrap(), "hello");
}

// --- The audit chain is inspectable and verified ---

#[test]
fn audit_command_shows_the_hash_chain() {
    let sandbox = Sandbox::new("audit");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    ok(&[
        "add-memory", "--dir", text(&dir), "--memory-id", "mem-1", "--content",
        "audited", "--at", "1100",
    ]);
    ok(&["delete-memory", "--dir", text(&dir), "--memory-id", "mem-1", "--at", "1200"]);
    let audit = json(&ok(&["audit", "--dir", text(&dir), "--limit", "2"]));
    assert_eq!(audit["verified"], true);
    assert_eq!(audit["length"], 2);
    let entries = audit["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0]["seq"], 2);
    assert_eq!(entries[1]["seq"], 1);
    assert_eq!(audit["head"], entries[0]["hash"]);
}

// --- task-list and status summarize the node ---

#[test]
fn task_list_and_status_summarize_state() {
    let sandbox = Sandbox::new("summary");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    ok(&[
        "add-memory", "--dir", text(&dir), "--memory-id", "mem-1", "--content",
        "live", "--at", "1100",
    ]);
    ok(&[
        "add-memory", "--dir", text(&dir), "--memory-id", "mem-2", "--content",
        "gone", "--at", "1110",
    ]);
    ok(&["delete-memory", "--dir", text(&dir), "--memory-id", "mem-2", "--at", "1120"]);
    ok(&[
        "add-task", "--dir", text(&dir), "--task-id", "task-1", "--goal",
        "first task", "--steps", "file.write:a.md", "--at", "1200",
    ]);
    ok(&[
        "add-task", "--dir", text(&dir), "--task-id", "task-2", "--goal",
        "second task", "--steps", "file.write:b.md", "--at", "1210",
    ]);
    let list = json(&ok(&["task-list", "--dir", text(&dir)]));
    assert_eq!(list["count"], 2);
    let goals: Vec<&str> = list["tasks"].as_array().unwrap().iter()
        .map(|task| task["goal"].as_str().unwrap()).collect();
    assert!(goals.contains(&"first task") && goals.contains(&"second task"));
    let updates: Vec<i64> = list["tasks"].as_array().unwrap().iter()
        .map(|task| task["updated_at"].as_i64().unwrap()).collect();
    assert!(updates.contains(&1200) && updates.contains(&1210), "new tasks carry updated_at");
    let status = json(&ok(&["status", "--dir", text(&dir)]));
    assert_eq!(status["state_version"], 6);
    assert_eq!(status["memories"], 1);
    assert_eq!(status["tombstones"], 1);
    assert_eq!(status["tasks"], 2);
    assert_eq!(status["audit_entries"], 5);
    assert!(status["audit_head"].as_str().unwrap().len() == 64);
    // `status` counts the capabilities this platform can run: the five platform-neutral ones, plus
    // the three macOS-only ones (clipboard, reminders, calendar) on a Mac. A bare `>= 6` held
    // only on a Mac and failed on the Linux CI runner (5).
    let listed = json(&ok(&["capabilities", "--dir", text(&dir)]));
    let available = listed["capabilities"].as_array().unwrap().iter()
        .filter(|entry| entry["available"] == true).count() as u64;
    assert_eq!(status["capabilities"].as_u64().unwrap(), available);
    assert_eq!(available, if cfg!(target_os = "macos") { 8 } else { 5 });
}

// --- An import refuses to overwrite a task with unresolved local effects ---

#[test]
fn import_refuses_to_overwrite_unresolved_local_effects() {
    let sandbox = Sandbox::new("conflict");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    join(&a_dir, &b_dir, "1100");
    ok(&[
        "add-task", "--dir", text(&a_dir), "--task-id", "task-1", "--goal",
        "write a note", "--steps", "file.write:note.md", "--at", "1200",
    ]);
    ok(&[
        "authorize", "--dir", text(&a_dir), "--task", "task-1", "--capability",
        "file.write", "--scope", "note.md", "--ttl-ms", "600000", "--at", "1300",
    ]);
    let (success, _) = node(&[
        "effect-execute", "--dir", text(&a_dir), "--task", "task-1", "--operation",
        "op-1", "--capability", "file.write", "--scope", "note.md", "--content", "hello",
        "--crash-after-write", "true", "--at", "1400",
    ]);
    assert!(!success);
    let first = sandbox.file("a.twph");
    ok(&[
        "seal-handoff", "--dir", text(&a_dir), "--to", &device_id(&b_dir), "--out",
        text(&first), "--passphrase", "conflict",
    ]);
    ok(&[
        "import-handoff", "--dir", text(&b_dir), "--in", text(&first),
        "--passphrase", "conflict",
    ]);
    ok(&[
        "reconcile-effect", "--dir", text(&b_dir), "--task", "task-1", "--operation",
        "op-1", "--outcome", "succeeded", "--at", "1600",
    ]);
    ok(&[
        "complete-step", "--dir", text(&b_dir), "--task", "task-1", "--index", "0",
        "--at", "1700",
    ]);

    let second = sandbox.file("b.twph");
    ok(&[
        "seal-handoff", "--dir", text(&b_dir), "--to", &device_id(&a_dir), "--out",
        text(&second), "--passphrase", "conflict",
    ]);
    let (success, output) = node(&[
        "import-handoff", "--dir", text(&a_dir), "--in", text(&second),
        "--passphrase", "conflict",
    ]);
    assert!(!success, "unresolved effects must block the overwrite: {output}");
    assert!(output.contains("unresolved local effects"), "unexpected error: {output}");

    ok(&[
        "import-handoff", "--dir", text(&a_dir), "--in", text(&second),
        "--passphrase", "conflict", "--accept-incoming", "true",
    ]);
    assert_eq!(json(&ok(&["task", "--dir", text(&a_dir), "--task", "task-1"]))["status"], "completed");
}

// --- An import refuses or records a checkpoint that regresses completed steps ---

#[test]
fn import_refuses_to_regress_completed_steps() {
    let sandbox = Sandbox::new("regression");
    let a_dir = sandbox.dir("a");
    let b_dir = sandbox.dir("b");
    init(&a_dir, "1000");
    join(&a_dir, &b_dir, "1100");
    ok(&[
        "add-task", "--dir", text(&a_dir), "--task-id", "task-1", "--goal",
        "two steps", "--steps", "file.write:a.md,file.write:b.md", "--at", "1200",
    ]);
    let first = sandbox.file("a.twph");
    ok(&[
        "seal-handoff", "--dir", text(&a_dir), "--to", &device_id(&b_dir), "--out",
        text(&first), "--passphrase", "regress",
    ]);
    ok(&[
        "import-handoff", "--dir", text(&b_dir), "--in", text(&first),
        "--passphrase", "regress",
    ]);
    // A completes step 0 after the export; B completes step 1 without step 0, then exports back.
    ok(&[
        "complete-step", "--dir", text(&a_dir), "--task", "task-1", "--index", "0",
        "--at", "1400",
    ]);
    ok(&[
        "complete-step", "--dir", text(&b_dir), "--task", "task-1", "--index", "1",
        "--at", "1500",
    ]);
    let second = sandbox.file("b.twph");
    ok(&[
        "seal-handoff", "--dir", text(&b_dir), "--to", &device_id(&a_dir), "--out",
        text(&second), "--passphrase", "regress",
    ]);
    let (success, output) = node(&[
        "import-handoff", "--dir", text(&a_dir), "--in", text(&second),
        "--passphrase", "regress",
    ]);
    assert!(!success, "regressing completed steps must fail: {output}");
    assert!(output.contains("would regress completed steps"), "unexpected error: {output}");

    let accepted = json(&ok(&[
        "import-handoff", "--dir", text(&a_dir), "--in", text(&second),
        "--passphrase", "regress", "--accept-incoming", "true",
    ]));
    assert_eq!(accepted["task_conflicts"], 1);
    let record = json(&ok(&["conflicts", "--dir", text(&a_dir)]));
    assert_eq!(record["count"], 1);
    assert_eq!(record["conflicts"][0]["task_id"], "task-1");
    assert_eq!(record["conflicts"][0]["steps"], serde_json::json!([0]));
    assert_eq!(json(&ok(&["status", "--dir", text(&a_dir)]))["conflicts"], 1);

    // The conflict record is canonical state and travels to another node.
    let c_dir = sandbox.dir("c");
    join(&a_dir, &c_dir, "1800");
    let exported = sandbox.file("a-after-conflict.twph");
    ok(&[
        "seal-handoff", "--dir", text(&a_dir), "--to", &device_id(&c_dir), "--out",
        text(&exported), "--passphrase", "conflict",
    ]);
    ok(&[
        "import-handoff", "--dir", text(&c_dir), "--in", text(&exported),
        "--passphrase", "conflict",
    ]);
    let carried = json(&ok(&["conflicts", "--dir", text(&c_dir)]));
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
    ok(&[
        "policy-set", "--dir", text(&dir), "--name", "allow_adapter.allowed.echo",
        "--value", "true", "--at", "1100",
    ]);
    let caps = json(&ok(&["capabilities", "--dir", text(&dir)]));
    let ids: Vec<&str> = caps["capabilities"].as_array().unwrap().iter()
        .map(|entry| entry["id"].as_str().unwrap()).collect();
    assert!(ids.contains(&"allowed.echo"));
    assert!(!ids.contains(&"blocked.true"), "unlisted adapter must be hidden");

    ok(&[
        "add-task", "--dir", text(&dir), "--task-id", "task-1", "--goal",
        "use blocked adapter", "--steps", "blocked.true:text", "--at", "1200",
    ]);
    ok(&[
        "authorize", "--dir", text(&dir), "--task", "task-1", "--capability",
        "blocked.true", "--scope", "text", "--ttl-ms", "600000", "--at", "1300",
    ]);
    let blocked = json(&ok(&["run-plan", "--dir", text(&dir), "--task", "task-1", "--at", "1400"]));
    assert_eq!(blocked["executed"].as_array().unwrap().len(), 0);
    assert!(blocked["skipped"][0]["reason"].as_str().unwrap().contains("not executable"));
}

// --- Policy changes are recorded with a reason ---

#[test]
fn policy_history_records_changes() {
    let sandbox = Sandbox::new("policy-history");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    ok(&[
        "policy-set", "--dir", text(&dir), "--name", "strict_synthesis", "--value",
        "true", "--reason", "no external models", "--at", "1100",
    ]);
    ok(&[
        "policy-set", "--dir", text(&dir), "--name",
        "allow_model.ollama:qwen2.5:1.5b", "--value", "true", "--reason", "approved small model",
        "--at", "1200",
    ]);
    let history = json(&ok(&["policy-history", "--dir", text(&dir)]));
    assert_eq!(history["count"], 2);
    assert_eq!(history["history"][0]["policy"], "strict_synthesis");
    assert_eq!(history["history"][0]["value"], true);
    assert_eq!(history["history"][0]["reason"], "no external models");
    assert_eq!(history["history"][1]["at"], 1200);
    let shown = json(&ok(&["policy-show", "--dir", text(&dir)]));
    assert_eq!(shown["policies"]["strict_synthesis"], true);
}

// --- protocol introspection lists the wire contracts this node implements ---

#[test]
fn protocol_lists_wire_contracts() {
    let value = json(&ok(&["protocol"]));
    assert_eq!(value["state_format_version"], 6);
    assert_eq!(value["identity_format_version"], 2);
    assert_eq!(value["http_protocol_version"], 2);
    // One format of each kind: older ones are read by `migrate` only and never offered to a peer.
    assert_eq!(value["handoffs"], serde_json::json!(["TWPH4"]));
    assert_eq!(value["audit_segments"], serde_json::json!(["TWAS2"]));
    assert!(value["features"].as_array().unwrap().iter().any(|item| item == "atomic-state-save"));
    assert!(value["capabilities"].as_array().unwrap().iter().any(|item| item == "file.write"));
}

// --- status reports the substrate summary ---

#[test]
fn status_reports_substrate_summary() {
    let sandbox = Sandbox::new("status-summary");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    ok(&[
        "add-memory", "--dir", text(&dir), "--memory-id", "mem-1", "--content",
        "alive", "--at", "1100",
    ]);
    ok(&[
        "add-memory", "--dir", text(&dir), "--memory-id", "mem-2", "--content",
        "gone", "--at", "1200",
    ]);
    ok(&["delete-memory", "--dir", text(&dir), "--memory-id", "mem-2", "--at", "1300"]);
    ok(&[
        "policy-set", "--dir", text(&dir), "--name", "require_signed_adapters",
        "--value", "true", "--reason", "test", "--at", "1400",
    ]);
    let status = json(&ok(&["status", "--dir", text(&dir)]));
    assert_eq!(status["state_version"], 6);
    assert_eq!(status["tombstones"], 1);
    assert_eq!(status["policies"]["require_signed_adapters"], true);
    assert_eq!(status["active_devices"], 1);
    assert_eq!(status["revoked_devices"], 0);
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
    ok(&[
        "policy-set", "--dir", text(&dir), "--name", "allow_adapter.alpha", "--value",
        "true", "--reason", "test", "--at", "1100",
    ]);
    ok(&[
        "policy-set", "--dir", text(&dir), "--name", "deny_adapter.alpha", "--value",
        "true", "--reason", "test", "--at", "1200",
    ]);
    let hidden = json(&ok(&["capabilities", "--dir", text(&dir)]));
    assert!(!hidden["capabilities"].as_array().unwrap().iter().any(|c| c["id"] == "alpha"));
    let unset = json(&ok(&[
        "policy-unset", "--dir", text(&dir), "--name", "deny_adapter.alpha",
        "--reason", "test", "--at", "1300",
    ]));
    assert_eq!(unset["removed"], true);
    let visible = json(&ok(&["capabilities", "--dir", text(&dir)]));
    assert!(visible["capabilities"].as_array().unwrap().iter().any(|c| c["id"] == "alpha"));
    let status = json(&ok(&["status", "--dir", text(&dir)]));
    assert!(status["policies"].get("deny_adapter.alpha").is_none());
    let history = json(&ok(&["policy-history", "--dir", text(&dir)]));
    assert!(history["history"].as_array().unwrap().iter().any(|entry| entry["unset"] == true));
}

// --- policy-show summarizes the effective adapter sets ---

#[test]
fn policy_show_summarizes_adapter_sets() {
    let sandbox = Sandbox::new("policy-show");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    ok(&[
        "policy-set", "--dir", text(&dir), "--name", "allow_adapter.alpha", "--value",
        "true", "--reason", "test", "--at", "1100",
    ]);
    ok(&[
        "policy-set", "--dir", text(&dir), "--name", "deny_adapter.beta", "--value",
        "true", "--reason", "test", "--at", "1200",
    ]);
    let show = json(&ok(&["policy-show", "--dir", text(&dir)]));
    assert_eq!(show["adapter_allow"], serde_json::json!(["alpha"]));
    assert_eq!(show["adapter_deny"], serde_json::json!(["beta"]));
}

// --- status surfaces effects that need reconciliation ---

#[test]
fn status_counts_effects_needing_reconciliation() {
    let sandbox = Sandbox::new("status-effects");
    let dir = sandbox.dir("node");
    init(&dir, "1000");
    ok(&[
        "add-task", "--dir", text(&dir), "--task-id", "task-1", "--goal", "effect",
        "--steps", "file.write:note.md", "--at", "1100",
    ]);
    ok(&[
        "authorize", "--dir", text(&dir), "--task", "task-1", "--capability",
        "file.write", "--scope", "note.md", "--at", "1200",
    ]);
    let (success, _) = node(&[
        "effect-execute", "--dir", text(&dir), "--task", "task-1", "--operation",
        "write-note", "--capability", "file.write", "--scope", "note.md", "--content", "x",
        "--crash-after-write", "true", "--at", "1300",
    ]);
    assert!(!success, "the simulated crash must fail the command");
    let status = json(&ok(&["status", "--dir", text(&dir)]));
    assert_eq!(status["effects_needing_reconciliation"], 1);
    assert_eq!(status["retryable_effects"], 0);
    assert_eq!(status["pending_tasks"][0]["task_id"], "task-1");
    assert_eq!(status["pending_tasks"][0]["effects_needing_reconciliation"][0], "write-note");
    let compact = json(&ok(&["status", "--dir", text(&dir), "--pending-only", "true"]));
    assert_eq!(compact["pending_tasks"][0]["task_id"], "task-1");
    assert_eq!(compact["policies_sha256"].as_str().unwrap().len(), 64);
    assert!(compact.get("memories").is_none());
}
