<!--
SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
SPDX-License-Identifier: Apache-2.0
-->

# Track B schema 20 → 21 migration probe (2026-11-14)

Independent, synthetic verification that the branch's `policies` migration runs on a real Android
runtime. It does **not** migrate or touch the frozen 0.1.5 database.

## Why a probe

The frozen app's real database cannot be copied out or modified without root, and the branch must not
read it. Instead, the isolated variant builds a **synthetic schema-20 database** in its own data
directory, opens it through the version-21 `AgentStore`, and checks the result.

## Probe

`MigrationProbe.run(context)` (branch-only):

1. delete the variant's `agent_os.db`;
2. create it, add `migration_probe(marker)` with `schema20`, set `PRAGMA user_version = 20`;
3. instantiate `AgentStore` and call `exportPolicies()`, which forces
   `SQLiteOpenHelper` to run `onUpgrade(20 → 21)`;
4. reopen read-only and verify:
   - `user_version == 21`;
   - the marker row still reads `schema20`;
   - the `policies` table exists.

The activity exposes it through `--ez schema_probe true` and renders the result.

## Device result

Pixel 6a, isolated package `com.inceptless.traceweave.trackb`:

```
PASS schema_migration from=20 to=21 version=21 marker=schema20 policies=true
```

Screenshot: `agent_os/build/trackb-migration-20261114/schema-probe.png` (local).

## What this proves

- the 20 → 21 upgrade path runs on Android and creates the policy table;
- pre-existing rows survive the upgrade;
- the version is bumped to 21.

## What this does not prove

- migrating a **real** 0.1.5 database (data volume, WAL state, encrypted rows);
- downgrade or interrupted-migration behavior;
- that the frozen 0.1.5 app can be upgraded in place and keep its real memories/tasks;
- release signing or release packaging.

The frozen app was not installed over, opened, read or modified during this probe; the variant was
uninstalled afterwards.

## Reproduce

1. Build the isolated variant (`AndroidManifest.trackb.xml`), install it beside 0.1.5;
2. `adb shell am start -n com.inceptless.traceweave.trackb/com.inceptless.traceweave.PortableExportActivity --ez schema_probe true`;
3. read the status text (or screenshot) and uninstall the variant.
