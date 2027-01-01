// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Personal identity: a signed, ordered log (format 2).
//!
//! Three things that format 1 mixed up are separate here:
//!
//! - **Who**: the identity id is a hash of the genesis statement, and a device id is random.
//!   Neither changes when a key or an algorithm does.
//! - **With what key**: the identity, its recovery authority and every device each have a current
//!   key with an epoch. Old keys stay in the log as history and authorise nothing.
//! - **What is allowed**: only [`IdentityBook::authorize`] answers whether a key speaks for a
//!   device now.
//!
//! Order comes from the log, never from a time a signer wrote. Each record names the hash of the
//! record before it, so a revoked or broken key cannot insert something "earlier". Times are kept
//! for people to read.
//!
//! The book stores signed records, not conclusions. Decoding one replays every record and checks
//! every signature; there is no way to obtain an [`IdentityBook`] that was not verified.
//!
//! Core rule: **history migrates, authority does not.** [`recover_state`] keeps records and
//! clears grants; every recovered task must be re-authorized.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use traceweave_crypto::encoding::{hex, unhex};
use traceweave_crypto::hash::labelled;
use traceweave_crypto::policy::{purpose, KeyUsage, Purpose};
use traceweave_crypto::sign::MAX_SIGNATURE;
use traceweave_crypto::{CryptoError, KeyId, PublicKey, SigningKey};

pub const IDENTITY_FORMAT_VERSION: u16 = 2;
/// Each record costs a few signature checks and some kilobytes; this bounds a hostile book.
pub const MAX_RECORDS: usize = 4_096;
const MAX_REASON_BYTES: usize = 512;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IdentityError {
    UnsupportedVersion(u16),
    NonCanonical,
    Invalid(String),
    UnknownDevice(String),
    DuplicateDevice(String),
    AlreadyRevoked(String),
    /// The key is not the current key of an active device.
    KeyNotAuthorized(KeyStatus),
    /// The record is not signed by the key that holds this authority now.
    WrongAuthority,
    /// A key, or half of one, already appears in this log.
    KeyReuse,
    /// The record does not continue this log.
    BrokenChain,
    /// Two different continuations of the same log, and no recovery to settle it.
    Fork,
    /// The new identity key has a weaker suite than the one it replaces.
    WeakerSuite,
    /// The step would bring back a recovery key that was replaced.
    RecoveryKeyReplaced,
    OtherIdentity,
    BadSignature,
    Crypto(CryptoError),
    Encoding(String),
}

impl std::fmt::Display for IdentityError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::KeyNotAuthorized(KeyStatus::Unknown) => write!(f, "device key is not enrolled"),
            Self::KeyNotAuthorized(KeyStatus::Retired { device_id }) => write!(f, "device key was replaced: {device_id}"),
            Self::KeyNotAuthorized(KeyStatus::Revoked { device_id }) => write!(f, "device is revoked: {device_id}"),
            Self::UnknownDevice(id) => write!(f, "unknown device: {id}"),
            Self::DuplicateDevice(id) => write!(f, "device is already enrolled: {id}"),
            Self::AlreadyRevoked(id) => write!(f, "device is already revoked: {id}"),
            Self::BadSignature => write!(f, "identity record signature does not verify"),
            Self::RecoveryKeyReplaced => write!(f, "the recovery key was replaced later than that record; its change cannot be dropped"),
            Self::WeakerSuite => write!(f, "the new identity key has a weaker algorithm suite than the one known here; move it to the stronger suite first"),
            Self::Fork => write!(f, "identity log has two conflicting continuations, and no recovery with the code that is valid here settles it"),
            Self::OtherIdentity => write!(f, "identity log belongs to another identity"),
            other => write!(f, "{other:?}"),
        }
    }
}

impl std::error::Error for IdentityError {}

impl From<CryptoError> for IdentityError {
    fn from(error: CryptoError) -> Self {
        match error {
            CryptoError::BadSignature => Self::BadSignature,
            other => Self::Crypto(other),
        }
    }
}

type Result<T> = std::result::Result<T, IdentityError>;

/// Constant for the life of an identity, whatever happens to its keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IdentityId([u8; 48]);

