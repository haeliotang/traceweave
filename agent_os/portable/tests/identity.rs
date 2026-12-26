// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! The identity log: who may change it, what each change does, and every way around it that the
//! 2026-12 audit found in format 1.

mod support;

use support::{key, owner, request};
use traceweave_crypto::encoding::hex;
use traceweave_crypto::policy::purpose;
use traceweave_crypto::{CryptoError, KeyUsage};
use traceweave_portable::{
    recover_state, Adoption, CheckpointStep, Clock, IdentityBook, IdentityError, KeyStatus,
    RecoveryReason, RotationReason, StepStatus, SubstrateState, TaskCheckpoint, Trust, Version,
};

fn reload(book: &IdentityBook) -> IdentityBook {
    IdentityBook::from_canonical_bytes(&book.canonical_bytes().unwrap()).unwrap()
}

fn json(book: &IdentityBook) -> serde_json::Value {
    serde_json::from_slice(&book.canonical_bytes().unwrap()).unwrap()
}

fn decode(value: &serde_json::Value) -> Result<IdentityBook, IdentityError> {
    // serde_json sorts keys; go through the typed form, which verifies in the same way.
    serde_json::from_value(value.clone()).map_err(|error| IdentityError::Encoding(error.to_string()))
}

#[test]
fn enrolled_devices_are_authorised_until_revoked() {
    let (owner, mut book) = owner();
    book.enroll(&owner.identity, request("phone", 7), 10).unwrap();
    let phone = key(KeyUsage::Device, 7);
    assert_eq!(book.authorize(phone.public()).unwrap().device_id, "phone");
    assert_eq!(book.trust("phone"), Trust::Active);
    book.revoke(&owner.identity, "phone", "lost", 20).unwrap();
    assert_eq!(book.trust("phone"), Trust::Revoked { revoked_at: 20 });
    assert!(matches!(book.authorize(phone.public()), Err(IdentityError::KeyNotAuthorized(KeyStatus::Revoked { .. }))));
    assert_eq!(book.trust("other"), Trust::Unknown);
    assert_eq!(reload(&book), book);
}

#[test]
fn ids_survive_every_key_change() {
    let (owner, mut book) = owner();
    let id = book.id();
    book.enroll(&owner.identity, request("phone", 7), 1).unwrap();
    book.rotate_device(&owner.identity, request("phone", 8), 2).unwrap();
    let next = key(KeyUsage::Identity, 3);
    book.rotate_identity(&owner.identity, &next, RotationReason::AlgorithmMigration, 3).unwrap();
    book.rotate_recovery(&owner.recovery, &key(KeyUsage::Recovery, 4), 4).unwrap();
    assert_eq!((book.id(), book.identity_epoch(), book.recovery_epoch()), (id, 2, 2));
    let phone = book.device("phone").unwrap();
    assert_eq!((phone.key_epoch, phone.enrolled_at), (2, 1));
    assert_eq!(book.key_status(&key(KeyUsage::Device, 7).public().id()), KeyStatus::Retired { device_id: "phone".into() });
    assert!(book.authorize(key(KeyUsage::Device, 7).public()).is_err());
    assert!(book.authorize(key(KeyUsage::Device, 8).public()).is_ok());
    assert_eq!(reload(&book), book);
}

/// Format 1 chose the signing key by the time written in the record, so a replaced or stolen key
/// could keep signing records "from before".
#[test]
fn a_replaced_identity_key_cannot_backdate() {
    let (owner, mut book) = owner();
    book.rotate_identity(&owner.identity, &key(KeyUsage::Identity, 3), RotationReason::Scheduled, 100).unwrap();
    let before = book.clone();
    assert_eq!(book.enroll(&owner.identity, request("ghost", 9), 50), Err(IdentityError::WrongAuthority));
    assert_eq!(book, before, "a refused record must change nothing");
}

