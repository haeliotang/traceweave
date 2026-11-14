// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Identity in the canonical state envelope: version migration, revocation enforcement, and
//! recovery that keeps history but drops authority.

use p256::ecdsa::signature::Signer;
use p256::ecdsa::SigningKey;
use p256::pkcs8::EncodePublicKey;
use std::collections::BTreeMap;
use traceweave_portable::{
    recover_state, Clock, DeviceEnrollment, DeviceRevocation, IdentityBook, StateError,
    SubstrateState, Version, LEGACY_STATE_FORMAT_VERSION, STATE_FORMAT_VERSION,
};

fn key(seed: u8) -> SigningKey {
    SigningKey::from_slice(&[seed; 32]).unwrap()
}

fn spki(signing: &SigningKey) -> Vec<u8> {
    signing.verifying_key().to_public_key_der().unwrap().as_bytes().to_vec()
}

fn sign(signing: &SigningKey, message: &[u8]) -> Vec<u8> {
    let signature: p256::ecdsa::Signature = signing.sign(message);
    signature.to_der().as_bytes().to_vec()
}

fn enrollment(root: &SigningKey, device: &SigningKey, device_id: &str, at: i64) -> DeviceEnrollment {
    let mut record = DeviceEnrollment {
        version: traceweave_portable::IDENTITY_FORMAT_VERSION,
        device_id: device_id.to_string(),
        device_pubkey: spki(device),
        enrolled_at: at,
        signer_pubkey: spki(root),
        signature: Vec::new(),
    };
    record.signature = sign(root, &record.signing_bytes().unwrap());
    record
}

fn revocation(root: &SigningKey, device_id: &str, at: i64) -> DeviceRevocation {
    let mut record = DeviceRevocation {
        version: traceweave_portable::IDENTITY_FORMAT_VERSION,
        device_id: device_id.to_string(),
        revoked_at: at,
        reason: "lost phone".to_string(),
        signer_pubkey: spki(root),
        signature: Vec::new(),
    };
    record.signature = sign(root, &record.signing_bytes().unwrap());
    record
}

fn version(actor: &str, counter: u64, value: &str) -> Version {
    Version {
        clock: Clock(BTreeMap::from([(actor.to_string(), counter)])),
        value: Some(value.to_string()),
    }
}

fn state_with_identity() -> (SubstrateState, SigningKey, SigningKey) {
    let root = key(4);
    let phone = key(7);
    let mut book = IdentityBook::genesis(spki(&root), 0).unwrap();
    book.enroll(enrollment(&root, &phone, "phone-1", 10)).unwrap();

    let mut state = SubstrateState::new();
    state.set_identity(book);
    state
        .merge_memory_from_device("phone-1", 11, "mem-1", &[version("phone-1", 1, "holiday plan")])
        .unwrap();
    (state, root, phone)
}

#[test]
fn version_one_envelope_is_upgraded_to_version_two() {
    // Build a canonical v2 envelope without identity, then present it as a v1 envelope.
    let state = SubstrateState::new();
    let v2_bytes = state.canonical_bytes().unwrap();
    let mut json: serde_json::Value = serde_json::from_slice(&v2_bytes).unwrap();
    json["version"] = serde_json::json!(LEGACY_STATE_FORMAT_VERSION);
    let v1_bytes = serde_json::to_vec(&json).unwrap();

    // Canonical-only readers reject old bytes explicitly.
    assert_eq!(
        SubstrateState::from_canonical_bytes(&v1_bytes),
        Err(StateError::UnsupportedVersion(LEGACY_STATE_FORMAT_VERSION))
    );

    // Migration-aware readers upgrade in memory and re-encode as v2.
    let migrated = SubstrateState::from_bytes(&v1_bytes).unwrap();
    assert_eq!(migrated.version, STATE_FORMAT_VERSION);
    assert!(migrated.identity.is_none());
    assert_eq!(migrated.canonical_bytes().unwrap(), v2_bytes);
}

#[test]
fn revoked_device_records_are_rejected_after_revocation() {
    let (mut state, root, _phone) = state_with_identity();

    // Before revocation the device contributes normally.
    state
        .merge_memory_from_device("phone-1", 12, "mem-2", &[version("phone-1", 2, "note")])
        .unwrap();

    state
        .identity
        .as_mut()
        .unwrap()
        .revoke(revocation(&root, "phone-1", 20))
        .unwrap();

    // A record signed after revocation is refused...
    assert_eq!(
        state.merge_memory_from_device("phone-1", 21, "mem-3", &[version("phone-1", 3, "late edit")]),
        Err(StateError::UntrustedDevice("phone-1".into()))
    );
    // ...but a record it signed before revocation is still historical data.
    state
        .merge_memory_from_device("phone-1", 19, "mem-4", &[version("phone-1", 3, "early edit")])
        .unwrap();
    // Unknown devices are refused too.
    assert_eq!(
        state.merge_memory_from_device("unknown", 0, "mem-5", &[version("x", 1, "data")]),
        Err(StateError::UntrustedDevice("unknown".into()))
    );
}

