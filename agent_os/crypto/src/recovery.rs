// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Recovery codes: 256 random bits a person writes down, with a checksum.
//!
//! The code is always generated, never chosen. A chosen secret can be guessed offline by anyone
//! who has the recovery public key; 256 random bits cannot, so no salt or stretching is needed.

use crate::error::{CryptoError, Result};
use crate::policy::KeyUsage;
use crate::sign::SigningKey;
use crate::{hash, random};
use zeroize::Zeroizing;

/// Crockford base32: no I, L, O or U.
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const PREFIX: &str = "TWR1";
const CHECK_BYTES: usize = 3;
/// 35 bytes are exactly 56 symbols.
const SYMBOLS: usize = 56;

pub struct RecoveryCode(Zeroizing<[u8; 32]>);

impl RecoveryCode {
    pub fn generate() -> Result<Self> {
        Ok(Self(Zeroizing::new(random::bytes()?)))
    }

    fn check(&self) -> [u8; CHECK_BYTES] {
        let digest = hash::labelled("traceweave/recovery-code/check/v1", &[self.0.as_ref()]);
        digest[..CHECK_BYTES].try_into().expect("three bytes")
    }

    /// `TWR1-XXXX-…`, fourteen groups of four.
    pub fn to_text(&self) -> Zeroizing<String> {
        let mut text = Zeroizing::new(String::from(PREFIX));
        let (mut bits, mut held) = (0u32, 0u32);
        let mut count = 0;
        for byte in self.0.iter().chain(&self.check()) {
            bits = bits << 8 | u32::from(*byte);
            held += 8;
            while held >= 5 {
                held -= 5;
                if count % 4 == 0 {
                    text.push('-');
                }
                text.push(ALPHABET[(bits >> held & 31) as usize] as char);
                count += 1;
            }
        }
        text
    }

    /// Accepts lower case, spaces, and the usual misreadings (O for 0, I or L for 1).
    pub fn parse(text: &str) -> Result<Self> {
        let bad = || CryptoError::Malformed("recovery code");
        let compact: Zeroizing<String> = Zeroizing::new(
            text.chars().filter(|c| !c.is_whitespace() && *c != '-').map(|c| c.to_ascii_uppercase()).collect(),
        );
        let symbols = compact.strip_prefix(PREFIX).ok_or_else(bad)?;
        if symbols.len() != SYMBOLS {
            return Err(bad());
        }
        let mut bytes = Zeroizing::new(Vec::with_capacity(35));
        let (mut bits, mut held) = (0u32, 0u32);
        for symbol in symbols.bytes() {
            let symbol = match symbol {
                b'O' => b'0',
                b'I' | b'L' => b'1',
                other => other,
            };
            let value = ALPHABET.iter().position(|known| *known == symbol).ok_or_else(bad)?;
            bits = bits << 5 | value as u32;
            held += 5;
            if held >= 8 {
                held -= 8;
                bytes.push((bits >> held) as u8);
            }
        }
        let code = Self(Zeroizing::new(bytes[..32].try_into().map_err(|_| bad())?));
        if hash::equal(&code.check(), &bytes[32..]) { Ok(code) } else { Err(bad()) }
    }

    /// The recovery key this code stands for.
    pub fn signing_key(&self) -> Result<SigningKey> {
        SigningKey::derive(KeyUsage::Recovery, &self.0, "traceweave/recovery-key/v1")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_round_trips_and_misreadings_are_forgiven() {
        for _ in 0..50 {
            let code = RecoveryCode::generate().unwrap();
            let text = code.to_text();
            assert_eq!(text.len(), 4 + 14 * 5);
            let sloppy = text.to_lowercase().replace('0', "o").replace('1', "l").replace('-', " ").replace("twrl", "twr1");
            assert_eq!(*RecoveryCode::parse(&sloppy).unwrap().0, *code.0);
        }
    }

    #[test]
    fn typing_errors_are_caught() {
        let text = RecoveryCode::generate().unwrap().to_text().to_string();
        let mut undetected = 0;
        for position in 5..text.len() {
            let mut bytes = text.clone().into_bytes();
            if bytes[position] == b'-' { continue }
            bytes[position] = if bytes[position] == b'7' { b'8' } else { b'7' };
            undetected += u32::from(RecoveryCode::parse(std::str::from_utf8(&bytes).unwrap()).is_ok());
        }
        assert_eq!(undetected, 0);
        for bad in ["", "TWR1", "my dog's name", &text[..text.len() - 1], &format!("{text}0")] {
            assert!(RecoveryCode::parse(bad).is_err());
        }
    }
}
