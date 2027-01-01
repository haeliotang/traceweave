// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! The `weave2-*` commands. What is decided and why is tested in
//! `agent_os/weave_import/tests/v2.rs`; here: arguments, exit codes, output, the node's audit chain,
//! and that version 1 and version 2 stay apart.

mod weave_support;

use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use weave_support::*;

struct Bench {
    sandbox: Sandbox,
    dir: PathBuf,
}

impl Bench {
    fn new(name: &str) -> Self {
        let sandbox = Sandbox::new(name);
        let dir = sandbox.path("node");
        init(&dir);
        Self { sandbox, dir }
    }

    fn import(&self, name: &str, at: i64) -> Run {
        import2(
            &self.dir,
            &weave2().join(name),
            &weave2().join("policy.json"),
            &at2(at),
        )
    }

    /// The fixture policy with one member changed.
    fn policy(&self, member: &str, value: Value) -> PathBuf {
        let mut policy: Value =
            serde_json::from_slice(&std::fs::read(weave2().join("policy.json")).unwrap()).unwrap();
        policy[member] = value;
        let path = self.sandbox.path(&format!("policy-{member}.json"));
        std::fs::write(&path, policy.to_string()).unwrap();
        path
    }

    fn verify(&self, rest: &[&str], at: i64) -> Run {
        let at = at2(at);
        let mut args = vec!["weave2-verify", "--dir", s(&self.dir), "--at", &at];
        args.extend(rest);
        node(&args)
    }

    /// Runs `action`, which must end with exit code 2, and checks that nothing changed.
    fn refuses(&self, action: impl FnOnce() -> Run) -> String {
        let before = tree(&self.dir);
        let run = action();
        assert_eq!(run.code, 2, "{} {}", run.json, run.stderr);
        assert!(tree(&self.dir) == before, "{}", run.stderr);
        run.stderr
    }
}

#[test]
fn import_list_verify_and_the_audit_chain() {
    let bench = Bench::new("v2-flow");
    let baseline = list2(&bench.dir)["audit_length"].as_u64().unwrap();
    let missing = bench.import("second", 1);
    assert_eq!(missing.code, 1);
    assert_eq!(missing.json["reason"], "predecessor-not-in-store");
    let first = bench.import("first", 2);
    assert_eq!(first.code, 0, "{} {}", first.json, first.stderr);
    assert_eq!(first.json["decision"], "accepted");
    assert_eq!(first.json["verdict"], "valid");
    assert_eq!(first.json["previous_v1_held_here"], Value::Null);
    assert!(first.json["meaning"][0]
        .as_str()
        .unwrap()
        .contains("does not mean that the content is true"));
    assert!(first.json["report"]["limitations"]
        .to_string()
        .contains("L_OFFLINE_CONTEXT"));
    assert_eq!(bench.import("first", 3).json["decision"], "duplicate");
    assert_eq!(bench.import("first", 3).code, 0);
    let second = bench.import("second.zip", 4);
    assert_eq!(second.code, 0);
    let stored = bench
        .dir
        .join("weave2")
        .join(second.json["stored_at"].as_str().unwrap());
    assert_eq!(
        std::fs::read(stored.join("original.zip")).unwrap(),
        std::fs::read(weave2().join("second.zip")).unwrap()
    );
    let fork = bench.import("second-fork", 5);
    assert_eq!(fork.code, 4);
    assert_eq!(
        fork.json["fork_with"],
        json!([second.json["manifest_digest"]])
    );

    let listed = list2(&bench.dir);
    audit_consistent(&listed, baseline);
    assert_eq!(listed["containers"].as_array().unwrap().len(), 3);
    assert_eq!(listed["rejected"].as_array().unwrap().len(), 1);

    let again = bench.verify(&[], 6);
    assert_eq!(again.code, 0, "{} {}", again.json, again.stderr);
    assert_eq!(again.json["reproduced"], true);
    let policy = weave2().join("policy.json");
    let now = bench.verify(&["--policy", s(&policy)], 7);
    assert_eq!(now.code, 0, "{} {}", now.json, now.stderr);
    assert_eq!(now.json["all_valid"], true);
    audit_consistent(&list2(&bench.dir), baseline);

    // A changed report is found.
    let report = tree(&bench.dir)
        .into_keys()
        .find(|path| path.contains("weave2/containers") && path.contains("/reports/"))
        .unwrap();
    std::fs::write(bench.dir.join(report), b"{}").unwrap();
    assert_eq!(bench.verify(&[], 8).code, 1);
}

