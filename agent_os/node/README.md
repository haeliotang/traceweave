<!-- SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com> -->
<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->

# traceweave-node — PC-1 reference node

A headless, one-shot host for the portable substrate. It exists to prove that a non-Android
operating system can hold the same state, sign with a device key, exchange an encrypted state
envelope and recover after a restart. It is **not** a daemon and not part of the 0.1.5 release.

## Commands

```
traceweave-node init    --dir D [--at MS] [--force] [--keychain-service SERVICE] [--secret-service SERVICE] [--key-agent-tag TAG]
traceweave-node recover --dir D --in BACKUP --passphrase TEXT --revoke-others true [--at MS]
traceweave-node session-create --dir D --agent NAME --capability C --scope S [--ttl-ms N]
traceweave-node session-list   --dir D
traceweave-node session-revoke --dir D --session ID
traceweave-node pin-sign --dir D --in PIN.json --out SIGNED.json
traceweave-node show    --dir D
traceweave-node status  --dir D [--pending-only true]
# status reports device_fingerprint, identity_fingerprint and the canonical state_sha256
traceweave-node audit-http --dir D [--limit N]
traceweave-node trust   --dir D --device-id ID --device-pubkey SPKI_HEX [--at MS]
traceweave-node revoke  --dir D --device-id ID --reason TEXT [--at MS]
traceweave-node add-memory --dir D --content TEXT [--memory-id ID] [--at MS]
traceweave-node add-task   --dir D --goal TEXT [--capability C] [--scope S] [--steps "C:S,C:S"] [--at MS]
traceweave-node export  --dir D --out FILE --passphrase TEXT [--kdf pbkdf2|argon2]
traceweave-node import  --dir D --in FILE --passphrase TEXT --from-device ID --signed-at MS
traceweave-node from-archive --archive PHONE.taos --passphrase TEXT --from-device ID --out STATE.bin
traceweave-node merge-state  --dir D --in STATE.bin --from-device ID --signed-at MS
traceweave-node serve    --dir D --port P --token T [--require-device true] [--io-timeout-seconds N] [--max-body-bytes N] [--max-connections N] (or --token-env NAME / --token-file PATH / --tokens LIST / --tokens-file PATH (label:token)) [--once true] [--seal-passphrase TEXT] [--trpt true] [--tls true] [--bind ADDR]
traceweave-node trpt-pull --dir D --url http://HOST:PORT --expected-device-pubkey HEX [--tls true] [--expected-audit-head HEX] [--expected-identity HEX] [--expected-policies-sha256 HEX] [--accept-incoming true]
traceweave-node trpt-build --dir D --channel-binding HEX --nonce HEX32 [--at MS] --out FILE          # diagnostics
traceweave-node trpt-send  --dir D --url http://HOST:PORT --envelope FILE [--tls true] [--times N]  # diagnostics
traceweave-node trpt-channel --dir D --url http://HOST:PORT --expected-device-pubkey HEX            # diagnostics
traceweave-node sync-url --dir D --url http://127.0.0.1:P --token T (or --token-env NAME / --token-file PATH / --tokens LIST / --tokens-file PATH (label:token)) [--sign-requests true] [--push true] [--check-protocol true] [--expected-device-id ID] [--expected-identity HEX] [--expected-audit-head HEX] [--max-age-ms N] [--pin-file FILE] [--expected-pin-signer HEX] [--require-signed-pins true] [--accept-incoming true]
traceweave-node sync     --dir D --mailbox DIR [--passphrase TEXT] [--watch true --interval-seconds N --max-runs N] [--publish true]
traceweave-node preview-import --dir D --in FILE [--passphrase TEXT] [--require-active-signer true]
traceweave-node import-signed --dir D --in HANDOFF.twph [--max-age-ms N] [--expected-audit-head HEX] [--expected-state-sha256 HEX] [--expected-policies-sha256 HEX] [--expected-device-pubkey HEX]
traceweave-node import-sealed  --dir D --in HANDOFF.twph --passphrase TEXT [--max-age-ms N] [--expected-audit-head HEX] [--expected-state-sha256 HEX] [--expected-policies-sha256 HEX] [--expected-device-pubkey HEX]
traceweave-node task     --dir D --task ID
traceweave-node set-payload --dir D --task ID --index N --text TEXT
traceweave-node authorize --dir D --task ID --capability C --scope S [--agent A] [--ttl-ms N]
traceweave-node begin-effect     --dir D --task ID --operation OP --capability C --scope S
traceweave-node finish-effect    --dir D --task ID --operation OP --outcome succeeded|failed|unknown
traceweave-node reconcile-effect --dir D --task ID --operation OP --outcome succeeded|failed
traceweave-node complete-step    --dir D --task ID --index N
traceweave-node effect-execute   --dir D --task ID --operation OP --scope FILE --content TEXT [--crash-after-write true]
traceweave-node engine-run       --dir D --task ID --engine native|openssl --input TEXT
traceweave-node http-effect      --dir D --task ID --operation OP --url http://127.0.0.1:PORT/path --body TEXT [--crash-after-send true]
traceweave-node resume   --dir D --task ID
traceweave-node verify  --dir D
traceweave-node weave-trust  --dir D --declaration OWNER.json [--at MS]
traceweave-node weave-import --dir D --in CONTAINER_DIR_OR_ZIP [--at MS]
traceweave-node weave-list   --dir D
traceweave-node weave-verify --dir D [--manifest-digest sha256:HEX] [--promote true] [--at MS]
```

