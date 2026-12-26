// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Signatures: the RFC's vectors, a second implementation, and attacks on the composition.

use aws_lc_rs::signature::KeyPair;
use base64::Engine;
use std::sync::{Arc, Mutex};
use traceweave_crypto::policy::{purpose, KeyUsage};
use traceweave_crypto::sign::{kat, MAX_COMPOSITE_SIGNATURE, MAX_PUBLIC_KEY, MAX_SIGNATURE};
use traceweave_crypto::{CryptoError, EcdsaBackend, PublicKey, SigningKey};

const MLDSA_SIG: usize = 3309;
const SLH_SIG: usize = 16_224;

fn key(usage: KeyUsage) -> SigningKey {
    SigningKey::from_secret(usage, &SigningKey::generate_secret(usage).unwrap()).unwrap()
}

fn vector() -> impl Fn(&str) -> Vec<u8> {
    let value: serde_json::Value =
        serde_json::from_str(include_str!("vectors/rfc10073-mldsa65-ecdsa-p256-sha512.json")).unwrap();
    move |name| base64::engine::general_purpose::STANDARD.decode(value[name].as_str().unwrap()).unwrap()
}

#[test]
fn rfc10073_appendix_e_vectors_verify_and_their_changes_do_not() {
    let get = vector();
    let (public, message, context) = (get("pk"), get("m"), get("ctx"));
    kat::verify_rfc10073(&public, b"", &message, &get("s")).unwrap();
    kat::verify_rfc10073(&public, &context, &message, &get("sWithContext")).unwrap();
    // The two signatures are not interchangeable across contexts.
    assert!(kat::verify_rfc10073(&public, &context, &message, &get("s")).is_err());
    assert!(kat::verify_rfc10073(&public, b"", &message, &get("sWithContext")).is_err());
    for position in [0, MLDSA_SIG - 1, MLDSA_SIG + 8] {
        let mut signature = get("s");
        signature[position] ^= 1;
        assert!(kat::verify_rfc10073(&public, b"", &message, &signature).is_err());
    }
}

#[test]
fn rfc10073_secret_key_vector_rebuilds_the_public_key() {
    let get = vector();
    // sk = ML-DSA seed | DER ECPrivateKey; the scalar is the OCTET STRING at offset 7.
    let secret = get("sk");
    let raw = [&secret[..32], &secret[32 + 7..32 + 39]].concat();
    let rebuilt = SigningKey::from_secret(KeyUsage::Device, &raw).unwrap();
    assert_eq!(&rebuilt.public().encode()[3..], get("pk"));
}

#[test]
fn rfc10073_appendix_d_message_representative() {
    let message: Vec<u8> = (0..10).collect();
    let got = kat::message_representative(&[0x08, 0x13, 0x06, 0x12, 0x05, 0x16, 0x26, 0x23], &message).unwrap();
    let want = "436f6d706f73697465416c676f726974686d5369676e61747572657332303235434f4d505349472d4d4c44534136352d45434453412d503235362d5348413531320808130612051626230f89ee1fcb7b0a4f7809d1267a029719004c5a5e5ec323a7c3523a20974f9a3f202f56fadba4cd9e8d654ab9f2e96dc5c795ea176fa20ede8d854c342f903533";
    assert_eq!(traceweave_crypto::encoding::hex(&got), want);
}

#[test]
fn a_second_implementation_accepts_our_ml_dsa_half() {
    use ml_dsa::{signature::Keypair, EncodedVerifyingKey, MlDsa65, Signature, SigningKey as Other, VerifyingKey};
    let secret = SigningKey::generate_secret(KeyUsage::Device).unwrap();
    let ours = SigningKey::from_secret(KeyUsage::Device, &secret).unwrap();
    let encoded = &ours.public().encode()[3..3 + 1952];
    let theirs = VerifyingKey::<MlDsa65>::decode(&EncodedVerifyingKey::<MlDsa65>::try_from(encoded).unwrap());
    let context = purpose::HANDOFF.context().as_bytes();
    let representative = kat::message_representative(context, b"message").unwrap();
    let signature = ours.sign(purpose::HANDOFF, b"message").unwrap();
    let mldsa = Signature::<MlDsa65>::try_from(&signature[2..2 + MLDSA_SIG]).unwrap();
    assert!(theirs.verify_with_context(&representative, b"COMPSIG-MLDSA65-ECDSA-P256-SHA512", &mldsa));
    assert!(!theirs.verify_with_context(&representative, b"", &mldsa));
    // Same seed, same key in both implementations.
    let seed = ml_dsa::Seed::try_from(&secret[..32]).unwrap();
    assert_eq!(Other::<MlDsa65>::from_seed(&seed).verifying_key().encode().as_slice(), encoded);
}

