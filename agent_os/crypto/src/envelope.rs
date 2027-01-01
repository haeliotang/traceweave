// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Sealed envelopes.
//!
//! ```text
//! "TWEV" | version 1 | suite u16 | profile u8 | purpose | context | salt 32 | check 32
//!        | wrap nonce 12 | wrapped data key 48 | data nonce 12 | ciphertext
//! ```
//!
//! A random data key encrypts the content; the passphrase or key-store key only wraps that data
//! key. Every byte before a ciphertext is authenticated with it, so the version, suite, purpose
//! and context cannot be changed. `check` commits the envelope to one wrapping key: AES-GCM alone
//! lets a crafted file open under several passphrases.

use crate::encoding::{Reader, Writer};
use crate::error::{CryptoError, Result};
use crate::kdf::{self, PassphraseProfile, Secret, SALT_LEN};
use crate::policy::{approved, Kind, Purpose, Suite, ENV_KEY, ENV_PASSPHRASE};
use crate::{hash, random};
use aws_lc_rs::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use zeroize::Zeroizing;

pub const MAGIC: &[u8; 4] = b"TWEV";
const VERSION: u8 = 1;
const NONCE: usize = 12;
const TAG: usize = 16;
const MAX_LABEL: usize = 255;
/// Largest content one envelope may carry.
pub const MAX_CONTENT: usize = 64 * 1024 * 1024;

/// What unlocks an envelope.
#[derive(Clone, Copy)]
pub enum Unlock<'a> {
    Passphrase(&'a str),
    /// 256 random bits from a key store. Never a password.
    Key(&'a [u8; 32]),
}

impl Unlock<'_> {
    fn suite(&self) -> &'static Suite {
        match self {
            Self::Passphrase(_) => &ENV_PASSPHRASE,
            Self::Key(_) => &ENV_KEY,
        }
    }

    /// The wrapping key and the public check value.
    fn derive(&self, profile: Option<PassphraseProfile>, salt: &[u8; SALT_LEN]) -> Result<(Secret<32>, Secret<32>)> {
        let stretched = match (self, profile) {
            (Self::Passphrase(secret), Some(profile)) => kdf::passphrase(profile, secret.as_bytes(), salt)?,
            (Self::Key(key), None) => Zeroizing::new(**key),
            _ => return Err(CryptoError::Malformed("envelope")),
        };
        Ok((
            kdf::expand(stretched.as_ref(), salt, "traceweave/envelope/wrap/v1", b"")?,
            kdf::expand(stretched.as_ref(), salt, "traceweave/envelope/check/v1", b"")?,
        ))
    }
}

pub fn is_envelope(bytes: &[u8]) -> bool {
    bytes.starts_with(MAGIC)
}

fn cipher(key: &[u8; 32]) -> Result<LessSafeKey> {
    let key = UnboundKey::new(&AES_256_GCM, key).map_err(|_| CryptoError::Backend("aes-gcm".to_string()))?;
    Ok(LessSafeKey::new(key))
}

fn seal_in_place(key: &[u8; 32], nonce: [u8; NONCE], aad: &[u8], data: &mut Vec<u8>) -> Result<()> {
    cipher(key)?
        .seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(aad), data)
        .map_err(|_| CryptoError::Backend("aes-gcm".to_string()))
}

/// Plaintext, or an error and nothing else.
fn open(key: &[u8; 32], nonce: [u8; NONCE], aad: &[u8], ciphertext: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    let mut data = Zeroizing::new(ciphertext.to_vec());
    let len = cipher(key)?
        .open_in_place(Nonce::assume_unique_for_key(nonce), Aad::from(aad), &mut data)
        .map_err(|_| CryptoError::Corrupted)?
        .len();
    data.truncate(len);
    Ok(data)
}