State lives in `state.bin` as the canonical version-3 envelope. Version 3 adds an optional
per-step `payload` (omitted when absent); v1/v2 envelopes are migrated in memory and canonical-only
readers require v3. By default keys are raw 32-byte
P-256 seeds in `identity.key` (personal identity signing root) and `device.key` (device identity),
both 0600. With `--keychain-service SERVICE` both seeds are stored as macOS Keychain
generic-password items instead; the state directory keeps only `.keychain` (the service name) and
`state.bin`, and every command reloads the keys from Keychain.

With `--key-agent-tag TAG` the keys are created by Security.framework with
`kSecAttrIsExtractable=false`, so the private key never leaves the Keychain. The node keeps only
`.key-agent` (the tag) and `state.bin`; signing calls the small helper. Build it once:

```
clang -framework Security -framework CoreFoundation agent_os/node/macos/key_agent.c   -o agent_os/node/target/debug/traceweave-key-agent
```

Set `TRACEWEAVE_KEY_AGENT` to use a helper in another location.

With `--secret-service SERVICE` the seeds go through `secret-tool` (Linux Secret Service libraries)
instead, keeping only `.secret-service` and `state.bin` in the node directory. Set
`TRACEWEAVE_SECRET_TOOL` to use another `secret-tool` binary. The suite covers this backend both
against a `secret-tool` CLI stub and, on Linux with libsecret + gnome-keyring, against the real
Secret Service (`real_secret_service_roundtrip_when_available`). The CI job
`portable-linux-secret-service` runs the real path on ubuntu-24.04.

## What the acceptance tests prove

`tests/cli.rs` runs two nodes that share one personal identity: they trust each other's device
keys, node A exports an AES-256-GCM/PBKDF2 envelope, node B imports it, merges the memory and
task, and keeps **zero grants** (history migrates, authority does not). A revoked device's
post-revocation records are refused while pre-revocation history is accepted; wrong passphrases
and tampered envelopes are rejected; `verify` checks the canonical round-trip, the audit chain and
the identity book.

## `weave-record/1` imports (J1b)

The `weave-*` commands take delivery of `weave-record/1` containers (a directory or its zip)
from another system and keep the received bytes unchanged under `D/weave/`. Verification is the
embedded Hyphaweave H1 verifier (`agent_os/weave_import`, pinned commit in
`HYPHAWEAVE_REV`); the node adds only the lock, the storage root and its audit chain, where each
import, trust decision and promotion is one entry. Design and storage layout:
[`docs/weave_record_import_2026-11-15.md`](../../docs/weave_record_import_2026-11-15.md).

- `weave-trust` adds a `human`/`organization` `weave.key.declared` (for example a Koinoweave
  owner declaration received over a trusted channel) to the node-local keyset and prints its key
  id and public-key SHA-256 for comparison. Trust is device-local and does not migrate.
- `weave-import` verifies the staged copy with the local keyset and the stored predecessor:
  `valid` is accepted (exit 0; a fork is accepted with exit 4), `unverifiable` because only a
  local trust root is missing (every error `E_KEY_UNTRUSTED`) is held for trust (exit 3), any
  other `unverifiable`, `invalid`, or a predecessor that is not accepted is rejected (exit 1;
  only the report and the audit entry are kept), usage errors store nothing (exit 2). A `valid`
  container whose manifest digest is held for trust is accepted, and the held copy is moved to
  `superseded/`.
