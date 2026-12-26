// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Sync sessions over real sockets: what works, and what each kind of bad peer gets.

mod common;

use common::*;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};
use traceweave_crypto::encoding::Writer;
use traceweave_crypto::policy::purpose;
use traceweave_crypto::{PublicKey, SigningKey};
use traceweave_sync::channel::{Channel, Role};
use traceweave_sync::listener::{Refusals, MAX_HANDSHAKES_PER_ADDRESS};
use traceweave_sync::sync::{serve, Session, PROTOCOL};
use traceweave_sync::{pairing, Class, Error, Result, MAX_FRAME_BYTES};

fn echo(request: Vec<u8>) -> Result<Vec<u8>> {
    Ok([b"echo ", &request[..]].concat())
}

/// Listen for `peer` while `attack` runs; returns what the listener reports.
fn against<R>(key: &SigningKey, peer: &PublicKey, seconds: u64, attack: impl FnOnce(SocketAddr) -> R) -> (Result<u32>, Refusals, R) {
    let (socket, address) = listener();
    std::thread::scope(|scope| {
        let server = scope.spawn(|| {
            let mut refusals = Refusals::default();
            let result = serve(key, peer, &socket, within(seconds), &mut refusals, echo);
            (result, refusals)
        });
        let outcome = attack(address);
        let (result, refusals) = server.join().unwrap();
        (result, refusals, outcome)
    })
}

/// The honest dialer, to show that the listener still works after an attack.
fn honest(key: &SigningKey, peer: &PublicKey, address: SocketAddr) {
    let mut session = Session::dial(key, peer, address, within(20)).unwrap();
    assert_eq!(session.request(b"hello").unwrap(), b"echo hello");
    session.close();
}

fn class<T>(result: Result<T>) -> Class {
    result.err().expect("must fail").class
}

#[test]
fn a_session_carries_several_requests_up_to_the_frame_limit() {
    let (alice, bob) = (device(), device());
    let (result, refusals, ()) = against(&bob, alice.public(), 30, |address| {
        let mut session = Session::dial(&alice, bob.public(), address, within(20)).unwrap();
        assert_eq!(session.request(b"").unwrap(), b"echo ");
        let big = vec![7u8; MAX_FRAME_BYTES - 5];
        assert_eq!(session.request(&big).unwrap()[5..], big);
        session.close();
    });
    assert_eq!(result, Ok(2));
    assert_eq!(refusals.to_json(), "{}");
}

#[test]
fn a_stranger_is_refused_counted_and_does_not_stop_the_listener() {
    let (alice, bob, eve) = (device(), device(), device());
    let (result, refusals, ()) = against(&bob, alice.public(), 30, |address| {
        for _ in 0..2 {
            assert!(matches!(class(Session::dial(&eve, bob.public(), address, within(10))), Class::Handshake | Class::Closed));
        }
        honest(&alice, bob.public(), address);
    });
    assert_eq!(result, Ok(1));
    assert_eq!((refusals.count("untrusted"), refusals.total()), (2, 2), "{refusals:?}");
}

#[test]
fn the_dialer_sends_nothing_to_a_listener_with_another_key() {
    let (alice, bob, eve) = (device(), device(), device());
    let (socket, address) = listener();
    std::thread::scope(|scope| {
        let eve = scope.spawn(|| bare_accept(&eve, &socket, PROTOCOL).err().map(|error| error.class));
        assert_eq!(class(Session::dial(&alice, bob.public(), address, within(10))), Class::Untrusted);
        assert!(eve.join().unwrap().is_some(), "Eve's handshake must not complete");
    });
}

/// Makes the false proof from the open channel and the proof received on it.
type Answer<'a> = dyn Fn(&Channel, &[u8]) -> Vec<u8> + Sync + 'a;

/// A listener that passes TLS as `key` and then sends `proof`. Returns every frame it got.
fn false_listener(key: &SigningKey, peer: &SigningKey, proof: &Answer) -> (Class, Vec<Vec<u8>>) {
    let (socket, address) = listener();
    std::thread::scope(|scope| {
        let server = scope.spawn(|| {
            let mut channel = bare_accept(key, &socket, PROTOCOL).unwrap();
            let mut frames = vec![channel.receive(MAX_FRAME_BYTES).unwrap()];
            let answer = proof(&channel, &frames[0]);
            channel.send(&answer).unwrap();
            while let Ok(Some(frame)) = channel.receive_or_end(MAX_FRAME_BYTES) {
                frames.push(frame);
            }
            frames
        });
        let class = class(Session::dial(peer, key.public(), address, within(10)));
        (class, server.join().unwrap())
    })
}

