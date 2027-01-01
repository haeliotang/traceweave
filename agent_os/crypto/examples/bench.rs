// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Times and sizes of the approved suites on this machine.
//!
//! `cargo run --release --features tls --example bench [-- --json]`
//!
//! The classical handshake is a yardstick only. It is built here, not in the library, and no
//! product code can reach it.

use rustls::crypto::aws_lc_rs as lc;
use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::{ClientConnection, NamedGroup, ServerConnection};
use std::hint::black_box;
use std::sync::Arc;
use std::time::Instant;
use traceweave_crypto::envelope::{seal, unseal, Unlock};
use traceweave_crypto::kdf::{self, PassphraseProfile};
use traceweave_crypto::policy::{purpose, KeyUsage};
use traceweave_crypto::{tls, PublicKey, Purpose, SigningKey};

struct Row {
    name: String,
    runs: usize,
    median_us: f64,
    p95_us: f64,
}

/// Nearest-rank percentile of sorted samples.
fn percentile(sorted: &[f64], percent: usize) -> f64 {
    sorted[(sorted.len() * percent).div_ceil(100).max(1) - 1]
}

fn time<T>(rows: &mut Vec<Row>, name: &str, runs: usize, mut work: impl FnMut() -> T) {
    black_box(work());
    let mut samples: Vec<f64> = (0..runs)
        .map(|_| {
            let start = Instant::now();
            black_box(work());
            start.elapsed().as_secs_f64() * 1e6
        })
        .collect();
    samples.sort_by(f64::total_cmp);
    rows.push(Row { name: name.into(), runs, median_us: percentile(&samples, 50), p95_us: percentile(&samples, 95) });
}

/// Bytes sent by each side until the handshake is over.
fn shake(client: &mut ClientConnection, server: &mut ServerConnection) -> (usize, usize) {
    let (mut sent, mut received) = (0, 0);
    while client.is_handshaking() || server.is_handshaking() || client.wants_write() || server.wants_write() {
        let mut wire = Vec::new();
        while client.wants_write() {
            client.write_tls(&mut wire).expect("memory");
        }
        sent += wire.len();
        let up = wire.len();
        let mut input = &wire[..];
        while !input.is_empty() {
            server.read_tls(&mut input).expect("memory");
            server.process_new_packets().expect("server accepts");
        }
        let mut wire = Vec::new();
        while server.wants_write() {
            server.write_tls(&mut wire).expect("memory");
        }
        received += wire.len();
        assert!(up + wire.len() > 0, "the handshake is stuck");
        let mut input = &wire[..];
        while !input.is_empty() {
            client.read_tls(&mut input).expect("memory");
            client.process_new_packets().expect("client accepts");
        }
    }
    (sent, received)
}

#[derive(Debug)]
struct Only(PublicKey);
impl tls::PeerPolicy for Only {
    fn allow(&self, device: &PublicKey) -> Result<(), String> {
        if *device == self.0 { Ok(()) } else { Err("device is not trusted".into()) }
    }
}

/// X25519 with P-256 certificates on both sides, verified by the normal chain check.
fn classical() -> (Arc<rustls::ClientConfig>, Arc<rustls::ServerConfig>) {
    let provider = Arc::new(rustls::crypto::CryptoProvider {
        cipher_suites: vec![lc::cipher_suite::TLS13_AES_256_GCM_SHA384],
        kx_groups: vec![lc::kx_group::X25519],
        ..lc::default_provider()
    });
    let make = || {
        let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).expect("key");
        let params = rcgen::CertificateParams::new(vec!["traceweave".into()]).expect("name");
        let certificate = params.self_signed(&key).expect("certificate").der().clone();
        let mut roots = rustls::RootCertStore::empty();
        roots.add(certificate.clone()).expect("root");
        (certificate, PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der())), Arc::new(roots))
    };
    let (client_certificate, client_key, client_roots) = make();
    let (server_certificate, server_key, server_roots) = make();
    let verifier = rustls::server::WebPkiClientVerifier::builder_with_provider(client_roots, provider.clone())
        .build()
        .expect("verifier");
    let mut server = rustls::ServerConfig::builder_with_provider(provider.clone())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .expect("versions")
        .with_client_cert_verifier(verifier)
        .with_single_cert(vec![server_certificate], server_key)
        .expect("server");
    server.send_tls13_tickets = 0;
    let mut client = rustls::ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .expect("versions")
        .with_root_certificates(server_roots)
        .with_client_auth_cert(vec![client_certificate], client_key)
        .expect("client");
    client.resumption = rustls::client::Resumption::disabled();
    (Arc::new(client), Arc::new(server))
}

