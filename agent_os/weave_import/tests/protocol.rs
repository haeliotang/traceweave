// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! The commit protocol: recovery, the audit entry as commit point, duplicates, forms, and the
//! chain rules that need a store-layer double.

mod common;

use std::collections::BTreeMap;

use common::*;
use hyphaweave_verify::digest;
use hyphaweave_verify::ContainerInput;
use traceweave_weave_import::assess::{
    self, Decision, EntryState, KeysetFile, StoreView, StoredEntry,
};
use traceweave_weave_import::intake::{self, Received};
use traceweave_weave_import::port::{MemoryPort, StoreError, WeavePort};
use traceweave_weave_import::store::{AuditSink, Store, VecAudit, JOURNAL};
use traceweave_weave_import::{DEVICE_MAX_CONTAINER_BYTES, DEVICE_MAX_CONTAINER_ENTRIES};

fn received(path: &std::path::Path) -> Received {
    intake::open(
        path,
        DEVICE_MAX_CONTAINER_BYTES,
        DEVICE_MAX_CONTAINER_ENTRIES,
    )
    .unwrap()
}

fn human_keyset() -> Vec<Vec<u8>> {
    vec![std::fs::read(vectors().join("keys/keyset/key-declared-human-1.json")).unwrap()]
}

fn l0() -> std::path::PathBuf {
    vectors().join("container/l0-minimal/container")
}

/// Refuses every append: the commit point is never reached.
struct RefusingAudit;

impl AuditSink for RefusingAudit {
    fn next_seq(&self) -> u64 {
        1
    }
    fn payload_hash(&self, _seq: u64) -> Option<[u8; 32]> {
        None
    }
    fn append(&mut self, _payload: &[u8]) -> Result<u64, StoreError> {
        Err(StoreError("refused".to_string()))
    }
}

/// Appends durably, then reports a failure: as if the process died right after the commit
/// point.
struct AppendThenFail(VecAudit);

impl AuditSink for AppendThenFail {
    fn next_seq(&self) -> u64 {
        self.0.next_seq()
    }
    fn payload_hash(&self, seq: u64) -> Option<[u8; 32]> {
        self.0.payload_hash(seq)
    }
    fn append(&mut self, payload: &[u8]) -> Result<u64, StoreError> {
        self.0.append(payload)?;
        Err(StoreError("crashed after append".to_string()))
    }
}

#[test]
fn before_the_commit_point_nothing_is_kept() {
    let scratch = Scratch::new("refused");
    let (mut store, _) = fs_store(&scratch.path("store"));
    seed_keyset(&mut store, &human_keyset());
    let before = tree(&scratch.path("store"));
    let error = store
        .import(&mut RefusingAudit, received(&l0()), 1)
        .unwrap_err();
    assert!(error.to_string().contains("refused"));
    let after = tree(&scratch.path("store"));
    // Only the derived index may have been (re)written; no bundle, journal or temporary.
    let mut after_without_index = after.clone();
    after_without_index.remove("index.json");
    let mut before_without_index = before.clone();
    before_without_index.remove("index.json");
    assert_eq!(after_without_index, before_without_index);
    assert!(store.list().unwrap()["containers"]
        .as_array()
        .unwrap()
        .is_empty());
}

#[test]
fn after_the_commit_point_the_import_is_finished() {
    let scratch = Scratch::new("after-commit");
    let (mut store, _) = fs_store(&scratch.path("store"));
    seed_keyset(&mut store, &human_keyset());
    let mut audit = AppendThenFail(VecAudit::default());
    assert!(store.import(&mut audit, received(&l0()), 1).is_err());
    assert_eq!(audit.0.payloads.len(), 1);
    let listing = store.list().unwrap();
    assert_eq!(listing["containers"].as_array().unwrap().len(), 1);
    assert!(!scratch.path("store").join(JOURNAL).exists());
    let reference = &listing["audit_refs"][0]["audit"];
    assert_eq!(reference["seq"], 1);
    assert_eq!(
        digest::sha256(reference["payload"].as_str().unwrap().as_bytes()),
        audit.0.payload_hash(1).unwrap()
    );
}

