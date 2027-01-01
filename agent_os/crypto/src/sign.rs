// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Hybrid signatures: ML-DSA-65 with ECDSA P-256 (RFC 10073), and the same plus SLH-DSA for the
//! recovery authority and for identity keys that moved to that suite. **Every** component must verify; there is no "one is enough" path.
//!
//! The two private halves may live in different stores (RFC 10073 section 3.2 allows it), which
//! is how a P-256 key that never leaves Android Keystore or the macOS keychain takes part: see
//! [`EcdsaBackend`]. A component key is never used on its own.

use crate::encoding::{hex, unhex, Reader, Writer};
use crate::error::{CryptoError, Result};
use crate::policy::{approved, KeyUsage, Kind, Purpose, Suite, SIG_COMPOSITE, SIG_RECOVERY};
use crate::{hash, random};
use aws_lc_rs::signature::{
    self as lc, EcdsaKeyPair, KeyPair, ParsedPublicKey, PqdsaKeyPair, PqdsaVerifier,
    ECDSA_P256_SHA256_ASN1, ECDSA_P256_SHA256_ASN1_SIGNING, ML_DSA_65, ML_DSA_65_SIGNING,
};
use slh_dsa::Sha2_192s;
use zeroize::Zeroizing;

const MLDSA_PUBLIC: usize = 1952;
const MLDSA_SIGNATURE: usize = 3309;
const P256_PUBLIC: usize = 65;
const COMPOSITE_PUBLIC: usize = MLDSA_PUBLIC + P256_PUBLIC;
const SLH_PUBLIC: usize = 48;
const SLH_SECRET_SEED: usize = 72;
const SLH_SIGNATURE: usize = 16_224;
/// A DER ECDSA P-256 signature.
const ECDSA_DER: std::ops::RangeInclusive<usize> = 8..=72;

/// Fixed by RFC 10073 for id-MLDSA65-ECDSA-P256-SHA512.
const PREFIX: &[u8] = b"CompositeAlgorithmSignatures2025";
const LABEL: &[u8] = b"COMPSIG-MLDSA65-ECDSA-P256-SHA512";
const SLH_CONTEXT: &[u8] = b"traceweave/recovery/slhdsa-sha2-192s/v1";

/// Upper bounds for parsers and buffers.
pub const MAX_PUBLIC_KEY: usize = 3 + COMPOSITE_PUBLIC + SLH_PUBLIC;
pub const MAX_SIGNATURE: usize = 2 + SLH_SIGNATURE + MLDSA_SIGNATURE + 72;
/// Upper bound for a signature without a hash-based part: every key except recovery and identity.
pub const MAX_COMPOSITE_SIGNATURE: usize = 2 + MLDSA_SIGNATURE + 72;
/// Secret length without and with a hash-based part. The length tells which suite a stored key has.
pub const SECRET_LEN: usize = 64;
pub const RECOVERY_SECRET_LEN: usize = SECRET_LEN + SLH_SECRET_SEED;

/// SHA-384 over the usage, suite and public key bytes.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct KeyId([u8; 48]);

impl KeyId {
    pub fn as_bytes(&self) -> &[u8; 48] {
        &self.0
    }
    pub fn from_bytes(bytes: [u8; 48]) -> Self {
        Self(bytes)
    }
    pub fn to_hex(&self) -> String {
        hex(&self.0)
    }
    pub fn from_hex(text: &str) -> Result<Self> {
        Ok(Self(unhex(text)?.try_into().map_err(|_| CryptoError::Malformed("key id"))?))
    }
}

impl std::fmt::Debug for KeyId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "KeyId({}…)", &self.to_hex()[..16])
    }
}

/// A validated public key: `suite u16 | usage u8 | [slh 48] | ml-dsa 1952 | p256 65`.
#[derive(Clone, PartialEq, Eq)]
pub struct PublicKey {
    usage: KeyUsage,
    encoded: Vec<u8>,
}