impl IdentityId {
    pub fn as_bytes(&self) -> &[u8; 48] {
        &self.0
    }
    pub fn to_hex(&self) -> String {
        hex(&self.0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Genesis {
    /// Makes two identities different even if everything else were equal.
    nonce: String,
    created_at: i64,
    identity_key: String,
    recovery_key: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RotationReason {
    /// Planned replacement. The old key is still trusted at this moment.
    Scheduled,
    /// Planned move to another algorithm suite while the old one still holds.
    AlgorithmMigration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecoveryReason {
    /// The identity key is gone.
    KeyLost,
    /// Somebody else may have the identity key.
    KeyCompromised,
    /// A signature algorithm of the identity key is no longer trusted.
    AlgorithmFailure,
}

/// What a record says. The variants up to `RotateIdentityKey` need the current identity key;
/// the last two need the current recovery key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Statement {
    EnrollDevice { device_id: String, key: String, possession: String },
    RotateDeviceKey { device_id: String, key: String, possession: String },
    RevokeDevice { device_id: String, reason: String },
    RotateIdentityKey { key: String, possession: String, reason: RotationReason },
    RotateRecoveryKey { key: String, possession: String },
    /// Replaces the identity key without its consent and revokes every device: after a
    /// compromise nothing the old key enrolled can be taken on trust.
    RecoverIdentity { key: String, possession: String, reason: RecoveryReason },
}

impl Statement {
    fn purpose(&self) -> Purpose {
        match self {
            Self::RotateRecoveryKey { .. } | Self::RecoverIdentity { .. } => purpose::IDENTITY_RECOVERY,
            _ => purpose::IDENTITY_RECORD,
        }
    }
}

#[derive(Serialize)]
struct Body<'a> {
    seq: u64,
    prev: &'a str,
    at: i64,
    statement: &'a Statement,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    seq: u64,
    prev: String,
    at: i64,
    statement: Statement,
    signature: String,
}

impl Record {
    fn body(&self) -> Result<Vec<u8>> {
        encode(&Body { seq: self.seq, prev: &self.prev, at: self.at, statement: &self.statement })
    }
}

/// The stored form. Turning it into an [`IdentityBook`] verifies it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Log {
    version: u16,
    genesis: Genesis,
    genesis_signature: String,
    genesis_recovery_signature: String,
    records: Vec<Record>,
}

fn encode<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    serde_json::to_vec(value).map_err(|error| IdentityError::Encoding(error.to_string()))
}

fn signature_bytes(text: &str, max: usize) -> Result<Vec<u8>> {
    if text.len() > 2 * max {
        return Err(CryptoError::TooLarge.into());
    }
    Ok(unhex(text)?)
}

/// A device's proof that it holds the key it asks to have enrolled.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeviceKeyRequest {
    pub device_id: String,
    pub key: String,
    pub possession: String,
}

impl DeviceKeyRequest {
    pub fn new(device_id: &str, key: &SigningKey) -> Result<Self> {
        require_device_id(device_id)?;
        let message = possession_message(device_id.as_bytes(), key.public());
        Ok(Self {
            device_id: device_id.to_string(),
            key: key.public().to_hex(),
            possession: hex(&key.sign(purpose::DEVICE_POSSESSION, &message)?),
        })
    }

    pub fn verify(&self) -> Result<PublicKey> {
        require_device_id(&self.device_id)?;
        proven_key(&self.key, KeyUsage::Device, purpose::DEVICE_POSSESSION, self.device_id.as_bytes(), &self.possession)
    }
}

/// Binds a new key to the one thing it is being made the key of.
fn possession_message(subject: &[u8], key: &PublicKey) -> [u8; 48] {
    labelled("traceweave/identity/possession-message/v2", &[subject, key.id().as_bytes()])
}

fn proven_key(key: &str, usage: KeyUsage, purpose: Purpose, subject: &[u8], possession: &str) -> Result<PublicKey> {
    let key = PublicKey::from_hex(key)?;
    if key.usage() != usage {
        return Err(CryptoError::WrongKeyUsage.into());
    }
    key.verify(purpose, &possession_message(subject, &key), &signature_bytes(possession, MAX_SIGNATURE)?)?;
    Ok(key)
}

