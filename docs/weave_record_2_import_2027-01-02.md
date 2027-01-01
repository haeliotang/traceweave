# Importing `weave-record/2` containers — design

Status: **design accepted by the project owner on 2027-01-02 and implemented the same day.** Section 13 says what was
built differently and what was not tested. It answers the open points of [issue 3](https://github.com/haeliotang/traceweave/issues/3). Section 12 lists the decisions. Accepting the
design is no independent review.

Sources: `spec/weave-record-2.md` and `spec/error-codes-2.md` of Hyphaweave at
`b8f313a13791b89541ceac30b378e8863ac54d73` (tag `v2.0.0`; "§" below is that text), the version 1 design
([weave_record_import_2026-11-15.md](weave_record_import_2026-11-15.md)), and Koinoweave ADR 0015 (version 2 in
Koinoweave, merged 2027-01-01).

## 1. Goal and limits of the goal

Traceweave takes delivery of `weave-record/2` containers, keeps the received bytes, and says what the pinned
verifier found. As with version 1, an imported record is somebody's statement: it never enters node state, tasks
or memory, grants no right and enrols no device.

Not part of this work: writing version 2 records or seals, deriving rights from grants, converting version 1
containers, an Android screen, fetching time stamps.

## 2. What was measured

On 2027-01-02 on one Mac, with a throw-away program and the Rust 1.94.0 toolchain, outside this repository.

| Question | Result |
|---|---|
| Can one program hold verifiers 1.0.2 and 2.0.0? | Yes, with a renamed dependency. The node compiles with both (`cargo check`). Its lock file gains `hyphaweave-verify` 2.0.0, `ml-dsa` 0.1.3 and `module-lattice` 0.2.7; no locked version changes |
| Does 2.0.0 behave here as its project says? | All 662 public cases: 650 reports identical byte for byte, 12 usage errors as expected; 8 s |
| Does it compile for `aarch64-linux-android`? | `cargo check` passes; no C toolchain crate in the tree. Nothing was run on a phone |
| Does it accept what Koinoweave writes? | Both samples in `fixtures/weave-record-2` of Koinoweave are `valid` with their policy. Verifier 1.0.2 calls them `invalid` |
| What if the publisher has no anchor? | `unverifiable`. Besides `E_IDENTITY_UNTRUSTED` the report has follow-up codes: `E_SIG_ABSENT` for records without signers, `E_DEP_NOT_VALID` for dependent ones. The same codes also have other causes |
| A sender leaves out the recovery event, and a stolen key signs | The thief's record is **`valid`**. With the recovery event as context it is `invalid` (`E_IDENTITY_SUPERSEDED`) |
| One malformed file in the context | The whole run is a usage error; there is no verdict |
| Too much context | Above 256 MiB the run is a usage error. By the code of the verifier, context also uses up the 200,000 units of work of the target, so a good container could become `invalid` (`E_WORK_LIMIT`); this was read, not run |

The sixth row decides most of this design: a single container cannot show that a key was replaced. A node that has
seen the recovery once must use it again.

## 3. Shape

- **Separate commands**: `weave2-import`, `weave2-verify`, `weave2-list`. §1.2 demands it for a program that reads
  both versions. No command looks at the format to choose a verifier, and none tries the other one. The `weave-*`
  commands for version 1 stay as they are, refusal by default included.
- **Separate store**: `<node dir>/weave2/`. Nothing in `<node dir>/weave/` is moved or rewritten.
- **Same crate**: `agent_os/weave_import` gets a module `v2` and a second dependency, renamed
  (`hyphaweave-verify-2`), pinned to the full commit, with a constant `HYPHAWEAVE_2_REV` that a test compares with
  `Cargo.lock`. Intake, storage port, journal, recovery and audit sink are shared; decisions and metadata are not.
- **No rules of our own.** Every code and verdict comes from the verifier. What is added here only refuses more.

One intake rule differs. For version 1 the content of a root `readable/` directory is dropped before
verification. Version 2 forbids unsigned content, so version 2 intake must pass everything on and let the verifier
refuse it (`E_CONTAINER_ENTRY`). Otherwise we would accept a container that is not valid as received.

## 4. Trust: a policy file with every command

`weave2-import --policy FILE` is required. The file is the operator's `weave-policy/1`: anchors (identity and
inception digest, optionally a pinned head), suite states, time-stamp authorities, cutoffs. There is no default, no
built-in anchor and no counterpart of `weave-trust`. The same file works for Koinoweave and for the Hyphaweave
command line.