#[test]
fn recovery_rolls_back_rolls_forward_and_cleans() {
    let scratch = Scratch::new("recovery");
    let root = scratch.path("store");
    let (mut store, mut audit) = fs_store(&root);
    // A staging-phase journal with a half-written staging directory.
    store
        .port_mut()
        .write_atomic(
            JOURNAL,
            br#"{"format":"traceweave-weave-journal/1","op":"x","phase":"staging","staging":".txn-x.partial"}"#,
        )
        .unwrap();
    store
        .port_mut()
        .write_file(".txn-x.partial/bundle/original/manifest.json", b"{}")
        .unwrap();
    store
        .port_mut()
        .write_atomic(".stray.partial", b"junk")
        .unwrap();
    let recovery = store.recover(&mut audit).unwrap();
    assert_eq!(recovery.rolled_back, 1);
    assert_eq!(recovery.residues_removed, 1);
    assert!(listing(&root).iter().all(|path| !path.starts_with('.')));

    // A committing journal whose audit entry exists: rolled forward.
    store
        .port_mut()
        .write_file(".txn-y.partial/thing.json", b"{\"a\":1}\n")
        .unwrap();
    let payload = "weave-test:forward";
    audit.append(payload.as_bytes()).unwrap();
    let journal = serde_json::json!({
        "format": "traceweave-weave-journal/1", "op": "y", "phase": "committing",
        "staging": ".txn-y.partial", "audit_seq": 1, "audit_payload": payload,
        "moves": [[".txn-y.partial/thing.json", "aborted/thing.json"]],
    });
    store
        .port_mut()
        .write_atomic(JOURNAL, journal.to_string().as_bytes())
        .unwrap();
    let recovery = store.recover(&mut audit).unwrap();
    assert_eq!(recovery.rolled_forward, 1);
    assert!(root.join("aborted/thing.json").is_file());
    std::fs::remove_file(root.join("aborted/thing.json")).unwrap();

    // A committing journal whose audit entry is absent: rolled back.
    store
        .port_mut()
        .write_file(".txn-z.partial/thing.json", b"{}")
        .unwrap();
    let journal = serde_json::json!({
        "format": "traceweave-weave-journal/1", "op": "z", "phase": "committing",
        "staging": ".txn-z.partial", "audit_seq": 2, "audit_payload": "weave-test:never",
        "moves": [[".txn-z.partial/thing.json", "aborted/other.json"]],
    });
    store
        .port_mut()
        .write_atomic(JOURNAL, journal.to_string().as_bytes())
        .unwrap();
    let recovery = store.recover(&mut audit).unwrap();
    assert_eq!(recovery.rolled_back, 1);
    assert!(!root.join("aborted/other.json").exists());
    assert_eq!(audit.payloads.len(), 1);

    // A committed journal whose staging vanished: an abort entry records it.
    let payload = "weave-test:lost";
    audit.append(payload.as_bytes()).unwrap();
    let journal = serde_json::json!({
        "format": "traceweave-weave-journal/1", "op": "w", "phase": "committing",
        "staging": ".txn-w.partial", "audit_seq": 2, "audit_payload": payload,
        "moves": [[".txn-w.partial/thing.json", "containers/nowhere"]],
    });
    store
        .port_mut()
        .write_atomic(JOURNAL, journal.to_string().as_bytes())
        .unwrap();
    let recovery = store.recover(&mut audit).unwrap();
    assert_eq!(recovery.aborted, 1);
    assert_eq!(audit.payloads.len(), 3);
    assert!(String::from_utf8_lossy(&audit.payloads[2]).starts_with("weave-txn-aborted:"));
    assert!(root.join("aborted/2.json").is_file());
}

#[test]
fn same_container_twice_and_in_both_forms_is_one_container() {
    let scratch = Scratch::new("duplicate");
    let (mut store, mut audit) = fs_store(&scratch.path("store"));
    seed_keyset(&mut store, &human_keyset());
    let first = store.import(&mut audit, received(&l0()), 1).unwrap();
    assert_eq!(first.assessment.decision, Decision::Accept);
    let tree_after_first = tree(&scratch.path("store"));
    let again = store.import(&mut audit, received(&l0()), 2).unwrap();
    assert_eq!(
        again.assessment.decision,
        Decision::Duplicate(EntryState::Accepted)
    );
    assert_eq!(again.audit_seq, None);
    let zip = stored_zip(&tree(&l0()));
    let zipped = scratch.path("l0.zip");
    std::fs::write(&zipped, &zip).unwrap();
    let as_zip = store.import(&mut audit, received(&zipped), 3).unwrap();
    assert_eq!(
        as_zip.assessment.decision,
        Decision::Duplicate(EntryState::Accepted)
    );
    assert_eq!(as_zip.assessment.report.verdict.as_str(), "valid");
    assert_eq!(tree(&scratch.path("store")), tree_after_first);
    assert_eq!(audit.payloads.len(), 1);
}

#[test]
fn directory_files_and_zip_inputs_agree() {
    // Directory vs Files: byte-identical reports. Zip: identical except the input identity.
    let keyset: Vec<KeysetFile> = human_keyset()
        .into_iter()
        .map(KeysetFile::content_addressed)
        .collect();
    for case in [
        "l0-minimal",
        "unknown-top-level-entry",
        "self-attested-root-untrusted",
    ] {
        let dir = vectors().join("container").join(case).join("container");
        let files: BTreeMap<String, Vec<u8>> = tree(&dir);
        let directory =
            assess::verify(&ContainerInput::Directory(dir.clone()), &keyset, None).unwrap();
        let materialised =
            assess::verify(&ContainerInput::Files(files.clone()), &keyset, None).unwrap();
        assert_eq!(
            hyphaweave_verify::report_json::to_bytes(&directory),
            hyphaweave_verify::report_json::to_bytes(&materialised),
            "{case}"
        );
        let zipped =
            assess::verify(&ContainerInput::Zip(stored_zip(&files)), &keyset, None).unwrap();
        let mut right = zipped.clone();
        right.input = directory.input.clone();
        assert_eq!(directory, right, "{case}");
    }
}