impl std::fmt::Debug for PublicKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PublicKey({:?}, {:?})", self.usage, self.id())
    }
}

fn hash_based(suite: &Suite) -> bool {
    suite.id == SIG_RECOVERY.id
}

impl PublicKey {
    /// Parse and validate, including that both component keys are usable. The suite must be
    /// approved and must be one that policy allows for the key's usage.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(bytes, "public key");
        // The suite first: under an unknown one the next byte may not be a usage.
        let suite = approved(reader.u16()?, Kind::Signature)?;
        let usage = KeyUsage::from_byte(reader.u8()?)?;
        if hash_based(usage.accept(suite.id)?) {
            reader.raw(SLH_PUBLIC)?;
        }
        let mldsa = reader.raw(MLDSA_PUBLIC)?;
        let p256 = reader.raw(P256_PUBLIC)?;
        reader.finish()?;
        let bad = |_| CryptoError::Malformed("public key");
        ParsedPublicKey::new(&ML_DSA_65, mldsa).map_err(bad)?;
        if p256[0] != 4 {
            return Err(CryptoError::Malformed("public key"));
        }
        ParsedPublicKey::new(&ECDSA_P256_SHA256_ASN1, p256).map_err(bad)?;
        Ok(Self { usage, encoded: bytes.to_vec() })
    }

    /// Like [`Self::decode`], and the key must be for `usage`.
    pub fn decode_for(bytes: &[u8], usage: KeyUsage) -> Result<Self> {
        let key = Self::decode(bytes)?;
        if key.usage == usage { Ok(key) } else { Err(CryptoError::WrongKeyUsage) }
    }

    pub fn from_hex(text: &str) -> Result<Self> {
        if text.len() > 2 * MAX_PUBLIC_KEY {
            return Err(CryptoError::TooLarge);
        }
        Self::decode(&unhex(text)?)
    }

    pub fn encode(&self) -> &[u8] {
        &self.encoded
    }

    pub fn to_hex(&self) -> String {
        hex(&self.encoded)
    }

    pub fn usage(&self) -> KeyUsage {
        self.usage
    }

    /// The suite number in the encoding.
    pub fn suite_id(&self) -> u16 {
        u16::from_be_bytes([self.encoded[0], self.encoded[1]])
    }

    pub fn id(&self) -> KeyId {
        KeyId(hash::labelled("traceweave/key-id/v1", &[&self.encoded]))
    }

    /// Uncompressed SEC1 point of the classical half, to compare with a key-store entry.
    pub fn p256(&self) -> &[u8] {
        &self.encoded[self.encoded.len() - P256_PUBLIC..]
    }

    /// The public key of every part. No part may be shared with another key: RFC 10073 forbids it
    /// for the two halves of the composite, and a shared hash-based part would protect only once.
    pub fn components(&self) -> Vec<&[u8]> {
        let hash_based = &self.encoded[3..self.encoded.len() - COMPOSITE_PUBLIC];
        let parts = [hash_based, self.mldsa(), self.p256()];
        parts.into_iter().filter(|part| !part.is_empty()).collect()
    }

    fn mldsa(&self) -> &[u8] {
        let end = self.encoded.len() - P256_PUBLIC;
        &self.encoded[end - MLDSA_PUBLIC..end]
    }

    /// Accept only if all component signatures verify for this key, purpose and message.
    pub fn verify(&self, purpose: Purpose, message: &[u8], signature: &[u8]) -> Result<()> {
        purpose.require_usage(self.usage)?;
        let mut reader = Reader::new(signature, "signature");
        let suite = self.usage.accept(reader.u16()?)?;
        // The suite of the key, not merely one that would be allowed.
        if suite.id != self.suite_id() {
            return Err(CryptoError::SuiteNotAllowed(suite.id));
        }
        let representative = representative(purpose.context().as_bytes(), message)?;
        if hash_based(suite) {
            let slh = reader.raw(SLH_SIGNATURE)?;
            self.verify_slh(&representative, slh)?;
        }
        let mldsa = reader.raw(MLDSA_SIGNATURE)?;
        let ecdsa = reader.raw(reader.remaining())?;
        verify_composite(self.mldsa(), self.p256(), &representative, mldsa, ecdsa)
    }

    fn verify_slh(&self, representative: &[u8], signature: &[u8]) -> Result<()> {
        use slh_dsa::{Signature, VerifyingKey};
        let bad = CryptoError::BadSignature;
        let key = VerifyingKey::<Sha2_192s>::try_from(&self.encoded[3..3 + SLH_PUBLIC]).map_err(|_| bad.clone())?;
        let signature = Signature::<Sha2_192s>::try_from(signature).map_err(|_| bad.clone())?;
        key.try_verify_with_context(&slh_message(self.id(), representative), SLH_CONTEXT, &signature)
            .map_err(|_| bad)
    }
}

