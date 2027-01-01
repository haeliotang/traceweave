// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Receiving rules, history and store of `weave-record/2` (design §11).

mod common;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use common::*;
use serde_json::{json, Value};
use traceweave_weave_import::intake::{self, Received};
use traceweave_weave_import::port::{MemoryPort, WeavePort};
use traceweave_weave_import::store::VecAudit;
use traceweave_weave_import::v2::judge::{
    check_context_limits, ContextFile, Decision, RejectReason,
};
use traceweave_weave_import::v2::policy::{self, AppliedPolicy};
use traceweave_weave_import::v2::store::{ImportOutcome, Store};
use traceweave_weave_import::{ImportError, HYPHAWEAVE_2_REV};

/// 2027-06-01T00:00:00Z, the time of the fixture policy.
const NOW: i64 = 1_811_808_000_000;
const DAY: i64 = 86_400_000;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/weave2")
}

fn koinoweave() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/koinoweave-19d998c")
}

fn open(path: &Path) -> Received {
    intake::open_whole(path, 64 * 1024 * 1024, 200_000).unwrap()
}

fn policy_value() -> Value {
    serde_json::from_slice(&std::fs::read(fixtures().join("policy.json")).unwrap()).unwrap()
}

fn applied(value: &Value, now: i64) -> AppliedPolicy {
    policy::apply(value.to_string().as_bytes(), now).unwrap()
}

fn names() -> Value {
    serde_json::from_slice(&std::fs::read(fixtures().join("pins.json")).unwrap()).unwrap()
}

/// The fixture policy without the anchor of `who`.
fn without_anchor(who: &str) -> Value {
    let mut value = policy_value();
    let identity = names()[who].clone();
    let anchors = value["anchors"].as_array_mut().unwrap();
    let before = anchors.len();
    anchors.retain(|anchor| anchor["identity"] != identity);
    assert_eq!(anchors.len(), before - 1);
    value
}

struct Bench {
    store: Store<MemoryPort>,
    audit: VecAudit,
    now: i64,
}

impl Bench {
    fn new() -> Self {
        Self {
            store: Store::new(MemoryPort::new()),
            audit: VecAudit::default(),
            now: NOW,
        }
    }

    fn import_as(&mut self, name: &str, policy: &Value) -> Result<ImportOutcome, ImportError> {
        self.now += 1000;
        let policy = applied(policy, self.now);
        self.store.import(
            &mut self.audit,
            open(&fixtures().join(name)),
            &policy,
            false,
            self.now,
        )
    }

    fn import(&mut self, name: &str) -> ImportOutcome {
        self.import_as(name, &policy_value()).unwrap()
    }

    fn judge_now(&mut self, policy: &Value) -> Value {
        self.now += 1000;
        let policy = applied(policy, self.now);
        self.store
            .judge_now(&mut self.audit, None, &policy, false, self.now)
            .unwrap()
            .to_json()
    }

    fn reproduced(&mut self) -> bool {
        let all = self
            .store
            .reproduce(&mut self.audit, None, self.now)
            .unwrap();
        assert!(all.iter().all(|entry| !entry.runs.is_empty()));
        all.iter().all(|entry| entry.reproduced())
    }

    fn files(&self) -> BTreeSet<String> {
        self.store.port().files.keys().cloned().collect()
    }

    /// Runs `action`, which must fail, and checks that nothing was stored.
    fn refuses(&mut self, action: impl FnOnce(&mut Self) -> Result<(), ImportError>) -> String {
        let (files, audit) = (self.store.port().files.clone(), self.audit.clone());
        let error = action(self).unwrap_err();
        assert!(files == self.store.port().files, "{error}");
        assert_eq!(audit, self.audit, "{error}");
        error.to_string()
    }
}

fn rejected(outcome: &ImportOutcome) -> RejectReason {
    match outcome.judgement.decision {
        Decision::Reject(reason) => reason,
        other => panic!("{other:?}"),
    }
}

