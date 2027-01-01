// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! The channel: TLS from `traceweave_crypto`, proofs of both device keys, and bounded frames.

use crate::error::{Class, Error, Result};
use crate::frame::{self, SessionBudget};
use rustls::Connection;
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};
use traceweave_crypto::policy::purpose;
use traceweave_crypto::sign::MAX_COMPOSITE_SIGNATURE;
pub use traceweave_crypto::tls::Role;
use traceweave_crypto::tls::Timed;
use traceweave_crypto::{tls, KeyId, PublicKey, SigningKey};

/// From connect or accept until both devices have proven their keys.
pub const SETUP_TIME: Duration = Duration::from_secs(10);
const NOT_TRUSTED: &str = "device is not trusted";

/// Who may connect.
#[derive(Clone, Copy, Debug)]
pub enum Peers {
    /// The paired device.
    Only(KeyId),
    /// Pairing: any device except ourselves.
    AnyExcept(KeyId),
}

impl tls::PeerPolicy for Peers {
    fn allow(&self, device: &PublicKey) -> std::result::Result<(), String> {
        let allowed = match self {
            Self::Only(id) => device.id() == *id,
            Self::AnyExcept(id) => device.id() != *id,
        };
        if allowed { Ok(()) } else { Err(NOT_TRUSTED.to_string()) }
    }
}

/// One side's settings; the TLS key inside lasts as long as this value.
pub enum Endpoint {
    Dialer(Arc<rustls::ClientConfig>),
    Listener(Arc<rustls::ServerConfig>),
}

impl Endpoint {
    pub fn new(role: Role, key: &SigningKey, peers: Peers) -> Result<Self> {
        let policy = Arc::new(peers);
        match role {
            Role::Dialer => tls::client_config(key, policy).map(Self::Dialer),
            Role::Listener => tls::server_config(key, policy).map(Self::Listener),
        }
        .map_err(|text| Error::new(Class::Key, text))
    }

    fn connection(&self) -> Result<Connection> {
        match self {
            Self::Dialer(config) => {
                // Not sent and not checked: the peer is known by its device key.
                let name = "traceweave".try_into().expect("a valid name");
                rustls::ClientConnection::new(config.clone(), name).map(Connection::Client)
            }
            Self::Listener(config) => rustls::ServerConnection::new(config.clone()).map(Connection::Server),
        }
        .map_err(tls_error)
    }
}

fn tls_error(error: rustls::Error) -> Error {
    match error {
        rustls::Error::General(text) if text == NOT_TRUSTED => {
            Error::new(Class::Untrusted, "the other device is not the expected one")
        }
        rustls::Error::AlertReceived(_) => Error::new(Class::Handshake, "the other device refused the connection"),
        _ => Error::new(Class::Handshake, "the other device does not offer the required secure channel"),
    }
}

pub fn connect(address: SocketAddr, deadline: Instant) -> Result<TcpStream> {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return Err(std::io::Error::from(ErrorKind::TimedOut).into());
    }
    Ok(TcpStream::connect_timeout(&address, left)?)
}

pub struct Channel {
    tls: Connection,
    socket: Timed,
    budget: SessionBudget,
    role: Role,
    peer: PublicKey,
    binding: [u8; 48],
}

impl Channel {
    /// Handshake and mutual proofs. Until this returns, no application data may be sent.
    pub fn open(endpoint: &Endpoint, key: &SigningKey, socket: TcpStream, protocol: &[u8], deadline: Instant) -> Result<Self> {
        let mut channel = Self::handshake(endpoint, socket, protocol, deadline)?;
        match channel.role {
            Role::Dialer => {
                channel.prove(key)?;
                channel.check_proof()?;
            }
            Role::Listener => {
                channel.check_proof()?;
                channel.prove(key)?;
            }
        }
        Ok(channel)
    }

    /// The TLS part alone. [`Self::open`] is what callers want; tests of hostile peers start here.
    #[doc(hidden)]
    pub fn handshake(endpoint: &Endpoint, socket: TcpStream, protocol: &[u8], deadline: Instant) -> Result<Self> {
        socket.set_nodelay(true)?;
        let mut tls = endpoint.connection()?;
        let mut socket = Timed { socket, deadline };
        while tls.is_handshaking() {
            flush(&mut tls, &mut socket)?;
            if tls.is_handshaking() && !fill(&mut tls, &mut socket)? {
                return Err(std::io::Error::from(ErrorKind::UnexpectedEof).into());
            }
        }
        flush(&mut tls, &mut socket)?;
        let (role, binding) = match &tls {
            Connection::Client(client) => (Role::Dialer, tls::channel_binding(client, protocol)),
            Connection::Server(server) => (Role::Listener, tls::channel_binding(server, protocol)),
        };
        let binding = binding.map_err(tls_error)?;
        let certificate = tls
            .peer_certificates()
            .and_then(|chain| chain.first())
            .ok_or(Error::new(Class::Handshake, "the other device showed no certificate"))?;
        let peer = tls::device_key(certificate).map_err(tls_error)?;
        Ok(Self { tls, socket, budget: SessionBudget::new(), role, peer, binding })
    }

