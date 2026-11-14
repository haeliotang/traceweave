<!--
SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
SPDX-License-Identifier: Apache-2.0
-->

# Track B TWPH3 device round-trip (2026-11-14)

Isolated-install acceptance of the Android Track B exporter against the macOS reference node, using
synthetic data only. This is **not** Proof 1 and does not validate the 0.1.5 schema migration.

## Setup

- Pixel 6a (Android 15, API 35), `com.inceptless.traceweave` 0.1.5 installed and **left untouched**.
- Track B variant `com.inceptless.traceweave.trackb` built from
  `agent_os/android/AndroidManifest.trackb.xml` with a throwaway development keystore:
  - version `trackb-0.1`, one exported activity
    (`com.inceptless.traceweave.PortableExportActivity`);
  - no providers, services, receivers, shared permissions or custom authorities;
  - separate UID, separate app data, separate Keystore namespace (the alias is per-app).
- macOS reference node built from `main`, receiving `trust` for the variant's device SPKI.

## Export

The activity was started with a synthetic-memory extra (test scaffolding on the branch):

```
adb shell am start -n com.inceptless.traceweave.trackb/com.inceptless.traceweave.PortableExportActivity \
  --es synthetic_memory "synthetic twph3 roundtrip"
```

With passphrase `synthetic-passphrase-123`, the app reported:

```
PASS portable_export mode=sealed file=traceweave-portable-1794677451318.twph bytes=368 memories=1
state_sha256=c2071b3b4aa73178949decee65446a983f6eee7bfd63c07654591e0eaf24ba9a
signed_at=1794677451318
fingerprint=456b7c5b348954661da1f2ac060dd3ae50be7aed271ebea4c38d2ef6302f8b99
```

## Import on macOS

`preview-import` before importing:

```
signed True signer pixel-trackb status active new_memories ['synthetic-1']
```

`import-sealed`:

```
memories_merged 1, tasks_added 0, signed_at 1794677451318,
device_fingerprint 456b7c5b348954661da1f2ac060dd3ae50be7aed271ebea4c38d2ef6302f8b99
```

`show` afterwards: `memories 1`, `state_sha256 065a862b6947a8c4…`.

## Revocation

The node revoked `pixel-trackb` at `1794677475689`. A second export (restarting the activity, new
`signed_at=1794677493140`, 367 bytes) was then pulled:

```
preview: signer_status revoked, signer_would_be_refused True
import-sealed: error: handoff device is revoked at 1794677475689: pixel-trackb
```

This is the real-device form of the time-aware revocation rule: pre-revocation history stays
readable, post-revocation records are refused.

## Cleanup

- `adb uninstall com.inceptless.traceweave.trackb` succeeded;
- `com.inceptless.traceweave` remains at `versionName=0.1.5`;
- no 0.1.5 data was read, migrated or modified.

## What this proves

- TWPH3 (Argon2id + AES-GCM, header as AAD) is produced by the branch Android app and accepted by
  the Rust node;
- the embedded device key verifies, and the node can enroll it as a named device;
- synthetic memory content arrives (`synthetic-1`);
- revocation at a recorded timestamp refuses later exports while the earlier import remains.

## What this does not prove

- schema 20 → 21 migration: the variant installed fresh, so no frozen 0.1.5 database was migrated;
- release signing identity: the APK used a throwaway key, not the 0.1.5 key;
- APK size/KDF timing on a release build;
- Proof 1 (Android ↔ Android) or any production readiness.

## Reproduce

1. Build the variant:
   `python3 agent_os/scripts/build_android.py --manifest agent_os/android/AndroidManifest.trackb.xml --android-jar … --build-tools … --keystore … --key-alias … --extra-classpath … --extra-dex …`
2. Install side by side, launch with the synthetic extra, enter the passphrase, export.
3. Pull the file, extract the SPKI from the `TWPH3` header, `trust` it, `preview-import`, `import-sealed`.
4. To test revocation: `revoke --at <now>`, re-export, expect refusal.