/// Format 1 stored conclusions, so anyone could write a book listing their own device.
#[test]
fn a_book_with_an_unsigned_or_altered_record_does_not_decode() {
    let (owner, mut book) = owner();
    book.enroll(&owner.identity, request("phone", 7), 10).unwrap();
    book.revoke(&owner.identity, "phone", "lost", 20).unwrap();
    let good = json(&book);
    assert!(decode(&good).is_ok());

    let mut cases: Vec<(&str, serde_json::Value)> = Vec::new();
    let mut case = |name, change: &dyn Fn(&mut serde_json::Value)| {
        let mut value = good.clone();
        change(&mut value);
        cases.push((name, value));
    };
    // The attacker's own, correctly signed record with the attacker's own key.
    let intruder = key(KeyUsage::Identity, 66);
    case("record by another identity key", &|value| {
        let mut other = IdentityBook::genesis(&intruder, &key(KeyUsage::Recovery, 67), 0).unwrap();
        other.enroll(&intruder, request("evil", 68), 10).unwrap();
        value["records"][0] = json(&other)["records"][0].clone();
    });
    case("revocation removed from the middle", &|value| { value["records"].as_array_mut().unwrap().remove(0); });
    case("records swapped", &|value| value["records"].as_array_mut().unwrap().swap(0, 1));
    case("time changed", &|value| value["records"][1]["at"] = 21.into());
    case("reason changed", &|value| value["records"][1]["statement"]["reason"] = "fine".into());
    case("device renamed", &|value| value["records"][0]["statement"]["device_id"] = "tablet".into());
    case("unknown field", &|value| value["records"][0]["note"] = "x".into());
    case("unknown statement", &|value| value["records"][0]["statement"]["kind"] = "grant_everything".into());
    case("signature of the other record", &|value| value["records"][0]["signature"] = value["records"][1]["signature"].clone());
    case("genesis key replaced", &|value| value["genesis"]["identity_key"] = intruder.public().to_hex().into());
    case("genesis time changed", &|value| value["genesis"]["created_at"] = 1.into());
    case("format 1", &|value| value["version"] = 1.into());
    case("a future format", &|value| value["version"] = 3.into());
    for (name, value) in cases {
        assert!(decode(&value).is_err(), "{name}");
    }
}

#[test]
fn every_record_needs_the_right_authority() {
    let (owner, mut book) = owner();
    let before = book.clone();
    let stranger = key(KeyUsage::Identity, 9);
    assert_eq!(book.enroll(&stranger, request("phone", 7), 1), Err(IdentityError::WrongAuthority));
    // The recovery key does not do everyday work, and the identity key cannot recover.
    assert_eq!(book.enroll(&owner.recovery, request("phone", 7), 1), Err(CryptoError::WrongKeyUsage.into()));
    assert_eq!(
        book.recover_identity(&owner.identity, &stranger, RecoveryReason::KeyLost, 1),
        Err(CryptoError::WrongKeyUsage.into())
    );
    assert_eq!(
        book.recover_identity(&key(KeyUsage::Recovery, 9), &stranger, RecoveryReason::KeyLost, 1),
        Err(IdentityError::WrongAuthority)
    );
    assert_eq!(book, before);
}

#[test]
fn a_key_request_must_prove_possession_for_that_device() {
    let (owner, mut book) = owner();
    let mut stolen = request("phone", 7);
    stolen.device_id = "tablet".into();
    assert_eq!(book.enroll(&owner.identity, stolen, 1), Err(IdentityError::BadSignature));
    let mut swapped = request("phone", 7);
    swapped.key = key(KeyUsage::Device, 8).public().to_hex();
    assert_eq!(book.enroll(&owner.identity, swapped, 1), Err(IdentityError::BadSignature));
    for id in ["", "a b", "x/../y", &"x".repeat(65)] {
        let error = traceweave_portable::DeviceKeyRequest::new(id, &key(KeyUsage::Device, 7)).unwrap_err();
        assert_eq!(error, IdentityError::Invalid("device id".into()));
    }
}