fn codes(outcome: &ImportOutcome) -> BTreeSet<String> {
    let summary = &outcome.judgement.summary;
    let records = summary["record_errors"]
        .as_object()
        .unwrap()
        .keys()
        .cloned();
    let container = summary["container_errors"].as_array().unwrap();
    records
        .chain(container.iter().map(|code| code.as_str().unwrap().into()))
        .collect()
}

#[test]
fn fixtures_match_their_checksums() {
    for (base, count) in [(fixtures(), 92), (koinoweave(), 18)] {
        let sums = std::fs::read_to_string(base.join("SHA256SUMS")).unwrap();
        let mut listed = BTreeSet::new();
        for line in sums.lines() {
            let (hash, path) = line.split_once("  ").unwrap();
            let bytes = std::fs::read(base.join(path)).unwrap();
            assert_eq!(traceweave_weave_import::sha256_hex(&bytes), hash, "{path}");
            listed.insert(path.to_string());
        }
        let mut present: BTreeSet<String> = tree(&base).into_keys().collect();
        for own in ["README.md", "SHA256SUMS", "generate.py"] {
            present.remove(own);
        }
        assert_eq!(listed, present);
        assert_eq!(listed.len(), count);
    }
}

// --- receiving rules ------------------------------------------------------------------------------

#[test]
fn a_valid_container_is_taken_with_its_bytes_report_and_audit_entry() {
    let mut bench = Bench::new();
    let outcome = bench.import("first");
    assert_eq!(outcome.judgement.decision, Decision::Accept);
    assert_eq!(bench.audit.payloads.len(), 1);
    let port = bench.store.port();
    let at = outcome.stored_at.clone().unwrap();
    for (path, bytes) in tree(&fixtures().join("first")) {
        assert_eq!(port.files[&format!("{at}/original/{path}")], bytes);
    }
    let meta: Value =
        serde_json::from_slice(&port.files[&format!("{at}/traceweave/meta.json")]).unwrap();
    let run = meta["judgement"]["run"].as_str().unwrap();
    let report = &port.files[&format!("{at}/traceweave/reports/{HYPHAWEAVE_2_REV}/{run}.json")];
    assert_eq!(report, &outcome.judgement.report_bytes);
    let payload = String::from_utf8(bench.audit.payloads[0].clone()).unwrap();
    assert_eq!(meta["audit"]["payload"], payload.as_str());
    let payload: Value =
        serde_json::from_str(payload.strip_prefix("weave2-import:").unwrap()).unwrap();
    assert_eq!(
        payload["report_sha256"],
        traceweave_weave_import::sha256_hex(report)
    );
    for member in ["policy_sha256", "run", "manifest_digest", "files_sha256"] {
        assert!(payload[member].is_string(), "{member}");
    }
    assert!(bench.reproduced());
}

#[test]
fn a_version_1_container_is_refused() {
    let mut bench = Bench::new();
    let v1 = vectors().join("container/l0-minimal/container");
    let policy = applied(&policy_value(), NOW);
    let outcome = bench
        .store
        .import(&mut bench.audit, open(&v1), &policy, false, NOW)
        .unwrap();
    assert_eq!(rejected(&outcome), RejectReason::Invalid);
    assert!(!bench.files().iter().any(|path| path.contains("original")));
}

#[test]
fn undeclared_keys_never_act_as_a_person() {
    for name in ["s20-undeclared-key", "s20-rotation-by-undeclared-key"] {
        let outcome = Bench::new().import(name);
        assert_eq!(rejected(&outcome), RejectReason::Invalid, "{name}");
        assert!(outcome.judgement.context_kept.iter().all(|file| {
            // Only alice's genuine first event.
            String::from_utf8_lossy(&file.bytes).contains("\"type\":\"inception\"")
        }));
    }
}

