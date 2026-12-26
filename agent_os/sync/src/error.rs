// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! One error type. The class is stable, for the app; the text is safe to show and to log.

use std::borrow::Cow;
use traceweave_crypto::CryptoError;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Class {
    /// The peer proved a device key, but not one that may connect.
    Untrusted,
    /// The TLS handshake failed, or the peer refused us.
    Handshake,
    /// The peer did not prove its device key for this connection.
    Proof,
    /// A message that does not follow the protocol.
    Protocol,
    /// A frame or the session is too large.
    Limit,
    /// The pairing code was entered wrongly too often.
    Code,
    Argument,
    /// This device could not use its own key, or has no randomness.
    Key,
    Timeout,
    Network,
    /// The peer ended the connection.
    Closed,
    Cancelled,
    /// This app did not answer the request.
    Handler,
}

impl Class {
    pub fn name(self) -> &'static str {
        match self {
            Self::Untrusted => "untrusted",
            Self::Handshake => "handshake",
            Self::Proof => "proof",
            Self::Protocol => "protocol",
            Self::Limit => "limit",
            Self::Code => "code",
            Self::Argument => "argument",
            Self::Key => "key",
            Self::Timeout => "timeout",
            Self::Network => "network",
            Self::Closed => "closed",
            Self::Cancelled => "cancelled",
            Self::Handler => "handler",
        }
    }

    /// True for `java.io.IOException`, false for `SecurityException`.
    pub fn is_io(self) -> bool {
        matches!(self, Self::Timeout | Self::Network | Self::Closed | Self::Cancelled | Self::Handler)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub class: Class,
    pub text: Cow<'static, str>,
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn new(class: Class, text: impl Into<Cow<'static, str>>) -> Self {
        Self { class, text: text.into() }
    }

    /// A failure of our own key or random source.
    pub(crate) fn key(error: CryptoError) -> Self {
        Self::new(Class::Key, error.to_string())
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.class.name(), self.text)
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        use std::io::ErrorKind as Kind;
        match error.kind() {
            Kind::TimedOut | Kind::WouldBlock => Self::new(Class::Timeout, "the other device did not answer in time"),
            Kind::UnexpectedEof | Kind::ConnectionReset | Kind::ConnectionAborted | Kind::BrokenPipe | Kind::NotConnected => {
                Self::new(Class::Closed, "the other device ended the connection")
            }
            Kind::ConnectionRefused => Self::new(Class::Network, "the other device is not listening"),
            Kind::AddrInUse => Self::new(Class::Network, "the port is in use"),
            // Only the kind: the full text could contain an address.
            kind => Self::new(Class::Network, kind.to_string()),
        }
    }
}
