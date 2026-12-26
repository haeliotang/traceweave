// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Traceweave cryptographic capability layer.
//!
//! Every algorithm name in the project's own Rust code lives here. Callers pick a [`Purpose`]
//! and a key; they never pick an algorithm, and neither can the bytes they receive: a decoder
//! reads a suite number only to compare it with [`policy`], and refuses what is not approved.
//!
//! Nothing here implements a primitive. AWS-LC (through aws-lc-rs) provides ML-DSA, ECDSA,
//! ML-KEM/X25519 inside TLS, AES-GCM, HKDF, SHA-2 and the random source; RustCrypto provides
//! Argon2id and SLH-DSA.

pub mod encoding;
pub mod envelope;
pub mod error;
pub mod hash;
pub mod kdf;
pub mod policy;
pub mod random;
pub mod recovery;
pub mod sign;
#[cfg(any(feature = "tls", feature = "tls-provider"))]
pub mod tls;

pub use error::CryptoError;
pub use policy::{KeyUsage, Purpose, Status, Suite};
pub use sign::{EcdsaBackend, KeyId, PublicKey, SigningKey};
