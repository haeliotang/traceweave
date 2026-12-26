<!--
SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
SPDX-License-Identifier: Apache-2.0
-->

# Verification report

Tested: commit `5ea1243489e822037d543405d8953b6b8536f9bf`, branch `security/pqc-migration`, on
2026-12-27, in a new checkout with new build folders. The working tree was unchanged afterwards.
Later commits on this branch that touch only `security/VERIFICATION-REPORT.md` and
`security/TASKS.md` were not tested again.

One computer: Apple M1 Pro, macOS 27.3, Rust 1.94.0 (official toolchain, no compiler cache), Python
3.14.0, OpenJDK 17.0.16, Android NDK 26.3.11579264, build tools 35.0.0, OpenSSL 3.6.2 for the Edge
channel tests. Downloaded packages came from the local cargo cache, checked against the lock files.

**Overall: PARTIALLY ESTABLISHED.** The design works in code and in tests on one computer. No phone,
no GitHub Actions run and no Linux computer has confirmed it, and some protection needs a key or a
decision that only the maintainer has.

This is not a FIPS validation and not an independent audit. All reviewers were automated agents.
Nothing here claims resistance to every attack.

## Results

| Check | Result |
| --- | --- |
| Inventory against code, `security/check_crypto.py` | 420 uses, 65 packages, 0 problems; its 31 tests pass |
| Secrets, gitleaks: files and full history | none found |
| Licences, `reuse lint`; dependencies, cargo-deny on 8 lock files | pass |
| `crypto`, with all features and 20 times the usual malformed inputs | 99 passed |
| `crypto_jni` | 1 passed |
| Release signing with temporary keys | 13 passed |
| `core` | 92 passed |
| `sync` | 36 passed, 1 not run |
| `portable` | 51 passed, 2 not run (they write the fixtures) |
| `node` | 164 passed, 5 not run |
| Three node demonstrations: continuity, HTTP, recovery | pass |
| `weave_import`, with format, lint, feature and Android target checks | 15 passed, 3 not run |
| `node` with faults injected in the import | 5 passed |
| `zk_alignment`, release build | 19 passed |
| Android library for arm64, debug APKs, `agent_os/tests` | built; 180 run, 2 of them skipped here and run under release signing |
| Edge tests that CI must not skip | 33 passed |
| Encrypted archives | 33 passed |
| Root test suite | 634 passed, 3 skipped |

The counts add up the runs; `crypto` runs some tests more than once with other features.

Earlier runs from a clean checkout failed, and that was their use. They found a test file that
`.gitignore` had hidden, a wrong error for keys in an old encoding, and a secret-scan exception that
did not hold for directory scans. All three are fixed in the tested commit.

For the last two rounds of fixes, 13 defects were put back one at a time. A named test failed each
time.

## Not run

- **No phone and no emulator.** The Android code was built, and its storage, archive and session code
  ran on a desktop Java machine with stand-ins for Android classes and for the Keystore. Upgrade of a
  real database, real Keystore keys, pairing and sync between two phones: not tested.
- **GitHub Actions** has not run this branch. The workflow is changed, but only its steps were run here.
- **Linux**: no build and no test, also not with a real Secret Service.
- **macOS Keychain and key agent**: not part of the run above.
- **Two computers over a network.** Node tests use the loopback interface.
- **The whole Edge participant program** with the new channel. Only the channel code was tested.
- The full zero-knowledge proof with 16 nodes (about 20 GB of memory).
- Skipped for missing input: 5 J1 tests in `node` and 3 tests in `weave_import` without the sample
  files, one discovery test that needs multicast, and three root tests (physical modules, raw ledgers,
  a built Android SDK).
- Performance on a phone. The numbers in `PQC-MIGRATION-REPORT.md` were measured before the last fixes,
  on the same computer.
- Side channels were not measured.

## Gates

| Gate | Status | Reason |
| --- | --- | --- |
| G0 audit and threat model | VERIFIED | 120 findings, each checked by a second reader, with their status; inventory checked by a program |
| G1 primitives, dependencies, policy | VERIFIED | published standards only; ML-DSA compared with a second implementation; versions pinned. SLH-DSA has no audit and is only an additional requirement |
| G2 agility and key lifecycle | PARTIAL | The identity key can move to a stronger suite, tested from end to end. Device, release and approval keys have one suite, and an old suite cannot be switched off while a log contains it |
| G3 key establishment and communication | PARTIAL | Node and phone channels are hybrid and tested on one computer. The Edge participant program was not built with the new channel; the base OT inside its computation is classical |
| G4 identity and signatures | PARTIAL | Hybrid for identity, devices, handoffs, audit segments, policies and approvals. The release key does not exist yet; the APK signature is classical by decision of the platform |
| G5 protocol, data and history | PARTIAL | Old formats are read by `migrate` and tested with old files; old specifications keep their text, with a note that they are retired. The upgrade of a phone database ran only on a desktop; the owner's real backups are not migrated |
| G6 adversarial verification | VERIFIED | malformed input, replay, downgrade, stolen key and rollback tests; five rounds of review whose confirmed findings are fixed or stated. Internal and automated; nobody has reviewed the last fixes again |
| G7 platforms, languages, performance | PARTIAL | Rust, Java, C and Python on one Mac; no phone, no Linux |
| G8 supply chain and CI | PARTIAL | Pinned versions, licence, advisory, secret and inventory checks pass here; the workflow has not run on GitHub; releases are not signed yet |
| G9 clean reproduction and final audit | VERIFIED | on one computer, by the author of the change; see the table above |

## What the maintainer has to provide

1. Permission to push the branch, so that CI runs.
2. Two phones for upgrade, pairing and sync.
3. A release signing key, made and kept offline (`docs/agent_os_release_process.md`).
4. The migration of the real signing backup from `TFEDGE01` to `TFEDGE02`.

## Repeat it

In a new checkout of the tested commit, with the official Rust 1.94.0 first on `PATH`:

```bash
python3 security/check_crypto.py
gitleaks dir --redact --config .gitleaks.toml . && gitleaks git --redact --config .gitleaks.toml .
scripts/ci/cargo_deny_all.sh
(cd agent_os/crypto && cargo test --locked && cargo test --locked --features tls,rng-fault-injection)
(cd agent_os/crypto && TRACEWEAVE_FUZZ_ROUNDS=20 cargo test --locked --features tls --test malformed)
for d in crypto_jni sync portable node; do (cd agent_os/$d && cargo test --locked); done
(cd agent_os/node && cargo test --locked --features weave-fault-injection --test weave_faults)
(cd native/zk_alignment && cargo test --locked --release -- --test-threads=2)
python3 -m pytest -q -rs
```

The Android, Edge and release steps are in `.github/workflows/agent-os-android.yml`.
