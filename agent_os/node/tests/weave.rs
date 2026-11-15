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
