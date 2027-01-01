// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! J1 local gates through the real node binary (the J1a samples are not in this repository,
//! ruling F3 乙). Run with `cargo test --test weave_j1 -- --ignored`; `J1_FIXTURES_DIR`
//! overrides the default `~/Documents/koinoweave/fixtures/weave-record/j1`.

mod weave_support;

use std::collections::BTreeMap;
use std::path::Path;

use weave_support::*;

fn owner() -> std::path::PathBuf {
    j1().join("keyset/owner-declaration.json")
}

fn codes(value: &serde_json::Value) -> Vec<String> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|code| code.as_str().unwrap().to_string())
        .collect()
}

fn counts(value: &serde_json::Value) -> BTreeMap<String, u64> {
    value
        .as_object()
        .unwrap()
        .iter()
        .map(|(key, count)| (key.clone(), count.as_u64().unwrap()))
        .collect()
}

#[test]
#[ignore = "needs the J1a samples (J1_FIXTURES_DIR)"]
fn j1_acceptance() {
    let sandbox = Sandbox::new("j1");
    let dir = sandbox.path("node");
    init(&dir);
    let baseline = list(&dir)["audit_length"].as_u64().unwrap();
    let trusted = trust(&dir, &owner());
    assert_eq!(trusted.code, 0, "{}", trusted.stderr);
    assert_eq!(trusted.json["key_type"], "organization");

    let c1 = j1().join("container-1");
    let c2 = j1().join("container-2");
    let one = import(&dir, &c1, "3000");
    assert_eq!(one.code, 0, "{} {}", one.json, one.stderr);
    let two = import(&dir, &c2, "3100");
    assert_eq!(two.code, 0, "{} {}", two.json, two.stderr);

    for (run, digest, records, previous) in [
        (&one, J1_C1_DIGEST, 19, None),
        (&two, J1_C2_DIGEST, 22, Some(J1_C1_DIGEST)),
    ] {
        assert_eq!(run.json["accepted"], true);
        assert_eq!(run.json["verdict"], "valid");
        assert_eq!(run.json["manifest_digest"], digest);
        assert_eq!(run.json["previous_manifest_digest"].as_str(), previous);
        assert_eq!(run.json["counts"]["valid"], records);
        assert_eq!(run.json["counts"]["invalid"], 0);
        assert_eq!(run.json["counts"]["unverifiable"], 0);
        assert_eq!(codes(&run.json["container_errors"]), Vec::<String>::new());
        assert_eq!(codes(&run.json["container_notices"]), Vec::<String>::new());
        let notices = counts(&run.json["record_notices"]);
        assert_eq!(notices["N_NO_HUMAN_SIGNATURE"], 2);
        assert_eq!(notices["N_KIND_UNKNOWN_OPAQUE"], records - 2);
        assert_eq!(notices.len(), 2, "{notices:?}");
        assert_eq!(
            codes(&run.json["unregistered_kinds"]),
            vec![
                "koinoweave.capability",
                "koinoweave.ledger-event",
                "koinoweave.receipt"
            ]
        );
    }
    assert_eq!(
        codes(&one.json["limitations"]),
        vec![
            "L_KEY_TRUST_TOFU",
            "L_LABELS_ARE_CLAIMS",
            "L_OFFLINE_CONTEXT",
            "L_UNKNOWN_KIND_OPAQUE"
        ]
    );
    assert_eq!(
        codes(&two.json["limitations"]),
        vec![
            "L_KEY_TRUST_TOFU",
            "L_LABELS_ARE_CLAIMS",
            "L_OFFLINE_CONTEXT",
            "L_PREVIOUS_CONTENT_UNVERIFIED",
            "L_UNKNOWN_KIND_OPAQUE"
        ]
    );
    assert_eq!(two.json["chain"]["status"], "linked-to-stored-predecessor");
    assert_eq!(
        counts(&two.json["records_by_kind"])["weave.key.declared"],
        2
    );

    // Originals byte-identical.
    let weave = dir.join("weave");
    let stored_one = one.json["stored_at"].as_str().unwrap();
    let stored_two = two.json["stored_at"].as_str().unwrap();
    assert_eq!(tree(&weave.join(stored_one).join("original")), tree(&c1));
    assert_eq!(tree(&weave.join(stored_two).join("original")), tree(&c2));

    // Stored reports equal H1 on the received paths with the same inputs.
    assert_eq!(
        stored_report(&dir, stored_one),
        direct_report(&c1, &[&owner()], None)
    );
    assert_eq!(
        stored_report(&dir, stored_two),
        direct_report(&c2, &[&owner()], Some(&c1))
    );

    // Re-verification from storage reproduces the stored bytes.
    let verified = node(&["weave-verify", "--dir", s(&dir)]);
    assert_eq!(verified.code, 0, "{}", verified.json);
    assert_eq!(verified.json["reproduced"], true);
    for container in verified.json["containers"].as_array().unwrap() {
        for check in container["checks"].as_array().unwrap() {
            assert_eq!(check["identical_to_stored"], true);
        }
    }

    // Audit entries: one per trust and import, payload text recorded and matching the chain.
    let listing = list(&dir);
    audit_consistent(&listing, baseline);
    assert_eq!(listing["audit_length"].as_u64().unwrap(), baseline + 3);
    println!("{}", serde_json::to_string_pretty(&two.json).unwrap());
}