1. **Time.** `evaluation_time` becomes the later of the file's value and the node's time. A value left in the past
   would switch cutoffs off. If the result is earlier than the last time used in this store, the command refuses,
   unless `--accept-earlier-time true` is given; that is recorded.
2. **No way back to an older policy.** The store records the `version` of every policy used and a digest of the
   policy without its time. A lower version, or the same version with other content, is refused. An old file could
   lack the pin that answers a stolen key. To change trust, the operator raises the number.
3. **Evidence.** The exact bytes given to the verifier are stored with the report.
4. **Pins** belong to the operator (§5.9). The output shows each identity with its head and whether it was pinned.
   No command writes or moves a pin.
5. **After `digest_cutoff`** the verifier takes no context. Without context section 5 cannot hold, so such a policy is
   refused as not supported, not run with less protection.

Not chosen: keeping anchors in the node, as `weave-trust` does. That saves one argument, but verdicts would then depend
on state that nobody looks at, and the node would need commands for anchors, pins, suites and cutoffs.

## 5. Context: what the node has seen before

Every run gets as `--context` all `weave.*` records (identity events, grants, consents, revocations, erasures, seals)
of version 2 containers accepted earlier. Context gives no trust (§4.8); it supplies material. So a recovery that came
in one container counts for the next one, and an old copy of a log cannot hide it.

- **From refused containers** only this is kept as context: identity events and revocations that the verifier called
  `valid`, where the identity of every signer has its root from the policy. Otherwise one bad record added to a
  container would make us forget a genuine recovery. Koinoweave does the same. The container itself stays refused.
- Files are stored once under their digest. Each one was judged well-formed before, so it cannot cause the usage
  error of section 2. A stored file that is missing or changed stops the command.
- **Limits.** If the context is above the verifier's limits the command stops with a message that says so, and stores
  nothing. `E_WORK_LIMIT` while context was given is reported as its own reason. We never retry without context.
- Whoever is anchored can fill these limits. The remedy is to anchor fewer parties, and it is documented, not solved.

What did not arrive is not known: `L_OFFLINE_CONTEXT` is always shown.

## 6. Receiving rules

Judged is the staged copy, as in version 1. The first matching row decides.

| Condition | Decision | Exit |
|---|---|---|
| usage error, limit, policy refused, missing context | nothing stored | 2 |
| verdict `invalid` or `unverifiable` | refused; report, metadata, audit entry and the records of section 5 are kept, the original is not | 1 |
| verdict `valid`, but the container is not `authenticated`, or a report member we need is missing | refused; should not occur | 1 |
| manifest digest already accepted | duplicate, nothing written, except the use of a new policy version | 0 |
| version 2 predecessor not accepted here | refused | 1 |
| another accepted container names the same predecessor | accepted, fork reported | 4 |
| otherwise | accepted | 0 |

**No holding for trust.** Version 1 holds a container when only the trust root is missing. Version 2 has no code set
that means exactly this (section 2), and a guess would store data of unknown senders. The output names each identity
without an anchor; the operator compares it over another channel, adds it to the policy and imports again.

**Predecessor.** Version 2 has no `--previous`; the verifier checks the carried manifest against the link, and we look
up the digest among accepted containers. If the predecessor is a version 1 manifest (`N_PREVIOUS_V1`), the container
starts a chain here and the output says whether that version 1 container is held. We do not require it: that would
force people to import the retired format.