fn sign(key: &SigningKey, role: Role, binding: &[u8; 48]) -> Vec<u8> {
    key.sign(purpose::SYNC_CHANNEL, &Writer::new().u8(role as u8).raw(binding).finish()).unwrap()
}

#[test]
fn the_dialer_sends_no_request_without_a_valid_proof() {
    let (alice, bob, eve) = (device(), device(), device());
    // The dialer's own proof sent back, the wrong role, another key, and noise.
    let cases: [&Answer; 4] = [
        &|_, received| received.to_vec(),
        &|channel, _| sign(&bob, Role::Dialer, channel.binding()),
        &|channel, _| sign(&eve, Role::Listener, channel.binding()),
        &|_, _| b"OK".to_vec(),
    ];
    for (index, proof) in cases.into_iter().enumerate() {
        let (class, frames) = false_listener(&bob, &alice, proof);
        assert_eq!(class, Class::Proof, "case {index}");
        assert_eq!(frames.len(), 1, "case {index}: only the dialer's proof may have been sent");
    }
}

#[test]
fn the_listener_refuses_replayed_wrong_role_and_changed_proofs() {
    let (alice, bob) = (device(), device());
    let (result, refusals, ()) = against(&bob, alice.public(), 60, |address| {
        let dial = || bare_dial(&alice, only(&bob), address, PROTOCOL).unwrap();
        let refused = |mut channel: Channel, proof: &[u8]| {
            channel.send(proof).unwrap();
            assert!(channel.receive(MAX_FRAME_BYTES).is_err());
        };
        let first = dial();
        let recorded = sign(&alice, Role::Dialer, first.binding());
        // The recorded proof is good where it was made, and nowhere else.
        refused(dial(), &recorded);
        let channel = dial();
        let wrong_role = sign(&alice, Role::Listener, channel.binding());
        refused(channel, &wrong_role);
        let channel = dial();
        let mut changed = sign(&alice, Role::Dialer, channel.binding());
        *changed.last_mut().unwrap() ^= 1;
        refused(channel, &changed);
        let channel = dial();
        let truncated = sign(&alice, Role::Dialer, channel.binding());
        refused(channel, &truncated[..truncated.len() - 1]);
        let channel = dial();
        let mut unknown_suite = sign(&alice, Role::Dialer, channel.binding());
        unknown_suite[0] = 0x7f;
        refused(channel, &unknown_suite);
        let mut first = first;
        first.send(&recorded).unwrap();
        assert!(first.check_proof().is_ok());
        first.send(b"x").unwrap();
        assert_eq!(first.receive(100).unwrap(), b"echo x");
        first.close();
    });
    assert_eq!(result, Ok(1));
    assert_eq!((refusals.count("proof"), refusals.total()), (5, 5), "{refusals:?}");
}

#[test]
fn another_protocol_version_is_refused() {
    let (alice, bob) = (device(), device());
    let (result, refusals, ()) = against(&bob, alice.public(), 30, |address| {
        for protocol in [&b"traceweave/sync/1"[..], b"traceweave/sync/3", pairing::PROTOCOL] {
            let mut channel = bare_dial(&alice, only(&bob), address, protocol).unwrap();
            channel.prove(&alice).unwrap();
            assert!(channel.receive(MAX_FRAME_BYTES).is_err());
        }
        honest(&alice, bob.public(), address);
    });
    assert_eq!((result, refusals.count("proof")), (Ok(1), 3));
}

