# PC-3 — Task continuity without replaying external effects

Date: 2026-11-14. Status: **PASS as a host simulation.** No real capability was executed, no
model was replaced, and this does not change the 0.1.5 release gate.

## Scenario

A task starts on node A (`traceweave-node add-task`). An external effect is authorized, started,
and then its outcome becomes unknown (a crash-like result). The state moves to node B, which has
to resume the task without inheriting the grant and without repeating the effect.

## Results

| Step | Result |
| --- | --- |
| `begin-effect` without a grant | REFUSED: `capability denied: NoGrant` |
| grant, `begin-effect op-1`, `finish-effect unknown` | op-1 recorded as `Unknown` |
| export A → import B | task added, **grant not imported** (1 dropped) |
| B `task` view | `needs_authorization=true`, `open_steps=[0]`, `effects_needing_reconciliation=["op-1"]` |
| B retry before authorization | REFUSED: `NoGrant` |
| B authorize, retry | REFUSED: `NeedsReconciliation("op-1")` |
| B reconcile op-1 as succeeded | accepted |
| B retry after reconcile | REFUSED: `AlreadyPerformed("op-1")` — no replay |
| B complete step 0 + `verify` | empty open work; canonical bytes, audit chain and identity verified |

This is the core Agent-native property: **resume is not replay**. A task can continue on another
device, but every external side effect needs its persisted operation id, a reconciled outcome and
a fresh authorization.

## Evidence

- Receipt (local): `agent_os/build/pc3-20261114/receipt.json`
- Node states: `agent_os/build/pc3-20261114/a`, `b` (B state sha256 `96d5cfe5…`)
- Automated regression: `agent_os/node/tests/cli.rs::task_continuity_resumes_on_another_node_without_replaying_effects`

## Limitations

1. The effect is simulated; no calendar/email/payment API is called.
2. Model replacement is not exercised. The checkpoint schema is engine-agnostic, but no model
   adapter participated.
3. Grants never travel; the receiving node must re-authorize (demonstrated).
4. Not Proof 1; the two-Android-device release gate remains `BLOCKED_BY_HARDWARE`.

## Real capability: a file write happens exactly once

The first PC-3 run simulated the external effect. A second run with the node's `file.write`
capability made the effect real:

| Step | Result |
| --- | --- |
| `effect-execute` without a grant | REFUSED: `capability denied: NoGrant`; no file written |
| grant, `effect-execute --crash-after-write true` | file `effects/report.md` written (16 B, sha256 `010bc6e3…`), then process exits 1 with `simulated crash after external write` |
| export A → import B | task moved, grant dropped; B sees `effects_needing_reconciliation=["write-1"]` |
| B retry before reconciliation | REFUSED: `NeedsReconciliation("write-1")`; B wrote no file |
| B reconcile as succeeded, retry | REFUSED: `AlreadyPerformed("write-1")`; B wrote no file |
| B `verify` | ok (state sha256 `0791a2ef…`) |

This is a real filesystem side effect that happened exactly once across two nodes; the substrate
stopped both a blind retry and a reconciled replay.

Receipt (local): `agent_os/build/pc3-real-20261114/receipt.json`.

## Engine swap: identity and history do not depend on the executor

The checkpoint must survive a model or engine change. Two engines were added to the node: a
Rust-native SHA-256 and the external `openssl dgst -sha256` process. Two tasks with the same goal
ran the same step on different engines:

| Check | Result |
| --- | --- |
| No grant | REFUSED: `capability denied: NoGrant` |
| native engine | digest `c2f99173…` for the input, evidence `engine:native:sha256:…` |
| openssl engine | the **same** digest `c2f99173…`, evidence `engine:openssl:sha256:…` |
| Task identity | same goal and evidence contract; task ids stay distinct |
| Cross-engine authority | REFUSED: `ScopeMismatch` — a `native` grant cannot run `openssl` |
| Task view / verify | open work empty; canonical state, audit chain and identity verified |

So swapping the executor does not change the task's identity, its recorded evidence, or the
permission rules; it also cannot silently reuse another engine's authority.

Receipt (local): `agent_os/build/pc3-engine-20261114/receipt.json`.

## End-to-end: one task, two nodes, a real effect (2026-11-14)

A multi-step task run combined plan steps, two real filesystem effects and cross-node resume
(`add-task --steps "file.write:report.md,file.write:summary.md"`):

| Step | Result |
| --- | --- |
| Node A: two-step task; real `file.write` of `report.md`, then simulated crash | file written (sha256 `0c7e7f04…`), effect left unknown |
| Import to node B | task added, grant dropped; view `open_steps=[0,1]`, `effects_needing_reconciliation=["write-report"]` |
| B retry before reconcile | REFUSED: `NeedsReconciliation`; B wrote no file |
| B reconcile as succeeded, retry | REFUSED: `AlreadyPerformed`; B wrote no file |
| B complete step 0, authorize new scope, write `summary.md`, complete step 1 | second file written (sha256 `761b7ad8…`) |
| Final view + `verify` | no open steps, no pending reconciliation; state `84817c35…` verified |

This is the honest end-to-end PC-3 story: a two-step task moved, the first effect happened exactly
once and was never replayed, and the second step ran as a new real effect. No model inference ran.

Receipt (local): `agent_os/build/pc3-e2e2-20261114/receipt.json`.

## Network capability: one loopback HTTP request (2026-11-14)

A second real capability was added (`http-effect`, loopback-only `POST`) so exactly-once does not
depend on the filesystem:

| Step | Result |
| --- | --- |
| A sends `POST /inbox` to `127.0.0.1:8765`, then crashes | fixture received **1** request |
| Import to B | `effects_needing_reconciliation=["notify"]` |
| B retry before reconcile | REFUSED: `NeedsReconciliation`; fixture still **1** request |
| B reconcile, retry | REFUSED: `AlreadyPerformed`; fixture still **1** request |
| Complete step + `verify` | no open work; state `a034a6ef…` verified |

Receipt (local): `agent_os/build/pc3-http-20261114/receipt.json`.

## Task status follows real state (2026-11-14)

`TaskCheckpoint::refresh_status` now derives the task status: all steps finished and every effect
resolved -> `completed` (authorization cleared); an unknown/failed effect or a pending
re-authorization -> `waiting_for_user`; open work with authority -> `active`. Imports force
`needs_authorization=true`, and `authorize` clears it.

| Step | Status | Notes |
| --- | --- | --- |
| after authorize | `active` | open steps 0,1 |
| effect in flight | `active` | resume view lists `write-report` for reconciliation |
| outcome unknown | `waiting_for_user` | reconciliation required |
| after import | `waiting_for_user` | `needs_authorization=true` (authority does not migrate) |
| after re-authorize | `waiting_for_user` | unknown effect still blocks |
| reconcile + complete both steps | `completed` | no open work, authorization cleared, `verify` ok (`a9f18251…`) |

The golden canonical digest changed to `ccc7c0b3…` because statuses are now derived. A crashed
in-flight effect still reads `active` until it is recorded as unknown or reconciled; the resume
view already lists it for reconciliation.

Receipt (local): `agent_os/build/pc3-status2-20261114/receipt.json`.

## Capability negotiation: refuse instead of bypass (2026-11-14)

`traceweave-node capabilities` lists the adapters this device actually has (`file.write`,
`http.post`, `engine.run`). `effect-execute` now rejects any other capability **before** recording
an attempt or touching the outside world:

| Check | Result |
| --- | --- |
| task step `calendar.write:user_calendar`, grant authorized | grant exists, but the adapter does not |
| `effect-execute ... --capability calendar.write` | REFUSED: `unsupported capability on this device` (lists available ones) |
| effects directory | not created |
| task view | no `effects_needing_reconciliation`; open step remains |
| `verify` | ok (`e943fa61…`) |

This is the "phones may decline what they cannot do" rule: authorization never upgrades into an
unavailable capability.

Receipt (local): `agent_os/build/pc3-capability-20261114/receipt.json`.

## OS capability: the macOS clipboard (2026-11-14)

`clipboard-effect` writes through `pbcopy`, a real OS service outside the filesystem:

| Step | Result |
| --- | --- |
| A writes `one clipboard write`, then crashes | clipboard holds the text |
| Import to B | `effects_needing_reconciliation=["copy"]` |
| B sets a sentinel, retries before reconcile | REFUSED: `NeedsReconciliation`; clipboard stays sentinel |
| B reconciles, retries | REFUSED: `AlreadyPerformed`; clipboard stays sentinel |
| Complete step + `verify` | `completed`; state `65f4f429…` verified |

The automated test restores the user's original clipboard afterwards. Linux has no adapter for
this capability and would refuse it (see capability negotiation above).

Receipt (local): `agent_os/build/pc3-clipboard-20261114/receipt.json`.

## Application capability: macOS Reminders (2026-11-14)

`reminder-effect` creates a real Reminders entry through `osascript`:

| Step | Reminder count |
| --- | --- |
| A creates the reminder, then crashes | 1 |
| B retries before reconcile | 1 (refused by `NeedsReconciliation`) |
| B reconciles, retries | 1 (refused by `AlreadyPerformed`) |
| Complete step + `verify` | `completed`; state `de4e8b9e…` verified |

The demo reminder was deleted afterwards; the automated test does the same and is macOS-only.

Receipt (local): `agent_os/build/pc3-reminders-20261114/receipt.json`.

## Application capability: macOS Calendar, and a table-driven registry (2026-11-14)

`calendar-effect` creates a real Calendar event through `osascript`. `capabilities` is now generated
from the `CapabilitySpec` table, and every effect command checks that table before recording an
attempt.

| Step | Event count |
| --- | --- |
| A creates the event, then crashes | 1 |
| B retries before reconcile | 1 (refused by `NeedsReconciliation`) |
| B reconciles, retries | 1 (refused by `AlreadyPerformed`) |
| Complete step + `verify` | `completed`; state `4e2ba19f…` verified |

The demo event was deleted afterwards; the automated test does the same.

Receipt (local): `agent_os/build/pc3-calendar-20261114/receipt.json`.

## Real models: two local LLMs, one task identity (2026-11-14)

`engine-run --engine ollama --model MODEL` calls the local Ollama API and stores a short response
prefix plus its SHA-256 as evidence. Two real models ran the same goal:

| Model | Task | Response | Task status |
| --- | --- | --- | --- |
| `qwen2.5:1.5b` | task-small | `Hello.` | `completed` |
| `qwen2.5:3b` | task-large | `Hi.` | `completed` |

Both tasks kept the goal `greet the user`; authority is per model (`ollama:MODEL` scope), so the
1.5b grant cannot run 3b (`ScopeMismatch`). `verify` passed (`88b51887…`). The automated test skips
when Ollama is not running.

Receipt (local): `agent_os/build/pc3-llm2-20261114/receipt.json`.

## Models propose plans (2026-11-14)

`plan-task --model MODEL --goal GOAL` asks a local model for a JSON step list, validates it (1..=12
steps), and stores it as a task checkpoint. The prompt lists the device's available capabilities.

| Model | Task | Steps | Plan digest |
| --- | --- | --- | --- |
| `qwen2.5:1.5b` | plan-small | 8 | `b844c941…` |
| `qwen2.5:3b` | plan-large | 8 | `578b4523…` |

Both keep the goal `plan a note workflow` and start as `waiting_for_user` with
`needs_authorization=true`; the plans differ, but task identity, evidence slots and authorization
rules do not. Plan authority is per model (`ScopeMismatch` for a cross-model attempt). `verify`
passed (`08996088…`).

Receipt (local): `agent_os/build/pc3-llm-plan-20261114/receipt.json`.

## Executing a model-generated plan (2026-11-14)

`run-plan` walks the pending steps, checks the capability registry and a grant per step, executes
`file.write`, `clipboard.write`, `reminders.create`, `calendar.create` and `engine.run` (native or
ollama), and reports everything else as skipped.

A `qwen2.5:1.5b` plan for `summarize a note` had 6 steps; 4 executed:

| Step | Capability | Result |
| --- | --- | --- |
| 2 | `calendar.create` | executed |
| 3 | `reminders.create` | executed |
| 4 | `clipboard.write` | executed |
| 5 | `file.write` (`summary_file.md`) | executed |
| 0 | `http.post` | skipped: not executable by run-plan |
| 1 | `engine.run` (`note_summary_engine` scope) | skipped: NoGrant |

The task stayed `active` with the two skipped steps still open; `verify` passed (`c83792de…`). The
temporary reminder/calendar entry and clipboard were cleaned up afterwards. One `--content` value
is used for every step in this run.

Receipt (local): `agent_os/build/pc3-run-plan2-20261114/receipt.json`.

## Per-step payloads (2026-11-14)

`run-plan --content-<index>` overrides the shared `--content` for one step. A two-step file task
wrote `first payload` and `second payload` into `first.md` and `second.md`; both steps executed,
the task became `completed`, and `verify` passed (`a9e62de5…`).

**Payloads are CLI arguments, not checkpoint data**: a resumed plan on another device cannot
recover the original payloads from the task alone. Persisting them would change the canonical state
format.

Receipt (local): `agent_os/build/pc3-payload-20261114/receipt.json`.

## State format v3: payloads travel with the task (2026-11-14)

`CheckpointStep.payload` is now part of the canonical state (omitted when absent). `set-payload`
stores a step input; `run-plan` uses the stored payload when no `--content-<index>` is given and
persists the payload it executed.

| Step | Result |
| --- | --- |
| A stores `payload from A` on a pending step | state file is version 3 with the payload |
| Argon2 export → B import | task arrives with the payload |
| B `run-plan` without content | writes `payload from A` to `report.md`; task `completed` |
| `verify` | ok (`81168805…`) |

Version 2 envelopes still import: they are upgraded in memory (v2 bytes must equal v3 bytes with
only the version bumped). Android `TWPH1/TWPH2` exporters still emit v2 and therefore migrate on
import without payloads.

Receipt (local): `agent_os/build/state-v3-20261114/receipt.json`.

## External adapters (2026-11-14)

A node directory can carry `adapters.json`:

```json
[{"id":"custom.echo","command":"/bin/echo","args":["custom:{{content}}"],"scopes":"text"}]
```

`capabilities` lists them with `external: true` (available when the command exists), and `run-plan`
executes them with `{{content}}`/`{{scope}}` substitution, storing stdout as evidence.

| Check | Result |
| --- | --- |
| capability list | `custom.echo` present, external |
| run-plan with `hello adapter` | executed, evidence `custom:hello adapter` |
| final status / verify | `completed`; state `6c8dfc7b…` verified |

**Security:** adapters.json can execute any absolute command as the node user; there is no
signature, allowlist, sandbox, timeout or resource limit. It is a research extension point.

Receipt (local): `agent_os/build/adapters-20261114/receipt.json`.