#[test]
fn keys_are_never_used_twice() {
    let (owner, mut book) = owner();
    book.enroll(&owner.identity, request("phone", 7), 1).unwrap();
    assert_eq!(book.enroll(&owner.identity, request("tablet", 7), 2), Err(IdentityError::KeyReuse));
    assert_eq!(book.enroll(&owner.identity, request("phone", 8), 2), Err(IdentityError::DuplicateDevice("phone".into())));
    book.rotate_device(&owner.identity, request("phone", 8), 3).unwrap();
    assert_eq!(book.rotate_device(&owner.identity, request("phone", 7), 4), Err(IdentityError::KeyReuse), "no way back to a retired key");
    book.revoke(&owner.identity, "phone", "lost", 5).unwrap();
    assert_eq!(book.rotate_device(&owner.identity, request("phone", 9), 6), Err(IdentityError::AlreadyRevoked("phone".into())));
    assert_eq!(book.revoke(&owner.identity, "phone", "again", 6), Err(IdentityError::AlreadyRevoked("phone".into())));
    // Half of a used key under another usage is still a used key.
    let secret = traceweave_crypto::SigningKey::generate_secret(KeyUsage::Device).unwrap();
    let device = traceweave_crypto::SigningKey::from_secret(KeyUsage::Device, &secret).unwrap();
    let same_bytes = traceweave_crypto::SigningKey::from_secret(KeyUsage::Identity, &secret).unwrap();
    book.enroll(&owner.identity, traceweave_portable::DeviceKeyRequest::new("laptop", &device).unwrap(), 7).unwrap();
    assert_eq!(book.rotate_identity(&owner.identity, &same_bytes, RotationReason::Scheduled, 8), Err(IdentityError::KeyReuse));
}

#[test]
fn recovery_needs_no_old_key_and_revokes_everything_it_vouched_for() {
    let (owner, mut book) = owner();
    let id = book.id();
    book.enroll(&owner.identity, request("phone", 7), 1).unwrap();
    let new = key(KeyUsage::Identity, 3);
    book.recover_identity(&owner.recovery, &new, RecoveryReason::AlgorithmFailure, 2).unwrap();
    assert_eq!(book.id(), id);
    assert_eq!(book.trust("phone"), Trust::Revoked { revoked_at: 2 });
    assert_eq!(book.enroll(&owner.identity, request("ghost", 9), 3), Err(IdentityError::WrongAuthority));
    book.enroll(&new, request("phone-2", 8), 3).unwrap();
    assert_eq!(reload(&book), book);
}

#[test]
fn an_old_copy_cannot_undo_a_revocation() {
    let (owner, mut book) = owner();
    book.enroll(&owner.identity, request("phone", 7), 1).unwrap();
    let old = book.clone();
    book.revoke(&owner.identity, "phone", "lost", 2).unwrap();
    let mut peer = old.clone();
    assert_eq!(peer.adopt(&book), Ok(Adoption::Extended { records: 1 }));
    assert_eq!(peer.adopt(&old), Ok(Adoption::Unchanged));
    assert_eq!(peer.trust("phone"), Trust::Revoked { revoked_at: 2 });
    let (_, unrelated) = support::owner(); // same keys, new nonce: another identity
    assert_eq!(peer.adopt(&unrelated), Err(IdentityError::OtherIdentity));
}

#[test]
fn the_recovery_key_settles_a_stolen_identity_key_and_nothing_else_does() {
    let (owner, mut book) = owner();
    book.enroll(&owner.identity, request("phone", 7), 1).unwrap();
    let honest = book.clone();

    // The thief enrols a device and hands out that log; the owner enrols one too.
    let mut thief = honest.clone();
    thief.enroll(&owner.identity, request("evil", 66), 2).unwrap();
    let mut mine = honest.clone();
    mine.enroll(&owner.identity, request("tablet", 8), 2).unwrap();
    assert_eq!(mine.clone().adopt(&thief), Err(IdentityError::Fork));

    // The owner recovers from the point before the theft. Every peer follows.
    let mut recovered = thief.rewound_to(1).unwrap();
    assert_eq!(recovered, honest);
    recovered.recover_identity(&owner.recovery, &key(KeyUsage::Identity, 3), RecoveryReason::KeyCompromised, 3).unwrap();
    for mut peer in [thief.clone(), mine.clone()] {
        assert_eq!(peer.adopt(&recovered), Ok(Adoption::Recovered { discarded: 1 }));
        assert_eq!(peer.trust("evil"), Trust::Unknown);
        assert_eq!(peer.adopt(&thief), Ok(Adoption::Unchanged), "the thief's log does not come back");
    }
    // A longer log is no argument.
    for index in 0..5 {
        thief.enroll(&owner.identity, request(&format!("evil-{index}"), 70 + index), 4).unwrap();
    }
    assert_eq!(recovered.clone().adopt(&thief), Ok(Adoption::Unchanged));
    // Two different recoveries mean the recovery key itself leaked: stop and ask.
    let mut second = honest.clone();
    second.recover_identity(&owner.recovery, &key(KeyUsage::Identity, 4), RecoveryReason::KeyCompromised, 3).unwrap();
    assert_eq!(recovered.adopt(&second), Err(IdentityError::Fork));
}

