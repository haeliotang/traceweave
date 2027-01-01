// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Envelopes: what is authenticated, what is refused, and what happens when randomness fails.

use traceweave_crypto::envelope::{is_envelope, rewrap, seal, unseal, Unlock};
use traceweave_crypto::policy::purpose;
use traceweave_crypto::CryptoError;

const PASS: &str = "correct horse battery";
const KEY: Unlock<'static> = Unlock::Key(&[9; 32]);

#[test]
fn round_trips() {
    for unlock in [Unlock::Passphrase(PASS), KEY] {
        for content in [&b""[..], b"x", &[7u8; 100_000]] {
            let sealed = seal(unlock, purpose::SEALED_STATE, b"node-1", content).unwrap();
            assert!(is_envelope(&sealed));
            assert_eq!(unseal(unlock, purpose::SEALED_STATE, b"node-1", &sealed).unwrap().as_slice(), content);
        }
    }
}

#[test]
fn every_byte_is_authenticated() {
    let sealed = seal(KEY, purpose::SEALED_STATE, b"ctx", b"some content").unwrap();
    for position in 0..sealed.len() {
        for bit in [0x01, 0x80] {
            let mut changed = sealed.clone();
            changed[position] ^= bit;
            assert!(unseal(KEY, purpose::SEALED_STATE, b"ctx", &changed).is_err(), "byte {position}");
        }
    }
    for len in 0..sealed.len() {
        assert!(unseal(KEY, purpose::SEALED_STATE, b"ctx", &sealed[..len]).is_err());
    }
    assert!(unseal(KEY, purpose::SEALED_STATE, b"ctx", &[&sealed[..], b"!"].concat()).is_err());
}

#[test]
fn purpose_context_and_kind_of_key_must_match() {
    let sealed = seal(KEY, purpose::SEALED_STATE, b"a", b"content").unwrap();
    assert!(unseal(KEY, purpose::SEALED_HANDOFF, b"a", &sealed).is_err());
    assert!(unseal(KEY, purpose::SEALED_STATE, b"b", &sealed).is_err());
    assert_eq!(unseal(Unlock::Key(&[8; 32]), purpose::SEALED_STATE, b"a", &sealed), Err(CryptoError::WrongKey));
    assert_eq!(unseal(Unlock::Passphrase(PASS), purpose::SEALED_STATE, b"a", &sealed), Err(CryptoError::SuiteNotAllowed(0x0202)));
    assert_eq!(seal(KEY, purpose::HANDOFF, b"", b""), Err(CryptoError::WrongKeyUsage));
}

#[test]
fn wrong_passphrase_differs_from_damage() {
    let sealed = seal(Unlock::Passphrase(PASS), purpose::SEALED_STATE, b"", b"content").unwrap();
    let wrong = Unlock::Passphrase("correct horse batterx");
    assert_eq!(unseal(wrong, purpose::SEALED_STATE, b"", &sealed), Err(CryptoError::WrongKey));
    let mut damaged = sealed;
    *damaged.last_mut().unwrap() ^= 1;
    assert_eq!(unseal(Unlock::Passphrase(PASS), purpose::SEALED_STATE, b"", &damaged), Err(CryptoError::Corrupted));
}

#[test]
fn weak_settings_from_a_file_are_refused() {
    assert!(seal(Unlock::Passphrase("short"), purpose::SEALED_STATE, b"", b"").is_err());
    let sealed = seal(Unlock::Passphrase(PASS), purpose::SEALED_STATE, b"", b"content").unwrap();
    let open = |bytes: &[u8]| unseal(Unlock::Passphrase(PASS), purpose::SEALED_STATE, b"", bytes).unwrap_err();
    let mut profile = sealed.clone();
    profile[7] = 3; // no such cost profile
    assert_eq!(open(&profile), CryptoError::Malformed("key derivation profile"));
    profile[7] = 0; // no stretching at all
    assert_eq!(open(&profile), CryptoError::Malformed("envelope"));
    let mut old = sealed;
    old[5..7].copy_from_slice(&0x0002u16.to_be_bytes()); // PBKDF2
    assert_eq!(open(&old), CryptoError::SuiteNotAllowed(2));
}

#[test]
fn nothing_repeats_between_two_seals_of_the_same_content() {
    let seal = || seal(KEY, purpose::SEALED_STATE, b"", &[0; 64]).unwrap();
    let (first, second) = (seal(), seal());
    let start = 4 + 1 + 2 + 1 + 4 + purpose::SEALED_STATE.context().len() + 4;
    // Salt, check, nonce, wrapped key, nonce, body.
    let mut at = start;
    for len in [32, 32, 12, 48, 12, 80] {
        assert_ne!(first[at..at + len], second[at..at + len]);
        at += len;
    }
    assert_eq!(at, first.len());
}

#[test]
fn rewrap_changes_the_key_and_keeps_the_content() {
    let sealed = seal(KEY, purpose::SEALED_STATE, b"c", b"content").unwrap();
    let new = Unlock::Passphrase(PASS);
    let moved = rewrap(KEY, new, purpose::SEALED_STATE, b"c", &sealed).unwrap();
    assert_eq!(unseal(new, purpose::SEALED_STATE, b"c", &moved).unwrap().as_slice(), b"content");
    assert!(unseal(KEY, purpose::SEALED_STATE, b"c", &moved).is_err());
}

#[cfg(feature = "rng-fault-injection")]
#[test]
fn a_failing_random_source_stops_sealing_signing_and_key_generation() {
    use traceweave_crypto::{policy::KeyUsage, random::CALLS_LEFT, SigningKey};
    for allowed in 0..4 {
        CALLS_LEFT.set(Some(allowed));
        assert_eq!(seal(KEY, purpose::SEALED_STATE, b"", b"secret"), Err(CryptoError::RandomUnavailable));
    }
    CALLS_LEFT.set(Some(4));
    assert!(seal(KEY, purpose::SEALED_STATE, b"", b"secret").is_ok());
    CALLS_LEFT.set(Some(0));
    assert_eq!(SigningKey::generate_secret(KeyUsage::Device).unwrap_err(), CryptoError::RandomUnavailable);
    CALLS_LEFT.set(Some(1));
    let secret = SigningKey::generate_secret(KeyUsage::Recovery).unwrap();
    let recovery = SigningKey::from_secret(KeyUsage::Recovery, &secret).unwrap();
    assert_eq!(recovery.sign(purpose::IDENTITY_RECOVERY, b"m"), Err(CryptoError::RandomUnavailable));
    CALLS_LEFT.set(None);
}
