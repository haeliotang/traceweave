// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! J1 local gates on the J1a samples (ruling F3 乙: the samples are not in this repository).
//! Run with `cargo test --release --test j1 -- --ignored`; they fail when the samples are
//! missing. `J1_FIXTURES_DIR` overrides the default location.

mod common;

use std::collections::BTreeMap;
use std::time::Instant;

use common::*;
use hyphaweave_verify::ContainerInput;
use traceweave_weave_import::assess::{self, Decision, KeysetFile};
use traceweave_weave_import::intake;
use traceweave_weave_import::port::MemoryPort;
use traceweave_weave_import::store::{Store, VecAudit};
use traceweave_weave_import::{DEVICE_MAX_CONTAINER_BYTES, DEVICE_MAX_CONTAINER_ENTRIES};

fn owner() -> Vec<u8> {
    std::fs::read(j1().join("keyset/owner-declaration.json")).unwrap()
}

#[test]
#[ignore = "needs the J1a samples (J1_FIXTURES_DIR)"]
fn j1_directory_and_materialised_forms_give_identical_reports() {
    let keyset = vec![KeysetFile::content_addressed(owner())];
    let c1 = j1().join("container-1");
    let c2 = j1().join("container-2");
    let one = assess::verify(&ContainerInput::Directory(c1.clone()), &keyset, None).unwrap();
    let one_files = assess::verify(&ContainerInput::Files(tree(&c1)), &keyset, None).unwrap();
    assert_eq!(
        hyphaweave_verify::report_json::to_bytes(&one),
        hyphaweave_verify::report_json::to_bytes(&one_files)
    );
    let two = assess::verify(
        &ContainerInput::Directory(c2.clone()),
        &keyset,
        Some(ContainerInput::Directory(c1.clone())),
    )
    .unwrap();
    let two_files = assess::verify(
        &ContainerInput::Files(tree(&c2)),
        &keyset,
        Some(ContainerInput::Files(tree(&c1))),
    )
    .unwrap();
    assert_eq!(
        hyphaweave_verify::report_json::to_bytes(&two),
        hyphaweave_verify::report_json::to_bytes(&two_files)
    );
    assert_eq!(two.verdict.as_str(), "valid");
}

/// Gate 4: flip one bit (XOR 0x01) of every byte of every file of both samples and run the
/// verify-and-decide step in process. No flip may yield `valid` or be accepted.
#[test]
#[ignore = "needs the J1a samples (J1_FIXTURES_DIR); run in release"]
fn j1_every_byte_flip_is_refused() {
    let started = Instant::now();
    let mut base = Store::new(MemoryPort::new());
    let mut audit = VecAudit::default();
    seed_keyset(&mut base, &[owner()]);
    let c1 = j1().join("container-1");
    let accepted = base
        .import(
            &mut audit,
            intake::open(
                &c1,
                DEVICE_MAX_CONTAINER_BYTES,
                DEVICE_MAX_CONTAINER_ENTRIES,
            )
            .unwrap(),
            1,
        )
        .unwrap();
    assert_eq!(accepted.assessment.decision, Decision::Accept);
    let keyset = base.keyset().unwrap();

    let mut total = 0u64;
    let mut by_class: BTreeMap<String, u64> = BTreeMap::new();
    for (name, view_store) in [("container-1", None), ("container-2", Some(&base))] {
        let files = tree(&j1().join(name));
        let empty = Store::new(MemoryPort::new());
        let view: &Store<MemoryPort> = view_store.unwrap_or(&empty);
        let jobs: Vec<(String, usize)> = files
            .iter()
            .flat_map(|(path, bytes)| (0..bytes.len()).map(move |index| (path.clone(), index)))
            .collect();
        let results: Vec<(String, u64)> = std::thread::scope(|scope| {
            let chunks: Vec<&[(String, usize)]> = jobs.chunks(jobs.len().div_ceil(2)).collect();
            let handles: Vec<_> = chunks
                .into_iter()
                .map(|chunk| {
                    let files = &files;
                    let keyset = &keyset;
                    scope.spawn(move || {
                        let mut local: BTreeMap<String, u64> = BTreeMap::new();
                        for (path, index) in chunk {
                            let mut flipped = files.clone();
                            flipped.get_mut(path).unwrap()[*index] ^= 0x01;
                            let outcome =
                                assess::assess(&ContainerInput::Files(flipped), keyset, view, None)
                                    .unwrap();
                            let verdict = outcome.summary.verdict.clone();
                            assert_ne!(verdict, "valid", "{name}/{path} byte {index} stayed valid");
                            assert_ne!(
                                outcome.decision,
                                Decision::Accept,
                                "{name}/{path} byte {index}"
                            );
                            let mut codes: Vec<String> = outcome.summary.container_errors.clone();
                            codes.extend(outcome.summary.record_errors.keys().cloned());
                            codes.sort();
                            codes.dedup();
                            let class = format!(
                                "{name} {verdict} {} [{}]",
                                outcome.decision.as_str(),
                                codes.join(",")
                            );
                            *local.entry(class).or_default() += 1;
                        }
                        local.into_iter().collect::<Vec<_>>()
                    })
                })
                .collect();
            handles
                .into_iter()
                .flat_map(|handle| handle.join().unwrap())
                .collect()
        });
        for (class, count) in results {
            total += count;
            *by_class.entry(class).or_default() += count;
        }
    }
    println!(
        "byte flips: {total} in {:.1}s",
        started.elapsed().as_secs_f64()
    );
    for (class, count) in &by_class {
        println!("{count:6}  {class}");
    }
    assert!(total > 50_000, "suspiciously few flips: {total}");
}

