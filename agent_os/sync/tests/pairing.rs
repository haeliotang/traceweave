// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Pairing over real sockets, honest and attacked.

mod common;

use common::*;
use std::net::SocketAddr;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use traceweave_crypto::{hash, random, PublicKey, SigningKey};
use traceweave_sync::channel::Channel;
use traceweave_sync::listener::Refusals;
use traceweave_sync::pairing::{dial, serve, PROTOCOL};
use traceweave_sync::{Class, Result};

/// Two users: each tells the other what the own phone shows, and types what `edit` makes of it.
struct User {
    say: mpsc::Sender<String>,
    hear: mpsc::Receiver<String>,
    asked: usize,
}

fn users() -> (User, User) {
    let ((a, from_a), (b, from_b)) = (mpsc::channel(), mpsc::channel());
    (User { say: a, hear: from_b, asked: 0 }, User { say: b, hear: from_a, asked: 0 })
}

impl User {
    fn read_out(&mut self, shown: &str) -> Option<String> {
        self.asked += 1;
        assert!(shown.len() == 6 && shown.bytes().all(|byte| byte.is_ascii_digit()));
        let _ = self.say.send(shown.to_string());
        self.hear.recv_timeout(Duration::from_secs(10)).ok()
    }
}

struct Outcome {
    dialer: Result<PublicKey>,
    listener: Result<PublicKey>,
    refusals: Refusals,
}

fn pair(
    alice: &SigningKey,
    bob: &SigningKey,
    seconds: u64,
    dialer: impl FnMut(&str, i32) -> Option<String> + Send,
    listens: impl FnMut(&str, i32) -> Option<String> + Send,
) -> Outcome {
    let (socket, address) = listener();
    let (mut dialer, mut listens) = (dialer, listens);
    std::thread::scope(|scope| {
        let server = scope.spawn(move || {
            let mut refusals = Refusals::default();
            (serve(bob, &socket, within(seconds), &mut refusals, &mut listens), refusals)
        });
        let result = dial(alice, address, within(seconds), &mut dialer);
        let (listener, refusals) = server.join().unwrap();
        Outcome { dialer: result, listener, refusals }
    })
}

fn class<T>(result: Result<T>) -> Class {
    result.err().expect("must fail").class
}

#[test]
fn both_sides_learn_the_other_key_and_the_halves_differ() {
    let (alice, bob) = (device(), device());
    let mut codes = std::collections::BTreeSet::new();
    for _ in 0..3 {
        let (mut a, mut b) = users();
        let (send, shown) = mpsc::channel();
        let other = send.clone();
        let outcome = pair(
            &alice,
            &bob,
            20,
            |digits, _| { send.send((0, digits.to_string())).unwrap(); a.read_out(digits) },
            |digits, _| { other.send((1, digits.to_string())).unwrap(); b.read_out(digits) },
        );
        assert_eq!(outcome.dialer.as_ref(), Ok(bob.public()));
        assert_eq!(outcome.listener.as_ref(), Ok(alice.public()));
        assert_eq!(outcome.refusals.total(), 0);
        let mut code: Vec<_> = shown.try_iter().collect();
        code.sort();
        assert!(codes.insert(code), "a new session needs a new code");
    }
}

#[test]
fn copying_the_digits_from_the_own_screen_does_not_confirm() {
    let (alice, bob) = (device(), device());
    let mut left = Vec::new();
    let outcome = pair(
        &alice,
        &bob,
        20,
        |digits, attempts| { left.push(attempts); Some(digits.to_string()) },
        // The listener's user is slow; the dialer has given up by then.
        |_, _| { std::thread::sleep(Duration::from_millis(300)); None },
    );
    assert_eq!(left, [3, 2, 1]);
    assert_eq!(class(outcome.dialer), Class::Code);
    assert_eq!(class(outcome.listener), Class::Cancelled);
}