/// A store-layer double: the real store plus extra accepted entries that are not real
/// containers. Used only for the fork rule, which needs two signed successors of one
/// predecessor (see the report: this case does not go through real containers here).
struct WithExtra<'a, P: WeavePort> {
    inner: &'a Store<P>,
    extra: Vec<StoredEntry>,
}

impl<P: WeavePort> StoreView for WithExtra<'_, P> {
    fn stored(&self) -> Result<Vec<StoredEntry>, StoreError> {
        let mut entries = self.inner.stored()?;
        entries.extend(self.extra.iter().cloned());
        Ok(entries)
    }
    fn previous_input(&self, digest: &str) -> Result<Option<ContainerInput>, StoreError> {
        self.inner.previous_input(digest)
    }
}

#[test]
fn chain_rules_on_the_previous_vector_pair() {
    let base = vectors().join("container/previous-device-key-target-context");
    let scratch = Scratch::new("chain");
    let (mut store, mut audit) = fs_store(&scratch.path("store"));
    seed_keyset(&mut store, &human_keyset());

    // Successor before predecessor: rejected (F6-1 甲), nothing kept but the report.
    let early = store
        .import(&mut audit, received(&base.join("container")), 1)
        .unwrap();
    assert_eq!(
        early.assessment.decision,
        Decision::Reject(assess::RejectReason::PredecessorMissing)
    );
    let first = store
        .import(&mut audit, received(&base.join("previous-container")), 2)
        .unwrap();
    assert_eq!(first.assessment.decision, Decision::Accept);
    assert!(!first.assessment.chain.new_chain_head);
    let second = store
        .import(&mut audit, received(&base.join("container")), 3)
        .unwrap();
    assert_eq!(second.assessment.decision, Decision::Accept);
    assert!(second.assessment.chain.predecessor_linked);
    assert!(second.assessment.chain.fork_with.is_empty());
    assert!(second
        .assessment
        .summary
        .limitations
        .contains(&"L_PREVIOUS_CONTENT_UNVERIFIED".to_string()));

    // Fork (double): another accepted container already names the same predecessor.
    let facts = second.assessment.facts.clone().unwrap();
    let view = WithExtra {
        inner: &store,
        extra: vec![StoredEntry {
            manifest_digest: format!("sha256:{}", "ab".repeat(32)),
            state: EntryState::Accepted,
            origin_project: facts.origin_project.clone(),
            origin_instance: facts.origin_instance.clone(),
            previous_manifest_digest: facts.previous_manifest_digest.clone(),
        }],
    };
    let keyset = store.keyset().unwrap();
    let input = ContainerInput::Directory(base.join("container"));
    let forked = assess::assess(&input, &keyset, &view, Some(&facts.manifest_digest)).unwrap();
    assert_eq!(forked.decision, Decision::Accept);
    assert_eq!(
        forked.chain.fork_with,
        vec![format!("sha256:{}", "ab".repeat(32))]
    );

    // New chain head for a known origin (double): an accepted container of the same origin
    // exists and this one has no predecessor.
    let view = WithExtra {
        inner: &store,
        extra: vec![StoredEntry {
            manifest_digest: format!("sha256:{}", "cd".repeat(32)),
            state: EntryState::Accepted,
            origin_project: facts.origin_project.clone(),
            origin_instance: facts.origin_instance.clone(),
            previous_manifest_digest: None,
        }],
    };
    let head_input = ContainerInput::Directory(base.join("previous-container"));
    let head = assess::assess(
        &head_input,
        &keyset,
        &view,
        first.assessment.manifest_digest(),
    )
    .unwrap();
    assert!(head.chain.new_chain_head);
    assert_eq!(head.decision, Decision::Accept);
}

#[test]
fn memory_double_runs_the_same_protocol() {
    let mut store = Store::new(MemoryPort::new());
    let mut audit = VecAudit::default();
    seed_keyset(&mut store, &human_keyset());
    let outcome = store.import(&mut audit, received(&l0()), 1).unwrap();
    assert_eq!(outcome.assessment.decision, Decision::Accept);
    let stored_at = outcome.stored_at.unwrap();
    for (path, bytes) in tree(&l0()) {
        assert_eq!(
            store
                .port()
                .read(&format!("{stored_at}/original/{path}"), 1 << 20)
                .unwrap()
                .unwrap(),
            bytes
        );
    }
    assert!(store.port().files.keys().all(|path| !path.starts_with('.')));
    let outcome = store.reverify(&mut audit, None, false, 2).unwrap();
    assert!(outcome[0].reproduced());
    let _ = Received::Zip(Vec::new()).form();
}