## Adapter limits (2026-11-14)

Adapters can declare `timeout_ms` (default 5000), `max_output_bytes` (default 65536) and an optional
`sha256` pin for the command file.

| Check | Result |
| --- | --- |
| `slow.echo` (`sleep 5`, timeout 100 ms) | skipped: `timed out after 100 ms`; task `waiting_for_user`, step open, effect retryable |
| wrong `sha256` | `capabilities` REFUSED: `command checksum does not match` |
| normal adapter | listed with `timeout_ms` and checksum flag |

**Remaining risk:** output is capped after exit, so a child that fills the pipe can still block;
there is no sandbox, and the checksum covers only the command bytes.

Receipt (local): `agent_os/build/adapter-limits-20261114/receipt.json`.

## Streaming adapter output (2026-11-14)

`run_adapter` now drains stdout/stderr on reader threads and keeps at most `max_output_bytes`,
prefixing `(truncated)` when it cuts.

| Check | Result |
| --- | --- |
| adapter producing 100 KB (`yes | head -c 100000`), cap 1000 | run-plan finished in ~28 ms |
| evidence | starts with `plan:text:2d711642…:(truncated)` |
| final status / verify | `completed`; state `b2ae8f3c…` verified |

**Remaining risk:** the child still runs until `timeout_ms` if it never exits; only stdout is
stored; no sandbox.

Receipt (local): `agent_os/build/adapter-stream-20261114/receipt.json`.

## Signed adapter manifests (2026-11-14)

`sign-adapters` writes `adapters.sig` (DER ECDSA by the personal identity root) over
`adapters.json`; `load_adapters` verifies it against the current root in `state.bin`.

| Check | Result |
| --- | --- |
| unsigned manifest | listed with `signed: false` |
| after `sign-adapters` | listed with `signed: true` (84-byte manifest, 70-byte signature) |
| edited manifest | REFUSED: `adapters.sig does not verify against the identity root` |
| signature from another identity | REFUSED (automated test) |

**Scope:** the signature covers only `adapters.json`; command files need their own `sha256` pin.
Unsigned manifests remain accepted for development.

Receipt (local): `agent_os/build/adapter-signed-20261114/receipt.json`.

## Requiring signed manifests (2026-11-14)

`require-signed-adapters --dir D [--on false]` writes `.require-signed-adapters`; while present,
`load_adapters` refuses an unsigned `adapters.json`.

| Check | Result |
| --- | --- |
| requirement on, unsigned manifest | REFUSED: `this node requires a signed adapters.json (run sign-adapters)` |
| `sign-adapters` | 84-byte manifest, 70-byte signature; `signed: true` |
| requirement off + signature removed | unsigned manifest accepted again (`signed: false`) |

The marker is a local file, so anyone who can write the node directory can disable it.

Receipt (local): `agent_os/build/adapter-require-20261114/receipt.json`.

## Android tasks continue on the Mac (2026-11-14)

Using the Proof H v9 handoff state (two Android tasks with payloads), the node executed both steps
of each task and completed them:

| Step | Capability | Scope | Result |
| --- | --- | --- | --- |
| 0 | `demo.note.read` | `synthetic.welcome` | executed |
| 1 | `builtin.synthesis` | `local_inference` | executed |

Both tasks ended `completed` with no open steps; `verify` passed (`414df19d…`). A first attempt with
`user_selected_document` was refused (`ScopeMismatch`), confirming scope enforcement.

**Caveat:** the node's `demo.note.read` / `builtin.synthesis` are continuation shims: they consume
the step payload and record a digest as evidence; they do not reproduce Android's local-model
inference.

Receipt (local): `agent_os/build/pc3-android-continue-20261114/receipt.json`.

## Revocation after continuation (2026-11-14)

