# Importing `weave-record/1` containers (J1b) — design

> **Format retired (2027-01-01).** The verifier described here can report forged `weave-record/1`
> containers as `valid` (Hyphaweave S-01, S-19, S-20). New imports and promotions need
> `--accept-retired-format true`; stored containers stay readable. Where this document says that `valid` is
> bound to the keys this node trusts, S-20 disproves it. The rest describes the design of 2026-11-15. Current
> behaviour: [node README](../agent_os/node/README.md).

Status: implemented on branch `j1b/weave-record-import` (not merged). Scope: the Traceweave
side of the J1 round trip of the `weave-record/1` v0.1 decision draft (§10): Koinoweave exports,
Traceweave takes delivery of the bytes unchanged and can verify them. Traceweave writes no
verifier of its own; it embeds the Hyphaweave H1 Rust verifier.

Rulings applied: F1 甲, F2 甲, F3 乙 (founder, 2026-11-15); F4 甲, F5 (invalid 甲, unverifiable 乙),
F6 (甲, 甲, 甲), F7 甲, F8 甲 as recommended (may be overturned); F9 out of scope. Revision 1
(decision 2026-11-15 #12, K1–K4) narrows F5 乙, fixes the root `readable` entry and the
`lstat`/`open` race, and binds the audit payload to the report.

## 1. Where it lives (F1 甲)

- `agent_os/weave_import/` — new pure-Rust library crate `traceweave-weave-import`,
  `AGPL-3.0-or-later` (it exists so Traceweave can run; the contract is Hyphaweave's and is
  already Apache-2.0). No Android, JNI, SQLite, transport, async runtime or network dependency;
  `#![forbid(unsafe_code)]`; `std::net` is not used.
- `agent_os/node/src/weave.rs` — the node's `weave-*` commands. `main.rs` changes by ten added
  and two removed lines: `mod weave;`, and a dispatch before the existing command table so the
  commands can print a JSON result **and** exit non-zero; plus one unrelated line in the
  existing `hex_decode` (`text.len() % 2 != 0` becomes `!text.len().is_multiple_of(2)`),
  because raising `rust-version` to 1.87 makes clippy's `manual_is_multiple_of` fire there and
  the node's warning count must not grow.
- Track A (Android app) is untouched; the crate is only `cargo check`ed for
  `aarch64-linux-android`. A later Android host supplies its own storage port and a JNI shell.

## 2. Embedding H1 and pinning it (F2 甲)

- Git dependency on `https://github.com/haeliotang/hyphaweave`, `rev` =
  `7353a1fa3a38a01b28ea92abecd0821ce3043679` (tag `v1.0.2`; `agent_os/weave_import/Cargo.toml`), default
  features only. `Cargo.lock` of the crate and of the node are committed; CI and local runs use
  `--locked`.
- Pinning the commit does not pin H1's tested dependency versions: Traceweave's lock resolves
  them again. The crate's `Cargo.lock` was seeded from H1's own `verifiers/rust/Cargo.lock` at
  that commit, so every package of H1's tree has H1's version (0 mismatches). In the node lock,
  `crypto-common` was moved to H1's 0.1.6 with `cargo update --precise`. Six packages of H1's
  tree keep other versions there: `generic-array` stays at the node's 0.14.7, because 0.14.9
  deprecates `GenericArray::from_slice`, which the node calls seven times (new warnings);
  `rand_core 0.6.4`, `getrandom 0.2.17` / `0.4.3`, `wasi` and `r-efi` are not in H1's lock at
  all: the node's own `aes-gcm`/`p256` features switch on `crypto-common`'s optional
  `rand_core` path, which H1 never enables. They cannot be aligned without changing the node's
  dependencies or code.
- `HYPHAWEAVE_REV` (`src/lib.rs`) is the commit Traceweave records in every metadata file and
  in every report path, because H1's report says only `verifier.version` (`"0.1.0"` up to 49dcb71, `"1.0.0"` at v1.0.0, `"1.0.1"` at v1.0.1, `"1.0.2"` from v1.0.2).
  `tests/pin.rs` asserts it equals the commit in `Cargo.lock` and in `Cargo.toml`.
- Besides H1 and `serde_json`, the crate depends (Unix only) on `libc` for the open flags and on
  `nix` (features `fs` only) for a safe `fcntl`, so that the FIFO-proof open (§3) needs no
  `unsafe`. Both are pure Rust (no `cc`, no `*-sys`); `libc` was already in H1's tree.
- `rust-version`: H1 declares 1.88 (since 49dcb71, still so at v1.0.2; it declared 1.87 at a5f5de7), so the crate and
  the node declare 1.88 (the node said 1.85 before J1b; `agent_os/portable` keeps 1.85, it does
  not depend on H1).
- `scripts/check_features.sh` (CI) asserts with `cargo tree -e features -i hyphaweave-verify`
  that `test-hooks` is enabled neither in the crate nor in the node, and that the node's default
  build has no `fault-injection`; each check has a positive control that enables the feature on
  purpose and must see it.
- **Upgrading H1** (for example after the S2 follow-up): one commit that changes the `rev`
  in `Cargo.toml`, `HYPHAWEAVE_REV`, and both lock files (`cargo update -p hyphaweave-verify`,
  then re-align H1's tree), then re-run the gates. Old reports are never deleted or rewritten:
  reports live under `traceweave/reports/<rev>/`, so `weave-verify` with the new build stores a
  new report next to the old one and records an audit entry.
- **Pin history.**
  - `a5f5de7456b632eaaf9fb679a18476f98565c13c`: the J1b pin (2026-11-15).
  - `49dcb71428f56520bf0d4e059da1946ca7221c73`: the pin of J1-WRAP. Changes: `rev`,
    `HYPHAWEAVE_REV`, both lock files (`cargo update -p hyphaweave-verify`), `rust-version`
    1.87 to 1.88 in the crate and the node, and the vector snapshot directory renamed
    `tests/fixtures/hyphaweave-49dcb71` (its 48 files are byte-identical to upstream at
    49dcb71; `SHA256SUMS` unchanged). Import behaviour is unchanged. Checked at the new pin: a node
    built at the old pin keeps its stored reports, and `weave-verify` from a node built at the new
    pin reproduces them (the report bytes are identical); see `agent_os/weave_import/scripts/check_pin_upgrade.sh`.
  - `0a417e33487594ccd460faa7f6a2e56c89576a48` (tag `v1.0.0`, `weave-record/1` version 1.0): the pin of
    TW-V1. Changes: `rev`, `HYPHAWEAVE_REV`, both lock files (`cargo update -p hyphaweave-verify`),
    and the vector snapshot directory renamed `tests/fixtures/hyphaweave-0a417e3` (its 48 files are
    byte-identical to upstream at v1.0.0; `SHA256SUMS` unchanged). `rust-version` stays 1.88.
    `curve25519-dalek` moves 4.1.3 to 5.1.0 in both locks (RUSTSEC-2026-0620; `fiat-crypto` 0.2.9
    drops out). What the v1.0.0 `CHANGELOG` changes for an importer: the verifier packages are
    version 1.0.0, so `verifier.version` in a report is `"1.0.0"` (it was `"0.1.0"`); the rules
    settled for version 1.0 (renewal-chain order, grant rotation reach, the container context of
    §0.2, usage errors of the `vectors` target) change no expectation of the 897 main vectors or of
    the 202 frozen vectors, and the 11 container vectors this crate copies are byte-identical.
    Import behaviour and every verdict and code the tests assert are unchanged; no assertion was
    edited. Checked at the new pin: a node built at the old pin keeps its stored reports, and
    `weave-verify` from a node built at the new pin reproduces them; the new reports differ from
    the old ones only in the line `verifier.version`, which `check_pin_upgrade.sh` now allows
    explicitly (`OLD_VERIFIER_VERSION=0.1.0 NEW_VERIFIER_VERSION=1.0.0`) instead of requiring
    byte identity.
    The span from 49dcb71 to 0a417e3 also holds two earlier sections of the Hyphaweave
    `CHANGELOG`, S6 and B6, which the list above does not cover. B6 is the `curve25519-dalek`
    move already named (verdicts byte-identical on the 897 main vectors, the 202 frozen vectors
    and 4 000 containers of the S5 corpora). S6 (the three-valued ladder, §5.3, §9.3, §9.5,
    §11.3, §11.5) is a wire-visible change that reaches this crate's path: a key revocation that
    is possibly valid makes the signatures it may cover undecided, so a manifest signature entry
    in that position is `unverified` with `E_KEY_UNKNOWN` (§11.3), and a supplied previous
    manifest's entry breaks the link with `E_MANIFEST_CHAIN` (§11.5). These are the codes the
    import chain and the held and accepted outcomes read. The `CHANGELOG` states that of the
    4 500 containers of the six S5 review corpora, 32 change their outcome, and S6 adds two
    container vectors, `container/manifest-signer-possible-revocation` and
    `container/previous-link-possible-revocation`; it changes no expectation of the 872 main
    vectors that existed before it. Effect on an importer: for the public vectors and the J1
    samples this crate copies, nothing changes, which the tests and `check_pin_upgrade.sh`
    confirm. A stored container whose manifest signer or previous-manifest link is touched by a
    possibly valid revocation may be judged differently at the new pin; `weave-verify` then
    reports `reproduced:false` for it and says so, it does not hide the change. The two S6
    container vectors are not copied into the snapshot (out of TW-V1 scope; recorded as a
    candidate).
  - `7748caf40757b5ceec3d821cf0986b67e58e2e46` (tag `v1.0.1`, `weave-record/1` version 1.0
    unchanged): the pin of TW-V101. Changes: `rev` and `version = "1.0.1"` in
    `Cargo.toml`, `HYPHAWEAVE_REV`, both lock files (`cargo update -p hyphaweave-verify`; H1's
    own lock moves only its two package versions, so no other locked package changes and
    `curve25519-dalek` stays 5.1.0), and the vector snapshot directory renamed
    `tests/fixtures/hyphaweave-7748caf` (its 48 files are byte-identical to upstream at v1.0.1;
    `SHA256SUMS` unchanged). `rust-version` stays 1.88. The span 0a417e3 to 7748caf holds one
    section of the Hyphaweave `CHANGELOG`, v1.0.1, a fix of both reference verifiers; the
    specification text, the error-code registry, `report_version` and the frozen vectors do not
    change, and no expectation of the 939 main vectors of 1.0.0 or of the 202 frozen vectors
    changes. Its five fixes, and what each means for an importer:
    - A `kind` claim on a `refs[]` entry resolved to `erased` is no longer checked (§6.3). 1.0.0
      reported the referencing record `invalid` with `E_REF_KIND_MISMATCH`, or, when the record
      became valid only in a later pass, produced no report at all (H1 panicked, "a pass lost a
      positive fact"; this crate calls H1 in process and does not catch a panic, so such an
      import ended the process). 1.0.1 reports the record valid unless another check fails.
    - A `labels.consent` reference resolved to `erased` (§8.6) is no longer
      `E_REF_KIND_MISMATCH`: the record carries `N_CONSENT_UNRESOLVED` and its verdict does
      not change. Same 1.0.0 failure modes as the item above.
    - A placeholder whose `attestation` claims a kind other than `weave.erasure` now makes the
      container invalid (container error `E_REF_KIND_MISMATCH`; the placeholder stays
      `erased`). Such a container was valid at 1.0.0.
    - The `kind` claims on `actor.grant`, on an erasure's `basis`, on a grant's `evidence` and
      on a consent's `data_subject` are now checked like a `refs[]` claim: a contradiction with
      a valid target is `E_REF_KIND_MISMATCH`, a target only possibly valid gives
      `E_DEPENDENCY_UNDECIDED`, and a record whose authorisation rests on such a grant follows
      (§5.4, §10.2).
    - The Rust verifier rejects a kind name without a dot (§7.1), for example `example-note`,
      wherever a kind name is read (for an envelope `kind`, `E_ENV_KIND_SYNTAX`); the Python
      verifier already did. Traceweave reads kind names only from H1's report.
    Effect on an importer: the import decision follows the verdict as before (`invalid` is
    rejected; `unverifiable` for anything other than a missing trust root is rejected; only a
    missing trust root is held). For the public vectors this crate copies and for the J1
    samples, every verdict and code the tests assert is unchanged and no assertion was edited.
    A stored container that has one of these inputs may be judged differently at the new pin;
    `weave-verify` then reports `reproduced:false` for it, as for S6 above. The verifier
    packages are version 1.0.1, so `verifier.version` in a report is `"1.0.1"`; the main corpus
    grows from 939 to 959 cases, of which this crate copies none of the 20 new ones (no test
    here pins a main-vector count). Checked at the new pin: a node
    built at the old pin keeps its stored reports, and `weave-verify` from a node built at the
    new pin reproduces them; the new reports differ from the old ones only in the line
    `verifier.version` (`check_pin_upgrade.sh` with `OLD_VERIFIER_VERSION=1.0.0
    NEW_VERIFIER_VERSION=1.0.1`).
  - `7353a1fa3a38a01b28ea92abecd0821ce3043679` (tag `v1.0.2`, `weave-record/1` version 1.0
    unchanged): the current pin (TW-V102). Changes: `rev` and `version = "1.0.2"` in
    `Cargo.toml`, `HYPHAWEAVE_REV`, both lock files (`cargo update -p hyphaweave-verify`; H1's
    own lock moves only its two package versions, so no other locked package changes and
    `curve25519-dalek` stays 5.1.0), and the vector snapshot directory renamed
    `tests/fixtures/hyphaweave-7353a1f` (its 48 files are byte-identical to upstream at v1.0.2;
    `SHA256SUMS` unchanged). `rust-version` stays 1.88. The span 7748caf to 7353a1f holds one
    section of the Hyphaweave `CHANGELOG`, v1.0.2, a fix of both reference verifiers; the
    specification text, the error-code registry, `report_version` and the frozen vectors do not
    change, and no expectation of the 959 main vectors of 1.0.1 or of the 202 frozen vectors
    changes. It concerns only an input whose verification context holds one record both as a
    `weave.erased` placeholder (in the container) and live (in the keyset, or also in the
    container, which is `E_ERASE_CONTRADICTION`). Its items, and what each means for an
    importer:
    - A reference to such a record now resolves to `erased`, not `found` (§10.1, Q34 of the
      Hyphaweave open questions). 1.0.1 tried the live copy first; where a check made against
      that copy failed in a later pass than the one that first saw the reference as `erased`,
      H1 panicked ("a pass lost a positive fact") and produced no report. This crate calls H1
      in process and does not catch a panic, so such an import or re-verification
      ended the process. At 1.0.2 such inputs get a report and so an import decision.
    - Negative reads through such a reference are no longer made: a `kind` claim is not
      checked, a `derived_from` reference adds `N_LABEL_PROPAGATION_UNCHECKED` and a
      `labels.consent` reference `N_CONSENT_UNRESOLVED` (neither notice changes a verdict).
    - Positive reads through such a reference find no valid target: an `actor.grant` naming
      it gives `unverifiable` `E_GRANT_UNRESOLVED` (1.0.1: valid), a consent withdrawal whose
      `revokes` names it `invalid` `E_CONSENT_REVOKE_REF` (1.0.1: valid); an erasure `basis`
      and a grant withdrawal follow the same rule. When the erased record is a
      `weave.key.revoked` carried by the keyset, a contradicting `kind` claim moves from
      `invalid` `E_REF_KIND_MISMATCH` to valid, and an `actor.grant` naming the revocation
      from `invalid` `E_GRANT_GRANTER` to `unverifiable` `E_GRANT_UNRESOLVED`.
    - A placeholder's `attestation` reference without a `kind` member is valid: no change of
      behaviour, now pinned by a vector.
    Effect on an importer: this crate has no reference resolution of its own; it takes every
    verdict and code from H1 and decides on them as before (`invalid` is rejected;
    `unverifiable` for anything other than a missing trust root is rejected; only a missing
    trust root is held). Its keyset holds only `weave.key.declared` records of key type
    `human` or `organization`, the only records `weave-trust` stores (a stored predecessor
    passed as `previous` adds only its manifest and signature file to the context, not its
    records), so the keyset half of
    the inputs above can arise only when a container erases one of those trusted declarations;
    a grant, a consent or a `weave.key.revoked` live in this crate's keyset cannot occur, so
    the positive-read and rung changes above reach it only through a container that holds the
    live record next to its own placeholder, which is `invalid` (`E_ERASE_CONTRADICTION`) and
    rejected at both pins whenever 1.0.1 produced a report. For the public vectors this crate
    copies and for the J1 samples, every verdict and code the tests assert is unchanged and no
    assertion was edited. A stored container that has one of these inputs may be judged
    differently at the new pin; `weave-verify` then reports `reproduced:false` for it, as for
    v1.0.1 above. The verifier packages are version 1.0.2, so `verifier.version` in a report
    is `"1.0.2"`; the main corpus grows from 959 to 974 cases (all 15 new ones erasure
    vectors), of which this crate copies none (no test here pins a main-vector count). Checked
    at the new pin: a node built at the old pin keeps its stored reports, and `weave-verify`
    from a node built at the new pin reproduces them; the new reports differ from the old ones
    only in the line `verifier.version` (`check_pin_upgrade.sh` with
    `OLD_VERIFIER_VERSION=1.0.1 NEW_VERIFIER_VERSION=1.0.2`).

## 3. What is stored, byte for byte (§11.11, D4)

- **Zip form**: the zip is read into memory once (bounded), written to the staging area as
  `original.zip`, verified from that staged file with `ContainerInput::Zip`, and kept whole
  (`readable/` included). It is never extracted.
- **Directory form**: the tree is read once into memory by `intake::read_directory`
  (`src/intake.rs`): ordinary files and directories only; a symbolic link anywhere (including the
  root), a FIFO, socket or device, or a non-UTF-8 name is a usage error naming the path. Every
  file (and the zip, and a `weave-trust` declaration: the three share `open_checked`) is opened
  with `O_NONBLOCK | O_NOFOLLOW`; `fstat` must then show a regular file with the device and
  inode `lstat` saw, and only then is `O_NONBLOCK` cleared and the file read (bounded). A FIFO
  swapped in between the `lstat` and the `open` therefore opens at once and is refused as
  "changed while being read"; it can no longer block the import while the node lock is held
  (review 甲 medium-3). The bytes are written into the staging directory as `original/…`, empty
  directories included (an empty `blobs/` changes the verdict), and H1 verifies **that staged
  directory** with `ContainerInput::Directory`. What is verified is what is kept; the operator's
  path is never verified separately.
- `readable` at the root of a directory container (F8 甲, revision 1 K2):
  - a **directory**: its content is neither read nor stored, but an **empty** `readable/` is
    created in the staged copy. H1 never reads inside it either, so the report on the staged
    copy is byte-identical to H1's report on what was received, `N_READABLE_PRESENT` included,
    and re-verification reproduces it. The metadata records `readable_present_not_stored`.
    Consequence of F8: the stored original is the received container minus the content of
    `readable/`; it is not a byte-for-byte copy of the whole received tree, only of every entry
    that verification depends on (§11.8: `readable/` takes no part in verification);
  - **not a directory**: not skipped; it is an ordinary entry. A regular file is staged like
    any other file, H1 reports `E_CONTAINER_ENTRY` (§11.1), and the container is rejected. A
    symbolic link (dangling or not), FIFO, socket or device is a usage error like anywhere else
    in a container (nothing stored; a FIFO is never opened). Before revision 1 the name alone
    was skipped, so such a container was accepted although H1 judges what was received
    `invalid` (review 甲 medium-1/2, 乙 M1).
  - The zip form is unaffected: it is stored whole and H1 reads `readable/` entries there as
    the spec says.
- `ContainerInput::Files` is used only by the in-memory test double and the in-process byte-flip
  gate. `Files` has no notion of empty directories or links; `tests/protocol.rs` and
  `tests/j1.rs` show that `Directory` and `Files` give byte-identical reports on the vectors and
  on both J1 samples.
- The local keyset bytes used for a verification are copied into the bundle
  (`traceweave/keyset/<sha256>.json`), and the verification context (keyset file names in H1
  order, and the manifest digest of the stored predecessor passed as `previous`) is stored as
  `traceweave/contexts/<context-id>.json`, so a later re-verification has exactly the same
  inputs.
- Storage port: `src/port.rs`, `WeavePort` — the adapter stores bytes and returns them; it
  cannot reinterpret them (same contract as `agent_os/portable/src/ports.rs`). `FsPort` is the
  filesystem adapter (node: `<node dir>/weave/`); `MemoryPort` is the test double. The decision
  step writes nothing; the protocol in `src/store.rs` does all writes through the port.
- Device cap: 64 MiB per received container (`DEVICE_MAX_CONTAINER_BYTES`; the zip bytes, or the
  sum of a directory's files) and 200,000 entries. Beyond it the import is refused as a usage
  error before anything is stored. §13 allows 1 GiB; H1 needs a zip in memory, and a phone-class
  host should not try. A Koinoweave export splits every 5000 records by default, far below it.

Layout under `<node dir>/weave/` (received bytes only under `original/` or in `original.zip`):

```text
keyset/<sha256>.json                     local trust roots (weave-trust)
trust-log/<seq>.json                     one record per weave-trust
containers/<hex>/original/... | original.zip
containers/<hex>/traceweave/meta.json    Traceweave metadata (written once)
containers/<hex>/traceweave/contexts/<context-id>.json
containers/<hex>/traceweave/reports/<h1 rev>/<context-id>.json   H1 report bytes
containers/<hex>/traceweave/keyset/<sha256>.json
containers/<hex>/traceweave/events/<seq>.json                     promotion, new-rev report
pending/<hex>/...                        held for trust (same shape)
superseded/<seq>/...                     a held bundle superseded by the valid container
                                         accepted at audit <seq> (marker:
                                         traceweave/superseded.json)
rejected/<seq>/traceweave/...            rejected: metadata and report, no original
aborted/<seq>.json                       only if a committed transaction could not finish
index.json                               derived listing, rebuilt from the above
.journal.json, .txn-<op>.partial/        the one in-flight transaction
```

`<hex>` is the manifest digest without `sha256:`.

## 4. Reports, metadata and display

- Every verification stores `report_json::to_bytes` exactly, at
  `traceweave/reports/<HYPHAWEAVE_REV>/<context-id>.json`. Files are only added, never
  replaced. Re-verifying with the same rev and context must reproduce the stored bytes
  (`weave-verify` reports `identical_to_stored`, exits 1 otherwise); a new rev adds a new file.
- `meta.json` (Traceweave's own JSON) holds: decision and reason; manifest digest (the storage
  key), `origin`, `created_at`, `level`, `previous_manifest_digest`; received form, input
  identity, receive time (`--at` convention), `readable_present_not_stored`; the stored original
  files with SHA-256 and size; verdict, verdict counts, records per kind, unregistered kinds,
  record error and notice counts, container errors and notices, `limitations` verbatim; the
  verification context and its id; the report path and SHA-256; the H1 rev, repository and the
  report's verifier identity; chain observations; and the audit entry's `seq`, payload text and
  payload SHA-256. Since revision 1 also the sorted set of all error codes (`error_codes`) and,
  for an import that superseded a held copy, `superseded_pending`.
- Audit payloads (`weave-import:` and `weave-promoted:`) carry the verdict, the sorted set of
  container and record error codes, and the SHA-256 of the stored report bytes (revision 1 K4,
  review 乙 L1), besides the decision, manifest digest, input identity, context id and chain
  flags. The chain keeps only the payload hash, so the decision, its reasons and the exact
  report are bound to the audit chain, not only to `meta.json`.
- Manifest fields are read from the staged bytes with H1's own parser
  (`hyphaweave_verify::json::parse_canonical_object`, `digest::manifest_digest`;
  `assess::read_manifest_facts`) and used only when H1 reports the same manifest digest;
  `manifest_verified` is true only for a `valid` container. Received records and manifests are
  never parsed or written with `serde_json`.
- Output: one JSON object per command, like the other node commands. `weave-import` prints
  whether it was accepted, the decision and reason, verdict, manifest and previous digest, chain
  status, verdict counts, records per kind, unregistered kinds, record and container errors and
  notices, `limitations` verbatim, the H1 rev, where it was stored and the audit sequence number.
  A `meaning` list says only what was checked: *valid means: under the keys this node trusts
  locally, every digest and signature matched; it does not mean the content is true*;
  unregistered kinds are *not registered, body not validated (`N_KIND_UNKNOWN_OPAQUE`)*;
  the manifest chain does not detect rollback or truncation.
- Commands (`agent_os/node/README.md`): `weave-trust`, `weave-import`, `weave-list`,
  `weave-verify [--manifest-digest D] [--promote true]`.
- Exit codes: 0 accepted (or already accepted) / done; 1 rejected, or a stored report not
  reproduced; 2 usage or I/O error (nothing stored, including "node locked"); 3 held for
  trust; 4 accepted with a fork detected.

## 5. Android target

`cargo check --locked --lib --target aarch64-linux-android` passes on the pinned 1.94.0 and on
stable without an NDK. The crate's normal and build dependency tree for that target has no
`cc`, `cmake`, `bindgen`, `ring`, `openssl-sys` or other `*-sys` crate (the node, which uses
`ring` through `rustls`, is outside this check).

## 6. Failures, chains, crashes, concurrency

- **Unit**: the whole container. An `invalid` container is never split into "the valid records".
- **Usage errors** (unreadable, not a container shape, over the device cap, links or special
  files, H1 usage errors such as conflicting keyset declarations, node locked): nothing stored,
  exit 2, the message names the file.
- **`invalid`** (F5 甲): not taken. The report and metadata go to `rejected/<seq>/` (an
  append-only rejection log) and the audit chain gets an entry; the original is not kept.
- **`unverifiable`** (F5 乙, narrowed by revision 1 K1 ①): held for trust under `pending/<hex>/`
  with its report **only when the one thing missing is a local trust root**: every error code,
  container and record, is `E_KEY_UNTRUSTED`. Any other `unverifiable` (for example
  `E_KEY_UNKNOWN` for an undeclared signing key, `E_SIG_UNVERIFIABLE` for an unknown algorithm)
  is rejected like `invalid` (reason `unverifiable-not-only-untrusted-key`): only the report and
  an audit entry are kept. Reason: `signatures/manifest.sig.json` is not covered by the manifest
  digest (§11.3), so anyone can turn a public export into such a copy without a key, under the
  genuine manifest digest; held, it used to block the genuine container (review 甲 high-1,
  乙 H1). A consequence: a container whose root declaration is neither in the keyset nor in the
  container itself reports `E_KEY_UNKNOWN` and is rejected rather than held; it is accepted
  when imported again after `weave-trust`.
  A held container is never treated as accepted and is not in the chain. After `weave-trust`,
  either `weave-verify --promote true` (re-verifies with the current keyset, applies the chain
  rules again, stores the new report and moves it to `containers/`, audit entry
  `weave-promoted`) or importing it again takes it.
- **A `valid` container whose manifest digest is held for trust** (revision 1 K1 ②) is accepted
  as usual, and in the same transaction the held bundle is moved to `superseded/<seq>/` with a
  marker naming the accepted container; the import's audit payload records it
  (`superseded_pending`). A held copy can no longer block the container it claims to be.
- **Manifest fields unreadable** (revision 1 K4 ④): a `valid` (or held) container whose
  manifest fields H1's parser cannot read is rejected (`manifest-fields-unreadable`); nothing
  is filed without its origin and chain fields. Under H1 `49dcb71` and `v1.0.0` this cannot happen for a
  `valid` container; the guard keeps one bad entry from blocking the whole store.
- **Chain** (F6): before verifying, the manifest's `previous_manifest.digest` is looked up among
  *accepted* containers and that stored container is passed to H1 as `previous`.
  - predecessor not accepted (missing, or only held for trust): rejected (F6-1 甲); the stored
    report is H1's verdict without `previous`. A held predecessor is not used as `previous`:
    without trust, H1 judges the link `E_MANIFEST_CHAIN` (W1 rule 2), which would turn a missing
    trust root into an `invalid` successor;
  - a chain head (`previous_manifest` null) for an origin with accepted containers: accepted
    and flagged `new_chain_head` in output, metadata and the audit payload (F6-2 甲). Two facts
    to keep in mind: Koinoweave's `ledger` and `receipts` tiers are separate chains with the same
    manifest origin, and `--new-chain` starts another one, so from one container a receiver
    cannot tell a second tier or deliberate new chain from a silent restart (§11.5 asks the
    receiver to notice the latter through `previous`); and the manifest chain does not detect
    rollback or truncation (§11.5 last paragraph, D2);
  - a second accepted container naming an already-used predecessor: accepted, flagged as a fork,
    exit 4, no side chosen (F6-3 甲);
  - split exports are a chain of containers imported one by one; if one fails, the earlier ones
    stay accepted and the later ones are rejected as predecessor-missing until it is fixed.
- **Duplicates**: the same manifest digest again, in the same or the other form, is idempotent:
  nothing written, no audit entry. It is still verified first; a tampered copy with a known
  manifest is rejected, not reported as a duplicate.
- **Crashes** (`src/store.rs`): one transaction at a time. (1) write `.journal.json`
  (phase `staging`); (2) write the received bytes into `.txn-<op>.partial/`, verify, decide,
  write metadata and report there; (3) fsync the staging tree and rewrite the journal (phase
  `committing`, with the audit payload, its sequence number and the renames); (4) append the
  audit entry — the commit point; (5) rename into place, rebuild `index.json`, delete the
  journal and staging. Every command first recovers: a `staging` journal, or a `committing` one
  whose audit entry is absent, is rolled back (nothing left); one whose audit entry is present is
  rolled forward (renames are idempotent). Then `.`-prefixed `.partial` residues are removed.
  If a committed transaction cannot be finished (its staging vanished), an abort entry is
  appended and recorded in `aborted/<seq>.json`. The fault-injection points (`journal`,
  `staged`, `meta`, `commit-journal`, `audit`, `moved`, `index`) exist only with the
  non-default `fault-injection` feature (`src/fault.rs`).
- **Concurrency**: the node's `.node.lock` (`flock`, non-blocking): a second command on the same
  node directory fails with "another process is serving this node" and exit 2.
- **Trust** (F4 甲): `weave-trust --declaration FILE` accepts only a `human` or `organization`
  `weave.key.declared` that H1 accepts in the keyset (no usage error) and that verifies as a
  record; it stores the raw bytes under `keyset/`, prints the key id and the SHA-256 of the
  public key for comparison over a separate channel, and records an audit entry. Device-local:
  not in the canonical state, not migrated by handoff or recovery. No key is ever a default
  root; the published test keys appear only in tests.
- **Projection** (F7 甲): none. Received records do not enter memory, tasks or the canonical
  state; the canonical state format is unchanged (audit entries are data).
- **The audit entries move, `weave/` does not** (review 乙 L5): every weave audit entry is
  appended to the node's audit chain, which is part of the canonical state, so `export`,
  handoff and recovery carry those hashes to another device; the `weave/` store (originals,
  payload texts, keyset) stays on this device (F4, F7). On the other device the chain holds
  weave entries that no local payload matches; restoring an older backup into the same node
  directory can likewise make `weave-list` report `audit_refs_mismatching`. This follows from
  F7 甲 ("one audit entry per import") and is not repaired here.
