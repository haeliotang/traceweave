// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Deterministic mutation of everything this crate decodes. No input may cause a panic, and no
//! changed input may be accepted. `TRACEWEAVE_FUZZ_ROUNDS` multiplies the number of cases.

use std::cell::Cell;
use traceweave_crypto::envelope::{seal, unseal, Unlock};
use traceweave_crypto::policy::{purpose, KeyUsage};
use traceweave_crypto::recovery::RecoveryCode;
use traceweave_crypto::{CryptoError, PublicKey, SigningKey};

/// SplitMix64: small, and the same on every machine.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit.max(1) as u64) as usize
    }
}

fn rounds(base: usize) -> usize {
    let factor = std::env::var("TRACEWEAVE_FUZZ_ROUNDS").map_or(1, |text| text.parse().expect("a number"));
    base * factor
}

/// One changed copy of `original`. Never equal to it.
fn mutate(dice: &mut Dice, original: &[u8]) -> Vec<u8> {
    loop {
        let mut bytes = original.to_vec();
        for _ in 0..=dice.below(3) {
            let len = bytes.len();
            // Half of the edits hit the first 80 bytes, where headers and lengths are.
            let at = if dice.below(2) == 0 { dice.below(len.min(80)) } else { dice.below(len) };
            match dice.below(8) {
                0 | 1 if len > 0 => bytes[at] ^= 1 << dice.below(8),
                2 if len > 0 => bytes[at] = [0, 1, 0x7f, 0x80, 0xff][dice.below(5)],
                3 => bytes.truncate(at),
                4 => bytes.extend((0..=dice.below(64)).map(|i| i as u8)),
                5 if len > 0 => drop(bytes.drain(at..(at + 1 + dice.below(40)).min(len))),
                6 if len > 4 => {
                    // A length field with an extreme value.
                    let value = [0u32, 1, 0xff, 0xffff, 0x7fff_ffff, u32::MAX][dice.below(6)];
                    let at = at.min(len - 4);
                    bytes[at..at + 4].copy_from_slice(&value.to_be_bytes());
                }
                _ if len > 0 => {
                    let from = dice.below(len);
                    let piece = bytes[from..(from + 1 + dice.below(32)).min(len)].to_vec();
                    bytes.splice(at..at, piece);
                }
                _ => {}
            }
        }
        if bytes != original {
            return bytes;
        }
    }
}

fn key(usage: KeyUsage) -> SigningKey {
    SigningKey::from_secret(usage, &SigningKey::generate_secret(usage).unwrap()).unwrap()
}

#[test]
fn public_keys() {
    let mut dice = Dice(1);
    for usage in [KeyUsage::Device, KeyUsage::Recovery] {
        let original = key(usage);
        let encoded = original.public().encode();
        for _ in 0..rounds(20_000) {
            let bytes = mutate(&mut dice, encoded);
            // Other bytes can be another valid key. They must never be this key, and never a
            // second spelling of a key.
            if let Ok(other) = PublicKey::decode(&bytes) {
                assert_eq!(other.encode(), bytes);
                assert_ne!(other.id(), original.public().id());
                assert_eq!(bytes.len(), encoded.len());
            }
        }
        for len in 0..encoded.len() {
            assert!(PublicKey::decode(&encoded[..len]).is_err(), "length {len}");
        }
    }
}

#[test]
fn a_signature_never_verifies_under_a_changed_key() {
    let mut dice = Dice(2);
    let original = key(KeyUsage::Device);
    let signature = original.sign(purpose::HANDOFF, b"message").unwrap();
    let encoded = original.public().encode();
    let mut parsed = 0;
    for _ in 0..rounds(3_000) {
        let mut bytes = encoded.to_vec();
        // Only the ML-DSA half: any 1952 bytes there parse, so the check is up to `verify`.
        bytes[3 + dice.below(1952)] ^= 1 << dice.below(8);
        if let Ok(other) = PublicKey::decode(&bytes) {
            parsed += 1;
            assert!(other.verify(purpose::HANDOFF, b"message", &signature).is_err());
        }
    }
    assert!(parsed > 0, "the test must reach the verifier");
}