Starting from the v9 Android tasks, the Mac continued both tasks to `completed`, then revoked
`android-production` at 1794614515100 (after enrollment, before the handoff's `signed_at`).

| Check | Result |
| --- | --- |
| Re-import the same sealed handoff | **REFUSED**: `handoff device is revoked at 1794614515100: android-production` |
| Local work after revocation | allowed (new memory, new task) |
| `verify` | ok (`077935d2…`) |

**Fixed gap:** `import-signed`/`import-sealed` previously checked only enrollment; they now require
`Trust::Active`, or `Trust::Revoked` with `signed_at < revoked_at` (historical data). Two regression
tests cover signed/sealed imports from a revoked device.

**Propagation:** exporting to a fresh node does not copy the revocation; each node keeps its own
identity book (`history migrates, authority does not`), so revocation must be repeated per node.

Receipt (local): `agent_os/build/pc2-revoke-e2e-20261114/receipt.json`.

## Real model synthesis for Android steps (2026-11-14)

`builtin.synthesis` now calls a local Ollama model (`TRACEWEAVE_SYNTHESIS_MODEL`, default
`qwen2.5:1.5b`) when the server is reachable, and records `ollama:<model>:<answer>` as evidence; it
falls back to a deterministic record when Ollama is absent.

| Task (v9 Android state) | Steps | Status |
| --- | --- | --- |
| `5aaf16d3…` | 2/2 executed | `completed` |
| `cdd3b023…` | 2/2 executed | `completed` |

`verify` passed (`5179d97f…`). `demo.note.read` remains a continuation shim.

Receipt (local): `agent_os/build/pc3-synthesis-model-20261114/receipt.json`.

## Synthesis requires a model grant (2026-11-14)

`builtin.synthesis` now calls the local model only when the task holds
`engine.run` with scope `ollama:<model>`.

| Check | Evidence |
| --- | --- |
| No model grant | `synthesis:model-grant-missing:<payload>`; Ollama not called |
| Model grant present | `ollama:qwen2.5:1.5b:Success.` |
| `verify` | ok (`fccf4457…`) |

Without a grant the step still completes with a deterministic record rather than failing.

Receipt (local): `agent_os/build/pc3-model-grant-20261114/receipt.json`.

## The step scope selects the model (2026-11-14)

A `builtin.synthesis` step with scope `ollama:<model>` uses that model; the task must hold a
matching `engine.run` grant (`ollama:<model>`).

| Check | Result |
| --- | --- |
| Step scope | `ollama:qwen2.5:3b` |
| Grants | `builtin.synthesis` and `engine.run` on `ollama:qwen2.5:3b` |
| Evidence | `ollama:qwen2.5:3b:Hello` |
| `verify` | ok (`4fd6802b…`) |

Without the matching grant the step degrades to `synthesis:model-grant-missing`.

Receipt (local): `agent_os/build/pc3-scope-model-20261114/receipt.json`.

## Strict synthesis (2026-11-14)

`run-plan --strict true` makes a missing `engine.run` model grant a step failure instead of a
deterministic fallback.

| Check | Result |
| --- | --- |
| strict, no model grant | executed 0; reason `builtin.synthesis requires an engine.run model grant`; task `waiting_for_user`; effect retryable |
| strict, with grant | executed 1; `ollama:qwen2.5:1.5b:Hello! How can I assist you today?`; completed |
| `verify` | ok (`16607476…`) |

Strict mode is per invocation and leaves the failed attempt retryable.

Receipt (local): `agent_os/build/pc3-strict-synthesis-20261114/receipt.json`.

## Strict synthesis as a node policy (2026-11-14)

`require-strict-synthesis --dir D [--on false]` writes `.strict-synthesis`; `run-plan` honors it
without needing `--strict`.

| Check | Result |
| --- | --- |
| Marker on, no model grant | executed 0; reason `builtin.synthesis requires an engine.run model grant`; task `waiting_for_user`; effect retryable |
| Marker off | executed 1; task `completed` |
| `verify` | ok (`8c5aeca9…`) |

The marker is a local file, like the signed-adapter requirement.

Receipt (local): `agent_os/build/pc3-strict-policy-20261114/receipt.json`.

## Reading real notes (2026-11-14)

`add-note` writes `D/notes/<name>`; `demo.note.read` reads `D/notes/<scope>` when it exists and
records the file digest, otherwise it falls back to the step payload.

| Check | Result |
| --- | --- |
| `welcome.txt` (10 bytes) | sha256 `f14258e4…` |
| Evidence | `plan:welcome.txt:…:note:welcome.txt:sha256:f14258e4…` |
| File digest | matches the evidence |
| Missing note | `note-payload:<payload>` |
| `verify` | ok (`c30d2cb7…`) |

Android's `synthetic.welcome` scope has no local note, so Android tasks still use the payload
fallback. Notes are unencrypted files under the node directory.

Receipt (local): `agent_os/build/pc3-note-read-20261114/receipt.json`.

## Policies travel with the state (state v4, 2026-11-14)

`policy-set` stores `require_signed_adapters` / `strict_synthesis` in the canonical state
(`STATE_FORMAT_VERSION = 4`); `policy-show` prints them plus the local markers.

| Check | Result |
| --- | --- |
| A sets `strict_synthesis=true` | A's run-plan refuses synthesis without a model grant |
| Argon2 export → B import | B's state is v4 and B's policy is `strict_synthesis=true` |
| B run-plan | refused for the same reason |
| `verify` | ok (`ad20cd23…`) |

Imports merge policies with **true-wins** semantics: a receiving node never relaxes a requirement
sent by a peer. v1/v2/v3 states migrate in memory.

Receipt (local): `agent_os/build/state-v4-policy-20261114/receipt.json`.

## Model allowlist (2026-11-14)

Policies named `allow_model.<model>` form an allowlist. When any is set, synthesis refuses a model
outside it.

| Check | Result |
| --- | --- |
| Policies | `allow_model.ollama:qwen2.5:1.5b=true`, `strict_synthesis=true` |
| Task on `qwen2.5:3b` (granted) | refused: `model is not in the allowlist: qwen2.5:3b`; task `waiting_for_user` |
| Task on `qwen2.5:1.5b` | completed |
| `verify` | ok (`558117bf…`) |

Without `strict_synthesis`, a disallowed model degrades to `synthesis:model-not-allowed` instead.

Receipt (local): `agent_os/build/model-allowlist-20261114/receipt.json`.

## One-command continuity demo (2026-11-14)

`agent_os/scripts/portable_continuity_demo.sh <workdir>` reproduces the headline experiment:
synthetic Android-style state with payloads → Argon2id handoff → continue on a second node with a
real local model → revoke the source → refuse its later records.

| Stage | Result |
| --- | --- |
| Handoff | Argon2id, 3585 bytes |
| Import | 2 memories, 1 task, 0 grants imported |
| Continuation | 2/2 steps executed; task `completed` |
| Revocation | refused: `untrusted device for signed-at 1800` |
| `verify` | ok (`1da2908e…`) |

The portable-core CI job runs the same script; without Ollama the synthesis step records a
deterministic fallback. Timestamps are fixed for reproducibility.

Receipt (local): `agent_os/build/continuity-demo-20261114/receipt.json`.

## Deletion travels as a tombstone (2026-11-14)

`delete-memory` writes a tombstone version (value `None`). The deletion intent crosses nodes and a
later local or remote write cannot resurrect the memory.

| Check | Result |
| --- | --- |
| A deletes `mem-1` | `Tombstoned`; memories 0, tombstones 1 |
| A re-adds `mem-1` | `Tombstoned`; memories 0 |
| Export → B import | B memories 0, tombstones 1 |
| B re-adds `mem-1` | `Tombstoned`; memories 0 |
| `verify` | ok (`ca6ad6cf…`) |

Only deletion is exposed; there is no undelete, and Android has no delete command yet.

Receipt (local): `agent_os/build/tombstone-20261114/receipt.json`.

## Two-way continuity (2026-11-14)

`merge_incoming` now replaces a local task when the incoming checkpoint is newer, so a task
reconciled on one node travels back.

| Stage | Result |
| --- | --- |
| A writes `note.md`, crashes before recording | effect in flight |
| B imports, sees `effects_needing_reconciliation: [op-1]` | — |
| B reconciles succeeded + completes step | — |
| B exports back; A imports with `--accept-incoming true` (A still had the in-flight effect) | A sees `completed`, no pending effects |
| Effect files on A | exactly one `note.md` |
| `verify` | ok (`3cc33a03…`) |

Task merge is last-updated-wins; concurrent field-level merges are not attempted.

Receipt (local): `agent_os/build/two-way-20261114/receipt.json`.

## Previewing an import (2026-11-14)

`preview-import` decrypts a state envelope and reports what it would add without applying it.

| Check | Result |
| --- | --- |
| Preview on an empty B | `memories_new: [mem-1]`, `memories_tombstoned: [mem-2]`, `tasks_new: [task-1]` |
| B state after preview | still empty (read-only) |
| After import + preview | no new memories/tasks/tombstones |
| `verify` | ok (`75c0c961…`) |

Existing memory ids are listed as `memories_updated` even when the versions are already known.

Receipt (local): `agent_os/build/preview-20261114/receipt.json`.

## Inspecting the audit chain (2026-11-14)

`audit --dir D [--limit N]` lists the newest chain entries (seq, hash, prev, payload hash), the head
and whether the chain verifies.

| Check | Result |
| --- | --- |
| Entries | 2 (add `mem-1`, delete `mem-1`) |
| Head | `739f5378…` |
| `verified` | true |
| `verify` | ok (`5d6ec8fa…`) |

Payloads are hashed, not stored, so this shows chain links rather than readable events. The chain is
local: imports append one local record rather than copying the sender's history.

Receipt (local): `agent_os/build/audit-20261114/receipt.json`.

## Sharing audit segments (2026-11-14)

`audit-export` writes a signed `TWAS1` segment; `audit-verify` checks the signature and chain links
without importing the state.

| Check | Result |
| --- | --- |
| Export | 2 entries, head `739f5378…`, 805 bytes |
| Verify on B | `chain_verified: true`, device `node-87e53796…` |
| Tampered signature | REFUSED: `audit segment signature does not verify` |
| `verify` (A) | ok (`1fa2d774…`) |

The segment is standalone evidence: it is not merged into the receiving node's chain, payloads stay
hashed, and verification does not prove wall-clock ordering.

Receipt (local): `agent_os/build/audit-segment-20261114/receipt.json`.

## Node summaries (2026-11-14)

`status` and `task-list` summarize the personal state; new tasks now record `updated_at` (needed for
two-way merge ordering).

| Check | Result |
| --- | --- |
| `status` | state v4, memories 1, tombstones 1, tasks 2, audit 5, capabilities 8 |
| `task-list` | 2 tasks, `updated_at` 1794655020000 / 1794655021000, `queued`, needs authorization |
| `verify` | ok (`554eed3c…`) |

Receipt (local): `agent_os/build/status-20261114/receipt.json`.

## Recording foreign audit segments (2026-11-14)

`audit-import` verifies a `TWAS1` segment and appends a local audit record naming the foreign device
fingerprint and head.

| Check | Result |
| --- | --- |
| A segment | 1 entry, head `3a986de3…`, 558 bytes |
| B before | 0 audit entries |
| B after import | 2 local entries (record + marker), head `cf9212e1…` |
| Tampered segment | REFUSED |
| `verify` | ok (`8e740f60…`) |

The local chain records receipt, not the foreign entries; re-importing appends again.

Receipt (local): `agent_os/build/audit-import-20261114/receipt.json`.

## Deduplicating imported audit segments (2026-11-14)

`audit-import` keeps `audit-segments.json` (`seq`, `fingerprint`, `head`, `entries`); importing the
same segment again returns `already_imported: true` without touching the chain.

| Check | Result |
| --- | --- |
| First import | `imported_seq: 1`, one local audit entry |
| Second import | `already_imported: true`, still one entry |
| Index file | one record |
| `verify` | ok (`1bbde087…`) |

Dedup keys on `(fingerprint, head)`; the index is a local file, not canonical state.

Receipt (local): `agent_os/build/audit-dedup-20261114/receipt.json`.

## Refusing to overwrite unresolved tasks (2026-11-14)

Before replacing a local task with a newer incoming checkpoint, `merge_incoming` checks whether the
local task has effects that still need reconciliation.

| Check | Result |
| --- | --- |
| Import without `--accept-incoming` | REFUSED: `task task-1 has unresolved local effects ["op-1"]…` |
| Import with `--accept-incoming true` | task replaced, `completed` |
| `verify` | ok (`fb0c1787…`) |

This is a safety gate, not a full three-way merge: accepting discards the local checkpoint, and only
unreconciled effects block the import.

Receipt (local): `agent_os/build/conflict-20261114/receipt.json`.

## Refusing step regressions (2026-11-14)

An import also refuses a newer checkpoint that would un-complete a step the local node already
completed.

| Check | Result |
| --- | --- |
| Import without accept | REFUSED: `task task-1 would regress completed steps [0]…` |
| Import with `--accept-incoming true` | applied; `task_conflicts: 1` |
| Task afterwards | `waiting_for_user`, step 0 open, re-authorization required |
| `verify` | ok (`ab53c806…`) |

Conflict evidence is hashed in the audit chain; the import output reports the count, but no readable
conflict record is persisted.

Receipt (local): `agent_os/build/regression-20261114/receipt.json`.

## Readable conflict records (2026-11-14)

Accepted step regressions are recorded in the canonical checkpoint (`TaskCheckpoint.conflicts`,
state format v5) and surfaced by `conflicts`, `status` and `task-list`.

| Check | Result |
| --- | --- |
| Import with accept | `task_conflicts: 1` |
| `conflicts` | `kind: regressed_steps`, `steps: [0]`, from `node-62390071…` |
| `status` | `conflicts: 1` |
| `verify` | ok (`892b70a0…`) |

Because the records are canonical state, they migrate: a third node importing the task also sees
the conflict (state version 5). The old `conflicts.json` file is no longer read.

Receipt (local): `agent_os/build/conflicts-20261114/receipt.json`.

## Adapter allowlist (2026-11-14)

Policies named `allow_adapter.<id>` form an allowlist for external adapters.

| Check | Result |
| --- | --- |
| Policies | `allow_adapter.allowed.echo=true` |
| `capabilities` external ids | `allowed.echo` only |
| Blocked adapter run | skipped: `not executable by run-plan` |
| Allowed adapter run | executed; task completed |
| `verify` | ok (`77ff4283…`) |

Compile-time capabilities are not filtered by this policy.

Receipt (local): `agent_os/build/adapter-allowlist-20261114/receipt.json`.

## Policy change history (2026-11-14)

`policy-set --reason TEXT --at T` records each change in `policy-history.json`; `policy-history`
lists them.

| Check | Result |
| --- | --- |
| Changes | `strict_synthesis=true` ("no external models"), `allow_model.ollama:qwen2.5:1.5b=true` ("approved small model") |
| `policy-history` | 2 records with timestamps and reasons |
| `status` | audit 2 entries, both policies current |
| `verify` | ok (`e09c6142…`) |

`policy-history.json` is local, not canonical state; the audit chain stores only the hashed event.

Receipt (local): `agent_os/build/policy-history-20261114/receipt.json`.

## TWPH3 sealed handoffs (2026-11-14)

`seal-handoff` produces a `TWPH3` envelope: same signed-state framing as `TWPH2`, but Argon2id
(m=19456, t=2, p=1) instead of PBKDF2 600k. `import-sealed` accepts both and picks the KDF by magic.

| Check | Result |
| --- | --- |
| Seal | 1698 B, magic `TWPH3`, state sha256 `b4a2e842…` |
| Import | 1 memory merged |
| Wrong passphrase | REFUSED |
| `verify` | ok (`10463884…`) |

The seal is signed by the **enrolled device key**; the first version signed with the identity key and
was correctly rejected as "not enrolled".

Receipt (local): `agent_os/build/twph3-20261114/receipt.json`.

## Offline envelope verification (2026-11-14)

`verify-state --in F --passphrase P` decrypts and validates a state envelope without applying it.

| Check | Result |
| --- | --- |
| State | version 5, memories 1, tombstones 1, tasks 1, audit 4 verified |
| Signed | false (TWPN is encrypted, not signed) |
| Wrong passphrase / tampered | REFUSED |

Use sealed/signed handoffs when provenance matters.

Receipt (local): `agent_os/build/verify-state-20261114/receipt.json`.

## Verifying sealed handoffs offline (2026-11-14)

`verify-state` now recognizes `TWPH2`/`TWPH3`: it decrypts, verifies the embedded device
signature, and (with `--dir`) reports the local trust state of that device.

| Check | Result |
| --- | --- |
| Enrolled device | `signed: true`, `active: true`, state v5 |
| After revoking the device | `active: false`, `revoked: true` |
| Handoff signed before revocation | import accepted (historical, by design) |
| Handoff signed after revocation | REFUSED: `handoff device is revoked at …` |
| `verify` | ok (`bcf1672d…`) |

Verification proves key possession and integrity, not current trust; the `--dir` view is the local
identity book's opinion.

Receipt (local): `agent_os/build/verify-sealed-20261114/receipt.json`.

## TWPH1 signed handoffs (2026-11-14)

`verify-state` now also recognizes `TWPH1`; `sign-handoff` lets a node emit one (plaintext, signed by
the device key).

| Check | Result |
| --- | --- |
| `sign-handoff` | 1666 B, magic `TWPH1`, state sha256 `5739f566…` |
| `verify-state --dir` | `signed: true`, device active, state v5 |
| `import-signed` | 1 memory merged |
| `verify` | ok (`e7ce2da0…`) |

`sign-handoff` is plaintext; use `seal-handoff` for encryption.

Receipt (local): `agent_os/build/twph1-20261114/receipt.json`.

## Three-node coordination (2026-11-14)

| Stage | Result |
| --- | --- |
| A/B exchange signed handoffs | both hold 2 memories |
| C verifies + records A's audit segment | `chain_verified: true`; C audit 1 entry |
| A revokes B; B signs later | REFUSED: `handoff device is revoked at …` |
| `verify` (A) | ok (`b081590e…`) |

Coordination is manual (signed handoffs); there is no network sync daemon, and revocation is local.

Receipt (local): `agent_os/build/three-node-20261114/receipt.json`.

## Mailbox sync (2026-11-14)

`sync --dir D --mailbox DIR [--passphrase P]` imports signed/sealed handoffs from a directory once,
deduplicated by file SHA-256 in `sync-seen.json`.

| Check | Result |
| --- | --- |
| First sync | processed 1, imported 1, memory merged |
| Second sync | `already_seen`, imported 0 |
| `verify` | ok (`ef83f510…`) |

It is one-shot (no watch loop or network daemon); refused handoffs are reported but not marked seen.

Receipt (local): `agent_os/build/sync-20261114/receipt.json`.

## Watch mode (2026-11-14)

`sync --watch true --interval-seconds N [--max-runs N]` repeats the mailbox import loop; files are
still deduplicated by SHA-256.

| Check | Result |
| --- | --- |
| Runs | 2 (`--max-runs 2`) |
| Imported total | 1 |
| Second run | `already_seen` |
| `verify` | ok (`0e85c972…`) |

It watches a local directory only; there is no network transport, and refused handoffs are retried
each loop.

Receipt (local): `agent_os/build/sync-watch-20261114/receipt.json`.

## Publishing from sync (2026-11-14)

`sync --publish true` writes this node's own signed handoff (`TWPH1`, or `TWPH3` with a passphrase)
into the mailbox and skips its own file on later runs.

| Check | Result |
| --- | --- |
| A publishes | 1 file `node-…-*.twph` |
| B imports | 1 memory merged |
| A rereads | `own_handoff` |
| `verify` (B) | ok (`61b0ef43…`) |

The state is republished only when its canonical digest changes; the filename prefix identifies the
publisher's own handoff.

Receipt (local): `agent_os/build/sync-publish-20261114/receipt.json`.

## Loopback HTTP transport (2026-11-14)

`serve --dir D --port P --token T [--once true]` exposes `GET /handoff`, `POST /handoff` and
`GET /status` on 127.0.0.1, requiring a bearer token (≥16 chars). `sync-url --url http://127.0.0.1:P
--token T [--push true]` pulls (and optionally pushes) a signed handoff.

| Check | Result |
| --- | --- |
| serve | 1 request served on port 48232 with a token |
| sync-url | 1 memory merged, push disabled |
| `verify` | ok (`82999974…`) |

The served handoff is `TWPH1` (signed, plaintext) over plain HTTP; this is a loopback research
transport, not a remote protocol.

Receipt (local): `agent_os/build/http-sync-20261114/receipt.json`.

## Sealed handoffs over HTTP (2026-11-14)

`serve --seal-passphrase P` returns a `TWPH3` handoff from `GET /handoff`; `sync-url --passphrase P`
imports it.

| Check | Result |
| --- | --- |
| serve | 1 request served on 48233, sealed |
| sync-url | 1 memory merged |
| `verify` | ok (`bcc74034…`) |

The seal passphrase is a server CLI argument (visible in the host process list); transport remains
loopback HTTP with a bearer token.

Receipt (local): `agent_os/build/http-sealed-20261114/receipt.json`.

## Passphrase sources (2026-11-14)

Commands that need a passphrase accept `--passphrase`, `--passphrase-env NAME`, or
`--passphrase-file PATH`; the file must not be readable by group/others (0600/0400).

| Check | Result |
| --- | --- |
| Export with a 0600 file | Argon2id, 1528 bytes |
| Import with the same file | 1 memory merged |
| chmod 0644 file | REFUSED: `passphrase file must not be readable by group or others` |
| `verify` | ok (`ed93da78…`) |

`--passphrase` remains for compatibility and is visible in argv; the environment option exposes the
secret to the process environment.

Receipt (local): `agent_os/build/passfile-20261114/receipt.json`.

## Keychain passphrases (2026-11-14)

`--passphrase-keychain SERVICE [--passphrase-account ACCOUNT]` reads the passphrase from the macOS
Keychain (`security find-generic-password`).

| Check | Result |
| --- | --- |
| Export | Argon2id, 1525 bytes |
| Import | 1 memory merged |
| Cleanup | demo keychain item deleted |
| `verify` | ok (`45a2890c…`) |

macOS only; the node does not create the keychain item, and the default account is `traceweave`.

Receipt (local): `agent_os/build/keychain-pass-20261114/receipt.json`.

## Token sources (2026-11-14)

`serve` and `sync-url` accept `--token`, `--token-env NAME`, `--token-file PATH` (0600) or
`--token-keychain SERVICE`; tokens must be at least 16 characters.

| Check | Result |
| --- | --- |
| serve with a token file | port 48234, 1 request served |
| sync-url with the same file | 1 memory merged |
| `verify` | ok (`2428c2e0…`) |

Token files are checked for group/other readability on Unix; `--token` remains for compatibility.

Receipt (local): `agent_os/build/token-file-20261114/receipt.json`.

## Multiple bearer tokens (2026-11-14)

`serve --tokens "a,b"` or `--tokens-file PATH` accepts any listed token (each ≥16 chars);
`sync-url` uses one token.

| Check | Result |
| --- | --- |
| serve with 2 tokens | port 48235, 1 request served |
| sync-url with the second token | 1 memory merged |
| `verify` | ok (`6b967dc0…`) |

Tokens are plain strings over loopback HTTP; there is no per-token revocation or identity binding.

Receipt (local): `agent_os/build/multi-token-20261114/receipt.json`.

## Labeled tokens (2026-11-14)

Token entries may be `label:secret`; `serve` records the matching label in `http-audit.json`
(`at`, `token_label`, `method`, `path`), without storing the secret.

| Check | Result |
| --- | --- |
| Tokens file | `phone:…`, `laptop:…` |
| Request | `GET /handoff` with label `phone` |
| `verify` | ok (`57f29c77…`) |

Labels are local metadata, not bound to a device identity.

Receipt (local): `agent_os/build/token-labels-20261114/receipt.json`.

## HTTP audit query (2026-11-14)

`audit-http --dir D [--limit N]` summarizes `http-audit.json` per token label and lists recent
requests; `status` reports `http_requests`.

| Check | Result |
| --- | --- |
| `audit-http` | count 1, `phone: 1`, recent `/handoff` |
| `status.http_requests` | 1 |
| `verify` | ok (`2d8a09d6…`) |

Counts come from a local file, not canonical state.

Receipt (local): `agent_os/build/token-labels-20261114/receipt.json`.

## Token-to-device binding (2026-11-14)

A token entry can be `label:secret:device_id`. A bound token accepts `POST /handoff` only when the
handoff is signed by that device.

| Check | Result |
| --- | --- |
| Push with the bound device | accepted, 1 memory merged |
| Push with another device | REFUSED: `HTTP/1.1 403 Forbidden` |
| `verify` (A) | ok (`54e62b9d…`) |

Binding applies to push only; GET has no client identity. Bound tokens require a TWPH1 signed
handoff.

Receipt (local): `agent_os/build/token-binding-20261114/receipt.json`.

## Signed challenge for GET (2026-11-14)

`serve --require-device true` requires `GET /handoff` to carry a signed challenge:
`GET /challenge` returns a nonce, the client signs it with its device key, and sends
`X-Traceweave-Device`/`-Nonce`/`-Signature`. `sync-url --sign-requests true` performs this flow.

| Check | Result |
| --- | --- |
| Unsigned GET | REFUSED (403) |
| Signed GET | 1 memory merged |
| `verify` | ok (`c59a0e8e…`) |

Challenges are in-memory, single-use and expire after 60s. A bug was found and fixed: the client
opened an unused socket before the challenge, blocking the single-threaded server.

Receipt (local): `agent_os/build/signed-challenge-20261114/receipt.json`.

## Serving timeouts (2026-11-14)

`serve --io-timeout-seconds N` (default 10, minimum 1) sets socket read/write timeouts, so a client
that connects and stalls is dropped instead of blocking the single-threaded server.

| Check | Result |
| --- | --- |
| Idle connection held 1.2s | dropped after 1s |
| `sync-url` afterwards | 1 memory merged |
| `verify` | ok (`1a26a04a…`) |

`serve` is still single-threaded; concurrency remains future work.

Receipt (local): `agent_os/build/io-timeout-20261114/receipt.json`.

## Request body cap (2026-11-14)

`serve --max-body-bytes N` (default 1 MiB) rejects larger declared bodies with
`413 Payload Too Large` and keeps serving.

| Check | Result |
| --- | --- |
| Declared 4096 bytes, cap 1024 | `HTTP/1.1 413 Payload Too Large` |
| `sync-url` afterwards | 1 memory merged |
| `verify` | ok (`346b7bee…`) |

The cap is derived from `Content-Length`; a chunked client is not fully guarded.

Receipt (local): `agent_os/build/body-cap-20261114/receipt.json`.

## One-command HTTP demo (2026-11-14)

`agent_os/scripts/portable_http_demo.sh` runs the loopback HTTP experiment: A serves behind a
device-bound token and signed challenge, B pulls and pushes, A revokes B and refuses the next push.

| Check | Result |
| --- | --- |
| Exchange | A 2 memories, B 2 memories |
| Revocation | push refused |
| `verify` | both nodes ok |

It needs a prebuilt `traceweave-node` and uses a demo token/timestamps.

Receipt (local): `agent_os/build/http-demo-20261114/receipt.json`.

## One-command recovery demo (2026-11-14)

`agent_os/scripts/portable_recovery_demo.sh` exercises PC-2: A and B derive the same personal
identity root from a recovery secret; B recovers A's encrypted backup (and separately a signed and a
sealed handoff) and revokes A.