#[test]
#[ignore = "needs the J1a samples (J1_FIXTURES_DIR)"]
fn j1_without_a_trust_root() {
    let sandbox = Sandbox::new("j1-untrusted");
    let dir = sandbox.path("node");
    init(&dir);
    let held = import(&dir, &j1().join("container-1"), "3000");
    assert_eq!(held.code, 3, "{} {}", held.json, held.stderr);
    assert_eq!(held.json["verdict"], "unverifiable");
    assert_eq!(held.json["counts"]["unverifiable"], 2);
    assert_eq!(held.json["counts"]["valid"], 17);
    assert_eq!(counts(&held.json["record_errors"])["E_KEY_UNTRUSTED"], 2);
    assert_eq!(
        counts(&held.json["record_notices"])["N_SELF_ATTESTED_ROOT_KEY"],
        1
    );
    // The successor cannot link to a predecessor that is only held.
    let successor = import(&dir, &j1().join("container-2"), "3100");
    assert_eq!(successor.code, 1);
    assert_eq!(successor.json["reason"], "predecessor-held-for-trust");

    assert_eq!(trust(&dir, &owner()).code, 0);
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
    assert_eq!(promoted.code, 0, "{}", promoted.json);
    assert_eq!(promoted.json["containers"][0]["promoted"], true);
    assert_eq!(
        promoted.json["containers"][0]["current_trust"]["verdict"],
        "valid"
    );
    let successor = import(&dir, &j1().join("container-2"), "5000");
    assert_eq!(successor.code, 0, "{}", successor.json);
    assert_eq!(successor.json["verdict"], "valid");
    audit_consistent(
        &list(&dir),
        list(&dir)["audit_length"].as_u64().unwrap() - 5,
    );
}

#[test]
#[ignore = "needs the J1a samples (J1_FIXTURES_DIR)"]
fn j1_chain_rules() {
    let sandbox = Sandbox::new("j1-chain");
    let dir = sandbox.path("node");
    init(&dir);
    assert_eq!(trust(&dir, &owner()).code, 0);
    let c1 = j1().join("container-1");
    let c2 = j1().join("container-2");

    // container-2, container-1, container-2.
    let early = import(&dir, &c2, "3000");
    assert_eq!(early.code, 1);
    assert_eq!(early.json["reason"], "predecessor-not-in-store");
    assert_eq!(early.json["verdict"], "valid");
    assert!(
        codes(&early.json["container_notices"]).contains(&"N_PREVIOUS_SIG_UNVERIFIED".to_string())
    );
    assert_eq!(import(&dir, &c1, "3100").code, 0);
    let late = import(&dir, &c2, "3200");
    assert_eq!(late.code, 0, "{}", late.json);

    // The same container twice; the zip form of container-1 is the same container.
    let again = import(&dir, &c2, "3300");
    assert_eq!(
        (again.code, again.json["decision"].as_str()),
        (0, Some("duplicate"))
    );
    let zip = sandbox.path("container-1.zip");
    std::fs::write(&zip, stored_zip(&tree(&c1))).unwrap();
    let zipped = import(&dir, &zip, "3400");
    assert_eq!(
        (zipped.code, zipped.json["decision"].as_str()),
        (0, Some("duplicate"))
    );
    assert_eq!(zipped.json["verdict"], "valid");

    // Zip form into a fresh node: accepted, stored whole, container-2 links to it.
    let other = sandbox.path("node-zip");
    init(&other);
    assert_eq!(trust(&other, &owner()).code, 0);
    let first = import(&other, &zip, "3500");
    assert_eq!(first.code, 0, "{}", first.json);
    assert_eq!(
        std::fs::read(
            other
                .join("weave")
                .join(first.json["stored_at"].as_str().unwrap())
                .join("original.zip")
        )
        .unwrap(),
        std::fs::read(&zip).unwrap()
    );
    let linked = import(&other, &c2, "3600");
    assert_eq!(linked.code, 0, "{}", linked.json);
    assert_eq!(
        stored_report(&other, linked.json["stored_at"].as_str().unwrap()),
        direct_report(&c2, &[&owner()], Some(&zip))
    );
    let listing = list(&dir);
    assert_eq!(listing["containers"].as_array().unwrap().len(), 2);
    assert_eq!(listing["rejected"].as_array().unwrap().len(), 1);
}

