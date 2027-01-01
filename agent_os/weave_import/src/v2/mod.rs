// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Import of `weave-record/2` containers (`docs/weave_record_2_import_2027-01-02.md`).
//!
//! Separate from version 1 in everything that decides: its own verifier
//! ([`crate::hyphaweave_verify_2`]), its own store and its own metadata. Nothing here looks at a
//! format to choose a verifier, and nothing tries the other one. Intake, storage port and
//! transactions are shared.
//!
//! - [`policy`]: trust comes only from the operator's `weave-policy/1` file;
//! - [`judge`]: runs the verifier over a container, a policy and a context, and decides;
//! - [`store`]: what is kept, and the history that later runs get as context.
//!
//! Every code and verdict comes from the verifier. What is added here only refuses more.

pub mod judge;
pub mod policy;
pub mod store;

/// The record format read here.
pub const RECORD_FORMAT: &str = "weave-record/2";

/// What `valid` says and does not say. A host shows it with every result.
pub const MEANING: &str = "valid means: signed by keys that the identity logs authorise, as far as these logs are known here, \
under this policy and at this evaluation time. It does not mean that the content is true. \
The format and its verifier were reviewed by AI only";
