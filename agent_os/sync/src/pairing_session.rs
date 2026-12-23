// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! One-shot LAN pairing session: exchange offers over Noise, derive the SAS.
//!
//! Pairing is unauthenticated by design: the 6-digit SAS the two users compare
//! is the authentication step. No memory records cross this channel.

use crate::identity::DeviceIdentity;
use crate::pairing::{sas, PairOffer};
use crate::transport::TransportError;

use futures::StreamExt;
use libp2p::{
    noise,
    request_response::{self, cbor, Message, ProtocolSupport},
    swarm::{NetworkBehaviour, SwarmEvent},
    tcp, yamux, Multiaddr, PeerId, StreamProtocol,
};
use std::time::Duration;

pub const PAIR_PROTOCOL: &str = "/traceform/pair/1";

/// How long the server keeps the connection open for its answer to reach the peer.
const DELIVERY_GRACE: Duration = Duration::from_secs(3);
/// How long the dialer stays connected after the answer, so the server sees it was sent.
const DIALER_LINGER: Duration = Duration::from_millis(250);

#[derive(NetworkBehaviour)]
struct PairBehaviour {
    mdns: libp2p::mdns::tokio::Behaviour,
    message: cbor::Behaviour<Vec<u8>, Vec<u8>>,
}

#[derive(Debug, Clone)]
pub struct PairSession {
    pub peer: PeerId,
    pub sas: String,
    pub local_offer: PairOffer,
    pub peer_offer: PairOffer,
    pub peer_public_key: Vec<u8>,
}

fn new_swarm(identity: &DeviceIdentity) -> Result<libp2p::Swarm<PairBehaviour>, TransportError> {
    Ok(libp2p::SwarmBuilder::with_existing_identity(identity.keypair().clone())
        .with_tokio()
        .with_tcp(tcp::Config::default(), noise::Config::new, yamux::Config::default)
        .map_err(|error| TransportError::Io(error.to_string()))?
        .with_behaviour(|_| {
            let mdns = libp2p::mdns::tokio::Behaviour::new(libp2p::mdns::Config::default(), PeerId::random())
                .expect("mdns behaviour");
            PairBehaviour {
                mdns,
                message: cbor::Behaviour::new(
                    [(StreamProtocol::new(PAIR_PROTOCOL), ProtocolSupport::Full)],
                    request_response::Config::default(),
                ),
            }
        })
        .map_err(|error| TransportError::Io(error.to_string()))?
        .build())
}

fn peer_public_key(peer: &PeerId) -> Result<Vec<u8>, TransportError> {
    let multihash = peer.as_ref();
    if multihash.code() != 0x00 {
        return Err(TransportError::Protocol("peer id has no identity public key"));
    }
    libp2p::identity::PublicKey::try_decode_protobuf(multihash.digest())
        .map(|key| key.encode_protobuf())
        .map_err(|_| TransportError::Protocol("peer public key cannot be decoded"))
}

/// Drive the swarm until the queued response has been written and the peer hung up.
///
/// `send_response` only queues the answer. Dropping the swarm right after it closes the
/// connection before the answer leaves, and the dialer never gets its code. After
/// `ResponseSent` the bytes may still sit in the connection, so keep driving until the
/// peer closes it or the grace period ends.
async fn deliver_response(swarm: &mut libp2p::Swarm<PairBehaviour>, peer: PeerId) -> Result<(), TransportError> {
    let mut sent = false;
    let _ = tokio::time::timeout(DELIVERY_GRACE, async {
        loop {
            match swarm.select_next_some().await {
                SwarmEvent::Behaviour(PairBehaviourEvent::Message(request_response::Event::ResponseSent { peer: to, .. }))
                    if to == peer => sent = true,
                SwarmEvent::Behaviour(PairBehaviourEvent::Message(request_response::Event::InboundFailure { peer: to, .. }))
                    if to == peer => return,
                SwarmEvent::ConnectionClosed { peer_id, num_established: 0, .. } if peer_id == peer => return,
                _ => {}
            }
        }
    })
    .await;
    if sent { Ok(()) } else { Err(TransportError::Protocol("pairing response was not delivered")) }
}

/// Keep the connection up briefly, or until the peer closes it.
async fn linger(swarm: &mut libp2p::Swarm<PairBehaviour>, peer: PeerId) {
    let _ = tokio::time::timeout(DIALER_LINGER, async {
        loop {
            if let SwarmEvent::ConnectionClosed { peer_id, .. } = swarm.select_next_some().await {
                if peer_id == peer {
                    return;
                }
            }
        }
    })
    .await;
}

