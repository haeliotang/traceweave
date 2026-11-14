# Android conflict and policy export plan (G2)

Status: policy export is implemented on `trackb/production-export` (commits `f0cebce`,
`abc2467`), including a minimal policy editor. The conflict decision is made and a canonical task
conflict has passed a device round-trip; see [the conflict model](conflict_model_2026-11-14.md).
Conflict creation is still test scaffolding, not a product workflow. The frozen 0.1.5 database and wire format stay untouched.

## What the host accepts

`SubstrateState` v5 carries a boolean `policies` map and per-task `conflicts`. The node merges
policies with true-wins plus `policy_unset.*` tombstones, and treats task conflicts as canonical
records with source device and timestamps.

The current branch exporter already emits exactly one policy:

```json
"policies": {"strict_synthesis": true}
```

## Policies: implemented on the branch

1. Added a `policies` table on the branch (`DATABASE_VERSION` 20 → 21, branch only):
   `name TEXT PRIMARY KEY, value INTEGER NOT NULL, updated_at INTEGER NOT NULL`.
2. The `strict_synthesis` checkbox still overrides the table entry to `true` for that name; other
   policies come straight from the table.
3. Added a minimal editor to the export screen: name + value fields and a Save button for
   `require_signed_adapters`, `strict_synthesis`, `allow_model.<model>`, `allow_adapter.<id>`,
   `deny_adapter.<id>`.
4. Validate names with the same rules as the node (`policy-set`), reject unknown keys with a visible
   error rather than silently exporting them.
5. `AgentStore.exportPolicies()` reads the table and `canonicalState` emits the merged map; the
   branch build was verified with BouncyCastle (`agent-os.apk` 2,085,895 bytes, throwaway key).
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
