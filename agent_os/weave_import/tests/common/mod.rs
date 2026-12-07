// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Shared test helpers. Not every test binary uses every helper.
#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use traceweave_weave_import::assess::KeysetFile;
use traceweave_weave_import::port::{FsPort, WeavePort};
use traceweave_weave_import::store::{Store, VecAudit};

/// The copied Hyphaweave vectors (`tests/fixtures/hyphaweave-0a417e3/vectors`).
pub fn vectors() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/hyphaweave-0a417e3/vectors")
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

/// A scratch directory under the system temporary directory, removed on drop.
pub struct Scratch {
    pub root: PathBuf,
}

impl Scratch {
    pub fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "traceweave-weave-import-{name}-{}-{}",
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

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// A filesystem store in `dir` plus an in-memory audit chain.
pub fn fs_store(dir: &Path) -> (Store<FsPort>, VecAudit) {
    (Store::new(FsPort::open(dir).unwrap()), VecAudit::default())
}

/// Writes keyset files into a store's `keyset/` directly (test setup only).
pub fn seed_keyset<P: WeavePort>(store: &mut Store<P>, files: &[Vec<u8>]) {
    for bytes in files {
        let file = KeysetFile::content_addressed(bytes.clone());
        store
            .port_mut()
            .write_atomic(&format!("keyset/{}", file.name), &file.bytes)
            .unwrap();
    }
}

/// The `*.json` files of a directory, in name order.
pub fn read_keyset_dir(dir: &Path) -> Vec<Vec<u8>> {
    let mut names: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    names.sort();
    names
        .iter()
        .map(|path| std::fs::read(path).unwrap())
        .collect()
}

/// Every regular file below `dir`, relative path → bytes.
pub fn tree(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        for entry in std::fs::read_dir(&current).unwrap() {
            let path = entry.unwrap().path();
            let metadata = std::fs::symlink_metadata(&path).unwrap();
            if metadata.is_dir() {
                stack.push(path);
            } else {
                let relative = path
                    .strip_prefix(dir)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.insert(relative, std::fs::read(&path).unwrap());
            }
        }
    }
    out
}

/// Every path (files and directories) below `dir`.
pub fn listing(dir: &Path) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let Ok(reader) = std::fs::read_dir(&current) else {
            continue;
        };
        for entry in reader {
            let path = entry.unwrap().path();
            out.insert(
                path.strip_prefix(dir)
                    .unwrap()
                    .to_string_lossy()
                    .to_string(),
            );
            if std::fs::symlink_metadata(&path).unwrap().is_dir() {
                stack.push(path);
            }
        }
    }
    out
}

/// Copies a directory tree.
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
        let crc = hyphaweave_verify::zip::crc32(data);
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

/// A report's aggregated error set (container ∪ records) as strings.
pub fn aggregated_errors(report: &serde_json::Value) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for code in report["container"]["errors"]
        .as_array()
        .into_iter()
        .flatten()
    {
        out.insert(code.as_str().unwrap().to_string());
    }
    for record in report["records"].as_array().into_iter().flatten() {
        for code in record["errors"].as_array().into_iter().flatten() {
            out.insert(code.as_str().unwrap().to_string());
        }
    }
    out
}

/// A report's aggregated notice set.
pub fn aggregated_notices(report: &serde_json::Value) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for code in report["container"]["notices"]
        .as_array()
        .into_iter()
        .flatten()
    {
        out.insert(code.as_str().unwrap().to_string());
    }
    for record in report["records"].as_array().into_iter().flatten() {
        for code in record["notices"].as_array().into_iter().flatten() {
            out.insert(code.as_str().unwrap().to_string());
        }
    }
    out
}
