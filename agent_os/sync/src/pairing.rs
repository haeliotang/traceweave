// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Pairing 2: commit, reveal, and a 12-digit code of which each user types the half that only
//! the other phone shows.

use crate::channel::{connect, Channel, Endpoint, Peers, Role, SETUP_TIME};
use crate::error::{Class, Error, Result};
use crate::listener::{listen, Refusals};
use std::net::{SocketAddr, TcpListener};
use std::time::Instant;
use traceweave_crypto::{hash, random, KeyId, PublicKey, SigningKey};

pub const PROTOCOL: &[u8] = b"traceweave/pair/2";
const COMMIT: &str = "traceweave/pair/commit/v2";
const CODE: &str = "traceweave/pair/code/v2";
const CONFIRMED: &[u8] = b"confirmed";
const ATTEMPTS: i32 = 3;
const HALF: usize = 6;

/// Asks the user: digits to show, attempts left. `None` cancels.
pub type Prompt<'a> = dyn FnMut(&str, i32) -> Option<String> + 'a;

fn commitment(nonce: &[u8; 32], listener: &PublicKey, binding: &[u8; 48]) -> [u8; 48] {
    hash::labelled(COMMIT, &[nonce, listener.encode(), binding])
}

fn code(binding: &[u8; 48], dialer: KeyId, listener: KeyId, dialer_nonce: &[u8; 32], listener_nonce: &[u8; 32]) -> String {
    let digest = hash::labelled(CODE, &[binding, dialer.as_bytes(), listener.as_bytes(), dialer_nonce, listener_nonce]);
    let number = digest.iter().fold(0u64, |rest, byte| (rest * 256 + u64::from(*byte)) % 1_000_000_000_000);
    format!("{number:012}")
}

fn array<const N: usize>(channel: &mut Channel) -> Result<[u8; N]> {
    channel.receive(N)?.try_into().map_err(|_| Error::new(Class::Protocol, "malformed pairing message"))
}

/// Both keys are proven and the code is fixed, but the users have not compared it yet.
pub struct Pending {
    channel: Channel,
    role: Role,
    code: String,
}

impl Pending {
    fn agree(mut channel: Channel, key: &SigningKey, role: Role) -> Result<Self> {
        let nonce: [u8; 32] = random::bytes().map_err(Error::key)?;
        let (own, peer) = (key.public().id(), channel.peer().id());
        let code = match role {
            Role::Listener => {
                channel.send(&commitment(&nonce, key.public(), channel.binding()))?;
                let dialer_nonce = array(&mut channel)?;
                channel.send(&nonce)?;
                code(channel.binding(), peer, own, &dialer_nonce, &nonce)
            }
            Role::Dialer => {
                let committed: [u8; 48] = array(&mut channel)?;
                channel.send(&nonce)?;
                let listener_nonce = array(&mut channel)?;
                if !hash::equal(&committed, &commitment(&listener_nonce, channel.peer(), channel.binding())) {
                    return Err(Error::new(Class::Protocol, "the other device changed its pairing value"));
                }
                code(channel.binding(), own, peer, &nonce, &listener_nonce)
            }
        };
        Ok(Self { channel, role, code })
    }

    /// The code must be entered here and confirmed there; only then is the peer returned.
    fn confirm(mut self, deadline: Instant, prompt: &mut Prompt) -> Result<PublicKey> {
        let (first, second) = self.code.split_at(HALF);
        let (shown, wanted) = match self.role {
            Role::Dialer => (first, second),
            Role::Listener => (second, first),
        };
        self.channel.set_deadline(deadline);
        if let Err(error) = enter(shown, wanted, deadline, prompt) {
            self.channel.close();
            return Err(error);
        }
        self.channel.send(CONFIRMED)?;
        if self.channel.receive(CONFIRMED.len())? != CONFIRMED {
            return Err(Error::new(Class::Protocol, "malformed pairing message"));
        }
        let peer = self.channel.peer().clone();
        self.channel.close();
        Ok(peer)
    }
}

