// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Small files the owner signs with the identity key: the adapter list and pin files.
//!
//! A signature alone does not say that a file is the latest one, so each carries a sequence
//! number, and a node remembers the highest it accepted, in its sealed state.

use super::identity::text;
use super::state::Node;
use super::{read_file, write_file, Args, ExternalAdapter, NodeResult};
use serde::{Deserialize, Serialize};
use std::path::Path;
use traceweave_crypto::encoding::{hex, unhex, Writer};
use traceweave_crypto::hash::sha384;
use traceweave_crypto::policy::{purpose, Purpose};
use traceweave_crypto::sign::MAX_COMPOSITE_SIGNATURE;

const VERSION: u32 = 2;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Signature {
    version: u32,
    purpose: String,
    signer_key_id: String,
    sequence: u64,
    content_sha384: String,
    signature: String,
}

fn message(signer: &[u8; 48], sequence: u64, digest: &[u8; 48]) -> Vec<u8> {
    Writer::new().raw(b"TWPF2").raw(signer).u64(sequence).raw(digest).finish()
}

fn sign(node: &mut Node, purpose: Purpose, scope: &str, content: &[u8]) -> NodeResult<Signature> {
    let key = node.identity_key()?;
    let sequence = node.local.signed_files.get(scope).copied().unwrap_or(0) + 1;
    let digest = sha384(content);
    let signature = key.sign(purpose, &message(key.public().id().as_bytes(), sequence, &digest)).map_err(text)?;
    node.local.signed_files.insert(scope.to_string(), sequence);
    Ok(Signature {
        version: VERSION,
        purpose: purpose.context().to_string(),
        signer_key_id: key.public().id().to_hex(),
        sequence,
        content_sha384: hex(&digest),
        signature: hex(&signature),
    })
}

impl Signature {
    /// Accept only the current identity key, this purpose, this content, and no older sequence.
    fn check(&self, node: &Node, purpose: Purpose, scope: &str, content: &[u8]) -> NodeResult<()> {
        if self.version != VERSION {
            return Err(format!("unsupported signature version {}", self.version));
        }
        if self.purpose != purpose.context() {
            return Err("signed for another purpose".to_string());
        }
        let key = node.book()?.identity_key();
        if self.signer_key_id != key.id().to_hex() {
            return Err("not signed by the current identity key".to_string());
        }
        if self.signature.len() > 2 * MAX_COMPOSITE_SIGNATURE {
            return Err("signature is too long".to_string());
        }
        let digest = sha384(content);
        if self.content_sha384 != hex(&digest) {
            return Err("the content was changed after signing".to_string());
        }
        key.verify(purpose, &message(key.id().as_bytes(), self.sequence, &digest), &unhex(&self.signature).map_err(text)?)
            .map_err(text)?;
        let held = node.local.signed_files.get(scope).copied().unwrap_or(0);
        if self.sequence < held {
            return Err(format!("sequence {} is older than {held}, which this node already accepted", self.sequence));
        }
        Ok(())
    }
}

const ADAPTERS: &str = "adapters";

pub struct Adapters {
    pub list: Vec<ExternalAdapter>,
    pub signed: bool,
    sequence: Option<u64>,
}

impl Adapters {
    /// Remember the sequence, so that an older signed list is refused from now on.
    pub fn remember(&self, node: &mut Node) {
        if let Some(sequence) = self.sequence {
            node.local.signed_files.insert(ADAPTERS.to_string(), sequence);
        }
    }
}

/// `adapters.json`, checked against `adapters.sig` if there is one or if one is required.
pub fn load_adapters(node: &Node) -> NodeResult<Adapters> {
    let path = node.dir.join("adapters.json");
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Adapters { list: Vec::new(), signed: false, sequence: None });
        }
        Err(error) => return Err(format!("read adapters.json: {error}")),
    };
    let sequence = match std::fs::read(node.dir.join("adapters.sig")) {
        Ok(signature) => {
            let signature: Signature =
                serde_json::from_slice(&signature).map_err(|error| format!("adapters.sig does not verify: {error}"))?;
            signature
                .check(node, purpose::ADAPTERS, ADAPTERS, &bytes)
                .map_err(|error| format!("adapters.sig does not verify: {error}"))?;
            Some(signature.sequence)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(format!("read adapters.sig: {error}")),
    };
    if sequence.is_none() {
        let required = node.state.policies.get("require_signed_adapters") == Some(&true)
            || node.dir.join(".require-signed-adapters").exists();
        if required {
            return Err("this node requires a signed adapters.json (run sign-adapters)".to_string());
        }
        // Removing the signature must not be a way around it.
        if node.local.signed_files.contains_key(ADAPTERS) {
            return Err("adapters.json was signed before and its signature is missing (run sign-adapters)".to_string());
        }
    }
    let list: Vec<ExternalAdapter> =
        serde_json::from_slice(&bytes).map_err(|error| format!("adapters.json: {error}"))?;
    super::check_adapters(&list)?;
    Ok(Adapters { list, signed: sequence.is_some(), sequence })
}

