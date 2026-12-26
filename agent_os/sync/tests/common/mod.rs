// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

#![allow(dead_code)]

use std::net::{SocketAddr, TcpListener, TcpStream};
use std::time::{Duration, Instant};
use traceweave_crypto::{KeyUsage, SigningKey};
use traceweave_sync::channel::{Channel, Endpoint, Peers, Role};
use traceweave_sync::Result;

pub fn device() -> SigningKey {
    SigningKey::from_secret(KeyUsage::Device, &SigningKey::generate_secret(KeyUsage::Device).unwrap()).unwrap()
}

pub fn listener() -> (TcpListener, SocketAddr) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    (listener, address)
}

pub fn within(seconds: u64) -> Instant {
    Instant::now() + Duration::from_secs(seconds)
}

pub fn only(key: &SigningKey) -> Peers {
    Peers::Only(key.public().id())
}

/// A peer that accepts anyone, for hostile sides.
pub fn anyone(own: &SigningKey) -> Peers {
    Peers::AnyExcept(own.public().id())
}

pub fn endpoint(role: Role, key: &SigningKey, peers: Peers) -> Endpoint {
    Endpoint::new(role, key, peers).unwrap()
}

/// TLS without proofs, as a hostile dialer or listener would start.
pub fn bare_dial(key: &SigningKey, peers: Peers, address: SocketAddr, protocol: &[u8]) -> Result<Channel> {
    let socket = TcpStream::connect(address).unwrap();
    Channel::handshake(&endpoint(Role::Dialer, key, peers), socket, protocol, within(10))
}

pub fn bare_accept(key: &SigningKey, listener: &TcpListener, protocol: &[u8]) -> Result<Channel> {
    let endpoint = endpoint(Role::Listener, key, anyone(key));
    Channel::handshake(&endpoint, listener.accept().unwrap().0, protocol, within(10))
}