| Check | Result |
| --- | --- |
| Recover | memories 1, tasks 1, grants 0, devices revoked 1 |
| Task | `needs_authorization: true` |
| A's later handoff | REFUSED |
| `verify` (B) | ok |

History migrates; authority does not. The recovery secret must match to derive the same root.

Receipt (local): `agent_os/build/recovery-demo-20261114/receipt.json`.

## Concurrent serving (2026-11-14)

`serve` now handles each connection on its own thread, serializing node state with an in-process
mutex; challenges are shared under a lock.

| Check | Result |
| --- | --- |
| Idle connection held | a request still completed in 27 ms |
| Import | 1 memory merged |
| `verify` | ok (`f93c357d…`) |

Threads are unbounded and there is no cross-process file lock yet.

Receipt (local): `agent_os/build/concurrent-20261114/receipt.json`.

## Exclusive node lock (2026-11-14)

`serve` takes an advisory exclusive `flock` on `<dir>/.node.lock`, so two servers cannot mutate the
same directory.

| Check | Result |
| --- | --- |
| Second serve on the same dir | REFUSED: `another process is serving this node` |
| After the first exits | a new serve starts |
| `verify` | ok (`58345d51…`) |

The lock is advisory and Unix-only; other CLI commands do not take it.

Receipt (local): `agent_os/build/node-lock-20261114/receipt.json`.

