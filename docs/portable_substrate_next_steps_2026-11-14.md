# Portable Substrate: where it stands and what comes next (2026-11-14, updated 2026-12-24)

> **Cryptography replaced (2026-12-27).** What this document says about P-256 keys, `TWPH3` and
> TRPT/1 is history. The current design is in
> [security/CRYPTO-ARCHITECTURE.md](../security/CRYPTO-ARCHITECTURE.md), sections 3 to 5. Reviews,
> tests and sign-offs of the old design do not carry over to the new one.

This page is the short version of the status matrix. It answers three questions: what is
actually proven, what is deliberately absent, and what the next bounded pieces of work are.

## Phase: TCV (validation, not new protocol)

- P0 (`PASS_HOST_SCOPE`) and P2 (`PASS_HOST_SCOPE`) are frozen by
  [TCV-1](tcv-1_security_invariants_2026-11-15.md) and reproducible via
  [TCV-2](tcv-2_reproducibility_2026-11-15.md).
- P1 stays `BLOCKED_EXTERNAL_HOST`; P3 stays `BLOCKED_DATA_SAFETY`; Proof 1 stays
  `BLOCKED_BY_HARDWARE`; production readiness stays `NOT_ESTABLISHED`.
- No new transport features are planned; external validation only when hardware exists.

## What is proven

| Layer | Evidence |
| :--- | :--- |
| PC-0 portable core | canonical state v5, vector-clock memories and tombstones, checkpoints, effect records, policy merge, audit chain; 39 tests including a canonical policy round-trip |
| PC-1 reference node | headless CLI, P-256 device identity, signed and sealed handoffs, loopback HTTP serve/sync, trust pins (device id and key, identity, audit head, policy digest, max age), effect reconciliation, HTTP audit correlated to the state head, previews that name the signer and its trust state; 129 CLI tests |
| PC-2 identity and recovery | personal identity root separate from device keys, enrollment and revocation, encrypted recovery that keeps history and drops grants |
| PC-3 task continuity | checkpoints resume on another node without replaying external effects; a changed model needs its own grant |
| Proof H | Android → macOS continuity passed with a real Pixel archive and a Keystore-signed handoff |
| Demos | continuity, HTTP and recovery scripts pass on loopback; the HTTP script also proves wrong device/identity/audit-head/policy pins are rejected |

One command runs both suites and all three demos:

```
agent_os/scripts/portable_verify_all.sh
```

The last full sweep was portable 39 / node 128 / three demos PASS
(`agent_os/build/verify-sweep33-20261115/receipt.json`, local). Later test runs are in
[the status matrix](portable_substrate_status_2026-11-14.md#reproduce).

## What is deliberately absent

The stable list lives in [the status matrix](portable_substrate_status_2026-11-14.md#known-gaps) as
G1–G10. The ones that matter most for the next step:

- **G1** Android `TWPH3` (Argon2id) works on the Track B branch only; it is not on `main`.
- **G2** Android policy and allowlist export is on the branch only; task conflicts there come from
  test scaffolding, not a product workflow.
- **G3** TRPT/1 runs over TLS 1.3 with device-key pinning, but only one physical host has been used.
- **G6** Proof 1 still needs two physical Android devices; the 0.1.5 gate stays
  `BLOCKED_BY_HARDWARE` until then.

G1 has a design, a working cross-language reference (a Java/BouncyCastle writer produces a TWPH3 the
Rust node verifies and imports, `agent_os/scripts/twph3_java_vector.sh`), and a branch implementation:
the exporter calls `Twph3Sealer` on `trackb/production-export` (commit `0f06486`). An APK build with the provider jar
succeeds on the branch (2.0 MB, throwaway dev key). The on-device round-trip passed with synthetic data
in a variant with its own `applicationId`, so the installed 0.1.5 was not touched
([device record](proof_trackb_twph3_device_2026-11-14.md)).

G7 was resolved on 2026-11-14: `/handoff` GETs record into `http-audit.json` only, so they no longer
advance the canonical chain and pins stay valid across rejected pulls. Each HTTP audit record now
also carries the state audit head observed when it was written.

## Next bounded pieces

1. **TRPT/1 on two physical hosts**: the transport is implemented and passed its adversarial checks
   on one host ([record](proof_trpt_adversarial_2026-11-15.md)). What is left is the
   [two-host runbook](trpt_two_host_runbook_2026-11-15.md); G9 offline-root trust stays a documented
   limitation.
2. **Android conflict export** (G2): the model is decided
   ([conflict model](conflict_model_2026-11-14.md)) and policies are implemented on the branch. A
   product workflow that creates task conflicts does not exist yet.
3. **Proof 1**: the release gate, unchanged. It needs the second physical Android device; the
   Track B work does not substitute for it. Both phones need a build with the 2026-12-24 pairing fix,
   or code pairing fails on the dialing side.
4. Smaller follow-ups: keep-alive `/protocol` so the check can become default (G8), a negative
   `max_age_ms` case in the HTTP demo, and the offline-root signing path for G9. Device key rotation
   is sketched in [the rotation plan](device_key_rotation_plan_2026-11-14.md).

Android TWPH3 is no longer a pending piece: the isolated variant passed a synthetic-data round-trip
([device record](proof_trackb_twph3_device_2026-11-14.md)). The 0.1.5 schema migration is still
unverified and is part of the future release work, not this branch test.

## Physical-host work still blocked

- **P1 two physical hosts**: the runbook is `docs/trpt_two_host_runbook_2026-11-15.md`; it has not
  been executed because only one host is available. The LAN test in
  `docs/proof_trpt_tls_remote_2026-11-14.md` is explicitly one machine.
- **P3 real 0.1.5 database migration**: the synthetic v20 probe passed, but the real database cannot
  be copied out or upgraded without root or a sacrificial install. Not attempted.

## Boundaries that should not move

- History migrates; authority does not. Imported and recovered tasks always need fresh grants.
- External effects are never replayed on resume; unknown outcomes are reconciled first.
- Track A (0.1.5) stays frozen. Track B changes must not alter its database or wire format.
- Traceweave owns identity, device trust, task control and audit; it does not absorb Epiweave's
  long-term cognitive structures.
