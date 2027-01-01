// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! One-way reader for retired passphrase containers. Only explicit migration commands call it.
//!
//! The caller parses the old file layout; the format name alone selects the derivation, so no
//! parameter is taken from the file. There is no writer.

use crate::error::{CryptoError, Result};
use aws_lc_rs::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use std::num::NonZeroU32;
use zeroize::Zeroizing;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LegacyFormat {
    /// Node state export, first form.
    Twpn1,
    /// Node state export, second form.
    Twpn2,
    /// Sealed handoff, first form.
    Twph2,
    /// Sealed handoff, second form.
    Twph3,
    /// Android memory archive, versions 1 to 3.
    Taos,
}

pub const SALT_LEN: usize = 16;
pub const NONCE_LEN: usize = 12;

fn derive(format: LegacyFormat, passphrase: &str, salt: &[u8; SALT_LEN]) -> Result<Zeroizing<[u8; 32]>> {
    let mut key = Zeroizing::new([0u8; 32]);
    let rounds = match format {
        LegacyFormat::Twpn1 => 100_000,
        LegacyFormat::Twph2 | LegacyFormat::Taos => 600_000,
        LegacyFormat::Twpn2 | LegacyFormat::Twph3 => {
            use argon2::{Algorithm, Argon2, Params, Version};
            let backend = |error: argon2::Error| CryptoError::Backend(format!("argon2id: {error}"));
            let params = Params::new(19_456, 2, 1, Some(32)).map_err(backend)?;
            Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
                .hash_password_into(passphrase.as_bytes(), salt, key.as_mut())
                .map_err(backend)?;
            return Ok(key);
        }
    };
    aws_lc_rs::pbkdf2::derive(
        aws_lc_rs::pbkdf2::PBKDF2_HMAC_SHA256,
        NonZeroU32::new(rounds).expect("not zero"),
        salt,
        passphrase.as_bytes(),
        key.as_mut(),
    );
    Ok(key)
}

/// These formats cannot tell a wrong passphrase from damage; both are `WrongKey`.
pub fn open(
    format: LegacyFormat,
    passphrase: &str,
    salt: &[u8; SALT_LEN],
    nonce: &[u8; NONCE_LEN],
    aad: &[u8],
    ciphertext: &[u8],
) -> Result<Zeroizing<Vec<u8>>> {
    if ciphertext.len() > crate::envelope::MAX_CONTENT {
        return Err(CryptoError::TooLarge);
    }
    let key = derive(format, passphrase, salt)?;
    let key = UnboundKey::new(&AES_256_GCM, key.as_ref()).map_err(|_| CryptoError::Backend("aes-gcm".to_string()))?;
    let mut data = Zeroizing::new(ciphertext.to_vec());
    let len = LessSafeKey::new(key)
        .open_in_place(Nonce::assume_unique_for_key(*nonce), Aad::from(aad), &mut data)
        .map_err(|_| CryptoError::WrongKey)?
        .len();
    data.truncate(len);
    Ok(data)
}
