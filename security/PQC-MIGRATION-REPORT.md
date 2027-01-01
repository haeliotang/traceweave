<!--
SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
SPDX-License-Identifier: Apache-2.0
-->

# Post-quantum migration report

Base: `1ca102d`. Branch: `security/pqc-migration`. Standards and libraries were checked at their
sources on 2026-12-26. What was run, and where, is in `VERIFICATION-REPORT.md`.

## Before and after

| Topic | Before | Now |
| --- | --- | --- |
| Where algorithms are chosen | in each program | in Rust in `agent_os/crypto` only, with a policy file, code and a test that must agree; the other places are listed in the inventory |
| Identity | an ECDSA P-256 key was the identity | the id is the hash of the first record of a signed log; every key can be replaced, the id stays; the identity key can move to a stronger suite |
| Losing the identity key | end of the identity | recovery key, printed once as a code |
| Node to node | TLS with classical groups, or plaintext HTTP with a token | TLS 1.3 with X25519MLKEM768 only, both devices authenticated |
| Phone to phone | libp2p, Noise with X25519, Ed25519 peer id | the same channel as the nodes, with pairing by commitment and a 12-digit code |
| State and keys of a node | plaintext files by default | sealed; key in the platform key store, or in files if the user chooses so |
| Archives and backups | PBKDF2 or a weak Argon2 setting | one envelope format for nodes and phones, another for Edge backups; both Argon2id with 64 MiB |
| Phone audit trail | unkeyed chain, anchor beside it | keyed anchor with a counter; origin covered |
| Edge approvals | ECDSA; the computation could be repeated | hybrid signatures; one approval, one attempt |
| Releases | checksums on the same page | a signed manifest; the release key does not exist yet |

## Algorithms

| Removed | Replaced by |
| --- | --- |
| ECDSA P-256 alone (identity, devices, handoffs, audit segments, policies, approvals) | ML-DSA-65 with ECDSA P-256, composite: RFC 10073, FIPS 204, FIPS 186-5 |
| Ed25519 (libp2p peer id) | gone; the composite device key identifies a phone |
| X25519 or P-256 alone, Noise | X25519MLKEM768 in TLS 1.3: RFC 9846, RFC 10024, FIPS 203 |
| PBKDF2, Argon2id with 19 MiB (read once by `migrate` or after a confirmation) | Argon2id 64 MiB, 3 passes, 4 lanes: RFC 9106; HKDF-SHA384: RFC 5869 |
| ChaCha20-Poly1305 (Noise) | AES-256-GCM: SP 800-38D |

New: SLH-DSA-SHA2-192s (FIPS 205) as an additional signature of the recovery key, and of an identity key
after a migration or a recovery (suite 0x0102).

Kept: AES-256-GCM, SHA-256 for chains and content names, SHA-384 for labels and ids, HMAC-SHA-256
in the Android Keystore. A quantum computer weakens these only by Grover's algorithm, and their
sizes leave enough margin. Kept because others decide: the APK signature, web TLS, and the Edge
mathematics.

Not chosen: FN-DSA and HQC, which had no final standard; composite certificates in TLS, still a
draft.

## Protection of each path

"Hybrid" means: both the post-quantum and the classical algorithm would have to fail.

