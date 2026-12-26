// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Key derivation: Argon2id for anything a person types, HKDF for keys that are already strong.

use crate::error::{CryptoError, Result};
use zeroize::Zeroizing;

pub type Secret<const N: usize> = Zeroizing<[u8; N]>;

/// Approved Argon2id settings. Files store the number, never the raw parameters, so a crafted
/// file cannot ask for weak settings or for all of the machine's memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PassphraseProfile {
    /// RFC 9106 second recommended option: 64 MiB, 3 passes, 4 lanes. Phones and nodes.
    Interactive = 1,
}

impl PassphraseProfile {
    pub fn from_byte(value: u8) -> Result<Self> {
        match value {
            1 => Ok(Self::Interactive),
            _ => Err(CryptoError::Malformed("key derivation profile")),
        }
    }
    fn costs(self) -> (u32, u32, u32) {
        match self {
            Self::Interactive => (64 * 1024, 3, 4),
        }
    }
}

pub const SALT_LEN: usize = 32;

/// Shortest passphrase accepted when sealing. Opening has no minimum.
pub const MIN_PASSPHRASE_CHARS: usize = 12;

pub fn require_passphrase_strength(passphrase: &str) -> Result<()> {
    if passphrase.chars().count() < MIN_PASSPHRASE_CHARS {
        return Err(CryptoError::Malformed("passphrase: use at least 12 characters"));
    }
    Ok(())
}

pub fn passphrase(profile: PassphraseProfile, secret: &[u8], salt: &[u8; SALT_LEN]) -> Result<Secret<32>> {
    use argon2::{Algorithm, Argon2, Params, Version};
    let (memory, passes, lanes) = profile.costs();
    let backend = |error: argon2::Error| CryptoError::Backend(format!("argon2id: {error}"));
    let params = Params::new(memory, passes, lanes, Some(32)).map_err(backend)?;
    let mut out = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(secret, salt, out.as_mut())
        .map_err(backend)?;
    Ok(out)
}

/// HKDF-SHA384. `label` separates the uses of one input key.
pub fn expand<const N: usize>(ikm: &[u8], salt: &[u8], label: &str, context: &[u8]) -> Result<Secret<N>> {
    use aws_lc_rs::hkdf::{KeyType, Salt, HKDF_SHA384};
    struct Len(usize);
    impl KeyType for Len {
        fn len(&self) -> usize {
            self.0
        }
    }
    let failed = |_| CryptoError::Backend("hkdf".to_string());
    let mut out = Zeroizing::new([0u8; N]);
    let info = [&(label.len() as u32).to_be_bytes(), label.as_bytes(), context];
    Salt::new(HKDF_SHA384, salt)
        .extract(ikm)
        .expand(&info, Len(N))
        .map_err(failed)?
        .fill(out.as_mut())
        .map_err(failed)?;
    Ok(out)
}
