// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Where a node keeps its keys.
//!
//! One rule matters most here: "there is no such item" and "I could not look" are different
//! answers. Only the first one may lead to a new key; the second always stops the command.
//! Secrets travel through memory, files with mode 0600 or standard input, never through arguments.

use super::{files, NodeResult};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use traceweave_crypto::encoding::{hex, unhex};
use traceweave_crypto::policy::Suite;
use traceweave_crypto::{hash, random, EcdsaBackend, KeyUsage, SigningKey};
use zeroize::Zeroizing;

pub type Secret = Zeroizing<Vec<u8>>;

/// The user's choice, made once by `init` and stored in `node.json`.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum StoreChoice {
    /// Files with mode 0600 in the node directory. Anyone who can read them has the keys.
    Files,
    /// macOS Keychain items, readable by this program only.
    Keychain { service: String },
    /// Linux Secret Service, through `secret-tool`.
    SecretService { service: String },
    /// Keychain items, and the classical half of each signing key as a key that the Keychain
    /// does not export.
    KeyAgent { tag: String },
}

pub struct KeyStore {
    choice: StoreChoice,
    dir: PathBuf,
}

impl KeyStore {
    pub fn new(choice: &StoreChoice, node_dir: &Path) -> Self {
        Self { choice: choice.clone(), dir: node_dir.join("keys") }
    }

    /// `Ok(None)` only if the store says that the item does not exist.
    pub fn get(&self, account: &str) -> NodeResult<Option<Secret>> {
        match &self.choice {
            StoreChoice::Files => {
                let path = self.file(account);
                match files::read_private(&path, "key file") {
                    Ok(bytes) => Ok(Some(Zeroizing::new(bytes))),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
                    Err(error) => Err(format!("key store: read {account}: {error}")),
                }
            }
            StoreChoice::Keychain { service } | StoreChoice::KeyAgent { tag: service } => keychain::get(service, account),
            StoreChoice::SecretService { service } => secret_service::get(service, account),
        }
    }

    /// Store a new item and read it back. An existing item is never replaced.
    fn create(&self, account: &str, secret: &[u8]) -> NodeResult<()> {
        match &self.choice {
            StoreChoice::Files => {
                let failed = |error: std::io::Error| format!("key store: create {account}: {error}");
                std::fs::create_dir_all(&self.dir).map_err(failed)?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    std::fs::set_permissions(&self.dir, std::fs::Permissions::from_mode(0o700)).map_err(failed)?;
                }
                files::Staged::new(&self.file(account), secret).and_then(files::Staged::commit_new).map_err(failed)?;
            }
            StoreChoice::Keychain { service } | StoreChoice::KeyAgent { tag: service } => {
                keychain::create(service, account, secret)?;
            }
            StoreChoice::SecretService { service } => secret_service::create(service, account, secret)?,
        }
        match self.get(account)? {
            Some(stored) if hash::equal(&stored, secret) => Ok(()),
            _ => Err(format!("key store: {account} was not stored correctly")),
        }
    }

    /// Remove an item. Removing one that does not exist is not an error.
    pub fn delete(&self, account: &str) -> NodeResult<()> {
        match &self.choice {
            StoreChoice::Files => match std::fs::remove_file(self.file(account)) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    Err(format!("key store: delete {account}: {error}"))
                }
                _ => Ok(()),
            },
            StoreChoice::Keychain { service } => keychain::delete(service, account),
            StoreChoice::KeyAgent { tag } => {
                agent::delete(&agent_tag(tag, account))?;
                keychain::delete(tag, account)
            }
            StoreChoice::SecretService { service } => secret_service::delete(service, account),
        }
    }

    /// Remove copies of key files that an interrupted `create` left. Only with the lock held.
    pub fn remove_stale(&self) {
        if self.choice == StoreChoice::Files {
            files::remove_stale(&self.dir, None);
        }
    }

    fn file(&self, account: &str) -> PathBuf {
        self.dir.join(format!("{account}.key"))
    }

    pub fn symmetric_key(&self, account: &str) -> NodeResult<Option<Zeroizing<[u8; 32]>>> {
        let Some(secret) = self.get(account)? else { return Ok(None) };
        let key: [u8; 32] = secret.as_slice().try_into().map_err(|_| format!("key store: {account} is damaged"))?;
        Ok(Some(Zeroizing::new(key)))
    }

    /// The key under this name, made now if the store has none. Used while setting up, where an
    /// earlier attempt may have been interrupted between two items.
    pub fn symmetric_key_or_new(&self, account: &str) -> NodeResult<Zeroizing<[u8; 32]>> {
        if let Some(key) = self.symmetric_key(account)? {
            return Ok(key);
        }
        let key = Zeroizing::new(random::bytes::<32>().map_err(|error| error.to_string())?);
        self.create(account, key.as_ref())?;
        Ok(key)
    }

    pub fn signing_key(&self, usage: KeyUsage, account: &str) -> NodeResult<Option<SigningKey>> {
        let Some(secret) = self.get(account)? else { return Ok(None) };
        let damaged = |error| format!("key store: {account}: {error}");
        let StoreChoice::KeyAgent { tag } = &self.choice else {
            return SigningKey::from_secret(usage, &secret).map(Some).map_err(damaged);
        };
        let tag = agent_tag(tag, account);
        let Some(point) = agent::public(&tag)? else {
            return Err(format!("key store: {account} is incomplete: the key agent has no key for it"));
        };
        SigningKey::from_backend(usage, &secret, Box::new(agent::AgentKey { tag, point })).map(Some).map_err(damaged)
    }

    /// The key under this name, made now with the suite `suite` if the store has none.
    pub fn signing_key_or_new(&self, usage: KeyUsage, suite: &Suite, account: &str) -> NodeResult<SigningKey> {
        if self.get(account)?.is_none() {
            if let StoreChoice::KeyAgent { tag } = &self.choice {
                // The agent's half first: the other item then marks the pair as complete.
                let tag = agent_tag(tag, account);
                if agent::public(&tag)?.is_none() {
                    agent::create(&tag)?;
                }
                let secret = SigningKey::generate_backend_secret(usage, suite).map_err(|error| error.to_string())?;
                self.create(account, &secret)?;
            } else {
                let secret = SigningKey::generate_secret_in(usage, suite).map_err(|error| error.to_string())?;
                self.create(account, &secret)?;
            }
        }
        let key = self.signing_key(usage, account)?.ok_or_else(|| format!("key store: {account} disappeared"))?;
        if key.public().suite_id() != suite.id {
            return Err(format!("key store: {account} was made by an earlier attempt with another algorithm suite; use a new directory"));
        }
        Ok(key)
    }
}

