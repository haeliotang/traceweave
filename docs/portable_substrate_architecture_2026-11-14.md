<!--
SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
SPDX-License-Identifier: Apache-2.0
-->

# Portable Substrate architecture (2026-11-14)

> **Cryptography replaced (2026-12-27).** What this document says about envelope and handoff
> formats, device keys and the missing TLS is history. The current design is in
> [security/CRYPTO-ARCHITECTURE.md](../security/CRYPTO-ARCHITECTURE.md), sections 3 to 5. Reviews,
> tests and sign-offs of the old design do not carry over to the new one.

Traceweave's portable substrate is the device-independent core: a personal identity, a durable
state, policy governance and auditable execution that outlive any one terminal or model. The
Android app and the headless Rust node are two adapters over the same contracts.

## Layers

```
+---------------------------------------------------------------+
| Personal identity (root)                                       |
|   recovery-secret -> PRS -> identity root; devices enroll/revoke|
+---------------------------------------------------------------+
| Durable state (v5, canonical bytes)                            |
|   memories (vector clocks + tombstones)                        |
|   tasks (steps, payloads, conflicts, needs_authorization)      |
|   grants, policies, identity book, audit chain                 |
+---------------------------------------------------------------+
| Transport                                                      |
|   TWPN1/2 state envelopes   TWPH1/2/3 handoffs   TWAS1 audits  |
+---------------------------------------------------------------+
| Execution adapters                                             |
|   file.write  http.post  engine.run  clipboard  reminders      |
|   calendar    demo.note.read  builtin.synthesis                |
+---------------------------------------------------------------+
| Models                                                         |
|   native  openssl  ollama:<model> (scope-selected)             |
+---------------------------------------------------------------+
```

## Formats

| Format | Purpose | Protection |
| --- | --- | --- |
| state v5 | canonical state bytes | none (use envelopes) |
| `TWPN1` | state export | PBKDF2-HMAC-SHA256 (100k) + AES-256-GCM |
| `TWPN2` | state export | Argon2id (m=19456, t=2, p=1) + AES-256-GCM |
| `TWPH1` | signed handoff | device ECDSA P-256 over domain + signed_at + state |
| `TWPH2` | sealed handoff | PBKDF2 (600k) + AES-GCM + device signature |
| `TWPH3` | sealed handoff | Argon2id + AES-GCM + device signature |
| `TWAS1` | audit segment | device signature over audit head + entries |

## Guarantees

- **State convergence** — memory merges are vector-clock based; deletion is a tombstone and never
  resurrects. Conflicting task checkpoints are recorded, not silently merged.
- **Order independence** — policy merge is commutative and true-wins.
- **History migrates, authority does not** — recovery keeps memories and tasks, drops grants and
  forces re-authorization; the old device is revoked.
- **No replay of external effects** — completed steps are not re-run; effect records carry IDs and
  results, and imports refuse to regress completed steps.
- **Provenance** — signed handoffs and audit segments verify against the sender's enrolled key;
  revocation is checked with `signed_at` semantics.
- **Auditability** — local hash chain, signed segments, and HTTP access events written into the
  canonical chain.

## Entry points

| Entry | Purpose |
| --- | --- |
| `agent_os/portable` | platform-neutral crate (37 tests) |
| `agent_os/node` | headless reference node (79 tests) |
| `agent_os/scripts/portable_continuity_demo.sh` | encrypted handoff, model continuation, revocation |
| `agent_os/scripts/portable_http_demo.sh` | loopback HTTP, signed challenge, revocation |
| `agent_os/scripts/portable_recovery_demo.sh` | identity-root recovery, old-device revocation |

## HTTP surface and trust pins

`serve` binds loopback only and requires a bearer token on every endpoint.

| Endpoint | Method | Purpose |
| :--- | :--- | :--- |
| `/protocol` | GET | wire contracts and capabilities |
| `/status` | GET | counts, fingerprints, audit head, pending work (`?pending_only=1`) |
| `/challenge` | GET | nonce for a signed request |
| `/handoff` | GET | signed or sealed handoff (challenge and device binding when required) |
| `/handoff` | POST | signed or sealed push, audited after import |

Every response carries `Cache-Control: no-store` and `X-Content-Type-Options: nosniff`. `/handoff`
records into `http-audit.json` only; it does not advance the canonical audit chain, so a pin taken
before a rejected pull remains valid. A successful POST import writes its own `imported:` entry.

The client can pin the peer with `--expected-device-id`, `--expected-identity`,
`--expected-audit-head`, `--max-age-ms`, or a versioned `--pin-file`. Pins are checked against
`/status` before the pull and cross-checked inside the handoff import. Handoffs signed more than two
minutes in the future are always refused; stale handoffs are refused only when a maximum age is set,
so historical migration still works.

## Concurrency and durability

`serve` accepts each connection on its own thread, bounded by `--max-connections` (32 by default).
Read-only endpoints (`/protocol`, `/status`, `/challenge`) open the node without taking the write
path; `/handoff` GET builds a handoff under an in-process mutex; `/handoff` POST imports under the
same mutex. The served directory is protected by an exclusive `flock` on `.node.lock`, so a second
`serve` or any mutating command on the same directory fails instead of racing.

State is written to `state.bin.tmp.<pid>`, `fsync`-ed, renamed, and the parent directory is
`fsync`-ed where the platform allows. `policy-history.json`, `http-audit.json`, `sync-seen.json` and
`audit-segments.json` use the same atomic writer. Local file effects are `fsync`-ed before the effect
is recorded as complete, narrowing the window between an external write and the state that admits
it. Payloads, envelopes and effect bodies are plain writes.

## Explicit non-guarantees

- No remote transport design (loopback HTTP only), no TLS.
- No cross-process read/write lock; `flock` is exclusive and Unix-only.
- `serve` threads are unbounded and state is serialized by one in-process mutex.
- Android still emits `TWPH2`; `TWPH3` is node-side.
- Proof 1 (two physical Android devices) remains `BLOCKED_BY_HARDWARE`.
- The 0.1.5 release candidate stays frozen; this substrate is Track B research.

## Relationship to Epiweave

Traceweave owns identity, device trust, task execution control and authorization boundaries.
Epiweave owns long-term cognitive structures. They exchange stable records and capabilities; they do
not share internal databases.

## Introspection

`traceweave-node protocol` prints the wire contracts this node implements (state format, envelopes,
handoffs, audit segments, features and capability ids) so other adapters can check compatibility
without reading the source.

## Status

See [portable_substrate_status_2026-11-14.md](portable_substrate_status_2026-11-14.md) for the PC-0…PC-3 status matrix, Android parity and known gaps.

## Policy semantics

Boolean policies merge with true-wins. `allow_adapter.<id>` restricts the adapter set, while
`deny_adapter.<id>` removes an adapter even if allowed; `policy_unset.<name>` is a tombstone that
keeps a policy removed across merges until a local `policy-set` clears it.
