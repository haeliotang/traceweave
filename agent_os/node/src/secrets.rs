// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Secrets typed or stored by the user: passphrases, tokens, recovery codes.
//!
//! Every program on the machine can read another program's arguments, so a secret given there is
//! refused. For a secret called NAME the options are `--NAME-stdin true`, `--NAME-file PATH`
//! (0600), `--NAME-env VARIABLE` and, on macOS, `--NAME-keychain SERVICE [--NAME-account A]`.

use super::{files, Args, NodeResult};
use std::io::Read;
use std::path::Path;
use zeroize::Zeroizing;

pub type Text = Zeroizing<String>;

const MAX_BYTES: u64 = 64 * 1024;
/// Every option whose value would be a secret.
const NAMES: &[&str] = &["passphrase", "seal-passphrase", "token", "tokens", "recovery-code", "recovery-secret"];

pub fn refuse_in_arguments(args: &Args) -> NodeResult<()> {
    match NAMES.iter().find(|name| args.optional(name).is_some()) {
        Some(name) => Err(format!(
            "--{name} is refused: other programs can read command line arguments; use --{name}-stdin true, --{name}-file or --{name}-env"
        )),
        None => Ok(()),
    }
}

fn utf8(bytes: Vec<u8>, what: &str) -> NodeResult<Text> {
    let bytes = Zeroizing::new(bytes);
    let text = std::str::from_utf8(&bytes).map_err(|_| format!("{what} is not text"))?;
    Ok(Zeroizing::new(text.trim_end_matches(['\r', '\n']).to_string()))
}

/// The secret called `name`, or `None` if no option for it was given.
pub fn optional(args: &Args, name: &str) -> NodeResult<Option<Text>> {
    let option = |source: &str| args.optional(&format!("{name}-{source}"));
    let sources: Vec<&str> = ["stdin", "file", "env", "keychain"].into_iter().filter(|source| option(source).is_some()).collect();
    let source = match sources.as_slice() {
        [] => return Ok(None),
        [source] => *source,
        _ => return Err(format!("give --{name} in one way only, not {}", sources.join(" and "))),
    };
    let value = option(source).unwrap_or_default();
    let text = match source {
        "stdin" => {
            if value != "true" {
                return Err(format!("--{name}-stdin must be true"));
            }
            let others = NAMES.iter().filter(|other| args.optional(&format!("{other}-stdin")).is_some());
            if others.count() > 1 {
                return Err("only one secret can come from standard input".to_string());
            }
            let mut bytes = Zeroizing::new(Vec::new());
            std::io::stdin()
                .take(MAX_BYTES + 1)
                .read_to_end(&mut bytes)
                .map_err(|error| format!("read {name} from standard input: {error}"))?;
            if bytes.len() as u64 > MAX_BYTES {
                return Err(format!("{name} is too long"));
            }
            utf8(std::mem::take(&mut *bytes), name)?
        }
        "file" => {
            let bytes = files::read_private(Path::new(value), &format!("{name} file"))
                .map_err(|error| format!("read {name} file: {error}"))?;
            utf8(bytes, name)?
        }
        "env" => Zeroizing::new(std::env::var(value).map_err(|_| format!("environment variable {value} is not set"))?),
        _ => keychain(value, option("account").unwrap_or("traceweave"))?,
    };
    if text.is_empty() {
        return Err(format!("the {name} is empty"));
    }
    Ok(Some(text))
}

pub fn required(args: &Args, name: &str) -> NodeResult<Text> {
    optional(args, name)?
        .ok_or_else(|| format!("missing {name}: use --{name}-stdin true, --{name}-file or --{name}-env"))
}

/// An item the user made. The node's own keys go through `keys.rs`.
#[cfg(target_os = "macos")]
fn keychain(service: &str, account: &str) -> NodeResult<Text> {
    let output = std::process::Command::new("/usr/bin/security")
        .args(["find-generic-password", "-s", service, "-a", account, "-w"])
        .args(std::env::var_os("TRACEWEAVE_KEYCHAIN"))
        .output()
        .map_err(|error| format!("security tool: {error}"))?;
    if !output.status.success() {
        return Err(format!("keychain item {service}: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    utf8(output.stdout, "keychain item")
}

#[cfg(not(target_os = "macos"))]
fn keychain(_: &str, _: &str) -> NodeResult<Text> {
    Err("keychain options are only supported on macOS".to_string())
}

/// What a bearer token opens: its label for the log, the token, and the device it belongs to.
pub type Token = (String, Text, Option<String>);

const MIN_TOKEN: usize = 16;

/// The token this node presents to a peer.
pub fn token(args: &Args) -> NodeResult<Option<Text>> {
    let token = optional(args, "token")?;
    if token.as_ref().is_some_and(|token| token.len() < MIN_TOKEN) {
        return Err("token must be at least 16 characters".to_string());
    }
    Ok(token)
}

/// The tokens a server accepts: `--token-*` for one, `--tokens-*` for a list separated by commas
/// or lines. An entry is `token`, `label:token` or `label:token:device-id`.
pub fn accepted_tokens(args: &Args) -> NodeResult<Vec<Token>> {
    let mut entries: Vec<Text> = token(args)?.into_iter().collect();
    if let Some(list) = optional(args, "tokens")? {
        entries.extend(
            list.split([',', '\n', '\r'])
                .map(str::trim)
                .filter(|entry| !entry.is_empty())
                .map(|entry| Zeroizing::new(entry.to_string())),
        );
    }
    entries.sort_by(|left, right| left.as_str().cmp(right));
    entries.dedup();
    let mut tokens = Vec::new();
    for entry in entries {
        let mut parts = entry.splitn(3, ':');
        let (label, secret, device) = match (parts.next(), parts.next(), parts.next()) {
            (Some(label), Some(secret), device) if !label.is_empty() => (label, secret, device.map(str::to_string)),
            _ => ("default", entry.as_str(), None),
        };
        if secret.len() < MIN_TOKEN {
            return Err("tokens must be at least 16 characters".to_string());
        }
        tokens.push((label.to_string(), Zeroizing::new(secret.to_string()), device));
    }
    Ok(tokens)
}