#[test]
fn a_recovery_is_remembered_and_old_verdicts_are_looked_at_again() {
    let bench = Bench::new("v2-thief");
    assert_eq!(bench.import("thief", 1).code, 0);
    let refused = bench.import("recovery-spoiled", 2);
    assert_eq!(refused.code, 1);
    assert_eq!(refused.json["recheck_recommended"], true);
    let policy = weave2().join("policy.json");
    let judged = bench.verify(&["--policy", s(&policy)], 3);
    assert_eq!(judged.code, 1);
    assert_eq!(judged.json["containers"][0]["verdict_before"], "valid");
    assert_eq!(judged.json["containers"][0]["verdict"], "invalid");
    let listed = list2(&bench.dir);
    let container = &listed["containers"][0];
    assert_eq!(container["judgement_at_import"]["verdict"], "valid");
    assert_eq!(container["last_stored_judgement"]["verdict"], "invalid");
    // Nothing was taken away, and both runs are still reproduced.
    let again = bench.verify(&[], 4);
    assert_eq!(again.code, 0);
    assert_eq!(
        again.json["containers"][0]["runs"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn versions_stay_apart() {
    let bench = Bench::new("v2-apart");
    let v1 = vectors().join("container/l0-minimal/container");
    let policy = weave2().join("policy.json");
    // Neither command takes the other format, and neither writes into the other store.
    let wrong = import2(&bench.dir, &v1, &policy, &at2(1));
    assert_eq!(wrong.code, 1);
    assert_eq!(wrong.json["verdict"], "invalid");
    assert!(!bench.dir.join("weave").exists());
    let wrong = import(&bench.dir, &weave2().join("first"), &at2(2));
    assert_eq!(wrong.code, 1, "{} {}", wrong.json, wrong.stderr);
    assert_eq!(wrong.json["verdict"], "invalid");
    assert!(list(&bench.dir)["containers"]
        .as_array()
        .unwrap()
        .is_empty());
    assert!(list2(&bench.dir)["containers"]
        .as_array()
        .unwrap()
        .is_empty());

    // A container that continues a version 1 container says whether that one is held.
    let after = bench.import("after-v1", 3);
    assert_eq!(after.code, 0, "{} {}", after.json, after.stderr);
    assert_eq!(after.json["previous_is_v1"], true);
    assert_eq!(after.json["previous_v1_held_here"], false);

    let bench = Bench::new("v2-after-v1");
    assert_eq!(trust(&bench.dir, &human_1()).code, 0);
    assert_eq!(import(&bench.dir, &v1, &at2(1)).code, 0);
    let after = bench.import("after-v1", 2);
    assert_eq!(after.json["previous_v1_held_here"], true);
    // The chain has entries of both stores; each listing knows only its own.
    assert_eq!(list(&bench.dir)["audit_refs_mismatching"], json!([]));
    assert_eq!(list2(&bench.dir)["audit_refs_mismatching"], json!([]));
}

#[test]
fn refused_policies_and_arguments_leave_no_trace() {
    let bench = Bench::new("v2-refused");
    assert_eq!(bench.import("first", 100).code, 0);
    let first = weave2().join("second");
    let import = |policy: &Path, at: i64| import2(&bench.dir, &first, policy, &at2(at));

    let said =
        bench.refuses(|| node(&["weave2-import", "--dir", s(&bench.dir), "--in", s(&first)]));
    assert!(said.contains("missing --policy"), "{said}");
    bench.refuses(|| import(&bench.sandbox.path("absent.json"), 101));
    let other = bench.policy("anchors", json!([]));
    let said = bench.refuses(|| import(&other, 101));
    assert!(said.contains("other content"), "{said}");
    let cutoff = bench.policy("digest_cutoff", json!("2027-06-01T00:00:10.000Z"));
    let said = bench.refuses(|| import(&cutoff, 101));
    assert!(said.contains("digest_cutoff"), "{said}");
    let policy = weave2().join("policy.json");
    let said = bench.refuses(|| import(&policy, 99));
    assert!(said.contains("accept-earlier-time"), "{said}");
    bench.refuses(|| bench.verify(&["--policy", s(&policy)], 99));
    bench.refuses(|| bench.verify(&["--accept-earlier-time", "true"], 101));
    bench.refuses(|| bench.verify(&["--manifest-digest", "sha256:00"], 101));

    // A context record that is gone stops the command.
    let context = bench.dir.join("weave2/context");
    let file = std::fs::read_dir(&context)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    std::fs::rename(&file, bench.sandbox.path("kept")).unwrap();
    let said = bench.refuses(|| import(&policy, 102));
    assert!(said.contains("missing"), "{said}");
    std::fs::rename(bench.sandbox.path("kept"), &file).unwrap();

    let at = at2(99);
    let accepted = node(&[
        "weave2-import",
        "--dir",
        s(&bench.dir),
        "--in",
        s(&first),
        "--policy",
        s(&policy),
        "--at",
        &at,
        "--accept-earlier-time",
        "true",
    ]);
    assert_eq!(accepted.code, 0, "{}", accepted.stderr);
    assert_eq!(
        list2(&bench.dir)["policies"][1]["earlier_time_accepted"],
        true
    );
}

#[test]
fn unsigned_files_in_a_directory_are_refused() {
    let bench = Bench::new("v2-readable");
    let dir = bench.sandbox.path("container");
    copy_tree(&weave2().join("first"), &dir);
    std::fs::create_dir(dir.join("readable")).unwrap();
    std::fs::write(dir.join("readable/note.txt"), b"not signed").unwrap();
    let run = import2(&bench.dir, &dir, &weave2().join("policy.json"), &at2(1));
    assert_eq!(run.code, 1);
    assert_eq!(
        run.json["report"]["container_errors"],
        json!(["E_CONTAINER_ENTRY"])
    );
}
