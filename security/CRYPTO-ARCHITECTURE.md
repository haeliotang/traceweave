# Cryptographic architecture

Status: implementation contract for the branch `security/pqc-migration`. It says what each
component must do. What was tested, and what was not, is in `VERIFICATION-REPORT.md`.

## 1. Rules

1. `agent_os/crypto` is the only Rust crate that names an algorithm. Other code names a *purpose*
   and passes a key. Code that cannot call the crate names algorithms itself: Android Keystore keys,
   the phone's reader for old archives, the macOS key agent, the Edge channel (OpenSSL) and the Edge
   backup container (Python). Each use is in `CRYPTO-INVENTORY.json`.
2. A suite is a number for one complete combination (`security/crypto-policy.json`). There are no
   per-algorithm switches, no negotiation and no fallback. Unknown, deprecated and forbidden
   numbers are refused. A new suite needs a new number. Where the data carries the number and a
   reader refuses numbers it does not know, the format version stays; anywhere else it changes.
3. Every signature is made for one purpose from a closed list. Every key has one usage. The
   usage is part of the key encoding and of the key id.
4. All component signatures of a suite must verify. "Any one is enough" does not exist.
5. An identity or device id never depends on a key or an algorithm.
6. Order and revocation come from the signed identity log, never from a time a signer wrote.
7. If a check, a key store or the random source fails, the operation fails. Nothing is written
   or sent in plaintext instead.
8. Old formats are read only where section 11 says so: by `migrate` on a node, by the phone app after
   a confirmation, and once by the phone's storage upgrade. There is no writer for them.

## 2. Suites

| Id | Use | Construction |
| --- | --- | --- |
| 0x0101 | identity, device, release and approval signatures | ML-DSA-65 + ECDSA P-256, composite (RFC 10073) |
| 0x0102 | recovery signatures; identity signatures after a move to the stronger suite | 0x0101 + SLH-DSA-SHA2-192s, all required |
| 0x0201 | passphrase envelope | Argon2id (64 MiB, t=3, p=4), HKDF-SHA384, AES-256-GCM |
| 0x0202 | key envelope | HKDF-SHA384, AES-256-GCM |
| 0x0301 | key establishment | X25519MLKEM768 in TLS 1.3 (RFC 9846, RFC 10024) |

The parts of 0x0102 are published standards; the way they are joined is this project's own: the
SLH-DSA part signs the key id and the RFC 10073 message representative under a fixed context. It can
only add a requirement. An independent review should look at it.

The Edge backup container `TFEDGE02` (`scripts/edge_encrypted_archive.py`) uses the same algorithms
as 0x0201 and 0x0202 and writes these numbers, but it derives the content key directly and has no
wrapped data key. It is another format: `agent_os/crypto` cannot open it.

Integrity-only hash chains (audit) keep SHA-256. New labelled hashes use SHA-384.

## 3. Keys

| Key | Where it lives | Used for |
| --- | --- | --- |
| Identity | owner's node, wrapped by the node key store | identity log records, signed node policy files |
| Recovery | nowhere; re-derived from the printed recovery code | replacing the identity key after loss, theft or an algorithm break |
| Device | per device. Phone: P-256 half in the Android Keystore, ML-DSA seed sealed by a Keystore AES-256 key. Node: see 5.1 | TLS certificate statement, channel proofs, handoffs, audit segments |
| TLS | memory only, new for each process or session | one ML-DSA-65 key per certificate |
| State key | node key store, 256 random bits | sealing `state.bin` |
| Data keys | inside each envelope, new for each write | envelope content |
| Release | offline, held by the maintainer | release manifests |

The identity log (`agent_os/portable/src/identity.rs`) is the only source of trust on a node.
Every decode replays it and verifies every signature. `authorize(key)` is the only way to ask
whether a key may act for a device.

## 4. Channels

All network traffic between Traceweave devices uses `traceweave_crypto::tls`:

- TLS 1.3, AES-256-GCM with SHA-384, group X25519MLKEM768 only, no resumption, no early data, no key log.
- Both sides present a certificate whose ML-DSA-65 key is vouched for by the composite device
  key. A `PeerPolicy` decides during the handshake whether that device may connect.
