# Android conflict and policy export plan (G2)

Status: design only. The frozen 0.1.5 database and wire format stay untouched; this lives on
`trackb/production-export`.

## What the host accepts

`SubstrateState` v5 carries a boolean `policies` map and per-task `conflicts`. The node merges
policies with true-wins plus `policy_unset.*` tombstones, and treats task conflicts as canonical
records with source device and timestamps.

The current branch exporter already emits exactly one policy:

```json
"policies": {"strict_synthesis": true}
```

## Policies: implementable on the branch

1. Add a `policies` table on the branch (schema migration 17 → 18, branch only):
   `name TEXT PRIMARY KEY, value INTEGER NOT NULL, updated_at INTEGER NOT NULL`.
2. Keep the existing `strict_synthesis` checkbox writing that table too, so there is one source of
   truth.
3. Add a small settings screen or command for:
   `require_signed_adapters`, `strict_synthesis`, `allow_model.<model>`, `allow_adapter.<id>`,
   `deny_adapter.<id>`.
4. Validate names with the same rules as the node (`policy-set`), reject unknown keys with a visible
   error rather than silently exporting them.
5. The exporter builds the `policies` object from the table; `canonicalState` stops hard-coding the
   single flag.
6. Test: set two policies in the branch app, export, import on the host, and confirm
   `status.policies` and `policies_sha256` match the host's own `policy-set` result.
7. Do not migrate policies into the 0.1.5 schema and do not change the release wire format.

## Conflicts: the honest mapping is "not yet"

The host's v5 conflicts are **task** conflicts (source device, at, resolution). Android's
`memory_candidates` are alternative **memory** versions awaiting local review; they are not v5 task
conflicts and converting them would invent semantics.

Two options:

- **Recommended**: do not export memory candidates as task conflicts. Export tasks without conflicts
  and document that a conflicted memory becomes a tombstone or a single chosen version on the
  Android side.
- **Later**: add a real task-conflict model on the branch (when two devices edit the same task and
  one resolution is recorded), then export those records. This needs a product decision, not just a
  serializer change.

## Test plan

| Test | Expectation |
| --- | --- |
| two allowlists set on branch | host `policies` has both keys, digest matches |
| tombstone `policy_unset.x` in branch state | host removes `x` after merge |
| unknown policy name in branch state | exporter refuses to write the handoff |
| memory candidate present | exporter does not fabricate a task conflict |
| 0.1.5 app upgraded to branch | schema migrates 17 → 18 without data loss (branch test device) |

## Risks

- schema migration on the branch could conflict with a future 0.1.5 upgrade; keep it branch-only;
- allowlists are security-relevant: exporting `allow_adapter.*` widens what a receiving node permits,
  so the UI must show what will travel;
- a policy that exists only on the phone will not reach the Mac until an export/import happens.
