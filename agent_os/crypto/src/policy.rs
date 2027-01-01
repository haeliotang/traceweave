// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Suite registry and policy: the single source for what is approved, and for what.
//!
//! `security/crypto-policy.json` mirrors this table for the Java, Python and CI checks;
//! `tests/policy.rs` fails when the two differ.

use crate::error::{CryptoError, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// May create and accept.
    Approved,
    /// May read existing data through an explicit migration only. Never creates.
    Deprecated,
    /// Refused everywhere. Listed so that the refusal is deliberate.
    Forbidden,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Signature,
    Envelope,
    KeyExchange,
}

/// One versioned combination of algorithms. Numbers are never reused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Suite {
    pub id: u16,
    pub name: &'static str,
    pub kind: Kind,
    pub status: Status,
    /// NIST security category claimed for the post-quantum part; 0 means none.
    pub pq_category: u8,
    pub standard: &'static str,
}

/// Both component signatures are required (RFC 10073).
pub const SIG_COMPOSITE: Suite = Suite {
    id: 0x0101,
    name: "mldsa65-ecdsa-p256-sha512",
    kind: Kind::Signature,
    status: Status::Approved,
    pq_category: 3,
    standard: "RFC 10073; FIPS 204; FIPS 186-5",
};
/// The composite plus a hash-based signature. All three are required, so it holds as long as one of
/// the three does. Always used for the recovery key, and for an identity key after a migration.
pub const SIG_RECOVERY: Suite = Suite {
    id: 0x0102,
    name: "mldsa65-ecdsa-p256-sha512+slhdsa-sha2-192s",
    kind: Kind::Signature,
    status: Status::Approved,
    pq_category: 3,
    standard: "RFC 10073; FIPS 204; FIPS 205; FIPS 186-5",
};
pub const SIG_P256_ONLY: Suite = Suite {
    id: 0x0001,
    name: "ecdsa-p256-sha256",
    kind: Kind::Signature,
    status: Status::Forbidden,
    pq_category: 0,
    standard: "FIPS 186-5",
};
/// Passphrase envelope.
pub const ENV_PASSPHRASE: Suite = Suite {
    id: 0x0201,
    name: "argon2id-hkdf-sha384-aes256gcm",
    kind: Kind::Envelope,
    status: Status::Approved,
    pq_category: 5,
    standard: "RFC 9106; RFC 5869; SP 800-38D",
};
/// Envelope under a 256-bit key held by a key store.
pub const ENV_KEY: Suite = Suite {
    id: 0x0202,
    name: "hkdf-sha384-aes256gcm",
    kind: Kind::Envelope,
    status: Status::Approved,
    pq_category: 5,
    standard: "RFC 5869; SP 800-38D",
};
/// TWPN1, TAOS and other PBKDF2 containers.
pub const ENV_PBKDF2: Suite = Suite {
    id: 0x0002,
    name: "pbkdf2-hmac-sha256-aes256gcm",
    kind: Kind::Envelope,
    status: Status::Deprecated,
    pq_category: 0,
    standard: "RFC 8018; SP 800-38D",
};
/// TWPN2 and TWPH3 containers.
pub const ENV_ARGON2_V0: Suite = Suite {
    id: 0x0003,
    name: "argon2id-19mib-aes256gcm",
    kind: Kind::Envelope,
    status: Status::Deprecated,
    pq_category: 0,
    standard: "RFC 9106; SP 800-38D",
};
pub const KEX_HYBRID: Suite = Suite {
    id: 0x0301,
    name: "x25519mlkem768",
    kind: Kind::KeyExchange,
    status: Status::Approved,
    pq_category: 3,
    standard: "RFC 10024; FIPS 203; RFC 7748",
};
pub const KEX_X25519: Suite = Suite {
    id: 0x0004,
    name: "x25519",
    kind: Kind::KeyExchange,
    status: Status::Forbidden,
    pq_category: 0,
    standard: "RFC 7748",
};

pub const REGISTRY: &[Suite] = &[
    SIG_P256_ONLY,
    ENV_PBKDF2,
    ENV_ARGON2_V0,
    KEX_X25519,
    SIG_COMPOSITE,
    SIG_RECOVERY,
    ENV_PASSPHRASE,
    ENV_KEY,
    KEX_HYBRID,
];

