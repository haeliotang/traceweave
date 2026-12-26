// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Real TLS handshakes in memory: what is negotiated, and who is refused.
#![cfg(feature = "tls")]

use rustls::{ClientConnection, NamedGroup, ServerConnection};
use std::sync::Arc;
use traceweave_crypto::policy::KeyUsage;
use traceweave_crypto::{tls, KeyId, PublicKey, SigningKey};

#[derive(Debug)]
struct Only(KeyId);
impl tls::PeerPolicy for Only {
    fn allow(&self, device: &PublicKey) -> Result<(), String> {
        if device.id() == self.0 { Ok(()) } else { Err("device is not trusted".into()) }
    }
}

fn device() -> SigningKey {
    SigningKey::from_secret(KeyUsage::Device, &SigningKey::generate_secret(KeyUsage::Device).unwrap()).unwrap()
}

fn only(key: &SigningKey) -> Arc<Only> {
    Arc::new(Only(key.public().id()))
}

fn name() -> rustls::pki_types::ServerName<'static> {
    "traceweave".try_into().unwrap()
}

/// Run both sides until they finish or one of them fails.
fn shake(client: &mut ClientConnection, server: &mut ServerConnection) -> Result<(), rustls::Error> {
    for _ in 0..12 {
        let mut wire = Vec::new();
        while client.wants_write() {
            client.write_tls(&mut wire).unwrap();
        }
        let mut input = &wire[..];
        while !input.is_empty() {
            server.read_tls(&mut input).unwrap();
            server.process_new_packets()?;
        }
        let mut wire = Vec::new();
        while server.wants_write() {
            server.write_tls(&mut wire).unwrap();
        }
        let mut input = &wire[..];
        while !input.is_empty() {
            client.read_tls(&mut input).unwrap();
            client.process_new_packets()?;
        }
        if !client.is_handshaking() && !server.is_handshaking() && !client.wants_write() && !server.wants_write() {
            return Ok(());
        }
    }
    panic!("handshake did not finish");
}

#[test]
fn negotiates_the_hybrid_group_and_shares_a_binding() {
    let (alice, bob) = (device(), device());
    let client = tls::client_config(&alice, only(&bob)).unwrap();
    let server = tls::server_config(&bob, only(&alice)).unwrap();
    let mut bindings = std::collections::BTreeSet::new();
    for _ in 0..2 {
        let mut c = ClientConnection::new(client.clone(), name()).unwrap();
        let mut s = ServerConnection::new(server.clone()).unwrap();
        assert!(tls::require_hybrid(&c).is_err(), "nothing is negotiated yet");
        shake(&mut c, &mut s).unwrap();
        assert_eq!(c.negotiated_key_exchange_group().unwrap().name(), NamedGroup::X25519MLKEM768);
        assert_eq!(c.handshake_kind(), Some(rustls::HandshakeKind::Full), "resumption is off");
        assert_eq!(tls::device_key(&s.peer_certificates().unwrap()[0]).unwrap(), *alice.public());
        let binding = tls::channel_binding(&c, b"test").unwrap();
        assert_eq!(binding, tls::channel_binding(&s, b"test").unwrap());
        assert_ne!(binding, tls::channel_binding(&s, b"other").unwrap());
        assert!(bindings.insert(binding), "a binding must belong to one connection");
    }
}

#[test]
fn untrusted_devices_are_refused_in_both_directions() {
    let (alice, bob, eve) = (device(), device(), device());
    let run = |client: &SigningKey, expects: &SigningKey, server: &SigningKey, allows: &SigningKey| {
        let mut c = ClientConnection::new(tls::client_config(client, only(expects)).unwrap(), name()).unwrap();
        let mut s = ServerConnection::new(tls::server_config(server, only(allows)).unwrap()).unwrap();
        shake(&mut c, &mut s)
    };
    run(&alice, &bob, &bob, &alice).unwrap();
    assert!(run(&eve, &bob, &bob, &alice).is_err());
    assert!(run(&alice, &bob, &eve, &alice).is_err());
}

#[test]
fn a_classical_only_peer_cannot_connect() {
    use rustls::crypto::aws_lc_rs as lc;
    let (alice, bob) = (device(), device());
    #[derive(Debug)]
    struct Anything;
    impl rustls::client::danger::ServerCertVerifier for Anything {
        fn verify_server_cert(&self, _: &rustls::pki_types::CertificateDer<'_>, _: &[rustls::pki_types::CertificateDer<'_>], _: &rustls::pki_types::ServerName<'_>, _: &[u8], _: rustls::pki_types::UnixTime) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
            Ok(rustls::client::danger::ServerCertVerified::assertion())
        }
        fn verify_tls12_signature(&self, _: &[u8], _: &rustls::pki_types::CertificateDer<'_>, _: &rustls::DigitallySignedStruct) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
            Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
        }
        fn verify_tls13_signature(&self, _: &[u8], _: &rustls::pki_types::CertificateDer<'_>, _: &rustls::DigitallySignedStruct) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
            Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
        }
        fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
            lc::default_provider().signature_verification_algorithms.supported_schemes()
        }
    }
    let provider = rustls::crypto::CryptoProvider {
        kx_groups: vec![lc::kx_group::X25519, lc::kx_group::SECP256R1],
        ..lc::default_provider()
    };
    let old = rustls::ClientConfig::builder_with_provider(Arc::new(provider))
        .with_protocol_versions(&[&rustls::version::TLS13])
        .unwrap()
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Anything))
        .with_no_client_auth();
    let mut c = ClientConnection::new(Arc::new(old), name()).unwrap();
    let mut s = ServerConnection::new(tls::server_config(&bob, only(&alice)).unwrap()).unwrap();
    let error = shake(&mut c, &mut s).unwrap_err();
    assert!(matches!(error, rustls::Error::PeerIncompatible(_)), "{error:?}");
}

#[test]
fn a_certificate_without_the_device_statement_is_refused() {
    let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ML_DSA_65).unwrap();
    let bare = rcgen::CertificateParams::default().self_signed(&key).unwrap();
    assert!(tls::device_key(bare.der()).is_err());
}
