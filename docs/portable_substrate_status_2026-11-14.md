<!--
SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
SPDX-License-Identifier: Apache-2.0
-->

# Portable Substrate status (2026-11-14)

This page records what the device-independent core actually does today, with the tests and scripts
that demonstrate it. Track A (0.1.5) remains frozen and `BLOCKED_BY_HARDWARE`; every claim below is
Track B, host-side research.

For a one-page orientation, see the [phase summary](portable_substrate_phase_summary_2026-11-14.md).
The frozen security invariants are in [TCV-1](tcv-1_security_invariants_2026-11-15.md), and the
reproduction record is [TCV-2](tcv-2_reproducibility_2026-11-15.md).

## PC-0 — platform-neutral core

| Item | Status | Evidence |
| --- | --- | --- |
| state v5 canonical bytes | done | `agent_os/portable` 39 tests |
| vector-clock memory + tombstones | done | `memory_deletion_travels_as_a_tombstone` |
| task checkpoints, payloads, conflicts | done | state v5 golden `fd29eb1f…` |
| order-independent policy merge | done | `contract.rs` |
| merge symmetry for live/tombstone inputs | done | `merge_is_symmetric_for_its_inputs` |
| policy true-wins in both directions | done | `policy_true_wins_in_both_directions` |
| adapter allowlists merge | done | `adapter_allowlists_merge_across_nodes` |
| adapter denies override allows | done | `adapter_denylist_overrides_allow_after_merge` |
| local policy unset | done | `policy_unset_removes_a_local_deny` |
| unset tombstones survive merge | done | `policy_unset_tombstone_survives_merge` |
| policy-show summarizes adapter sets | done | `policy_show_summarizes_adapter_sets` |
| audit hash chain | done | `verify` / `audit-verify` |
| canonical-only reader rejects v1–v4 bytes | done | `version_four_envelopes_migrate_to_version_five` |

## PC-1 — reference node on macOS/Linux

| Item | Status | Evidence |
| --- | --- | --- |
| headless node binary | done | `agent_os/node`, 128 tests |
| device key signing (file / Keychain / agent / Secret Service) | done | `key`, `sign-handoff`, `seal-handoff` |
| encrypted state envelopes (`TWPN1/2`) | done | `export --kdf argon2` |
| signed / sealed handoffs (`TWPH1/2/3`) | done | `sign-handoff`, `seal-handoff`, `import-*` |
| mailbox sync (one-shot, watch, publish) | done | `sync`, `sync --watch`, `sync --publish` |
| loopback HTTP transport + tokens + challenges | done | `serve`, `sync-url`, `--max-connections` |
| pinned remote/device/head checks | done | `--expected-device-id`, `--expected-audit-head` |
| pinned identity root | done | `--expected-identity` |
| pinned device public key | done | `--expected-device-pubkey` |
| policy digest in status | done | `policies_sha256` (CLI + HTTP) |
| pinned policy digest | done | `--expected-policies-sha256` |
| handoff timestamp guards | done | future always refused; `--max-age-ms` opt-in |
| pins from one JSON file | done | `--pin-file`, versioned and validated |
| sealed push and read-only status | done | `sealed_push_is_accepted`, `sync_url_pins_the_remote_audit_head` |
| protocol introspection and negotiation | done | `protocol`, `X-Traceweave-Protocol` |
| node-directory lock, atomic saves, read-only snapshots | done | `flock`, `Node::open_readonly` |

## PC-2 — identity and recovery

| Item | Status | Evidence |
| --- | --- | --- |
| personal root from recovery secret (PRS) | done | `init --recovery-secret` |
| device enrollment, revocation, history vs authority | done | `trust`, `revoke`, `recover --revoke-others` |
| recovery from envelope / signed / sealed input | done | `portable_recovery_demo.sh` |
| recovery keeps the backup audit chain | done | `recovery_accepts_a_signed_handoff` |
| recovery verifies audit chain and active signer | done | `recovery_refuses_an_unenrolled_signer` |
| audit chain carried through recovery | done | recovered `audit_entries`, `TWAS1` |
| grants dropped, task needs re-authorization | done | recovery demo output |

## PC-3 — task continuity