## HTTP audit details (2026-11-14)

`http-audit.json` now records `remote` (peer address) and `body_sha256` for requests with a body.

| Check | Result |
| --- | --- |
| GET | remote `127.0.0.1:58746`, no body digest |
| POST | remote `127.0.0.1:58747`, body digest `7589308b…` |
| `verify` | ok (`59967829…`) |

The digest covers the raw request body, not the merged state; the audit file is local and unsigned.

Receipt (local): `agent_os/build/http-audit2-20261114/receipt.json`.

## Canonical HTTP audit (2026-11-14)

`GET`/`POST /handoff` requests append `http:<label>:<method>:<path>:<remote>:<body digest>` to the
canonical state audit chain **after** the handoff is built or imported, so the served handoff's head
matches what `/status` reported; `/status` and `/challenge` are read-only and write neither.

| Check | Result |
| --- | --- |
| Audit before request | 1 |
| After `GET /handoff` | 2, `http_requests` 1 |
| `verify` | ok (`0d0f4830…`) |
| Signed audit segment | 2 entries, head `ad0816d0…` |

The payload includes the ephemeral remote port, so state differs per run.

Receipt (local): `agent_os/build/http-canonical-audit-20261114/receipt.json`.

## Reproducible HTTP audit (2026-11-14)

