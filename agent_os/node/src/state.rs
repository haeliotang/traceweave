// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! A node directory: `node.json` says who this device is and where its keys are, `state.bin` is
//! everything else, sealed under the state key.
//!
//! Commands that change something hold the directory lock from the first read to the last write.

use super::files::{self, Staged};
use super::keys::{KeyStore, StoreChoice};
use super::NodeResult;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use traceweave_crypto::encoding::{hex, Reader, Writer};
use traceweave_crypto::envelope::{self, Unlock};
use traceweave_crypto::hash::sha256;
use traceweave_crypto::policy::{purpose, Suite};
use traceweave_crypto::{CryptoError, KeyId, KeyUsage, SigningKey};
use traceweave_portable::{Adoption, IdentityBook, SubstrateState, Trust};
use zeroize::Zeroizing;

pub const CONFIG_FILE: &str = "node.json";
pub const STATE_FILE: &str = "state.bin";
const CONFIG_VERSION: u32 = 1;
const STATE_MAGIC: &[u8; 5] = b"TWNS1";
const MAX_LOCAL_BYTES: usize = 4 * 1024 * 1024;

pub fn new_device_id() -> NodeResult<String> {
    let tag = traceweave_crypto::random::bytes::<12>().map_err(|error| error.to_string())?;
    Ok(format!("node-{}", hex(&tag)))
}

/// Not secret. Changing it can only make the node fail to open: the state is sealed for one
/// device id, and it records which keys belong to it.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    version: u32,
    /// Random and permanent. It does not change when a key does.
    pub device_id: String,
    pub key_store: StoreChoice,
    /// Set while a node changes its device id: the state may be sealed for either one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    next_device_id: Option<String>,
}

impl Config {
    pub fn new(key_store: StoreChoice) -> NodeResult<Self> {
        Ok(Self { version: CONFIG_VERSION, device_id: new_device_id()?, key_store, next_device_id: None })
    }

    /// `Ok(None)` if this directory has none.
    pub fn load(dir: &Path) -> NodeResult<Option<Self>> {
        let bytes = match fs::read(dir.join(CONFIG_FILE)) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(format!("read {CONFIG_FILE}: {error}")),
        };
        let config: Self = serde_json::from_slice(&bytes).map_err(|error| format!("{CONFIG_FILE}: {error}"))?;
        if config.version != CONFIG_VERSION {
            return Err(format!("{CONFIG_FILE}: unsupported version {}", config.version));
        }
        Ok(Some(config))
    }

    pub fn save(&self, dir: &Path) -> NodeResult<()> {
        let bytes = serde_json::to_vec_pretty(self).map_err(|error| format!("{CONFIG_FILE}: {error}"))?;
        files::write_atomic(&dir.join(CONFIG_FILE), &bytes).map_err(|error| format!("write {CONFIG_FILE}: {error}"))
    }
}

/// A key of this node: its name in the key store, and the id of the key that must be there.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeyRef {
    pub account: String,
    pub key_id: String,
}

impl KeyRef {
    fn new(account: String, key: &SigningKey) -> Self {
        Self { account, key_id: key.public().id().to_hex() }
    }
}

/// The part of a peer's audit chain we have seen a signature for.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeldHead {
    pub entries: u64,
    pub head: String,
}

/// What belongs to this device alone and never travels. Sealed together with the state, so that
/// a counter and the content it protects cannot come from two different moments.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Local {
    pub device: KeyRef,
    /// Only on a node that may change the identity log.
    pub identity: Option<KeyRef>,
    /// A new device key that waits until the identity log names it.
    pub next_device: Option<KeyRef>,
    /// The highest handoff sequence accepted from each device.
    pub handoffs: BTreeMap<String, u64>,
    pub audit_heads: BTreeMap<String, HeldHead>,
    /// The highest sequence accepted or issued for each kind of signed file.
    pub signed_files: BTreeMap<String, u64>,
}

pub struct Node {
    pub dir: PathBuf,
    pub device_id: String,
    pub state: SubstrateState,
    pub local: Local,
    config: Config,
    store: KeyStore,
    state_key: Zeroizing<[u8; 32]>,
    /// Digest of the state and length of its audit chain when last read or written. `None` until
    /// a new node is saved for the first time.
    saved: Option<([u8; 32], usize)>,
    lock: Option<fs::File>,
}

