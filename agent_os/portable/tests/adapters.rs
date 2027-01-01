// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Adapter parity: two different host adapters, one logical state, one canonical envelope.

use std::collections::BTreeMap;
use traceweave_portable::{
    AuditChain, CheckpointStep, Clock, EffectOutcome, Grant, StateStorePort,
    StepStatus, SubstrateState, TaskCheckpoint, Version,
};

/// A macOS-like adapter: state kept in memory during the process.
struct MemoryStore {
    bytes: Option<Vec<u8>>,
}

impl StateStorePort for MemoryStore {
    fn load_state(&self) -> Result<Option<Vec<u8>>, String> {
        Ok(self.bytes.clone())
    }

    fn save_state(&mut self, canonical_bytes: &[u8]) -> Result<(), String> {
        self.bytes = Some(canonical_bytes.to_vec());
        Ok(())
    }
}

/// A Linux reference-node-like adapter: state kept in a single file-like slot.
struct FileStore {
    contents: Vec<u8>,
}

impl StateStorePort for FileStore {
    fn load_state(&self) -> Result<Option<Vec<u8>>, String> {
        Ok((!self.contents.is_empty()).then(|| self.contents.clone()))
    }

    fn save_state(&mut self, canonical_bytes: &[u8]) -> Result<(), String> {
        self.contents = canonical_bytes.to_vec();
        Ok(())
    }
}

fn sample_state(grants: &[Grant]) -> SubstrateState {
    let mut state = SubstrateState::new();
    state
        .merge_memory(
            "mem-1",
            &[Version {
                clock: Clock(BTreeMap::from([("android".to_string(), 1)])),
                value: Some("holiday plan".to_string()),
            }],
        )
        .unwrap();

    let mut checkpoint = TaskCheckpoint::new(
        "task-1",
        "book the train",
        vec![CheckpointStep {
            index: 0,
            capability: "calendar".into(),
            scope: "write".into(),
            status: StepStatus::Pending,
            evidence: vec!["sha256:abc".into()],
            payload: None,
        }],
    );
    checkpoint.begin_effect("op-1", "calendar", "write", 10).unwrap();
    checkpoint.finish_effect("op-1", EffectOutcome::Succeeded, 11).unwrap();
    state.put_task(checkpoint).unwrap();

    for grant in grants {
        state.add_grant(grant.clone());
    }

    let mut audit = AuditChain::new();
    audit.append(b"task-created");
    audit.append(b"effect-completed");
    state.audit = audit;
    state
}

fn grant(agent: &str) -> Grant {
    Grant {
        agent_id: agent.into(),
        task_id: "task-1".into(),
        capability: "calendar".into(),
        scope: "write".into(),
        expires_at: 1_000,
        revoked: false,
    }
}

#[test]
fn two_adapters_produce_the_same_canonical_state() {
    // The adapters insert grants in a different order, as separate installations would.
    let first = sample_state(&[grant("agent-b"), grant("agent-a")]);
    let second = sample_state(&[grant("agent-a"), grant("agent-b")]);

    let mut memory = MemoryStore { bytes: None };
    memory.save_state(&first.canonical_bytes().unwrap()).unwrap();

    let mut file = FileStore { contents: Vec::new() };
    file.save_state(&second.canonical_bytes().unwrap()).unwrap();

    assert_eq!(memory.load_state().unwrap(), file.load_state().unwrap());

    let restored = SubstrateState::from_bytes(&memory.load_state().unwrap().unwrap()).unwrap();
    assert_eq!(restored.canonical_bytes().unwrap(), memory.load_state().unwrap().unwrap());
    assert!(restored.audit.verify());
}
