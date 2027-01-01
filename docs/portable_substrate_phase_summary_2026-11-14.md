# Portable Substrate: phase summary (2026-11-14)

> **Cryptography replaced (2026-12-27).** What this document says about `TWPH3`, TRPT/1 and signed
> handoffs is history. The current design is in
> [security/CRYPTO-ARCHITECTURE.md](../security/CRYPTO-ARCHITECTURE.md), sections 3 to 5. Reviews,
> tests and sign-offs of the old design do not carry over to the new one.

> Phase record as of 2026-11-15. Later changes are in the
> [status matrix](portable_substrate_status_2026-11-14.md).

A one-page map of what the Portable Substrate line has produced, what is proven, and what is still
open. Details live in the linked documents; this page is for orientation.

## The claim

Traceweave's personal computing state belongs to the person, not to a phone, an OS, or a model:
identity, memories, tasks, policies, grants, and an append-only audit chain travel; device keys and
model choices are replaceable; history migrates but authority does not.

## What runs today

| Layer | State | Evidence |
| --- | --- | --- |
| Portable core (`agent_os/portable`) | vector-clock memories, tombstones, task checkpoints, true-wins policies, audit chain, canonical envelope, migrations v1–v4 | 39 tests; `STATE_FORMAT_VERSION = 5` |
| Reference node (`agent_os/node`) | identity root + device keys, sessions, trust/revoke, grants, signed and sealed handoffs, recovery, policies, HTTP loopback transport, pins (including signed pin files), timestamps, audit segments, previews | 128 tests; three demos |
| Heterogeneous proof (Proof H) | Android → macOS archive, Keystore/device-key signatures, v1–v12 | `docs/proof_h_heterogeneous_2026-11-13.md` |
| Android Track B (branch) | TWPH3 writer (Argon2id), policy table + minimal editor, isolated `applicationId` variant, real-device round-trip with synthetic data | `trackb/production-export` commits `0f06486`, `f0cebce`, `abc2467`, `f8b6b2b`; [device record](proof_trackb_twph3_device_2026-11-14.md) |

## What is proven

- memory versions, deletions, tasks, checkpoints, policies and audit survive export → import;
- device-key signatures verify across two operating systems, including a real Pixel Keystore key;
- revocation refuses post-revocation records while pre-revocation history stays readable;
- imports cannot replay effects (operation ids, unresolved-effect guards) or regress steps;
- policies merge with true-wins and `policy_unset.*` tombstones;
- the HTTP surface pins device, identity, head, policies and age, and rejects stale/future handoffs;
- previews are read-only and can name the signer, its trust state, and policy deltas;
- a Java/BouncyCastle writer produces a TWPH3 the Rust node verifies (cross-language conformance).

## What is designed but not built

- **Transport hardening (G3)**: threat model, TRPT/1 draft, and an implementation with TLS 1.3
  device-key certificates, channel binding, signed envelopes and persisted nonces
  (`trpt-pull` + `POST /trpt/handoff`). A LAN-address run passed; it is still one physical host and
  not a production transport.
- **Device key rotation**: contract and invariants; no command.
- **Android conflict export (G2)**: the model is decided and a synthetic task conflict passed a
  device round-trip on the branch; no product workflow creates conflicts
  ([conflict model](conflict_model_2026-11-14.md)).
- **Pin-file signatures (G9)**: identity-key signing and verification exist (`pin-sign`,
  `--expected-pin-signer`); offline-root signing and first-use trust do not.

## What is blocked or refused

- **Proof 1** (Android ↔ Android) remains `BLOCKED_BY_HARDWARE`; the 0.1.5 release gate is unchanged.
- **Android TWPH3 in the released app** is gated on the signing identity. The separate
  `applicationId` variant passed on a device with synthetic data; no real app data was touched.
- **G5** (real Secure Enclave key) is blocked by the entitlement.

## Honest limits

- TRPT/1 now runs over TLS 1.3, but only one physical host has been used; there is no two-host WAN
  evidence and no production hardening.
- Demos are loopback and single-machine.
- Android branch work is device-tested through the isolated variant with synthetic data, including a
  synthetic schema-20 → 21 probe ([record](proof_trackb_schema_migration_2026-11-14.md)); a real
  0.1.5 database migration and the release signing path are not tested.
- Test counts are manual and can drift; the sweep receipts are the anchor.
- The frozen 0.1.5 release is untouched by Track B.

## Quality checks (2026-11-14)

- `reuse lint`: 2104 / 2104 files with copyright and license information, 0 read errors.
- `cargo test --locked`: portable 39, node 128.
- `cargo fmt --check` reports pre-existing drift in both crates. It is not enforced here; a
  repository-wide reformat is deliberately deferred to avoid a large diff next to the frozen 0.1.5
  release and the Track B branch.
- No generated receipt is authoritative on its own; the sweep receipts under
  `agent_os/build/verify-sweep*/` are the anchors.

## Phase close (2026-11-14)

- Latest full sweep: `agent_os/build/verify-sweep33-20261115/receipt.json` — portable 39, node 128,
  three demos, Java TWPH3 vector, REUSE 2104/2104.
- Track B branch: `trackb/production-export` at `f8b6b2b` (TWPH3 writer `0f06486`, policy export
  `f0cebce`, policy editor `abc2467`, isolated variant `f8b6b2b`); pushed 2026-11-14 as a research
  branch (draft PR #1), not merged.
- Frozen Track A: untouched; 0.1.5 acceptance remains `BLOCKED_BY_HARDWARE`.
- Snapshot: `main` at `c10d85f` (before this note); Track B branch `trackb/production-export` at
  `f8b6b2b`. The research branch was pushed on 2026-11-14 (draft PR #1); no tag, no release and no
  merge into the frozen line.
- Decisions taken 2026-11-14: isolated `applicationId` device path (done, see the device record);
  next priority TWPH3 device round-trip (done) → TRPT/1 → G2. Track B push allowed conditionally,
  no release/tag.

## TCV freeze (2026-11-15)

| Item | Status |
| --- | --- |
| P0 TRPT adversarial | `PASS_HOST_SCOPE` |
| P2 native conflict generation | `PASS_HOST_SCOPE` |
| P1 two physical hosts | `BLOCKED_EXTERNAL_HOST` |
| P3 real Android migration | `BLOCKED_DATA_SAFETY` |
| Proof 1 | `BLOCKED_BY_HARDWARE` |
| Production readiness | `NOT_ESTABLISHED` |

Security invariants: [TCV-1](tcv-1_security_invariants_2026-11-15.md). Reproduction record:
[TCV-2](tcv-2_reproducibility_2026-11-15.md). No new protocol work is planned in this phase.

## Where to look

- architecture: `docs/portable_substrate_architecture_2026-11-14.md`
- status and gaps: `docs/portable_substrate_status_2026-11-14.md`
- next steps: `docs/portable_substrate_next_steps_2026-11-14.md`
- transport: `docs/transport_threat_model_2026-11-14.md`, `docs/transport_protocol_draft_2026-11-14.md`
- Android plans: `docs/android_twph3_plan_2026-11-14.md`,
  `docs/android_conflict_policy_export_plan_2026-11-14.md`
- rotation: `docs/device_key_rotation_plan_2026-11-14.md`