#[test]
fn malformed_oversized_and_cut_connections_are_refused() {
    let (alice, bob) = (device(), device());
    let (result, refusals, ()) = against(&bob, alice.public(), 30, |address| {
        // Not TLS, a port scan, and a TLS record that is cut short.
        for bytes in [&b"GET / HTTP/1.1\r\n\r\n"[..], b"", &[22, 3, 1, 2, 0, 1]] {
            let mut socket = TcpStream::connect(address).unwrap();
            socket.write_all(bytes).unwrap();
            socket.shutdown(std::net::Shutdown::Write).unwrap();
            let _ = socket.read_to_end(&mut Vec::new());
        }
        // A frame larger than any proof, before the proof.
        let mut channel = bare_dial(&alice, only(&bob), address, PROTOCOL).unwrap();
        channel.send(&vec![0; 100_000]).ok();
        assert!(channel.receive(MAX_FRAME_BYTES).is_err());
        // Proven, but leaves without a request.
        Session::dial(&alice, bob.public(), address, within(10)).unwrap().close();
        honest(&alice, bob.public(), address);
    });
    assert_eq!(result, Ok(1));
    assert_eq!((refusals.count("handshake"), refusals.count("limit"), refusals.count("closed")), (1, 1, 3), "{refusals:?}");
}

#[test]
fn a_cut_session_is_an_error_and_not_an_end() {
    let (alice, bob) = (device(), device());
    let (result, _, ()) = against(&bob, alice.public(), 30, |address| {
        let mut session = Session::dial(&alice, bob.public(), address, within(10)).unwrap();
        session.request(b"one").unwrap();
        drop(session); // no close message
    });
    assert_eq!(class(result), Class::Closed);
}

#[test]
fn slow_strangers_neither_block_the_paired_device_nor_take_all_places() {
    let (alice, bob) = (device(), device());
    let started = Instant::now();
    let (result, refusals, ()) = against(&bob, alice.public(), 30, |address| {
        let silent: Vec<TcpStream> = (0..MAX_HANDSHAKES_PER_ADDRESS + 2).map(|_| TcpStream::connect(address).unwrap()).collect();
        // Those above the limit are closed at once; the others stay open.
        for socket in &silent[MAX_HANDSHAKES_PER_ADDRESS..] {
            socket.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            assert!(matches!((&mut &*socket).read(&mut [0]), Ok(0) | Err(_)));
        }
        drop(silent.into_iter().next());
        // One place is free again, and the paired device gets it.
        std::thread::sleep(Duration::from_millis(200));
        honest(&alice, bob.public(), address);
    });
    assert_eq!((result, refusals.count("busy")), (Ok(1), 2));
    assert!(started.elapsed() < Duration::from_secs(8), "open handshakes must not delay the result");
}

#[test]
fn a_dripping_peer_is_cut_at_the_deadline() {
    let (alice, bob) = (device(), device());
    let (socket, address) = listener();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let (mut stream, _) = socket.accept().unwrap();
            // The header of a large record, then a byte now and then: always "active".
            let _ = stream.write_all(&[22, 3, 3, 0x40, 0]);
            while stream.write_all(&[0]).is_ok() {
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        let started = Instant::now();
        assert_eq!(class(Session::dial(&alice, bob.public(), address, within(1))), Class::Timeout);
        assert!(started.elapsed() < Duration::from_secs(3));
    });
}

#[test]
fn the_listener_stops_at_its_deadline() {
    let (alice, bob) = (device(), device());
    let started = Instant::now();
    let (result, _, _socket) = against(&bob, alice.public(), 1, |address| TcpStream::connect(address).unwrap());
    assert_eq!(class(result), Class::Timeout);
    assert!(started.elapsed() < Duration::from_secs(4));
}

#[test]
fn the_session_byte_budget_ends_the_session() {
    let (alice, bob) = (device(), device());
    let (result, _, sent) = against(&bob, alice.public(), 60, |address| {
        let mut session = Session::dial(&alice, bob.public(), address, within(50)).unwrap();
        let big = vec![0u8; MAX_FRAME_BYTES - 5];
        // Each round is almost 2 MiB, so the proofs and four rounds do not fit into 8 MiB.
        (0..5).take_while(|_| session.request(&big).is_ok()).count()
    });
    assert_eq!((sent, class(result)), (3, Class::Limit));
}

#[test]
fn a_failing_handler_ends_the_session_without_an_answer() {
    let (alice, bob) = (device(), device());
    let (socket, address) = listener();
    std::thread::scope(|scope| {
        let server = scope.spawn(|| {
            let handler = |_| Err(Error::new(Class::Handler, "no"));
            serve(&bob, alice.public(), &socket, within(20), &mut Refusals::default(), handler)
        });
        let mut session = Session::dial(&alice, bob.public(), address, within(10)).unwrap();
        assert_eq!(class(session.request(b"x")), Class::Closed);
        assert_eq!(class(server.join().unwrap()), Class::Handler);
    });
}

