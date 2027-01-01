<!-- SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com> -->
<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->

# traceweave-node — PC-1 reference node

A headless, one-shot host for the portable substrate. It exists to prove that a non-Android
operating system can hold the same state, sign with a device key, exchange sealed handoffs with
other devices and recover from a loss. All cryptography comes from `agent_os/crypto`; the rules it
follows are in [`security/CRYPTO-ARCHITECTURE.md`](../../security/CRYPTO-ARCHITECTURE.md). It is **not** a daemon and not part of the 0.1.5 release.

## Commands

```
# setting up
traceweave-node init --dir D (--keychain-service NAME | --key-agent-tag TAG | --secret-service NAME | --key-files true) [--join true]
traceweave-node key-request     --dir D --out REQUEST.json [--new-device true]
traceweave-node trust           --dir D --request REQUEST.json --device-key-id HEX [--replace true]
traceweave-node identity-export --dir D --out LOG
traceweave-node identity-import --dir D --in LOG [--identity-id HEX]
traceweave-node identity-log    --dir D
traceweave-node key             --dir D
traceweave-node revoke          --dir D --device-id ID --reason TEXT

# changing keys
traceweave-node rotate-device-key   --dir D [--request-out REQUEST.json]
traceweave-node rotate-identity-key --dir D [--reason scheduled|algorithm-migration]
traceweave-node rotate-recovery-key --dir D --recovery-code-SOURCE ...

# backup, recovery, old files
traceweave-node export  --dir D --out BACKUP --passphrase-SOURCE ...
traceweave-node recover --dir NEW --in BACKUP --passphrase-SOURCE ... --recovery-code-SOURCE ... --identity-id HEX --reason key-lost KEY_STORE
traceweave-node recover --dir D --recovery-code-SOURCE ... --identity-id HEX --reason key-compromised --keep-records N
traceweave-node migrate --dir D --in OLD_FILE [--passphrase-SOURCE ...] [--from-device LABEL]
traceweave-node import-archive --dir D --in ARCHIVE --passphrase-SOURCE ... --from-device LABEL

# handoffs
traceweave-node seal-handoff   --dir D --to DEVICE_ID --out FILE --passphrase-SOURCE ...
traceweave-node import-handoff --dir D --in FILE --passphrase-SOURCE ... [--accept-incoming true] [EXPECTATIONS]
traceweave-node preview-import --dir D --in FILE --passphrase-SOURCE ... [--require-active-signer true]
traceweave-node verify-state   --in FILE --passphrase-SOURCE ... [--dir D] [--expected-head HEX]
traceweave-node sync           --dir D --mailbox DIR --passphrase-SOURCE ... [--publish true] [--watch true --interval-seconds N --max-runs N]
traceweave-node serve     --dir D --port P --tls true --token[s]-SOURCE ... [--trpt true] [--bind ADDR] [--once true]
                          [--seal-passphrase-SOURCE ...] [--io-timeout-seconds N] [--max-body-bytes N] [--max-connections N]
traceweave-node sync-url  --dir D --url https://HOST:PORT --token-SOURCE ... [--push true] [--check-protocol true]
                          [--pin-file FILE] [--require-signed-pins true] [EXPECTATIONS]
traceweave-node trpt-pull --dir D --url https://HOST:PORT --expected-device-key-id HEX [EXPECTATIONS]

# signed files and audit
traceweave-node pin-sign      --dir D --in PIN.json --out SIGNED.json
traceweave-node sign-adapters --dir D
traceweave-node audit-export  --dir D --out SEGMENT
traceweave-node audit-verify  --in SEGMENT [--dir D]
traceweave-node audit-import  --dir D --in SEGMENT
traceweave-node audit-http    --dir D [--limit N]

# everyday work
traceweave-node show   --dir D
traceweave-node status --dir D [--pending-only true]
traceweave-node add-memory --dir D --content TEXT [--memory-id ID]
traceweave-node add-task   --dir D --goal TEXT [--capability C] [--scope S] [--steps "C:S,C:S"]
traceweave-node session-create --dir D --agent NAME --capability C --scope S [--ttl-ms N]
traceweave-node session-list   --dir D
traceweave-node session-revoke --dir D --session ID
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
traceweave-node weave-import --dir D --in CONTAINER_DIR_OR_ZIP --accept-retired-format true [--at MS]
traceweave-node weave-list   --dir D
traceweave-node weave-verify --dir D [--manifest-digest sha256:HEX] [--promote true] [--at MS]
traceweave-node weave2-import --dir D --in CONTAINER_DIR_OR_ZIP --policy POLICY.json [--accept-earlier-time true] [--at MS]
traceweave-node weave2-list   --dir D
traceweave-node weave2-verify --dir D [--policy POLICY.json [--accept-earlier-time true]] [--manifest-digest sha384:HEX] [--at MS]
```

