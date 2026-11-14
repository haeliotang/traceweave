# Proof H v1 — Heterogeneous device continuity (Android → macOS)

Date: 2026-11-13. Status: **PASS with documented limitations.** This is not Proof 1 and it does
not change the 0.1.5 release gate (`BLOCKED_BY_HARDWARE`).

## What was proven

A memory set produced by the unchanged 0.1.5 Android app on a Pixel 6a was exported through the
app's normal encrypted-archive flow, decrypted on macOS, converted into the portable substrate's
canonical version-2 state, merged into a headless reference node, and verified there. The same
node then refused the archive after the phone's device label was revoked, while still accepting
the record signed before revocation.

| Step | Result |
| --- | --- |
| Android app export (settings → 加密导出 → passphrase → save picker) | PASS, archive `agent-os-memory-20261113.taos` (4094 B, sha256 `8f22312c…`) |
| Archive decryption on macOS (PBKDF2-HMAC-SHA256 600k + AES-256-GCM) | PASS |
| Conversion to portable v2 state | 2 memories, 0 tasks, 0 grants, 0 memory tombstones, 3 task tombstones skipped |
| Merge into macOS node (`merge-state`) | 2 memories merged, 0 tasks added, 0 grants imported |
| Node `show` / `verify` | 2 memories, canonical bytes, audit chain and identity book verified |
| Post-revocation merge | **REFUSED**: `untrusted device for signed-at …: android-pixel6a` |
| Pre-revocation history merge | ACCEPTED on a fresh node; `verify` ok |
| Android app modified for this proof | **No** (archive format read as-is; 0.1.5 stays frozen) |

## Why this matters

It is the first time user state crossed an operating-system boundary without the Android app
changing, and the first time a revoked device could not keep contributing state to the portable
core. The macOS side is the PC-1 reference node (`agent_os/node`), the state is the PC-0 canonical
envelope, and the trust decision is PC-2's identity book.

## Limitations (carry them into any citation)

1. **The archive is not device-signed.** Authenticity comes from the user-held passphrase and the
   out-of-band transfer, not from the phone's P-256 key. The node's trust label for the phone
   (`android-pixel6a`) is a user-declared import-channel identity; it is **not** the hardware key.
2. The archive has no vector clocks; live records get synthetic `{device:1}` clocks and future
   sync against Android cannot be ordered with them.
3. The phone's audit chain (10 events) is not migrated; the node records its own import events.
4. Task plan step detail is not reconstructed; task tombstones are skipped.
5. This does **not** replace Proof 1 (Android ↔ Android sync, challenge chain, replay rejection,
   revocation reconnect) and does not unblock 0.1.5.

## Evidence

- Receipt (local, not committed): `agent_os/build/proofh-20261113/receipt.json`
- Archive: `agent_os/build/proofh-20261113/phone-archive.taos`
- Node states: `agent_os/build/proofh-20261113/node/`, `node2/`
- Converter: `traceweave-node from-archive` / `merge-state` (see `agent_os/node/README.md`)
- Tests covering the converter and revocation path: `agent_os/node/tests/cli.rs`

## Proof H v2 — device-signed handoff (same day)

v1 trusted a user-declared import label. v2 binds the handoff to the Android device's
non-exportable P-256 Keystore key:

| Step | Result |
| --- | --- |
| Validation activity builds a synthetic canonical v2 state (1 memory, 1 task) and signs `TWPH1` envelope with the Keystore key | PASS, 564 B, state sha256 `3ffaed9d…`, device fingerprint `a4bd377f…` |
| macOS node `import-signed` resolves the device by SHA-256(SPKI), verifies DER signature, merges | 1 memory + 1 task merged, grants 0 |
| Node `show` / `verify` | canonical bytes, audit chain and identity book verified |
| Tampered signature / unenrolled key | REFUSED |
| Revocation before `signed_at` | REFUSED (`untrusted device …`) |
| Revocation after `signed_at` | ACCEPTED as historical record |