#[test]
fn composite_signatures() {
    let mut dice = Dice(3);
    let device = key(KeyUsage::Device);
    let signature = device.sign(purpose::HANDOFF, b"message").unwrap();
    for _ in 0..rounds(10_000) {
        let bytes = mutate(&mut dice, &signature);
        assert!(device.public().verify(purpose::HANDOFF, b"message", &bytes).is_err());
    }
    // Every single bit of the header and of the DER part, where encodings could be ambiguous.
    for byte in (0..2).chain(2 + 3309..signature.len()) {
        for bit in 0..8 {
            let mut bytes = signature.clone();
            bytes[byte] ^= 1 << bit;
            assert!(device.public().verify(purpose::HANDOFF, b"message", &bytes).is_err(), "byte {byte} bit {bit}");
        }
    }
}

#[test]
fn recovery_signatures() {
    let mut dice = Dice(4);
    let recovery = key(KeyUsage::Recovery);
    let signature = recovery.sign(purpose::IDENTITY_RECOVERY, b"message").unwrap();
    for _ in 0..rounds(1_000) {
        let bytes = mutate(&mut dice, &signature);
        assert!(recovery.public().verify(purpose::IDENTITY_RECOVERY, b"message", &bytes).is_err());
    }
}

#[test]
fn envelopes() {
    let mut dice = Dice(5);
    let secret = [7u8; 32];
    let open = |bytes: &[u8]| unseal(Unlock::Key(&secret), purpose::SEALED_STATE, b"context", bytes);
    for content in [&b""[..], &[1u8; 300]] {
        let sealed = seal(Unlock::Key(&secret), purpose::SEALED_STATE, b"context", content).unwrap();
        for _ in 0..rounds(20_000) {
            assert!(open(&mutate(&mut dice, &sealed)).is_err());
        }
        for len in 0..sealed.len() {
            assert!(open(&sealed[..len]).is_err(), "length {len}");
        }
        for byte in 0..sealed.len() {
            let mut bytes = sealed.clone();
            bytes[byte] ^= 0x10;
            assert!(open(&bytes).is_err(), "byte {byte}");
        }
        assert_eq!(open(&sealed).unwrap().as_slice(), content);
    }
}

/// A header can be refused before the slow key derivation runs, so most cases are cheap.
#[test]
fn passphrase_envelopes() {
    let mut dice = Dice(6);
    let unlock = Unlock::Passphrase("a test passphrase");
    let sealed = seal(unlock, purpose::SEALED_ARCHIVE, b"context", b"content").unwrap();
    // magic, version, suite, profile, two length-prefixed labels
    let header = 4 + 1 + 2 + 1 + 4 + purpose::SEALED_ARCHIVE.context().len() + 4 + 7;
    for _ in 0..rounds(20_000) {
        let mut bytes = sealed.clone();
        bytes[dice.below(header)] ^= 1 << dice.below(8);
        let error = unseal(unlock, purpose::SEALED_ARCHIVE, b"context", &bytes).unwrap_err();
        assert!(!matches!(error, CryptoError::WrongKey | CryptoError::Corrupted), "refused before the key derivation: {error}");
    }
    for _ in 0..rounds(12) {
        let mut bytes = sealed.clone();
        bytes[header + dice.below(sealed.len() - header)] ^= 1 << dice.below(8);
        assert!(unseal(unlock, purpose::SEALED_ARCHIVE, b"context", &bytes).is_err());
    }
}

#[test]
fn recovery_codes() {
    let mut dice = Dice(7);
    let code = RecoveryCode::generate().unwrap();
    let text = code.to_text();
    let canonical = |text: &str| -> String {
        text.chars()
            .filter(|c| !c.is_whitespace() && *c != '-')
            .map(|c| match c.to_ascii_uppercase() {
                'O' => '0',
                'I' | 'L' => '1',
                other => other,
            })
            .collect()
    };
    let collisions = Cell::new(0);
    for _ in 0..rounds(50_000) {
        let bytes = mutate(&mut dice, text.as_bytes());
        let changed = String::from_utf8_lossy(&bytes);
        if let Ok(parsed) = RecoveryCode::parse(&changed) {
            // Accepted only as another spelling of the same code, or by a 2^-24 checksum hit.
            if *parsed.to_text() != *text {
                collisions.set(collisions.get() + 1);
            } else {
                // The prefix is not covered by the misreading rules.
                assert_eq!(canonical(&changed)[4..], canonical(&text)[4..]);
            }
        }
    }
    assert!(collisions.get() <= 1, "{} wrong codes accepted", collisions.get());
    for junk in ["TWR1é", "TWR1-\u{0130}", "\u{0}", "ＴＷＲ１"] {
        assert!(RecoveryCode::parse(junk).is_err());
    }
}