**Duplicates.** The manifest digest does not cover signatures or time stamps. If the bytes differ from the stored
copy, the output says so (`same_manifest_other_files`, compared over all files, so that the zip and the directory form of
one container are the same) and nothing is replaced. Keeping later time stamps of an accepted container is left for a later step.

## 7. What is stored

```text
weave2/context/<hex>.json                       weave.* records, by file digest
weave2/context-lists/<sha256>.json              the context of a run, as a list of those digests
weave2/policies/<sha256>.json                   exact policy bytes of each run
weave2/policy-log/<seq>.json                    which policy was used, in order; the last one counts
weave2/containers/<hex>/original/... | original.zip
weave2/containers/<hex>/traceweave/meta.json
weave2/containers/<hex>/traceweave/runs/<run>.json         policy and context list of a run
weave2/containers/<hex>/traceweave/reports/<rev>/<run>.json   report bytes
weave2/containers/<hex>/traceweave/events/<seq>.json       later judgements, with their audit entry
weave2/rejected/<seq>/traceweave/...            metadata, run and report
weave2/index.json, .journal.json, .txn-*        as in version 1
```

`<hex>` of a container is the SHA-384 part of its manifest digest. `<run>` is a digest over policy and
context list. One transaction at a time, commit point is the audit entry, crash recovery as in
version 1. The audit payload binds decision, verdict, codes, manifest digest, report digest, policy digest and run.
The store stays on this device; handoff and recovery carry only the audit hashes, as today.

## 8. Later judgements

A verdict holds for one policy, one context and one time. Three things are kept apart:

- **At import**: stored, never changed.
- **Reproduction**: `weave2-verify` without `--policy` runs every stored run again with its stored inputs. Other bytes
  are an error (exit 1).
- **Now**: `weave2-verify --policy FILE` judges all accepted containers with today's policy, time and context, stores
  the new report if it differs, and exits 1 if any is not `valid`. Nothing is deleted or moved.

`weave2-list` shows the last judgement with its time and says that it is not a judgement of today. When an import
brings new identity events or revocations, its output recommends `weave2-verify --policy`.

## 9. What the output must say

- `valid` means: signed by keys that the identity logs authorise, as far as the logs are known here, under this policy.
  It does not mean that the content is true. Format and verifier were reviewed by AI only (upstream says so).
- **Records without signers** (`N_CONTAINER_ONLY`) are counted apart. The publisher vouches for them; their
  `actor`, a human for example, is the publisher's statement. In the Koinoweave export sample this is true of every
  record that is not `weave.*`.
- `N_NO_HUMAN_SIGNATURE`, retired keys, ignored revocations, unpinned heads, conflicts and all `limitations` are shown.
- Signatures are `hybrid`. Time stamps are mostly `classical`; the status is shown for each record that has evidence.

## 10. Limits and risks

- Two verifiers of one family are linked in. An error of verifier 2.0.0 is our error; no second implementation runs here.
- A panic of the verifier ends the process, before the commit point. The next command rolls the import back.
- The device limits of version 1 stay (64 MiB, 200,000 entries). Upstream extrapolates up to two minutes for the largest
  allowed work in a compiled verifier; the node lock is held meanwhile. Time and memory on a phone were not measured.
- Judging again costs more with every accepted container.
- A first import has no history: whoever hides a recovery from a new node succeeds, unless the head is pinned.
- Version 1 stays forgeable. Nothing here improves its verdicts.

## 11. Work, tests and acceptance

Separate branch and pull request, after the pull request of `security/pqc-migration` is merged.

1. **Dependency.** Pin, both lock files, `HYPHAWEAVE_2_REV`, feature check, `security/CRYPTO-INVENTORY.json` (two new
   packages; purpose now version 1 and 2), licence and advisory checks. All 662 upstream cases run in CI; cargo already
   fetches them with the pinned commit, so they are not copied.