**This still is not real user-data export**: the frozen 0.1.5 app has no portable exporter, so
the signed state is synthetic and produced by the debug validation package (its own Keystore
identity). A real signed export needs a Track B Android build that reads the database and signs
the canonical state without changing the frozen schema or wire format.

The Java-side canonical JSON is pinned against the Rust layout by
`android_java_canonical_handoff_json_stays_canonical` (sha256 `3ffaed9d…`), so a format drift
fails a host test instead of silently breaking the node.

Receipt (local): `agent_os/build/proofh-20261113/receipt-v2.json`.

## Proof H v3 — real user data, signed on device (2026-11-14)

v2's signed state was synthetic. v3 signs the **real records** from the frozen 0.1.5 app:

| Step | Result |
| --- | --- |
| Production 0.1.5 archive (2 real memories, sha256 `8f22312c…`) | pulled to the Mac |
| Archive pushed into the validation package's external files, validation activity decrypts it, converts to canonical v2 and signs with the Keystore P-256 key | PASS, handoff 451 B, state sha256 `55d7f442…` |
| macOS `import-signed` (device resolved by SHA-256(SPKI)) | 2 real memories merged, 0 tasks, grants 0; `verify` ok |
| Tampered signature | REFUSED |
| Revocation before `signed_at` | REFUSED (`untrusted device …`) |
| Revocation after `signed_at` | ACCEPTED as historical record |

**Still not production-key signing**: the signer is the debug validation package (same app
sources, separate install) because the frozen 0.1.5 app has no portable exporter. The passphrase
was passed as an adb intent extra (research tooling). A real production-key export is the next
Track B step and must be a deliberate app build, not a 0.1.5 change.

Receipt (local): `agent_os/build/proofh-20261113/receipt-v3.json`.

## Proof H v4 — production device key signs real data (2026-11-14)

v3 signed real data with the debug validation package. v4 removed that caveat: a Track B
development build of the **production app** (same package, same versionCode 6, same signing key,
no schema or wire changes) gained a read-only exporter that reads the production database, builds
canonical v2 state and signs a `TWPH1` handoff with the app's hardware-backed Keystore key.

| Step | Result |
| --- | --- |
| Track B build `trackb/production-export` (local branch, commit `f6dd457`) | installed with `adb install -r` over 0.1.5 |
| Exporter activity | 2 real memories, state sha256 `55d7f442…`, file 450 B |
| Production device key fingerprint | `544a9e2e…` |
| macOS `import-signed` | 2 memories merged, verify ok (state `08edd5de…`) |
| Tampered handoff | REFUSED |
| Restore | official 0.1.5 APK reinstalled; exporter activity gone; app opens; data preserved |

**The exporter is not part of 0.1.5**: it lives only on the local Track B branch, was installed for
this run, and the official 0.1.5 APK was restored afterwards. The handoff is plaintext (signed, not
encrypted), and task step detail is still not exported.

Receipt (local): `agent_os/build/proofh-v4-20261114/receipt.json`.

## Proof H v5 — encrypted production-signed handoff (2026-11-14)

v4's handoff was signed but plaintext. v5 adds a sealed mode on the same Track B branch:

| Step | Result |
| --- | --- |
| Track B build `trackb/production-export` (commit `dd2ba95`, local) | installed over 0.1.5 |
| Sealed export (`TWPH2`) | 2 real memories, 498 B, signature over the plaintext state, AES-256-GCM body |
| Plaintext leak check | no memory content readable in the file |
| macOS `import-sealed` | decrypts, verifies the production key and merges 2 memories; `verify` ok |
| Wrong passphrase / tampered ciphertext | REFUSED (`wrong passphrase or corrupted sealed handoff`) |
| Restore | official 0.1.5 APK reinstalled; exporter gone; device handoff file removed |

