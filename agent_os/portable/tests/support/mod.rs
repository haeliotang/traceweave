// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Real keys for tests, derived from a number so that runs are repeatable.
#![allow(dead_code)]

use traceweave_crypto::{KeyUsage, SigningKey};
use traceweave_portable::{DeviceKeyRequest, IdentityBook};

pub fn key(usage: KeyUsage, seed: u8) -> SigningKey {
    SigningKey::derive(usage, &[seed; 32], "test").unwrap()
}

pub fn request(device_id: &str, seed: u8) -> DeviceKeyRequest {
    DeviceKeyRequest::new(device_id, &key(KeyUsage::Device, seed)).unwrap()
}

pub struct Owner {
    pub identity: SigningKey,
    pub recovery: SigningKey,
}

pub fn owner() -> (Owner, IdentityBook) {
    let owner = Owner { identity: key(KeyUsage::Identity, 1), recovery: key(KeyUsage::Recovery, 2) };
    let book = IdentityBook::genesis(&owner.identity, &owner.recovery, 0).unwrap();
    (owner, book)
}