fn agent_tag(tag: &str, account: &str) -> String {
    format!("{tag}.{account}")
}

/// Run a helper program with `input` on its standard input.
fn run(program: &Path, args: &[&str], input: &[u8]) -> NodeResult<Output> {
    let name = program.display();
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("key store: {name} is not available: {error}"))?;
    // A helper that does not read its input closes the pipe; its exit status tells the story.
    let written = child.stdin.take().map_or(Ok(()), |mut stdin| stdin.write_all(input));
    let output = child.wait_with_output().map_err(|error| format!("key store: {name}: {error}"))?;
    if output.status.success() {
        written.map_err(|error| format!("key store: {name}: {error}"))?;
    }
    Ok(output)
}

fn refused(what: &str, output: &Output) -> String {
    format!("key store: {what} failed ({}): {}", output.status, String::from_utf8_lossy(&output.stderr).trim())
}

mod secret_service {
    use super::*;

    fn tool() -> PathBuf {
        std::env::var_os("TRACEWEAVE_SECRET_TOOL").map_or_else(|| PathBuf::from("secret-tool"), PathBuf::from)
    }

    pub fn get(service: &str, account: &str) -> NodeResult<Option<Secret>> {
        let item = ["service", service, "account", account];
        let output = run(&tool(), &[&["lookup"][..], &item].concat(), b"")?;
        let stdout = Zeroizing::new(output.stdout.clone());
        if output.status.success() {
            let text = std::str::from_utf8(&stdout).unwrap_or_default().trim();
            return unhex(text)
                .map(|bytes| Some(Zeroizing::new(bytes)))
                .map_err(|_| format!("key store: {account} is damaged"));
        }
        if output.status.code() != Some(1) || !stdout.is_empty() || !output.stderr.is_empty() {
            return Err(refused("secret-tool lookup", &output));
        }
        // The same silent answer means "no item" and "the collection stayed locked".
        let search = run(&tool(), &[&["search", "--all"][..], &item].concat(), b"")?;
        if !matches!(search.status.code(), Some(0 | 1)) {
            return Err(refused("secret-tool search", &search));
        }
        if search.stdout.is_empty() && search.stderr.is_empty() {
            Ok(None)
        } else {
            Err(format!("key store: {account} exists but cannot be read; unlock the secret service"))
        }
    }