| Path | Confidentiality against a later quantum computer | Authentication against a quantum computer at the time of use |
| --- | --- | --- |
| Node to node (TRPT 2) | hybrid | hybrid: TLS certificate with ML-DSA-65, then composite proofs over the channel |
| Phone to phone (sync 2) | hybrid | hybrid, the same |
| Pairing | hybrid | the user compares a code; one guess in a million for each side |
| Handoff file, backup, archive | symmetric; as strong as the passphrase | handoffs hybrid. Backups: recovery code. Phone archives: the passphrase only |
| Node state, phone storage | symmetric; as strong as the platform key store. No protection by it on a node with `--key-files true` | not applicable |
| Identity log, revocation, rotation | public within the identity | hybrid; recovery also SLH-DSA |
| Policy files and pins if signed (optional), audit segments | not applicable | hybrid |
| Edge approvals | not applicable | hybrid |
| Edge participant channel | hybrid group in TLS 1.3; the channel code was tested alone, the whole participant program was **not built** with it | ML-DSA certificates, exactly pinned; same limit |
| Edge private computation (MPC) | **classical** between the participants (base OT on curves) | see the channel |
| Edge proofs (Groth16) | not applicable | **classical**: a quantum computer could forge a proof |
| Release manifest | not applicable | hybrid by design; **not in effect until the release key exists** |
| Android app signature | not applicable | **classical**, decided by the platform |
| Cloud model API, GitHub, app stores | **not controlled here**; assume it can be recorded | **classical** certificates |
| `weave-record/1` import, refused by default | not applicable | **classical, and forgeable without any quantum computer** (format retired on 2027-01-01); such records grant nothing |
| `weave-record/2` import | not applicable | hybrid (ML-DSA-65 with Ed25519) or SLH-DSA, checked by its own verifier; time stamps in it are mostly **classical**. Added after this report; such records grant nothing |

Everything that was sent before this change stays exposed to a recorder.

## Cryptographic dependencies

| Library | Version | Used for |
| --- | --- | --- |
| aws-lc-rs / aws-lc-sys | 1.20.0 / 0.48.0 | ML-DSA, ECDSA, ML-KEM, AES, HKDF, SHA-2, random bytes |
| rustls | 0.23.49 | TLS 1.3 |
| rcgen, x509-parser | 0.14.12, 0.18.1 | device certificates |
| argon2 | 0.6.0 | passphrases |
| slh-dsa | 0.2.0 | recovery signatures and the second identity suite; not audited, only an additional requirement |
| zeroize | 1.9.0 to 1.9.2, see the inventory | clearing secrets |
| ml-dsa | 0.1.3 | tests only: a second implementation to compare with |
| OpenSSL | 3.5.8 for Android and CI, 3.6.2 on the development computer | TLS of the Edge participant channel |

`CRYPTO-INVENTORY.json` lists every use and every package with its versions.

## Data that has to be moved

There is no automatic fallback. Old node directories, handoffs and archives are read by `migrate`
or after a confirmation, content only, without any authority. Old files are not changed. Phones and
nodes have to pair or enrol again. The phone database is upgraded in one transaction. The backup of
the production signing store is still in the old container; only its owner can move it.

## Cost

Measured on an Apple M1 Pro, macOS, release build, 2026-12-27, with other programs running (load
about 10). Medians of 6 to 500 runs. No phone was measured.

| Operation | Time |
| --- | --- |
| Composite signature: make a key, sign, verify | 95 µs, 157 µs, 74 µs |
| Recovery signature, or identity signature of suite 0x0102: make a key, sign, verify | 19 ms, 190 ms, 0.32 ms |
| TLS handshake, both sides: hybrid, X25519 for comparison | 584 µs, 336 µs |
| Envelope with 1 MiB: seal, open | 0.20 ms, 0.52 ms |
| Argon2id for a passphrase | 98 ms |

| Size | Bytes |
| --- | --- |
| Composite public key, signature | 2020, about 3,380 |
| Recovery public key, signature | 2068, about 19,610 |
| TLS handshake, each direction: hybrid with device certificates, X25519 for comparison | about 15,600, 750 |

The comparison handshake uses small classical certificates, so its size difference comes from the
signatures and certificates as well as the key exchange. To repeat it, in `agent_os/crypto`:
`rustup run 1.94.0 cargo run --release --locked --features tls --example bench`.

## Not implemented

- Pure post-quantum suites without a classical half.
- A second suite for device, release and approval keys. The identity key has one.
- Switching off an old suite while an identity log contains a key of it.
- Hardware protection of ML-DSA keys: no platform key store offers it to this project.
- Paging of phone sync, and a reason for the dialing phone when the listener refuses.
- A post-quantum replacement for the MPC base OT and for Groth16.
- Reproducible Android builds.