fn tampered(
    sandbox: &Sandbox,
    name: &str,
    from: &Path,
    change: impl FnOnce(&Path),
) -> std::path::PathBuf {
    let path = sandbox.path(name);
    copy_tree(from, &path);
    change(&path);
    path
}

/// Flips one hex digit inside the first `"ed25519:` value of a file (keeps canonical JSON).
fn flip_hex(path: &Path) {
    let mut bytes = std::fs::read(path).unwrap();
    let position = bytes.windows(9).position(|w| w == b"\"ed25519:").unwrap() + 12;
    bytes[position] = if bytes[position] == b'a' { b'b' } else { b'a' };
    std::fs::write(path, bytes).unwrap();
}

fn receipt_record(container: &Path) -> std::path::PathBuf {
    for entry in std::fs::read_dir(container.join("records")).unwrap() {
        let path = entry.unwrap().path();
        let text = std::fs::read_to_string(&path).unwrap();
        if text.contains("\"kind\":\"koinoweave.receipt\"") {
            return path;
        }
    }
    panic!("no receipt record");
}

#[test]
#[ignore = "needs the J1a samples (J1_FIXTURES_DIR)"]
fn j1_tampered_containers_are_never_taken() {
    let sandbox = Sandbox::new("j1-tamper");
    let c1 = j1().join("container-1");
    let c2 = j1().join("container-2");
    // (name, base, previous needed, change, expected verdict, expected aggregated errors)
    type Change = Box<dyn FnOnce(&Path)>;
    type Case<'a> = (&'a str, &'a Path, bool, Change, &'a str, Vec<&'a str>);
    let cases: Vec<Case> = vec![
        (
            "receipt-byte",
            &c1,
            false,
            Box::new(|p: &Path| flip_hex(&receipt_record(p))),
            "invalid",
            vec!["E_MANIFEST_RECORD_DIGEST"],
        ),
        (
            "record-deleted",
            &c1,
            false,
            Box::new(|p: &Path| std::fs::remove_file(receipt_record(p)).unwrap()),
            "invalid",
            vec!["E_MANIFEST_RECORD_MISSING"],
        ),
        (
            "record-extra",
            &c1,
            false,
            Box::new(|p: &Path| {
                let source = receipt_record(p);
                std::fs::copy(
                    &source,
                    p.join("records").join(format!("{}.json", "0".repeat(64))),
                )
                .unwrap();
            }),
            "invalid",
            vec!["E_MANIFEST_RECORD_EXTRA"],
        ),
        (
            "manifest-byte",
            &c1,
            false,
            Box::new(|p: &Path| {
                let path = p.join("manifest.json");
                let text = std::fs::read_to_string(&path).unwrap();
                std::fs::write(
                    &path,
                    text.replacen("\"created_at\":\"2", "\"created_at\":\"1", 1),
                )
                .unwrap();
            }),
            "invalid",
            vec!["E_MANIFEST_DIGEST"],
        ),
        (
            "manifest-signature",
            &c1,
            false,
            Box::new(|p: &Path| {
                let path = p.join("signatures/manifest.sig.json");
                let text = std::fs::read_to_string(&path).unwrap();
                let start = text.find("\"value\":\"").unwrap() + 9;
                let mut bytes = text.into_bytes();
                bytes[start + 3] = if bytes[start + 3] == b'A' { b'B' } else { b'A' };
                std::fs::write(&path, bytes).unwrap();
            }),
            "invalid",
            vec!["E_MANIFEST_SIG_INVALID"],
        ),
        (
            "embedded-previous-byte",
            &c2,
            true,
            Box::new(|p: &Path| {
                let path = p.join("previous/manifest.json");
                let text = std::fs::read_to_string(&path).unwrap();
                std::fs::write(
                    &path,
                    text.replacen("\"created_at\":\"2", "\"created_at\":\"1", 1),
                )
                .unwrap();
            }),
            "invalid",
            vec!["E_MANIFEST_CHAIN"],
        ),
        (
            "device-cosignature-removed",
            &c1,
            false,
            Box::new(|p: &Path| {
                for entry in std::fs::read_dir(p.join("records")).unwrap() {
                    let path = entry.unwrap().path();
                    let text = std::fs::read_to_string(&path).unwrap();
                    if text.contains("\"key_type\":\"device\"") {
                        // Remove the owner's cosignature entry from `sigs`.
                        let owner_key = "ed25519:b767907f599b15310eed7d926100da32";
                        let marker =
                            format!("{{\"alg\":\"ed25519\",\"key\":\"{owner_key}\",\"value\":\"");
                        let start = text.find(&marker).expect("owner cosignature");
                        let end = text[start..].find('}').unwrap() + start + 1;
                        let (from, to) = if text[end..].starts_with(',') {
                            (start, end + 1)
                        } else {
                            (start - 1, end) // preceded by a comma
                        };
                        std::fs::write(&path, format!("{}{}", &text[..from], &text[to..])).unwrap();
                    }
                }
            }),
            "invalid",
            vec!["E_KEY_DECLARED_NOT_COSIGNED"],
        ),
    ];
    let mut summary = Vec::new();
    for (name, base, needs_previous, change, verdict, errors) in cases {
        let dir = sandbox.path(&format!("node-{name}"));
        init(&dir);
        assert_eq!(trust(&dir, &owner()).code, 0);
        if needs_previous {
            assert_eq!(import(&dir, &c1, "2500").code, 0);
        }
        let weave_before = list(&dir)["containers"].as_array().unwrap().len();
        let input = tampered(&sandbox, name, base, change);
        let run = import(&dir, &input, "3000");
        summary.push(format!(
            "{name}: exit {} decision {} verdict {} container_errors {} record_errors {}",
            run.code,
            run.json["decision"],
            run.json["verdict"],
            run.json["container_errors"],
            run.json["record_errors"]
        ));
        assert_eq!(run.code, 1, "{name}: {}", run.json);
        assert_eq!(run.json["accepted"], false, "{name}");
        assert_eq!(run.json["verdict"], verdict, "{name}");
        let mut all = codes(&run.json["container_errors"]);
        all.extend(counts(&run.json["record_errors"]).into_keys());
        all.sort();
        all.dedup();
        assert_eq!(all, errors, "{name}");
        let listing = list(&dir);
        assert_eq!(
            listing["containers"].as_array().unwrap().len(),
            weave_before,
            "{name}"
        );
        assert_eq!(listing["rejected"].as_array().unwrap().len(), 1, "{name}");
        assert!(!dir
            .join("weave")
            .join(run.json["stored_at"].as_str().unwrap())
            .join("original")
            .exists());
    }
    for line in summary {
        println!("{line}");
    }
}