/// Look up a suite that may be used to create or accept data of this kind.
pub fn approved(id: u16, kind: Kind) -> Result<&'static Suite> {
    let suite = REGISTRY
        .iter()
        .find(|suite| suite.id == id)
        .ok_or(CryptoError::UnknownSuite(id))?;
    if suite.kind != kind || suite.status != Status::Approved {
        return Err(CryptoError::SuiteNotAllowed(id));
    }
    Ok(suite)
}

/// What a signing key may be used for. The value is part of the encoded key and of its id, so
/// the same key material under another usage is another key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum KeyUsage {
    /// Personal identity: changes the identity log.
    Identity = 1,
    /// Offline recovery authority of an identity.
    Recovery = 2,
    /// A device: handoffs, requests, session bindings.
    Device = 3,
    /// Release manifests.
    Release = 4,
    /// Owner approvals of a computation.
    Approval = 5,
}

impl KeyUsage {
    pub fn from_byte(value: u8) -> Result<Self> {
        Ok(match value {
            1 => Self::Identity,
            2 => Self::Recovery,
            3 => Self::Device,
            4 => Self::Release,
            5 => Self::Approval,
            _ => return Err(CryptoError::Malformed("key usage")),
        })
    }

    /// The suites that a key of this usage may have, from the first to the strongest. The number is
    /// in each key, so a log can hold keys of several suites.
    pub fn suites(self) -> &'static [Suite] {
        match self {
            Self::Identity => &[SIG_COMPOSITE, SIG_RECOVERY],
            Self::Recovery => &[SIG_RECOVERY],
            Self::Device | Self::Release | Self::Approval => &[SIG_COMPOSITE],
        }
    }

    /// The suite of a new key, unless the caller moves on to a later one.
    pub fn suite(self) -> &'static Suite {
        &self.suites()[0]
    }

    /// The approved suite for this usage, or an error.
    pub fn accept(self, id: u16) -> Result<&'static Suite> {
        let suite = approved(id, Kind::Signature)?;
        if self.suites().contains(suite) { Ok(suite) } else { Err(CryptoError::SuiteNotAllowed(id)) }
    }

    /// The suite to move to when `id` is ageing or has failed. Each one holds where the one
    /// before it breaks.
    pub fn next_suite(self, id: u16) -> Option<&'static Suite> {
        self.suites().iter().skip_while(|suite| suite.id != id).nth(1)
    }

    /// The last suite of the list, for an identity that starts again after a recovery.
    pub fn strongest_suite(self) -> &'static Suite {
        self.suites().last().unwrap_or(self.suite())
    }

    /// Whether replacing a key of the suite `old` by one of the suite `new` gives something up.
    pub fn is_downgrade(self, old: u16, new: u16) -> bool {
        let position = |id| self.suites().iter().position(|suite| suite.id == id);
        position(new) < position(old)
    }
}

/// Why something is signed or sealed. The string is the domain separator; the list is closed,
/// so a received message can never introduce a new one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Purpose {
    context: &'static str,
    usage: Option<KeyUsage>,
}

impl Purpose {
    const fn signing(context: &'static str, usage: KeyUsage) -> Self {
        Self { context, usage: Some(usage) }
    }
    const fn sealing(context: &'static str) -> Self {
        Self { context, usage: None }
    }
    pub const fn context(&self) -> &'static str {
        self.context
    }
    pub(crate) fn require_usage(&self, usage: KeyUsage) -> Result<()> {
        if self.usage == Some(usage) { Ok(()) } else { Err(CryptoError::WrongKeyUsage) }
    }
    pub(crate) fn require_sealing(&self) -> Result<()> {
        if self.usage.is_none() { Ok(()) } else { Err(CryptoError::WrongKeyUsage) }
    }
}

pub mod purpose {
    use super::{KeyUsage, Purpose};

