// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Test-only owner of an Edge approval (`security/CRYPTO-ARCHITECTURE.md`, section 8).
//!
//!     approval_fixture keygen PREFIX                      writes PREFIX.key (0600) and PREFIX.pub
//!     approval_fixture sign KEY OWNER proof|compute PIN   body on stdin, signature on stdout
//!
//! It is an example so that no release contains it. The key file is not encrypted: use it only
//! for synthetic owners. It signs what it is given, also bodies the app must refuse.

use std::fs::OpenOptions;
use std::io::{Read, Write};
use traceweave_crypto::encoding::Writer;
use traceweave_crypto::policy::purpose;
use traceweave_crypto::{KeyUsage, SigningKey};
use zeroize::Zeroizing;

const MAX_BODY: u64 = 4_096;
const USAGE: &str = "usage: approval_fixture keygen PREFIX | sign KEY OWNER proof|compute PIN";

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn create(path: &str, mode: u32, content: &[u8]) -> Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, mode);
    #[cfg(not(unix))]
    let _ = mode;
    Ok(options.open(path)?.write_all(content)?)
}

fn keygen(prefix: &str) -> Result<()> {
    let secret = SigningKey::generate_secret(KeyUsage::Approval)?;
    let key = SigningKey::from_secret(KeyUsage::Approval, &secret)?;
    create(&format!("{prefix}.key"), 0o600, &secret)?;
    create(&format!("{prefix}.pub"), 0o644, key.public().encode())
}

fn sign(key: &str, owner: &str, purpose: &str, pin: &str) -> Result<()> {
    let owner = match owner {
        "0" => 0u8,
        "1" => 1,
        _ => return Err("owner is 0 or 1".into()),
    };
    let purpose = match purpose {
        "proof" => purpose::PROOF_APPROVAL,
        "compute" => purpose::COMPUTE_APPROVAL,
        _ => return Err("purpose is proof or compute".into()),
    };
    let key = SigningKey::from_secret(KeyUsage::Approval, &Zeroizing::new(std::fs::read(key)?))?;
    let mut body = Vec::new();
    std::io::stdin().take(MAX_BODY + 1).read_to_end(&mut body)?;
    if body.len() as u64 > MAX_BODY {
        return Err("body is too large".into());
    }
    let message = Writer::new().u8(owner).raw(pin.as_bytes()).raw(&body).finish();
    Ok(std::io::stdout().write_all(&key.sign(purpose, &message)?)?)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        ["keygen", prefix] => keygen(prefix),
        ["sign", key, owner, purpose, pin] => sign(key, owner, purpose, pin),
        _ => Err(USAGE.into()),
    };
    if let Err(error) = result {
        eprintln!("{error}");
        std::process::exit(2);
    }
}