    pub fn create(service: &str, account: &str, secret: &[u8]) -> NodeResult<()> {
        if get(service, account)?.is_some() {
            return Err(format!("key store: {account} already exists"));
        }
        let label = format!("Traceweave {account}");
        let value = Zeroizing::new(hex(secret).into_bytes());
        let args = ["store", "--label", &label, "service", service, "account", account];
        let output = run(&tool(), &args, &value)?;
        if output.status.success() { Ok(()) } else { Err(refused("secret-tool store", &output)) }
    }

    pub fn delete(service: &str, account: &str) -> NodeResult<()> {
        if get(service, account)?.is_none() {
            return Ok(());
        }
        let output = run(&tool(), &["clear", "service", service, "account", account], b"")?;
        if output.status.success() { Ok(()) } else { Err(refused("secret-tool clear", &output)) }
    }
}

#[cfg(target_os = "macos")]
mod keychain {
    use super::*;
    use std::ffi::{c_char, c_void, CString};
    use std::ptr;

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFRelease(object: *const c_void);
    }

    #[link(name = "Security", kind = "framework")]
    extern "C" {
        fn SecKeychainOpen(path: *const c_char, keychain: *mut *const c_void) -> i32;
        fn SecKeychainSetUserInteractionAllowed(allowed: u8) -> i32;
        fn SecKeychainAddGenericPassword(
            keychain: *const c_void,
            service_len: u32,
            service: *const u8,
            account_len: u32,
            account: *const u8,
            secret_len: u32,
            secret: *const u8,
            item: *mut *const c_void,
        ) -> i32;
        fn SecKeychainFindGenericPassword(
            keychain: *const c_void,
            service_len: u32,
            service: *const u8,
            account_len: u32,
            account: *const u8,
            secret_len: *mut u32,
            secret: *mut *mut u8,
            item: *mut *const c_void,
        ) -> i32;
        fn SecKeychainItemFreeContent(attributes: *const c_void, data: *mut u8) -> i32;
        fn SecKeychainItemDelete(item: *const c_void) -> i32;
    }

    const NOT_FOUND: i32 = -25300;

    /// A Core Foundation object this module owns, or null.
    struct Owned(*const c_void);

    impl Drop for Owned {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: the pointer came from a call that hands over one reference.
                unsafe { CFRelease(self.0) }
            }
        }
    }

    fn check(status: i32, what: &str) -> NodeResult<()> {
        if status == 0 { Ok(()) } else { Err(format!("key store: keychain {what} failed (OSStatus {status})")) }
    }

    /// The default keychain, or the file named by `TRACEWEAVE_KEYCHAIN`. A named file must be
    /// unlocked already: that mode is for programs, so nothing asks on the screen.
    fn open() -> NodeResult<Owned> {
        let Some(path) = std::env::var_os("TRACEWEAVE_KEYCHAIN") else { return Ok(Owned(ptr::null())) };
        let path = CString::new(path.into_encoded_bytes()).map_err(|_| "key store: bad keychain path".to_string())?;
        let mut keychain = ptr::null();
        // SAFETY: `path` is a C string and `keychain` a valid place for the result.
        unsafe {
            check(SecKeychainSetUserInteractionAllowed(0), "setup")?;
            check(SecKeychainOpen(path.as_ptr(), &mut keychain), "open")?;
        }
        Ok(Owned(keychain))
    }

    fn find(service: &str, account: &str) -> NodeResult<Option<(Secret, Owned)>> {
        let keychain = open()?;
        let (mut len, mut data, mut item) = (0u32, ptr::null_mut::<u8>(), ptr::null());
        // SAFETY: every pointer is valid for its stated length. On success the call returns
        // `len` readable bytes, which are copied, wiped and given back.
        unsafe {
            let status = SecKeychainFindGenericPassword(
                keychain.0,
                service.len() as u32,
                service.as_ptr(),
                account.len() as u32,
                account.as_ptr(),
                &mut len,
                &mut data,
                &mut item,
            );
            if status == NOT_FOUND {
                return Ok(None);
            }
            check(status, "lookup")?;
            let item = Owned(item);
            let mut secret = Zeroizing::new(Vec::new());
            if !data.is_null() {
                let content = std::slice::from_raw_parts_mut(data, len as usize);
                secret.extend_from_slice(content);
                zeroize::Zeroize::zeroize(content);
                SecKeychainItemFreeContent(ptr::null(), data);
            }
            Ok(Some((secret, item)))
        }
    }

    pub fn get(service: &str, account: &str) -> NodeResult<Option<Secret>> {
        Ok(find(service, account)?.map(|(secret, _)| secret))
    }

    pub fn create(service: &str, account: &str, secret: &[u8]) -> NodeResult<()> {
        let keychain = open()?;
        // SAFETY: every pointer is valid for its stated length; no item reference is requested.
        // An existing item makes the call fail with errSecDuplicateItem.
        check(
            unsafe {
                SecKeychainAddGenericPassword(
                    keychain.0,
                    service.len() as u32,
                    service.as_ptr(),
                    account.len() as u32,
                    account.as_ptr(),
                    secret.len() as u32,
                    secret.as_ptr(),
                    ptr::null_mut(),
                )
            },
            "create",
        )
    }

    pub fn delete(service: &str, account: &str) -> NodeResult<()> {
        match find(service, account)? {
            // SAFETY: the item reference is valid until it is dropped after the call.
            Some((_, item)) => check(unsafe { SecKeychainItemDelete(item.0) }, "delete"),
            None => Ok(()),
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod keychain {
    use super::*;

    fn unsupported<T>() -> NodeResult<T> {
        Err("key store: the keychain exists on macOS only".to_string())
    }
    pub fn get(_: &str, _: &str) -> NodeResult<Option<Secret>> {
        unsupported()
    }
    pub fn create(_: &str, _: &str, _: &[u8]) -> NodeResult<()> {
        unsupported()
    }
    pub fn delete(_: &str, _: &str) -> NodeResult<()> {
        unsupported()
    }
}

/// `macos/key_agent.c`: holds keys that never leave the Keychain. The message to sign goes to
/// its standard input.
mod agent {
    use super::*;
    use traceweave_crypto::CryptoError;

    /// Starts every answer, so an agent built for the older protocol is recognised.
    const PROTOCOL: &str = "twka2 ";
    const NO_SUCH_KEY: i32 = 3;

    pub struct AgentKey {
        pub tag: String,
        pub point: Vec<u8>,
    }

    impl EcdsaBackend for AgentKey {
        fn public_key(&self) -> traceweave_crypto::error::Result<Vec<u8>> {
            Ok(self.point.clone())
        }
        fn sign(&self, message: &[u8]) -> traceweave_crypto::error::Result<Vec<u8>> {
            call(&["sign", &self.tag], message)
                .and_then(|answer| answer.ok_or_else(|| "the key agent has no such key".to_string()))
                .map_err(CryptoError::Backend)
        }
    }

    fn program() -> PathBuf {
        if let Some(path) = std::env::var_os("TRACEWEAVE_KEY_AGENT") {
            return PathBuf::from(path);
        }
        std::env::current_exe()
            .ok()
            .and_then(|exe| Some(exe.parent()?.join("traceweave-key-agent")))
            .unwrap_or_else(|| PathBuf::from("traceweave-key-agent"))
    }

    fn call(args: &[&str], input: &[u8]) -> NodeResult<Option<Vec<u8>>> {
        let output = run(&program(), args, input)?;
        if output.status.code() == Some(NO_SUCH_KEY) {
            return Ok(None);
        }
        if !output.status.success() {
            return Err(refused(&format!("key agent {}", args[0]), &output));
        }
        let answer = std::str::from_utf8(&output.stdout)
            .ok()
            .and_then(|text| text.trim_end().strip_prefix(PROTOCOL))
            .ok_or("key store: the key agent speaks another protocol; build it again from macos/key_agent.c")?;
        unhex(answer).map(Some).map_err(|_| "key store: bad answer from the key agent".to_string())
    }

    pub fn public(tag: &str) -> NodeResult<Option<Vec<u8>>> {
        call(&["public", tag], b"")
    }

    pub fn create(tag: &str) -> NodeResult<()> {
        call(&["create", tag], b"")?.map(|_| ()).ok_or_else(|| "key store: the key agent made no key".to_string())
    }

    pub fn delete(tag: &str) -> NodeResult<()> {
        call(&["delete", tag], b"").map(|_| ())
    }
}
