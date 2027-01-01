// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Import path on the public Hyphaweave vectors (gate 6) and input-path safety.

mod common;

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use common::*;
use hyphaweave_verify::{report_json, ContainerInput, VerifyOptions};
use traceweave_weave_import::assess::{Decision, EntryState, RejectReason};
use traceweave_weave_import::intake::{self, Received};
use traceweave_weave_import::{
    ImportError, DEVICE_MAX_CONTAINER_BYTES, DEVICE_MAX_CONTAINER_ENTRIES,
};

fn open(path: &Path) -> Result<Received, ImportError> {
    intake::open(
        path,
        DEVICE_MAX_CONTAINER_BYTES,
        DEVICE_MAX_CONTAINER_ENTRIES,
    )
}

#[test]
fn copied_vectors_match_their_checksums() {
    assert!(check_copies(vectors().parent().unwrap()) > 40);
    let forged = vectors().join("../../hyphaweave-b8f313a");
    assert_eq!(check_copies(&forged), 12);
}

/// Every file is listed with its checksum and nothing else is there. Returns their number.
fn check_copies(base: &Path) -> usize {
    let sums = std::fs::read_to_string(base.join("SHA256SUMS")).unwrap();
    let mut listed = BTreeSet::new();
    for line in sums.lines() {
        let (hash, path) = line.split_once("  ").unwrap();
        let bytes = std::fs::read(base.join(path)).unwrap();
        assert_eq!(traceweave_weave_import::sha256_hex(&bytes), hash, "{path}");
        listed.insert(path.to_string());
    }
    let present: BTreeSet<String> = tree(&base.join("vectors"))
        .keys()
        .map(|path| format!("vectors/{path}"))
        .collect();
    assert_eq!(
        listed, present,
        "SHA256SUMS does not list exactly the copied files"
    );
    assert!(!present.iter().any(|path| path.ends_with(".seed")));
    listed.len()
}

struct Case {
    name: &'static str,
    decision: fn(Decision) -> bool,
}

/// Each case's expected receiving decision (F5 / F6); the verdict and codes come from the
/// case's own expected.json.
fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "zip-valid",
            decision: |d| d == Decision::Accept,
        },
        Case {
            name: "zip64-valid",
            decision: |d| d == Decision::Accept,
        },
        // Its predecessor is not in the store: F6-1 甲 rejects it, verified without previous.
        Case {
            name: "chain-valid",
            decision: |d| d == Decision::Reject(RejectReason::PredecessorMissing),
        },
        Case {
            name: "previous-device-key-target-context",
            decision: |d| d == Decision::Accept,
        },
        Case {
            name: "self-attested-root-untrusted",
            decision: |d| d == Decision::HoldForTrust,
        },
        Case {
            name: "zip-traversal",
            decision: |d| d == Decision::Reject(RejectReason::Invalid),
        },
        Case {
            name: "readable-dotdot-entry",
            decision: |d| d == Decision::Reject(RejectReason::Invalid),
        },
        Case {
            name: "readable-absolute-path-entry",
            decision: |d| d == Decision::Reject(RejectReason::Invalid),
        },
        Case {
            name: "readable-symlink-entry",
            decision: |d| d == Decision::Reject(RejectReason::Invalid),
        },
        Case {
            name: "unknown-top-level-entry",
            decision: |d| d == Decision::Reject(RejectReason::Invalid),
        },
        Case {
            name: "l0-minimal",
            decision: |d| d == Decision::Accept,
        },
    ]
}