#[test]
fn a_device_does_not_sync_with_itself() {
    let (alice, (socket, address)) = (device(), listener());
    assert_eq!(class(Session::dial(&alice, alice.public(), address, within(5))), Class::Argument);
    assert_eq!(class(serve(&alice, alice.public(), &socket, within(5), &mut Refusals::default(), echo)), Class::Argument);
}

#[test]
fn a_key_store_that_refuses_or_signs_wrongly_stops_both_sides() {
    use traceweave_crypto::{CryptoError, EcdsaBackend, KeyUsage};

    /// Refuses to sign, or signs with a key that is not the one it names.
    struct Failing {
        point: Vec<u8>,
        other_key: Option<SigningKey>,
    }
    impl EcdsaBackend for Failing {
        fn public_key(&self) -> std::result::Result<Vec<u8>, CryptoError> {
            Ok(self.point.clone())
        }
        fn sign(&self, message: &[u8]) -> std::result::Result<Vec<u8>, CryptoError> {
            let other = self.other_key.as_ref().ok_or(CryptoError::Backend("locked".into()))?;
            // The classical part follows the suite number and the 3309-byte part.
            Ok(other.sign(purpose::SYNC_CHANNEL, message)?[2 + 3309..].to_vec())
        }
    }

    let alice = device();
    for other_key in [None, Some(device())] {
        let backend = Failing { point: device().public().p256().to_vec(), other_key };
        let broken = SigningKey::from_backend(KeyUsage::Device, &[1; 32], Box::new(backend)).unwrap();
        let (socket, address) = listener();
        assert_eq!(class(serve(&broken, alice.public(), &socket, within(5), &mut Refusals::default(), echo)), Class::Key);
        assert_eq!(class(Session::dial(&broken, alice.public(), address, within(5))), Class::Key);
    }
}

/// A TLS peer without the hybrid group, and one with it that offers an ordinary certificate.
#[test]
fn ordinary_tls_peers_cannot_connect() {
    use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
    use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
    use rustls::{DigitallySignedStruct, SignatureScheme};

    #[derive(Debug)]
    struct Anything(Vec<SignatureScheme>);
    impl ServerCertVerifier for Anything {
        fn verify_server_cert(&self, _: &CertificateDer<'_>, _: &[CertificateDer<'_>], _: &ServerName<'_>, _: &[u8], _: UnixTime) -> std::result::Result<ServerCertVerified, rustls::Error> {
            Ok(ServerCertVerified::assertion())
        }
        fn verify_tls12_signature(&self, _: &[u8], _: &CertificateDer<'_>, _: &DigitallySignedStruct) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
            Ok(HandshakeSignatureValid::assertion())
        }
        fn verify_tls13_signature(&self, _: &[u8], _: &CertificateDer<'_>, _: &DigitallySignedStruct) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
            Ok(HandshakeSignatureValid::assertion())
        }
        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            self.0.clone()
        }
    }
    let connect = |provider: rustls::crypto::CryptoProvider, address: SocketAddr| {
        let schemes = provider.signature_verification_algorithms.supported_schemes();
        let config = rustls::ClientConfig::builder_with_provider(Arc::new(provider))
            .with_protocol_versions(&[&rustls::version::TLS13])
            .unwrap()
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(Anything(schemes)))
            .with_no_client_auth();
        let mut client = rustls::ClientConnection::new(Arc::new(config), "traceweave".try_into().unwrap()).unwrap();
        let mut socket = TcpStream::connect(address).unwrap();
        let mut stream = rustls::Stream::new(&mut client, &mut socket);
        // Without a client certificate the refusal may arrive only with the first read.
        stream.write_all(b"x").and_then(|()| stream.read_exact(&mut [0]))
    };

    let (alice, bob) = (device(), device());
    let (result, refusals, ()) = against(&bob, alice.public(), 30, |address| {
        use rustls::crypto::aws_lc_rs as lc;
        let classical = rustls::crypto::CryptoProvider {
            kx_groups: vec![lc::kx_group::X25519, lc::kx_group::SECP256R1],
            ..lc::default_provider()
        };
        assert!(connect(classical, address).is_err());
        assert!(connect(lc::default_provider(), address).is_err());
        honest(&alice, bob.public(), address);
    });
    assert_eq!((result, refusals.count("handshake")), (Ok(1), 2), "{refusals:?}");
}