#[test]
fn unsigned_content_is_refused_not_dropped() {
    let scratch = Scratch::new("v2-readable");
    let dir = scratch.path("container");
    copy_tree(&fixtures().join("first"), &dir);
    std::fs::create_dir(dir.join("readable")).unwrap();
    std::fs::write(dir.join("readable/note.txt"), b"not signed").unwrap();
    let mut bench = Bench::new();
    let policy = applied(&policy_value(), NOW);
    let outcome = bench
        .store
        .import(&mut bench.audit, open(&dir), &policy, false, NOW)
        .unwrap();
    assert_eq!(rejected(&outcome), RejectReason::Invalid);
    assert!(codes(&outcome).contains("E_CONTAINER_ENTRY"));
    // An empty directory is no content (§8.1).
    std::fs::remove_file(dir.join("readable/note.txt")).unwrap();
    let outcome = bench
        .store
        .import(&mut bench.audit, open(&dir), &policy, false, NOW)
        .unwrap();
    assert_eq!(outcome.judgement.decision, Decision::Accept);
}

#[test]
fn a_publisher_without_anchor_is_named_and_refused() {
    let mut bench = Bench::new();
    let outcome = bench.import_as("first", &without_anchor("alice")).unwrap();
    assert_eq!(rejected(&outcome), RejectReason::Unverifiable);
    assert_eq!(
        outcome.judgement.summary["identities_without_anchor"],
        json!([names()["alice"]])
    );
    assert!(outcome.judgement.context_kept.is_empty());
    // With the anchor, under a higher version, it is taken.
    let mut policy = policy_value();
    policy["version"] = json!(2);
    let outcome = bench.import_as("first", &policy).unwrap();
    assert_eq!(outcome.judgement.decision, Decision::Accept);
}

#[test]
fn chain_fork_duplicate_and_missing_predecessor() {
    let mut bench = Bench::new();
    assert_eq!(
        rejected(&bench.import("second")),
        RejectReason::PredecessorNotInStore
    );
    bench.import("first");
    let second = bench.import("second");
    assert_eq!(second.judgement.decision, Decision::Accept);
    assert!(second.judgement.fork_with.is_empty());

    let entries = bench.audit.payloads.len();
    let files = bench.files();
    // The same container as a zip is the same container.
    let again = bench.import("second.zip");
    assert_eq!(again.judgement.decision, Decision::Duplicate);
    assert!(!again.judgement.other_files_than_stored);
    let stamped = bench.import("first-stamped");
    assert_eq!(stamped.judgement.decision, Decision::Duplicate);
    assert!(stamped.judgement.other_files_than_stored);
    assert_eq!(bench.audit.payloads.len(), entries);
    assert_eq!(bench.files(), files);

    let fork = bench.import("second-fork");
    assert_eq!(fork.judgement.decision, Decision::Accept);
    assert_eq!(
        fork.judgement.fork_with,
        [second.judgement.manifest_digest.unwrap()]
    );
    assert!(bench.reproduced());
}

#[test]
fn a_version_1_predecessor_starts_a_chain_here() {
    let outcome = Bench::new().import("after-v1");
    assert_eq!(outcome.judgement.decision, Decision::Accept);
    assert!(outcome.judgement.previous_is_v1);
    assert!(outcome.judgement.previous.unwrap().starts_with("sha256:"));
}

#[test]
fn a_person_only_the_publisher_names_is_not_counted_as_signing() {
    let outcome = Bench::new().import("container-only-human");
    assert_eq!(outcome.judgement.decision, Decision::Accept);
    let summary = &outcome.judgement.summary;
    assert_eq!(
        summary["actor_types"],
        json!({"signed": {"organization": 1}, "only_stated_by_publisher": {"human": 1}})
    );
    assert_eq!(
        summary["authentication"],
        json!({"signed": 1, "container": 1})
    );
    let said = outcome.to_json()["meaning"].to_string();
    assert!(said.contains("only the publisher"), "{said}");
}

// --- history --------------------------------------------------------------------------------------