Format: `TWPH2 | signed_at | SPKI | DER sig | salt | nonce | ct`; the signature covers
`domain || signed_at || canonical_state`, and the body is
`AES-256-GCM(PBKDF2-HMAC-SHA256 600k, AAD = header)`. The passphrase was passed as an adb intent
extra in this run; a real flow must prompt in-app.

Receipt (local): `agent_os/build/proofh-v5-20261114/receipt.json`.

## Task steps in the handoff (host-verified 2026-11-14)

The Track B exporter (local branch commit `b041b68`) now serializes a task's plan steps:
`index`, `capability`, `scope`, the mapped status (`awaiting_approval`, `pending`, `ready`,
`completed`, `failed`, `skipped`), and the step observation as evidence. On the host this is
pinned by:

- `android_task_step_export_is_canonical_and_resumable` (portable): the literal exporter JSON is
  accepted as canonical and its resume view shows `open_steps=[0]`.
- `sealed_handoff_carries_resumable_task_steps` (node): a sealed handoff with that task imports,
  and `task` shows the open step and `needs_authorization=true`.

**The real-device run is blocked:** the Pixel 6a is now locked with a numeric PIN. Without an
unlock (or the PIN) the exporter cannot be installed/run, so no v6 receipt exists yet. The phone
and its data are untouched; the official 0.1.5 build is installed.

## Proof H v6 — a task checkpoint keeps its open steps (2026-11-14)

v1–v5 moved memories. v6 moved a **task**: the validation package created a task through
`AgentStore.createTask` + `savePlan` (two pending document steps), read it back through
`exportData()`, and signed a `TWPH1` handoff with its Keystore key.

| Step | Result |
| --- | --- |
| Android task | `finish the trip checklist`, 2 pending steps (`system.document.write_verified`, `system.document.read`) |
| Handoff | 727 B, state sha256 `0a10c831…` |
| macOS `import-signed` | task merged; resume view `open_steps=[0,1]`, `needs_authorization=true` |
| Complete step 0 on macOS | accepted; resume view `open_steps=[1]` |
| `verify` | ok (state `78f68421…`) |

**Honest scope:** the task is synthetic test data created through the validation package, not
something typed into the production UI. Attempts to create a production task failed: the agent
planner needs a model that is not installed, the schedule draft did not persist a task, and the
document flow did not create one. No production task was fabricated. The signer is the validation
package key, not the production app key.

Receipt (local): `agent_os/build/proofh-v6-20261114/receipt.json`.

## Proof H v7 — real production tasks cross to macOS (2026-11-14)

v6 used a synthetic task. v7 created tasks through the **production UI** in the Track B dev build
(goal `trip checklist` → review → local plan), then exported them with the production Keystore key
in sealed `TWPH2` form.

| Step | Result |
| --- | --- |
| Tasks created | 2 real tasks in the production database, each with 2 pending steps (`demo.note.read`, `builtin.synthesis`) |
| Sealed handoff | 1351 B, state sha256 `f135bc52…`, device fingerprint `544a9e2e…` |
| macOS `import-sealed` | 2 memories + **2 tasks** merged |
| Resume view | `open_steps=[0,1]`, `needs_authorization=true` |
| Complete step 0 on macOS | accepted; view becomes `open_steps=[1]` |
| `verify` | ok (state `85e65934…`) |
| Restore | official 0.1.5 APK reinstalled; exporter gone; the 2 tasks remain in the app database |

The local rule planner needed the `libtraceweave_local_model.so` runtime; without it the review
screen offered no local plan. No model inference itself ran, and the steps stayed pending.

Receipt (local): `agent_os/build/proofh-v7-20261114/receipt.json`.

## Proof H v8 — passphrase entered in the app (2026-11-14)

v5/v7 passed the passphrase as an adb intent extra. v8 replaces that with an in-app field: the
exporter shows a password `EditText` and an **Export sealed handoff** button, and the sealed
`TWPH2` handoff is produced from the typed value.

