// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! `traceweave-release-sign keygen | sign | verify`: detached signatures for release directories.
//!
//! The manifest is a small text file with exactly one valid spelling:
//!
//! ```text
//! traceweave-release-manifest 1
//! version 0.2.0
//! commit <40 or 64 lowercase hex digits>
//! file <sha256> <size> <name>        one line per file, sorted by name
//! ```
//!
//! The signature file is `"TWRS" | version 1 | key id 48 | signature`. The signature covers the
//! exact bytes of the manifest. A missing key or signature is never success: `verify` then ends
//! with exit code 3, "not signed".

use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use traceweave_crypto::encoding::{hex, Reader, Writer};
use traceweave_crypto::envelope::{seal, unseal, Unlock};
use traceweave_crypto::policy::{purpose, KeyUsage};
use traceweave_crypto::sign::{MAX_COMPOSITE_SIGNATURE, MAX_PUBLIC_KEY};
use traceweave_crypto::{hash, kdf, PublicKey, SigningKey};
use zeroize::Zeroizing;

const MANIFEST: &str = "RELEASE-MANIFEST.txt";
const SIGNATURE: &str = "RELEASE-MANIFEST.sig";
const HEADER: &str = "traceweave-release-manifest 1";
const SIGNATURE_MAGIC: &[u8; 4] = b"TWRS";
const SIGNATURE_VERSION: u8 = 1;
const KEY_CONTEXT: &[u8] = b"traceweave-release-key/1";
const MAX_MANIFEST: u64 = 64 * 1024;
const MAX_FILES: usize = 256;
const MAX_FILE: u64 = 1024 * 1024 * 1024;
const MAX_KEY_FILE: u64 = 4096;
const MAX_PASSPHRASE: u64 = 1024;

const USAGE: &str = "usage:
  traceweave-release-sign keygen --key SEALED_KEY --public PUBLIC_KEY
  traceweave-release-sign sign   --key SEALED_KEY --dir RELEASE_DIR --version V --commit HASH
  traceweave-release-sign verify --public PUBLIC_KEY --dir RELEASE_DIR --version V --commit HASH

The passphrase is read from the terminal, or as one line from standard input. It is never an
argument. Exit codes: 0 done or verified, 1 refused, 2 wrong usage, 3 not signed.";

enum Failure {
    Usage(String),
    Refused(String),
    NotSigned(String),
}

type Outcome<T> = Result<T, Failure>;

fn refused(message: impl std::fmt::Display) -> Failure {
    Failure::Refused(message.to_string())
}

fn at(path: &Path) -> impl Fn(std::io::Error) -> Failure + '_ {
    move |error| refused(format!("{}: {error}", path.display()))
}

fn main() -> ExitCode {
    let args: Vec<String> = match std::env::args_os().skip(1).map(|arg| arg.into_string()).collect() {
        Ok(args) => args,
        Err(_) => {
            eprintln!("arguments must be UTF-8");
            return ExitCode::from(2);
        }
    };
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure::Usage(message)) => {
            eprintln!("{message}\n{USAGE}");
            ExitCode::from(2)
        }
        Err(Failure::Refused(message)) => {
            eprintln!("REFUSED: {message}");
            ExitCode::from(1)
        }
        Err(Failure::NotSigned(message)) => {
            eprintln!("NOT SIGNED: {message}");
            ExitCode::from(3)
        }
    }
}

fn run(args: &[String]) -> Outcome<()> {
    let (command, rest) = args.split_first().ok_or_else(|| Failure::Usage("missing command".into()))?;
    match command.as_str() {
        "keygen" => {
            let [key, public] = options(rest, ["--key", "--public"])?;
            keygen(Path::new(&key), Path::new(&public))
        }
        "sign" => {
            let [key, dir, version, commit] = options(rest, ["--key", "--dir", "--version", "--commit"])?;
            sign(Path::new(&key), Path::new(&dir), &version, &commit)
        }
        "verify" => {
            let [public, dir, version, commit] = options(rest, ["--public", "--dir", "--version", "--commit"])?;
            verify(Path::new(&public), Path::new(&dir), &version, &commit)
        }
        _ => Err(Failure::Usage("unknown command".into())),
    }
}