The canonical HTTP audit payload records the peer host (`127.0.0.1`) rather than the ephemeral
port, so identical states produce identical audit history.

| Check | Result |
| --- | --- |
| Copy one after one GET | `df18e805…` |
| Copy two after one GET | `df18e805…` |
| Equal | yes |

The local `http-audit.json` still keeps the full remote address.

Receipt (local): `agent_os/build/audit-repro-20261114/receipt.json`.

## All commands respect the node lock (2026-11-14)

`Node::open` now takes the exclusive directory lock; `serve` uses `Node::open_unlocked` after taking
it once.

| Check | Result |
| --- | --- |
| `add-memory` while served | REFUSED: `another process is serving this node` |
| After stopping serve | memory written |
| `verify` | ok (`a7abe079…`) |

The lock is exclusive even for read-only commands, and Unix-only.

Receipt (local): `agent_os/build/served-lock-20261114/receipt.json`.

## Reads during serving (2026-11-14)

`Node::save` writes `state.bin` via a temporary file and atomic rename; read-only commands
(`show`, `status`, `task-list`, `conflicts`, `verify`, …) open without the lock and read the last
complete snapshot.

| Check | Result |
| --- | --- |
| `add-memory` while served | REFUSED |
| `show`/`status` while served | memories 0 |
| `verify` | ok (`36925dc5…`) |

Reads see the last renamed snapshot, not in-flight writes; some commands still take the lock.

Receipt (local): `agent_os/build/readonly-lock-20261114/receipt.json`.

## Export and audit during serving (2026-11-14)

`export`, `audit` and `audit-export` now use the read-only open too, so a live served node can be
snapshotted without stopping it.

| Check | Result |
| --- | --- |
| `export` while served | Argon2id, 1102 bytes |
| `audit` while served | length 0, verified |
| `verify` | ok (`552975ad…`) |

The snapshot is the last atomically renamed state.

Receipt (local): `agent_os/build/readonly-export-20261114/receipt.json`.

## Protocol introspection (2026-11-14)

`traceweave-node protocol` prints state/identity versions, envelope/handoff/audit formats, feature
flags and capability ids.

| Check | Value |
| --- | --- |
| state format | 5 |
| handoffs | `TWPH1`, `TWPH2`, `TWPH3` |
| envelopes | `TWPN1`, `TWPN2` |
| audit segments | `TWAS1` |
| capabilities | file.write, http.post, engine.run, clipboard.write, reminders.create, calendar.create, demo.note.read, builtin.synthesis |

Static introspection only; it does not negotiate or include Android adapter capabilities.

Receipt (local): `agent_os/build/protocol-20261114/receipt.json`.

## HTTP protocol version (2026-11-14)

`serve` accepts requests declaring `X-Traceweave-Protocol: 1` (absent means 1) and rejects other
values with `400 unsupported http protocol version`; `sync-url` sends version 1.

