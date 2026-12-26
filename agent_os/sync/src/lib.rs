// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Phone sync and pairing, protocol 2 (`security/CRYPTO-ARCHITECTURE.md`, section 6).
//!
//! Blocking TCP with deadlines, inside the TLS channel of `traceweave_crypto`. This crate names
//! no algorithm and makes no cryptographic decision of its own.

pub mod channel;
pub mod discovery;
pub mod error;
pub mod frame;
pub mod jni_bridge;
pub mod listener;
pub mod pairing;
pub mod sync;

pub use error::{Class, Error, Result};

/// One frame may not exceed 1 MiB.
pub const MAX_FRAME_BYTES: usize = 1 << 20;
/// One session may not exceed 8 MiB, both directions together.
pub const MAX_SESSION_BYTES: usize = 8 << 20;
/// One session may not exceed 10,000 frames.
pub const MAX_SESSION_FRAMES: usize = 10_000;