/// M' of RFC 10073: `Prefix || Label || len(ctx) || ctx || SHA-512(M)`.
fn representative(context: &[u8], message: &[u8]) -> Result<Vec<u8>> {
    let len = u8::try_from(context.len()).map_err(|_| CryptoError::TooLarge)?;
    Ok(Writer::new().raw(PREFIX).raw(LABEL).u8(len).raw(context).raw(&hash::sha512(message)).finish())
}

/// The hash-based part signs the same representative together with the full key's id, so it
/// cannot be moved to a key that shares only the hash-based half.
fn slh_message(key: KeyId, representative: &[u8]) -> Vec<u8> {
    Writer::new().raw(key.as_bytes()).raw(representative).finish()
}

fn verify_composite(mldsa_key: &[u8], p256_key: &[u8], representative: &[u8], mldsa: &[u8], ecdsa: &[u8]) -> Result<()> {
    if !ECDSA_DER.contains(&ecdsa.len()) {
        return Err(CryptoError::Malformed("signature"));
    }
    let bad = CryptoError::BadSignature;
    let key = ParsedPublicKey::new(&ML_DSA_65, mldsa_key).map_err(|_| bad.clone())?;
    let mldsa_ok = PqdsaVerifier::new(&key)
        .map_err(|_| bad.clone())?
        .verify_with_context(representative, LABEL, mldsa)
        .is_ok();
    let ecdsa_ok = lc::UnparsedPublicKey::new(&ECDSA_P256_SHA256_ASN1, p256_key)
        .verify(representative, ecdsa)
        .is_ok();
    if mldsa_ok && ecdsa_ok { Ok(()) } else { Err(bad) }
}

/// The classical half when its private key lives outside this process.
///
/// The key must be created for this composite key only; RFC 10073 forbids sharing it.
pub trait EcdsaBackend: Send + Sync {
    /// Uncompressed SEC1 point, 65 bytes.
    fn public_key(&self) -> Result<Vec<u8>>;
    /// ECDSA P-256 with SHA-256 over `message`, DER encoded.
    fn sign(&self, message: &[u8]) -> Result<Vec<u8>>;
}

struct SoftwareP256(EcdsaKeyPair);

impl SoftwareP256 {
    fn from_scalar(scalar: &[u8]) -> Result<Self> {
        use aws_lc_rs::agreement::{PrivateKey, ECDH_P256};
        let bad = CryptoError::Malformed("secret key");
        let public = PrivateKey::from_private_key(&ECDH_P256, scalar)
            .map_err(|_| bad.clone())?
            .compute_public_key()
            .map_err(|_| bad.clone())?;
        EcdsaKeyPair::from_private_key_and_public_key(&ECDSA_P256_SHA256_ASN1_SIGNING, scalar, public.as_ref())
            .map(Self)
            .map_err(|_| bad)
    }
}

