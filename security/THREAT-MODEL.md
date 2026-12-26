# Threat model for the cryptographic design

Scope: Traceweave node, phone app, phone sync, Edge approvals, releases. It replaces the
cryptographic parts of `docs/security_threat_model.md` and
`docs/transport_threat_model_2026-11-14.md`, which stay as history. Older design documents under
`docs/` carry a note that names the section of `CRYPTO-ARCHITECTURE.md` that replaces them; their
reviews and sign-offs do not carry over.

## What is protected

| Asset | Lifetime | Why it matters |
| --- | --- | --- |
| Memories, tasks, policies (state) | decades | personal; cannot be recalled once read |
| Identity and device authority | the life of the owner | whoever holds it can speak as the owner |
| Audit chain | long | evidence of what was done |
| Recovery code | the life of the identity | overrules every other key |
| Release and approval signatures | years | decide which code runs, which computation starts |

## Attackers

| Attacker | Can | Covered |
| --- | --- | --- |
| Recorder ("harvest now, decrypt later") | store all traffic and stolen backups today and own a large quantum computer later | yes, for traffic between Traceweave devices and for sealed files |
| Active network attacker | intercept, change, replay, impersonate, downgrade | yes |
| Quantum forger | break ECDSA on demand | yes, for keys of this project: ML-DSA is also required |
| Lattice breaker | break ML-DSA or ML-KEM by a new classical attack | signatures: ECDSA is also required, and recovery also needs SLH-DSA; an identity key can move to that suite. Key exchange: X25519 still protects against anyone without a quantum computer |
| Stolen or revoked device | use old keys, backdate, resend | only on nodes that have the new log: there, order comes from the log and revocation is final. A node that has not heard of it still accepts the device and gives it its state |
| Holder of a stolen identity key | enrol devices, fork the log | recovery key settles it; until then the thief can act |
| Local app without root | call exported components, read shared storage | partly; see the Android sections of the audit |
| Thief of a powered-off phone or disk image | read storage | sealed content on nodes and phones, as strong as the platform key store. **No** for a node with `--key-files true`: its keys lie beside the state. **No** for the data of the Edge app, which only Android's file encryption protects |
| Malicious dependency or build host | ship changed code | only detection (lock files, advisories, signed manifest) |

## Not covered

- Both halves of a hybrid scheme broken at the same time, or an unknown attack on AES, SHA-2 or
  the protocol logic. The design limits the damage of one failure; it does not claim more.
- Root or kernel access, a compromised key store, physical side channels, a hostile build host.
- Traffic analysis: addresses, times, sizes, and the fact that two devices talk.
- Services of others: cloud model APIs, app stores, GitHub, the Android APK signature.
- The Edge mathematics: OT base protocols of the MPC runtime and Groth16 over BLS12-381 are not
  post-quantum.
- Availability against an attacker who can drop all traffic.

## Harvest now, decrypt later

| Data | Before | Now |
| --- | --- | --- |
| Node to node | X25519 or P-256 TLS, or plaintext HTTP | X25519MLKEM768 only |
| Phone to phone | Noise with X25519 | X25519MLKEM768 only |
| Backups, archives, handoff files | symmetric already, weak KDF settings | symmetric, Argon2id, longer minimum passphrase |
| Recordings made before this change | readable by a future quantum computer | cannot be repaired; treat content sent before as exposed in the long run |

Confidentiality and authentication are separate claims: recorded traffic is attacked later, a
signature must be forged at the time of use. Status per path: `PQC-MIGRATION-REPORT.md`.

## Trust assumptions

1. AWS-LC, rustls, the RustCrypto Argon2 and SLH-DSA crates are correct. SLH-DSA has no audit; it
   is only ever an additional requirement, so a flaw in it cannot make a forgery easier.
2. The operating system's random source and key store work.
3. The owner compares pairing codes, checks the identity id during recovery and keeps the recovery
   code offline.
