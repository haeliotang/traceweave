// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Sync sessions with one paired device: requests from the dialer, answers from the listener.

use crate::channel::{connect, Channel, Endpoint, Peers, Role, SETUP_TIME};
use crate::error::{Class, Error, Result};
use crate::listener::{listen, Refusals};
use crate::MAX_FRAME_BYTES;
use std::net::{SocketAddr, TcpListener};
use std::time::{Duration, Instant};
use traceweave_crypto::{PublicKey, SigningKey};

/// Binding context; a peer with another version cannot make a valid proof.
pub const PROTOCOL: &[u8] = b"traceweave/sync/2";
/// How long the listener waits for the next request of an open session.
const IDLE_TIME: Duration = Duration::from_secs(30);

fn pinned(key: &SigningKey, peer: &PublicKey) -> Result<Peers> {
    if peer.id() == key.public().id() {
        return Err(Error::new(Class::Argument, "the paired device is this device"));
    }
    Ok(Peers::Only(peer.id()))
}

/// An open session, dialer side.
pub struct Session(Channel);

impl Session {
    /// Returns only after the listener has proven that it is `peer`.
    pub fn dial(key: &SigningKey, peer: &PublicKey, address: SocketAddr, deadline: Instant) -> Result<Self> {
        let endpoint = Endpoint::new(Role::Dialer, key, pinned(key, peer)?)?;
        let setup = deadline.min(Instant::now() + SETUP_TIME);
        let mut channel = Channel::open(&endpoint, key, connect(address, setup)?, PROTOCOL, setup)?;
        channel.set_deadline(deadline);
        Ok(Self(channel))
    }

    pub fn request(&mut self, request: &[u8]) -> Result<Vec<u8>> {
        self.0.send(request)?;
        self.0.receive(MAX_FRAME_BYTES)
    }

    pub fn close(self) {
        self.0.close();
    }
}

/// Answer one session of `peer`; returns the number of answered requests.
///
/// A connection that ends before its first request is a refusal, and listening goes on. After
/// that the call ends with the session, so that a cut session is reported and not hidden.
pub fn serve(
    key: &SigningKey,
    peer: &PublicKey,
    listener: &TcpListener,
    deadline: Instant,
    refusals: &mut Refusals,
    mut handler: impl FnMut(Vec<u8>) -> Result<Vec<u8>>,
) -> Result<u32> {
    let endpoint = Endpoint::new(Role::Listener, key, pinned(key, peer)?)?;
    listen(
        listener,
        deadline,
        refusals,
        |socket, until| Channel::open(&endpoint, key, socket, PROTOCOL, until),
        |mut channel, refusals| {
            let mut started = false;
            match answer(&mut channel, deadline, &mut started, &mut handler) {
                Ok(count) if started => {
                    channel.close();
                    Some(Ok(count))
                }
                Err(error) if started => Some(Err(error)),
                Ok(_) => {
                    refusals.add(Class::Closed.name());
                    None
                }
                Err(error) => {
                    refusals.add(error.class.name());
                    None
                }
            }
        },
    )
}

fn answer(
    channel: &mut Channel,
    deadline: Instant,
    started: &mut bool,
    handler: &mut impl FnMut(Vec<u8>) -> Result<Vec<u8>>,
) -> Result<u32> {
    let mut count = 0;
    loop {
        channel.set_deadline(deadline.min(Instant::now() + IDLE_TIME));
        let Some(request) = channel.receive_or_end(MAX_FRAME_BYTES)? else { return Ok(count) };
        *started = true;
        let response = handler(request)?;
        channel.set_deadline(deadline.min(Instant::now() + IDLE_TIME));
        channel.send(&response)?;
        count += 1;
    }
}
