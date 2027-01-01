// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Helpers shared by the weave-* test binaries.
#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use traceweave_weave_import::assess::KeysetFile;
use traceweave_weave_import::hyphaweave_verify::{report_json, ContainerInput};

pub struct Sandbox {
    pub root: PathBuf,
}

impl Sandbox {
    pub fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "traceweave-weave-{}-{}-{}",
            name,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        Self { root }
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

pub struct Run {
    pub code: i32,
    pub json: serde_json::Value,
    pub stderr: String,
}

pub fn node(args: &[&str]) -> Run {
    let output = Command::new(env!("CARGO_BIN_EXE_traceweave-node"))
        .args(args)
        .output()
        .expect("node binary runs");
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    Run {
        code: output.status.code().unwrap_or(-1),
        json: serde_json::from_str(&stdout).unwrap_or(serde_json::Value::Null),
        stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
    }
}

pub fn s(path: &Path) -> &str {
    path.to_str().unwrap()
}

pub fn init(dir: &Path) {
    let run = node(&[
        "init",
        "--dir",
        s(dir),
        "--key-files",
        "true",
        "--at",
        "1000",
    ]);
    assert_eq!(run.code, 0, "init: {}", run.stderr);
}

pub fn import(dir: &Path, input: &Path, at: &str) -> Run {
    node(&[
        "weave-import",
        "--dir",
        s(dir),
        "--in",
        s(input),
        "--at",
        at,
        "--accept-retired-format",
        "true",
    ])
}

pub fn trust(dir: &Path, declaration: &Path) -> Run {
    node(&[
        "weave-trust",
        "--dir",
        s(dir),
        "--declaration",
        s(declaration),
        "--at",
        "2000",
    ])
}

pub fn list(dir: &Path) -> serde_json::Value {
    let run = node(&["weave-list", "--dir", s(dir)]);
    assert_eq!(run.code, 0, "weave-list: {}", run.stderr);
    run.json
}

pub fn vectors() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../weave_import/tests/fixtures/hyphaweave-7353a1f/vectors")
}

/// The two forged containers of S-20, which the embedded verifier calls valid.
pub fn forged() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../weave_import/tests/fixtures/hyphaweave-b8f313a/vectors/key-lifecycle")
}

pub fn human_1() -> PathBuf {
    vectors().join("keys/keyset/key-declared-human-1.json")
}

pub fn tree(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        for entry in std::fs::read_dir(&current).unwrap() {
            let path = entry.unwrap().path();
            if std::fs::symlink_metadata(&path).unwrap().is_dir() {
                stack.push(path);
            } else {
                out.insert(
                    path.strip_prefix(dir)
                        .unwrap()
                        .to_string_lossy()
                        .to_string(),
                    std::fs::read(&path).unwrap(),
                );
            }
        }
    }
    out
}

pub fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target).unwrap();
        }
    }
}

/// The report H1 gives on the original input (what `hyphaweave-verify-rs container` prints).
pub fn direct_report(input: &Path, keyset: &[&Path], previous: Option<&Path>) -> Vec<u8> {
    let keyset: Vec<KeysetFile> = keyset
        .iter()
        .map(|path| KeysetFile::content_addressed(std::fs::read(path).unwrap()))
        .collect();
    let mut sorted = keyset;
    sorted.sort_by(|left, right| left.name.cmp(&right.name));
    let open = |path: &Path| {
        if path.is_dir() {
            ContainerInput::Directory(path.to_path_buf())
        } else {
            ContainerInput::Zip(std::fs::read(path).unwrap())
        }
    };
    let report =
        traceweave_weave_import::assess::verify(&open(input), &sorted, previous.map(open)).unwrap();
    report_json::to_bytes(&report)
}

pub fn stored_report(dir: &Path, stored_at: &str) -> Vec<u8> {
    let bundle = dir.join("weave").join(stored_at);
    let meta: serde_json::Value =
        serde_json::from_slice(&std::fs::read(bundle.join("traceweave/meta.json")).unwrap())
            .unwrap();
    std::fs::read(bundle.join(meta["report"]["path"].as_str().unwrap())).unwrap()
}