Most commands take `--at MS`, the time to record. EXPECTATIONS are `--expected-device-id`,
`--expected-device-key-id`, `--expected-identity`, `--expected-audit-head`,
`--expected-policies-sha256`, `--expected-state-sha256` and `--max-age-ms`.

### Secrets

A secret is never an argument, because other programs can read those: `--passphrase`, `--token`
and `--recovery-code` are refused. SOURCE is one of

- `--passphrase-stdin true`
- `--passphrase-file PATH`, a file only you can read (mode 0600)
- `--passphrase-env NAME`
- `--passphrase-keychain SERVICE [--passphrase-account NAME]` (macOS)

and the same for `token`, `tokens`, `seal-passphrase` and `recovery-code`. A passphrase has at
least twelve characters.

### What is in a node directory

- `node.json`: the random device id and which key store is used. Not secret.
- `state.bin`: the state (version 6) and what belongs to this device alone, such as the last
  sequence accepted from each other device. Sealed under a key from the key store and replaced in
  one step, so a crash leaves the old or the new state.
- `.node.lock`: one process at a time may change the node.

`init` has no default key store:

- `--keychain-service NAME`: items in the macOS Keychain that only this program may read.
- `--key-agent-tag TAG`: the same, and the classical half of each signing key is a Keychain key
  that cannot be exported. Signing goes through a small helper, which gets the message on standard
  input. Build it once and name it in `TRACEWEAVE_KEY_AGENT`:
  `clang -framework Security -framework CoreFoundation agent_os/node/macos/key_agent.c -o traceweave-key-agent`
- `--secret-service NAME`: the Linux Secret Service, through `secret-tool`.
- `--key-files true`: files in `keys/` with mode 0600. Whoever can read them has the keys.

A key that is missing, locked or damaged stops the command. New keys are made only by `init`, the
`rotate-` commands, `recover` and `key-request --new-device true`, and only where the store says that
nothing is there.

## Several devices

One node holds the identity key (`init`). It prints a **recovery code once**; write it down. The
other nodes only have their own device key:

```
new device:  init --dir B --join true KEY_STORE
             key-request --dir B --out request.json          # prints the device key id
owner:       trust --dir A --request request.json --device-key-id <what B printed>
             identity-export --dir A --out identity.log
new device:  identity-import --dir B --in identity.log --identity-id <what A prints with `key`>
```

The request proves that the device has the key. Repeating the key id and the identity id makes
sure that nobody exchanged the files on the way. Later changes of the identity log travel with
every handoff. A revoked device is refused from then on, whatever date it puts on its files; it
can come back only as a new device (`key-request --new-device true`).

## What the tests cover

- `tests/cli.rs`: tasks, effects, adapters and policies, on one node and across a handoff.
- `tests/handoff.rs`: who may hand over what to whom; changed, cut, replayed and forged files.
- `tests/identity.rs`: enrolment, key changes and recovery.
- `tests/keys.rs`: key stores and their failures, crashes, two writers at once.
- `tests/network.rs`: the encrypted channel, tokens, pins and TRPT.
- `tests/migrate.rs`: old files, written by the version before the post-quantum migration.
- `tests/weave*.rs`: `weave-record/1` and `weave-record/2` imports.

The macOS key tests use a throwaway keychain file, never the login keychain. The clipboard,
Reminders and Calendar tests do touch those apps.

## `weave-record/1` imports (J1b)