| Item | Status | Evidence |
| --- | --- | --- |
| task checkpoints cross devices | done | `task_continuity_resumes_on_another_node_without_replaying_effects` |
| recovery continues a real effect | done | `portable_recovery_demo.sh` (`effect-execute`) |
| engine swap preserves task identity | done | `engine_swap_preserves_task_identity_and_requires_its_own_grant` / synthesis tests |
| exactly-once local effects | done | `effect-execute`, duplicate refused |
| external effects (HTTP/clipboard/reminders/calendar) | host-side done | CLI tests with loopback fixtures |
| completion guard and conflict records | done | `--accept-incoming`, `conflicts` |
| real local model synthesis | done | Ollama 1.5b/3b receipts |
| Android step continuation | done on device | Proof H v1–v12 receipts |

## Track A / B boundary

- 0.1.5 database, wire state and release stay frozen; acceptance is `BLOCKED_BY_HARDWARE`.
- Track B changes live in this repository's portable core and node; nothing was pushed.
- Shared protocol changes are versioned (state v5, identity v1, HTTP transport v1) with migration and
  compatibility tests rather than being mixed into 0.1.5.

## Android parity

| Capability | Android | Host node |
| --- | --- | --- |
| state v5 export | yes (Track B branch) | yes |
| `TWPH1` / `TWPH2` | yes | yes |
| `TWPH3` (Argon2id) | yes (branch, device-tested isolated variant) | yes |
| policy allowlists in export | yes (branch) | yes |
| canonical conflict records | no | yes |
| signed HTTP client | no | yes |

## Known gaps

Each gap has a stable id for cross-references.

- **G1** Android `TWPH3`; Argon2id is not implemented in the Android exporter.
- **G2** Android does not emit canonical conflict records or adapter/model allowlists.
- **G3** TRPT/1 runs over TLS 1.3 with device-key certificates, channel binding, signed envelopes and
  persisted nonces (`trpt-pull`, `POST /trpt/handoff`); tested across a LAN address on one host, not
  a two-host WAN deployment.
- **G4** Cross-process locking is advisory `flock` and Unix-only; `--max-connections` (default 32)
  bounds serving threads but each connection is still blocking.
- **G5** Secure Enclave keys remain blocked by entitlement, so the host uses software or
  non-exportable Keychain key agents.
- **G6** Proof 1 still requires two physical Android devices.
- ~~**G7** `/handoff` audit events advanced the canonical chain even for rejected pulls.~~
  **Resolved 2026-11-14**: `/handoff` records into `http-audit.json` only; a GET no longer advances
  the canonical chain, so a pin captured before a rejected attempt stays valid.
- **G8** `--check-protocol` is opt-in: legacy single-shot peers may not answer `/protocol`, so a
  default check would add a request they do not expect. With the flag, a non-JSON answer is an error.
- **G9** Pin files are shape-validated by default; `pin-sign` signs them with the node identity key
  and `sync-url --expected-pin-signer` verifies before network access (`--require-signed-pins true`
  refuses plain files). Offline-root signing and first-use signer trust are still open.
- ~~**G10** `policies_sha256` was said to miss allowlists.~~ **Retired 2026-11-14**: adapter and model
  allowlists are ordinary policy keys (`allow_adapter.*`, `allow_model.*`, denies and tombstones
  included), so the digest already covers them. There is no separate allowlist store.

## Reproduce

```
cd agent_os/portable && cargo test --locked
cd agent_os/node && cargo test --locked
agent_os/scripts/portable_continuity_demo.sh
agent_os/scripts/portable_http_demo.sh
agent_os/scripts/portable_recovery_demo.sh
```

Or run `agent_os/scripts/portable_verify_all.sh` for both suites and all three demos; it prefers
`rustup run 1.94.0 cargo` and accepts `TRACEWEAVE_RUST_TOOLCHAIN` as an override.

Last full sweep (2026-11-14): portable 39, node 116, continuity/HTTP/recovery demos PASS
(`agent_os/build/verify-sweep33-20261115/receipt.json`, local). The sweep also runs the Java TWPH3
vector when `javac` and a BouncyCastle jar are present (skipped otherwise). The HTTP demo writes a pin file
(device id and key, identity root, audit head, policy digest), rejects wrong identity/head/device/
policy/key pins, then pulls (rejected pulls no longer advance the canonical chain, so the pin stays valid). The three scripts also run in the `portable-core` CI job.
