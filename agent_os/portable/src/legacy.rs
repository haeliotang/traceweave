// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! One-way reader for state versions 1 to 5.
//!
//! Those states trusted P-256 alone and stored devices without the signatures that enrolled
//! them, so nothing in them can prove who may do what. Content is kept: memories, tasks, policies
//! and the audit chain. Authority is not: the old identity book and all grants are dropped, and
//! every task waits for a new authorization. There is no writer for these versions.

use crate::audit::AuditChain;
use crate::checkpoint::TaskCheckpoint;
use crate::record::Version;
use crate::state::{StateError, SubstrateState, MAX_STATE_BYTES, STATE_FORMAT_VERSION};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OldState {
    version: u16,
    memories: BTreeMap<String, Vec<Version>>,
    tasks: BTreeMap<String, TaskCheckpoint>,
    #[serde(default)]
    grants: Vec<serde_json::Value>,
    #[serde(default)]
    policies: BTreeMap<String, bool>,
    #[serde(default)]
    identity: Option<serde_json::Value>,
    audit: AuditChain,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Migrated {
    pub state: SubstrateState,
    pub from_version: u16,
    pub grants_dropped: usize,
    /// Whether the old state had an identity book, now void. Its devices must be enrolled again.
    pub identity_dropped: bool,
}

pub fn migrate_state(bytes: &[u8]) -> Result<Migrated, StateError> {
    if bytes.len() > MAX_STATE_BYTES {
        return Err(StateError::TooLarge);
    }
    let old: OldState = serde_json::from_slice(bytes).map_err(|error| StateError::Encoding(error.to_string()))?;
    if !(1..=5).contains(&old.version) {
        return Err(StateError::UnsupportedVersion(old.version));
    }
    // Everything that is kept must be understood completely: a field this reader does not know, at
    // any depth, would otherwise be lost without a word.
    let encoding = |error: serde_json::Error| StateError::Encoding(error.to_string());
    let raw: serde_json::Value = serde_json::from_slice(bytes).map_err(encoding)?;
    let kept = serde_json::json!({ "memories": old.memories, "tasks": old.tasks, "audit": old.audit });
    if ["memories", "tasks", "audit"].iter().any(|part| raw[part] != kept[part]) {
        return Err(StateError::NonCanonical);
    }
    if !old.audit.verify() {
        return Err(StateError::Invalid("audit chain does not verify".to_string()));
    }
    let mut state = SubstrateState {
        version: STATE_FORMAT_VERSION,
        memories: old.memories,
        tasks: old.tasks,
        grants: Vec::new(),
        policies: old.policies,
        identity: None,
        audit: old.audit,
    };
    for task in state.tasks.values_mut() {
        task.needs_authorization = true;
    }
    state.validate()?;
    let source = traceweave_crypto::encoding::hex(&traceweave_crypto::hash::sha384(bytes));
    state.audit.append(format!("state-migrated:v{}:v{STATE_FORMAT_VERSION}:{source}", old.version).as_bytes());
    Ok(Migrated {
        state,
        from_version: old.version,
        grants_dropped: old.grants.len(),
        identity_dropped: old.identity.is_some(),
    })
}