/// Every option is required, once.
fn options<const N: usize>(args: &[String], names: [&str; N]) -> Outcome<[String; N]> {
    let mut found: [Option<String>; N] = std::array::from_fn(|_| None);
    for pair in args.chunks(2) {
        let index = names.iter().position(|name| *name == pair[0]);
        match (index, pair.get(1)) {
            // The value of an unknown option may be a secret typed by mistake: do not echo it.
            (None, _) => return Err(Failure::Usage("unknown option".into())),
            (Some(index), Some(value)) if found[index].is_none() => found[index] = Some(value.clone()),
            (Some(index), _) => return Err(Failure::Usage(format!("{} needs exactly one value", names[index]))),
        }
    }
    for (name, value) in names.iter().zip(&found) {
        if value.is_none() {
            return Err(Failure::Usage(format!("{name} is required")));
        }
    }
    Ok(found.map(|value| value.expect("checked above")))
}

// Passphrase.

/// Turns terminal echo off, and on again when dropped.
struct NoEcho;

impl NoEcho {
    fn stty(argument: &str) -> bool {
        Command::new("/bin/stty")
            .arg(argument)
            .stdin(Stdio::inherit())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }
    fn start() -> Outcome<Self> {
        if Self::stty("-echo") { Ok(Self) } else { Err(refused("cannot turn terminal echo off; nothing was read")) }
    }
}

impl Drop for NoEcho {
    fn drop(&mut self) {
        Self::stty("echo");
        eprintln!();
    }
}

fn read_line() -> Outcome<Zeroizing<String>> {
    let mut line = Zeroizing::new(String::with_capacity(MAX_PASSPHRASE as usize + 1));
    std::io::stdin()
        .lock()
        .take(MAX_PASSPHRASE)
        .read_line(&mut line)
        .map_err(|_| refused("cannot read the passphrase"))?;
    // Without a line end the input was cut off, by the limit or by the sender.
    if !line.ends_with('\n') {
        return Err(refused("the passphrase must be one line of at most 1023 bytes, ended by a newline"));
    }
    let end = line.trim_end_matches(['\n', '\r']).len();
    line.truncate(end);
    Ok(line)
}

fn passphrase(confirm: bool) -> Outcome<Zeroizing<String>> {
    if !std::io::stdin().is_terminal() {
        return read_line();
    }
    let ask = |prompt: &str| {
        eprint!("{prompt}: ");
        let _quiet = NoEcho::start()?;
        read_line()
    };
    let first = ask("Release key passphrase")?;
    if confirm && *ask("Repeat the passphrase")? != *first {
        return Err(refused("the passphrases differ"));
    }
    Ok(first)
}

// Files.

/// Create a file that must not exist, and sync it.
fn write_new(path: &Path, bytes: &[u8], private: bool) -> Outcome<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(if private { 0o600 } else { 0o644 });
    }
    #[cfg(not(unix))]
    let _ = private;
    let mut file = options.open(path).map_err(at(path))?;
    file.write_all(bytes).and_then(|()| file.sync_all()).map_err(at(path))
}

/// Read a regular file, not a link, of at most `max` bytes.
fn read_regular(path: &Path, max: u64) -> Outcome<Vec<u8>> {
    if !fs::symlink_metadata(path).map_err(at(path))?.is_file() {
        return Err(refused(format!("{}: not a regular file", path.display())));
    }
    let mut bytes = Vec::new();
    File::open(path).and_then(|file| file.take(max + 1).read_to_end(&mut bytes)).map_err(at(path))?;
    if bytes.len() as u64 > max {
        return Err(refused(format!("{}: larger than the limit of {max} bytes", path.display())));
    }
    Ok(bytes)
}

fn exists(path: &Path) -> Outcome<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(at(path)(error)),
    }
}

// Manifest.

#[derive(PartialEq, Eq)]
struct Entry {
    name: String,
    size: u64,
    sha256: String,
}

struct Manifest {
    version: String,
    commit: String,
    /// Sorted by name.
    files: Vec<Entry>,
}

fn check_version(version: &str) -> Outcome<()> {
    let allowed = |byte: u8| byte.is_ascii_alphanumeric() || b".-+".contains(&byte);
    if version.is_empty() || version.len() > 64 || !version.bytes().all(allowed) {
        return Err(refused("invalid version text"));
    }
    Ok(())
}

