// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Gate 7: `kill -9` at every commit point, and two importers racing for one node directory.
//! Built only with `--features weave-fault-injection`; the default build has no injection
//! points (agent_os/weave_import/scripts/check_features.sh).

#![cfg(feature = "weave-fault-injection")]

mod weave_support;

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use weave_support::*;

const POINTS: [&str; 7] = [
    "journal",
    "staged",
    "meta",
    "commit-journal",
    "audit",
    "moved",
    "index",
];

fn rounds() -> usize {
    std::env::var("WEAVE_FAULT_ROUNDS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(10)
}

/// Starts `weave-import`, waits until it reaches `point`, and kills it with SIGKILL.
fn kill_at(dir: &Path, input: &Path, point: &str, signal: &Path) {
    let args = [
        "weave-import",
        "--accept-retired-format",
        "true",
        "--dir",
        s(dir),
        "--in",
        s(input),
        "--at",
        "5000",
    ];
    kill_command_at(&args, point, signal);
}

fn kill_command_at(args: &[&str], point: &str, signal: &Path) {
    let _ = std::fs::remove_file(signal);
    let mut child = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
        .args(args)
        .env("TRACEWEAVE_WEAVE_FAULT_AT", point)
        .env("TRACEWEAVE_WEAVE_FAULT_SIGNAL", signal)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let started = Instant::now();
    while !signal.exists() {
        if let Some(status) = child.try_wait().unwrap() {
            panic!("import finished ({status}) before reaching point {point}");
        }
        assert!(
            started.elapsed() < Duration::from_secs(60),
            "point {point} never reached"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    child.kill().unwrap(); // SIGKILL
    let _ = child.wait();
}

#[derive(Default, Debug)]
struct Tally {
    runs: u64,
    taken: u64,
    nothing: u64,
    half_done: u64,
    residues: u64,
    original_without_audit: u64,
    audit_without_original: u64,
    aborted_entries: u64,
}

#[test]
fn kill_at_every_commit_point_leaves_all_or_nothing() {
    let sandbox = Sandbox::new("faults");
    let l0 = vectors().join("container/l0-minimal/container");
    let zip = sandbox.path("l0.zip");
    std::fs::write(&zip, stored_zip(&tree(&l0))).unwrap();
    let signal = sandbox.path("signal");
    let mut tally = Tally::default();
    for (form, input) in [("directory", l0.clone()), ("zip", zip.clone())] {
        for point in POINTS {
            for round in 0..rounds() {
                let dir = sandbox.path(&format!("node-{form}-{point}-{round}"));
                init(&dir);
                assert_eq!(trust(&dir, &human_1()).code, 0);
                let baseline = list(&dir)["audit_length"].as_u64().unwrap();
                kill_at(&dir, &input, point, &signal);
                tally.runs += 1;

                // The next run recovers first.
                let listing = list(&dir);
                let weave = dir.join("weave");
                let leftovers: Vec<String> = std::fs::read_dir(&weave)
                    .unwrap()
                    .map(|entry| entry.unwrap().file_name().to_string_lossy().to_string())
                    .filter(|name| name.ends_with(".partial") || name == ".journal.json")
                    .collect();
                tally.residues += leftovers.len() as u64;
                let refs = listing["audit_refs"].as_array().unwrap();
                tally.original_without_audit +=
                    listing["audit_refs_mismatching"].as_array().unwrap().len() as u64;
                let referenced: std::collections::BTreeSet<u64> = refs
                    .iter()
                    .map(|reference| reference["audit"]["seq"].as_u64().unwrap())
                    .collect();
                let length = listing["audit_length"].as_u64().unwrap();
                tally.audit_without_original += (baseline + 1..=length)
                    .filter(|seq| !referenced.contains(seq))
                    .count() as u64;
                tally.aborted_entries += refs
                    .iter()
                    .filter(|reference| reference["what"] == "aborted")
                    .count() as u64;
                let containers = listing["containers"].as_array().unwrap();
                match (containers.len(), length - baseline) {
                    (1, 1) => {
                        // Fully taken: original byte-identical, report present.
                        let stored_at = containers[0]["path"].as_str().unwrap();
                        let bundle = weave.join(stored_at);
                        if form == "zip" {
                            assert_eq!(
                                std::fs::read(bundle.join("original.zip")).unwrap(),
                                std::fs::read(&zip).unwrap()
                            );
                        } else {
                            assert_eq!(tree(&bundle.join("original")), tree(&l0));
                        }
                        assert!(!stored_report(&dir, stored_at).is_empty());
                        tally.taken += 1;
                    }
                    (0, 0) => tally.nothing += 1,
                    other => {
                        eprintln!("{form} {point} {round}: half done {other:?}: {listing}");
                        tally.half_done += 1;
                    }
                }
                // A later import completes normally.
                let again = import(&dir, &input, "6000");
                assert_eq!(
                    again.code, 0,
                    "{form} {point}: {} {}",
                    again.json, again.stderr
                );
                audit_consistent(&list(&dir), baseline);
                let _ = std::fs::remove_dir_all(&dir);
            }
        }
    }
    println!("{tally:?}");
    assert_eq!(tally.runs, 2 * POINTS.len() as u64 * rounds() as u64);
    assert_eq!(tally.half_done, 0);
    assert_eq!(tally.residues, 0);
    assert_eq!(tally.original_without_audit, 0);
    assert_eq!(tally.audit_without_original, 0);
    assert_eq!(tally.aborted_entries, 0);
    // Killed before the audit entry: nothing; at or after it: taken.
    assert_eq!(tally.taken + tally.nothing, tally.runs);
    assert_eq!(tally.taken, 2 * 3 * rounds() as u64);
}

/// The same for `weave-record/2`: an import that is taken, one that is refused but leaves a
/// recovery as context, and a later judgement. Each is there completely or not at all, and every
/// stored run is reproduced afterwards.
#[test]
fn version_2_kill_at_every_commit_point_leaves_all_or_nothing() {
    let sandbox = Sandbox::new("faults-v2");
    let policy = weave2().join("policy.json");
    let signal = sandbox.path("signal");
    let (mut runs, mut taken) = (0u64, 0u64);
    for case in ["taken", "refused", "judged"] {
        for point in POINTS {
            // No container is staged for a judgement.
            if case == "judged" && point == "staged" {
                continue;
            }
            for round in 0..rounds().min(3) {
                let dir = sandbox.path(&format!("node-{case}-{point}-{round}"));
                init(&dir);
                assert_eq!(
                    import2(&dir, &weave2().join("thief"), &policy, &at2(1)).code,
                    0
                );
                if case == "judged" {
                    let spoiled = weave2().join("recovery-spoiled");
                    assert_eq!(import2(&dir, &spoiled, &policy, &at2(2)).code, 1);
                }
                let before = list2(&dir);
                let baseline = before["audit_length"].as_u64().unwrap();
                let at = at2(3);
                let input = weave2().join(if case == "taken" {
                    "granted"
                } else {
                    "recovery-spoiled"
                });
                let mut args = vec!["--dir", s(&dir), "--policy", s(&policy), "--at", &at];
                if case == "judged" {
                    args.insert(0, "weave2-verify");
                } else {
                    args.insert(0, "weave2-import");
                    args.extend(["--in", s(&input)]);
                }
                kill_command_at(&args, point, &signal);
                runs += 1;

                let after = list2(&dir);
                audit_consistent(&after, before_first(&before));
                let store = dir.join("weave2");
                let names: Vec<String> = std::fs::read_dir(&store)
                    .unwrap()
                    .map(|entry| entry.unwrap().file_name().to_string_lossy().to_string())
                    .collect();
                assert!(!names
                    .iter()
                    .any(|name| name.ends_with(".partial") || name == ".journal.json"));
                let committed = ["audit", "moved", "index"].contains(&point);
                let context = || {
                    let mut count = 0;
                    for name in tree(&store).into_keys() {
                        count += usize::from(name.starts_with("context/"));
                    }
                    count
                };
                if committed {
                    taken += 1;
                    assert_eq!(after["audit_length"].as_u64().unwrap(), baseline + 1);
                    match case {
                        "taken" => {
                            assert_eq!(after["containers"].as_array().unwrap().len(), 2);
                            assert_eq!(context(), 5);
                        }
                        "refused" => {
                            assert_eq!(after["rejected"].as_array().unwrap().len(), 1);
                            assert_eq!(context(), 4);
                        }
                        _ => assert_eq!(
                            after["containers"][0]["last_stored_judgement"]["verdict"],
                            "invalid"
                        ),
                    }
                } else {
                    for member in ["containers", "rejected", "policies", "audit_length"] {
                        assert_eq!(after[member], before[member], "{case} {point} {member}");
                    }
                }
                let again = node(&["weave2-verify", "--dir", s(&dir), "--at", &at2(4)]);
                assert_eq!(
                    again.code, 0,
                    "{case} {point}: {} {}",
                    again.json, again.stderr
                );
                // The same command completes now.
                let code = node(&args).code;
                assert_eq!(code, i32::from(case != "taken"), "{case} {point}");
                audit_consistent(&list2(&dir), before_first(&before));
                let _ = std::fs::remove_dir_all(&dir);
            }
        }
    }
    println!("version 2: {runs} kills, {taken} after the commit point");
    assert_eq!(runs, 20 * rounds().min(3) as u64);
    assert_eq!(taken, 9 * rounds().min(3) as u64);
}

/// The audit entries from before the first import.
fn before_first(listing: &serde_json::Value) -> u64 {
    listing["audit_refs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|reference| reference["audit"]["seq"].as_u64().unwrap())
        .min()
        .unwrap()
        - 1
}

#[test]
fn two_importers_one_wins_the_other_finds_the_node_locked() {
    let sandbox = Sandbox::new("race");
    let l0 = vectors().join("container/l0-minimal/container");
    let groups = rounds().max(6);
    let mut one_winner = 0;
    for group in 0..groups {
        let dir = sandbox.path(&format!("node-{group}"));
        init(&dir);
        assert_eq!(trust(&dir, &human_1()).code, 0);
        let spawn = || {
            Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
                .args([
                    "weave-import",
                    "--accept-retired-format",
                    "true",
                    "--dir",
                    s(&dir),
                    "--in",
                    s(&l0),
                    "--at",
                    "7000",
                ])
                .env("TRACEWEAVE_WEAVE_FAULT_DELAY_AT", "staged")
                .env("TRACEWEAVE_WEAVE_FAULT_DELAY_MS", "1500")
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap()
        };
        let first = spawn();
        let second = spawn();
        let first = first.wait_with_output().unwrap();
        let second = second.wait_with_output().unwrap();
        let outcomes: Vec<(i32, String)> = [first, second]
            .into_iter()
            .map(|output| {
                (
                    output.status.code().unwrap_or(-1),
                    String::from_utf8_lossy(&output.stderr).to_string(),
                )
            })
            .collect();
        let winners = outcomes.iter().filter(|(code, _)| *code == 0).count();
        let locked = outcomes
            .iter()
            .filter(|(code, stderr)| *code == 2 && stderr.contains("another process"))
            .count();
        assert_eq!((winners, locked), (1, 1), "group {group}: {outcomes:?}");
        one_winner += 1;
        assert_eq!(list(&dir)["containers"].as_array().unwrap().len(), 1);
    }
    println!("race groups: {one_winner} with exactly one winner");
}

/// K3 wiring (re-check 2026-11-15, medium-1): the process stops in `open_checked` between the
/// `lstat` and the `open` of `target` (fault point `intake-open`, held only for that path), the
/// test swaps `target` for a FIFO, and the run must end at once with exit 2 and "changed while
/// being read", leaving the node lock free. Without `O_NONBLOCK` the open blocks; an entry that
/// bypasses `open_checked` never reaches the point; either way this turns red.
fn fifo_swapped_in_at_open_ends_with_changed(dir: &Path, args: &[&str], target: &Path) {
    let signal = dir.with_extension("signal");
    let _ = std::fs::remove_file(&signal);
    let mut child = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
        .args(args)
        .env("TRACEWEAVE_WEAVE_FAULT_DELAY_AT", "intake-open")
        .env("TRACEWEAVE_WEAVE_FAULT_DELAY_PATH", s(target))
        .env("TRACEWEAVE_WEAVE_FAULT_DELAY_MS", "3000")
        .env("TRACEWEAVE_WEAVE_FAULT_SIGNAL", &signal)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let started = Instant::now();
    while !signal.exists() {
        if let Some(status) = child.try_wait().unwrap() {
            let output = child.wait_with_output().unwrap();
            panic!(
                "{}: finished ({status}) without reaching intake-open: {}",
                target.display(),
                String::from_utf8_lossy(&output.stderr)
            );
        }
        assert!(
            started.elapsed() < Duration::from_secs(60),
            "{}: intake-open never reached",
            target.display()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    std::fs::remove_file(target).unwrap();
    let made = Command::new("mkfifo").arg(target).status().unwrap();
    assert!(made.success());
    let swapped = Instant::now();
    loop {
        if child.try_wait().unwrap().is_some() {
            break;
        }
        if swapped.elapsed() > Duration::from_secs(30) {
            let _ = child.kill();
            let _ = child.wait();
            panic!(
                "{}: still running 30 s after the FIFO swap (blocked on the open)",
                target.display()
            );
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let output = child.wait_with_output().unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        output.status.code(),
        Some(2),
        "{}: {stderr}",
        target.display()
    );
    assert!(
        stderr.contains("changed while being read"),
        "{}: {stderr}",
        target.display()
    );
    // The lock is free again: weave-list runs (and asserts exit 0).
    let listing = list(dir);
    assert!(listing["containers"].as_array().unwrap().is_empty());
    println!(
        "{}: exit 2 \"changed while being read\" {:?} after the swap; weave-list ok",
        target.display(),
        swapped.elapsed()
    );
}

#[test]
fn fifo_swapped_in_at_open_directory_record() {
    let sandbox = Sandbox::new("fifo-dir");
    let dir = sandbox.path("node");
    init(&dir);
    assert_eq!(trust(&dir, &human_1()).code, 0);
    let input = sandbox.path("container");
    copy_tree(&vectors().join("container/l0-minimal/container"), &input);
    let record = std::fs::read_dir(input.join("records"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    fifo_swapped_in_at_open_ends_with_changed(
        &dir,
        &[
            "weave-import",
            "--accept-retired-format",
            "true",
            "--dir",
            s(&dir),
            "--in",
            s(&input),
            "--at",
            "5000",
        ],
        &record,
    );
}

#[test]
fn fifo_swapped_in_at_open_zip() {
    let sandbox = Sandbox::new("fifo-zip");
    let dir = sandbox.path("node");
    init(&dir);
    assert_eq!(trust(&dir, &human_1()).code, 0);
    let zip = sandbox.path("l0.zip");
    std::fs::write(
        &zip,
        stored_zip(&tree(&vectors().join("container/l0-minimal/container"))),
    )
    .unwrap();
    fifo_swapped_in_at_open_ends_with_changed(
        &dir,
        &[
            "weave-import",
            "--accept-retired-format",
            "true",
            "--dir",
            s(&dir),
            "--in",
            s(&zip),
            "--at",
            "5000",
        ],
        &zip,
    );
}

#[test]
fn fifo_swapped_in_at_open_declaration() {
    let sandbox = Sandbox::new("fifo-declaration");
    let dir = sandbox.path("node");
    init(&dir);
    let declaration = sandbox.path("declaration.json");
    std::fs::copy(human_1(), &declaration).unwrap();
    fifo_swapped_in_at_open_ends_with_changed(
        &dir,
        &[
            "weave-trust",
            "--dir",
            s(&dir),
            "--declaration",
            s(&declaration),
            "--at",
            "2000",
        ],
        &declaration,
    );
    // Nothing was trusted.
    let trust_log = dir.join("weave/trust-log");
    assert!(
        !trust_log.exists() || std::fs::read_dir(&trust_log).unwrap().next().is_none(),
        "a declaration swapped for a FIFO must not be trusted"
    );
}