/// Ids double as vector-clock actors, so they share that alphabet and limit.
fn require_device_id(id: &str) -> Result<()> {
    let ok = (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if ok { Ok(()) } else { Err(IdentityError::Invalid("device id".to_string())) }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceEntry {
    pub device_id: String,
    pub key: PublicKey,
    /// 1 for the first key, one more for each replacement.
    pub key_epoch: u32,
    pub enrolled_at: i64,
    pub revoked: Option<Revocation>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Revocation {
    pub at: i64,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyStatus {
    Current { device_id: String },
    Retired { device_id: String },
    Revoked { device_id: String },
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trust {
    Active,
    Revoked { revoked_at: i64 },
    Unknown,
}

/// What [`IdentityBook::adopt`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Adoption {
    Unchanged,
    /// The incoming log continues ours.
    Extended { records: usize },
    /// The incoming log was recovered. Our records after the common part are void.
    Recovered { discarded: usize },
}

/// Everything derived from the log.
#[derive(Clone, Debug, PartialEq, Eq)]
struct View {
    id: IdentityId,
    head: [u8; 48],
    identity_key: PublicKey,
    identity_epoch: u32,
    recovery_key: PublicKey,
    recovery_epoch: u32,
    /// How many times the identity was recovered.
    recoveries: u32,
    devices: BTreeMap<String, DeviceEntry>,
    device_keys: BTreeMap<KeyId, String>,
    /// Every part of every key ever used, in any role.
    used: BTreeSet<Vec<u8>>,
}

impl View {
    fn use_key(&mut self, key: &PublicKey) -> Result<()> {
        let parts = key.components();
        if parts.iter().any(|part| self.used.contains(*part)) {
            return Err(IdentityError::KeyReuse);
        }
        self.used.extend(parts.iter().map(|part| part.to_vec()));
        Ok(())
    }

    /// Whoever holds the current key, or the recovery key, cannot make the identity weaker.
    fn replace_identity_key(&mut self, key: PublicKey) -> Result<()> {
        if KeyUsage::Identity.is_downgrade(self.identity_key.suite_id(), key.suite_id()) {
            return Err(IdentityError::WeakerSuite);
        }
        self.use_key(&key)?;
        self.identity_key = key;
        self.identity_epoch += 1;
        Ok(())
    }

    fn active_device(&mut self, id: &str) -> Result<&mut DeviceEntry> {
        let entry = self.devices.get_mut(id).ok_or_else(|| IdentityError::UnknownDevice(id.to_string()))?;
        if entry.revoked.is_some() {
            return Err(IdentityError::AlreadyRevoked(id.to_string()));
        }
        Ok(entry)
    }

    /// Check one record completely, then change the view. An error may leave the view half
    /// changed, so callers work on a copy.
    fn apply(&mut self, expected_seq: u64, record: &Record) -> Result<()> {
        if record.seq != expected_seq || record.prev != hex(&self.head) {
            return Err(IdentityError::BrokenChain);
        }
        let body = record.body()?;
        let purpose = record.statement.purpose();
        let authority = if purpose == purpose::IDENTITY_RECOVERY { &self.recovery_key } else { &self.identity_key };
        authority
            .verify(purpose, &body, &signature_bytes(&record.signature, MAX_SIGNATURE)?)
            .map_err(|_| IdentityError::WrongAuthority)?;

        let id = *self.id.as_bytes();
        match &record.statement {
            Statement::EnrollDevice { device_id, key, possession } => {
                require_device_id(device_id)?;
                if self.devices.contains_key(device_id) {
                    return Err(IdentityError::DuplicateDevice(device_id.clone()));
                }
                let key = proven_key(key, KeyUsage::Device, purpose::DEVICE_POSSESSION, device_id.as_bytes(), possession)?;
                self.use_key(&key)?;
                self.device_keys.insert(key.id(), device_id.clone());
                self.devices.insert(device_id.clone(), DeviceEntry {
                    device_id: device_id.clone(),
                    key,
                    key_epoch: 1,
                    enrolled_at: record.at,
                    revoked: None,
                });
            }
            Statement::RotateDeviceKey { device_id, key, possession } => {
                self.active_device(device_id)?;
                let key = proven_key(key, KeyUsage::Device, purpose::DEVICE_POSSESSION, device_id.as_bytes(), possession)?;
                self.use_key(&key)?;
                self.device_keys.insert(key.id(), device_id.clone());
                let entry = self.active_device(device_id)?;
                entry.key = key;
                entry.key_epoch += 1;
            }
            Statement::RevokeDevice { device_id, reason } => {
                if reason.len() > MAX_REASON_BYTES {
                    return Err(IdentityError::Invalid("reason".to_string()));
                }
                self.active_device(device_id)?.revoked = Some(Revocation { at: record.at, reason: reason.clone() });
            }
            Statement::RotateIdentityKey { key, possession, .. } => {
                let key = proven_key(key, KeyUsage::Identity, purpose::IDENTITY_POSSESSION, &id, possession)?;
                self.replace_identity_key(key)?;
            }
            Statement::RotateRecoveryKey { key, possession } => {
                let key = proven_key(key, KeyUsage::Recovery, purpose::RECOVERY_POSSESSION, &id, possession)?;
                self.use_key(&key)?;
                self.recovery_key = key;
                self.recovery_epoch += 1;
            }
            Statement::RecoverIdentity { key, possession, reason } => {
                let key = proven_key(key, KeyUsage::Identity, purpose::IDENTITY_POSSESSION, &id, possession)?;
                self.replace_identity_key(key)?;
                self.recoveries += 1;
                let note = format!("identity recovered: {}", match reason {
                    RecoveryReason::KeyLost => "key lost",
                    RecoveryReason::KeyCompromised => "key compromised",
                    RecoveryReason::AlgorithmFailure => "algorithm failure",
                });
                for entry in self.devices.values_mut().filter(|entry| entry.revoked.is_none()) {
                    entry.revoked = Some(Revocation { at: record.at, reason: note.clone() });
                }
            }
        }
        self.head = entry_hash(&body);
        Ok(())
    }
}

/// The signature is left out on purpose: ECDSA has two valid forms of each signature, and a third
/// party must not be able to change the head by swapping one for the other.
fn entry_hash(body: &[u8]) -> [u8; 48] {
    labelled("traceweave/identity/entry/v2", &[body])
}

/// A verified identity log and what follows from it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Log", into = "Log")]
pub struct IdentityBook {
    log: Log,
    view: View,
}

impl From<IdentityBook> for Log {
    fn from(book: IdentityBook) -> Self {
        book.log
    }
}

impl TryFrom<Log> for IdentityBook {
    type Error = IdentityError;

    fn try_from(log: Log) -> Result<Self> {
        if log.version != IDENTITY_FORMAT_VERSION {
            return Err(IdentityError::UnsupportedVersion(log.version));
        }
        if log.records.len() > MAX_RECORDS {
            return Err(IdentityError::Invalid("too many identity records".to_string()));
        }
        if unhex(&log.genesis.nonce)?.len() != 32 {
            return Err(IdentityError::Invalid("genesis nonce".to_string()));
        }
        let identity_key = PublicKey::from_hex(&log.genesis.identity_key)?;
        let recovery_key = PublicKey::from_hex(&log.genesis.recovery_key)?;
        let body = encode(&log.genesis)?;
        identity_key.verify(purpose::IDENTITY_GENESIS, &body, &signature_bytes(&log.genesis_signature, MAX_SIGNATURE)?)?;
        recovery_key.verify(purpose::IDENTITY_GENESIS_RECOVERY, &body, &signature_bytes(&log.genesis_recovery_signature, MAX_SIGNATURE)?)?;
        let id = IdentityId(labelled("traceweave/identity/id/v2", &[&body]));
        let mut view = View {
            id,
            head: id.0,
            identity_key: identity_key.clone(),
            identity_epoch: 1,
            recovery_key: recovery_key.clone(),
            recovery_epoch: 1,
            recoveries: 0,
            devices: BTreeMap::new(),
            device_keys: BTreeMap::new(),
            used: BTreeSet::new(),
        };
        view.use_key(&identity_key)?;
        view.use_key(&recovery_key)?;
        for (index, record) in log.records.iter().enumerate() {
            view.apply(index as u64 + 1, record)?;
        }
        Ok(Self { log, view })
    }
}

impl IdentityBook {
    /// Start an identity. Both keys sign, which also proves that the recovery key works while
    /// there is still time to write it down again.
    pub fn genesis(identity: &SigningKey, recovery: &SigningKey, now: i64) -> Result<Self> {
        let genesis = Genesis {
            nonce: hex(&traceweave_crypto::random::bytes::<32>()?),
            created_at: now,
            identity_key: identity.public().to_hex(),
            recovery_key: recovery.public().to_hex(),
        };
        let body = encode(&genesis)?;
        Self::try_from(Log {
            version: IDENTITY_FORMAT_VERSION,
            genesis_signature: hex(&identity.sign(purpose::IDENTITY_GENESIS, &body)?),
            genesis_recovery_signature: hex(&recovery.sign(purpose::IDENTITY_GENESIS_RECOVERY, &body)?),
            genesis,
            records: Vec::new(),
        })
    }

    pub fn id(&self) -> IdentityId {
        self.view.id
    }
    /// Hash of the latest record. Two books with the same head are the same book.
    pub fn head(&self) -> &[u8; 48] {
        &self.view.head
    }
    pub fn len(&self) -> usize {
        self.log.records.len()
    }
    pub fn is_empty(&self) -> bool {
        self.log.records.is_empty()
    }
    /// The records in order, as number, claimed time and statement. For people who have to pick
    /// the last good record before [`Self::rewound_to`].
    pub fn history(&self) -> impl Iterator<Item = (u64, i64, &Statement)> {
        self.log.records.iter().map(|record| (record.seq, record.at, &record.statement))
    }
    pub fn identity_key(&self) -> &PublicKey {
        &self.view.identity_key
    }
    pub fn identity_epoch(&self) -> u32 {
        self.view.identity_epoch
    }
    pub fn recovery_key(&self) -> &PublicKey {
        &self.view.recovery_key
    }
    pub fn recovery_epoch(&self) -> u32 {
        self.view.recovery_epoch
    }
    pub fn devices(&self) -> impl Iterator<Item = &DeviceEntry> {
        self.view.devices.values()
    }
    pub fn device(&self, device_id: &str) -> Option<&DeviceEntry> {
        self.view.devices.get(device_id)
    }

    /// Sign and append one statement. On any error the book is unchanged.
    fn append(&mut self, authority: &SigningKey, at: i64, statement: Statement) -> Result<()> {
        if self.log.records.len() >= MAX_RECORDS {
            return Err(IdentityError::Invalid("too many identity records".to_string()));
        }
        let mut record = Record {
            seq: self.log.records.len() as u64 + 1,
            prev: hex(&self.view.head),
            at,
            statement,
            signature: String::new(),
        };
        record.signature = hex(&authority.sign(record.statement.purpose(), &record.body()?)?);
        let mut view = self.view.clone();
        view.apply(record.seq, &record)?;
        self.view = view;
        self.log.records.push(record);
        Ok(())
    }

    pub fn enroll(&mut self, identity: &SigningKey, request: DeviceKeyRequest, at: i64) -> Result<()> {
        let DeviceKeyRequest { device_id, key, possession } = request;
        self.append(identity, at, Statement::EnrollDevice { device_id, key, possession })
    }

    /// Give a device a new key. The old one stops working at once.
    pub fn rotate_device(&mut self, identity: &SigningKey, request: DeviceKeyRequest, at: i64) -> Result<()> {
        let DeviceKeyRequest { device_id, key, possession } = request;
        self.append(identity, at, Statement::RotateDeviceKey { device_id, key, possession })
    }

    pub fn revoke(&mut self, identity: &SigningKey, device_id: &str, reason: &str, at: i64) -> Result<()> {
        self.append(identity, at, Statement::RevokeDevice { device_id: device_id.to_string(), reason: reason.to_string() })
    }

    /// Planned replacement of the identity key, authorised by the current one.
    pub fn rotate_identity(&mut self, current: &SigningKey, new: &SigningKey, reason: RotationReason, at: i64) -> Result<()> {
        let possession = self.prove(new, purpose::IDENTITY_POSSESSION)?;
        self.append(current, at, Statement::RotateIdentityKey { key: new.public().to_hex(), possession, reason })
    }

    /// Replacement of the recovery key, authorised by the current recovery key.
    pub fn rotate_recovery(&mut self, current: &SigningKey, new: &SigningKey, at: i64) -> Result<()> {
        let possession = self.prove(new, purpose::RECOVERY_POSSESSION)?;
        self.append(current, at, Statement::RotateRecoveryKey { key: new.public().to_hex(), possession })
    }

    /// Take the identity back with the recovery key alone. Revokes every device.
    pub fn recover_identity(&mut self, recovery: &SigningKey, new: &SigningKey, reason: RecoveryReason, at: i64) -> Result<()> {
        let possession = self.prove(new, purpose::IDENTITY_POSSESSION)?;
        self.append(recovery, at, Statement::RecoverIdentity { key: new.public().to_hex(), possession, reason })
    }

    /// Drop the records after the first `keep`, so that a recovery can branch off before a stolen
    /// identity key was used. The result is worthless to others until it is recovered.
    ///
    /// A change of the recovery key is never dropped: that would bring the old code back.
    pub fn rewound_to(&self, keep: usize) -> Result<Self> {
        if self.rotates_recovery(keep) {
            return Err(IdentityError::RecoveryKeyReplaced);
        }
        let mut log = self.log.clone();
        log.records.truncate(keep);
        Self::try_from(log)
    }

    fn rotates_recovery(&self, from: usize) -> bool {
        self.log.records.iter().skip(from).any(|record| matches!(record.statement, Statement::RotateRecoveryKey { .. }))
    }

    fn recovers(&self, from: usize) -> bool {
        self.log.records.iter().skip(from).any(|record| matches!(record.statement, Statement::RecoverIdentity { .. }))
    }

    fn prove(&self, key: &SigningKey, purpose: Purpose) -> Result<String> {
        Ok(hex(&key.sign(purpose, &possession_message(self.view.id.as_bytes(), key.public()))?))
    }

    /// Take over a newer copy of the same identity's log.
    ///
    /// A shorter copy changes nothing, so an old one cannot undo a revocation. A conflicting copy
    /// is refused, unless it holds a recovery made with the recovery key that is still in force
    /// here: that is how the owner overrules whoever stole the identity key. Once we know that the
    /// recovery key was replaced, nothing signed with the old one overrules us. Nor does a recovery
    /// that branches off before the identity moved to a stronger suite and stays with the weaker one.
    pub fn adopt(&mut self, incoming: &IdentityBook) -> Result<Adoption> {
        if incoming.view.id != self.view.id {
            return Err(IdentityError::OtherIdentity);
        }
        let same = |(ours, theirs): &(&Record, &Record)| ours.body() == theirs.body();
        let common = self.log.records.iter().zip(&incoming.log.records).take_while(same).count();
        let (ours, theirs) = (self.len() - common, incoming.len() - common);
        if theirs == 0 {
            return Ok(Adoption::Unchanged);
        }
        if ours == 0 {
            *self = incoming.clone();
            return Ok(Adoption::Extended { records: theirs });
        }
        // Both continue differently. Only the recovery key that both sides share up to the fork may
        // settle this, and only on a side that has not replaced it: a recovery vouches for every
        // record before it.
        match (self.recovers(common), incoming.recovers(common)) {
            (false, true) if !self.rotates_recovery(common) => {
                if KeyUsage::Identity.is_downgrade(self.view.identity_key.suite_id(), incoming.view.identity_key.suite_id()) {
                    return Err(IdentityError::WeakerSuite);
                }
                *self = incoming.clone();
                Ok(Adoption::Recovered { discarded: ours })
            }
            (true, false) if !incoming.rotates_recovery(common) => Ok(Adoption::Unchanged),
            _ => Err(IdentityError::Fork),
        }
    }

    /// The one place that decides whether a key speaks for a device now.
    pub fn authorize(&self, key: &PublicKey) -> Result<&DeviceEntry> {
        match self.key_status(&key.id()) {
            KeyStatus::Current { device_id } => Ok(&self.view.devices[&device_id]),
            other => Err(IdentityError::KeyNotAuthorized(other)),
        }
    }

    pub fn key_status(&self, key: &KeyId) -> KeyStatus {
        let Some(device_id) = self.view.device_keys.get(key).cloned() else {
            return KeyStatus::Unknown;
        };
        let entry = &self.view.devices[&device_id];
        if entry.revoked.is_some() {
            KeyStatus::Revoked { device_id }
        } else if entry.key.id() == *key {
            KeyStatus::Current { device_id }
        } else {
            KeyStatus::Retired { device_id }
        }
    }

    pub fn trust(&self, device_id: &str) -> Trust {
        match self.view.devices.get(device_id) {
            None => Trust::Unknown,
            Some(DeviceEntry { revoked: Some(revocation), .. }) => Trust::Revoked { revoked_at: revocation.at },
            Some(_) => Trust::Active,
        }
    }

    pub fn canonical_bytes(&self) -> Result<Vec<u8>> {
        encode(&self.log)
    }

    /// Decode and verify everything.
    pub fn from_canonical_bytes(bytes: &[u8]) -> Result<Self> {
        let log: Log = serde_json::from_slice(bytes).map_err(|error| IdentityError::Encoding(error.to_string()))?;
        let book = Self::try_from(log)?;
        if book.canonical_bytes()? != bytes {
            return Err(IdentityError::NonCanonical);
        }
        Ok(book)
    }
}

/// Recovery keeps history but clears authority: grants disappear, every task must be
/// re-authorized, and external effects with unknown outcomes stay flagged for reconciliation.
pub fn recover_state(state: &crate::state::SubstrateState) -> crate::state::SubstrateState {
    let mut restored = state.clone();
    restored.grants.clear();
    for checkpoint in restored.tasks.values_mut() {
        checkpoint.needs_authorization = true;
    }
    restored
}