#[cfg(feature = "tls")]
#[test]
fn device_certificates() {
    use rustls::pki_types::CertificateDer;
    use traceweave_crypto::tls;

    /// Takes the certificate out of a real handshake: the crate does not hand it out.
    #[derive(Debug)]
    struct Anyone;
    impl tls::PeerPolicy for Anyone {
        fn allow(&self, _: &PublicKey) -> Result<(), String> {
            Ok(())
        }
    }
    let (alice, bob) = (key(KeyUsage::Device), key(KeyUsage::Device));
    let client = tls::client_config(&alice, std::sync::Arc::new(Anyone)).unwrap();
    let server = tls::server_config(&bob, std::sync::Arc::new(Anyone)).unwrap();
    let mut c = rustls::ClientConnection::new(client, "traceweave".try_into().unwrap()).unwrap();
    let mut s = rustls::ServerConnection::new(server).unwrap();
    while s.is_handshaking() || c.is_handshaking() {
        for _ in 0..2 {
            let mut wire = Vec::new();
            while c.wants_write() {
                c.write_tls(&mut wire).unwrap();
            }
            let mut input = &wire[..];
            while !input.is_empty() {
                s.read_tls(&mut input).unwrap();
                s.process_new_packets().unwrap();
            }
            let mut wire = Vec::new();
            while s.wants_write() {
                s.write_tls(&mut wire).unwrap();
            }
            let mut input = &wire[..];
            while !input.is_empty() {
                c.read_tls(&mut input).unwrap();
                c.process_new_packets().unwrap();
            }
        }
    }
    let original = s.peer_certificates().unwrap()[0].to_vec();
    assert_eq!(tls::device_key(&CertificateDer::from(original.clone())).unwrap(), *alice.public());

    let mut dice = Dice(8);
    for _ in 0..rounds(10_000) {
        let bytes = mutate(&mut dice, &original);
        // `device_key` proves the statement about the TLS key; the certificate's own signature
        // and the handshake are checked by rustls. So a changed validity date, for example, is
        // still this device, but no change may yield another device.
        if let Ok(device) = tls::device_key(&CertificateDer::from(bytes)) {
            assert_eq!(device, *alice.public());
        }
    }
    // Any change to the TLS key itself breaks the statement.
    let (_, parsed) = x509_parser::parse_x509_certificate(&original).unwrap();
    let spki = parsed.tbs_certificate.subject_pki.raw;
    let start = spki.as_ptr() as usize - original.as_ptr() as usize;
    for _ in 0..rounds(2_000) {
        let mut bytes = original.clone();
        bytes[start + dice.below(spki.len())] ^= 1 << dice.below(8);
        assert!(tls::device_key(&CertificateDer::from(bytes)).is_err());
    }
}

/// Random bytes, not derived from a valid value.
#[test]
fn noise() {
    let mut dice = Dice(9);
    let device = key(KeyUsage::Device);
    for _ in 0..rounds(20_000) {
        let len = dice.below(300);
        let mut bytes: Vec<u8> = (0..len).map(|_| dice.next() as u8).collect();
        if dice.below(2) == 0 {
            for (byte, magic) in bytes.iter_mut().zip(b"TWEV\x01\x02\x02\x00") {
                *byte = *magic;
            }
        }
        assert!(PublicKey::decode(&bytes).is_err());
        assert!(unseal(Unlock::Key(&[0; 32]), purpose::SEALED_STATE, b"", &bytes).is_err());
        assert!(device.public().verify(purpose::HANDOFF, b"", &bytes).is_err());
        assert!(RecoveryCode::parse(&String::from_utf8_lossy(&bytes)).is_err());
    }
}