- `require_hybrid` checks the group that was actually negotiated.
- Before any application data each side sends `tls::proof(role)`: its composite signature over
  `role u8 | channel_binding`, with a purpose for each protocol (`NODE_CHANNEL`, `SYNC_CHANNEL`).
  The dialer goes first. This makes the live authentication depend on both algorithms, not on
  ML-DSA alone.
- Setup has one deadline for the whole of it, not for each read. Sizes are checked before anything
  is allocated or parsed.

There is no plaintext mode except an explicit `--insecure-loopback` on a loopback address, for
local tests. Connections to services of others (cloud model APIs) use the platform's TLS and are
an external boundary; see `RESIDUAL-RISKS.md`.

## 5. Node

### 5.1 Key store

One interface, three backends: Secret Service (Linux), Keychain (macOS), files with mode 0600
(explicit choice). Each stores: device secret, identity secret (owner's node only), state key.
With the macOS key agent the P-256 half stays non-exportable and signs through `EcdsaBackend`;
the ML-DSA seed is a Keychain item. Secrets, passphrases and messages never go through command
line arguments. They come from standard input, a private file, a Keychain item or an environment
variable; other programs of the same user can often read the last one. A lookup error is an error, never
"no key yet": `init` creates keys only when the store says that the item does not exist.

### 5.2 State file

`state.bin` is a 0x0202 envelope, purpose `SEALED_STATE`, context = device id. Written with mode
0600 to a temporary file, synced, then renamed. A plaintext or old state file is refused with a
message that names `migrate`.

### 5.3 Handoff, format 4

The file or message is an envelope (`SEALED_HANDOFF`, context `TWPH4`). The content is written
with `encoding::Writer`:

    "TWPH4" | identity_id[48] | field(sender device id) | field(sender public key)
    | recipient[48] | sequence u64 | created_at i64 | field(state bytes) | field(signature)

`recipient` is the key id of the receiving device, or 48 zero bytes for a backup. `sequence` is
the length of the sender's audit chain. The signature (`HANDOFF`) covers everything before it.

Import: verify the signature; the identity id must be ours; the sender must be authorised by
**our** log after adopting the log inside only through `IdentityBook::adopt`; the recipient must
be us or, for the restore command only, a backup; the sequence must be greater than the last one
accepted from that device. An import never relaxes a policy that is stricter locally. It never loses
the knowledge that an external effect ran or may have run, whichever copy of the task is newer. It
may not fill the last MiB of a state, so that a revocation fits; its own audit entry counts.

A record that cannot be right is left out and named in `records_refused`: a clock counter above
2^53, for any device, a version that contradicts one with the same clock, or a task whose steps are
not numbered in order. The other records count, because an honest sender may have the bad one from
somebody else. No node writes a counter above 2^53; a memory whose counter is used up can still be
deleted.

`recover` needs the recovery code. The code's key must equal the recovery key in the backup's
log, and the user must confirm the identity id. The signer in the backup proves nothing.

### 5.4 TRPT 2 and HTTP

Both run inside the TLS above, where both devices are enrolled and proven.

- **TRPT** (`--trpt true`): one request for a handoff. Request and response are signed by the device
  keys over the channel binding and the full message (`TRPT_REQUEST`, `TRPT_RESPONSE`; the response
  also covers the hash of the request). Enrolment is the only permission: it needs no token, and
  withdrawing a token does not stop it.
- **HTTP** (`/handoff`, `/status`, `/protocol`): needs a bearer token as well. These messages have no
  signature of their own; the handoff inside does. A token works for every enrolled device unless it
  is given as `label:token:device-id`. Tokens are stored as hashes and compared in constant time.
- With `--insecure-loopback` there is no channel. Handoffs are then always sealed.
  Fetching one needs a signed challenge; a push has none and rests on the token, the seal, the
  signature inside and its sequence number. `/status` answers to the token alone, in
  plaintext.

### 5.5 Audit segments, format 2 (`TWAS2`)

Signed by the device key (`AUDIT_SEGMENT`). Import requires that the device is or was enrolled in
our log, checks that the segment continues the head we hold, and reports the signer.

### 5.6 Signed policy files

Pin files and the adapter list can be signed by the identity key with their own purposes. A signed one
carries version, purpose, signer key id and a sequence number that may not go back. By default an
unsigned file is accepted. `--require-signed-pins true` and the policy for signed adapters refuse
it, and so does a node that has once accepted a signed adapter list.

## 6. Phone sync, protocol 2

libp2p, Noise, the Ed25519 PeerId and the TWX3 envelope are removed. `agent_os/sync` runs the
channel of section 4 over TCP.

    frame   = u32 length | bytes        (limits: 1 MiB per frame, 8 MiB per session)
    session = TLS handshake, peer pinned by key id
              dialer -> listener  proof(1)
              listener -> dialer  proof(2)
              dialer -> listener  request;  listener -> dialer  response;  repeat; close

`proof(role)` is the composite signature (`SYNC_CHANNEL`) over `role u8 | channel_binding`, with
binding context `traceweave/sync/2`. The dialer sends no record before it has verified proof(2).

Freshness comes from the channel, so there are no timestamps, nonces or challenges in messages.
A peer that presents any other version is refused; there is no version negotiation.

A listener checks the pairing and the stored public key in the same database transaction that
merges the request and builds the answer. A dialer checks them again after connecting, before it
signs its proof. A device that was removed meanwhile gets nothing, and nothing from it is stored.

One session carries one request and one answer of the phone app, each at most 500 records and
1 MiB. Each side checks its own records before it connects or listens. If the answer would be too
large, the merge is undone; the dialer then sees only a closed connection and shows a hint at the
limit. Deletion markers and open conflicts count as records. Received records must follow the rules of the memory archive; one
invalid record refuses the whole batch.

### 6.1 Pairing 2

Same channel with a policy that accepts any device key, and binding context `traceweave/pair/2`.
After the proofs:

    listener -> dialer  commit = labelled("traceweave/pair/commit/v2", nonceL, keyL, binding)
    dialer -> listener  nonceD
    listener -> dialer  nonceL            dialer checks the commitment
    code = labelled("traceweave/pair/code/v2", binding, keyIdD, keyIdL, nonceD, nonceL)
           as a number modulo 10^12, 12 digits

The dialer's screen shows digits 1-6 and asks for the other six; the listener's screen shows
digits 7-12 and asks for the first six. So a user cannot confirm by copying from one screen. A
person in the middle has one try in a million per side. Three wrong entries end the session.
Each side sends `confirmed` after a correct entry and stores the peer (full public key and key
id) only after it has both entered the code and received the other's `confirmed`.

Discovery announces a random instance name and a port, nothing that identifies the device.

### 6.2 Java boundary

`agent_os/crypto_jni` holds the entry points both Android apps share
(`com.inceptless.traceweave.crypto.NativeCrypto`). The sync library links it, so the agent app
ships one `libtraceweave_sync.so`. `SyncTransport` declares:

    static native String  nativeDiscover(long timeoutMs);
    static native int     nativeServe(byte[] seed, byte[] p256, EcdsaSigner signer, int port,
                                      byte[] peerPublicKey, Handler handler, long timeoutMs);
    static native byte[]  nativeDial(byte[] seed, byte[] p256, EcdsaSigner signer, String host,
                                     int port, byte[] peerPublicKey, byte[] request, long timeoutMs);
    static native byte[]  nativePairServe(byte[] seed, byte[] p256, EcdsaSigner signer, int port,
                                          PairPrompt prompt, long timeoutMs);
    static native byte[]  nativePairDial(byte[] seed, byte[] p256, EcdsaSigner signer, String host,
                                         int port, PairPrompt prompt, long timeoutMs);

`interface PairPrompt { String ask(String shown, int attemptsLeft); }` returns the typed digits,
or null to cancel. Pairing returns the peer's encoded public key. All throw `SecurityException`
or `java.io.IOException`; the message is safe to show and to log.

Details of this boundary:

- `nativeServe` answers one session of the pinned peer, on all IPv4 interfaces, and returns the
  number of requests it answered (at least 1). It goes on listening after failed connections.
- `timeoutMs` is 1 to 3 600 000 and covers the whole call, including the time a user needs to type.
- `host` is an IP address. Names are not resolved.
- `nativeDiscover` returns a JSON array: `[{"name":"tw-<random>","host":"192.0.2.7","port":47912}]`.
  Only a phone in `nativePairServe` announces itself. The caller holds a Wi-Fi `MulticastLock`.
- `ask` runs on the calling thread. `shown` is six digits. Null, or an exception, cancels.
- One call of `nativePairServe` shows one code. If that pairing fails, the call ends.
- An exception message is `class: text`. `SecurityException` classes: `untrusted`, `handshake`,
  `proof`, `protocol`, `limit`, `code`, `argument`, and `key` (our own key store or random source
  failed). `IOException` classes: `timeout`, `network`, `closed`, `cancelled`, `handler`. A dialer
  that the listener does not trust sees `handshake` or `closed`: TLS tells it only after its side
  of the handshake is done. A message without a class means an internal error.
- `static native String nativeRejections()` returns what the last `nativeServe` or
  `nativePairServe` **on the same thread** refused, as a JSON object from reason to count, for the
  audit log, and clears it: `{"untrusted":2,"handshake":1}`. Reasons are the classes above and
  `busy`; `{}` means none. `announce` means that discovery did not start and only the address works.

## 7. Phone storage

- Memory content, its history and queries are stored only sealed. Row blobs start with a version
  and a key alias number, and bind table, column and row id as additional data.
- Keystore AES keys are created with an explicit size of 256.
- No unkeyed hash of plaintext is stored. Where a lookup needs one, use HMAC with a Keystore key.
- Memory archives are envelopes (`SEALED_ARCHIVE`, context `TAOS4`). Older archives are read only
  after an explicit confirmation, and their import is marked as legacy.
- A new archive is opened again before the app reports success. Damaged or invalid records are left
  out; their number is in the archive (root field `omittedRecords`), in the audit trail and on
  screen. If the audit trail is too large or does not verify, the archive carries only its newest
  part that does, and says why (`auditReason`: `size_limit`, `rows_unverified` or `anchor_broken`;
  other words are refused). Both users see it, and the head of a broken trail is not offered as
  proof. An import takes the reason as a hint, reports what it verified itself, and records both.
  These fields and audit digest version 3 belong to archive data schema 7; in an older schema they
  are refused.
- A local row that is damaged for good may be replaced by the archive's copy; the user sees this
  before confirming. A key store that fails for the moment still stops the import.
- After a storage upgrade the file is rewritten to remove old plain text. Only the storage gate does
  this, at most once per process, and it is tried again at later starts until it is done.
- The audit chain is anchored with a Keystore HMAC over (length, head, monotonic counter) in the
  same transaction as the entry. A missing or older anchor is a failure, not a new start. New rows
  use digest version 3, which also covers the origin of the row (this device or an archive). Rows
  of versions 1 and 2 are still checked, but their origin proves nothing. Unknown versions are
  refused.
- Audit events name a cloud request or a document only by an HMAC with the Keystore content key and
  the label `traceweave/phone/audit-content/v1`. Events written before this change keep their plain
  SHA-256.
- If the old storage key is not found while sealed rows exist, the storage upgrade stops, keeps the
  old database and tries again at the next start. It continues without the key only after the user
  confirmed the loss, and the audit trail records that. An old database whose audit rows had no
  anchors is recorded as unverified.
- Logs and diagnostics contain no memory text, queries, prompts, keys, codes or device ids;
  diagnostics carry known event names only and no imported events.

## 8. Owner approvals (Edge)

The app only verifies. Owners sign outside it, with a key of usage `Approval`.

    proof approval   (PROOF_APPROVAL):   u8 owner | key hash (64 ASCII hex) | public inputs[224] | proof[192]
    compute approval (COMPUTE_APPROVAL): u8 owner | circuit hash (64 ASCII hex) | bindings[192]

Owner keys are encoded hybrid public keys. The two must differ. Older ECDSA approvals are refused.

An approval is good for one computation. Before the participant starts, the app writes the session
to `computation_sessions.bin` and syncs it. Both kinds of approval share this ledger. A failed or
interrupted computation does not release the session. The SDK exports no way to compute without it.

## 9. Releases

`traceweave-release-sign keygen | sign | verify` signs a manifest (`RELEASE_MANIFEST`) that lists
name, size and SHA-256 of every artifact, the version and the commit. Verification needs the
public key pinned in `security/release-key.pub`. Until the maintainer creates that key, the tool
reports releases as *not signed*; it never treats a missing key as success. The scripts accept an
unsigned release only with `--allow-unsigned`; a signature that does not verify is never accepted. The APK signature
itself is a platform boundary and stays classical.

## 10. Replacing an algorithm

Each key carries its suite number, and each usage has an ordered list of suites
(`KeyUsage::suites`). The first is for new keys; a later one holds where the one before it breaks.
So one identity log can hold keys of several suites: old records stay valid under the key that
signed them.

What works now, with tests, for the identity key:

- `rotate-identity-key --reason algorithm-migration`: the old key signs a successor of the next suite.
  Devices stay enrolled.
- `recover`, for any reason: the recovery key puts a key of the strongest suite in place. Devices enrol
  again. With `--reason algorithm-failure` it stops if the identity already has that suite.
- The id, memories, tasks and the audit chain do not change. Every other rotation keeps the suite in
  use.
- Nothing leads back. A log cannot hold an identity key of an earlier suite after one of a later
  suite, whoever signs it. A node that has seen the later suite also refuses a recovery that
  branches off before the move and stays with the earlier suite. Like a revocation, this holds only
  on nodes that have heard of the move.

The next suite is 0x0102. It still contains the parts of 0x0101 and adds a hash-based one. The move
helps against a break of ML-DSA and of ECDSA, but not against one of SHA-2.

What a new algorithm needs: a suite number in `policy.rs` and `crypto-policy.json`, its place in the
lists of its usages, code for its parts in `sign.rs`, and test vectors. Two things are **not**
possible yet:

- Device, release and approval keys have one suite. After a break of both of its parts nothing but a
  new version of the software helps.
- An old suite cannot be switched off while an identity log contains a key of it, because the log is
  checked from the start. This needs a state "verify old records only", which does not exist.

## 11. Format register

The documents of a retired format stay as they are, as history. Approvals and test records made
for a retired format say nothing about its successor.

| Data | Retired | Now | Who still reads the old one |
| --- | --- | --- | --- |
| Node state | versions 1 to 5, not sealed | version 6, sealed (`TWNS1` inside 0x0202) | `migrate`: content only, no authority |
| Identity | book version 1 | signed log, version 2; its keys carry a suite number (0x0101 or 0x0102) | nobody; devices enrol again |
| Handoff | `TWPN1`, `TWPN2`, `TWPH1` to `TWPH3` | `TWPH4` | `migrate`: content only |
| Audit segment | `TWAS1` | `TWAS2` | nobody |
| Pull protocol | TRPT 1 | TRPT 2 | nobody |
| Phone sync | libp2p with Noise, `TWX3`, `TFB1` | sync protocol 2 | nobody; phones pair again |
| Pairing | six-digit code | pairing 2 | nobody |
| Phone audit row | digest versions 1 and 2 | digest version 3 | the app and archive import: checked, origin not covered |
| Memory archive, container | `TAOS` 1 to 3 | `TAOS4` | the app after a confirmation; `migrate` on a node |
| Memory archive, data schema | 1 to 6 | 7 | the app, `import-archive`, `migrate` |
| Edge backup | `TFEDGE01` | `TFEDGE02` | `migrate` and an explicit option |
| Owner approvals | ECDSA only | revision 2, hybrid | nobody |
| Release | checksums only | signed manifest, version 1 | – |