fn state_account(device_id: &str) -> String {
    format!("{device_id}.state")
}

fn seal_error(error: CryptoError) -> String {
    format!("{STATE_FILE}: {error}")
}

const OLD_FORMAT: &str = "state.bin is not sealed: an older version wrote it. Create a node in a new directory with \
`init`, then run `traceweave-node migrate --dir NEW --in OLD/state.bin`; the old file is not changed";

impl Node {
    /// Open for a change: takes the directory lock.
    pub fn open(dir: &Path) -> NodeResult<Self> {
        Self::require_node(dir)?;
        let lock = files::lock_directory(dir)?;
        let mut node = Self::open_unlocked(dir)?;
        node.finish_interrupted()?;
        node.lock = Some(lock);
        Ok(node)
    }

    fn require_node(dir: &Path) -> NodeResult<Config> {
        match Config::load(dir)? {
            Some(config) => Ok(config),
            None if dir.join(STATE_FILE).exists() => Err(OLD_FORMAT.to_string()),
            None => Err(format!("{} is not a node; run init", dir.display())),
        }
    }

    /// Open for reading, or while the caller holds the lock. A writer replaces the file in one
    /// step, so a reader sees one complete state.
    pub fn open_unlocked(dir: &Path) -> NodeResult<Self> {
        let config = Self::require_node(dir)?;
        let bytes = fs::read(dir.join(STATE_FILE)).map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => format!("missing {STATE_FILE}; if init was interrupted run it again, otherwise recover from a backup in a new directory"),
            _ => format!("read {STATE_FILE}: {error}"),
        })?;
        if !envelope::is_envelope(&bytes) {
            return Err(OLD_FORMAT.to_string());
        }
        let store = KeyStore::new(&config.key_store, dir);
        let mut last = String::new();
        for device_id in [Some(config.device_id.clone()), config.next_device_id.clone()].into_iter().flatten() {
            let Some(state_key) = store.symmetric_key(&state_account(&device_id))? else {
                last = format!("key store: the state key of {device_id} is missing");
                continue;
            };
            let content = match envelope::unseal(Unlock::Key(&state_key), purpose::SEALED_STATE, device_id.as_bytes(), &bytes) {
                Ok(content) => content,
                Err(error) => {
                    last = seal_error(error);
                    continue;
                }
            };
            let (local, state) = Self::decode(&content)?;
            let saved = Some(Self::mark(&state)?);
            return Ok(Self {
                dir: dir.to_path_buf(),
                device_id,
                state,
                local,
                config,
                store,
                state_key,
                saved,
                lock: None,
            });
        }
        Err(last)
    }

    /// After a change of device id was cut short, `node.json` still names both ids. The state
    /// says which one holds.
    fn finish_interrupted(&mut self) -> NodeResult<()> {
        files::remove_stale(&self.dir, Some(STATE_FILE));
        files::remove_stale(&self.dir, Some(CONFIG_FILE));
        self.store.remove_stale();
        if self.config.next_device_id.is_some() {
            self.config.device_id = self.device_id.clone();
            self.config.next_device_id = None;
            self.config.save(&self.dir)?;
        }
        Ok(())
    }

    fn decode(content: &[u8]) -> NodeResult<(Local, SubstrateState)> {
        let mut reader = Reader::new(content, "node state");
        reader.expect(STATE_MAGIC).map_err(seal_error)?;
        let local = reader.field(MAX_LOCAL_BYTES).map_err(seal_error)?;
        let state = reader.field(envelope::MAX_CONTENT).map_err(seal_error)?;
        reader.finish().map_err(seal_error)?;
        Ok((
            serde_json::from_slice(local).map_err(|error| format!("{STATE_FILE}: {error}"))?,
            SubstrateState::from_bytes(state).map_err(|error| format!("state: {error}"))?,
        ))
    }

    fn mark(state: &SubstrateState) -> NodeResult<([u8; 32], usize)> {
        Ok((sha256(&encode(state)?), state.audit.len()))
    }

    /// Everything but the last step of a save: the new file is complete on disk, the old one is
    /// still in force.
    pub fn stage(&mut self) -> NodeResult<Staged> {
        if self.lock.is_none() {
            return Err("this node was opened for reading only".to_string());
        }
        // The length of the chain numbers our handoffs, so no change may leave it as it was.
        if let Some((digest, entries)) = self.saved {
            if self.state.audit.len() == entries && sha256(&encode(&self.state)?) != digest {
                self.state.audit.append(b"state-changed");
            }
        }
        let state = Zeroizing::new(encode(&self.state)?);
        let local = serde_json::to_vec(&self.local).map_err(|error| format!("encode: {error}"))?;
        let content = Zeroizing::new(Writer::new().raw(STATE_MAGIC).field(&local).field(&state).finish());
        let sealed =
            envelope::seal(Unlock::Key(&self.state_key), purpose::SEALED_STATE, self.device_id.as_bytes(), &content)
                .map_err(seal_error)?;
        self.saved = Some((sha256(&state), self.state.audit.len()));
        Staged::new(&self.dir.join(STATE_FILE), &sealed).map_err(write_error)
    }

    pub fn save(&mut self) -> NodeResult<()> {
        self.stage()?.commit().map_err(write_error)
    }

    /// A new node in a directory whose lock the caller holds. Nothing is in force until the
    /// state is saved. Keys left by an interrupted attempt are used: nobody has seen them.
    pub fn create(dir: &Path, config: Config, lock: fs::File, identity: Option<&Suite>) -> NodeResult<(Self, Option<SigningKey>)> {
        let store = KeyStore::new(&config.key_store, dir);
        store.remove_stale();
        files::remove_stale(dir, Some(CONFIG_FILE));
        files::remove_stale(dir, Some(STATE_FILE));
        let device_id = config.device_id.clone();
        let state_key = store.symmetric_key_or_new(&state_account(&device_id))?;
        let (local, identity) = Self::first_keys(&store, &device_id, identity)?;
        let state = SubstrateState::new();
        let node = Self { dir: dir.to_path_buf(), device_id, state, local, config, store, state_key, saved: None, lock: Some(lock) };
        Ok((node, identity))
    }

    fn first_keys(store: &KeyStore, device_id: &str, identity: Option<&Suite>) -> NodeResult<(Local, Option<SigningKey>)> {
        let account = format!("{device_id}.device-1");
        let device = KeyRef::new(account.clone(), &store.signing_key_or_new(KeyUsage::Device, KeyUsage::Device.suite(), &account)?);
        let account = format!("{device_id}.identity-1");
        let identity = identity.map(|suite| store.signing_key_or_new(KeyUsage::Identity, suite, &account)).transpose()?;
        let local = Local {
            device,
            identity: identity.as_ref().map(|key| KeyRef::new(account, key)),
            next_device: None,
            handoffs: BTreeMap::new(),
            audit_heads: BTreeMap::new(),
            signed_files: BTreeMap::new(),
        };
        Ok((local, identity))
    }

    /// Continue as a new device, with new keys and the same content. A revoked device id is
    /// never enrolled again. Takes effect with [`Self::save`]; call [`Self::settle`] after it.
    pub fn become_new_device(&mut self, identity: Option<&Suite>) -> NodeResult<Option<SigningKey>> {
        let device_id = new_device_id()?;
        self.config.next_device_id = Some(device_id.clone());
        self.config.save(&self.dir)?;
        self.state_key = self.store.symmetric_key_or_new(&state_account(&device_id))?;
        let (local, identity) = Self::first_keys(&self.store, &device_id, identity)?;
        self.local = Local {
            handoffs: std::mem::take(&mut self.local.handoffs),
            audit_heads: std::mem::take(&mut self.local.audit_heads),
            signed_files: std::mem::take(&mut self.local.signed_files),
            ..local
        };
        self.device_id = device_id;
        Ok(identity)
    }

    /// After the state of a new device id is saved: forget the old id and its keys.
    pub fn settle(&mut self, old: &Local, old_device_id: &str) -> NodeResult<()> {
        self.finish_interrupted()?;
        for key in [Some(&old.device), old.identity.as_ref(), old.next_device.as_ref()].into_iter().flatten() {
            self.store.delete(&key.account)?;
        }
        self.store.delete(&state_account(old_device_id))
    }

    fn load_key(&self, usage: KeyUsage, reference: &KeyRef) -> NodeResult<SigningKey> {
        let key = self
            .store
            .signing_key(usage, &reference.account)?
            .ok_or_else(|| format!("key store: {} is missing", reference.account))?;
        if key.public().id().to_hex() != reference.key_id {
            return Err(format!("key store: {} is not the key this node made", reference.account));
        }
        Ok(key)
    }

    pub fn device_key(&self) -> NodeResult<SigningKey> {
        self.load_key(KeyUsage::Device, &self.local.device)
    }

    pub fn device_key_id(&self) -> NodeResult<KeyId> {
        KeyId::from_hex(&self.local.device.key_id).map_err(|error| error.to_string())
    }

    /// The key of a rotation that the owner has not confirmed to us yet.
    pub fn requested_key(&self, reference: &KeyRef) -> NodeResult<SigningKey> {
        self.load_key(KeyUsage::Device, reference)
    }

    /// The key that signs identity records now. Most nodes do not have it.
    pub fn identity_key(&self) -> NodeResult<SigningKey> {
        let reference = self.local.identity.as_ref().ok_or("this node does not hold the identity key")?;
        if self.book()?.identity_key().id().to_hex() != reference.key_id {
            return Err("this node holds an identity key that was replaced".to_string());
        }
        self.load_key(KeyUsage::Identity, reference)
    }

    /// Make a key under a fresh name. The caller records it and saves, or deletes it.
    pub fn new_key(&self, usage: KeyUsage, suite: &Suite) -> NodeResult<(KeyRef, SigningKey)> {
        let tag = traceweave_crypto::random::bytes::<8>().map_err(|error| error.to_string())?;
        let role = if usage == KeyUsage::Identity { "identity" } else { "device" };
        let account = format!("{}.{role}-{}", self.device_id, hex(&tag));
        let key = self.store.signing_key_or_new(usage, suite, &account)?;
        Ok((KeyRef::new(account, &key), key))
    }

    pub fn delete_key(&self, reference: &KeyRef) -> NodeResult<()> {
        self.store.delete(&reference.account)
    }

    pub fn book(&self) -> NodeResult<&IdentityBook> {
        self.state
            .identity
            .as_ref()
            .ok_or_else(|| "this node has no identity log yet; run key-request and identity-import".to_string())
    }

    /// Take over a newer identity log. Returns the device key that became obsolete, to be
    /// deleted after the save.
    pub fn adopt(&mut self, incoming: &IdentityBook) -> NodeResult<(Adoption, Option<KeyRef>)> {
        let mut book = self.book()?.clone();
        let adoption = book.adopt(incoming).map_err(|error| error.to_string())?;
        let obsolete = self.use_book(book);
        Ok((adoption, obsolete))
    }

    /// Install a log, and start using our new device key if the log now names it.
    pub fn use_book(&mut self, book: IdentityBook) -> Option<KeyRef> {
        let ours = book.device(&self.device_id).map(|entry| entry.key.id().to_hex());
        self.state.set_identity(book);
        if self.local.next_device.is_some() && self.local.next_device.as_ref().map(|next| &next.key_id) == ours.as_ref() {
            let next = self.local.next_device.take()?;
            return Some(std::mem::replace(&mut self.local.device, next));
        }
        None
    }

    /// Whether our own log says that this device may act.
    pub fn trust(&self) -> Trust {
        self.state.identity.as_ref().map_or(Trust::Unknown, |book| book.trust(&self.device_id))
    }

    pub fn identity_id_hex(&self) -> Option<String> {
        self.state.identity.as_ref().map(|book| book.id().to_hex())
    }

    pub fn audit_head(&self) -> Option<String> {
        self.state.audit.entries().last().map(|entry| hex(&entry.hash))
    }

    /// For commands that hold their own directory lock across many changes.
    pub fn open_locked(dir: &Path, lock: &fs::File) -> NodeResult<Self> {
        let mut node = Self::open_unlocked(dir)?;
        node.lock = Some(lock.try_clone().map_err(|error| format!("node lock: {error}"))?);
        node.finish_interrupted()?;
        Ok(node)
    }
}

pub fn encode(state: &SubstrateState) -> NodeResult<Vec<u8>> {
    state.canonical_bytes().map_err(|error| format!("encode: {error}"))
}

fn write_error(error: std::io::Error) -> String {
    format!("write state: {error}")
}