fn enter(shown: &str, wanted: &str, deadline: Instant, prompt: &mut Prompt) -> Result<()> {
    for left in (1..=ATTEMPTS).rev() {
        let typed = prompt(shown, left).ok_or(Error::new(Class::Cancelled, "pairing was cancelled"))?;
        if Instant::now() >= deadline {
            return Err(Error::new(Class::Timeout, "the code was not entered in time"));
        }
        let typed: String = typed.chars().filter(|c| !c.is_whitespace()).collect();
        if hash::equal(typed.as_bytes(), wanted.as_bytes()) {
            return Ok(());
        }
    }
    Err(Error::new(Class::Code, "the codes do not match; do not pair these devices on this network"))
}

fn policy(key: &SigningKey) -> Peers {
    Peers::AnyExcept(key.public().id())
}

pub fn dial(key: &SigningKey, address: SocketAddr, deadline: Instant, prompt: &mut Prompt) -> Result<PublicKey> {
    let endpoint = Endpoint::new(Role::Dialer, key, policy(key))?;
    let setup = deadline.min(Instant::now() + SETUP_TIME);
    let channel = Channel::open(&endpoint, key, connect(address, setup)?, PROTOCOL, setup)?;
    Pending::agree(channel, key, Role::Dialer)?.confirm(deadline, prompt)
}

/// Listen until one device gets as far as a code. One call shows one code, so an attacker who
/// connects again and again does not get more guesses.
pub fn serve(key: &SigningKey, listener: &TcpListener, deadline: Instant, refusals: &mut Refusals, prompt: &mut Prompt) -> Result<PublicKey> {
    let endpoint = Endpoint::new(Role::Listener, key, policy(key))?;
    listen(
        listener,
        deadline,
        refusals,
        |socket, until| Pending::agree(Channel::open(&endpoint, key, socket, PROTOCOL, until)?, key, Role::Listener),
        |pending, _| Some(pending.confirm(deadline, prompt)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Computed with Python's hashlib from the definition in the contract, not with this code.
    #[test]
    fn the_code_matches_an_independent_calculation() {
        let (dialer, listener) = (KeyId::from_bytes([2; 48]), KeyId::from_bytes([3; 48]));
        assert_eq!(code(&[1; 48], dialer, listener, &[4; 32], &[5; 32]), "501415662962");
    }

    #[test]
    fn the_code_depends_on_every_input_and_on_the_direction() {
        let id = |byte| KeyId::from_bytes([byte; 48]);
        let codes = std::collections::BTreeSet::from([
            code(&[1; 48], id(2), id(3), &[4; 32], &[5; 32]),
            code(&[9; 48], id(2), id(3), &[4; 32], &[5; 32]),
            code(&[1; 48], id(9), id(3), &[4; 32], &[5; 32]),
            code(&[1; 48], id(2), id(9), &[4; 32], &[5; 32]),
            code(&[1; 48], id(2), id(3), &[9; 32], &[5; 32]),
            code(&[1; 48], id(2), id(3), &[4; 32], &[9; 32]),
            code(&[1; 48], id(3), id(2), &[5; 32], &[4; 32]),
        ]);
        assert_eq!(codes.len(), 7);
        assert!(codes.iter().all(|code| code.len() == 12 && code.bytes().all(|byte| byte.is_ascii_digit())));
    }

    fn entry(answers: &[Option<&str>], deadline: Instant) -> (Result<()>, Vec<i32>) {
        let (mut answers, mut left) = (answers.iter(), Vec::new());
        let result = enter("111111", "222222", deadline, &mut |shown, attempts| {
            assert_eq!(shown, "111111");
            left.push(attempts);
            answers.next().expect("asked too often").map(str::to_string)
        });
        (result, left)
    }

    #[test]
    fn three_entries_and_then_the_end() {
        let later = Instant::now() + std::time::Duration::from_secs(60);
        assert_eq!(entry(&[Some("222 222")], later), (Ok(()), vec![3]));
        assert_eq!(entry(&[Some(""), Some("111111"), Some("222222")], later), (Ok(()), vec![3, 2, 1]));
        let (result, left) = entry(&[Some("222223"), Some("22222"), Some("2222222")], later);
        assert_eq!((result.unwrap_err().class, left), (Class::Code, vec![3, 2, 1]));
        let (result, left) = entry(&[Some("0"), None], later);
        assert_eq!((result.unwrap_err().class, left), (Class::Cancelled, vec![3, 2]));
        let (result, _) = entry(&[Some("222222")], Instant::now());
        assert_eq!(result.unwrap_err().class, Class::Timeout);
    }
}
