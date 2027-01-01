// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Randomness from AWS-LC's generator. A failure stops the operation; there is no fallback.

use crate::error::{CryptoError, Result};

#[cfg(feature = "rng-fault-injection")]
thread_local! {
    /// Test-only: the number of calls that still succeed on this thread.
    pub static CALLS_LEFT: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
}

pub fn fill(buffer: &mut [u8]) -> Result<()> {
    #[cfg(feature = "rng-fault-injection")]
    if let Some(left) = CALLS_LEFT.get() {
        CALLS_LEFT.set(Some(left.checked_sub(1).ok_or(CryptoError::RandomUnavailable)?));
    }
    aws_lc_rs::rand::fill(buffer).map_err(|_| CryptoError::RandomUnavailable)
}

pub fn bytes<const N: usize>() -> Result<[u8; N]> {
    let mut buffer = [0u8; N];
    fill(&mut buffer)?;
    Ok(buffer)
}