#[test]
fn round_trip_for_every_signing_purpose_and_no_other_purpose_verifies() {
    let device = key(KeyUsage::Device);
    let signature = device.sign(purpose::HANDOFF, b"payload").unwrap();
    assert!(signature.len() <= MAX_COMPOSITE_SIGNATURE);
    for other in purpose::ALL {
        let accepted = device.public().verify(*other, b"payload", &signature).is_ok();
        assert_eq!(accepted, *other == purpose::HANDOFF, "{other:?}");
    }
    assert_eq!(device.sign(purpose::IDENTITY_RECORD, b"payload"), Err(CryptoError::WrongKeyUsage));
    assert_eq!(device.sign(purpose::SEALED_STATE, b"payload"), Err(CryptoError::WrongKeyUsage));
}

#[test]
fn contexts_are_unique() {
    let mut seen = std::collections::BTreeSet::new();
    assert!(purpose::ALL.iter().all(|purpose| seen.insert(purpose.context())));
}

/// Swap in a component from another valid signature: each half alone must never be enough.
#[test]
fn one_valid_half_is_not_enough() {
    let device = key(KeyUsage::Device);
    let good = device.sign(purpose::HANDOFF, b"wanted").unwrap();
    let other = device.sign(purpose::HANDOFF, b"unwanted").unwrap();
    let split = 2 + MLDSA_SIG;
    let only_mldsa = [&good[..split], &other[split..]].concat();
    let only_ecdsa = [&good[..2], &other[2..split], &good[split..]].concat();
    for mixed in [only_mldsa, only_ecdsa] {
        assert_eq!(device.public().verify(purpose::HANDOFF, b"wanted", &mixed), Err(CryptoError::BadSignature));
    }
    // Leaving a half out is a format error, not a weaker signature.
    for missing in [good[..split].to_vec(), [&good[..2], &good[split..]].concat()] {
        assert!(device.public().verify(purpose::HANDOFF, b"wanted", &missing).is_err());
    }
}

#[test]
fn recovery_needs_all_three_signatures() {
    let recovery = key(KeyUsage::Recovery);
    let public = recovery.public();
    let good = recovery.sign(purpose::IDENTITY_RECOVERY, b"recover").unwrap();
    let other = recovery.sign(purpose::IDENTITY_RECOVERY, b"something else").unwrap();
    assert!(good.len() <= MAX_SIGNATURE && public.encode().len() == MAX_PUBLIC_KEY);
    public.verify(purpose::IDENTITY_RECOVERY, b"recover", &good).unwrap();
    let (slh, mldsa) = (2 + SLH_SIG, 2 + SLH_SIG + MLDSA_SIG);
    for mixed in [
        [&other[..slh], &good[slh..]].concat(),
        [&good[..slh], &other[slh..mldsa], &good[mldsa..]].concat(),
        [&good[..mldsa], &other[mldsa..]].concat(),
    ] {
        assert_eq!(public.verify(purpose::IDENTITY_RECOVERY, b"recover", &mixed), Err(CryptoError::BadSignature));
    }
    // A plain composite signature with the lower suite number is refused outright.
    let downgraded = [&[1u8, 1u8], &good[slh..]].concat();
    assert_eq!(public.verify(purpose::IDENTITY_RECOVERY, b"recover", &downgraded), Err(CryptoError::SuiteNotAllowed(0x0101)));
}

#[test]
fn suites_and_usages_from_the_wire_are_not_trusted() {
    let device = key(KeyUsage::Device);
    let encoded = device.public().encode().to_vec();
    let with = |suite: u16, usage: u8| {
        let mut bytes = encoded.clone();
        bytes[..2].copy_from_slice(&suite.to_be_bytes());
        bytes[2] = usage;
        PublicKey::decode(&bytes)
    };
    assert_eq!(with(0x0001, 3).unwrap_err(), CryptoError::SuiteNotAllowed(0x0001)); // P-256 only
    assert_eq!(with(0x0102, 3).unwrap_err(), CryptoError::SuiteNotAllowed(0x0102)); // usage mismatch
    assert_eq!(with(0x0201, 3).unwrap_err(), CryptoError::SuiteNotAllowed(0x0201)); // an envelope suite
    assert_eq!(with(0x7777, 3).unwrap_err(), CryptoError::UnknownSuite(0x7777));
    assert!(with(0x0101, 9).is_err());
    // The same bytes as an identity key are another key with another id.
    let as_identity = with(0x0101, 1).unwrap();
    assert_ne!(as_identity.id(), device.public().id());
    assert_eq!(PublicKey::decode_for(&encoded, KeyUsage::Identity), Err(CryptoError::WrongKeyUsage));

    let mut signature = device.sign(purpose::HANDOFF, b"x").unwrap();
    signature[..2].copy_from_slice(&0x0001u16.to_be_bytes());
    assert_eq!(device.public().verify(purpose::HANDOFF, b"x", &signature), Err(CryptoError::SuiteNotAllowed(1)));
}

