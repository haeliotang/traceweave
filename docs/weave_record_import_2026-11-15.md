# Importing `weave-record/1` containers (J1b) — design

Status: implemented on branch `j1b/weave-record-import` (not merged). Scope: the Traceweave
side of the J1 round trip of the `weave-record/1` v0.1 decision draft (§10): Koinoweave exports,
Traceweave takes delivery of the bytes unchanged and can verify them. Traceweave writes no
verifier of its own; it embeds the Hyphaweave H1 Rust verifier.

Rulings applied: F1 甲, F2 甲, F3 乙 (founder, 2026-11-15); F4 甲, F5 (invalid 甲, unverifiable 乙),
F6 (甲, 甲, 甲), F7 甲, F8 甲 as recommended (may be overturned); F9 out of scope.

## 1. Where it lives (F1 甲)

- `agent_os/weave_import/` — new pure-Rust library crate `traceweave-weave-import`,
  `AGPL-3.0-or-later` (it exists so Traceweave can run; the contract is Hyphaweave's and is
  already Apache-2.0). No Android, JNI, SQLite, transport, async runtime or network dependency;
  `#![forbid(unsafe_code)]`; `std::net` is not used.
- `agent_os/node/src/weave.rs` — the node's `weave-*` commands. `main.rs` changes by six lines
  (`mod weave;` and a dispatch before the existing command table) so the commands can print a
  JSON result **and** exit non-zero.
- Track A (Android app) is untouched; the crate is only `cargo check`ed for
  `aarch64-linux-android`. A later Android host supplies its own storage port and a JNI shell.

## 2. Embedding H1 and pinning it (F2 甲)

- Git dependency on `https://github.com/haeliotang/hyphaweave`, `rev` =
  `a5f5de7456b632eaaf9fb679a18476f98565c13c` (`agent_os/weave_import/Cargo.toml`), default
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
  in every report path, because H1's report says only `verifier.version = "0.1.0"`.
  `tests/pin.rs` asserts it equals the commit in `Cargo.lock` and in `Cargo.toml`.
- `rust-version`: H1 declares 1.87, so the crate and the node now declare 1.87 (the node said
  1.85; `agent_os/portable` keeps 1.85, it does not depend on H1).
- `scripts/check_features.sh` (CI) asserts with `cargo tree -e features -i hyphaweave-verify`
  that `test-hooks` is enabled neither in the crate nor in the node, and that the node's default
  build has no `fault-injection`; each check has a positive control that enables the feature on
  purpose and must see it.
- **Upgrading H1** (for example after the S2 follow-up): one commit that changes the `rev`
  in `Cargo.toml`, `HYPHAWEAVE_REV`, and both lock files (`cargo update -p hyphaweave-verify`,
  then re-align H1's tree), then re-run the gates. Old reports are never deleted or rewritten:
  reports live under `traceweave/reports/<rev>/`, so `weave-verify` with the new build stores a
  new report next to the old one and records an audit entry.

## 3. What is stored, byte for byte (§11.11, D4)

- **Zip form**: the zip is read into memory once (bounded), written to the staging area as
  `original.zip`, verified from that staged file with `ContainerInput::Zip`, and kept whole
  (`readable/` included). It is never extracted.
- **Directory form**: the tree is read once into memory by `intake::read_directory`
  (`src/intake.rs`): ordinary files and directories only; a symbolic link anywhere (including the
  root), a FIFO, socket or device, or a non-UTF-8 name is a usage error naming the path; a FIFO
  is never opened. Reads are bounded and checked against the `lstat` identity (device + inode)
  of the opened file. The bytes are written into the staging directory as `original/…`, empty
  directories included (an empty `blobs/` changes the verdict), and H1 verifies **that staged
  directory** with `ContainerInput::Directory`. What is verified is what is kept; the operator's
  path is never verified separately.
- `readable/` of a directory container is neither read nor stored; the metadata records
  `readable_present_not_stored` (F8 甲).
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
  payload SHA-256.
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
- **`unverifiable`** (F5 乙): held for trust under `pending/<hex>/` with its report; never treated
  as accepted, not in the chain. After `weave-trust`, `weave-verify --promote true` re-verifies
  with the current keyset, applies the chain rules again, stores the new report and moves it to
  `containers/` (audit entry `weave-promoted`).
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
