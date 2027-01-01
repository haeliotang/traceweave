<!--
SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
SPDX-License-Identifier: Apache-2.0
-->

# Residual risks

What remains after the migration. Ordered by consequence. "Owner" is who can change it.

## Still classical, or outside this project

| Risk | Why it remains | Owner |
| --- | --- | --- |
| Everything recorded before the change | X25519, P-256 or plaintext traffic can be kept and read later. No update repairs it | nobody |
| Android APK signature | the platform accepts RSA and ECDSA only | Google |
| GitHub, app stores, web certificates | their certificates and most of their key exchange are classical | their operators |
| Cloud model API | the platform's TLS decides the group; the app neither requires nor checks it. Prompts must be treated as recordable | the provider and Android |
| Edge private computation: base OT of the MPC runtime | elliptic curves inside EMP. The hybrid TLS around it protects against outsiders, not against the other participant | upstream; needs another protocol |
| Edge proofs: Groth16 over BLS12-381 | not sound against a quantum computer; the parameters come from one local setup | needs another proof system and a ceremony |
| `weave-record/1` import | the format is retired: forged containers can verify as `valid`, in one case without a stolen key (Hyphaweave S-20), and it has no post-quantum signature. New imports are refused unless the user insists; imported records grant nothing | nobody; use `weave-record/2` |
| `weave-record/2` import | a first import cannot show that a key was replaced before; only a pinned head helps. Format and verifier were reviewed by AI only. An anchored party can fill the limits of the history that every check needs; anchor few. Time stamps in it are mostly classical | the format's project, and the operator |

## Known limits of the design

- **A replaced recovery code** still works against nodes and backups that do not know the change.
  See `KEY-LIFECYCLE.md`.
- **Algorithm failure.** The identity key can move to a suite with a hash-based part, once. Device,
  release and approval keys have one suite; if both of its parts break, only new software helps. An
  old suite cannot be switched off while an identity log contains a key of it.
- **A revocation holds only where it is known.** A node that has not received the new identity log still
  accepts a revoked device and gives it its state. Send the log to every node at once.
- **The combination in suite 0x0102** (how SLH-DSA is joined to the RFC 10073 composite) is this
  project's own. It can only add a requirement, but nobody independent has reviewed it.
- **TRPT needs no token.** With `--trpt true` every enrolled device can fetch the state. Withdrawing a
  token does not stop it; revoking the device does.
- **Unsigned pin files and adapter lists** are accepted unless the options for signed ones are set.
- **Key files.** With `--key-files true` the keys lie beside the state, so sealing does not help against
  anyone who can read the directory. The Edge app does not encrypt its data itself.
- **Rollback.** Whoever can put an older `state.bin` back on a node, or the phone's database together with
  its witness file, brings the old content back. On a node that undoes revocations and lets old
  handoffs in again. Neither platform gives this project a counter it could use to notice.
- **Phones have no identity log.** Trust is per pair, and a lost phone must be removed on each
  other phone.
- **Hardware.** ML-DSA keys live in process memory while they are used; no supported key store
  holds them. StrongBox and user presence are not required, so that background work runs.
- **A device that is enrolled but hostile** can write wrong memories and tasks, and delete memories,
  until it is revoked. It can also send a version with the clock of somebody else's next change, so
  that this one record is refused and reported. It cannot grant itself rights, change policies to be
  laxer, or remove entries of an audit chain.
- **A damaged phone task that is restored from an archive** is as old as the archive. What the audit
  trail of the phone knows is kept: a cancelled task stays cancelled, and an action that was handed
  off becomes "outcome unknown". Other newer progress is lost, and the dialog says so.
- **Refused records** are named in the report of the command. `serve` and an endless `sync --watch`
  write them to standard error only, at most 20 names for each handoff and then the number of the
  others; whoever runs those has to keep that output.
- **Old audit events** on phones contain plain SHA-256 values of documents and cloud requests.
  Changing them would break the chain. New events use a keyed value.
- **The origin of old audit rows** on phones (this device or an archive) is not covered by their
  digest, so it proves nothing. New rows use a digest that covers it.
- **Phone sync takes at most 500 records or 1 MiB in one exchange.** Deleted memories and open
  conflicts count, and deletion markers are never removed, so a phone cannot get back under the
  limit. Each phone checks its own records before it connects. If only both together are too many,
  the listener finds out after the other phone has sent its records; it undoes the merge, and the
  other phone sees a closed connection. The encrypted archive has no such limit.
- **A listener that already waits when its device is removed** stays open until its time is up. It
  stores nothing from that device and sends it no records.
- **SLH-DSA** comes from a library without an independent audit. It is only an additional
  requirement, for the recovery key and for identity keys of suite 0x0102. A fault that rejects good
  signatures would block enrolments and revocations by such a key.
- **ML-DSA with a context** is behind the `unstable` feature of aws-lc-rs. The version is pinned,
  and the use is in one file.
- **Traffic analysis and denial of service** by someone on the network are not prevented.
- **Signing key changes on Android.** Each app pins the certificate digest of the other one, and the
  agent identity contains the app's own. A new signing key therefore needs an update of both apps.
- **One attempt per approval.** The Edge circuit for a known statement shows the peer a score even if
  its model is not the approved one. An approval allows one such attempt, no longer many.
- **Edge participant keys** are unencrypted PEM files with restricted permissions, and the pinned
  certificates are not derived from the owners' identities.
- **Loopback HTTP** (`--insecure-loopback`, for tests) does not name the server in its challenge, so
  a hostile local process can pass one on. Handoffs that it gets are sealed with the passphrase;
  `/status` is plaintext and needs only the token.
- **Builds.** The APK is not proven reproducible. System packages and the JDK patch level on the CI
  runner, and the packages of `research/`, are not pinned.
- **The inventory check** guards against accidents, not against someone who hides a use on purpose.
- **Side channels** were not measured. The project relies on its libraries for constant time.

## Not verified here

- Any real phone: Keystore behaviour, StrongBox, upgrade of a real old database, the user interface,
  mDNS, and pairing or sync between two devices.
- Two computers over a real network.
- The Edge participant program as a whole. Its channel was tested alone, against OpenSSL on the
  development computer; the program and its Android library were not rebuilt with it.
- An independent review of protocol and code. FIPS validation is not claimed for anything here.

## Decisions that only the maintainer can take

- Create the release key, pin `security/release-key.pub` and publish its fingerprint elsewhere.
  Until then every release is reported as *not signed*.
- Restore or replace the production signing store, and move its backup to the new container. Two
  documents name different keychain services for it; only the owner can see which is right.
- An Edge development key made by an older script may still have the password that was published in
  that script. Replace it if anything was signed with it that matters.
- Privacy of material that is already in the public history.