fn main() {
    let json = match std::env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [] => false,
        [flag] if flag == "--json" => true,
        _ => {
            eprintln!("usage: bench [--json]");
            std::process::exit(2);
        }
    };
    let started = Instant::now();
    let mut rows = Vec::new();
    let mut sizes: Vec<(String, usize)> = Vec::new();
    let message = [7u8; 1024];

    let suites: [(KeyUsage, Purpose, usize, usize); 2] = [
        (KeyUsage::Device, purpose::HANDOFF, 200, 300),
        (KeyUsage::Recovery, purpose::IDENTITY_RECOVERY, 10, 6),
    ];
    for (usage, purpose, key_runs, sign_runs) in suites {
        let name = usage.suite().name;
        let make = || {
            let secret = SigningKey::generate_secret(usage).expect("random");
            SigningKey::from_secret(usage, &secret).expect("key")
        };
        time(&mut rows, &format!("{name} keygen"), key_runs, make);
        let key = make();
        let signature = key.sign(purpose, &message).expect("sign");
        // `sign` verifies its own result before it returns; that time is included.
        time(&mut rows, &format!("{name} sign 1 KiB"), sign_runs, || key.sign(purpose, &message).expect("sign"));
        time(&mut rows, &format!("{name} verify 1 KiB"), 200, || {
            key.public().verify(purpose, &message, &signature).expect("verify")
        });
        sizes.push((format!("{name} secret"), SigningKey::secret_len(usage)));
        sizes.push((format!("{name} public key"), key.public().encode().len()));
        // The ECDSA part is DER, so the length varies by a few bytes.
        sizes.push((format!("{name} signature"), signature.len()));
    }

    let device = || SigningKey::from_secret(KeyUsage::Device, &SigningKey::generate_secret(KeyUsage::Device).unwrap()).unwrap();
    let (alice, bob) = (device(), device());
    let trust = |key: &SigningKey| Arc::new(Only(key.public().clone()));
    let hybrid = (
        tls::client_config(&alice, trust(&bob)).expect("client"),
        tls::server_config(&bob, trust(&alice)).expect("server"),
    );
    time(&mut rows, "device certificate issue", 100, || tls::DeviceCertificate::issue(&alice).expect("issue"));
    for (name, (client, server), group) in [
        ("tls x25519mlkem768 mutual", hybrid, NamedGroup::X25519MLKEM768),
        ("tls x25519 mutual (comparison)", classical(), NamedGroup::X25519),
    ] {
        let once = || {
            let mut c = ClientConnection::new(client.clone(), "traceweave".try_into().unwrap()).expect("client");
            let mut s = ServerConnection::new(server.clone()).expect("server");
            let bytes = shake(&mut c, &mut s);
            assert_eq!(c.negotiated_key_exchange_group().map(|used| used.name()), Some(group));
            assert_eq!(c.handshake_kind(), Some(rustls::HandshakeKind::Full));
            bytes
        };
        let (sent, received) = once();
        time(&mut rows, &format!("{name} handshake, both sides"), 200, once);
        sizes.push((format!("{name} client to server"), sent));
        sizes.push((format!("{name} server to client"), received));
    }

    let key = [9u8; 32];
    for (label, size, runs) in [("4 KiB", 4 << 10, 500), ("1 MiB", 1 << 20, 100)] {
        let content = vec![5u8; size];
        let sealed = seal(Unlock::Key(&key), purpose::SEALED_STATE, b"bench", &content).expect("seal");
        time(&mut rows, &format!("key envelope seal {label}"), runs, || {
            seal(Unlock::Key(&key), purpose::SEALED_STATE, b"bench", &content).expect("seal")
        });
        time(&mut rows, &format!("key envelope open {label}"), runs, || {
            unseal(Unlock::Key(&key), purpose::SEALED_STATE, b"bench", &sealed).expect("open")
        });
        if size == 4 << 10 {
            sizes.push(("key envelope overhead".into(), sealed.len() - size));
        }
    }
    let unlock = Unlock::Passphrase("bench passphrase, not a secret");
    let sealed = seal(unlock, purpose::SEALED_ARCHIVE, b"bench", &message).expect("seal");
    time(&mut rows, "passphrase envelope seal 1 KiB", 10, || seal(unlock, purpose::SEALED_ARCHIVE, b"bench", &message).expect("seal"));
    time(&mut rows, "passphrase envelope open 1 KiB", 10, || unseal(unlock, purpose::SEALED_ARCHIVE, b"bench", &sealed).expect("open"));
    time(&mut rows, "argon2id interactive profile", 10, || {
        kdf::passphrase(PassphraseProfile::Interactive, b"bench passphrase", &[3; 32]).expect("argon2id")
    });

    let total = started.elapsed().as_secs_f64();
    let optimized = !cfg!(debug_assertions);
    if json {
        let report = serde_json::json!({
            "format": 1,
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "release_build": optimized,
            "total_seconds": total,
            "timings": rows.iter().map(|row| serde_json::json!({
                "name": row.name, "runs": row.runs, "median_us": row.median_us, "p95_us": row.p95_us,
            })).collect::<Vec<_>>(),
            "sizes_bytes": sizes.iter().map(|(name, bytes)| (name.clone(), serde_json::json!(bytes)))
                .collect::<serde_json::Map<_, _>>(),
        });
        println!("{}", serde_json::to_string_pretty(&report).expect("json"));
        return;
    }
    println!("{} {}, release build: {optimized}", std::env::consts::OS, std::env::consts::ARCH);
    println!("{:<72} {:>6} {:>12} {:>12}", "operation", "runs", "median us", "p95 us");
    for row in &rows {
        println!("{:<72} {:>6} {:>12.1} {:>12.1}", row.name, row.runs, row.median_us, row.p95_us);
    }
    println!("\n{:<72} {:>6}", "size", "bytes");
    for (name, bytes) in &sizes {
        println!("{name:<72} {bytes:>6}");
    }
    println!("\ntotal {total:.1} s");
}