**This format is retired.** Its owners found three weaknesses in the design on 2027-01-01 and will not repair
it ([S-01](https://github.com/haeliotang/hyphaweave/security/advisories/GHSA-25wj-7fmj-8h45),
[S-19](https://github.com/haeliotang/hyphaweave/security/advisories/GHSA-qvxm-rwvv-wm7v),
[S-20](https://github.com/haeliotang/hyphaweave/security/advisories/GHSA-4ww9-9rwf-6jww)). The embedded verifier can
call a forged container `valid`; for S-20 the forger needs no stolen key. So:

- `weave-import`, and `weave-verify --promote true`, refuse unless you add `--accept-retired-format true`.
  A refusal reads and stores nothing (exit 2).
- Containers that are already stored stay unchanged. `weave-list` and `weave-verify` still read them
  and say `"format_status": "retired"` next to each.
- Do not rely on `valid` or on the actor type of a record. Compare the key id of the actor with one that you
  know. Nothing imported ever gives a right or enters the state of the node.
- The successor `weave-record/2` has its own commands, below.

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
- `valid` means: every digest and signature matched under the rules of version 1. A key that nobody
  declared can pass them (S-20). It does not mean the content is true. Unregistered kinds (for example `koinoweave.*`) are
  checked for integrity and authorisation only; their bodies are not validated.

## `weave-record/2` imports

`weave2-*` takes delivery of containers of the new format and keeps the received bytes under `D/weave2/`. It has
its own verifier (Hyphaweave 2.0.0, `HYPHAWEAVE_2_REV`) and its own store; the two families of commands never
read each other's format. Nothing imported enters the state of the node or gives a right. Design, reasons and limits:
[`docs/weave_record_2_import_2027-01-02.md`](../../docs/weave_record_2_import_2027-01-02.md).

- **Trust is a file you give with every command**: a `weave-policy/1` file with the identities you anchor. Compare
  identity and inception digest with their owner over a separate channel first. To change the policy, raise its
  `version`; an older one, or the same number with other content, is refused.
- `weave2-import`: `valid` is accepted (exit 0, or 4 if another container continues the same predecessor). `invalid`,
  `unverifiable`, or a predecessor that is not accepted here: refused (exit 1), and only the report is kept.
  Policy, limit and usage errors store nothing (exit 2). A publisher without an anchor is named; add it and import again.
- **Identity events and revocations are remembered** and given to every later check, also those from a refused
  container if an anchored identity signed them. A thief who leaves the recovery of a key out of a container is found
  out, if the node saw that recovery before. On the first contact it cannot be; pin the head in the policy if you can.
- `weave2-verify` without a policy repeats every stored check and compares the bytes. With `--policy` it judges all
  accepted containers as of now, and ends with exit 1 if one is no longer `valid`. Nothing is deleted.
- In the output, records counted as `only_stated_by_publisher` have no signature of their own. A human named there
  has signed nothing.

## Handoffs

A handoff (`TWPH4`) is the state of one device, signed by its device key and addressed to one
other device. As a file it is sealed with a passphrase; between two nodes it travels in an
encrypted channel in which both sides prove their device key. The receiver checks, in this order:
that it is the addressee, that the identity log inside continues its own, that the log names the
signer as an active device, and that the sequence is higher than the last one it accepted. Any
failure leaves the node as it was.

History migrates, authority does not: grants stay behind, and every received task asks for
authorization again. `export` writes a backup in the same format without an addressee. Only
`recover` reads it.

`serve --insecure-loopback true` offers plain HTTP to programs on this machine. Handoffs are then
always sealed (`--seal-passphrase-...`), and whoever fetches one signs a fresh challenge.

## Files from older versions

`migrate` is the only command that reads old formats: plain `state.bin` files (state versions 1
to 5), `TWPN1`, `TWPN2`, `TWPH1`, `TWPH2`, `TWPH3` and phone archives (`TAOS` 1 to 3). Run `init` in a
**new** directory and migrate into it. Memories, tasks and policies come over. The old identity,
its device list, grants and signatures do not, and the output lists what was dropped. The old file
is not changed. It is weaker protected than the new state, so keep it safe or destroy it.

`import-archive` reads the archives of the current phone app. An archive has no signature, only a
passphrase, so its records get a label of your choice that is not the id of a device. It carries
no vector clocks: live records get the synthetic clock `{device: 1}` and tombstones `{device: 2}`.
Plan step detail is not reconstructed.

## Recovery

`recover` needs the recovery code and the identity id (`key` prints it; note it next to the code).

- `--reason key-lost`: the device is gone. Continue in a new directory from a backup.
- `--reason key-compromised --keep-records N`: someone else had the identity key. Everything in
  the identity log after record N is discarded; `identity-log` and `verify-state` list the
  records.
- `--reason algorithm-failure`: the signature algorithm is broken. If the identity already has the
  strongest suite, a newer version is needed; `--accept-same-suite true` makes a new key of the same
  suite instead.

The new identity key always gets the strongest suite, which adds a hash-based signature. Signing with
it takes about 0.2 s. Nodes that have seen the stronger suite refuse a log that stays with the weaker one.

Every device is revoked, the recovering node becomes a new device with new keys, all grants are
dropped and every task needs authorization. Nodes that learn the new log follow it, even if they
had seen records that it discards. Then enrol the other devices again, and run
`rotate-recovery-key` if anyone may have seen the code; then send the new log to every node and
replace old backups, because whoever has not heard of the change still accepts the old code.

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
- The keychain check "only this program" is bound to the binary. After an update macOS asks again.
- The key files, and the state while a command runs, are open to anyone who controls the account.
- An attacker with write access can put back an old copy of the whole directory, and a key store
  cannot tell. Other devices refuse handoffs until the sequence passes the last one
  they saw; after that they do not notice.
- Time stamps are claims of the sender. Order and freshness come from the sequence.
- The first `identity-import` cannot know whether the log is the latest one; the first handoff
  from the owner brings the rest.
- `.require-signed-adapters` and `.strict-synthesis` are plain marker files. The policies of the
  same name are part of the sealed state and safer.
- Archive conversion loses plan step detail and uses synthetic clocks.

## Sync pins

`sync-url` can pin the peer before it trusts anything:

```
traceweave-node sync-url --dir B --url https://HOST:PORT --token-file token.txt \
  --pin-file pin.json
```

```json
{
  "version": 1,
  "max_age_ms": 60000,
  "expected_device_id": "node-…",
  "expected_device_key_id": "<96 hex>",
  "expected_identity": "<96 hex identity id>",
  "expected_audit_head": "<64 hex audit head>",
  "expected_policies_sha256": "<64 hex policy digest>",
  "expected_state_sha256": "<64 hex state digest>"
}
```

Only `version` is required, and every field that is there is enforced. A flag of the same name
overrides the file. The file is checked before any network access: unknown keys, wrong types and
another version are errors. The pins are compared with `/status` to save a useless download and
then again with the signed handoff itself; `expected_device_key_id` already decides whom the
channel accepts.

`pin-sign` signs a pin file with the identity key and a sequence number. A node refuses a signed
pin that is older than one it has used for the same device. `--require-signed-pins true` refuses
unsigned ones. `sign-adapters` does the same for `adapters.json`; once it was signed, a missing
signature is an error.

## Troubleshooting

| Symptom | Meaning | Fix |
| --- | --- | --- |
| `another process is serving this node` | the directory is locked by `serve` or another writer | stop the server or use a different `--dir` |
| `choose where the keys live` | `init` has no default key store | choose one, see above |
| `is refused: other programs can read command line arguments` | a secret was given as an argument | use `-stdin`, `-file` or `-env` |
| `key store: ... exists but cannot be read` | the key store is locked | unlock it and repeat |
| `state.bin is not sealed` / `read by migrate` | a file of an older version | `migrate` into a new node |
| `unauthorized` | missing or wrong bearer token | pass `--token-file` or `--token-env` |
| `tls handshake` | one side does not know the other's device key, or it is not the pinned one | exchange the identity log; check `--expected-device-key-id` |
| `token is bound to another device` | the token belongs to a different device id | issue a token for that device or drop the binding |
| `handoff refused: device key is not enrolled` | the signing device is not in the identity log | `trust` the device first |
| `handoff refused: device is revoked` | the device was revoked | enrol it again as a new device |
| `handoff is addressed to another device` | wrong file, or our key changed since | ask for a new handoff |
| `handoff is not newer than the last one accepted` | already imported, or the sender went back to an old copy | nothing, or look into the sender |
| `handoff ... mismatch` / `remote ... mismatch` | an expectation or pin does not hold | check it, then pin again after the peer's last change |
| `handoff too old` / `signed in the future` | `--max-age-ms` or the 2-minute skew guard rejected it | adjust the bound or the peer clock |
| `unknown pin key` / `pin version must be 1` | malformed pin file | fix the file, then retry |
| `remote does not advertise signed handoffs` | the peer runs an older version | upgrade the peer |
| `request body too large` / `too many connections` | server caps reached | raise `--max-body-bytes` or `--max-connections` |

## Policies and adapter allowlists

Policies travel with the state, but a handoff can only make a node stricter: a `true` seen
anywhere is kept, an allowlist is taken over only by a node that has none, and removing a policy
counts only on the node where you did it. `import-handoff` lists what it left out in
`policies_not_applied`.

| Policy | Meaning |
| --- | --- |
| `require_signed_adapters` | reject unsigned `adapters.json` manifests |
| `strict_synthesis` | synthesis steps need an explicit `engine.run ollama:<model>` grant |
| `allow_model.<model>` | restrict synthesis to the listed models (any entry creates an allowlist) |
| `allow_adapter.<id>` | restrict external adapters to the listed ids (any entry creates an allowlist) |
| `deny_adapter.<id>` | hide an adapter even when an `allow_adapter` entry exists (deny wins) |
| `policy_unset.<name>` | marker written by `policy-unset`; keeps `<name>` removed on this node when a handoff brings it |

`policy-set` clears the marker for the same name.

```
traceweave-node policy-set   --dir D --name allow_adapter.echo --value true --reason TEXT
traceweave-node policy-unset --dir D --name deny_adapter.echo --reason TEXT
traceweave-node policy-show  --dir D
traceweave-node policy-history --dir D
```

Adapter filtering applies to `capabilities` and `run-plan`.
