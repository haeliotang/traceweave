// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! One error type. Messages never contain key material or plaintext.

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CryptoError {
    /// The operating system could not supply randomness. The operation did not happen.
    RandomUnavailable,
    /// The suite number is not in the registry.
    UnknownSuite(u16),
    /// The suite is known, but policy does not allow it for this use.
    SuiteNotAllowed(u16),
    /// The key was made for a different job.
    WrongKeyUsage,
    /// Wrong length, trailing bytes, bad magic or a non-canonical encoding.
    Malformed(&'static str),
    /// At least one component signature did not verify. Which one is not reported.
    BadSignature,
    /// Wrong passphrase or wrong key.
    WrongKey,
    /// The key is right but the data was changed.
    Corrupted,
    TooLarge,
    /// A key-store or library call failed.
    Backend(String),
}

impl std::fmt::Display for CryptoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::RandomUnavailable => write!(f, "random source unavailable; nothing was done"),
            Self::UnknownSuite(id) => write!(f, "unknown cryptographic suite 0x{id:04x}"),
            Self::SuiteNotAllowed(id) => write!(f, "cryptographic suite 0x{id:04x} is not allowed here"),
            Self::WrongKeyUsage => write!(f, "this key may not be used for this purpose"),
            Self::Malformed(what) => write!(f, "malformed {what}"),
            Self::BadSignature => write!(f, "signature does not verify"),
            Self::WrongKey => write!(f, "wrong passphrase or key"),
            Self::Corrupted => write!(f, "data failed authentication"),
            Self::TooLarge => write!(f, "input exceeds the size limit"),
            Self::Backend(what) => write!(f, "cryptographic backend: {what}"),
        }
    }
}

impl std::error::Error for CryptoError {}

pub type Result<T> = std::result::Result<T, CryptoError>;