- `weave-list` lists accepted, held, superseded and rejected containers and checks every stored audit
  payload against the chain. `weave-verify` re-verifies from storage and compares with the
  stored report bytes; `--promote true` moves a held container that is now `valid`.
- `valid` means: under the keys this node trusts locally, every digest and signature matched.
  It does not mean the content is true. Unregistered kinds (for example `koinoweave.*`) are
  checked for integrity and authorisation only; their bodies are not validated.

## Signed handoffs

The Track B Android exporter now writes task checkpoints with their plan steps (index, capability,
scope, mapped status, observation as evidence) into both `TWPH1` and `TWPH2`, so a resumed task
shows its open steps on the receiving node. `import-signed`/`import-sealed` merge them; they are
covered by `sealed_handoff_carries_resumable_task_steps`.

State envelopes are versioned by magic: `TWPN1` uses PBKDF2-HMAC-SHA256 (100k), `TWPN2` uses
Argon2id (m=19456 KiB, t=2, p=1). Sealed handoffs are `TWPH2` (PBKDF2 600k) or `TWPH3`
(Argon2id) and `import-sealed` accepts both. `export --kdf argon2` writes TWPN2 and `import` auto-detects
either; Android `TWPH2` handoffs still use PBKDF2.

`import-signed` verifies a `TWPH1` handoff: a device-signed canonical state resolved by
SHA-256(SPKI). `import-sealed` handles `TWPH2`: the same signature over the plaintext state, but
the state is encrypted with PBKDF2-HMAC-SHA256 (600k) + AES-256-GCM and the header is the AAD, so
a wrong passphrase or any header/ciphertext tampering fails before the merge.

## Android archive extraction (Proof H path)

`from-archive` decrypts a `MemoryArchive` exported by the frozen 0.1.5 Android app
(`TAOS`, PBKDF2-HMAC-SHA256 600k + AES-256-GCM, AAD = the 37-byte header) and converts its
memories, memory tombstones and tasks into a canonical v2 state. `merge-state` then merges that
state into a node under the same trust/revocation check as a network import. The archive carries
no vector clocks, so the converter assigns synthetic clocks `{device: 1}` for live records and
`{device: 2}` for tombstones; plan step detail is not reconstructed. The Android side stays
untouched, which is exactly the Track B constraint.

## Recovery (PC-2)

`init --recovery-secret SECRET` derives the personal identity root from a high-entropy recovery
secret (PBKDF2-HMAC-SHA256, 200k, fixed domain salt), so the same secret rebuilds the same identity
on another host. `recover --in BACKUP --revoke-others true` adopts an encrypted state backup:
it refuses a backup whose identity root does not match, drops all grants, marks every task as
needing authorization, enrolls the local device if needed, and revokes every other device in the
book with the identity key. **History migrates; authority does not.**

## Agent Sessions (PC-2)

An Agent Session is the short-lived third identity: a name, a capability scope and an expiry,
stored in a node-local `sessions.json` (never in the canonical state, so it cannot migrate). A
grant created with `authorize --session ID` has its lifetime capped by the session, and revoking
the session revokes every grant it created. Expired sessions cannot authorize new work. A session
is an authority scope, not a cryptographic credential.

## Task continuity (PC-3)

The task commands make "resume, not replay" executable: a task checkpoint carries open steps,
external effects with persisted operation ids, and a `needs_authorization` flag. An effect with an
unknown outcome must be reconciled before it can be retried, and a succeeded effect can never run
again under the same operation id. Grants are never imported, so a resumed task starts by asking
for authorization again. The host simulation is in `tests/cli.rs`; the receipt documents that no
real capability was executed.

## Research-grade limitations

- The Keychain and key-agent backends protect a software key; neither is a Secure Enclave key.
  Creating an Enclave key from an unsigned CLI fails with `errSecMissingEntitlement (-34018)`, and
  an ad-hoc entitlement without a provisioning profile is killed at launch. A signed, provisioned
  app bundle is required for a real hardware-held key.
- The key-agent backend does not yet apply `kSecAccessControl`/biometric gating.
- The Secret Service backend has been verified in a Linux container and is covered by a CI job;
  a physical Linux device has not been used yet.
- Passphrase is a CLI argument (shell history) and PBKDF2 rounds are fixed at 100k; this is a
  prototype, not a hardened recovery envelope.
- `--signed-at` is supplied by the caller in this prototype; the production protocol must carry
  an authenticated timestamp.
- Identity books are shared out of band (`trust` requires the personal identity key). There is no
  automatic discovery or enrollment token yet.