#[test]
fn a_recovery_seen_once_stops_the_thief() {
    // Alone, the thief's container cannot be told from a genuine one.
    let mut naive = Bench::new();
    assert_eq!(naive.import("thief").judgement.decision, Decision::Accept);

    for (carrier, decision) in [
        ("recovery", "accepted"),
        // Refused because of one bad record: the recovery in it still counts.
        ("recovery-spoiled", "rejected"),
    ] {
        let mut bench = Bench::new();
        let outcome = bench.import(carrier);
        assert_eq!(outcome.judgement.decision.as_str(), decision);
        let thief = bench.import("thief");
        assert_eq!(rejected(&thief), RejectReason::Invalid, "{carrier}");
        assert!(codes(&thief).contains("E_IDENTITY_SUPERSEDED"), "{carrier}");
    }

    // The thief came first: judging again finds out, and the first verdict stays on record.
    let outcome = naive.import("recovery-spoiled");
    assert!(outcome.recheck_recommended);
    let judged = naive.judge_now(&policy_value());
    assert_eq!(judged["all_valid"], false);
    assert_eq!(judged["containers"][0]["verdict"], "invalid");
    assert_eq!(judged["containers"][0]["verdict_before"], "valid");
    let listed = naive.store.list().unwrap();
    assert_eq!(
        listed["containers"][0]["judgement_at_import"]["verdict"],
        "valid"
    );
    assert_eq!(
        listed["containers"][0]["last_stored_judgement"]["verdict"],
        "invalid"
    );
    assert!(naive.reproduced());
    // Nothing new: nothing is written.
    let entries = naive.audit.payloads.len();
    let judged = naive.judge_now(&policy_value());
    assert_eq!(judged["containers"][0]["changed"], false);
    assert_eq!(judged["containers"][0]["verdict"], "invalid");
    assert_eq!(naive.audit.payloads.len(), entries);
}

#[test]
fn a_revocation_from_a_refused_container_counts() {
    let mut bench = Bench::new();
    assert_eq!(bench.import("granted").judgement.decision, Decision::Accept);
    assert_eq!(bench.judge_now(&policy_value())["all_valid"], true);
    let refused = bench.import("revoked-spoiled");
    assert_eq!(rejected(&refused), RejectReason::Invalid);
    let judged = bench.judge_now(&policy_value());
    assert_eq!(judged["containers"][0]["verdict"], "unverifiable");
    assert_eq!(judged["all_valid"], false);
    assert!(judged["containers"][0]["report"]["record_errors"]
        .as_object()
        .unwrap()
        .contains_key("E_GRANT_REVOKED"));
}

#[test]
fn a_refused_container_leaves_only_status_records_of_anchored_signers() {
    let kinds = |outcome: &ImportOutcome| -> Vec<(String, String)> {
        let mut kinds: Vec<(String, String)> = outcome
            .judgement
            .context_kept
            .iter()
            .map(|file| {
                let record: Value = serde_json::from_slice(&file.bytes).unwrap();
                (
                    record["kind"].as_str().unwrap().into(),
                    record["id"].as_str().unwrap().into(),
                )
            })
            .collect();
        kinds.sort();
        kinds
    };
    let identity = |id: &str| ("weave.identity".to_string(), id.to_string());
    // The agent's events are valid, but its root is a grant and not the policy. The grant is no
    // status record.
    let outcome = Bench::new().import("agent-log-spoiled");
    assert_eq!(rejected(&outcome), RejectReason::Invalid);
    assert!(outcome.judgement.summary["identities"]
        .as_array()
        .unwrap()
        .iter()
        .any(|entry| entry["source"] == "grant" && entry["error"].is_null()));
    assert_eq!(
        kinds(&outcome),
        [identity("alice-event-0"), identity("bob-event-0")]
    );
    // Of an accepted container everything of weave.* is kept.
    let outcome = Bench::new().import("granted");
    assert_eq!(
        kinds(&outcome),
        [
            ("weave.grant".to_string(), "grant".to_string()),
            identity("agent-event-0"),
            identity("alice-event-0"),
            identity("bob-event-0"),
        ]
    );
}

#[test]
fn an_erased_record_does_not_disturb_later_runs() {
    let mut bench = Bench::new();
    assert_eq!(bench.import("erased").judgement.decision, Decision::Accept);
    assert_eq!(bench.import("first").judgement.decision, Decision::Accept);
    assert_eq!(bench.judge_now(&policy_value())["all_valid"], true);
    assert!(bench.reproduced());
}