impl EcdsaBackend for SoftwareP256 {
    fn public_key(&self) -> Result<Vec<u8>> {
        Ok(self.0.public_key().as_ref().to_vec())
    }
    fn sign(&self, message: &[u8]) -> Result<Vec<u8>> {
        let rng = aws_lc_rs::rand::SystemRandom::new();
        self.0
            .sign(&rng, message)
            .map(|signature| signature.as_ref().to_vec())
            .map_err(|_| CryptoError::RandomUnavailable)
    }
}

pub struct SigningKey {
    public: PublicKey,
    mldsa: PqdsaKeyPair,
    ecdsa: Box<dyn EcdsaBackend>,
    slh: Option<slh_dsa::SigningKey<Sha2_192s>>,
}

impl std::fmt::Debug for SigningKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SigningKey({:?})", self.public)
    }
}

impl SigningKey {
    /// Fresh random secret bytes for [`Self::from_secret`].
    pub fn generate_secret(usage: KeyUsage) -> Result<Zeroizing<Vec<u8>>> {
        Self::generate_secret_in(usage, usage.suite())
    }

    /// The same for one of the suites of this usage.
    pub fn generate_secret_in(usage: KeyUsage, suite: &Suite) -> Result<Zeroizing<Vec<u8>>> {
        let len = if hash_based(usage.accept(suite.id)?) { RECOVERY_SECRET_LEN } else { SECRET_LEN };
        loop {
            let mut secret = Zeroizing::new(vec![0u8; len]);
            random::fill(&mut secret)?;
            // A random P-256 scalar is out of range with probability 2^-32.
            if SoftwareP256::from_scalar(&secret[32..SECRET_LEN]).is_ok() {
                return Ok(secret);
            }
        }
    }

    /// The length for the first suite of this usage.
    pub fn secret_len(usage: KeyUsage) -> usize {
        if hash_based(usage.suite()) { RECOVERY_SECRET_LEN } else { SECRET_LEN }
    }

    /// Fresh random bytes for [`Self::from_backend`].
    pub fn generate_backend_secret(usage: KeyUsage, suite: &Suite) -> Result<Zeroizing<Vec<u8>>> {
        let len = if hash_based(usage.accept(suite.id)?) { 32 + SLH_SECRET_SEED } else { 32 };
        let mut secret = Zeroizing::new(vec![0u8; len]);
        random::fill(&mut secret)?;
        Ok(secret)
    }

    /// `ml-dsa seed 32 | p256 scalar 32 | [slh-dsa seeds 72]`.
    pub fn from_secret(usage: KeyUsage, secret: &[u8]) -> Result<Self> {
        if ![SECRET_LEN, RECOVERY_SECRET_LEN].contains(&secret.len()) {
            return Err(CryptoError::Malformed("secret key"));
        }
        let ecdsa = Box::new(SoftwareP256::from_scalar(&secret[32..SECRET_LEN])?);
        Self::assemble(usage, &secret[..32], ecdsa, &secret[SECRET_LEN..])
    }

    /// A key whose classical half stays in a key store. Not available for recovery keys, which
    /// are kept offline as one secret. `secret` is `ml-dsa seed 32 | [slh-dsa seeds 72]`.
    pub fn from_backend(usage: KeyUsage, secret: &[u8], ecdsa: Box<dyn EcdsaBackend>) -> Result<Self> {
        if usage == KeyUsage::Recovery {
            return Err(CryptoError::WrongKeyUsage);
        }
        if ![32, 32 + SLH_SECRET_SEED].contains(&secret.len()) {
            return Err(CryptoError::Malformed("secret key"));
        }
        Self::assemble(usage, &secret[..32], ecdsa, &secret[32..])
    }

    /// Derive a key from 256 bits of entropy, such as a [`crate::recovery`] code.
    pub fn derive(usage: KeyUsage, ikm: &[u8; 32], label: &str) -> Result<Self> {
        for counter in 0u8..=255 {
            let context = [usage as u8, counter];
            let secret = crate::kdf::expand::<RECOVERY_SECRET_LEN>(ikm, b"", label, &context)?;
            match Self::from_secret(usage, &secret[..Self::secret_len(usage)]) {
                Err(CryptoError::Malformed("secret key")) => continue,
                other => return other,
            }
        }
        Err(CryptoError::Backend("key derivation".to_string()))
    }