- Archive conversion loses plan step detail and uses synthetic clocks; a real Proof H run must
  document that limitation. The archive version accepted is the frozen 0.1.5 one (v1–v3 header).

## Sync pins

`sync-url` can pin the peer before it trusts anything:

```
traceweave-node sync-url --dir B --url http://127.0.0.1:PORT --token TOKEN \
  --pin-file pin.json
```

```json
{
  "version": 1,
  "max_age_ms": 60000,
  "expected_device_id": "node-…",
  "expected_device_pubkey": "<even-length hex SPKI>",
  "expected_identity": "<64 hex identity-root fingerprint>",
  "expected_audit_head": "<64 hex audit head>",
  "expected_policies_sha256": "<64 hex policy digest>"
}
```

All fields except `version` are optional, but any field present is enforced. `max_age_ms` rejects
handoffs older than that many milliseconds; explicit `--max-age-ms` overrides it. Explicit flags
(`--expected-device-id`, `--expected-identity`, `--expected-audit-head`,
`--expected-policies-sha256`) override the file. The file is
validated before any network access: unknown keys, non-string values, a version other than `1`, or an
`expected_identity` that is not 64 hex characters fail immediately. Pins are checked against `/status` (device, identity, audit head, policy digest, state hash, max age)
and cross-checked again inside the handoff import.

## Troubleshooting

| Symptom | Meaning | Fix |
| --- | --- | --- |
| `another process is serving this node` | the directory is locked by `serve` or another writer | stop the server or use a different `--dir` |
| `unauthorized` | missing or wrong bearer token | pass `--token`, `--token-env` or `--token-file` |
| `signed device request required` | the server requires a challenge-signed GET | add `--sign-requests true` and a token bound to the device |
| `token is bound to another device` | token label is pinned to a different device id | issue a token for that device or drop the binding |
| `handoff device is not enrolled` | the signing device is not in the identity book | `trust` the device first |
| `handoff signer mismatch` | `--expected-device-id` differs from the signer | use the pinned device id or drop the pin |
| `handoff device key mismatch` | `--expected-device-pubkey` differs from the signer key | check the enrolled SPKI |
| `handoff identity mismatch` | `--expected-identity` differs from the state root | check that both nodes belong to the same personal identity |
| `handoff audit head mismatch` | `--expected-audit-head` differs from the served head | re-pin after the peer's last write |
| `remote policies mismatch` / `policies mismatch` | `--expected-policies-sha256` or `--expected-state-sha256` differs from `/status` or the handoff | re-pin after a policy change |
| `handoff too old` / `signed in the future` | `--max-age-ms` or the 2-minute skew guard rejected it | adjust the bound or the peer clock |
| `unknown pin key` / `pin version must be 1` | malformed pin file | fix the file, then retry |
| `remote does not advertise signed handoffs` | peer does not speak TWPH1 | upgrade the peer or drop `--check-protocol` |
| `protocol_checked: false` in `sync-url` output | check was not requested (default) | pass `--check-protocol true` |
| `request body too large` / `too many connections` | server caps reached | raise `--max-body-bytes` or `--max-connections` |
| `io timeout` | slow client or peer | raise `--io-timeout-seconds` |


## Policies and adapter allowlists

Policies travel with the state (v4+) and merge with **true-wins**: a `true` seen anywhere is kept.

| Policy | Meaning |
| --- | --- |
| `require_signed_adapters` | reject unsigned `adapters.json` manifests |
| `strict_synthesis` | synthesis steps need an explicit `engine.run ollama:<model>` grant |
| `allow_model.<model>` | restrict synthesis to the listed models (any entry creates an allowlist) |
| `allow_adapter.<id>` | restrict external adapters to the listed ids (any entry creates an allowlist) |
| `deny_adapter.<id>` | hide an adapter even when an `allow_adapter` entry exists (deny wins) |
| `policy_unset.<name>` | tombstone written by `policy-unset`; keeps `<name>` removed through merges |

`policy-set` clears the tombstone for the same name, which is the only way to re-enable a policy that
was explicitly unset on another device.

```
traceweave-node policy-set   --dir D --name allow_adapter.echo --value true --reason TEXT
traceweave-node policy-unset --dir D --name deny_adapter.echo --reason TEXT
traceweave-node policy-show  --dir D
traceweave-node policy-history --dir D
```

Denies and tombstones merge like any other policy; a peer that has not learned a tombstone can re-add
the policy until it merges the marker. Adapter filtering applies to `capabilities` and `run-plan`.