fn strings(value: &serde_json::Value) -> BTreeSet<String> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|item| item.as_str().unwrap().to_string())
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn public_vectors_through_the_import_path() {
    let keyset_bytes = read_keyset_dir(&vectors().join("keys/keyset"));
    for case in cases() {
        let dir = vectors().join("container").join(case.name);
        let expected: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join("expected.json")).unwrap()).unwrap();
        let args: Vec<String> = expected["args"]
            .as_array()
            .map(|args| {
                args.iter()
                    .map(|arg| arg.as_str().unwrap().to_string())
                    .collect()
            })
            .unwrap_or_default();
        let with_keys = args.iter().any(|arg| arg == "--keys");
        let previous = args
            .iter()
            .position(|arg| arg == "--previous")
            .map(|index| args[index + 1].clone());

        let scratch = Scratch::new(case.name);
        let store_dir = scratch.path("store");
        let (mut store, mut audit) = fs_store(&store_dir);
        if with_keys {
            seed_keyset(&mut store, &keyset_bytes);
        }
        let before_outside = listing(&scratch.root);
        let fixtures_before = tree(&vectors());
        if let Some(previous) = &previous {
            let outcome = store
                .import(&mut audit, open(&dir.join(previous)).unwrap(), 1)
                .unwrap();
            assert_eq!(
                outcome.assessment.decision,
                Decision::Accept,
                "{}: previous",
                case.name
            );
        }
        let input = dir.join(expected["input"].as_str().unwrap());
        let outcome = store.import(&mut audit, open(&input).unwrap(), 2).unwrap();
        let report: serde_json::Value =
            serde_json::from_slice(&outcome.assessment.report_bytes).unwrap();

        // Verdict and codes as the case states.
        assert_eq!(
            report["verdict"], expected["verdict"],
            "{}: verdict",
            case.name
        );
        assert_eq!(
            aggregated_errors(&report),
            strings(&expected["errors"]),
            "{}: errors",
            case.name
        );
        if expected.get("notices").is_some() {
            assert_eq!(
                aggregated_notices(&report),
                strings(&expected["notices"]),
                "{}: notices",
                case.name
            );
        }
        for absent in strings(&expected["notices_absent"]) {
            assert!(
                !aggregated_notices(&report).contains(&absent),
                "{}: {absent}",
                case.name
            );
        }
        if expected.get("limitations").is_some() {
            assert_eq!(
                strings(&report["limitations"]),
                strings(&expected["limitations"]),
                "{}: limitations",
                case.name
            );
        }
        assert!(
            (case.decision)(outcome.assessment.decision),
            "{}: decision {:?}",
            case.name,
            outcome.assessment.decision
        );

        // The stored report is exactly what H1 says about the original input with the same
        // keyset and previous (what `hyphaweave-verify-rs container ...` prints).
        if previous.is_none() {
            let mut options = VerifyOptions::new();
            if with_keys {
                options.keyset = store
                    .keyset()
                    .unwrap()
                    .into_iter()
                    .map(|f| f.bytes)
                    .collect();
            }
            let direct_input = if input.is_dir() {
                ContainerInput::Directory(input.clone())
            } else {
                ContainerInput::Zip(std::fs::read(&input).unwrap())
            };
            let direct = hyphaweave_verify::verify_container(direct_input, &options).unwrap();
            if outcome.assessment.decision != Decision::Reject(RejectReason::PredecessorMissing) {
                assert_eq!(
                    report_json::to_bytes(&direct),
                    outcome.assessment.report_bytes,
                    "{}: stored report differs from H1 on the original",
                    case.name
                );
            }
        }
        let stored_at = outcome.stored_at.clone().unwrap();
        let stored_meta: serde_json::Value = serde_json::from_slice(
            &std::fs::read(store_dir.join(&stored_at).join("traceweave/meta.json")).unwrap(),
        )
        .unwrap();
        let report_path = stored_meta["report"]["path"].as_str().unwrap();
        assert_eq!(
            std::fs::read(store_dir.join(&stored_at).join(report_path)).unwrap(),
            outcome.assessment.report_bytes
        );
        match outcome.assessment.decision {
            Decision::Reject(_) => {
                assert!(stored_at.starts_with("rejected/"));
                assert!(!store_dir.join(&stored_at).join("original").exists());
                assert!(!store_dir.join(&stored_at).join("original.zip").exists());
            }
            Decision::Accept => {
                assert!(stored_at.starts_with("containers/"));
                if input.is_dir() {
                    let mut received = tree(&input);
                    // readable/ is not kept from a directory (F8); none of these cases has one.
                    received.retain(|path, _| !path.starts_with("readable/"));
                    assert_eq!(tree(&store_dir.join(&stored_at).join("original")), received);
                } else {
                    assert_eq!(
                        std::fs::read(store_dir.join(&stored_at).join("original.zip")).unwrap(),
                        std::fs::read(&input).unwrap()
                    );
                }
            }
            Decision::HoldForTrust => assert!(stored_at.starts_with("pending/")),
            Decision::Duplicate(_) => panic!("{}: unexpected duplicate", case.name),
        }
        // Nothing outside the store; the fixtures untouched; no temporaries left.
        let after_outside: BTreeSet<String> = listing(&scratch.root)
            .into_iter()
            .filter(|path| !path.starts_with("store"))
            .collect();
        let before_outside: BTreeSet<String> = before_outside
            .into_iter()
            .filter(|path| !path.starts_with("store"))
            .collect();
        assert_eq!(
            after_outside, before_outside,
            "{}: files outside the store",
            case.name
        );
        assert_eq!(
            tree(&vectors()),
            fixtures_before,
            "{}: fixtures changed",
            case.name
        );
        assert!(!listing(&store_dir)
            .iter()
            .any(|p| p.contains(".partial") || p.contains(".journal")));
        assert_eq!(audit.payloads.len(), 1 + usize::from(previous.is_some()));
    }
}