fn is_lower_hex(text: &str) -> bool {
    text.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn check_commit(commit: &str) -> Outcome<()> {
    if !matches!(commit.len(), 40 | 64) || !is_lower_hex(commit) {
        return Err(refused("the commit must be a full lowercase hash"));
    }
    Ok(())
}

/// A plain file name: no separator, no leading dot or dash, nothing a shell or another file
/// system reads differently.
fn check_name(name: &str) -> Outcome<()> {
    let allowed = |byte: u8| byte.is_ascii_alphanumeric() || b"._+-".contains(&byte);
    if name.is_empty() || name.len() > 128 || !name.bytes().all(allowed) || name.starts_with(['.', '-']) || name.ends_with('.') {
        return Err(refused(format!("file name not allowed in a release: {name:?}")));
    }
    if [MANIFEST, SIGNATURE].iter().any(|reserved| name.eq_ignore_ascii_case(reserved)) {
        return Err(refused(format!("reserved file name: {name:?}")));
    }
    Ok(())
}

impl Manifest {
    fn check(&self) -> Outcome<()> {
        check_version(&self.version)?;
        check_commit(&self.commit)?;
        if self.files.is_empty() || self.files.len() > MAX_FILES {
            return Err(refused(format!("a release has 1 to {MAX_FILES} files")));
        }
        let mut seen = BTreeSet::new();
        for entry in &self.files {
            check_name(&entry.name)?;
            if !seen.insert(entry.name.to_ascii_lowercase()) {
                return Err(refused(format!("duplicate file name: {:?}", entry.name)));
            }
            if entry.size > MAX_FILE || entry.sha256.len() != 64 || !is_lower_hex(&entry.sha256) {
                return Err(refused("invalid file entry in the manifest"));
            }
        }
        if !self.files.windows(2).all(|pair| pair[0].name < pair[1].name) {
            return Err(refused("manifest entries are not sorted"));
        }
        Ok(())
    }

    fn encode(&self) -> String {
        let mut text = format!("{HEADER}\nversion {}\ncommit {}\n", self.version, self.commit);
        for entry in &self.files {
            text += &format!("file {} {} {}\n", entry.sha256, entry.size, entry.name);
        }
        text
    }

    /// Accepts only the exact bytes `encode` would write.
    fn decode(bytes: &[u8]) -> Outcome<Self> {
        let bad = || refused("malformed release manifest");
        let text = std::str::from_utf8(bytes).map_err(|_| bad())?;
        let mut lines = text.lines();
        if lines.next() != Some(HEADER) {
            return Err(refused("unknown release manifest version"));
        }
        let version = lines.next().and_then(|line| line.strip_prefix("version ")).ok_or_else(bad)?.to_string();
        let commit = lines.next().and_then(|line| line.strip_prefix("commit ")).ok_or_else(bad)?.to_string();
        let mut files = Vec::new();
        for line in lines {
            let fields: Vec<&str> = line.split(' ').collect();
            let ["file", sha256, size, name] = fields[..] else { return Err(bad()) };
            let size = size.parse().map_err(|_| bad())?;
            files.push(Entry { name: name.to_string(), size, sha256: sha256.to_string() });
        }
        let manifest = Self { version, commit, files };
        manifest.check()?;
        if manifest.encode().as_bytes() != bytes {
            return Err(refused("the release manifest is not in canonical form"));
        }
        Ok(manifest)
    }

    /// Describe the files that are in `dir` now. Links, folders and odd names are refused.
    fn of_directory(dir: &Path, version: &str, commit: &str) -> Outcome<Self> {
        let mut names = Vec::new();
        for item in fs::read_dir(dir).map_err(at(dir))? {
            let name = item.map_err(at(dir))?.file_name();
            let name = name.into_string().map_err(|_| refused("a file name is not UTF-8"))?;
            if name == MANIFEST || name == SIGNATURE {
                continue;
            }
            check_name(&name)?;
            names.push(name);
            if names.len() > MAX_FILES {
                return Err(refused(format!("more than {MAX_FILES} files")));
            }
        }
        names.sort();
        let mut files = Vec::new();
        for name in names {
            let bytes = read_regular(&dir.join(&name), MAX_FILE)?;
            files.push(Entry { size: bytes.len() as u64, sha256: hex(&hash::sha256(&bytes)), name });
        }
        let manifest = Self { version: version.to_string(), commit: commit.to_string(), files };
        manifest.check()?;
        Ok(manifest)
    }
}

// Commands.

fn keygen(key: &Path, public: &Path) -> Outcome<()> {
    for path in [key, public] {
        if exists(path)? {
            return Err(refused(format!("{}: already exists; a key is never replaced", path.display())));
        }
    }
    let passphrase = passphrase(true)?;
    kdf::require_passphrase_strength(&passphrase).map_err(refused)?;
    let secret = SigningKey::generate_secret(KeyUsage::Release).map_err(refused)?;
    let signer = SigningKey::from_secret(KeyUsage::Release, &secret).map_err(refused)?;
    let sealed = seal(Unlock::Passphrase(&passphrase), purpose::SEALED_KEY, KEY_CONTEXT, &secret).map_err(refused)?;
    write_new(key, &sealed, true)?;
    // Read back what is on disk: a key that cannot be opened again must not be published.
    let stored = load_key(key, &passphrase)?;
    if stored.public() != signer.public() {
        return Err(refused("the stored key differs from the generated key"));
    }
    write_new(public, format!("{}\n", signer.public().to_hex()).as_bytes(), false)?;
    println!("release key id: {}", signer.public().id().to_hex());
    Ok(())
}

fn load_key(path: &Path, passphrase: &str) -> Outcome<SigningKey> {
    let sealed = read_regular(path, MAX_KEY_FILE)?;
    let secret = unseal(Unlock::Passphrase(passphrase), purpose::SEALED_KEY, KEY_CONTEXT, &sealed)
        .map_err(|error| refused(format!("release key: {error}")))?;
    SigningKey::from_secret(KeyUsage::Release, &secret).map_err(|error| refused(format!("release key: {error}")))
}

fn sign(key: &Path, dir: &Path, version: &str, commit: &str) -> Outcome<()> {
    let (manifest_path, signature_path) = (dir.join(MANIFEST), dir.join(SIGNATURE));
    for path in [&manifest_path, &signature_path] {
        if exists(path)? {
            return Err(refused(format!("{}: already exists; sign a fresh directory", path.display())));
        }
    }
    let manifest = Manifest::of_directory(dir, version, commit)?.encode();
    let signer = load_key(key, &*passphrase(false)?)?;
    let signature = signer.sign(purpose::RELEASE_MANIFEST, manifest.as_bytes()).map_err(refused)?;
    let signature = Writer::new()
        .raw(SIGNATURE_MAGIC)
        .u8(SIGNATURE_VERSION)
        .raw(signer.public().id().as_bytes())
        .raw(&signature)
        .finish();
    write_new(&manifest_path, manifest.as_bytes(), false)?;
    write_new(&signature_path, &signature, false)?;
    println!("signed {version} at {commit} with key {}", signer.public().id().to_hex());
    Ok(())
}

fn verify(public: &Path, dir: &Path, version: &str, commit: &str) -> Outcome<()> {
    check_version(version)?;
    check_commit(commit)?;
    let (manifest_path, signature_path): (PathBuf, PathBuf) = (dir.join(MANIFEST), dir.join(SIGNATURE));
    if !exists(public)? {
        return Err(Failure::NotSigned(format!("there is no release public key at {}", public.display())));
    }
    let text = String::from_utf8(read_regular(public, 2 * MAX_PUBLIC_KEY as u64 + 1)?)
        .map_err(|_| refused("release public key: not text"))?;
    let key = PublicKey::from_hex(text.strip_suffix('\n').unwrap_or(&text))
        .map_err(|error| refused(format!("release public key: {error}")))?;
    if key.usage() != KeyUsage::Release {
        return Err(refused("the public key is not a release key"));
    }
    if !exists(&signature_path)? {
        return Err(Failure::NotSigned(format!("there is no {SIGNATURE} in the release")));
    }
    let bytes = read_regular(&manifest_path, MAX_MANIFEST)?;
    let signature = read_regular(&signature_path, (4 + 1 + 48 + MAX_COMPOSITE_SIGNATURE) as u64)?;
    let malformed = |error| refused(format!("release signature: {error}"));
    let mut reader = Reader::new(&signature, "release signature");
    reader.expect(SIGNATURE_MAGIC).map_err(malformed)?;
    if reader.u8().map_err(malformed)? != SIGNATURE_VERSION {
        return Err(refused("unknown release signature version"));
    }
    if reader.array::<48>().map_err(malformed)? != *key.id().as_bytes() {
        return Err(refused("the release was signed with another key"));
    }
    let signature = reader.raw(reader.remaining()).map_err(malformed)?;
    key.verify(purpose::RELEASE_MANIFEST, &bytes, signature).map_err(malformed)?;

    // From here on the manifest is authentic. It must be for this release and these files.
    let manifest = Manifest::decode(&bytes)?;
    if manifest.version != version || manifest.commit != commit {
        return Err(refused(format!("the manifest is for {} at {}", manifest.version, manifest.commit)));
    }
    let actual = Manifest::of_directory(dir, version, commit)?;
    for entry in &manifest.files {
        match actual.files.iter().find(|file| file.name == entry.name) {
            None => return Err(refused(format!("missing file: {}", entry.name))),
            Some(file) if file != entry => return Err(refused(format!("changed file: {}", entry.name))),
            Some(_) => {}
        }
    }
    if let Some(extra) = actual.files.iter().find(|file| manifest.files.iter().all(|entry| entry.name != file.name)) {
        return Err(refused(format!("file not covered by the signature: {}", extra.name)));
    }
    println!("verified {version} at {commit}: {} files, key {}", manifest.files.len(), key.id().to_hex());
    Ok(())
}