/// The code leaked and was replaced. Its finder still has the public log from before.
#[test]
fn a_replaced_recovery_key_overrules_nobody_who_knows() {
    let (owner, mut before) = owner();
    before.enroll(&owner.identity, request("phone", 7), 1).unwrap();
    let mut book = before.clone();
    book.rotate_recovery(&owner.recovery, &key(KeyUsage::Recovery, 4), 2).unwrap();

    let mut finder = before.clone();
    let stolen = key(KeyUsage::Identity, 66);
    finder.recover_identity(&owner.recovery, &stolen, RecoveryReason::KeyLost, 3).unwrap();
    finder.enroll(&stolen, request("evil", 67), 4).unwrap();
    let mut rotated_too = before.clone();
    rotated_too.rotate_recovery(&owner.recovery, &key(KeyUsage::Recovery, 68), 3).unwrap();
    rotated_too.recover_identity(&key(KeyUsage::Recovery, 68), &stolen, RecoveryReason::KeyLost, 4).unwrap();
    for forged in [&finder, &rotated_too] {
        let mut peer = book.clone();
        assert_eq!(peer.adopt(forged), Err(IdentityError::Fork));
        assert_eq!(peer, book, "a refusal changes nothing");
        // A node that the finder reached first says so instead of ignoring the true log.
        assert_eq!(forged.clone().adopt(&book), Err(IdentityError::Fork));
    }

    // Going back behind the change would make the old code valid again.
    assert_eq!(book.rewound_to(1), Err(IdentityError::RecoveryKeyReplaced));
    assert_eq!(book.rewound_to(2), Ok(book.clone()));

    // The new code still settles a theft of the identity key, on this side of the change.
    let mut thief = book.clone();
    thief.enroll(&owner.identity, request("evil", 66), 5).unwrap();
    let mut recovered = book.clone();
    recovered.recover_identity(&key(KeyUsage::Recovery, 4), &key(KeyUsage::Identity, 3), RecoveryReason::KeyCompromised, 6).unwrap();
    assert_eq!(thief.adopt(&recovered), Ok(Adoption::Recovered { discarded: 1 }));
}

/// The usual advice after a theft: recover, then replace the code as well.
#[test]
fn a_recovery_followed_by_a_new_code_is_still_believed() {
    let (owner, mut book) = owner();
    book.enroll(&owner.identity, request("phone", 7), 1).unwrap();
    let mut thief = book.clone();
    thief.enroll(&owner.identity, request("evil", 66), 2).unwrap();
    book.recover_identity(&owner.recovery, &key(KeyUsage::Identity, 3), RecoveryReason::KeyCompromised, 3).unwrap();
    book.rotate_recovery(&owner.recovery, &key(KeyUsage::Recovery, 4), 4).unwrap();
    assert_eq!(book.clone().adopt(&thief), Ok(Adoption::Unchanged));
    assert_eq!(thief.adopt(&book), Ok(Adoption::Recovered { discarded: 1 }));
}

#[test]
fn swapping_an_ecdsa_signature_for_its_twin_does_not_fork_the_log() {
    let (owner, mut book) = owner();
    book.enroll(&owner.identity, request("phone", 7), 1).unwrap();
    let mut value = json(&book);
    let signature = value["records"][0]["signature"].as_str().unwrap().to_string();
    let twin = support_twin(&signature);
    assert_ne!(twin, signature);
    value["records"][0]["signature"] = twin.into();
    let other = decode(&value).expect("the twin is also a valid ECDSA signature");
    assert_eq!(other.head(), book.head());
    assert_eq!(book.adopt(&other), Ok(Adoption::Unchanged));
}

