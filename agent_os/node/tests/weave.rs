// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! `weave-*` commands through the real binary and a file-backed node directory.
//!
//! CI runs the tests on the public Hyphaweave vectors copied into
//! `agent_os/weave_import/tests/fixtures`. The J1 acceptance (Koinoweave samples, not in this
//! repository: ruling F3 乙) is `#[ignore]`d and runs locally with `--ignored`.

mod weave_support;

use weave_support::*;

#[test]
fn held_then_trusted_then_promoted() {
    let sandbox = Sandbox::new("promote");
    let dir = sandbox.path("node");
    init(&dir);
    let baseline = list(&dir)["audit_length"].as_u64().unwrap();
    let input = vectors().join("container/l0-minimal/container");

    let held = import(&dir, &input, "3000");
    assert_eq!(held.code, 3, "{} {}", held.json, held.stderr);
    assert_eq!(held.json["decision"], "held-for-trust");
    assert_eq!(held.json["verdict"], "unverifiable");
    assert_eq!(held.json["accepted"], false);
    assert_eq!(held.json["record_errors"]["E_KEY_UNTRUSTED"], 1);
    assert_eq!(held.json["record_notices"]["N_SELF_ATTESTED_ROOT_KEY"], 1);
    assert!(held.json["stored_at"]
        .as_str()
        .unwrap()
        .starts_with("pending/"));

    let trusted = trust(&dir, &human_1());
    assert_eq!(trusted.code, 0, "{}", trusted.stderr);
    assert_eq!(
        trusted.json["trusted"],
        "ed25519:333f90d1d9dfb653b78df977b9b13ff2"
    );
    assert_eq!(
        std::fs::read(dir.join(trusted.json["stored_as"].as_str().unwrap())).unwrap(),
        std::fs::read(human_1()).unwrap()
    );
    let again = trust(&dir, &human_1());
    assert_eq!(again.json["already_present"], true);

    let promoted = node(&[
        "weave-verify",
        "--dir",
        s(&dir),
        "--promote",
        "true",
        "--accept-retired-format",
        "true",
        "--at",
        "4000",
    ]);
    assert_eq!(promoted.code, 0, "{}", promoted.stderr);
    assert_eq!(promoted.json["containers"][0]["promoted"], true);
    assert_eq!(
        promoted.json["containers"][0]["current_trust"]["verdict"],
        "valid"
    );

    let listing = list(&dir);
    assert_eq!(listing["containers"][0]["state"], "accepted");
    audit_consistent(&listing, baseline);
    assert_eq!(listing["audit_length"].as_u64().unwrap(), baseline + 3);

    let reverified = node(&["weave-verify", "--dir", s(&dir)]);
    assert_eq!(reverified.code, 0);
    assert_eq!(reverified.json["reproduced"], true);
}

