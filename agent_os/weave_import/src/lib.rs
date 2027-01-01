// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Traceweave import adapter for `weave-record/1` (J1b) and `weave-record/2` ([`v2`]) containers.
//! What follows is about version 1, unless it says otherwise.
//!
//! The crate takes delivery of a container exported by another system, verifies it with the
//! embedded Hyphaweave H1 verifier (`hyphaweave-verify`, pinned to [`HYPHAWEAVE_REV`]) and stores
//! the received bytes unchanged (`weave-record/1` §11.11). It writes no verification logic of
//! its own: every verdict, error code, notice and limitation comes from H1, and the stored
//! report is H1's §14.6 report bytes.
//!
//! Layers:
//! - [`intake`] reads what the operator hands over (a directory or a zip) with bounded reads,
//!   refusing symbolic links, special files and non-UTF-8 names before anything is verified;
//! - [`assess`] is the step that verifies and decides whether to take the container. It writes
//!   nothing;
//! - [`port`] is the storage port: the adapter stores and returns bytes and cannot reinterpret
//!   them. [`port::FsPort`] is the filesystem adapter, [`port::MemoryPort`] the test double;
//! - [`journal`] is one transaction over the port: staging, the audit entry as the commit point and
//!   recovery after a crash. Both versions use it;
//! - [`store`] is the import protocol: receiving, trust, re-verification and listing.
//!
//! The crate is offline (no network dependency, no `std::net`), deterministic and platform
//! neutral: it has no Android, JNI, SQLite or transport dependency and compiles for
//! `aarch64-linux-android` without a C toolchain.

#![forbid(unsafe_code)]

pub mod assess;
pub mod fault;
pub mod intake;
pub mod journal;
pub mod port;
pub mod store;
pub mod v2;

use std::fmt;

/// The embedded H1 verifier, re-exported so hosts and their tests use exactly this build.
pub use hyphaweave_verify;
/// The embedded verifier for `weave-record/2`. Only [`v2`] uses it.
pub use hyphaweave_verify_2;

/// The Hyphaweave commit whose `hyphaweave-verify` library is embedded. The report's
/// `verifier.version` is the crate version (`1.0.2` at the current pin) and cannot tell H1
/// revisions apart, so Traceweave records this full commit id in every stored metadata file
/// and report path. A test checks it against the commit pinned in `Cargo.lock`.
pub const HYPHAWEAVE_REV: &str = "7353a1fa3a38a01b28ea92abecd0821ce3043679";

/// The commit of the verifier for `weave-record/2` (crate version 2.0.0), embedded beside the other.
pub const HYPHAWEAVE_2_REV: &str = "b8f313a13791b89541ceac30b378e8863ac54d73";

/// Where the pinned commit comes from.
pub const HYPHAWEAVE_REPOSITORY: &str = "https://github.com/haeliotang/hyphaweave";

/// The one record format that the verifier at [`HYPHAWEAVE_REV`] reads.
pub const RECORD_FORMAT: &str = "weave-record/1";

/// Its status. The Hyphaweave project retired it on 2027-01-01 without a repair.
pub const RECORD_FORMAT_STATUS: &str = "retired";

/// What a reader of any result has to know. A host shows it next to imported containers.
pub const RECORD_FORMAT_WARNING: &str = "weave-record/1 is retired: a forged container can be reported as valid, \
in one case without any stolen key (Hyphaweave S-01, S-19, S-20). Do not rely on `valid` or on the actor type; \
compare the key id of the actor with one that you know";

/// Device-side cap on one received container: the zip bytes, or the summed bytes of the files
/// of a directory container. H1 needs a zip in memory, and §13 allows containers up to 1 GiB;
/// a phone-class device takes far less. 64 MiB is the order of a `.taos` archive; a Koinoweave
/// export is split every 5000 records by default, far below it.
pub const DEVICE_MAX_CONTAINER_BYTES: u64 = 64 * 1024 * 1024;

/// Device-side cap on the number of files and directories in a received directory container
/// (the §13 `MAX_CONTAINER_ENTRIES` value).
pub const DEVICE_MAX_CONTAINER_ENTRIES: usize = hyphaweave_verify::limits::MAX_CONTAINER_ENTRIES;

/// Bound on one declaration handed to `weave-trust` (the §13 record limit).
pub const DEVICE_MAX_RECORD_BYTES: u64 = hyphaweave_verify::limits::MAX_RECORD_BYTES as u64;

/// Why an import, trust or re-verification step did not run to a decision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportError {
    /// The input could not be used: unreadable, not a container shape, over a device limit,
    /// a symbolic link or special file, a usage error from H1. Nothing is stored.
    Usage(String),
    /// The storage adapter failed.
    Store(String),
}

impl fmt::Display for ImportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage(message) => write!(formatter, "usage: {message}"),
            Self::Store(message) => write!(formatter, "storage: {message}"),
        }
    }
}

impl std::error::Error for ImportError {}

/// Lowercase hex SHA-256 of `bytes` (H1's digest primitive; no second hash implementation).
#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    hyphaweave_verify::digest::to_lower_hex(&hyphaweave_verify::digest::sha256(bytes))
}