    // Identity log.
    pub const IDENTITY_GENESIS: Purpose = Purpose::signing("traceweave/identity/genesis/v2", KeyUsage::Identity);
    pub const IDENTITY_GENESIS_RECOVERY: Purpose = Purpose::signing("traceweave/identity/genesis-recovery/v2", KeyUsage::Recovery);
    pub const IDENTITY_RECORD: Purpose = Purpose::signing("traceweave/identity/record/v2", KeyUsage::Identity);
    pub const IDENTITY_POSSESSION: Purpose = Purpose::signing("traceweave/identity/possession/v2", KeyUsage::Identity);
    pub const IDENTITY_RECOVERY: Purpose = Purpose::signing("traceweave/identity/recovery/v2", KeyUsage::Recovery);
    pub const RECOVERY_POSSESSION: Purpose = Purpose::signing("traceweave/identity/recovery-possession/v2", KeyUsage::Recovery);
    pub const DEVICE_POSSESSION: Purpose = Purpose::signing("traceweave/device/possession/v2", KeyUsage::Device);
    // Device statements.
    pub const HANDOFF: Purpose = Purpose::signing("traceweave/handoff/v4", KeyUsage::Device);
    pub const TRPT_REQUEST: Purpose = Purpose::signing("traceweave/trpt/request/v2", KeyUsage::Device);
    pub const TRPT_RESPONSE: Purpose = Purpose::signing("traceweave/trpt/response/v2", KeyUsage::Device);
    pub const HTTP_CHALLENGE: Purpose = Purpose::signing("traceweave/http/challenge/v2", KeyUsage::Device);
    pub const TLS_CERTIFICATE: Purpose = Purpose::signing("traceweave/tls/certificate/v1", KeyUsage::Device);
    pub const AUDIT_SEGMENT: Purpose = Purpose::signing("traceweave/audit/segment/v2", KeyUsage::Device);
    pub const AUDIT_ANCHOR: Purpose = Purpose::signing("traceweave/audit/anchor/v2", KeyUsage::Device);
    pub const NODE_CHANNEL: Purpose = Purpose::signing("traceweave/node/channel/v2", KeyUsage::Device);
    pub const SYNC_CHANNEL: Purpose = Purpose::signing("traceweave/sync/channel/v3", KeyUsage::Device);
    // Owner policy files on a node.
    pub const PIN_FILE: Purpose = Purpose::signing("traceweave/pin-file/v2", KeyUsage::Identity);
    pub const ADAPTERS: Purpose = Purpose::signing("traceweave/adapters/v2", KeyUsage::Identity);
    // Release and approvals.
    pub const RELEASE_MANIFEST: Purpose = Purpose::signing("traceweave/release/manifest/v1", KeyUsage::Release);
    pub const COMPUTE_APPROVAL: Purpose = Purpose::signing("traceweave/approval/compute/v3", KeyUsage::Approval);
    pub const PROOF_APPROVAL: Purpose = Purpose::signing("traceweave/approval/proof/v2", KeyUsage::Approval);
    // Envelopes.
    pub const SEALED_STATE: Purpose = Purpose::sealing("traceweave/sealed/state/v3");
    pub const SEALED_HANDOFF: Purpose = Purpose::sealing("traceweave/sealed/handoff/v4");
    pub const SEALED_KEY: Purpose = Purpose::sealing("traceweave/sealed/key/v1");
    pub const SEALED_ARCHIVE: Purpose = Purpose::sealing("traceweave/sealed/memory-archive/v4");

    pub const ALL: &[Purpose] = &[
        IDENTITY_GENESIS, IDENTITY_GENESIS_RECOVERY, IDENTITY_RECORD, IDENTITY_POSSESSION,
        IDENTITY_RECOVERY, RECOVERY_POSSESSION, DEVICE_POSSESSION, HANDOFF, TRPT_REQUEST,
        TRPT_RESPONSE, HTTP_CHALLENGE, TLS_CERTIFICATE, AUDIT_SEGMENT, AUDIT_ANCHOR, NODE_CHANNEL, SYNC_CHANNEL,
        PIN_FILE, ADAPTERS, RELEASE_MANIFEST, COMPUTE_APPROVAL, PROOF_APPROVAL, SEALED_STATE,
        SEALED_HANDOFF, SEALED_KEY, SEALED_ARCHIVE,
    ];
}