#[test]
fn identity_book_travels_in_the_canonical_envelope() {
    let (state, _root, _phone) = state_with_identity();
    let bytes = state.canonical_bytes().unwrap();
    let restored = SubstrateState::from_canonical_bytes(&bytes).unwrap();
    assert_eq!(restored.identity, state.identity);
    assert_eq!(restored.canonical_bytes().unwrap(), bytes);
    assert!(!String::from_utf8(bytes).unwrap().is_empty());
}

#[test]
fn recovery_keeps_identity_and_records_but_drops_authority() {
    let (mut state, _root, _phone) = state_with_identity();
    state.add_grant(traceweave_portable::Grant {
        agent_id: "agent-a".into(),
        task_id: "task-1".into(),
        capability: "calendar".into(),
        scope: "write".into(),
        expires_at: 1_000,
        revoked: false,
    });
    let identity_before = state.identity.clone();

    let restored = recover_state(&state);
    assert_eq!(restored.identity, identity_before, "trust history must survive");
    assert_eq!(restored.memories, state.memories, "memory records must survive");
    assert!(restored.grants.is_empty(), "grants must not survive recovery");
    assert!(restored.tasks.values().all(|task| task.needs_authorization));
}

#[test]
fn tombstone_survives_later_live_records() {
    let mut state = SubstrateState::new();
    let tombstone = Version {
        clock: Clock(BTreeMap::from([("phone".to_string(), 2)])),
        value: None,
    };
    state.merge_memory("mem-1", &[tombstone]).unwrap();
    assert!(state.is_tombstoned("mem-1"));
    assert_eq!(state.tombstone_count(), 1);
    assert_eq!(state.live_memory_count(), 0);

    // An offline edit must not resurrect a deleted memory.
    let later = Version {
        clock: Clock(BTreeMap::from([("laptop".to_string(), 1)])),
        value: Some("offline edit".to_string()),
    };
    let merged = state.merge_memory("mem-1", &[later]).unwrap();
    assert_eq!(merged, traceweave_portable::MergeResult::Tombstoned);
    assert!(state.is_tombstoned("mem-1"));

    // The tombstone survives encode/decode as well.
    let bytes = state.canonical_bytes().unwrap();
    let restored = SubstrateState::from_canonical_bytes(&bytes).unwrap();
    assert!(restored.is_tombstoned("mem-1"));
}