pub fn command_sign_adapters(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let bytes =
        std::fs::read(node.dir.join("adapters.json")).map_err(|error| format!("read adapters.json: {error}"))?;
    // Parse first so a malformed manifest is never signed.
    let _: Vec<ExternalAdapter> =
        serde_json::from_slice(&bytes).map_err(|error| format!("adapters.json: {error}"))?;
    let signature = sign(&mut node, purpose::ADAPTERS, ADAPTERS, &bytes)?;
    node.state.audit.append(format!("signed-adapters:{}", signature.sequence).as_bytes());
    // The signature first: if the save fails, the old sequence still accepts the new file.
    let path = node.dir.join("adapters.sig");
    write_file(&path.to_string_lossy(), &serde_json::to_vec_pretty(&signature).map_err(text)?)?;
    node.save()?;
    Ok(serde_json::json!({
        "signed": true,
        "bytes": bytes.len(),
        "sequence": signature.sequence,
        "signer_key_id": signature.signer_key_id,
    })
    .to_string())
}

/// What `sync-url` expects of a peer.
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Pin {
    pub max_age_ms: Option<u64>,
    pub expected_device_id: Option<String>,
    pub expected_device_key_id: Option<String>,
    pub expected_identity: Option<String>,
    pub expected_audit_head: Option<String>,
    pub expected_policies_sha256: Option<String>,
    pub expected_state_sha256: Option<String>,
}

fn parse_pin(bytes: &[u8]) -> NodeResult<Pin> {
    let value: serde_json::Value = serde_json::from_slice(bytes).map_err(|error| format!("pin file: {error}"))?;
    let object = value.as_object().ok_or("pin file must be a JSON object")?;
    if object.get("version").and_then(serde_json::Value::as_u64) != Some(1) {
        return Err("pin version must be 1".to_string());
    }
    for (key, item) in object {
        let digits = match key.as_str() {
            "version" => continue,
            "max_age_ms" => {
                if item.as_u64().filter(|value| *value > 0).is_none() {
                    return Err("pin max_age_ms must be a positive integer".to_string());
                }
                continue;
            }
            "expected_device_id" => None,
            "expected_device_key_id" | "expected_identity" => Some(96),
            "expected_audit_head" | "expected_policies_sha256" | "expected_state_sha256" => Some(64),
            _ => return Err(format!("unknown pin key: {key}")),
        };
        let text = item.as_str().ok_or_else(|| format!("pin {key} must be a string"))?;
        if let Some(digits) = digits {
            if text.len() != digits || unhex(text).is_err() {
                return Err(format!("pin {key} must be {digits} lowercase hex characters"));
            }
        }
    }
    serde_json::from_value(value).map_err(|error| format!("pin file: {error}"))
}

/// The pin travels as the exact text that was signed.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SignedPin {
    pin: String,
    signature: Signature,
}

/// Sequences are kept for each pinned device: pins for two devices do not replace each other.
fn pin_scope(pin: &Pin) -> String {
    format!("pin:{}", pin.expected_device_id.as_deref().unwrap_or(""))
}

pub fn command_pin_sign(args: &Args) -> NodeResult<String> {
    let mut node = Node::open(Path::new(args.get("dir")?))?;
    let out = args.get("out")?;
    let content = String::from_utf8(read_file(args.get("in")?)?).map_err(|_| "pin file is not text")?;
    let scope = pin_scope(&parse_pin(content.as_bytes())?);
    let signature = sign(&mut node, purpose::PIN_FILE, &scope, content.as_bytes())?;
    let (sequence, signer) = (signature.sequence, signature.signer_key_id.clone());
    node.state.audit.append(format!("signed-{scope}:{sequence}").as_bytes());
    // Save first: a number must not be used twice for two different pins.
    node.save()?;
    write_file(out, &serde_json::to_vec_pretty(&SignedPin { pin: content, signature }).map_err(text)?)?;
    Ok(serde_json::json!({"out": out, "sequence": sequence, "signer_key_id": signer}).to_string())
}

/// Read a pin file. A signed one must verify; its sequence is remembered with the next save.
pub fn load_pin(node: &mut Node, path: &str, require_signed: bool) -> NodeResult<Pin> {
    let bytes = read_file(path)?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|error| format!("pin file: {error}"))?;
    if value.get("signature").is_none() && value.get("pin").is_none() {
        if require_signed {
            return Err("pin file is not signed".to_string());
        }
        return parse_pin(&bytes);
    }
    let signed: SignedPin = serde_json::from_value(value).map_err(|error| format!("signed pin file: {error}"))?;
    let pin = parse_pin(signed.pin.as_bytes())?;
    let scope = pin_scope(&pin);
    signed
        .signature
        .check(node, purpose::PIN_FILE, &scope, signed.pin.as_bytes())
        .map_err(|error| format!("pin signature does not verify: {error}"))?;
    node.local.signed_files.insert(scope, signed.signature.sequence);
    Ok(pin)
}
