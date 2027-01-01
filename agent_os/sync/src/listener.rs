// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Accepts connections until one is good. Strangers can neither stop the listener nor use up
//! its threads: handshakes are bounded in number and in time, and every refusal is counted.

use crate::channel::SETUP_TIME;
use crate::error::{Class, Error, Result};
use std::collections::{BTreeMap, HashMap};
use std::io::ErrorKind;
use std::net::{IpAddr, Shutdown, TcpListener, TcpStream};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub const MAX_HANDSHAKES: usize = 8;
/// So that one address cannot take all the places.
pub const MAX_HANDSHAKES_PER_ADDRESS: usize = 4;
const POLL: Duration = Duration::from_millis(25);

/// Why connections were refused, and how often.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Refusals(BTreeMap<&'static str, u32>);

impl Refusals {
    pub fn add(&mut self, reason: &'static str) {
        let count = self.0.entry(reason).or_default();
        *count = count.saturating_add(1);
    }
    pub fn count(&self, reason: &str) -> u32 {
        self.0.get(reason).copied().unwrap_or(0)
    }
    pub fn total(&self) -> u32 {
        self.0.values().fold(0, |sum, count| sum.saturating_add(*count))
    }
    /// `{"untrusted":2}`; reasons are fixed words.
    pub fn to_json(&self) -> String {
        let items: Vec<String> = self.0.iter().map(|(reason, count)| format!("\"{reason}\":{count}")).collect();
        format!("{{{}}}", items.join(","))
    }
}

/// Connections in setup. Dropping it cuts them, so their threads end at once.
#[derive(Default)]
struct Active(HashMap<u64, (IpAddr, TcpStream)>);

impl Active {
    fn full(&self, from: IpAddr) -> bool {
        self.0.len() >= MAX_HANDSHAKES
            || self.0.values().filter(|(address, _)| *address == from).count() >= MAX_HANDSHAKES_PER_ADDRESS
    }
}

impl Drop for Active {
    fn drop(&mut self) {
        for (_, socket) in self.0.values() {
            let _ = socket.shutdown(Shutdown::Both);
        }
    }
}

/// `open` runs on a thread per connection and must end by the deadline it gets. `serve` runs on
/// the calling thread, for one opened connection at a time; `None` means "go on listening".
pub(crate) fn listen<T: Send, R>(
    listener: &TcpListener,
    deadline: Instant,
    refusals: &mut Refusals,
    open: impl Fn(TcpStream, Instant) -> Result<T> + Sync,
    mut serve: impl FnMut(T, &mut Refusals) -> Option<Result<R>>,
) -> Result<R> {
    listener.set_nonblocking(true)?;
    let open = &open;
    std::thread::scope(|scope| {
        let (sender, results) = mpsc::channel::<(u64, Result<T>)>();
        let mut active = Active::default();
        let mut next = 0u64;
        loop {
            // Bounded, so that a flood of connections cannot keep us from the results.
            for _ in 0..MAX_HANDSHAKES {
                let (socket, from) = match listener.accept() {
                    Ok(accepted) => accepted,
                    Err(error) if matches!(error.kind(), ErrorKind::Interrupted | ErrorKind::ConnectionAborted) => continue,
                    // Nothing waiting, or out of descriptors for the moment.
                    Err(_) => break,
                };
                if active.full(from.ip()) {
                    refusals.add("busy");
                    continue;
                }
                // Some systems let an accepted socket inherit the listener's mode.
                let (Ok(()), Ok(handle)) = (socket.set_nonblocking(false), socket.try_clone()) else {
                    refusals.add(Class::Network.name());
                    continue;
                };
                let id = next;
                next += 1;
                let sender = sender.clone();
                let until = deadline.min(Instant::now() + SETUP_TIME);
                let started = std::thread::Builder::new().name("tw-handshake".into()).spawn_scoped(scope, move || {
                    let result = catch_unwind(AssertUnwindSafe(|| open(socket, until)))
                        .unwrap_or_else(|_| Err(Error::new(Class::Protocol, "internal error")));
                    let _ = sender.send((id, result));
                });
                if started.is_err() {
                    refusals.add("busy");
                    continue;
                }
                active.0.insert(id, (from.ip(), handle));
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(Error::new(Class::Timeout, "the other device did not connect in time"));
            }
            let Ok((id, result)) = results.recv_timeout(POLL.min(left)) else { continue };
            active.0.remove(&id);
            match result {
                Ok(opened) => {
                    if let Some(result) = serve(opened, refusals) {
                        return result;
                    }
                }
                // Our own key store failed. That is not the peer's fault and will not pass.
                Err(error) if error.class == Class::Key => return Err(error),
                Err(error) => refusals.add(error.class.name()),
            }
        }
    })
}