/// K1 (decision 2026-11-15 #12) on the J1 samples, both orders of review 甲 high-1: a copy of
/// container-1 whose manifest signature names an undeclared key (same manifest digest) is
/// rejected and never blocks container-1 itself nor container-2 after it.
#[test]
#[ignore = "needs the J1a samples (J1_FIXTURES_DIR)"]
fn j1_unknown_key_copy_never_blocks_the_chain() {
    let c1 = j1().join("container-1");
    let c2 = j1().join("container-2");
    for trust_first in [true, false] {
        let sandbox = Sandbox::new(if trust_first {
            "j1-k1-trust-first"
        } else {
            "j1-k1-import-first"
        });
        let dir = sandbox.path("node");
        init(&dir);
        let baseline = list(&dir)["audit_length"].as_u64().unwrap();
        let copy = sandbox.path("copy");
        copy_with_unknown_signing_key(&c1, &copy);
        if trust_first {
            assert_eq!(trust(&dir, &owner()).code, 0);
        }
        let bad = import(&dir, &copy, "3000");
        assert_eq!(bad.code, 1, "{trust_first}: {} {}", bad.json, bad.stderr);
        assert_eq!(bad.json["reason"], "unverifiable-not-only-untrusted-key");
        assert_eq!(bad.json["manifest_digest"], J1_C1_DIGEST);
        assert!(!dir.join("weave/pending").exists());
        if !trust_first {
            let held = import(&dir, &c1, "3100");
            assert_eq!(held.code, 3, "{} {}", held.json, held.stderr);
            assert_eq!(held.json["decision"], "held-for-trust");
            assert_eq!(trust(&dir, &owner()).code, 0);
        }
        let one = import(&dir, &c1, "3200");
        assert_eq!(one.code, 0, "{trust_first}: {} {}", one.json, one.stderr);
        assert_eq!(one.json["decision"], "accepted");
        assert_eq!(one.json["superseded_pending"].is_string(), !trust_first);
        let two = import(&dir, &c2, "3300");
        assert_eq!(two.code, 0, "{trust_first}: {} {}", two.json, two.stderr);
        assert_eq!(two.json["chain"]["status"], "linked-to-stored-predecessor");
        assert_eq!(two.json["counts"]["valid"], 22);
        let listing = list(&dir);
        assert_eq!(listing["containers"].as_array().unwrap().len(), 2);
        audit_consistent(&listing, baseline);
        let reverified = node(&["weave-verify", "--dir", s(&dir)]);
        assert_eq!(reverified.code, 0, "{}", reverified.json);
    }
}