| Step | Result |
| --- | --- |
| App UI | passphrase typed in-app, then export | 1351 B, state sha256 `f135bc52…`, production fingerprint `544a9e2e…` |
| macOS `import-sealed` with the same passphrase | 2 memories + 2 tasks merged; resume view `open_steps=[0,1]` |
| `verify` | ok (state `34d593ff…`) |
| Restore | official 0.1.5 APK reinstalled; exporter gone; device file removed |

The passphrase is still a plain field in a dev build (no keychain-backed secret, no rate limit),
and the KDF remains PBKDF2, not Argon2.

Receipt (local): `agent_os/build/proofh-v8-ui-pass-20261114/receipt.json`.

## Proof H v9 — Android state v3 with step payloads (2026-11-14)

The Track B exporter now writes canonical state **version 3** and includes each plan step's
`payload` (the step prompt).

| Step | Result |
| --- | --- |
| Sealed export from the production build (`trackb/production-export`, commit `c0e6596`) | 1563 B, state sha256 `2eec9a32…`, fingerprint `544a9e2e…` |
| macOS `import-sealed` | 2 memories + 2 tasks, state version 3, payloads preserved |
| Payloads | `本地规则兜底规划：读取本地便笺`, `使用本地规则整理多步观察` |
| `verify` | ok (`13f18630…`) |
| Restore | official 0.1.5 APK reinstalled; exporter gone; device file removed |

The payloads are the plan prompts; the Mac node does not execute the Android demo/builtin
capabilities yet. Android handoffs still use PBKDF2 for `TWPH2`.

Receipt (local): `agent_os/build/proofh-v9-v3-20261114/receipt.json`.

## Proof H v10 — Android state v4 (2026-11-14)

The Track B exporter now writes canonical state **version 4**.

| Step | Result |
| --- | --- |
| Sealed export (`trackb/production-export`, commit `96518dd`) | 1564 B, state sha256 `f39779c1…`, fingerprint `544a9e2e…` |
| macOS `import-sealed` | 2 memories + 2 tasks, state version 4 |
| Payloads | `本地规则兜底规划：读取本地便笺`, `使用本地规则整理多步观察` |
| `verify` | ok (`b9d3ac75…`) |
| Restore | official 0.1.5 reinstalled; exporter gone; device file removed |

The Android exporter does not emit policies yet (empty policy map), and its handoffs still use
PBKDF2.

Receipt (local): `agent_os/build/proofh-v10-v4-20261114/receipt.json`.

## Proof H v11 — Android state v5 (2026-11-14)

The Track B exporter now writes canonical state **version 5**.

| Step | Result |
| --- | --- |
| Sealed export (`trackb/production-export`, commit `0789673`) | 1565 B, state sha256 `e4fbd830…`, fingerprint `544a9e2e…` |
| macOS `import-sealed` | 2 memories + 2 tasks, state version 5, 0 conflicts |
| `verify` | ok (`e5d62ebf…`) |
| Restore | official 0.1.5 reinstalled; exporter gone; device file removed |

The Android exporter emits no conflict records (the app has none), and its handoffs still use
PBKDF2.

Receipt (local): `agent_os/build/proofh-v11-v5-20261114/receipt.json`.

## Proof H v12 — Android policy in v5 (2026-11-14)

The Track B exporter has a checkbox **“Require a model grant on resume (strict synthesis)”**; when
checked, the canonical state carries `policies.strict_synthesis=true`.

| Step | Result |
| --- | --- |
| Sealed export (`ea7f797`) | 1601 B, state sha256 `ad69ca66…`, file sha256 `d5af1d2c…` |
| macOS `import-sealed` | state v5, `policies.strict_synthesis=true`, 2 memories + 2 tasks |
| `verify` | ok (`48bb19b1…`) |
| Restore | official 0.1.5 reinstalled; exporter gone; device file removed |

Only `strict_synthesis` is exposed; adapter/model allowlists are not in the Android UI. The checkbox
is a resume preference, not Android-side enforcement.

Receipt (local): `agent_os/build/proofh-v12-policy-20261114/receipt.json`.