/// Gate 3, last item: a stored container that is not container-2's predecessor, handed to H1
/// as `previous` (the CLI looks the predecessor up by digest and cannot be made to do this).
#[test]
#[ignore = "needs the J1a samples (J1_FIXTURES_DIR)"]
fn j1_wrong_previous_is_refused() {
    use traceweave_weave_import::assess::{StoreView, StoredEntry};
    use traceweave_weave_import::port::StoreError;

    struct Wrong {
        stored: Vec<StoredEntry>,
        previous: ContainerInput,
    }
    impl StoreView for Wrong {
        fn stored(&self) -> Result<Vec<StoredEntry>, StoreError> {
            Ok(self.stored.clone())
        }
        fn previous_input(&self, _digest: &str) -> Result<Option<ContainerInput>, StoreError> {
            Ok(Some(self.previous.clone()))
        }
    }
    let keyset = vec![KeysetFile::content_addressed(owner())];
    let c1 =
        assess::read_manifest_facts(&ContainerInput::Directory(j1().join("container-1"))).unwrap();
    let view = Wrong {
        stored: vec![StoredEntry {
            manifest_digest: J1_C1_DIGEST.to_string(),
            state: traceweave_weave_import::assess::EntryState::Accepted,
            origin_project: c1.origin_project.clone(),
            origin_instance: c1.origin_instance.clone(),
            previous_manifest_digest: None,
        }],
        // Another chain head: a Hyphaweave vector container, not container-1.
        previous: ContainerInput::Directory(vectors().join("container/l0-minimal/container")),
    };
    let outcome = assess::assess(
        &ContainerInput::Directory(j1().join("container-2")),
        &keyset,
        &view,
        None,
    )
    .unwrap();
    assert_eq!(outcome.summary.verdict, "invalid");
    assert_eq!(
        outcome.summary.container_errors,
        vec!["E_MANIFEST_CHAIN".to_string()]
    );
    assert_eq!(
        outcome.decision,
        Decision::Reject(traceweave_weave_import::assess::RejectReason::Invalid)
    );
    // The same with container-2 itself as its own "previous".
    let view = Wrong {
        stored: view.stored,
        previous: ContainerInput::Directory(j1().join("container-2")),
    };
    let outcome = assess::assess(
        &ContainerInput::Directory(j1().join("container-2")),
        &keyset,
        &view,
        None,
    )
    .unwrap();
    assert_eq!(
        outcome.summary.container_errors,
        vec!["E_MANIFEST_CHAIN".to_string()]
    );
}