#[test]
fn held_container_is_promoted_after_trust() {
    let scratch = Scratch::new("promote");
    let (mut store, mut audit) = fs_store(&scratch.path("store"));
    let input = vectors().join("container/self-attested-root-untrusted/container");
    let held = store.import(&mut audit, open(&input).unwrap(), 1).unwrap();
    assert_eq!(held.assessment.decision, Decision::HoldForTrust);
    let digest = held.assessment.manifest_digest().unwrap().to_string();

    // Without trust, promotion does nothing.
    let outcome = store.reverify(&mut audit, Some(&digest), true, 2).unwrap();
    assert_eq!(outcome[0].promoted_seq, None);
    assert_eq!(outcome[0].state, EntryState::Pending);

    let human = std::fs::read(vectors().join("keys/keyset/key-declared-human-1.json")).unwrap();
    let trusted = store.trust(&mut audit, human, 3).unwrap();
    assert_eq!(trusted.key_type, "human");
    assert!(trusted.audit_seq.is_some());

    let outcome = store.reverify(&mut audit, Some(&digest), true, 4).unwrap();
    assert!(outcome[0].promoted_seq.is_some());
    assert!(outcome[0].reproduced());
    let listing = store.list().unwrap();
    assert_eq!(listing["containers"][0]["state"], "accepted");
    // The held report (unverifiable) and the promotion report (valid) are both kept.
    let hex = digest.strip_prefix("sha256:").unwrap();
    let reports = tree(
        &scratch
            .path("store")
            .join("containers")
            .join(hex)
            .join("traceweave/reports"),
    );
    assert_eq!(reports.len(), 2);
    let verdicts: BTreeSet<String> = reports
        .values()
        .map(|bytes| {
            serde_json::from_slice::<serde_json::Value>(bytes).unwrap()["verdict"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    assert_eq!(
        verdicts,
        BTreeSet::from(["unverifiable".to_string(), "valid".to_string()])
    );
    // Re-verifying again reproduces both stored reports byte for byte and writes nothing.
    let entries_before = audit.payloads.len();
    let outcome = store.reverify(&mut audit, None, false, 5).unwrap();
    assert!(outcome.iter().all(|o| o.reproduced()));
    assert!(outcome[0]
        .checks
        .iter()
        .all(|check| check.identical == Some(true)));
    assert_eq!(audit.payloads.len(), entries_before);
}

#[test]
fn trust_refuses_what_would_establish_no_trust() {
    let scratch = Scratch::new("trust");
    let (mut store, mut audit) = fs_store(&scratch.path("store"));
    // A device declaration is not a root.
    let device = std::fs::read(vectors().join("keys/keyset/key-declared-device-1.json")).unwrap();
    assert!(matches!(
        store.trust(&mut audit, device, 1),
        Err(ImportError::Usage(_))
    ));
    // A tampered declaration does not verify.
    let mut human = std::fs::read(vectors().join("keys/keyset/key-declared-human-1.json")).unwrap();
    let position = human
        .windows(4)
        .position(|window| window == b"\"id\"")
        .unwrap();
    human[position + 7] ^= 0x01;
    assert!(store.trust(&mut audit, human, 2).is_err());
    assert!(audit.payloads.is_empty());
    assert!(store.keyset().unwrap().is_empty());
}

fn import_in_thread(path: std::path::PathBuf) -> Result<Received, ImportError> {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(open(&path));
    });
    receiver
        .recv_timeout(Duration::from_secs(20))
        .expect("intake blocked (FIFO opened?)")
}

#[test]
fn symbolic_links_and_fifos_are_refused_before_verification() {
    let scratch = Scratch::new("unsafe");
    let base = vectors().join("container/l0-minimal/container");

    let with_link = scratch.path("with-link");
    copy_tree(&base, &with_link);
    #[cfg(unix)]
    std::os::unix::fs::symlink("manifest.json", with_link.join("records/extra.json")).unwrap();
    let error = import_in_thread(with_link.clone()).unwrap_err();
    assert!(
        matches!(&error, ImportError::Usage(message) if message.contains("symbolic link")),
        "{error}"
    );

    let with_fifo = scratch.path("with-fifo");
    copy_tree(&base, &with_fifo);
    let status = std::process::Command::new("mkfifo")
        .arg(with_fifo.join("records/zz.json"))
        .status()
        .unwrap();
    assert!(status.success());
    let error = import_in_thread(with_fifo.clone()).unwrap_err();
    assert!(
        matches!(&error, ImportError::Usage(message) if message.contains("FIFO")),
        "{error}"
    );

    #[cfg(unix)]
    {
        let link_root = scratch.path("link-root");
        std::os::unix::fs::symlink(&base, &link_root).unwrap();
        let error = import_in_thread(link_root).unwrap_err();
        assert!(matches!(&error, ImportError::Usage(message) if message.contains("symbolic link")));
    }

    // Through the store: a usage error stores nothing at all.
    let store_dir = scratch.path("store");
    let (mut store, mut audit) = fs_store(&store_dir);
    store.recover(&mut audit).unwrap();
    let before = tree(&store_dir);
    assert!(open(&with_fifo).is_err());
    assert_eq!(tree(&store_dir), before);
    assert!(audit.payloads.is_empty());
}

#[test]
fn oversize_input_is_a_usage_error() {
    let scratch = Scratch::new("oversize");
    let zip = vectors().join("container/zip-valid/container.zip");
    let size = std::fs::metadata(&zip).unwrap().len();
    assert!(matches!(
        intake::read_zip(&zip, size - 1),
        Err(ImportError::Usage(_))
    ));
    assert!(intake::read_zip(&zip, size).is_ok());
    let dir = vectors().join("container/l0-minimal/container");
    assert!(matches!(
        intake::read_directory(&dir, 10, 100),
        Err(ImportError::Usage(_))
    ));
    assert!(matches!(
        intake::read_directory(&dir, 1 << 20, 2),
        Err(ImportError::Usage(_))
    ));
    drop(scratch);
}