    fn assemble(
        usage: KeyUsage,
        seed: &[u8],
        ecdsa: Box<dyn EcdsaBackend>,
        slh_seeds: &[u8],
    ) -> Result<Self> {
        let suite = if slh_seeds.is_empty() { SIG_COMPOSITE } else { SIG_RECOVERY };
        // A secret of another length than this usage allows is not a key of this usage.
        usage.accept(suite.id).map_err(|_| CryptoError::Malformed("secret key"))?;
        let slh = hash_based(&suite)
            .then(|| slh_dsa::SigningKey::<Sha2_192s>::slh_keygen_internal(&slh_seeds[..24], &slh_seeds[24..48], &slh_seeds[48..]));
        let mldsa = PqdsaKeyPair::from_seed(&ML_DSA_65_SIGNING, seed)
            .map_err(|_| CryptoError::Malformed("secret key"))?;
        let mut encoded = Writer::new().u16(suite.id).u8(usage as u8);
        if let Some(slh) = &slh {
            encoded = encoded.raw(&slh.as_ref().to_bytes());
        }
        let encoded = encoded.raw(mldsa.public_key().as_ref()).raw(&ecdsa.public_key()?).finish();
        Ok(Self { public: PublicKey::decode_for(&encoded, usage)?, mldsa, ecdsa, slh })
    }

    pub fn public(&self) -> &PublicKey {
        &self.public
    }

    /// Sign for one purpose. The result is checked before it is returned, so a faulty key store
    /// or a computation fault cannot release a bad signature.
    pub fn sign(&self, purpose: Purpose, message: &[u8]) -> Result<Vec<u8>> {
        purpose.require_usage(self.public.usage)?;
        let representative = representative(purpose.context().as_bytes(), message)?;
        let mut out = Writer::new().u16(self.public.suite_id());
        if let Some(slh) = &self.slh {
            let hedge = random::bytes::<24>()?;
            let signature = slh
                .try_sign_with_context(&slh_message(self.public.id(), &representative), SLH_CONTEXT, Some(&hedge))
                .map_err(|_| CryptoError::Backend("slh-dsa".to_string()))?;
            out = out.raw(&signature.to_bytes());
        }
        let mut mldsa = vec![0u8; MLDSA_SIGNATURE];
        let len = self
            .mldsa
            .sign_with_context(&representative, LABEL, &mut mldsa)
            .map_err(|_| CryptoError::Backend("ml-dsa".to_string()))?;
        if len != MLDSA_SIGNATURE {
            return Err(CryptoError::Backend("ml-dsa".to_string()));
        }
        let signature = out.raw(&mldsa).raw(&self.ecdsa.sign(&representative)?).finish();
        self.public.verify(purpose, message, &signature)?;
        Ok(signature)
    }
}

/// Known-answer checks need the RFC's own context strings, which are not a [`Purpose`].
#[doc(hidden)]
pub mod kat {
    use super::*;

    pub fn verify_rfc10073(public: &[u8], context: &[u8], message: &[u8], signature: &[u8]) -> Result<()> {
        if public.len() != COMPOSITE_PUBLIC || signature.len() < MLDSA_SIGNATURE {
            return Err(CryptoError::Malformed("vector"));
        }
        let (mldsa_key, p256_key) = public.split_at(MLDSA_PUBLIC);
        let (mldsa, ecdsa) = signature.split_at(MLDSA_SIGNATURE);
        verify_composite(mldsa_key, p256_key, &representative(context, message)?, mldsa, ecdsa)
    }

    pub fn message_representative(context: &[u8], message: &[u8]) -> Result<Vec<u8>> {
        representative(context, message)
    }
}