#[test]
fn a_missing_or_changed_context_record_stops_everything() {
    let mut bench = Bench::new();
    bench.import("recovery");
    let path = bench
        .files()
        .into_iter()
        .find(|path| path.starts_with("context/"))
        .unwrap();
    let good = bench.store.port().files[&path].clone();
    for bad in [None, Some([&good[..], b"\n"].concat())] {
        match &bad {
            None => bench.store.port_mut().files.remove(&path),
            Some(bytes) => bench
                .store
                .port_mut()
                .files
                .insert(path.clone(), bytes.clone()),
        };
        let wanted = if bad.is_none() { "missing" } else { "changed" };
        let said = bench.refuses(|bench| bench.import_as("thief", &policy_value()).map(drop));
        assert!(said.contains(wanted), "{said}");
        let policy = applied(&policy_value(), bench.now);
        bench.refuses(|bench| {
            bench
                .store
                .judge_now(&mut bench.audit, None, &policy, false, bench.now)
                .map(drop)
        });
    }
    bench.store.port_mut().files.insert(path, good);
    // A file nobody asked for is not given to the verifier.
    bench
        .store
        .port_mut()
        .files
        .insert("context/stray.json".into(), b"not a record".to_vec());
    assert_eq!(rejected(&bench.import("thief")), RejectReason::Invalid);
}

fn record(name: &str, part: &str) -> Vec<u8> {
    tree(&fixtures().join(name).join("records"))
        .into_values()
        .find(|bytes| String::from_utf8_lossy(bytes).contains(part))
        .unwrap()
}

fn context_file(bytes: Vec<u8>) -> ContextFile {
    let name = traceweave_weave_import::hyphaweave_verify_2::v2::digest::file_digest(&bytes);
    ContextFile {
        hex: name["sha384:".len()..].to_string(),
        bytes,
    }
}

#[test]
fn a_history_above_the_limits_is_refused_before_it_is_stored() {
    let said = |file: &ContextFile, count: usize| {
        check_context_limits(std::iter::repeat_n(file, count)).map_err(|error| error.to_string())
    };
    let small = context_file(record("container-only-human", "\"stated\""));
    assert_eq!(said(&small, 50_000), Ok(()));
    assert!(said(&small, 50_001).unwrap_err().contains("(files)"));

    let text = String::from_utf8(small.bytes.clone()).unwrap();
    let padded = |body: String| {
        let changed = text.replace("{\"text\":\"hello\"}", &body);
        assert_ne!(changed, text);
        context_file(changed.into_bytes())
    };
    let large = padded(format!("{{\"text\":\"{}\"}}", "x".repeat(1_000_000)));
    assert_eq!(said(&large, 268), Ok(()));
    assert!(said(&large, 269).unwrap_err().contains("(bytes)"));
    let heavy = padded(format!("{{\"text\":[0{}]}}", ",0".repeat(200_000)));
    assert!(said(&heavy, 51).unwrap_err().contains("(JSON values)"));
}

/// Records without signatures, all different.
fn unsigned(count: usize) -> Vec<ContextFile> {
    let text = String::from_utf8(record("container-only-human", "\"stated\"")).unwrap();
    (0..count)
        .map(|number| {
            context_file(
                text.replace("\"id\":\"stated\"", &format!("\"id\":\"stated-{number}\""))
                    .into_bytes(),
            )
        })
        .collect()
}

#[test]
fn an_import_that_would_block_the_store_is_refused() {
    let mut bench = Bench::new();
    bench.import("container-only-human");
    let full = unsigned(49_999); // and bob's inception
    let port = bench.store.port_mut();
    let meta = port
        .files
        .keys()
        .find(|path| path.ends_with("traceweave/meta.json"))
        .unwrap()
        .clone();
    let mut value: Value = serde_json::from_slice(&port.files[&meta]).unwrap();
    let kept = value["context_kept"].as_array_mut().unwrap();
    assert_eq!(kept.len(), 1);
    for file in full {
        kept.push(file.hex.clone().into());
        port.write_file(&format!("context/{}.json", file.hex), &file.bytes)
            .unwrap();
    }
    port.write_atomic(&meta, value.to_string().as_bytes())
        .unwrap();
    let said = bench.refuses(|bench| bench.import_as("first", &policy_value()).map(drop));
    assert!(said.contains("(files)"), "{said}");
}