/// Listen for one pairing peer and answer with our offer.
pub async fn pair_serve(
    identity: DeviceIdentity,
    listen: Multiaddr,
    local_fingerprint: &str,
    timeout: Duration,
) -> Result<PairSession, TransportError> {
    let mut swarm = new_swarm(&identity)?;
    swarm.listen_on(listen).map_err(|error| TransportError::Connect(error.to_string()))?;
    swarm.listen_on("/ip4/0.0.0.0/tcp/0".parse().map_err(|_| TransportError::Protocol("bad listen address"))?)
        .map_err(|error| TransportError::Connect(error.to_string()))?;
    let session = tokio::time::timeout(timeout, async {
        loop {
            if let SwarmEvent::Behaviour(PairBehaviourEvent::Message(request_response::Event::Message {
                peer, message: Message::Request { request, channel, .. }, ..
            })) = swarm.select_next_some().await
            {
                let peer_offer = PairOffer::decode(&request)
                    .map_err(|_| TransportError::Protocol("malformed pairing offer"))?;
                let peer_key = peer_public_key(&peer)?;
                let local_offer = PairOffer::new(local_fingerprint, &hex(&identity.peer_id_bytes()), peer_offer.nonce)
                    .map_err(|_| TransportError::Protocol("invalid local fingerprint"))?;
                let digits = sas(local_fingerprint, &peer_offer.fingerprint, &identity.public_key_bytes(),
                    &peer_key, &peer_offer.nonce)
                    .map_err(|_| TransportError::Protocol("sas derivation failed"))?;
                swarm.behaviour_mut().message.send_response(channel, local_offer.encode())
                    .map_err(|_| TransportError::Protocol("response channel closed"))?;
                return Ok(PairSession { peer, sas: digits, local_offer, peer_offer, peer_public_key: peer_key });
            }
        }
    })
    .await
    .map_err(|_| TransportError::Timeout)??;
    deliver_response(&mut swarm, session.peer).await?;
    Ok(session)
}

/// Dial a pairing peer, send our offer, and derive the same SAS.
pub async fn pair_dial(
    identity: DeviceIdentity,
    address: Multiaddr,
    local_fingerprint: &str,
    timeout: Duration,
) -> Result<PairSession, TransportError> {
    let mut swarm = new_swarm(&identity)?;
    let mut nonce = [0u8; 32];
    getrandom::fill(&mut nonce).map_err(|error| TransportError::Io(error.to_string()))?;
    let local_offer = PairOffer::new(local_fingerprint, &hex(&identity.peer_id_bytes()), nonce)
        .map_err(|_| TransportError::Protocol("invalid local fingerprint"))?;
    swarm.dial(address).map_err(|error| TransportError::Connect(error.to_string()))?;
    let mut request_sent = false;
    let session = tokio::time::timeout(timeout, async {
        loop {
            match swarm.select_next_some().await {
                SwarmEvent::ConnectionEstablished { peer_id, .. } if !request_sent => {
                    request_sent = true;
                    let _ = swarm.behaviour_mut().message.send_request(&peer_id, local_offer.encode());
                }
                SwarmEvent::Behaviour(PairBehaviourEvent::Message(request_response::Event::Message {
                    peer, message: Message::Response { response, .. }, ..
                })) => {
                    let peer_offer = PairOffer::decode(&response)
                        .map_err(|_| TransportError::Protocol("malformed pairing response"))?;
                    let peer_key = peer_public_key(&peer)?;
                    let digits = sas(local_fingerprint, &peer_offer.fingerprint, &identity.public_key_bytes(),
                        &peer_key, &nonce)
                        .map_err(|_| TransportError::Protocol("sas derivation failed"))?;
                    return Ok(PairSession { peer, sas: digits, local_offer: local_offer.clone(),
                        peer_offer, peer_public_key: peer_key });
                }
                SwarmEvent::Behaviour(PairBehaviourEvent::Message(request_response::Event::OutboundFailure { error, .. })) => {
                    return Err(TransportError::Protocol(match error {
                        request_response::OutboundFailure::ConnectionClosed => "peer closed the pairing session",
                        _ => "pairing request failed",
                    }));
                }
                _ => {}
            }
        }
    })
    .await
    .map_err(|_| TransportError::Timeout)??;
    linger(&mut swarm, session.peer).await;
    Ok(session)
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{:02x}", byte));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{TcpListener, TcpStream};
    use std::time::Instant;

    fn fingerprint(byte: u8) -> String {
        hex(&[byte; 32])
    }

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap()
    }

    /// Each side owns its runtime and drops it on return, as the JNI entry points do.
    fn pair_once() -> (Result<PairSession, TransportError>, Result<PairSession, TransportError>) {
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let address: Multiaddr = format!("/ip4/127.0.0.1/tcp/{port}").parse().unwrap();
        let listen = address.clone();
        let server = std::thread::spawn(move || {
            runtime().block_on(pair_serve(DeviceIdentity::from_seed(1), listen, &fingerprint(1), Duration::from_secs(20)))
        });
        let started = Instant::now();
        while TcpStream::connect(("127.0.0.1", port)).is_err() {
            assert!(started.elapsed() < Duration::from_secs(10), "pairing server never listened");
            std::thread::sleep(Duration::from_millis(10));
        }
        let client = runtime().block_on(pair_dial(DeviceIdentity::from_seed(2), address, &fingerprint(2), Duration::from_secs(20)));
        (server.join().unwrap(), client)
    }

    #[test]
    fn both_sides_finish_with_the_same_code_and_a_fresh_nonce() {
        let mut nonces = std::collections::HashSet::new();
        for _ in 0..5 {
            let (server, client) = pair_once();
            let server = server.expect("server side");
            let client = client.expect("client side");
            assert_eq!(server.sas, client.sas);
            assert_eq!(server.peer_offer, client.local_offer);
            assert_eq!(client.peer_offer, server.local_offer);
            assert!(nonces.insert(client.local_offer.nonce), "pairing nonce was reused");
        }
    }
}
