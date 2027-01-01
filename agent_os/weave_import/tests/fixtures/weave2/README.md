<!-- SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com> -->
<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->

# `weave-record/2` containers for the receiving tests

Made by `generate.py` with the vector tools of Hyphaweave 2.0.0 (commit
`b8f313a13791b89541ceac30b378e8863ac54d73`, `tools/v2`). Running it again gives the same bytes. All keys are public test keys
derived from published names; never use them. `policy.json` anchors `alice` and `bob`; `pins.json` has the names
of the test identities. `SHA256SUMS` lists every generated file.

| Container | What it is |
|---|---|
| `first`, `second`, `second-fork` | a chain of `alice`, and a second successor of `first` |
| `second.zip` | `second` in zip form |
| `first-stamped` | `first` with a time stamp added later: same manifest, other files |
| `after-v1` | continues the version 1 container `l0-minimal` of `../hyphaweave-7353a1f` |
| `thief` | signed with keys that a thief of `alice`'s control key put into her log |
| `recovery`, `recovery-spoiled` | carry `alice`'s recovery; the second also has a record with a broken signature |
| `s20-*` | the two attacks of advisory S-20 in version 2 form: undeclared keys act as a person |
| `container-only-human` | a record with a human actor and no signature of its own |
| `granted`, `revoked`, `revoked-spoiled` | work of an agent under a grant, and the revocation of that grant |
| `agent-log-spoiled` | refused; has valid events of an identity whose root is a grant, not the policy |
| `erased` | a placeholder for an erased record, with the proof |