#[test]
fn malformed_keys_and_signatures_are_refused_without_panicking() {
    let device = key(KeyUsage::Device);
    let encoded = device.public().encode();
    for len in (0..encoded.len()).step_by(97).chain([encoded.len() - 1]) {
        assert!(PublicKey::decode(&encoded[..len]).is_err());
    }
    assert!(PublicKey::decode(&[encoded, &[0]].concat()).is_err());
    for change in [
        |bytes: &mut [u8]| bytes[3 + 1952] = 2,                      // compressed-point marker
        |bytes: &mut [u8]| { let last = bytes.len() - 1; bytes[last] ^= 1 }, // not on the curve
    ] {
        let mut bytes = encoded.to_vec();
        change(&mut bytes);
        assert!(PublicKey::decode(&bytes).is_err());
    }
    let signature = device.sign(purpose::HANDOFF, b"x").unwrap();
    for len in (0..signature.len()).step_by(61) {
        assert!(device.public().verify(purpose::HANDOFF, b"x", &signature[..len]).is_err());
    }
    let padded = [&signature[..], &[0]].concat();
    assert!(device.public().verify(purpose::HANDOFF, b"x", &padded).is_err());
    assert!(PublicKey::from_hex(&device.public().to_hex().to_uppercase()).is_err());
    assert!(SigningKey::from_secret(KeyUsage::Device, &[0; 64]).is_err()); // zero scalar
    assert!(SigningKey::from_secret(KeyUsage::Device, &[0xff; 64]).is_err()); // scalar over the order
}

#[test]
fn derivation_is_deterministic_and_separated() {
    let derive = |usage, label| SigningKey::derive(usage, &[7; 32], label).unwrap().public().clone();
    assert_eq!(derive(KeyUsage::Identity, "a"), derive(KeyUsage::Identity, "a"));
    let keys = [derive(KeyUsage::Identity, "a"), derive(KeyUsage::Identity, "b"), derive(KeyUsage::Device, "a")];
    let halves: std::collections::BTreeSet<&[u8]> = keys.iter().flat_map(|key| [&key.encode()[3..1955], key.p256()]).collect();
    assert_eq!(halves.len(), 6, "derived keys share a component");
}

/// Stands in for Android Keystore or the macOS keychain.
struct Store {
    inner: aws_lc_rs::signature::EcdsaKeyPair,
    fault: Arc<Mutex<Option<Fault>>>,
}
#[derive(Clone, Copy)]
enum Fault {
    Refuses,
    SignsSomethingElse,
}

impl EcdsaBackend for Store {
    fn public_key(&self) -> Result<Vec<u8>, CryptoError> {
        Ok(self.inner.public_key().as_ref().to_vec())
    }
    fn sign(&self, message: &[u8]) -> Result<Vec<u8>, CryptoError> {
        let message = match *self.fault.lock().unwrap() {
            Some(Fault::Refuses) => return Err(CryptoError::Backend("key store locked".into())),
            Some(Fault::SignsSomethingElse) => b"other",
            None => message,
        };
        Ok(self.inner.sign(&aws_lc_rs::rand::SystemRandom::new(), message).unwrap().as_ref().to_vec())
    }
}

#[test]
fn a_key_store_half_works_and_its_faults_never_release_a_signature() {
    use aws_lc_rs::signature::{EcdsaKeyPair, ECDSA_P256_SHA256_ASN1_SIGNING};
    let fault = Arc::new(Mutex::new(None));
    let inner = EcdsaKeyPair::generate(&ECDSA_P256_SHA256_ASN1_SIGNING).unwrap();
    let store = Store { inner, fault: fault.clone() };
    let key = SigningKey::from_backend(KeyUsage::Device, &[5; 32], Box::new(store)).unwrap();
    let signature = key.sign(purpose::HANDOFF, b"m").unwrap();
    key.public().verify(purpose::HANDOFF, b"m", &signature).unwrap();
    *fault.lock().unwrap() = Some(Fault::Refuses);
    assert_eq!(key.sign(purpose::HANDOFF, b"m"), Err(CryptoError::Backend("key store locked".into())));
    *fault.lock().unwrap() = Some(Fault::SignsSomethingElse);
    assert_eq!(key.sign(purpose::HANDOFF, b"m"), Err(CryptoError::BadSignature));
}

