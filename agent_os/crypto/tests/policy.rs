// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! `security/crypto-policy.json` is what the Java, Python and CI checks read. It must say the
//! same as the code.

use traceweave_crypto::policy::{approved, purpose, KeyUsage, Kind, Status, REGISTRY};
use traceweave_crypto::CryptoError;

#[test]
fn the_published_policy_matches_the_registry() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../security/crypto-policy.json");
    let policy: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let published: Vec<_> = policy["suites"].as_array().unwrap().iter().map(|suite| {
        let text = |name: &str| suite[name].as_str().unwrap().to_string();
        (text("id"), text("name"), text("kind"), text("status"), suite["pq_category"].as_u64().unwrap(), text("standard"))
    }).collect();
    let code: Vec<_> = REGISTRY.iter().map(|suite| (
        format!("0x{:04x}", suite.id),
        suite.name.to_string(),
        match suite.kind { Kind::Signature => "signature", Kind::Envelope => "envelope", Kind::KeyExchange => "key-exchange" }.to_string(),
        match suite.status { Status::Approved => "approved", Status::Deprecated => "deprecated", Status::Forbidden => "forbidden" }.to_string(),
        u64::from(suite.pq_category),
        suite.standard.to_string(),
    )).collect();
    assert_eq!(published, code);
    let usages = [
        ("identity", KeyUsage::Identity), ("recovery", KeyUsage::Recovery), ("device", KeyUsage::Device),
        ("release", KeyUsage::Release), ("approval", KeyUsage::Approval),
    ];
    assert_eq!(policy["key_usages"].as_object().unwrap().len(), usages.len());
    assert!(KeyUsage::from_byte(usages.len() as u8 + 1).is_err(), "all usages are listed");
    for (name, usage) in usages {
        let ids: Vec<_> = usage.suites().iter().map(|suite| format!("0x{:04x}", suite.id)).collect();
        assert_eq!(policy["key_usages"][name], serde_json::json!(ids), "{name}");
    }
    let contexts: Vec<_> = policy["purposes"].as_array().unwrap().iter().map(|value| value.as_str().unwrap()).collect();
    assert_eq!(contexts, purpose::ALL.iter().map(|purpose| purpose.context()).collect::<Vec<_>>());
}

#[test]
fn only_approved_suites_of_the_right_kind_pass() {
    for suite in REGISTRY {
        for kind in [Kind::Signature, Kind::Envelope, Kind::KeyExchange] {
            assert_eq!(approved(suite.id, kind).is_ok(), suite.kind == kind && suite.status == Status::Approved);
        }
        if suite.status == Status::Approved {
            assert!(suite.pq_category >= 3);
        }
    }
    for id in 0..=u16::MAX {
        if REGISTRY.iter().all(|suite| suite.id != id) {
            assert_eq!(approved(id, Kind::Signature), Err(CryptoError::UnknownSuite(id)));
        }
    }
}