| Check | Result |
| --- | --- |
| `X-Traceweave-Protocol: 999` | HTTP 400 |
| sync-url (version 1) | imported |
| `verify` | ok (`ab2088a7…`) |

Only the HTTP transport is versioned here; state and identity versions are separate.

Receipt (local): `agent_os/build/protocol-version-20261114/receipt.json`.

## Connection cap (2026-11-14)

`serve --max-connections N` (default 32) answers `503 Service Unavailable` above the cap; a slot is
freed when its connection finishes or times out.

| Check | Result |
| --- | --- |
| One idle connection held, second request | 503 |
| After the idle slot times out | 1 memory merged |
| `verify` | ok (`2e24cfd3…`) |

The cap is per process and not a queue; idle connections hold a slot until timeout.

Receipt (local): `agent_os/build/conn-cap-20261114/receipt.json`.

## Recovery from handoffs (2026-11-14)

`recover` now accepts `TWPH1`/`TWPH2`/`TWPH3` handoffs in addition to `TWPN` envelopes: it verifies
the handoff signature, checks the personal root, then adopts the state (dropping grants).

| Check | Result |
| --- | --- |
| Recover from signed handoff | memories 1, grants 0, revoked 1 |
| A's later handoff | REFUSED (`revoked at …`) |
| `verify` | ok (`bf07d1fd…`) |

The recovery secret must derive the same identity root; handoff recovery uses plaintext state for
`TWPH1`.

Receipt (local): `agent_os/build/recover-handoff-20261114/receipt.json`.

## Recovery checks (2026-11-14)

Before adopting a backup, `recover` verifies its audit chain and, for handoffs, that the signing
device is enrolled in the backup's identity book.

| Check | Result |
| --- | --- |
| Valid recovery demo | PASS |
| Handoff signed by a foreign key | REFUSED: `backup signer is not an active device of the backup` |
| Handoff signed by a self-revoked device | REFUSED (same check) |

Trust is evaluated in the backup's own book; envelopes carry no signer.

Receipt (local): `agent_os/build/recover-checks-20261114/receipt.json`.

## Recovery audit continuity (2026-11-14)

Recovery now keeps the backup's audit chain and appends `recovered:<device>:<backup head>`.

| Check | Result |
| --- | --- |
| Recover | memories 2, audit entries 3 |
| `verify` | ok (`efe56b70…`) |
| Signed audit segment | 3 entries, head `274fd243…` |

The new entry records the backup head; the chain continues from the backup's sequence.

Receipt (local): `agent_os/build/recover-audit-20261114/receipt.json`.

## Sealed push (2026-11-14)

When `serve --seal-passphrase P` is set and `sync-url --passphrase P --push` is used, the pushed
handoff is `TWPH3`; the server decrypts it, checks the bound device, then imports.

| Check | Result |
| --- | --- |
| Sealed push | pushed, 1 memory merged |
| Wrong passphrase | REFUSED (fails at the sealed GET) |

The seal passphrase must be configured on the server; device binding still uses the key inside the
sealed handoff.

Receipt (local): `agent_os/build/sealed-push-20261114/receipt.json`.

## HTTP error reporting (2026-11-14)

`sync-url` now checks the response status before importing: a non-200 response becomes
`handoff request rejected: <status>: <body>`.

| Check | Result |
| --- | --- |
| Wrong bearer token | `handoff request rejected: HTTP/1.1 401 Unauthorized: unauthorized` |
| `verify` | ok (`b28b52c1…`) |

Only 200 is treated as success.

Receipt (local): `agent_os/build/http-errors-20261114/receipt.json`.

## Recovery from sealed handoffs (2026-11-14)

`recover --passphrase P` accepts a `TWPH3` handoff: it decrypts, verifies the signer and audit
chain, checks the personal root, then adopts the state.

| Check | Result |
| --- | --- |
| Wrong passphrase | REFUSED |
| Correct passphrase | memories 1, audit 2, revoked 1, grants 0 |
| `verify` | ok (`2201cfff…`) |

The seal passphrase and the recovery secret are separate.

Receipt (local): `agent_os/build/recover-sealed-20261114/receipt.json`.

## Status summary (2026-11-14)

`status` now reports `state_version`, `active_devices`, `revoked_devices`, `tombstones` and the
current `policies` map alongside the existing counts.

| Check | Value |
| --- | --- |
| state version | 5 |
| tombstones | 1 |
| active / revoked devices | 1 / 0 |

The summary is read from the atomic snapshot; policies are a map, not history.

Receipt (local): `agent_os/build/status-summary-20261114/receipt.json`.

## Audit head in verify-state (2026-11-14)

`verify-state` now reports `audit_head`, so an offline envelope can be compared with `status`.

| Check | Value |
| --- | --- |
| audit entries | 1 |
| audit head | `df573cf7…` (matches `status`) |
| state version | 5 |

The head comes from the envelope, not a live node; it does not prove provenance.

Receipt (local): `agent_os/build/verify-state-head-20261114/receipt.json`.

## Pinning an audit head (2026-11-14)

`verify-state --expected-head HEX` refuses a mismatching head and reports `head_matches: true` on a
match.

| Check | Result |
| --- | --- |
| Correct head | `head_matches: true` |
| Wrong head | REFUSED: `audit head mismatch` |

The expected head must be distributed out of band; pinning proves chain continuity, not provenance.

Receipt (local): `agent_os/build/expected-head-20261114/receipt.json`.

## Pinning the remote audit head (2026-11-14)

`sync-url --expected-audit-head HEX` first reads `/status` and refuses to import when the remote head
differs.

| Check | Result |
| --- | --- |
| Wrong head | REFUSED before import; local memories 0 |
| Correct head | 1 memory merged |
| `verify` | ok (`e195e42c…`) |

The head comes from `/status` with the same token, not from the handoff itself.

Receipt (local): `agent_os/build/remote-head-20261114/receipt.json`.

## Read-only status and challenge (2026-11-14)

`/status` and `/challenge` no longer write the local audit file or the canonical chain.

| Check | Result |
| --- | --- |
| Audit head before `/status` | `df573cf7…` |
| After `/status` | `df573cf7…` (unchanged) |
| `verify` | ok (`352ae7f8…`) |

Only `/handoff` requests are audited.

Receipt (local): `agent_os/build/readonly-status-20261114/receipt.json`.

## Pinning the remote device id (2026-11-14)

`sync-url --expected-device-id ID` reads `/status` and refuses a different device before importing;
it composes with `--expected-audit-head`.

| Check | Result |
| --- | --- |
| Wrong device id | REFUSED: `remote device mismatch` |
| Correct device id | 1 memory merged |
| `verify` | ok (`3cc6c5b8…`) |

The id is also cross-checked against the handoff signer during import (`handoff signer mismatch`),
so a mismatching `/status` peer cannot smuggle a different signer past the pin. Signature
verification remains the authority for the handoff.

Receipt (local): `agent_os/build/remote-device-20261114/receipt.json`.

## Handoff head cross-check (2026-11-14)

`sync-url --expected-audit-head` compares the `/status` head before the request and the handoff's own
audit head before merging (`handoff audit head mismatch`).

| Check | Result |
| --- | --- |
| Head before serving | `df573cf7…` |
| Import | 1 memory merged |
| A audit entries after serving | 2 (handoff event added after building) |
| `verify` | ok (`08400cf2…`) |

The GET audit event describes the request and is recorded after the handoff is built; the cross-check
is defense in depth on top of signature verification.

Receipt (local): `agent_os/build/head-crosscheck-20261114/receipt.json`.