#[test]
fn one_confirmation_is_not_enough() {
    let (alice, bob) = (device(), device());
    // The dialer enters the right digits; the listener's user cancels, or gets it wrong.
    for wrong in [None, Some("no".to_string())] {
        let (mut a, b) = users();
        let expected = if wrong.is_none() { Class::Cancelled } else { Class::Code };
        let outcome = pair(&alice, &bob, 20, |digits, _| a.read_out(digits), |digits, _| {
            let _ = b.say.send(digits.to_string());
            std::thread::sleep(Duration::from_millis(100));
            wrong.clone()
        });
        assert_eq!(class(outcome.dialer), Class::Closed);
        assert_eq!(class(outcome.listener), expected);
    }
    // And the other way round.
    let (a, mut b) = users();
    let outcome = pair(&alice, &bob, 20, |digits, _| { let _ = a.say.send(digits.to_string()); None }, |digits, _| b.read_out(digits));
    assert_eq!(class(outcome.dialer), Class::Cancelled);
    assert_eq!(class(outcome.listener), Class::Closed);
}

#[test]
fn a_peer_that_never_confirms_runs_into_the_deadline() {
    let (alice, bob) = (device(), device());
    let (mut a, b) = users();
    let started = Instant::now();
    let outcome = pair(&alice, &bob, 2, |digits, _| a.read_out(digits), |digits, _| {
        let _ = b.say.send(digits.to_string());
        std::thread::sleep(Duration::from_millis(2_500));
        Some("too late".into())
    });
    assert_eq!(class(outcome.dialer), Class::Timeout);
    assert_eq!(class(outcome.listener), Class::Timeout);
    assert!(started.elapsed() < Duration::from_secs(6));
}

/// Mallory's half of the protocol, written from the contract and not with the library's code.
fn labelled(domain: &str, parts: &[&[u8]]) -> [u8; 48] {
    hash::labelled(domain, parts)
}

fn as_listener(channel: &mut Channel, own: &SigningKey, commit_to: [u8; 32], reveal: [u8; 32]) -> Result<[u8; 32]> {
    let binding = *channel.binding();
    channel.send(&labelled("traceweave/pair/commit/v2", &[&commit_to, own.public().encode(), &binding]))?;
    let nonce = channel.receive(32)?;
    channel.send(&reveal)?;
    Ok(nonce.try_into().unwrap())
}

fn mallory_accepts(mallory: &SigningKey, socket: &std::net::TcpListener) -> Channel {
    let mut channel = bare_accept(mallory, socket, PROTOCOL).unwrap();
    channel.check_proof().unwrap();
    channel.prove(mallory).unwrap();
    channel
}

fn mallory_dials(mallory: &SigningKey, address: SocketAddr) -> Channel {
    let mut channel = bare_dial(mallory, anyone(mallory), address, PROTOCOL).unwrap();
    channel.prove(mallory).unwrap();
    channel.check_proof().unwrap();
    channel
}

/// Mallory pairs with both phones and says "confirmed" to both. The users compare honestly.
#[test]
fn a_man_in_the_middle_gives_different_codes_and_cannot_finish() {
    let (alice, bob, mallory) = (device(), device(), device());
    let (bob_socket, bob_address) = listener();
    let (mallory_socket, mallory_address) = listener();
    let (mut a, mut b) = users();
    std::thread::scope(|scope| {
        let bob = scope.spawn(|| {
            let shown = std::cell::RefCell::new(String::new());
            let result = serve(&bob, &bob_socket, within(20), &mut Refusals::default(), &mut |digits, _| {
                *shown.borrow_mut() = digits.to_string();
                b.read_out(digits)
            });
            (result, shown.into_inner(), b.asked)
        });
        scope.spawn(|| {
            let nonce = random::bytes().unwrap();
            let mut to_alice = mallory_accepts(&mallory, &mallory_socket);
            let alice_nonce = as_listener(&mut to_alice, &mallory, nonce, nonce).unwrap();
            let mut to_bob = mallory_dials(&mallory, bob_address);
            to_bob.receive(48).unwrap();
            to_bob.send(&alice_nonce).unwrap();
            to_bob.receive(32).unwrap();
            for channel in [&mut to_alice, &mut to_bob] {
                let _ = channel.send(b"confirmed");
            }
            for channel in [&mut to_alice, &mut to_bob] {
                assert!(channel.receive_or_end(9).ok().flatten().is_none(), "a victim confirmed");
            }
        });
        let mut shown = String::new();
        let result = dial(&alice, mallory_address, within(20), &mut |digits, _| {
            shown = digits.to_string();
            a.read_out(digits)
        });
        assert_eq!(class(result), Class::Code, "three honest comparisons, three mismatches");
        drop(a);
        let (result, bob_shown, asked) = bob.join().unwrap();
        assert_eq!(class(result), Class::Code, "three honest comparisons, three mismatches");
        assert_eq!((asked, shown.len(), bob_shown.len()), (3, 6, 6));
    });
}

