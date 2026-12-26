// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Identity in the canonical state envelope: version migration, revocation enforcement, and
//! recovery that keeps history but drops authority.

mod support;

use std::collections::BTreeMap;
use support::{owner, request, Owner};
use traceweave_portable::legacy::migrate_state;
use traceweave_portable::{recover_state, Clock, StateError, SubstrateState, Version, STATE_FORMAT_VERSION};

fn version(actor: &str, counter: u64, value: &str) -> Version {
    Version {
        clock: Clock(BTreeMap::from([(actor.to_string(), counter)])),
        value: Some(value.to_string()),
    }
}

fn state_with_identity() -> (SubstrateState, Owner) {
    let (owner, mut book) = owner();
    book.enroll(&owner.identity, request("phone-1", 7), 10).unwrap();
    let mut state = SubstrateState::new();
    state.set_identity(book);
    state.merge_memory_from_device("phone-1", "mem-1", &[version("phone-1", 1, "holiday plan")]).unwrap();
    (state, owner)
}

#[test]
fn identity_book_travels_in_the_canonical_envelope() {
    let (state, _) = state_with_identity();
    let bytes = state.canonical_bytes().unwrap();
    let restored = SubstrateState::from_bytes(&bytes).unwrap();
    assert_eq!(restored.identity, state.identity);
    assert_eq!(restored.canonical_bytes().unwrap(), bytes);
    assert!(!String::from_utf8(bytes).unwrap().is_empty());
}

#[test]
fn recovery_keeps_identity_and_records_but_drops_authority() {
    let (mut state, _) = state_with_identity();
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
    let restored = SubstrateState::from_bytes(&bytes).unwrap();
    assert!(restored.is_tombstoned("mem-1"));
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

/// Format 1 let a revoked device add records by dating them before the revocation.
#[test]
fn a_revoked_device_contributes_nothing_more() {
    let (mut state, owner) = state_with_identity();
    state.merge_memory_from_device("phone-1", "mem-2", &[version("phone-1", 2, "note")]).unwrap();
    state.identity.as_mut().unwrap().revoke(&owner.identity, "phone-1", "lost", 20).unwrap();
    for device in ["phone-1", "unknown"] {
        assert_eq!(
            state.merge_memory_from_device(device, "mem-3", &[version("phone-1", 3, "late edit")]),
            Err(StateError::UntrustedDevice(device.into()))
        );
    }
    assert_eq!(state.live_memory_count(), 2, "what it contributed before stays");
}

#[test]
fn a_state_with_a_forged_identity_log_does_not_decode() {
    let (state, _) = state_with_identity();
    let text = String::from_utf8(state.canonical_bytes().unwrap()).unwrap();
    let forged = text.replacen("\"device_id\":\"phone-1\"", "\"device_id\":\"phone-2\"", 1);
    assert_ne!(text, forged);
    assert!(matches!(SubstrateState::from_bytes(forged.as_bytes()), Err(StateError::Encoding(_))));
}

#[test]
fn old_versions_are_read_only_on_request_and_lose_their_authority() {
    let old = r#"{"version":5,"memories":{"mem-1":[{"clock":{"android":1},"value":"kept"}]},"tasks":{"task-1":{"task_id":"task-1","goal":"go on","status":"active","steps":[{"index":0,"capability":"file.write","scope":"note.md","status":"pending","evidence":[],"payload":"do it"}],"effects":{},"updated_at":0,"needs_authorization":false}},"grants":[{"agent_id":"a","task_id":"task-1","capability":"file.write","scope":"note.md","expires_at":9,"revoked":false}],"policies":{"strict_synthesis":true},"identity":{"version":1,"roots":[],"devices":{}},"audit":{"entries":[]}}"#;
    assert_eq!(SubstrateState::from_bytes(old.as_bytes()), Err(StateError::UnsupportedVersion(5)));
    let migrated = migrate_state(old.as_bytes()).unwrap();
    assert_eq!((migrated.from_version, migrated.grants_dropped, migrated.identity_dropped), (5, 1, true));
    let state = migrated.state;
    assert_eq!(state.live_memory_count(), 1);
    assert_eq!(state.policies.get("strict_synthesis"), Some(&true));
    assert_eq!(state.tasks["task-1"].steps[0].payload.as_deref(), Some("do it"));
    assert!(state.tasks["task-1"].needs_authorization);
    assert!(state.grants.is_empty() && state.identity.is_none());
    assert_eq!(state.audit.len(), 1);
    assert!(state.audit.verify());
    assert_eq!(SubstrateState::from_bytes(&state.canonical_bytes().unwrap()).unwrap(), state);
}

#[test]
fn every_old_version_migrates_and_no_other_does() {
    // Literals written by earlier releases, including the Java exporter.
    for version in 1..=5 {
        let old = format!(r#"{{"version":{version},"memories":{{}},"tasks":{{}},"grants":[],"audit":{{"entries":[]}}}}"#);
        assert_eq!(migrate_state(old.as_bytes()).unwrap().from_version, version);
        assert_eq!(SubstrateState::from_bytes(old.as_bytes()), Err(StateError::UnsupportedVersion(version)));
    }
    let current = SubstrateState::new().canonical_bytes().unwrap();
    assert_eq!(migrate_state(&current), Err(StateError::UnsupportedVersion(STATE_FORMAT_VERSION)));
    let broken = r#"{"version":5,"memories":{},"tasks":{},"grants":[],"audit":{"entries":[{"seq":2,"prev_hash":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"payload_hash":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"hash":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0]}]}}"#;
    assert!(matches!(migrate_state(broken.as_bytes()), Err(StateError::Invalid(_))));
}
