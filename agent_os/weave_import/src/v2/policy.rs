// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! The operator's policy file, and the policy that a run really uses.

use hyphaweave_verify_2::json;
use hyphaweave_verify_2::time::Timestamp;
use hyphaweave_verify_2::v2::{limits, policy::Policy};

use crate::{sha256_hex, ImportError};

/// Bound on the policy file.
pub const MAX_POLICY_BYTES: u64 = limits::MAX_POLICY_BYTES as u64;

/// The policy of one run: the operator's file with `evaluation_time` set by [`apply`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppliedPolicy {
    /// The exact bytes that the verifier gets.
    pub bytes: Vec<u8>,
    /// SHA-256 of `bytes`; names the stored file.
    pub sha256: String,
    /// SHA-256 of the policy without `evaluation_time`: two files that differ only there are the
    /// same policy.
    pub content_sha256: String,
    /// The number the operator gave it.
    pub version: i64,
    /// The time the verdict is asked for, in Unix milliseconds.
    pub evaluation_ms: i64,
    /// The same as text.
    pub evaluation_time: String,
}

/// Checks the operator's file and sets the time of the run: the later of the file's value and the
/// node's clock. A value left in the past would switch every cutoff off.
///
/// # Errors
/// [`ImportError::Usage`] for a file the verifier refuses, and after `digest_cutoff`: then the
/// verifier takes no context, and without context a withheld recovery stays unnoticed.
pub fn apply(file: &[u8], now_ms: i64) -> Result<AppliedPolicy, ImportError> {
    let usage = |message: String| ImportError::Usage(message);
    let given = Policy::parse(file).map_err(|error| usage(error.0))?;
    let now = Timestamp::from_unix_millis(now_ms)
        .ok_or_else(|| usage(format!("policy: the time {now_ms} ms cannot be written")))?;
    let evaluation = given.evaluation_time.max(now);
    let object = json::parse_object(file)
        .map_err(|error| usage(format!("policy: not readable ({})", error.code)))?;
    let timeless = object.without("evaluation_time");
    let content_sha256 = sha256_hex(&json::canonical_object_bytes(&timeless));
    let mut used = timeless;
    used.insert("evaluation_time", evaluation.to_ts_string().as_str());
    let bytes = json::canonical_object_bytes(&used);
    let checked = Policy::parse(&bytes).map_err(|error| usage(error.0))?;
    if let Some(cutoff) = checked.passed_digest_cutoff() {
        return Err(usage(format!(
            "policy: digest_cutoff {} has passed; not supported, because the verifier then takes no \
             context and an identity recovery seen earlier would be forgotten",
            cutoff.to_ts_string()
        )));
    }
    Ok(AppliedPolicy {
        sha256: sha256_hex(&bytes),
        bytes,
        content_sha256,
        version: checked.version,
        evaluation_ms: evaluation.to_unix_millis(),
        evaluation_time: evaluation.to_ts_string(),
    })
}

/// The last policy used in a store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LastPolicy {
    /// Its version.
    pub version: i64,
    /// See [`AppliedPolicy::content_sha256`].
    pub content_sha256: String,
    /// See [`AppliedPolicy::evaluation_ms`].
    pub evaluation_ms: i64,
}

/// What [`admit`] found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Admitted {
    /// The store has not seen this version yet.
    pub new_version: bool,
    /// The time is before the last one and the operator asked for it.
    pub earlier_time: bool,
}

impl Admitted {
    /// True when the use has to be recorded even if nothing else changes.
    #[must_use]
    pub fn must_record(self) -> bool {
        self.new_version || self.earlier_time
    }
}

/// Refuses a way back: an older version, other content under the same number, or an earlier time
/// unless `accept_earlier_time`.
///
/// # Errors
/// [`ImportError::Usage`] naming the reason.
pub fn admit(
    policy: &AppliedPolicy,
    last: Option<&LastPolicy>,
    accept_earlier_time: bool,
) -> Result<Admitted, ImportError> {
    let Some(last) = last else {
        return Ok(Admitted {
            new_version: true,
            earlier_time: false,
        });
    };
    if policy.version < last.version {
        return Err(ImportError::Usage(format!(
            "policy: version {} is older than version {} already used here",
            policy.version, last.version
        )));
    }
    if policy.version == last.version && policy.content_sha256 != last.content_sha256 {
        return Err(ImportError::Usage(format!(
            "policy: version {} was used here with other content; a changed policy needs a higher version",
            policy.version
        )));
    }
    let earlier_time = policy.evaluation_ms < last.evaluation_ms;
    if earlier_time && !accept_earlier_time {
        return Err(ImportError::Usage(format!(
            "policy: the evaluation time {} is before the last one used here; check the clock. To go on all the \
             same: --accept-earlier-time true",
            policy.evaluation_time
        )));
    }
    Ok(Admitted {
        new_version: policy.version > last.version,
        earlier_time,
    })
}