/// Replace `s` by `n - s` in the trailing DER signature.
fn support_twin(signature: &str) -> String {
    const ORDER: [u8; 32] = [
        0xff, 0xff, 0xff, 0xff, 0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
        0xbc, 0xe6, 0xfa, 0xad, 0xa7, 0x17, 0x9e, 0x84, 0xf3, 0xb9, 0xca, 0xc2, 0xfc, 0x63, 0x25, 0x51,
    ];
    let bytes = traceweave_crypto::encoding::unhex(signature).unwrap();
    let (head, der) = bytes.split_at(2 + 3309);
    let r = &der[2..4 + der[3] as usize];
    let s = &der[4 + der[3] as usize + 2..];
    let mut padded = [0u8; 32];
    let s = if s.len() == 33 { &s[1..] } else { s };
    padded[32 - s.len()..].copy_from_slice(s);
    let mut twin = [0u8; 32];
    let mut borrow = 0i16;
    for index in (0..32).rev() {
        let mut digit = i16::from(ORDER[index]) - i16::from(padded[index]) - borrow;
        borrow = i16::from(digit < 0);
        if digit < 0 { digit += 256 }
        twin[index] = digit as u8;
    }
    let mut integer: Vec<u8> = twin.iter().copied().skip_while(|byte| *byte == 0).collect();
    if integer[0] >= 0x80 { integer.insert(0, 0) }
    let body = [r, &[2, integer.len() as u8], &integer].concat();
    hex(&[head, &[0x30, body.len() as u8], &body].concat())
}

#[test]
fn statements_are_separated_by_purpose() {
    // The same key and the same bytes: only the purpose differs.
    let identity = key(KeyUsage::Identity, 7);
    let signature = identity.sign(purpose::IDENTITY_POSSESSION, b"record body").unwrap();
    assert!(identity.public().verify(purpose::IDENTITY_POSSESSION, b"record body", &signature).is_ok());
    assert!(identity.public().verify(purpose::IDENTITY_RECORD, b"record body", &signature).is_err());
}

#[test]
fn non_canonical_bytes_are_refused() {
    let (_, book) = owner();
    let bytes = book.canonical_bytes().unwrap();
    let mut spaced = bytes.clone();
    spaced.insert(1, b' ');
    assert_eq!(IdentityBook::from_canonical_bytes(&spaced), Err(IdentityError::NonCanonical));
    for len in (0..bytes.len()).step_by(4_999) {
        assert!(IdentityBook::from_canonical_bytes(&bytes[..len]).is_err());
    }
}