    #[doc(hidden)]
    pub fn prove(&mut self, key: &SigningKey) -> Result<()> {
        let signature = key.sign(purpose::SYNC_CHANNEL, &tls::proof(self.role, &self.binding)).map_err(Error::key)?;
        self.send(&signature)
    }

    #[doc(hidden)]
    pub fn check_proof(&mut self) -> Result<()> {
        let signature = self.receive(MAX_COMPOSITE_SIGNATURE)?;
        self.peer
            .verify(purpose::SYNC_CHANNEL, &tls::proof(self.role.other(), &self.binding), &signature)
            .map_err(|_| Error::new(Class::Proof, "the other device did not prove its key"))
    }

    pub fn peer(&self) -> &PublicKey {
        &self.peer
    }

    pub fn binding(&self) -> &[u8; 48] {
        &self.binding
    }

    pub fn set_deadline(&mut self, deadline: Instant) {
        self.socket.deadline = deadline;
    }

    pub fn send(&mut self, payload: &[u8]) -> Result<()> {
        let header = frame::header(payload.len())?;
        self.budget.accept(payload.len())?;
        for mut part in [&header[..], payload] {
            while !part.is_empty() {
                // The TLS buffer is bounded, so a large frame goes out in pieces.
                let taken = self.tls.writer().write(part)?;
                part = &part[taken..];
                flush(&mut self.tls, &mut self.socket)?;
            }
        }
        Ok(())
    }

    /// One frame of at most `max` bytes.
    pub fn receive(&mut self, max: usize) -> Result<Vec<u8>> {
        self.receive_or_end(max)?.ok_or_else(|| std::io::Error::from(ErrorKind::UnexpectedEof).into())
    }

    /// One frame, or `None` if the peer properly closed the channel between two frames.
    pub fn receive_or_end(&mut self, max: usize) -> Result<Option<Vec<u8>>> {
        let mut header = [0u8; 4];
        let first = self.read(&mut header)?;
        if first == 0 {
            return Ok(None);
        }
        self.read_exact(&mut header[first..])?;
        let len = frame::declared_len(header, max)?;
        self.budget.accept(len)?;
        // Memory grows with what arrives, not with what was announced.
        let mut payload = Vec::new();
        while payload.len() < len {
            let start = payload.len();
            payload.resize(len.min(start + 64 * 1024), 0);
            self.read_exact(&mut payload[start..])?;
        }
        Ok(Some(payload))
    }

    fn read_exact(&mut self, mut buffer: &mut [u8]) -> Result<()> {
        while !buffer.is_empty() {
            match self.read(buffer)? {
                0 => return Err(std::io::Error::from(ErrorKind::UnexpectedEof).into()),
                count => buffer = &mut buffer[count..],
            }
        }
        Ok(())
    }

    /// Zero means a proper TLS close. A cut connection is an error.
    fn read(&mut self, buffer: &mut [u8]) -> Result<usize> {
        loop {
            match self.tls.reader().read(buffer) {
                Err(error) if error.kind() == ErrorKind::WouldBlock => {}
                other => return Ok(other?),
            }
            fill(&mut self.tls, &mut self.socket)?;
            flush(&mut self.tls, &mut self.socket)?;
        }
    }

    /// Tell the peer that this is the end, so that it can tell it from a cut connection.
    pub fn close(mut self) {
        self.tls.send_close_notify();
        let _ = flush(&mut self.tls, &mut self.socket);
        let _ = self.socket.socket.shutdown(Shutdown::Write);
    }
}

fn flush(tls: &mut Connection, socket: &mut Timed) -> Result<()> {
    while tls.wants_write() {
        match tls.write_tls(socket) {
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            other => {
                other?;
            }
        }
    }
    Ok(())
}

/// Read once from the network. False at the end of the stream.
fn fill(tls: &mut Connection, socket: &mut Timed) -> Result<bool> {
    let count = loop {
        match tls.read_tls(socket) {
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            other => break other?,
        }
    };
    if let Err(error) = tls.process_new_packets() {
        // Send the alert, if the peer still listens. The first error is the one that counts.
        let _ = flush(tls, socket);
        return Err(tls_error(error));
    }
    Ok(count > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reset_connection_counts_as_closed_by_the_peer() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut socket = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (peer, _) = listener.accept().unwrap();
        // Closing with unread data makes the system send a reset.
        socket.write_all(b"unread").unwrap();
        std::thread::sleep(Duration::from_millis(50));
        drop(peer);
        std::thread::sleep(Duration::from_millis(50));
        let mut timed = Timed { socket, deadline: Instant::now() + Duration::from_secs(5) };
        for _ in 0..2 {
            assert_eq!(Error::from(timed.write(b"x").unwrap_err()).class, Class::Closed);
        }
        // The reset is reported once; after it, reading is at the end of the stream.
        match timed.read(&mut [0]) {
            Ok(count) => assert_eq!(count, 0),
            Err(error) => assert_eq!(Error::from(error).class, Class::Closed),
        }
    }
}