#[test]
fn a_listener_that_changes_its_nonce_is_caught_before_a_code_is_shown() {
    let (alice, mallory) = (device(), device());
    let (socket, address) = listener();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let mut channel = mallory_accepts(&mallory, &socket);
            as_listener(&mut channel, &mallory, [1; 32], [2; 32]).unwrap();
            assert!(channel.receive(9).is_err());
        });
        let error = dial(&alice, address, within(10), &mut |_, _| panic!("no code may be shown")).unwrap_err();
        assert_eq!(error.class, Class::Protocol);
    });
}

#[test]
fn malformed_messages_and_strangers_do_not_use_up_the_listener() {
    let (alice, bob, mallory) = (device(), device(), device());
    let (socket, address) = listener();
    let (mut a, mut b) = users();
    std::thread::scope(|scope| {
        let server = scope.spawn(|| {
            let mut refusals = Refusals::default();
            (serve(&bob, &socket, within(30), &mut refusals, &mut |digits, _| b.read_out(digits)), refusals, b.asked)
        });
        for nonce in [&[0u8; 31][..], &[0; 33]] {
            let mut channel = mallory_dials(&mallory, address);
            channel.receive(48).unwrap();
            channel.send(nonce).unwrap();
            assert!(channel.receive(32).is_err());
        }
        // Speaks sync, not pairing.
        let mut channel = bare_dial(&mallory, anyone(&mallory), address, traceweave_sync::sync::PROTOCOL).unwrap();
        channel.prove(&mallory).unwrap();
        assert!(channel.receive(4_000).is_err());
        assert_eq!(dial(&alice, address, within(20), &mut |digits, _| a.read_out(digits)).as_ref(), Ok(bob.public()));
        let (result, refusals, asked) = server.join().unwrap();
        assert_eq!((result.as_ref(), asked), (Ok(alice.public()), 1));
        assert_eq!((refusals.count("protocol"), refusals.count("limit"), refusals.count("proof")), (1, 1, 1), "{refusals:?}");
    });
}

#[test]
fn a_false_confirmation_is_refused() {
    let (alice, mallory) = (device(), device());
    let (socket, address) = listener();
    std::thread::scope(|scope| {
        let (tell, digits) = mpsc::channel::<String>();
        scope.spawn(move || {
            let mut channel = mallory_accepts(&mallory, &socket);
            let binding = *channel.binding();
            let nonce = as_listener(&mut channel, &mallory, [1; 32], [1; 32]).unwrap();
            let code = labelled("traceweave/pair/code/v2", &[&binding, channel.peer().id().as_bytes(), mallory.public().id().as_bytes(), &nonce, &[1; 32]]);
            let code = code.iter().fold(0u64, |rest, byte| (rest * 256 + u64::from(*byte)) % 1_000_000_000_000);
            tell.send(format!("{code:012}")[6..].to_string()).unwrap();
            channel.send(b"cancelled").unwrap();
            let _ = channel.receive(9);
        });
        let result = dial(&alice, address, within(10), &mut |_, _| digits.recv().ok());
        assert_eq!(class(result), Class::Protocol);
    });
}

#[test]
fn a_device_does_not_pair_with_itself() {
    let alice = device();
    let (socket, address) = listener();
    std::thread::scope(|scope| {
        let server = scope.spawn(|| {
            let mut refusals = Refusals::default();
            let result = serve(&alice, &socket, within(3), &mut refusals, &mut |_, _| panic!("no code may be shown"));
            (result, refusals)
        });
        assert_eq!(class(dial(&alice, address, within(5), &mut |_, _| panic!("no code may be shown"))), Class::Untrusted);
        let (result, refusals) = server.join().unwrap();
        assert_eq!((class(result), refusals.total()), (Class::Timeout, 1));
    });
}