pub fn seal(unlock: Unlock<'_>, purpose: Purpose, context: &[u8], content: &[u8]) -> Result<Vec<u8>> {
    purpose.require_sealing()?;
    if content.len() > MAX_CONTENT || context.len() > MAX_LABEL {
        return Err(CryptoError::TooLarge);
    }
    let profile = match unlock {
        Unlock::Passphrase(passphrase) => {
            kdf::require_passphrase_strength(passphrase)?;
            Some(PassphraseProfile::Interactive)
        }
        Unlock::Key(_) => None,
    };
    // All randomness first: if the source fails, nothing has been written.
    let salt = random::bytes::<SALT_LEN>()?;
    let data_key: Secret<32> = Zeroizing::new(random::bytes()?);
    let wrap_nonce = random::bytes::<NONCE>()?;
    let data_nonce = random::bytes::<NONCE>()?;

    let (wrap_key, check) = unlock.derive(profile, &salt)?;
    let mut out = Writer::new()
        .raw(MAGIC)
        .u8(VERSION)
        .u16(unlock.suite().id)
        .u8(profile.map_or(0, |profile| profile as u8))
        .field(purpose.context().as_bytes())
        .field(context)
        .raw(&salt)
        .raw(check.as_ref())
        .raw(&wrap_nonce)
        .finish();
    let mut wrapped = data_key.to_vec();
    seal_in_place(&wrap_key, wrap_nonce, &out, &mut wrapped)?;
    out.extend_from_slice(&wrapped);
    out.extend_from_slice(&data_nonce);
    let mut body = Vec::with_capacity(content.len() + TAG);
    body.extend_from_slice(content);
    seal_in_place(&data_key, data_nonce, &out, &mut body)?;
    out.extend_from_slice(&body);
    Ok(out)
}

/// Open an envelope that must have exactly this purpose and context. Nothing is returned unless
/// every check passes.
pub fn unseal(unlock: Unlock<'_>, purpose: Purpose, context: &[u8], envelope: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    purpose.require_sealing()?;
    let mut reader = Reader::new(envelope, "envelope");
    reader.expect(MAGIC)?;
    if reader.u8()? != VERSION {
        return Err(CryptoError::Malformed("envelope version"));
    }
    let suite = approved(reader.u16()?, Kind::Envelope)?;
    if suite != unlock.suite() {
        return Err(CryptoError::SuiteNotAllowed(suite.id));
    }
    let profile = match reader.u8()? {
        0 => None,
        value => Some(PassphraseProfile::from_byte(value)?),
    };
    if reader.field(MAX_LABEL)? != purpose.context().as_bytes() || reader.field(MAX_LABEL)? != context {
        return Err(CryptoError::Malformed("envelope purpose"));
    }
    let salt = reader.array::<SALT_LEN>()?;
    let check = reader.array::<32>()?;
    let wrap_nonce = reader.array::<NONCE>()?;
    let wrap_aad = &envelope[..envelope.len() - reader.remaining()];
    let wrapped = reader.raw(32 + TAG)?;
    let data_nonce = reader.array::<NONCE>()?;
    let data_aad = &envelope[..envelope.len() - reader.remaining()];
    if !(TAG..=MAX_CONTENT + TAG).contains(&reader.remaining()) {
        return Err(CryptoError::Malformed("envelope"));
    }
    let body = reader.raw(reader.remaining())?;

    let (wrap_key, expected) = unlock.derive(profile, &salt)?;
    if !hash::equal(expected.as_ref(), &check) {
        return Err(CryptoError::WrongKey);
    }
    let data_key = open(&wrap_key, wrap_nonce, wrap_aad, wrapped)?;
    let data_key: &[u8; 32] = data_key.as_slice().try_into().map_err(|_| CryptoError::Corrupted)?;
    open(data_key, data_nonce, data_aad, body)
}

/// Change the passphrase or key. The content is sealed again under a new data key, so the old
/// passphrase opens only old copies.
pub fn rewrap(from: Unlock<'_>, to: Unlock<'_>, purpose: Purpose, context: &[u8], envelope: &[u8]) -> Result<Vec<u8>> {
    let content = unseal(from, purpose, context, envelope)?;
    seal(to, purpose, context, &content)
}