#[test]
fn debug_output_has_no_secret() {
    let secret = SigningKey::generate_secret(KeyUsage::Device).unwrap();
    let text = format!("{:?}", SigningKey::from_secret(KeyUsage::Device, &secret).unwrap());
    assert!(!text.contains(&traceweave_crypto::encoding::hex(&secret[..8])));
    assert!(text.len() < 120, "{text}");
}

/// An identity key may move to the suite with a hash-based part; a device key may not.
#[test]
fn an_identity_key_can_have_the_stronger_suite() {
    let (first, second) = (KeyUsage::Identity.suite(), KeyUsage::Identity.next_suite(0x0101).unwrap());
    assert_eq!((first.id, second.id, KeyUsage::Identity.next_suite(0x0102)), (0x0101, 0x0102, None));
    let secret = SigningKey::generate_secret_in(KeyUsage::Identity, second).unwrap();
    let key = SigningKey::from_secret(KeyUsage::Identity, &secret).unwrap();
    assert_eq!(key.public().suite_id(), 0x0102);
    assert_eq!(&PublicKey::decode(key.public().encode()).unwrap(), key.public());

    let sign = |message: &[u8]| key.sign(purpose::IDENTITY_RECORD, message).unwrap();
    let verify = |signature: &[u8]| key.public().verify(purpose::IDENTITY_RECORD, b"m", signature);
    let (good, other) = (sign(b"m"), sign(b"x"));
    verify(&good).unwrap();
    // Every part counts, also when only the two parts of the first suite are good.
    let (slh, mldsa) = (2 + SLH_SIG, 2 + SLH_SIG + MLDSA_SIG);
    for mixed in [
        [&other[..slh], &good[slh..]].concat(),
        [&good[..slh], &other[slh..mldsa], &good[mldsa..]].concat(),
        [&good[..mldsa], &other[mldsa..]].concat(),
    ] {
        assert_eq!(verify(&mixed), Err(CryptoError::BadSignature));
    }
    // 0x0101 is allowed for identity keys, but not for this one.
    let stripped = [&[1u8, 1u8], &good[slh..]].concat();
    assert_eq!(verify(&stripped), Err(CryptoError::SuiteNotAllowed(0x0101)));

    for usage in [KeyUsage::Device, KeyUsage::Release, KeyUsage::Approval] {
        assert_eq!(SigningKey::generate_secret_in(usage, second).unwrap_err(), CryptoError::SuiteNotAllowed(0x0102));
        assert!(SigningKey::from_secret(usage, &secret).is_err(), "{usage:?}");
        assert_eq!(usage.next_suite(0x0101), None);
    }
    assert!(SigningKey::from_secret(KeyUsage::Recovery, &secret[..64]).is_err());
    // An old key in DER is an unknown suite, whatever its third byte is.
    assert_eq!(PublicKey::decode(&[0x30, 0x59, 0x30]).unwrap_err(), CryptoError::UnknownSuite(0x3059));
    assert!(KeyUsage::Identity.is_downgrade(0x0102, 0x0101));
    assert!(!KeyUsage::Identity.is_downgrade(0x0101, 0x0102) && !KeyUsage::Identity.is_downgrade(0x0102, 0x0102));
}

#[test]
fn a_key_store_half_works_with_the_stronger_suite() {
    use aws_lc_rs::signature::{EcdsaKeyPair, ECDSA_P256_SHA256_ASN1_SIGNING};
    let store = || Box::new(Store {
        inner: EcdsaKeyPair::generate(&ECDSA_P256_SHA256_ASN1_SIGNING).unwrap(),
        fault: Arc::new(Mutex::new(None)),
    });
    let suite = KeyUsage::Identity.next_suite(0x0101).unwrap();
    let secret = SigningKey::generate_backend_secret(KeyUsage::Identity, suite).unwrap();
    let key = SigningKey::from_backend(KeyUsage::Identity, &secret, store()).unwrap();
    assert_eq!(key.public().suite_id(), 0x0102);
    let signature = key.sign(purpose::IDENTITY_RECORD, b"m").unwrap();
    key.public().verify(purpose::IDENTITY_RECORD, b"m", &signature).unwrap();
    assert!(SigningKey::from_backend(KeyUsage::Device, &secret, store()).is_err());
    assert!(SigningKey::from_backend(KeyUsage::Identity, &secret[..64], store()).is_err());
}
