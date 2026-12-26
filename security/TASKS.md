<!--
SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
SPDX-License-Identifier: Apache-2.0
-->

# PQC migration: running task list

Working file for the branch `security/pqc-migration` (base `1ca102d`). Not evidence.

- [ ] Phase 0: audit, inventory, threat model (workflow `crypto-audit` started 2026-12-26)
- [ ] Phase 1: standards and libraries checked against live sources; policy decided
- [ ] Phase 2: crypto capability layer, policy, versioned suites
- [ ] Phase 3: identity decoupled from algorithm; rotation, revocation, algorithm-failure recovery
- [ ] Phase 4: envelopes, KEK/DEK, backups
- [ ] Phase 5: TLS hybrid key exchange; phone sync
- [ ] Phase 6: format versions, vectors, spec revisions
- [ ] Phase 7: supply chain
- [ ] Phase 8: tests, fuzzing, performance
- [ ] Phase 9: CI gates
- [ ] Phase 10: clean-tree verification, final reports

Rules for heavy jobs: one cargo build at a time, `-j4`; stop anything over 4 GB resident; check free disk.
