# Portable Substrate: where it stands and what comes next (2026-11-14)

This page is the short version of the status matrix. It answers three questions: what is
actually proven, what is deliberately absent, and what the next bounded pieces of work are.

## What is proven

| Layer | Evidence |
| :--- | :--- |
| PC-0 portable core | canonical state v5, vector-clock memories and tombstones, checkpoints, effect records, policy merge, audit chain; 39 tests including a canonical policy round-trip |
| PC-1 reference node | headless CLI, P-256 device identity, signed and sealed handoffs, loopback HTTP serve/sync, trust pins (device id and key, identity, audit head, policy digest, max age), effect reconciliation, HTTP audit correlated to the state head, previews that name the signer and its trust state; 118 CLI tests |
| PC-2 identity and recovery | personal identity root separate from device keys, enrollment and revocation, encrypted recovery that keeps history and drops grants |
| PC-3 task continuity | checkpoints resume on another node without replaying external effects; a changed model needs its own grant |
| Proof H | Android → macOS continuity passed with a real Pixel archive and a Keystore-signed handoff |
| Demos | continuity, HTTP and recovery scripts pass on loopback; the HTTP script also proves wrong device/identity/audit-head/policy pins are rejected |

One command runs both suites and all three demos:

```
agent_os/scripts/portable_verify_all.sh
```

The last full sweep was portable 39 / node 118 / three demos PASS
(`agent_os/build/verify-sweep13-20261114/receipt.json`, local).

## What is deliberately absent

The stable list lives in [the status matrix](portable_substrate_status_2026-11-14.md#known-gaps) as
G1–G10. The ones that matter most for the next step:

- **G1** Android `TWPH3`: the Android exporter still uses PBKDF2, not Argon2id.
- **G2** Android does not yet export canonical conflict records or adapter/model allowlists.
- **G3** HTTP is loopback research code: no TLS, no remote transport design.
- **G6** Proof 1 still needs two physical Android devices; the 0.1.5 gate stays
  `BLOCKED_BY_HARDWARE` until then.

G1 has a design, a working cross-language reference (a Java/BouncyCastle writer produces a TWPH3 the
Rust node verifies and imports, `agent_os/scripts/twph3_java_vector.sh`), and a branch implementation:
the exporter calls `Twph3Sealer` on `trackb/production-export` (commit `0f06486`). An APK build with the provider jar
succeeds on the branch (2.0 MB, throwaway dev key). The on-device round-trip is blocked on signing
identity or a separate `applicationId`, because installing over 0.1.5 would either be refused or erase
real data.

G7 was resolved on 2026-11-14: `/handoff` GETs record into `http-audit.json` only, so they no longer
advance the canonical chain and pins stay valid across rejected pulls. Each HTTP audit record now
also carries the state audit head observed when it was written.

## Next bounded pieces

1. **Android TWPH3** (G1): port Argon2id sealing to the Android exporter without touching the
   frozen 0.1.5 database schema. The wire format, provider choice, test plan and rollout are in
   [the Android TWPH3 plan](android_twph3_plan_2026-11-14.md). This is the largest remaining parity
   gap.
2. **Android conflict and policy export** (G2): policies are implementable on the branch with a
   `policies` table and exporter change; memory candidates are *not* v5 task conflicts, so conflict
   export needs a product decision. See
   [the G2 plan](android_conflict_policy_export_plan_2026-11-14.md).
3. **Transport hardening design** (G3): the threat model is written in
   [the transport threat model](transport_threat_model_2026-11-14.md); the next step is a protocol
   draft, not code. TLS/Noise with device-key mutual auth, channel binding, replay windows and token
   rotation are the required pieces; the message-level draft is in
   [the TRPT/1 draft](transport_protocol_draft_2026-11-14.md).
4. **Proof 1**: the release gate, unchanged. It needs the second physical Android device; the
   Track B work does not substitute for it.
5. Smaller follow-ups: pin-file signatures (G9; design in
   [the pin-signing plan](pin_file_signing_plan_2026-11-14.md)), keep-alive `/protocol` so the check
   can become default (G8), and a negative `max_age_ms` case in the HTTP demo. Device key rotation is sketched in
   [the rotation plan](device_key_rotation_plan_2026-11-14.md).

## Boundaries that should not move

- History migrates; authority does not. Imported and recovered tasks always need fresh grants.
- External effects are never replayed on resume; unknown outcomes are reconciled first.
- Track A (0.1.5) stays frozen. Track B changes must not alter its database or wire format.
- Traceweave owns identity, device trust, task control and audit; it does not absorb Epiweave's
  long-term cognitive structures.
