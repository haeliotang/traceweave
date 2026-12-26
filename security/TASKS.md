<!--
SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
SPDX-License-Identifier: Apache-2.0
-->

# PQC migration: running task list

Working file for the branch `security/pqc-migration` (base `1ca102d`). Not evidence.

- [x] Phase 0: audit, inventory, threat model (workflow `crypto-audit` started 2026-12-26)
- [x] Phase 1: standards and libraries checked against live sources; policy decided
- [x] Phase 2: crypto capability layer, policy, versioned suites
- [x] Phase 3: identity decoupled from algorithm; rotation, revocation, algorithm-failure recovery
- [x] Phase 4: envelopes, KEK/DEK, backups
- [x] Phase 5: TLS hybrid key exchange; phone sync
- [ ] Phase 6: format versions, vectors, spec revisions
- [ ] Phase 7: supply chain
- [ ] Phase 8: tests, fuzzing, performance
- [ ] Phase 9: CI gates
- [ ] Phase 10: clean-tree verification, final reports

Rules for heavy jobs: one cargo build at a time, `-j4`; stop anything over 4 GB resident; check free disk.

## Work packages (one owner per directory)

- [x] crypto, crypto_jni, portable
- [x] node: keys, state, handoff, commands
- [x] node: TLS, TRPT, HTTP
- [x] sync (Rust)
- [x] agent_os/android (Java)
- [x] core dead code, edge approvals, native TLS group, approval scripts
- [ ] release signing, Python scripts, CI gates, inventory scanner
- [ ] adversarial review and fixes
- [ ] docs, ADR, AGENTS.md, final report

## Must repeat before anything counts as evidence

On 2026-12-26 at 19:07 another session deleted `/tmp/tw-*` by mistake while the work packages ran
(shared build directory, test output, mutation script and its source backup). The repository was
not touched. Results reported by the work packages from about 19:00 on do not count.

- [ ] sync: source holds no mutation; all six mutants again, caught only if the crate compiled and a named test failed
- [ ] every crate: full test suite from a new build directory
- [ ] full `agent_os/tests` and root pytest suites
- [ ] Android arm64 libraries, exported symbols, sizes; debug APKs
- [ ] benchmark and malformed-input runs
