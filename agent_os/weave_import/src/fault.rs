// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Fault-injection points of the commit protocol (test builds only).
//!
//! With the non-default `fault-injection` feature, [`point`] stops the process at the named
//! point when `TRACEWEAVE_WEAVE_FAULT_AT` names it: it writes the point name to the file named
//! by `TRACEWEAVE_WEAVE_FAULT_SIGNAL` and then sleeps until the test harness kills it with
//! `SIGKILL`. A default build compiles every point to nothing and reads no environment.

/// The named points, in protocol order (see `store`).
pub const POINTS: [&str; 7] = [
    "journal",
    "staged",
    "meta",
    "commit-journal",
    "audit",
    "moved",
    "index",
];

/// A commit-protocol point.
#[cfg(feature = "fault-injection")]
pub fn point(name: &str) {
    // `TRACEWEAVE_WEAVE_FAULT_DELAY_AT` + `_MS`: hold the point (and the node lock) for a while,
    // so a concurrency test can start a second process inside the window.
    if std::env::var("TRACEWEAVE_WEAVE_FAULT_DELAY_AT")
        .ok()
        .as_deref()
        == Some(name)
    {
        let millis = std::env::var("TRACEWEAVE_WEAVE_FAULT_DELAY_MS")
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(1000);
        std::thread::sleep(std::time::Duration::from_millis(millis));
    }
    if std::env::var("TRACEWEAVE_WEAVE_FAULT_AT").ok().as_deref() == Some(name) {
        if let Ok(signal) = std::env::var("TRACEWEAVE_WEAVE_FAULT_SIGNAL") {
            let _ = std::fs::write(signal, name.as_bytes());
        }
        loop {
            std::thread::sleep(std::time::Duration::from_secs(3600));
        }
    }
}

/// A commit-protocol point (no-op without the `fault-injection` feature).
#[cfg(not(feature = "fault-injection"))]
#[inline(always)]
pub fn point(_name: &str) {}

/// True when this build carries the fault-injection points.
#[must_use]
pub const fn enabled() -> bool {
    cfg!(feature = "fault-injection")
}