2. **Judging.** Policy handling, context, decision table. Pure functions, no storage.
3. **Store and commands.** Transactions, fault injection at every commit point, list, verify.
4. **Documents.** Node README, residual risks, migration report, this file with the result.

Tests that must exist, each shown to fail when its check is removed:

- a version 1 container to `weave2-import`, and a version 2 container to `weave-import`, are refused without a second try;
- the two attacks of S-20 rebuilt in version 2 form (undeclared key acting as a person) are never `valid`;
- recovery in container A, then a container of the thief without it: refused; the same when A itself was refused;
- a missing or changed context file, too much context, `digest_cutoff` passed: exit 2, nothing stored;
- older policy, same version with other content, earlier time: refused;
- `readable/` in a directory container: refused;
- duplicate, duplicate with other signatures, fork, missing predecessor, version 1 predecessor;
- a container-only record with a human actor is not counted as signed by a human;
- every stored run is reproduced byte for byte, also after a stop at each commit point;
- both Koinoweave samples are accepted with their policy (Apache-2.0 there; copied with their origin noted).

Done means: these pass, the version 1 tests pass unchanged, `security/check_crypto.py` passes, and what was not tested
is written down.

## 12. Decisions

The project owner decided W1 to W5 on 2027-01-02, all as recommended.

| # | Question | Decided | Not chosen |
|---|---|---|---|
| W1 | Where does trust come from? | a policy file with every command | anchors stored in the node |
| W2 | Publisher not anchored | refuse, import again later; this departs from ruling F5 for version 1 | hold the container until it is trusted |
| W3 | Refused container with a genuine recovery or revocation | keep those signed records as context | keep nothing |
| W4 | Version 2 container that follows a version 1 container not held here | accept, say so | refuse |
| W5 | Later time stamps for an accepted container | report only, for now | store every copy from the start |

W1 to W3 shape the store and are costly to change later. W4 and W5 can be changed at any time.

## 13. What was built

Code: `agent_os/weave_import/src/v2/`, `src/journal.rs` (the transactions of version 1, now shared), and
`agent_os/node/src/weave2.rs`. Both verifiers are linked from their pinned commits.

Differences from the design above, already worked into it where it says what is stored:

- A run is named by its policy and its context list only. The predecessor is no input of the verifier, and the verifier
  commit is in the path of the report, as in version 1.
- A policy of a new version is recorded even when nothing else changes. Otherwise a later command could go back to
  the older one.
- An import whose records would bring the history above the limits of `--context` is refused before it is stored (exit 2).
  The design only stopped the next command, and the store could not have been used again.
- The history alone cannot reach the work limit: signatures that fit into 256 MiB are at most about 124,000 of 200,000
  units. Together with a large container it can.
- An ended grant makes a record `unverifiable` (`E_GRANT_REVOKED`), not `invalid`; the command still ends with exit 1.

**Tested** on one Mac: all 662 public cases of version 2 (650 reports byte for byte, 12 usage errors); every point of
the list in section 11; a stop with `SIGKILL` at each commit point for an accepted import, a refused import and a later
judgement. 35 checks of the import crate were removed or
weakened one at a time in a copy; each time at least one test failed.

**Not tested, or only by reading:**

- three refusals that the pinned verifier gives no occasion for: `valid` without an authenticated manifest, a report
  without a needed member, and a context record that is not well-formed although it was judged before;
- a refused container whose revocation has several signers of whom only some are anchored: the rule asks for all, but no
  sample has this;
- a genuine recovery in a container that fails before its records are judged, for example because of one extra file:
  nothing of it is kept. The report then lists no record, and the operator sees only a refused container;
- time and memory with large containers or a long history, on a phone in particular. For Android only `cargo check` ran;
- the code was written and reviewed by the same AI. No other person or program looked at it.