#[test]
fn accepted_rejected_and_refused_inputs() {
    let sandbox = Sandbox::new("decisions");
    let dir = sandbox.path("node");
    init(&dir);
    assert_eq!(trust(&dir, &human_1()).code, 0);
    let baseline = list(&dir)["audit_length"].as_u64().unwrap() - 1;

    // Directory form, every file byte-identical.
    let l0 = vectors().join("container/l0-minimal/container");
    let accepted = import(&dir, &l0, "3100");
    assert_eq!(accepted.code, 0, "{}", accepted.stderr);
    let stored_at = accepted.json["stored_at"].as_str().unwrap().to_string();
    assert_eq!(
        tree(&dir.join("weave").join(&stored_at).join("original")),
        tree(&l0)
    );
    assert_eq!(
        stored_report(&dir, &stored_at),
        direct_report(&l0, &[&human_1()], None)
    );
    let meta: serde_json::Value = serde_json::from_slice(
        &std::fs::read(
            dir.join("weave")
                .join(&stored_at)
                .join("traceweave/meta.json"),
        )
        .unwrap(),
    )
    .unwrap();
    for file in meta["original"]["files"].as_array().unwrap() {
        let bytes = std::fs::read(
            dir.join("weave")
                .join(&stored_at)
                .join(file["path"].as_str().unwrap()),
        )
        .unwrap();
        assert_eq!(file["sha256"].as_str().unwrap(), sha256_hex(&bytes));
    }

    // Zip form of the same container: a duplicate here (same manifest digest) ...
    let zip = vectors().join("container/zip-valid/container.zip");
    let duplicate = import(&dir, &zip, "3150");
    assert_eq!(duplicate.code, 0, "{}", duplicate.json);
    assert_eq!(duplicate.json["decision"], "duplicate");
    assert_eq!(duplicate.json["verdict"], "valid");
    // ... and accepted and stored whole in a node that does not hold it yet.
    let zip_node = sandbox.path("zip-node");
    init(&zip_node);
    assert_eq!(trust(&zip_node, &human_1()).code, 0);
    let accepted = import(&zip_node, &zip, "3160");
    assert_eq!(accepted.code, 0, "{} {}", accepted.json, accepted.stderr);
    assert_eq!(accepted.json["accepted"], true);
    let zip_at = accepted.json["stored_at"].as_str().unwrap();
    assert_eq!(
        std::fs::read(zip_node.join("weave").join(zip_at).join("original.zip")).unwrap(),
        std::fs::read(&zip).unwrap()
    );
    assert_eq!(
        stored_report(&zip_node, zip_at),
        direct_report(&zip, &[&human_1()], None)
    );

    // One flipped byte in a record: rejected, no original kept, exit 1.
    let tampered = sandbox.path("tampered");
    copy_tree(&l0, &tampered);
    let record = std::fs::read_dir(tampered.join("records"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let mut bytes = std::fs::read(&record).unwrap();
    let position = bytes.windows(9).position(|w| w == b"\"ed25519:").unwrap() + 12;
    bytes[position] = if bytes[position] == b'a' { b'b' } else { b'a' };
    std::fs::write(&record, bytes).unwrap();
    let rejected = import(&dir, &tampered, "3200");
    assert_eq!(rejected.code, 1, "{}", rejected.json);
    assert_eq!(rejected.json["decision"], "rejected");
    assert_eq!(rejected.json["accepted"], false);
    let rejected_at = rejected.json["stored_at"].as_str().unwrap();
    assert!(rejected_at.starts_with("rejected/"));
    assert!(!dir
        .join("weave")
        .join(rejected_at)
        .join("original")
        .exists());

    // Usage errors store nothing: a symbolic link inside the container.
    let weave_before = tree(&dir.join("weave"));
    let state_before = std::fs::read(dir.join("state.bin")).unwrap();
    let linked = sandbox.path("linked");
    copy_tree(&l0, &linked);
    #[cfg(unix)]
    std::os::unix::fs::symlink("../manifest.json", linked.join("records/zz.json")).unwrap();
    let refused = import(&dir, &linked, "3300");
    assert_eq!(refused.code, 2);
    assert!(
        refused.stderr.contains("symbolic link"),
        "{}",
        refused.stderr
    );
    assert_eq!(tree(&dir.join("weave")), weave_before);
    assert_eq!(std::fs::read(dir.join("state.bin")).unwrap(), state_before);

    let listing = list(&dir);
    audit_consistent(&listing, baseline);
    assert_eq!(listing["rejected"].as_array().unwrap().len(), 1);
    assert_eq!(listing["containers"].as_array().unwrap().len(), 1);
    let reverified = node(&["weave-verify", "--dir", s(&dir)]);
    assert_eq!(reverified.json["reproduced"], true, "{}", reverified.json);
}

#[test]
fn chain_rules_on_the_previous_vector_pair() {
    let sandbox = Sandbox::new("chain");
    let dir = sandbox.path("node");
    init(&dir);
    assert_eq!(trust(&dir, &human_1()).code, 0);
    let base = vectors().join("container/previous-device-key-target-context");

    let early = import(&dir, &base.join("container"), "3000");
    assert_eq!(early.code, 1);
    assert_eq!(early.json["reason"], "predecessor-not-in-store");

    let first = import(&dir, &base.join("previous-container"), "3100");
    assert_eq!(first.code, 0, "{}", first.json);
    let second = import(&dir, &base.join("container"), "3200");
    assert_eq!(second.code, 0, "{}", second.json);
    assert_eq!(
        second.json["chain"]["status"],
        "linked-to-stored-predecessor"
    );
    assert!(second.json["limitations"]
        .as_array()
        .unwrap()
        .contains(&serde_json::Value::from("L_PREVIOUS_CONTENT_UNVERIFIED")));
    let stored_at = second.json["stored_at"].as_str().unwrap();
    assert_eq!(
        stored_report(&dir, stored_at),
        direct_report(
            &base.join("container"),
            &[&human_1()],
            Some(&base.join("previous-container"))
        )
    );
    let again = import(&dir, &base.join("container"), "3300");
    assert_eq!(again.code, 0);
    assert_eq!(again.json["decision"], "duplicate");
    assert!(again.json["audit_seq"].is_null());
}

/// K1 (decision 2026-11-15 #12), order A: trust first, then import. The copy with an unknown
/// signing key is rejected (not held), and the genuine container and its successor go in.
#[test]
fn unknown_key_copy_is_rejected_and_never_blocks_the_genuine_trust_first() {
    let sandbox = Sandbox::new("k1-trust-first");
    let dir = sandbox.path("node");
    init(&dir);
    assert_eq!(trust(&dir, &human_1()).code, 0);
    let baseline = list(&dir)["audit_length"].as_u64().unwrap() - 1;
    let base = vectors().join("container/previous-device-key-target-context");
    let copy = sandbox.path("copy");
    copy_with_unknown_signing_key(&base.join("previous-container"), &copy);

    let bad = import(&dir, &copy, "3000");
    assert_eq!(bad.code, 1, "{} {}", bad.json, bad.stderr);
    assert_eq!(bad.json["decision"], "rejected");
    assert_eq!(bad.json["reason"], "unverifiable-not-only-untrusted-key");
    assert_eq!(bad.json["verdict"], "unverifiable");
    let rejected_at = bad.json["stored_at"].as_str().unwrap();
    assert!(rejected_at.starts_with("rejected/"));
    assert!(!dir.join("weave/pending").exists());
    // K4 ①: the audit payload binds the verdict, the error codes and the report bytes.
    let bundle = dir.join("weave").join(rejected_at);
    let payload = audit_payload(&bundle.join("traceweave/meta.json"), "weave-import:");
    assert_eq!(payload["verdict"], "unverifiable");
    assert!(payload["error_codes"]
        .as_array()
        .unwrap()
        .contains(&serde_json::Value::from("E_KEY_UNKNOWN")));
    assert_eq!(
        payload["report_sha256"].as_str().unwrap(),
        sha256_hex(&stored_report(&dir, rejected_at))
    );

    let genuine = import(&dir, &base.join("previous-container"), "3100");
    assert_eq!(genuine.code, 0, "{} {}", genuine.json, genuine.stderr);
    assert_eq!(genuine.json["decision"], "accepted");
    assert!(genuine.json["superseded_pending"].is_null());
    let successor = import(&dir, &base.join("container"), "3200");
    assert_eq!(successor.code, 0, "{} {}", successor.json, successor.stderr);
    assert_eq!(
        successor.json["chain"]["status"],
        "linked-to-stored-predecessor"
    );

    let listing = list(&dir);
    assert_eq!(listing["containers"].as_array().unwrap().len(), 2);
    assert_eq!(listing["rejected"].as_array().unwrap().len(), 1);
    audit_consistent(&listing, baseline);
}

/// K1, order B: import first (no trust root yet), then trust. The copy is rejected; the genuine
/// container lacks only trust (its root declaration is in the container, `E_KEY_UNTRUSTED` only)
/// and is held; after `weave-trust`, importing the genuine container again accepts it and marks
/// the held copy superseded, so it no longer blocks anything. (The vector pair used in order A
/// cannot be held: without the owner in the keyset its record reports `E_KEY_UNKNOWN`. The
/// J1 samples, with a successor, run both orders in `weave_j1.rs`.)
#[test]
fn unknown_key_copy_is_rejected_and_never_blocks_the_genuine_import_first() {
    let sandbox = Sandbox::new("k1-import-first");
    let dir = sandbox.path("node");
    init(&dir);
    let baseline = list(&dir)["audit_length"].as_u64().unwrap();
    let genuine_input = vectors().join("container/l0-minimal/container");
    let copy = sandbox.path("copy");
    copy_with_unknown_signing_key(&genuine_input, &copy);

    let bad = import(&dir, &copy, "3000");
    assert_eq!(bad.code, 1, "{} {}", bad.json, bad.stderr);
    assert_eq!(bad.json["reason"], "unverifiable-not-only-untrusted-key");
    assert!(!dir.join("weave/pending").exists());

    let held = import(&dir, &genuine_input, "3100");
    assert_eq!(held.code, 3, "{} {}", held.json, held.stderr);
    assert_eq!(held.json["decision"], "held-for-trust");
    let held_at = held.json["stored_at"].as_str().unwrap().to_string();
    assert!(held_at.starts_with("pending/"));

    assert_eq!(trust(&dir, &human_1()).code, 0);
    let genuine = import(&dir, &genuine_input, "3200");
    assert_eq!(genuine.code, 0, "{} {}", genuine.json, genuine.stderr);
    assert_eq!(genuine.json["decision"], "accepted");
    let stored_at = genuine.json["stored_at"].as_str().unwrap().to_string();
    let superseded = genuine.json["superseded_pending"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        superseded,
        format!("superseded/{}", genuine.json["audit_seq"])
    );
    assert!(!dir.join("weave").join(&held_at).exists());
    let marker: serde_json::Value = serde_json::from_slice(
        &std::fs::read(
            dir.join("weave")
                .join(&superseded)
                .join("traceweave/superseded.json"),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(marker["superseded_by"], stored_at.as_str());
    assert_eq!(marker["held_at"], held_at.as_str());
    let payload = audit_payload(
        &dir.join("weave")
            .join(&stored_at)
            .join("traceweave/meta.json"),
        "weave-import:",
    );
    assert_eq!(payload["superseded_pending"]["to"], superseded.as_str());
    assert_eq!(
        stored_report(&dir, &stored_at),
        direct_report(&genuine_input, &[&human_1()], None)
    );

    let listing = list(&dir);
    assert_eq!(listing["containers"].as_array().unwrap().len(), 1);
    assert_eq!(listing["superseded"].as_array().unwrap().len(), 1);
    audit_consistent(&listing, baseline);
    let reverified = node(&["weave-verify", "--dir", s(&dir)]);
    assert_eq!(reverified.code, 0, "{}", reverified.json);
    assert_eq!(reverified.json["reproduced"], true);
}

/// K2: a `readable/` directory is staged empty (content neither read nor kept, F8), so the
/// stored report is H1's report on what was received, `N_READABLE_PRESENT` included.
#[test]
fn readable_directory_is_kept_empty_and_reported() {
    let sandbox = Sandbox::new("readable-dir");
    let dir = sandbox.path("node");
    init(&dir);
    assert_eq!(trust(&dir, &human_1()).code, 0);
    let received = sandbox.path("received");
    copy_tree(&vectors().join("container/l0-minimal/container"), &received);
    std::fs::create_dir_all(received.join("readable/sub")).unwrap();
    std::fs::write(received.join("readable/index.html"), b"<p>not evidence</p>").unwrap();
    std::fs::write(received.join("readable/sub/x.txt"), b"x").unwrap();

    let run = import(&dir, &received, "3000");
    assert_eq!(run.code, 0, "{} {}", run.json, run.stderr);
    assert_eq!(run.json["readable_present_not_stored"], true);
    assert!(run.json["container_notices"]
        .as_array()
        .unwrap()
        .contains(&serde_json::Value::from("N_READABLE_PRESENT")));
    let stored_at = run.json["stored_at"].as_str().unwrap();
    assert_eq!(
        stored_report(&dir, stored_at),
        direct_report(&received, &[&human_1()], None)
    );
    let readable = dir.join("weave").join(stored_at).join("original/readable");
    assert!(readable.is_dir());
    assert_eq!(std::fs::read_dir(&readable).unwrap().count(), 0);
    let reverified = node(&["weave-verify", "--dir", s(&dir)]);
    assert_eq!(reverified.json["reproduced"], true, "{}", reverified.json);
}

/// K2: a root `readable` that is a regular file is an ordinary entry: H1 reports
/// `E_CONTAINER_ENTRY` and the container is rejected, with H1's report on what was received.
#[test]
fn readable_regular_file_is_rejected() {
    let sandbox = Sandbox::new("readable-file");
    let dir = sandbox.path("node");
    init(&dir);
    assert_eq!(trust(&dir, &human_1()).code, 0);
    let received = sandbox.path("received");
    copy_tree(&vectors().join("container/l0-minimal/container"), &received);
    std::fs::write(received.join("readable"), b"a file, not a directory").unwrap();

    let run = import(&dir, &received, "3000");
    assert_eq!(run.code, 1, "{} {}", run.json, run.stderr);
    assert_eq!(run.json["decision"], "rejected");
    assert_eq!(run.json["verdict"], "invalid");
    assert!(run.json["container_errors"]
        .as_array()
        .unwrap()
        .contains(&serde_json::Value::from("E_CONTAINER_ENTRY")));
    let stored_at = run.json["stored_at"].as_str().unwrap();
    assert_eq!(
        stored_report(&dir, stored_at),
        direct_report(&received, &[&human_1()], None)
    );
    assert_eq!(list(&dir)["containers"].as_array().unwrap().len(), 0);
}

/// K2: a root `readable` that is a dangling symbolic link (or a FIFO) is not skipped: like any
/// symbolic link or special file in a container it is a usage error, nothing is stored, and the
/// FIFO is never opened.
#[cfg(unix)]
#[test]
fn readable_symlink_or_fifo_is_refused() {
    let sandbox = Sandbox::new("readable-link");
    let dir = sandbox.path("node");
    init(&dir);
    assert_eq!(trust(&dir, &human_1()).code, 0);
    let weave_before = tree(&dir.join("weave"));
    let linked = sandbox.path("linked");
    copy_tree(&vectors().join("container/l0-minimal/container"), &linked);
    std::os::unix::fs::symlink("does-not-exist", linked.join("readable")).unwrap();
    let run = import(&dir, &linked, "3000");
    assert_eq!(run.code, 2, "{} {}", run.json, run.stderr);
    assert!(run.stderr.contains("symbolic link"), "{}", run.stderr);

    let piped = sandbox.path("piped");
    copy_tree(&vectors().join("container/l0-minimal/container"), &piped);
    let made = std::process::Command::new("mkfifo")
        .arg(piped.join("readable"))
        .status()
        .unwrap();
    assert!(made.success());
    let run = import(&dir, &piped, "3100");
    assert_eq!(run.code, 2, "{} {}", run.json, run.stderr);
    assert!(run.stderr.contains("FIFO"), "{}", run.stderr);

    assert_eq!(tree(&dir.join("weave")), weave_before);
}

/// K4 ②: `weave-verify` re-verifies the stored bytes; one changed stored byte is reported as not
/// reproduced (exit 1), never papered over.
#[test]
fn weave_verify_reports_a_changed_stored_byte() {
    let sandbox = Sandbox::new("reverify-changed");
    let dir = sandbox.path("node");
    init(&dir);
    assert_eq!(trust(&dir, &human_1()).code, 0);
    let run = import(
        &dir,
        &vectors().join("container/l0-minimal/container"),
        "3000",
    );
    assert_eq!(run.code, 0, "{} {}", run.json, run.stderr);
    let clean = node(&["weave-verify", "--dir", s(&dir)]);
    assert_eq!(clean.code, 0, "{}", clean.json);
    assert_eq!(clean.json["reproduced"], true);

    let records = dir
        .join("weave")
        .join(run.json["stored_at"].as_str().unwrap())
        .join("original/records");
    let record = std::fs::read_dir(&records)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let mut bytes = std::fs::read(&record).unwrap();
    let position = bytes.windows(9).position(|w| w == b"\"ed25519:").unwrap() + 12;
    bytes[position] = if bytes[position] == b'a' { b'b' } else { b'a' };
    std::fs::write(&record, bytes).unwrap();

    let changed = node(&["weave-verify", "--dir", s(&dir)]);
    assert_eq!(changed.code, 1, "{}", changed.json);
    assert_eq!(changed.json["reproduced"], false);
    assert_eq!(
        changed.json["containers"][0]["checks"][0]["identical_to_stored"],
        false
    );
    assert_eq!(
        changed.json["containers"][0]["checks"][0]["verdict"],
        "invalid"
    );
}

/// K3: while the import reads the container, other threads keep swapping files between a
/// regular file and a FIFO (the swap can land between the `lstat` and the `open`). No round may
/// block: each import must finish within the timeout, as accepted or as a usage error.
/// `TRACEWEAVE_FIFO_RACE_ROUNDS` raises the round count (counter-verification).
#[cfg(unix)]
#[test]
fn fifo_swapped_in_during_the_read_never_blocks() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    let rounds: usize = std::env::var("TRACEWEAVE_FIFO_RACE_ROUNDS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(48)
        .max(40);
    let timeout = Duration::from_secs(20);
    let sandbox = Sandbox::new("fifo-race");
    let dir = sandbox.path("node");
    init(&dir);
    assert_eq!(trust(&dir, &human_1()).code, 0);
    let input = sandbox.path("input");
    copy_tree(&vectors().join("container/l0-minimal/container"), &input);
    let mut targets = vec![
        input.join("manifest.json"),
        input.join("signatures/manifest.sig.json"),
    ];
    for entry in std::fs::read_dir(input.join("records")).unwrap() {
        targets.push(entry.unwrap().path());
    }

    let mut outcomes: std::collections::BTreeMap<String, u64> = Default::default();
    let mut hung = 0u64;
    for round in 0..rounds {
        let stop = Arc::new(AtomicBool::new(false));
        let mut racers = Vec::new();
        for (index, target) in targets.iter().enumerate() {
            // `regular` and `pipe` are permanent names for the two inodes; each swap links one
            // of them to a scratch name and renames that over the target, so the target flips
            // atomically between the regular file and the FIFO and is never missing.
            let regular = sandbox.path(&format!("regular-{index}"));
            let pipe = sandbox.path(&format!("pipe-{index}"));
            let scratch = sandbox.path(&format!("scratch-{index}"));
            if !regular.exists() {
                std::fs::hard_link(target, &regular).unwrap();
                let made = std::process::Command::new("mkfifo")
                    .arg(&pipe)
                    .status()
                    .unwrap();
                assert!(made.success());
            }
            let target = target.clone();
            let stop = Arc::clone(&stop);
            racers.push(std::thread::spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    for source in [&pipe, &regular] {
                        let _ = std::fs::remove_file(&scratch);
                        if std::fs::hard_link(source, &scratch).is_ok() {
                            let _ = std::fs::rename(&scratch, &target);
                        }
                    }
                }
            }));
        }
        let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
            .args([
                "weave-import",
                "--accept-retired-format",
                "true",
                "--dir",
                s(&dir),
                "--in",
                s(&input),
                "--at",
                &format!("{}", 5000 + round),
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + timeout;
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break Some(status);
            }
            if Instant::now() > deadline {
                // Our own child, by PID.
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        stop.store(true, Ordering::Relaxed);
        for racer in racers {
            racer.join().unwrap();
        }
        match status {
            Some(status) => {
                *outcomes
                    .entry(format!("exit {}", status.code().unwrap_or(-1)))
                    .or_default() += 1;
            }
            None => hung += 1,
        }
    }
    println!("fifo race: {rounds} rounds, hung {hung}, outcomes {outcomes:?}");
    assert_eq!(hung, 0, "{hung} of {rounds} imports blocked ({outcomes:?})");
    // Every round ended as accepted / duplicate (0), or as a usage error (2: a FIFO seen by
    // `lstat`, or swapped in after it and caught by `fstat`). The swaps are atomic, so the
    // directory listing always holds every file; 1 is allowed only as a safety margin.
    for key in outcomes.keys() {
        assert!(
            key == "exit 0" || key == "exit 1" || key == "exit 2",
            "{outcomes:?}"
        );
    }
}

/// Re-check 2026-11-15, low-2: a container rejected under K1 ① with `E_KEY_UNKNOWN` (here the
/// genuine one, whose root declaration only the keyset supplies) says how to get it in: trust
/// first, then import again. Rejection is not sticky, so that works.
#[test]
fn unknown_key_rejection_hints_at_trust_then_import_again() {
    let hint = "if this is because the trust root has not been imported yet, run weave-trust first and then import again";
    let sandbox = Sandbox::new("k1-hint");
    let dir = sandbox.path("node");
    init(&dir);
    let input = vectors().join("container/previous-device-key-target-context/previous-container");

    let first = import(&dir, &input, "3000");
    assert_eq!(first.code, 1, "{} {}", first.json, first.stderr);
    assert_eq!(first.json["reason"], "unverifiable-not-only-untrusted-key");
    assert!(
        first.json["container_errors"]
            .to_string()
            .contains("E_KEY_UNKNOWN")
            || first.json["record_errors"]
                .to_string()
                .contains("E_KEY_UNKNOWN")
    );
    assert_eq!(first.json["hint"], hint);

    assert_eq!(trust(&dir, &human_1()).code, 0);
    let again = import(&dir, &input, "3100");
    assert_eq!(again.code, 0, "{} {}", again.json, again.stderr);
    assert_eq!(again.json["decision"], "accepted");
    assert!(again.json["hint"].is_null());

    // Other rejections carry no hint: a signature that does not match is invalid.
    let copy = sandbox.path("copy");
    copy_tree(&vectors().join("container/l0-minimal/container"), &copy);
    let signature = copy.join("signatures/manifest.sig.json");
    let mut value: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&signature).unwrap()).unwrap();
    let text = value["signatures"][0]["value"]
        .as_str()
        .unwrap()
        .to_string();
    let flipped = if text.starts_with('A') { "B" } else { "A" }.to_string() + &text[1..];
    value["signatures"][0]["value"] = serde_json::Value::from(flipped);
    std::fs::write(&signature, serde_json::to_vec(&value).unwrap()).unwrap();
    let invalid = import(&dir, &copy, "3200");
    assert_eq!(invalid.code, 1, "{} {}", invalid.json, invalid.stderr);
    assert!(invalid.json["hint"].is_null(), "{}", invalid.json);
}

const FORGED: [&str; 2] = [
    "s20-rotation-between-undeclared-keys-acts-as-human",
    "s20-agent-rotates-to-key-acting-as-human",
];

/// Version 1 is retired: without the option nothing is read and nothing is stored, whoever signed.
#[test]
fn a_new_version_1_container_is_refused_by_default() {
    let sandbox = Sandbox::new("retired");
    let dir = sandbox.path("node");
    init(&dir);
    assert_eq!(trust(&dir, &human_1()).code, 0);
    let before = tree(&dir);
    let honest = vectors().join("container/l0-minimal/container");
    let forged = FORGED.map(|name| forged().join(name).join("container"));
    let missing = sandbox.path("missing");
    for input in [&honest, &forged[0], &forged[1], &missing] {
        let base = ["weave-import", "--dir", s(&dir), "--in", s(input), "--at", "3000"];
        for option in [&[][..], &["--accept-retired-format", "false"], &["--accept-retired", "true"]] {
            let run = node(&[&base[..], option].concat());
            assert_eq!(run.code, 2, "{}", run.json);
            assert!(run.stderr.contains("weave-record/1 is retired"), "{}", run.stderr);
            assert!(run.json.is_null());
        }
    }
    assert_eq!(tree(&dir), before, "a refusal leaves no trace");
    let run = node(&[
        "weave-import", "--dir", s(&dir), "--in", s(&honest), "--accept-retired-format", "yes",
    ]);
    assert!(run.code == 2 && run.stderr.contains("must be true or false"), "{}", run.stderr);
}

/// Promotion takes a held container, so it asks the same question. Looking at it does not.
#[test]
fn a_held_version_1_container_is_not_promoted_by_default() {
    let sandbox = Sandbox::new("retired-promote");
    let dir = sandbox.path("node");
    init(&dir);
    let input = vectors().join("container/self-attested-root-untrusted/container");
    assert_eq!(import(&dir, &input, "3000").code, 3);
    assert_eq!(trust(&dir, &human_1()).code, 0);
    let before = tree(&dir);
    let run = node(&["weave-verify", "--dir", s(&dir), "--promote", "true", "--at", "4000"]);
    assert!(run.code == 2 && run.stderr.contains("is retired"), "{}", run.stderr);
    assert_eq!(tree(&dir), before);
    let run = node(&["weave-verify", "--dir", s(&dir), "--at", "4000"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.json["containers"][0]["state"], "pending-trust");
}

/// The verifier says `valid` to a forgery. With the option it is taken, so every place that shows the
/// verdict says what it is worth, and the original stays readable without the option.
#[test]
fn a_forged_container_is_never_shown_as_valid_without_the_warning() {
    for name in FORGED {
        let sandbox = Sandbox::new("forged");
        let dir = sandbox.path("node");
        init(&dir);
        // The node trusts one person, who signed nothing in these containers.
        assert_eq!(trust(&dir, &human_1()).code, 0);
        let input = forged().join(name).join("container");
        let run = import(&dir, &input, "3000");
        assert_eq!((run.code, &run.json["verdict"]), (0, &"valid".into()), "{}", run.json);
        let warned = |value: &serde_json::Value| {
            let warning = value["format_warning"].as_str().unwrap();
            assert!(warning.contains("S-20") && warning.contains("Do not rely on `valid`"), "{warning}");
        };
        warned(&run.json);
        assert_eq!(run.json["format_status"], "retired");
        let verified = node(&["weave-verify", "--dir", s(&dir), "--at", "4000"]);
        assert_eq!(verified.code, 0, "{}", verified.stderr);
        for shown in [list(&dir), verified.json] {
            warned(&shown);
            let containers = shown["containers"].as_array().unwrap();
            assert_eq!(containers.len(), 1);
            assert_eq!(containers[0]["format_status"], "retired", "{shown}");
        }
        let stored = run.json["stored_at"].as_str().unwrap();
        assert_eq!(tree(&dir.join("weave").join(stored).join("original")), tree(&input));
    }
}
