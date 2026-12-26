// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Adapter ports.
//!
//! These traits are the only place where the substrate touches a host. Android, macOS and a
//! test double implement the same ports; no Android type may leak into the modules above.
//! Keys are not a port here: a host key store implements `traceweave_crypto::EcdsaBackend`.

/// Durable storage for the canonical state envelope. The adapter stores bytes; it cannot
/// reinterpret them.
pub trait StateStorePort {
    fn load_state(&self) -> Result<Option<Vec<u8>>, String>;
    fn save_state(&mut self, canonical_bytes: &[u8]) -> Result<(), String>;
}

/// Anchor storage for the audit head. A device adapter may use hardware; a test double or a
/// headless node may use a file. The substrate only consumes the returned receipt.
pub trait AuditAnchorPort {
    fn anchor_audit_head(&mut self, chain_len: u64, head_hash: [u8; 32]) -> Result<String, String>;
}