/// Every weave audit reference matches the node's chain, and every chain entry after
/// `baseline` is referenced by stored weave metadata.
pub fn audit_consistent(listing: &serde_json::Value, baseline: u64) {
    assert_eq!(listing["audit_verified"], true);
    assert_eq!(
        listing["audit_refs_mismatching"].as_array().unwrap().len(),
        0,
        "{}",
        listing["audit_refs_mismatching"]
    );
    let referenced: BTreeSet<u64> = listing["audit_refs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|reference| reference["audit"]["seq"].as_u64().unwrap())
        .collect();
    let length = listing["audit_length"].as_u64().unwrap();
    for seq in baseline + 1..=length {
        assert!(
            referenced.contains(&seq),
            "audit entry {seq} has no stored weave record"
        );
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    traceweave_crypto::encoding::hex(&traceweave_crypto::hash::sha256(bytes))
}

/// A minimal deterministic STORED zip of `files` (relative path → bytes), in path order: no
/// extra fields, DOS date 1980-01-01, Unix regular-file mode. It satisfies the §11.9 rules.
pub fn stored_zip(files: &BTreeMap<String, Vec<u8>>) -> Vec<u8> {
    fn u16le(out: &mut Vec<u8>, value: u16) {
        out.extend_from_slice(&value.to_le_bytes());
    }
    fn u32le(out: &mut Vec<u8>, value: u32) {
        out.extend_from_slice(&value.to_le_bytes());
    }
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in files {
        let offset = out.len() as u32;
        let crc = traceweave_weave_import::hyphaweave_verify::zip::crc32(data);
        u32le(&mut out, 0x0403_4b50);
        u16le(&mut out, 20);
        u16le(&mut out, 0);
        u16le(&mut out, 0);
        u16le(&mut out, 0);
        u16le(&mut out, 0x0021);
        u32le(&mut out, crc);
        u32le(&mut out, data.len() as u32);
        u32le(&mut out, data.len() as u32);
        u16le(&mut out, name.len() as u16);
        u16le(&mut out, 0);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);

        u32le(&mut central, 0x0201_4b50);
        u16le(&mut central, (3 << 8) | 20);
        u16le(&mut central, 20);
        u16le(&mut central, 0);
        u16le(&mut central, 0);
        u16le(&mut central, 0);
        u16le(&mut central, 0x0021);
        u32le(&mut central, crc);
        u32le(&mut central, data.len() as u32);
        u32le(&mut central, data.len() as u32);
        u16le(&mut central, name.len() as u16);
        u16le(&mut central, 0);
        u16le(&mut central, 0);
        u16le(&mut central, 0);
        u16le(&mut central, 0);
        u32le(&mut central, 0o100_644 << 16);
        u32le(&mut central, offset);
        central.extend_from_slice(name.as_bytes());
    }
    let central_offset = out.len() as u32;
    let central_size = central.len() as u32;
    out.extend_from_slice(&central);
    u32le(&mut out, 0x0605_4b50);
    u16le(&mut out, 0);
    u16le(&mut out, 0);
    u16le(&mut out, files.len() as u16);
    u16le(&mut out, files.len() as u16);
    u32le(&mut out, central_size);
    u32le(&mut out, central_offset);
    u16le(&mut out, 0);
    out
}

/// The J1a sample directory: `J1_FIXTURES_DIR`, else the read-only Koinoweave checkout
/// `~/Documents/koinoweave/fixtures/weave-record/j1`. The J1 tests are `#[ignore]`d (the
/// samples are not in this repository, ruling F3 乙) and fail, not skip, when it is missing.
pub fn j1() -> PathBuf {
    let dir = match std::env::var_os("J1_FIXTURES_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => PathBuf::from(std::env::var_os("HOME").expect("HOME"))
            .join("Documents/koinoweave/fixtures/weave-record/j1"),
    };
    assert!(
        dir.join("container-1/manifest.json").is_file(),
        "J1 fixtures not found at {} (set J1_FIXTURES_DIR)",
        dir.display()
    );
    dir
}

pub const J1_C1_DIGEST: &str =
    "sha256:bd6785fe58b486e0c93e9cd883c50f4d9cccd440ac0d9a4ad000be201326bd4b";
pub const J1_C2_DIGEST: &str =
    "sha256:d514554910cf3be1a0224079af2c35eacf9ff467acb437efc96da6c7df5c3611";

/// A copy of `from` whose manifest signature entry names an undeclared key. The signature file
/// is not covered by the manifest digest (§11.3), so anyone can make this from a public export
/// without any private key; H1 says `unverifiable` with `E_KEY_UNKNOWN`.
pub fn copy_with_unknown_signing_key(from: &Path, to: &Path) {
    copy_tree(from, to);
    let path = to.join("signatures/manifest.sig.json");
    let text = std::fs::read_to_string(&path).unwrap();
    let start = text.find("\"key\":\"").unwrap() + "\"key\":\"".len();
    let end = start + text[start..].find('"').unwrap();
    let tampered = format!(
        "{}ed25519:00000000000000000000000000000000{}",
        &text[..start],
        &text[end..]
    );
    assert_ne!(tampered, text);
    std::fs::write(&path, tampered).unwrap();
}

pub fn audit_payload(meta_path: &Path, prefix: &str) -> serde_json::Value {
    let meta: serde_json::Value =
        serde_json::from_slice(&std::fs::read(meta_path).unwrap()).unwrap();
    let payload = meta["audit"]["payload"].as_str().unwrap();
    serde_json::from_str(payload.strip_prefix(prefix).unwrap()).unwrap()
}

/// Containers of `weave-record/2` and their policy.
pub fn weave2() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../weave_import/tests/fixtures/weave2")
}

/// 2027-06-01T00:00:00Z, the time of the fixture policy, `seconds` later.
pub fn at2(seconds: i64) -> String {
    (1_811_808_000_000 + seconds * 1000).to_string()
}

pub fn import2(dir: &Path, input: &Path, policy: &Path, at: &str) -> Run {
    node(&[
        "weave2-import",
        "--dir",
        s(dir),
        "--in",
        s(input),
        "--policy",
        s(policy),
        "--at",
        at,
    ])
}

pub fn list2(dir: &Path) -> serde_json::Value {
    let run = node(&["weave2-list", "--dir", s(dir)]);
    assert_eq!(run.code, 0, "weave2-list: {}", run.stderr);
    run.json
}