/// Pins the log format through the identity id and head, which hash the encoded statements.
#[test]
fn golden_log_bytes_are_stable() {
    let read = |name: &str| std::fs::read(format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let book = IdentityBook::from_canonical_bytes(&read("identity-v2.json")).expect("format changed: bump IDENTITY_FORMAT_VERSION");
    let expected: serde_json::Value = serde_json::from_slice(&read("identity-v2.expected.json")).unwrap();
    assert_eq!(book.id().to_hex(), expected["id"]);
    assert_eq!(hex(book.head()), expected["head"]);
    assert_eq!((book.len(), book.identity_epoch(), book.recovery_epoch()), (5, 2, 2));
}

/// `cargo test -- --ignored write_golden` after a deliberate format change.
#[test]
#[ignore = "writes the fixture"]
fn write_golden() {
    let (owner, mut book) = owner();
    book.enroll(&owner.identity, request("phone", 7), 1).unwrap();
    book.rotate_device(&owner.identity, request("phone", 8), 2).unwrap();
    book.revoke(&owner.identity, "phone", "lost", 3).unwrap();
    book.rotate_recovery(&owner.recovery, &key(KeyUsage::Recovery, 4), 4).unwrap();
    book.recover_identity(&key(KeyUsage::Recovery, 4), &key(KeyUsage::Identity, 3), RecoveryReason::KeyLost, 5).unwrap();
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
    std::fs::create_dir_all(folder).unwrap();
    std::fs::write(format!("{folder}/identity-v2.json"), book.canonical_bytes().unwrap()).unwrap();
    let expected = serde_json::json!({ "id": book.id().to_hex(), "head": hex(book.head()) });
    std::fs::write(format!("{folder}/identity-v2.expected.json"), serde_json::to_vec_pretty(&expected).unwrap()).unwrap();
}

/// The same for a log whose identity key moved from suite 0x0101 to 0x0102.
#[test]
fn golden_log_with_two_suites_is_stable() {
    let read = |name: &str| std::fs::read(format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let book = IdentityBook::from_canonical_bytes(&read("identity-v2-two-suites.json")).expect("suites 0x0101 and 0x0102 are readable");
    let expected: serde_json::Value = serde_json::from_slice(&read("identity-v2-two-suites.expected.json")).unwrap();
    assert_eq!((book.id().to_hex(), hex(book.head())), (expected["id"].as_str().unwrap().into(), expected["head"].as_str().unwrap().into()));
    assert_eq!((book.len(), book.identity_epoch(), book.identity_key().suite_id()), (3, 2, 0x0102));
    assert_eq!((book.trust("phone"), book.trust("laptop")), (Trust::Active, Trust::Active));
}

#[test]
#[ignore = "writes the fixture"]
fn write_golden_with_two_suites() {
    let (owner, mut book) = owner();
    let suite = KeyUsage::Identity.next_suite(0x0101).unwrap();
    let secret = traceweave_crypto::SigningKey::generate_secret_in(KeyUsage::Identity, suite).unwrap();
    let next = traceweave_crypto::SigningKey::from_secret(KeyUsage::Identity, &secret).unwrap();
    book.enroll(&owner.identity, request("phone", 7), 1).unwrap();
    book.rotate_identity(&owner.identity, &next, RotationReason::AlgorithmMigration, 2).unwrap();
    book.enroll(&next, request("laptop", 8), 3).unwrap();
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
    std::fs::write(format!("{folder}/identity-v2-two-suites.json"), book.canonical_bytes().unwrap()).unwrap();
    let expected = serde_json::json!({ "id": book.id().to_hex(), "head": hex(book.head()) });
    std::fs::write(format!("{folder}/identity-v2-two-suites.expected.json"), serde_json::to_vec_pretty(&expected).unwrap()).unwrap();
}

#[test]
fn recovery_keeps_history_but_clears_authority() {
    let mut state = SubstrateState::new();
    let clock = Clock([("phone".to_string(), 1)].into());
    state.merge_memory("mem-1", &[Version { clock, value: Some("holiday plan".to_string()) }]).unwrap();
    let mut checkpoint = TaskCheckpoint::new("task-1", "book the train", vec![CheckpointStep {
        index: 0,
        capability: "calendar".into(),
        scope: "write".into(),
        status: StepStatus::Pending,
        evidence: Vec::new(),
        payload: None,
    }]);
    checkpoint.begin_effect("op-1", "calendar", "write", 10).unwrap();
    state.put_task(checkpoint).unwrap();
    state.add_grant(traceweave_portable::Grant {
        agent_id: "agent-a".into(),
        task_id: "task-1".into(),
        capability: "calendar".into(),
        scope: "write".into(),
        expires_at: 1_000,
        revoked: false,
    });
    let restored = recover_state(&state);
    assert_eq!(restored.memories, state.memories);
    assert_eq!(restored.tasks["task-1"].goal, "book the train");
    assert!(restored.tasks["task-1"].needs_authorization);
    assert!(restored.grants.is_empty(), "recovery must not restore grants");
    assert_eq!(restored.audit, state.audit);
    // A side effect started before recovery still needs reconciliation, not a blind retry.
    assert_eq!(
        restored.tasks["task-1"].clone().begin_effect("op-1", "calendar", "write", 30),
        Err(traceweave_portable::CheckpointError::NeedsReconciliation("op-1".into()))
    );
}

/// A log with keys of two suites: what the old key signed stays valid, the id and the devices stay,
/// and nobody can lead the identity back to the weaker suite.
#[test]
fn an_identity_moves_to_a_stronger_suite_and_keeps_its_history() {
    let strong = || {
        let suite = KeyUsage::Identity.next_suite(KeyUsage::Identity.suite().id).unwrap();
        let secret = traceweave_crypto::SigningKey::generate_secret_in(KeyUsage::Identity, suite).unwrap();
        traceweave_crypto::SigningKey::from_secret(KeyUsage::Identity, &secret).unwrap()
    };
    let (owner, mut book) = owner();
    let id = book.id();
    book.enroll(&owner.identity, request("phone", 7), 1).unwrap();
    let before = book.clone();

    // Planned: the old key signs its successor, devices stay enrolled.
    let next = strong();
    book.rotate_identity(&owner.identity, &next, RotationReason::AlgorithmMigration, 2).unwrap();
    book.enroll(&next, request("laptop", 8), 3).unwrap();
    assert_eq!((book.id(), book.identity_key().suite_id()), (id, 0x0102));
    assert_eq!((book.trust("phone"), book.trust("laptop")), (Trust::Active, Trust::Active));
    assert_eq!(reload(&book), book);
    let mut peer = before.clone();
    assert_eq!(peer.adopt(&book), Ok(Adoption::Extended { records: 2 }));
    assert_eq!(peer, book);

    // Neither the identity key nor the recovery key leads back.
    let kept = book.clone();
    let weak = key(KeyUsage::Identity, 3);
    assert_eq!(book.rotate_identity(&next, &weak, RotationReason::Scheduled, 4), Err(IdentityError::WeakerSuite));
    assert_eq!(book.recover_identity(&owner.recovery, &weak, RecoveryReason::KeyLost, 4), Err(IdentityError::WeakerSuite));
    assert_eq!(book, kept);
    book.rotate_identity(&next, &strong(), RotationReason::Scheduled, 4).unwrap();

    // After a break: only the recovery key signs. A peer that knows the old log follows.
    let mut broken = before.clone();
    broken.recover_identity(&owner.recovery, &strong(), RecoveryReason::AlgorithmFailure, 5).unwrap();
    assert_eq!((broken.id(), broken.identity_key().suite_id()), (id, 0x0102));
    assert!(matches!(broken.trust("phone"), Trust::Revoked { .. }));
    assert_eq!(broken.enroll(&owner.identity, request("ghost", 9), 6), Err(IdentityError::WrongAuthority));
    let mut peer = before;
    peer.adopt(&reload(&broken)).unwrap();
    assert_eq!(peer, broken);
}

/// A recovery from a backup that is older than the move branches off before it. Whoever has seen the
/// stronger suite does not go back, not even for the recovery key; after the move it follows.
#[test]
fn a_recovery_from_before_the_move_does_not_lead_back() {
    let strong = |seed: u8| {
        let secret: Vec<u8> = (0..136).map(|at| if at < 64 { seed } else { seed + 100 }).collect();
        traceweave_crypto::SigningKey::from_secret(KeyUsage::Identity, &secret).unwrap()
    };
    let (owner, mut book) = owner();
    let backup = book.clone();
    book.rotate_identity(&owner.identity, &strong(1), RotationReason::AlgorithmMigration, 2).unwrap();
    let mut recovered = backup.clone();
    let weak = key(KeyUsage::Identity, 3);
    recovered.recover_identity(&owner.recovery, &weak, RecoveryReason::KeyLost, 3).unwrap();
    let mut peer = book.clone();
    assert_eq!(peer.adopt(&recovered), Err(IdentityError::WeakerSuite));
    assert_eq!(peer, book, "nothing changed");
    recovered.rotate_identity(&weak, &strong(2), RotationReason::AlgorithmMigration, 4).unwrap();
    assert_eq!(peer.adopt(&recovered), Ok(Adoption::Recovered { discarded: 1 }));
    assert_eq!(peer, recovered);
}

/// The hash-based part counts like the two others: it may appear once in a log.
#[test]
fn a_shared_hash_based_part_is_a_reused_key() {
    let with = |seed: u8, hash_based: u8| {
        let secret = [[seed; 64].as_slice(), [hash_based; 72].as_slice()].concat();
        traceweave_crypto::SigningKey::from_secret(KeyUsage::Identity, &secret).unwrap()
    };
    let (owner, mut book) = owner();
    let first = with(1, 101);
    book.rotate_identity(&owner.identity, &first, RotationReason::AlgorithmMigration, 1).unwrap();
    let shared = with(2, 101);
    assert_eq!(book.rotate_identity(&first, &shared, RotationReason::Scheduled, 2), Err(IdentityError::KeyReuse));
    assert_eq!(book.recover_identity(&owner.recovery, &shared, RecoveryReason::KeyLost, 2), Err(IdentityError::KeyReuse));
    book.rotate_identity(&first, &with(2, 102), RotationReason::Scheduled, 2).unwrap();
}