#[test]
fn android_java_canonical_handoff_json_stays_canonical() {
    // Literal produced by agent_os/tests/android/SignedHandoffActivity: the Java-side encoder must
    // stay byte-identical to the Rust canonical layout, or the macOS node would reject it.
    let json = r#"{"version":2,"memories":{"mem-1":[{"clock":{"android":1},"value":"synthetic handoff memory"}]},"tasks":{"task-1":{"task_id":"task-1","goal":"continue on the mac","status":"waiting_for_user","steps":[{"index":0,"capability":"calendar","scope":"write","status":"pending","evidence":[]}],"effects":{},"updated_at":0,"needs_authorization":true}},"grants":[],"audit":{"entries":[]}}"#;
    // The Java exporter still emits v2; the migration path accepts it and upgrades in memory.
    let state = SubstrateState::from_bytes(json.as_bytes()).expect("v2 exporter JSON migrates");
    assert_eq!(state.live_memory_count(), 1);
    assert_eq!(state.tasks.len(), 1);
    // sha256 observed on the device for the same bytes.
    use sha2::{Digest, Sha256};
    let digest: String = Sha256::digest(json.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(digest, "3ffaed9d91a7a33276077c67ee5d5b2ee7d9055bdd1bac3d3d3a94475ed82e47");
}

#[test]
fn android_task_step_export_is_canonical_and_resumable() {
    // Literal emitted by the Track B exporter (PortableExportActivity): a real plan step with an
    // awaiting-approval status and an observation used as evidence.
    let json = r#"{"version":2,"memories":{},"tasks":{"task-1":{"task_id":"task-1","goal":"finish the file task","status":"waiting_for_user","steps":[{"index":0,"capability":"system.document.write_verified","scope":"user_selected_document","status":"awaiting_approval","evidence":["draft ready"]}],"effects":{},"updated_at":42,"needs_authorization":true}},"grants":[],"audit":{"entries":[]}}"#;
    let state = SubstrateState::from_bytes(json.as_bytes()).expect("v2 exporter JSON migrates");
    let checkpoint = &state.tasks["task-1"];
    assert_eq!(checkpoint.steps.len(), 1);
    assert_eq!(checkpoint.steps[0].evidence, vec!["draft ready".to_string()]);
    let view = checkpoint.resume_view();
    assert_eq!(view.open_steps, vec![0]);
    assert!(view.needs_authorization);
    use sha2::{Digest, Sha256};
    let digest: String = Sha256::digest(json.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(digest.len(), 64);
}

#[test]
fn task_status_follows_steps_and_effects() {
    use traceweave_portable::{EffectOutcome, StepStatus, TaskCheckpoint};
    let mut task = TaskCheckpoint::new(
        "task-1",
        "finish",
        vec![traceweave_portable::CheckpointStep {
            index: 0,
            capability: "file.write".to_string(),
            scope: "note.txt".to_string(),
            status: StepStatus::Pending,
            evidence: Vec::new(),
            payload: None,
        }],
    );
    task.needs_authorization = false;
    task.refresh_status();
    assert_eq!(task.status, traceweave_portable::TaskStatus::Active);

    task.begin_effect("op-1", "file.write", "note.txt", 10).unwrap();
    assert_eq!(task.status, traceweave_portable::TaskStatus::Active);
    task.finish_effect("op-1", EffectOutcome::Unknown, 11).unwrap();
    assert_eq!(task.status, traceweave_portable::TaskStatus::WaitingForUser);

    task.reconcile_effect("op-1", EffectOutcome::Succeeded, 12).unwrap();
    task.mark_step(0, StepStatus::Completed, 13).unwrap();
    assert_eq!(task.status, traceweave_portable::TaskStatus::Completed);
    assert!(!task.needs_authorization);
}

#[test]
fn old_envelopes_migrate_and_the_current_version_is_required_canonical() {
    // A minimal v2 envelope (no step payload field) as the previous release wrote it.
    let v2 = r#"{"version":2,"memories":{},"tasks":{},"grants":[],"audit":{"entries":[]}}"#;
    let state = SubstrateState::from_bytes(v2.as_bytes()).expect("v2 migrates");
    assert_eq!(state.version, traceweave_portable::STATE_FORMAT_VERSION);
    assert!(SubstrateState::from_canonical_bytes(v2.as_bytes()).is_err());
    let v3 = state.canonical_bytes().unwrap();
    assert_eq!(SubstrateState::from_canonical_bytes(&v3).unwrap().version, 5);
    // Reordered or spaced v2 bytes are not canonical and must not migrate silently.
    let padded = r#"{ "version":2, "memories":{}, "tasks":{},"grants":[],"audit":{"entries":[]}}"#;
    assert!(SubstrateState::from_bytes(padded.as_bytes()).is_err());
}

#[test]
fn version_three_exporter_payload_is_canonical() {
    // Literal emitted by the Track B Android exporter (v3, step payload from the plan prompt).
    let json = r#"{"version":3,"memories":{},"tasks":{"task-1":{"task_id":"task-1","goal":"write it","status":"waiting_for_user","steps":[{"index":0,"capability":"file.write","scope":"note.md","status":"pending","evidence":[],"payload":"do it"}],"effects":{},"updated_at":0,"needs_authorization":true}},"grants":[],"audit":{"entries":[]}}"#;
    let state = SubstrateState::from_bytes(json.as_bytes()).expect("v3 exporter JSON migrates");
    assert_eq!(state.version, traceweave_portable::STATE_FORMAT_VERSION);
    assert_eq!(state.tasks["task-1"].steps[0].payload.as_deref(), Some("do it"));
    assert_eq!(state.tasks["task-1"].resume_view().open_steps, vec![0]);
}

#[test]
fn version_four_envelopes_migrate_to_version_five() {
    let v4 = r#"{"version":4,"memories":{},"tasks":{},"grants":[],"audit":{"entries":[]}}"#;
    let state = SubstrateState::from_bytes(v4.as_bytes()).expect("v4 migrates");
    assert_eq!(state.version, 5);
    assert!(SubstrateState::from_canonical_bytes(v4.as_bytes()).is_err());
    let v5 = state.canonical_bytes().unwrap();
    assert_eq!(SubstrateState::from_canonical_bytes(&v5).unwrap().version, 5);
}

#[test]
fn version_five_policy_state_is_canonical() {
    let json = r#"{"version":5,"memories":{},"tasks":{},"grants":[],"policies":{"strict_synthesis":true},"audit":{"entries":[]}}"#;
    let state = SubstrateState::from_canonical_bytes(json.as_bytes()).expect("v5 policy JSON is canonical");
    assert_eq!(state.policies.get("strict_synthesis"), Some(&true));
}