// --- policy ---------------------------------------------------------------------------------------

#[test]
fn the_time_is_the_later_one() {
    let policy = policy_value();
    assert_eq!(applied(&policy, NOW - DAY).evaluation_ms, NOW);
    assert_eq!(applied(&policy, NOW + DAY).evaluation_ms, NOW + DAY);
    let used: Value = serde_json::from_slice(&applied(&policy, NOW + DAY).bytes).unwrap();
    assert_eq!(used["evaluation_time"], "2027-06-02T00:00:00.000Z");
    let mut same = used.clone();
    same["evaluation_time"] = policy["evaluation_time"].clone();
    assert_eq!(same, policy);
}

#[test]
fn after_the_digest_cutoff_nothing_runs() {
    let mut policy = policy_value();
    policy["digest_cutoff"] = json!("2027-06-02T00:00:00.000Z");
    assert!(policy::apply(policy.to_string().as_bytes(), NOW).is_ok());
    // The file's own time is before the cutoff; the node's is not.
    let error = policy::apply(policy.to_string().as_bytes(), NOW + DAY).unwrap_err();
    assert!(error.to_string().contains("digest_cutoff"), "{error}");
    assert!(policy::apply(b"{}", NOW).is_err());
}

#[test]
fn there_is_no_way_back_to_an_older_policy() {
    let mut bench = Bench::new();
    let mut second = policy_value();
    second["version"] = json!(2);
    bench.import_as("first", &second).unwrap();

    let said = bench.refuses(|bench| bench.import_as("second", &policy_value()).map(drop));
    assert!(said.contains("older"), "{said}");
    let mut other = without_anchor("bob");
    other["version"] = json!(2);
    let said = bench.refuses(|bench| bench.import_as("second", &other).map(drop));
    assert!(said.contains("other content"), "{said}");
    // Only the time differs: the same policy.
    let mut later = second.clone();
    later["evaluation_time"] = json!("2027-06-01T12:00:00.000Z");
    bench.import_as("second", &later).unwrap();

    let early = applied(&second, NOW);
    let said = bench.refuses(|bench| {
        bench
            .store
            .import(
                &mut bench.audit,
                open(&fixtures().join("second-fork")),
                &early,
                false,
                NOW,
            )
            .map(drop)
    });
    assert!(said.contains("accept-earlier-time"), "{said}");
    bench
        .store
        .import(
            &mut bench.audit,
            open(&fixtures().join("second-fork")),
            &early,
            true,
            NOW,
        )
        .unwrap();
    let listed = bench.store.list().unwrap();
    let uses: Vec<&Value> = listed["policies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| &entry["earlier_time_accepted"])
        .collect();
    assert_eq!(uses, [false, false, true]);
}

#[test]
fn a_new_policy_version_is_recorded_even_if_nothing_else_changes() {
    let mut second = policy_value();
    second["version"] = json!(2);
    let mut bench = Bench::new();
    bench.import("first");
    let outcome = bench.import_as("first", &second).unwrap();
    assert_eq!(outcome.judgement.decision, Decision::Duplicate);
    assert!(outcome.audit_seq.is_some());
    bench.refuses(|bench| bench.import_as("second", &policy_value()).map(drop));

    let mut bench = Bench::new();
    bench.import("first");
    assert_eq!(bench.judge_now(&second)["containers"][0]["changed"], false);
    bench.refuses(|bench| bench.import_as("second", &policy_value()).map(drop));
}

// --- stored runs ----------------------------------------------------------------------------------

#[test]
fn stored_runs_are_compared_and_their_inputs_checked() {
    let mut bench = Bench::new();
    bench.import("first");
    let find = |bench: &Bench, part: &str| {
        bench
            .files()
            .into_iter()
            .find(|path| path.contains(part))
            .unwrap()
    };
    // A changed report or original: not reproduced.
    for (part, original_unchanged) in [("traceweave/reports/", true), ("original/records/", false)]
    {
        let path = find(&bench, part);
        let good = bench.store.port().files[&path].clone();
        let mut bad = good.clone();
        let at = bad.len() - 10;
        bad[at] ^= 1;
        bench.store.port_mut().files.insert(path.clone(), bad);
        let checks = bench.store.reproduce(&mut bench.audit, None, NOW).unwrap();
        assert!(!checks[0].reproduced(), "{part}");
        if original_unchanged {
            // The last judgement can no longer be compared with. Well-formed, so that nothing but
            // its digest shows the change.
            let port = bench.store.port_mut();
            port.files.insert(path.clone(), b"{}\n".to_vec());
            let policy = applied(&policy_value(), bench.now);
            bench.refuses(|bench| {
                bench
                    .store
                    .judge_now(&mut bench.audit, None, &policy, false, bench.now)
                    .map(drop)
            });
        }
        assert_eq!(checks[0].original_unchanged, original_unchanged, "{part}");
        bench.store.port_mut().files.insert(path, good);
    }
    // A changed or missing input: no result at all.
    for part in ["policies/", "context-lists/", "traceweave/runs/"] {
        let path = find(&bench, part);
        let good = bench.store.port().files[&path].clone();
        bench
            .store
            .port_mut()
            .files
            .insert(path.clone(), [&good[..], b" "].concat());
        let said =
            bench.refuses(|bench| bench.store.reproduce(&mut bench.audit, None, NOW).map(drop));
        assert!(said.contains("changed"), "{part}: {said}");
        bench.store.port_mut().files.insert(path, good);
    }
    assert!(bench.reproduced());
}

#[test]
fn a_new_verifier_adds_its_report_and_keeps_the_old_one() {
    let mut bench = Bench::new();
    bench.import("first");
    let path = bench
        .files()
        .into_iter()
        .find(|path| path.contains(HYPHAWEAVE_2_REV))
        .unwrap();
    // As if the import had been made with another verifier.
    let old = path.replace(HYPHAWEAVE_2_REV, &"0".repeat(40));
    let bytes = bench.store.port_mut().files.remove(&path).unwrap();
    bench.store.port_mut().write_file(&old, &bytes).unwrap();
    let checks = bench.store.reproduce(&mut bench.audit, None, NOW).unwrap();
    assert!(checks[0].event_seq.is_some());
    assert_eq!(bench.store.port().files[&path], bytes);
    assert_eq!(bench.store.port().files[&old], bytes);
    let entries = bench.audit.payloads.len();
    assert!(bench.reproduced());
    assert_eq!(bench.audit.payloads.len(), entries);
}

#[test]
fn an_unknown_digest_is_a_usage_error() {
    let mut bench = Bench::new();
    bench.import("first");
    for digest in ["sha256:00", &format!("sha384:{}", "0".repeat(96))] {
        let error = bench
            .store
            .reproduce(&mut bench.audit, Some(digest), NOW)
            .unwrap_err();
        assert!(matches!(error, ImportError::Usage(_)), "{digest}");
    }
}

#[test]
fn both_koinoweave_samples_are_taken_with_their_policy() {
    let policy = std::fs::read(koinoweave().join("policy.json")).unwrap();
    let given: Value = serde_json::from_slice(&policy).unwrap();
    assert_eq!(given["format"], "weave-policy/1");
    let mut bench = Bench::new();
    let applied = policy::apply(&policy, 0).unwrap();
    for name in ["received", "exported"] {
        let outcome = bench
            .store
            .import(
                &mut bench.audit,
                open(&koinoweave().join(name)),
                &applied,
                false,
                0,
            )
            .unwrap();
        assert_eq!(outcome.judgement.decision, Decision::Accept, "{name}");
        if name == "exported" {
            // No record of its own says who signed; the publisher states it.
            let actors = &outcome.judgement.summary["actor_types"];
            assert!(
                actors["only_stated_by_publisher"]["device"].is_u64(),
                "{actors}"
            );
        }
    }
    assert!(bench.reproduced());
}
