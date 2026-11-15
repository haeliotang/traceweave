<!--
SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
SPDX-License-Identifier: Apache-2.0
-->

# Conflict model (G2 resolution)

Decision: conflicts are **domain-specific**, not one universal record. Traceweave will not force
memory candidates, task divergences and policy disagreement into a single shape. Task divergence is
**fail-closed by default**: a regression import is refused unless the caller explicitly passes
`--accept-incoming true`, and only then is a `regressed_steps` conflict recorded. This is not an
automatic merge for every concurrent task, and that default must stay.

## Three domains

| Domain | Where it lives | Resolution | Travels as |
| --- | --- | --- | --- |
| memory | same `memory_id`, concurrent values | vector clocks choose causally newer values; a true concurrent edit stays a local candidate for review | the chosen version, or a tombstone — **not** a task conflict |
| task | task checkpoint diverged (for example step regression) | host records an accepted `ConflictRecord` on import or resume | `TaskCheckpoint.conflicts` (v5) |
| policy | boolean keys and allowlists | true-wins merge plus `policy_unset.*` tombstones | the merged policy map; no conflict records |

## Task conflict record

The v5 shape is fixed:

```json
{"at": 1794679598032, "kind": "regressed_steps", "steps": [0],
 "from_device": "pixel-trackb", "signed_at": 1794679598032,
 "local_updated_at": 1794679598032, "incoming_updated_at": 1794679598032}
```

It is part of the task checkpoint and must be serialized in canonical field order
(`task_id, goal, status, steps, effects, conflicts, updated_at, needs_authorization`). Getting that
order wrong makes the whole state non-canonical and the host refuses it — this happened during the
device test and is why the record now has a test.

## Android behaviour

- policy allowlists are exported (branch `policies` table);
- a task conflict is exported **only when one exists**; there is no product UI that creates one yet,
  so the acceptance uses a synthetic task/conflict behind an explicit intent extra;
- `memory_candidates` are deliberately **not** mapped to `TaskCheckpoint.conflicts`; they remain
  local review state or a chosen version/tombstone;
- no conflict is invented for a clean task.

## Host-native conflict generation

Two independent state directories already exercise the normal task state machine:
`import_refuses_to_regress_completed_steps` completes different steps on each node, exports back, and
the host refuses the overwrite unless `--accept-incoming true`; the accepted import then generates one
`regressed_steps` conflict (`task_conflicts=1`, `status.conflicts=1`), and that record travels to a
third node. No conflict is injected.

## Device acceptance (2026-11-14)

Isolated variant `com.inceptless.traceweave.trackb`, synthetic memory + synthetic conflict:

```
PASS portable_export mode=sealed bytes=754 memories=1 tasks=1
state_sha256=bd13056d...
```

macOS node import:

```
memories_merged=1 tasks_added=1
status: memories=1 tasks=1 conflicts=1
```

The handoff was sealed TWPH3; the 0.1.5 install was untouched and the test package was uninstalled
afterwards. This proves the canonical conflict record survives the Android → macOS path; it does not
prove a product conflict workflow.

## Remaining

- a real Android task-conflict creation flow (when two devices edit the same task);
- conflict retention/expiry policy and whether conflicts should be bounded per task;
- `conflicts` in the HTTP pending view (already counted in `status`).
