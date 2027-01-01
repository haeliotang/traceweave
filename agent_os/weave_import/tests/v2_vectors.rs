// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! All public cases of `weave-record/2` against the embedded verifier, as it is linked here.
//! They are read from the checkout that cargo built the verifier from, so they always belong to
//! the pinned commit and are not copied.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;
use traceweave_weave_import::hyphaweave_verify_2::{v2, ContainerInput, VERIFIER_VERSION};
use traceweave_weave_import::v2::judge::{judge, ContextFile, Decision, RejectReason};
use traceweave_weave_import::HYPHAWEAVE_2_REV;

/// The source tree of the package at `HYPHAWEAVE_2_REV`.
fn upstream() -> PathBuf {
    let output = std::process::Command::new(std::env::var_os("CARGO").unwrap_or("cargo".into()))
        .args([
            "metadata",
            "--locked",
            "--format-version",
            "1",
            "--manifest-path",
        ])
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"))
        .output()
        .unwrap();
    assert!(output.status.success());
    let metadata: Value = serde_json::from_slice(&output.stdout).unwrap();
    let manifests: Vec<&str> = metadata["packages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|package| {
            package["source"]
                .as_str()
                .is_some_and(|source| source.ends_with(&format!("#{HYPHAWEAVE_2_REV}")))
        })
        .map(|package| package["manifest_path"].as_str().unwrap())
        .collect();
    assert_eq!(manifests.len(), 1, "{manifests:?}");
    Path::new(manifests[0])
        .ancestors()
        .find(|dir| dir.join("vectors-v2/index.json").is_file())
        .expect("the checkout has the vectors")
        .to_path_buf()
}

fn check(case: &Path) -> bool {
    let info: Value =
        serde_json::from_slice(&std::fs::read(case.join("case.json")).unwrap()).unwrap();
    let policy = std::fs::read(case.join(info["policy"].as_str().unwrap())).unwrap();
    let context: Option<Vec<Vec<u8>>> = info["context"].as_str().map(|dir| {
        let mut files: Vec<PathBuf> = std::fs::read_dir(case.join(dir))
            .map(|entries| entries.map(|entry| entry.unwrap().path()).collect())
            .unwrap_or_default();
        files.retain(|path| path.is_file() && path.extension().is_some_and(|ext| ext == "json"));
        files.sort();
        files
            .iter()
            .map(|path| std::fs::read(path).unwrap())
            .collect()
    });
    let input = case.join(info["input"].as_str().unwrap());
    let report = v2::Options::new(&policy, context.as_deref()).and_then(|options| {
        if info["target"] == "record" {
            return Ok(v2::verify_record(&std::fs::read(&input).unwrap(), &options));
        }
        let input = if input.is_dir() {
            ContainerInput::Directory(input)
        } else {
            ContainerInput::Zip(std::fs::read(&input).unwrap())
        };
        v2::verify_container(&input, &options)
    });
    let expected = std::fs::read(case.join("expected.json")).ok();
    match (report, expected) {
        (Ok(report), Some(expected)) => {
            assert!(report.to_bytes() == expected, "{}", case.display());
            true
        }
        (Err(_), None) => {
            assert_eq!(info["exit_code"], 2, "{}", case.display());
            false
        }
        (got, _) => panic!("{}: {:?}", case.display(), got.map(|r| r.verdict())),
    }
}

#[test]
fn every_public_case_gives_the_expected_bytes() {
    assert_eq!(VERIFIER_VERSION, "2.0.0");
    let root = upstream().join("vectors-v2");
    let mut cases = Vec::new();
    for category in std::fs::read_dir(&root).unwrap() {
        let category = category.unwrap().path();
        if category.is_dir() {
            for case in std::fs::read_dir(category).unwrap() {
                let case = case.unwrap().path();
                if case.join("case.json").is_file() {
                    cases.push(case);
                }
            }
        }
    }
    assert_eq!(cases.len(), 662);
    let (next, reports) = (AtomicUsize::new(0), AtomicUsize::new(0));
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while let Some(case) = cases.get(next.fetch_add(1, Ordering::Relaxed)) {
                    reports.fetch_add(usize::from(check(case)), Ordering::Relaxed);
                }
            });
        }
    });
    // The other 12 are usage errors.
    assert_eq!(reports.into_inner(), 650);
}

/// The case that is above the work limit, with and without a history.
#[test]
fn a_work_limit_reached_with_history_is_its_own_reason() {
    let case = upstream().join("vectors-v2/container/work-limit");
    let info: Value =
        serde_json::from_slice(&std::fs::read(case.join("case.json")).unwrap()).unwrap();
    let input = case.join(info["input"].as_str().unwrap());
    let input = if input.is_dir() {
        ContainerInput::Directory(input)
    } else {
        ContainerInput::Zip(std::fs::read(&input).unwrap())
    };
    let policy = std::fs::read(case.join("policy.json")).unwrap();
    let records = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/weave2/first/records");
    let bytes = std::fs::read(
        std::fs::read_dir(records)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path(),
    )
    .unwrap();
    let history = ContextFile {
        hex: v2::digest::file_digest(&bytes)["sha384:".len()..].to_string(),
        bytes,
    };
    for (context, reason) in [
        (&[][..], RejectReason::Invalid),
        (&[history][..], RejectReason::WorkLimitWithContext),
    ] {
        let judged = judge(&input, &policy, context, &[]).unwrap();
        assert_eq!(
            judged.summary["container_errors"],
            serde_json::json!(["E_WORK_LIMIT"])
        );
        assert_eq!(judged.decision, Decision::Reject(reason));
    }
}
