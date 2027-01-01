<!--
SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
SPDX-License-Identifier: Apache-2.0
-->

# Cryptographic audit

Audited: revision `1ca102d`, 2026-12-26, by reading the code of node, sync, phone app, Edge, core,
native programs, scripts and CI. Reviewed again on 2026-12-27 by other
reviewers who tried to break the new code: revisions `f655b35`, `016af76`, `53ca091`, `2e44000`
and `72a8cb9`. All reviewers were automated agents working from this
repository. **This is not an independent audit.**

## Result

120 findings: 64 verified defects, 36 architecture risks, 12 known algorithm risks,
4 external limits, 4 unverified assumptions. A second reader checked each one against the code
and named 24 further points; those are settled or covered by a finding below.

| Status now | Count | Meaning |
| --- | --- | --- |
| fixed | 81 | the code or document was changed |
| removed | 15 | the code it was in is gone |
| partly | 6 | the remaining part is in RESIDUAL-RISKS |
| limit | 11 | known, stated and accepted |
| maintainer | 5 | needs a key, a decision or data that only the maintainer has |
| not applicable | 2 | the premise does not hold |

## Second review: defects in the new code

Five reviewers read `f655b35` with the task to break it: node and identity, sync and phone app,
Edge and core, release and CI, and whether any test had been deleted or loosened. A second reader
tried to refute each finding. Severity is the corrected one where the second reader changed it.

| Area | Finding | Severity | Status now |
| --- | --- | --- | --- |
| identity | A replaced recovery code still overruled nodes that knew about the replacement | high | fixed; `KEY-LIFECYCLE.md` states what remains |
| node | Each unauthenticated connection made the server open and check the whole state | low | fixed: the checked log is cached |
| node | A device could fill the state so that its own revocation could not be saved | medium | fixed: 1 MiB is reserved for the owner's changes |
| node | A newer checkpoint erased a completed external effect, so it could run again | medium | fixed: effects are never dropped |
| node | A repeated request for a new device key deleted the enrolled one | low | fixed |
| node | Extreme values in imported records blocked local commands | low | fixed: counters are limited and checked |
| phone | A removed device still got records from a listener that was already waiting | medium | fixed: checked in the transaction that answers; the listener stays open until its timeout |
| phone | A key store error during the upgrade was read as a missing key | medium | fixed: the upgrade stops |
| phone | One unreadable row blocked every backup | medium | fixed: left out, counted and shown |
| phone | Plain SHA-256 of cloud requests and documents in the audit trail | medium | fixed for new events |
| phone | Received records were not checked and could make a backup impossible to restore | medium | fixed: same rules as the archive, and each new archive is read back |
| phone | Sync failed above 500 records, possibly after one side had changed | low | partly: refused before sending, with a reason; no paging |
| phone | A missing table of old anchors was recorded as harmless | low | fixed: `unverified` |
| phone | The origin of an audit row was not covered by the chain | low | fixed for new rows (digest version 3) |
| phone | Diagnostics could contain text of old or imported events | low | fixed: known event names only |
| phone | The storage upgrade ran on the main thread | low | fixed |
| phone | Background sync logged a part of the peer's key id | low | fixed |
| Edge | One approval let a peer score any number of unapproved models | low | fixed: spent before the computation starts, so one attempt remains |
| Edge | Any installed app could start or stop collection through an exported screen | low | fixed: debug builds only |
| Edge | The documented recovery drill failed on the existing backup | low | fixed: explicit option for the old container, documented |
| Edge | The recovery card of a migrated archive could point to the old key | low | fixed |
| Edge | A restart probe could not reserve a session any more | low | fixed |
| Edge | Advice for an old development key could not work | low | fixed |
| core | The Python SDK still sent passphrases for removed operations | – | refuted by the second reader |
| CI | A job needed a Rust version that it did not install | medium | fixed |
| CI | The scanner passed new RSA signatures, Fernet, CFB and disabled certificate checks | medium | fixed, with a planted example of each |
| CI | Two statuses switched the scanner's rules off | low | fixed |
| CI | TLS to the cloud model was missing from the inventory | low | fixed |
| release | Documented release steps failed and left out the signed manifest | medium | fixed |
| release | The option that fills in what changed since the last release did nothing | low | fixed |
| release | Users were told to trust checksums from the same page as the file | medium | fixed |
| docs | Four documents described retired formats or steps as current, or named missing reports | low | fixed |

**Tests.** No deleted or changed test hides a defect. The reviewer listed tests that could not fail
and gaps in what they check. The ones for identity, node and phone storage now fail when the
defect is put back. Still weak: the tests that kill a process depend on timing, the test with a
real Linux secret service runs only where one exists, and discovery needs a network with multicast.

## Third review: the fixes themselves

Four other reviewers tried to break the fixes at `016af76`. None of the 16 findings was high.

| Area | Finding | Severity | Status now |
| --- | --- | --- | --- |
| node | One impossible counter from a hostile device made honest devices refuse each other's handoffs | medium | fixed: the record is left out and reported |
| node | Handoffs without content could still use up the reserved space | medium | fixed: their audit entry counts |
| node | An older copy brings back doubt about an attempt that failed here | low | kept on purpose, with a test: the attempts cannot be told apart, and asking again is safer than running twice |
| node | A new task under an old id took over the effects of the old one | low | fixed: refused |
| node | A step that was not at its position ran and could not be finished | low | fixed: such tasks are left out |
| phone | A cut or tampered audit trail was exported and imported without a word | medium | fixed: the archive says why, and both users see it |
| phone | One damaged local record blocked the archive that held its good copy | medium | fixed |
| phone | After a failed clean-up every screen repeated it on the main thread | low | fixed |
| phone | A failed audit note could lose a finished backup | low | fixed |
| phone | A sync request locked the database while it decrypted everything | low | fixed |
| phone | The dialing phone did not learn that both together are over the limit | low | partly: it shows a hint; see `RESIDUAL-RISKS.md` |
| phone | Deletion markers count towards the limit and nobody said so | low | stated |
| phone | A test ended before the check that it was meant to test | low | fixed |
| CI | The inventory check did not see `"SHA-256"`, the Java spelling | low | fixed; 11 uses were added |
| Edge | The recovery card of a migrated archive named the old keychain entry by default | low | fixed: the name is required |
| CI | Four reasons in the inventory were wrong | low | fixed |

## Last check

Two more reviewers read the code at `53ca091`, one for the node and one for the phone.

| Area | Finding | Severity | Status now |
| --- | --- | --- | --- |
| node | A push hid the records that the peer had refused | medium | fixed: the answer is part of the report, and the server writes a line |
| node | A watching sync forgot refused records with the next run | medium | fixed: collected over all runs |
| phone | A damaged task restored from an older archive offered an action again that had already been handed off, and revived a cancelled task | medium | fixed |
| node | `migrate` took over the impossible counters and step numbers that a handoff may not bring | low | fixed: left out and reported |
| docs | Recovery after an algorithm failure was called impossible; an option allows it with the same suite | low | fixed |
| docs | A dependency version and the task list were out of date | low | fixed |

## Check of these fixes

Three reviewers read `2e44000`: node, phone, and the claims in the documents. 25 findings, all
confirmed: 21 low, 4 medium. The medium ones were all in the documents.

| Area | Finding | Severity | Status now |
| --- | --- | --- | --- |
| docs | The procedure for replacing a signature suite could not be carried out | medium | fixed in code: an identity key can move to suite 0x0102, and never back |
| docs | The README said an archive allows going back to 0.1.x; the old app cannot read the new format | medium | fixed |
| docs | TRPT and the HTTP endpoints were described as one: TRPT needs no token, the HTTP messages have no signature of their own | medium | fixed |
| docs | Nobody said that a revocation holds only on nodes that have the new log | medium | fixed |
| docs | 12 smaller statements were wrong or incomplete, among them ChaCha20-Poly1305, key files, optional signatures on pin files, the Edge container and rollback | low | fixed; TLS now offers AES-256-GCM only |
| node | 4 points in messages and logs; one deletion with an impossible counter could be lost in `migrate` | low | fixed |
| phone | 5 points in restoring tasks from an archive, such as the attempt number and tasks without a plan | low | fixed |

The run from a clean checkout found one more: a test file that the migration tests read was
excluded by `.gitignore`, so the tests passed only on the computer that had it. It is committed now.

## Check of the move between suites

Two reviewers and a reader of the documents went over `72a8cb9`, the first revision in which an
identity key can change its suite. A second reader confirmed all 18 findings. Severities are theirs.

| Area | Finding | Severity | Status now |
| --- | --- | --- | --- |
| suite | A recovery with `--keep-records` before the move brought the weaker suite back | medium | fixed: a recovery always uses the strongest suite |
| suite | A recovery from an old backup did the same on every node that followed it (also reported against the documents) | medium | fixed: nodes that have seen the stronger suite refuse it |
| docs | `VERIFICATION-REPORT.md` was named before it existed | medium | written after the last run from a clean checkout |
| suite | The check for reused keys did not see the hash-based part | low | fixed |
| node | A failed push hid the records that the pull before it had refused | low | fixed |
| node | Error messages passed control characters from a peer to the terminal | low | fixed |
| node | Bearer tokens of `serve` were not wiped after hashing | low | fixed |
| node | `import-archive` accepted fields of data schema 7 in older schemas | low | fixed |
| phone | A document task whose file picker did not open, or was closed, came back as "outcome unknown" (2 findings) | low | fixed |
| docs | 7 statements were too broad: old archives, commands that make keys, the inventory check, SLH-DSA, the loopback challenge, the list of refused records, rollback | low | fixed |

These fixes have tests, except the wiping of tokens and one path where the server cannot write its
log. No further reviewer has read them.

## All findings of the first audit

"Check" is the verdict of the second reader; the severity includes their correction. The last
column names the place, and where there is one, the test that settles the finding.

| No. | Finding | Class | Severity | Check | Status | Where |
| --- | --- | --- | --- | --- | --- | --- |
| 0 | recover accepts a forged backup whose signer is trusted only by the backup's own identity book | verified defect | high | confirmed | fixed | agent_os/portable/src/identity.rs; agent_os/node/src/identity.rs; recovery_code_rebuilds_the_identity_and_revokes_lost_devices |
| 1 | One unauthenticated TRPT request can panic a worker and poison the node mutex | verified defect | medium | confirmed | fixed | agent_os/crypto/src/encoding.rs; agent_os/node/src/net.rs |
| 2 | TLS connections have no read timeout during the handshake or request | verified defect | medium | confirmed | fixed | agent_os/node/src/net.rs; agent_os/crypto/src/tls.rs; an_idle_connection_blocks_nobody |
| 3 | A revoked or quantum-forged P-256 device key can backdate handoffs | architecture risk | high | confirmed | fixed | agent_os/node/src/handoff.rs; tests/handoff.rs; a_revoked_device_is_refused_whatever_date_it_claims |
| 4 | Root rotation does not end the old root's authority for backdated records | architecture risk | medium | overstated | fixed | agent_os/portable/src/identity.rs; portable/tests/identity.rs; a_replaced_identity_key_cannot_backdate |
| 5 | Personal state is exposed to harvest-now-decrypt-later or sent in cleartext | known algorithm risk | high | confirmed | fixed | agent_os/crypto/src/tls.rs; agent_os/node/src/net.rs; a_classical_only_peer_cannot_connect |
| 6 | All authentication depends on P-256 with no algorithm agility | known algorithm risk | high | confirmed | fixed | agent_os/crypto/src/policy.rs; agent_os/crypto/src/sign.rs; one_valid_half_is_not_enough |
| 7 | expected_state_sha256 in sync-url checks only what the server says, not the imported bytes | verified defect | medium | confirmed | fixed | agent_os/node/src/handoff.rs; net.rs; sync_url_checks_every_pin_before_importing |
| 8 | Device-bound tokens are not enforced on GET /handoff without --require-device | verified defect | medium | confirmed | fixed | agent_os/node/src/net.rs; tests/network.rs; token_device_binding_guards_every_request |
| 9 | Key-agent signing puts the whole plaintext state in process arguments | verified defect | medium | confirmed | fixed | agent_os/node/src/keys.rs; agent_os/node/macos/key_agent.c; key_agent_reports_exact_results |
| 10 | init can overwrite an existing Keychain or Secret Service key after any lookup error | verified defect | medium | confirmed | fixed | agent_os/node/src/keys.rs; tests/keys.rs; a_failing_key_store_is_not_an_empty_one |
| 11 | Seeds and passphrases are exposed through command-line arguments | verified defect | medium | confirmed | fixed | agent_os/node/src/secrets.rs; agent_os/node/src/main.rs; secrets_are_refused_as_arguments_and_accepted_on_stdin |
| 12 | init --recovery-secret silently ignores the chosen key backend | verified defect | medium | confirmed | removed | agent_os/node/src/secrets.rs; agent_os/node/src/identity.rs |
| 13 | Recovery root derivation is weakly protected and cannot be reused for PQ keys as is | architecture risk | medium | confirmed | fixed | agent_os/crypto/src/recovery.rs; agent_os/crypto/src/sign.rs; derivation_is_deterministic_and_separated |
| 14 | 512-byte root key limit rejects ML-DSA public keys | verified defect | low | overstated | fixed | agent_os/crypto/src/sign.rs; agent_os/portable/src/identity.rs; a_key_request_must_prove_possession_for_that_device |
| 15 | TWPN1/TWPN2 decryption panics on a nonce length other than 12 | verified defect | low | confirmed | fixed | agent_os/node/src/migrate.rs; tests/migrate.rs; a_damaged_old_file_or_wrong_passphrase_changes_nothing |
| 16 | audit-import accepts segments from any signer and does not check head | verified defect | low | confirmed | fixed | agent_os/node/src/audit.rs; tests/handoff.rs; audit_import_needs_a_signer_from_our_own_log |
| 17 | The same public key can be enrolled under two device IDs | verified defect | low | confirmed | fixed | agent_os/portable/src/identity.rs; portable/tests/identity.rs; keys_are_never_used_twice |
| 18 | Bearer tokens are compared case-insensitively and not in constant time | verified defect | low | confirmed | fixed | agent_os/node/src/net.rs |
| 19 | adapters.sig has no domain separation, algorithm or signer field | architecture risk | low | confirmed | fixed | agent_os/node/src/policy_files.rs; agent_os/crypto/src/policy.rs |
| 20 | HTTP challenge is not bound to the server, request or connection | architecture risk | low | confirmed | limit | loopback test mode only; see RESIDUAL-RISKS |
| 21 | TLS session resumption skips the identity-book check for non-TRPT endpoints | unverified assumption | info | overstated | fixed | agent_os/crypto/src/tls.rs; agent_os/node/src/net.rs; a_revoked_device_is_cut_off_while_the_server_runs_again |
| 22 | state.bin is plaintext and unsigned, with default file permissions | architecture risk | medium | confirmed | fixed | agent_os/node/src/files.rs; agent_os/node/src/state.rs; everything_on_disk_is_private_and_the_state_is_sealed |
| 23 | Recorded sync sessions are decryptable by a future quantum computer | known algorithm risk | high | confirmed | fixed | agent_os/crypto/src/tls.rs; agent_os/sync/src/channel.rs; ordinary_tls_peers_cannot_connect |
| 24 | Dialer uploads the whole memory set before the responder proves its P-256 key | verified defect | medium | overstated | fixed | agent_os/sync/src/sync.rs; channel.rs; the_dialer_sends_nothing_to_a_listener_with_another_key |
| 25 | SAS can be matched offline by grinding the fingerprint field, with no repeated handshakes | verified defect | high | confirmed | fixed | agent_os/sync/src/pairing.rs; a_man_in_the_middle_gives_different_codes_and_cannot_finish |
| 26 | The user can confirm pairing by typing the code shown on the same screen | verified defect | medium | confirmed | fixed | agent_os/sync/src/pairing.rs; agent_os/android/src/com/inceptless/traceweave/SyncPanel.java; copying_the_digits_from_the_own_screen_does_not_confirm |
| 27 | Quantum attacker can forge both authentication layers and run a live MITM | known algorithm risk | high | confirmed | fixed | agent_os/crypto/src/tls.rs; agent_os/sync/src/channel.rs |
| 28 | TWX3 is not bound to the transport session or PeerIds | architecture risk | medium | confirmed | fixed | agent_os/crypto/src/tls.rs; agent_os/sync/src/channel.rs; the_listener_refuses_replayed_wrong_role_and_changed_proofs |
| 29 | Signature is created before the connection exists, blocking a live KEM transcript | architecture risk | medium | confirmed | fixed | agent_os/crypto_jni/src/lib.rs; agent_os/sync/src/channel.rs |
| 30 | TFB1 adds no authentication beyond Noise and uses a constant nonce | verified defect | low | confirmed | removed | agent_os/sync/src/channel.rs |
| 31 | No version or suite negotiation, and no stored minimum version | architecture risk | medium | confirmed | fixed | agent_os/sync/src/sync.rs; pairing.rs; another_protocol_version_is_refused |
| 32 | 512-byte key and signature limits reject every ML-DSA parameter set | verified defect | low | overstated | fixed | agent_os/crypto/src/sign.rs; agent_os/sync/src/channel.rs |
| 33 | CBOR integer-array encoding halves the real request limit and inflates PQ fields | verified defect | medium | confirmed | fixed | agent_os/sync/src/frame.rs; agent_os/sync/src/lib.rs; a_session_carries_several_requests_up_to_the_frame_limit |
| 34 | mDNS advertises a random PeerId, so discovered addresses should fail to dial | verified defect | medium | confirmed | fixed | agent_os/sync/src/discovery.rs; agent_os/sync/tests/discovery.rs |
| 35 | Responder does not audit binding rejections or recovery, contrary to the design document | verified defect | low | confirmed | fixed | SyncRunner.java; SyncFailure.java |
| 36 | JNI symbol names do not match the Java package, so the core cannot bind to the app | verified defect | low | overstated | removed | agent_os/core/src/lib.rs |
| 37 | Vault::init overwrites an existing vault with a new DEK | verified defect | medium | overstated | removed | agent_os/core/src/lib.rs; daemon.rs; vault_and_passphrase_sync_actions_do_not_exist |
| 38 | Vault envelope has no enforced version, suite id or authenticated header | verified defect | low | overstated | removed | agent_os/core/src/lib.rs |
| 39 | Sealed records carry no version or key identifier and look the same under two keys | architecture risk | low | overstated | removed | agent_os/core/src/lib.rs |
| 40 | Vault key material is only partly wiped and the vault cannot be locked | verified defect | low | confirmed | removed | agent_os/core/src/lib.rs; agent_os/core/src/sync.rs |
| 41 | Core P2P exchange is unauthenticated raw TCP with no check that the body is encrypted | architecture risk | low | overstated | removed | agent_os/core/src/sync.rs |
| 42 | Sync package confidentiality and authenticity rest only on passphrase entropy | known algorithm risk | low | overstated | removed | agent_os/core/src/sync.rs; daemon.rs |
| 43 | Legacy sync envelope v1 is still accepted without metadata authentication | architecture risk | low | confirmed | removed | agent_os/core/src/sync.rs |
| 44 | Agent-IR seal_hash is unkeyed, never verified, and ambiguously encoded | verified defect | low | confirmed | removed | agent_os/core/src/agent_ir.rs; README.md |
| 45 | Plugin id "." passes validation, and uninstalling it deletes the whole plugin directory | verified defect | low | confirmed | removed | agent_os/core/src/lib.rs |
| 46 | Plugins are installed and executed with no signature or integrity check | architecture risk | low | confirmed | removed | agent_os/core/src/lib.rs |
| 47 | Memory text is stored in plaintext in memory_history, including for deleted memories | verified defect | high | confirmed | fixed | AgentStore.java; testDeletedMemoryLeavesNothing |
| 48 | Audit truncation is erased by the next append, and older heads can be replayed | verified defect | medium | overstated | fixed | AuditAnchorSession.java; AuditAnchor.java; testTamperingIsFoundAndBlocks |
| 49 | Deleting the anchors and the state file makes a rewritten audit chain verify | verified defect | medium | confirmed | fixed | AuditAnchor.java; AgentStore.java; testWitnessMustFit |
| 50 | Anchor state is committed before the SQLite transaction and is not rolled back | verified defect | medium | confirmed | fixed | AuditAnchorSession.java; AgentStore.java; testCrashAroundCommit |
| 51 | DB and API-key Keystore keys do not set a key size, so they are probably AES-128 | unverified assumption | low | cannot-verify | fixed | KeystoreKeys.java; StoreKeys.java |
| 52 | Sealed DB blobs carry no version, algorithm or key identifier | architecture risk | medium | confirmed | fixed | SealedBlob.java; AgentStore.java; testValuesCannotBeMoved |
| 53 | Unkeyed SHA-256 of memory plaintext is stored next to the ciphertext | verified defect | medium | confirmed | fixed | AgentStore.java; KeyedMac.java |
| 54 | Cloud model TLS relies entirely on platform key exchange | external limitation | medium | confirmed | limit | CloudModelClient.java; security/THREAT-MODEL.md |
| 55 | Device identity is P-256 only and its message formats have no algorithm agility | known algorithm risk | high | confirmed | fixed | DeviceIdentity.java; DeviceKeyRecord.java; testIdentity |
| 56 | TAOS archive reader pins one KDF setting and ignores the version byte | architecture risk | medium | confirmed | fixed | ArchiveContainer.java; LegacyArchiveReader.java; testArchive |
| 57 | Native core JNI symbols use the pre-rename package, so the vault can never load | verified defect | low | overstated | removed | jni_api.rs; NativeAgentCore.java |
| 58 | Diagnostics export includes unsanitised crash messages although its note says otherwise | verified defect | medium | confirmed | fixed | CrashLog.java; CrashHistory.java; testCrashFilesKeepNoText |
| 59 | Screen query text and agent identities are written to logcat | verified defect | low | confirmed | fixed | logs hold fixed words only |
| 60 | API key ciphertext is not bound to its purpose or endpoint | architecture risk | low | confirmed | fixed | CloudModelConfig.java; EndpointName.java; testApiKey |
| 61 | No hardware or user-presence requirements on any Keystore key | architecture risk | low | confirmed | limit | protection level is reported, not required |
| 62 | Anchoring fails open when the Keystore key is unavailable | verified defect | low | confirmed | fixed | AuditAnchorSession.java; KeyedMac.java; testMissingKeysFail |
| 63 | Archive export under-counts records and can fail for users with many tombstones | verified defect | medium | confirmed | fixed | AgentStore.java |
| 64 | Cancelling the export picker after activity recreation dereferences a null Intent | verified defect | low | confirmed | fixed | MainActivity.java |
| 65 | Agent and companion identity depend on APK signing certificates | external limitation | low | confirmed | limit | each app pins the other certificate; see RESIDUAL-RISKS |
| 66 | Research branch: unsafe test entry points | verified defect | high | confirmed | not applicable | agent_os/android/AndroidManifest.xml |
| 67 | Research branch: TWPH3 signs classically, exposes the signature, and records no suite or KDF parameters | known algorithm risk | medium | confirmed | not applicable | The TWPH3 phone sealer is not on this branch. The replacement node format is outside this  |
| 68 | Owner approvals are ECDSA-only with no algorithm identifier or negotiation | known algorithm risk | medium | confirmed | fixed | android/src/com/inceptless/traceweave/edge/OwnerAuthentication.java; agent_os/crypto_jni/src/lib.rs; test_private_computation_approval |
| 69 | MPC privacy probably depends on elliptic-curve base OT, exposing recorded transcripts to a later quantum counterparty | unverified assumption | medium | cannot-verify | limit | native/private_alignment_probe/README.md; dependencies.json |
| 70 | TLS key-exchange group is neither required nor checked | architecture risk | low | overstated | fixed | native/private_alignment_probe/tls_io.h; tests/test_private_tls_channel.py; test_downgrades_are_refused |
| 71 | Groth16 over BLS12-381 loses soundness against a quantum attacker | known algorithm risk | low | confirmed | limit | native/zk_alignment/README.md; docs/zero_knowledge_alignment_protocol.md |
| 72 | Groth16 parameters come from a single-process local setup | external limitation | low | confirmed | limit | native/zk_alignment/README.md |
| 73 | TLS participant identity uses classical or unspecified certificate algorithms and private-key files named in argv | architecture risk | low | confirmed | partly | ML-DSA certificates and exact pins; keys remain PEM files |
| 74 | The spec gives a different compute-approval domain string from the code | verified defect | low | confirmed | fixed | docs/zero_knowledge_alignment_protocol.md; agent_os/crypto/src/policy.rs |
| 75 | Lifecycle probe and one owner fixture were left inconsistent by the rename | verified defect | low | confirmed | fixed | scripts/build_native_lifecycle_probe.py, scripts/verify_computation_restart_usb.py |
| 76 | Approval and Edge crypto tests are not run by CI | architecture risk | medium | confirmed | fixed | .github/workflows/agent-os-android.yml; scripts/ci/run_required_tests.py |
| 77 | Proof fixture intent is not limited to debuggable builds | verified defect | low | confirmed | fixed | android/src/com/inceptless/traceweave/edge/MainActivity.java; tests/test_edge_fixture_gate.py |
| 78 | Edge databases and snapshots rely only on platform storage encryption | architecture risk | low | confirmed | limit | docs/native_android_sdk.md |
| 79 | Privacy matter in a tracked file | verified defect | critical | confirmed | maintainer | not a cryptographic matter; reported directly |
| 80 | Release metadata, tags and commits are unsigned; only the APK is authenticated | architecture risk | high | confirmed | maintainer | the tool and the checks exist; the release key does not yet |
| 81 | APK update identity rests on one classical key with no rotation lineage | known algorithm risk | high | confirmed | limit | platform boundary; see RESIDUAL-RISKS |
| 82 | Location of the production signing store | verified defect | medium | overstated | maintainer | reported directly |
| 83 | Default Edge signing-key password is a public literal | unverified assumption | medium | cannot-verify | partly | no default password any more; an old local key must be replaced by its owner |
| 84 | Recovery drill reports verified:true when an expected key is absent | verified defect | medium | confirmed | fixed | scripts/recover_signing_archive.py; agent_os/tests/test_recover_signing_archive.py; test_full_drill_and_the_two_ways_to_lose_a_key |
| 85 | Signer checks require exactly one 'Signer #N' certificate | architecture risk | medium | confirmed | partly | the verifier reads lineage; each app still pins one digest of the other |
| 86 | Documented preflight accepts native libraries without source provenance | verified defect | medium | confirmed | fixed | agent_os/scripts/release_preflight_android.py; agent_os/scripts/build_sync_library_android.py |
| 87 | Post-release check never compares the remote SHA256SUMS | verified defect | low | overstated | fixed | agent_os/scripts/verify_github_release.py; test_release_verify.py |
| 88 | Packaging does not rebind the APK to the preflight result | verified defect | low | confirmed | fixed | agent_os/scripts/package_release_android.py; test_release_signature.py |
| 89 | Root pytest suite, including TFEDGE01 container tests, is not run in CI | verified defect | low | confirmed | fixed | CI job python-suites |
| 90 | Python and CI tool dependencies are not fully locked | architecture risk | medium | confirmed | partly | CI tools are pinned; system packages and research/ are not |
| 91 | cargo-deny does not restrict sources or banned crates | architecture risk | low | confirmed | fixed | deny.toml; scripts/ci/cargo_deny_all.sh; test_every_lock_file_is_covered |
| 92 | APK builds are not reproducible | architecture risk | low | confirmed | limit | inputs are recorded; no rebuild is compared |
| 93 | Signing backup container has no version agility, key id or purpose separation | architecture risk | medium | confirmed | partly | TFEDGE02 exists; moving the real backup is up to the maintainer |
| 94 | Keystore passwords are passed on process command lines | verified defect | low | confirmed | fixed | scripts/recover_signing_archive.py; scripts/build_native_android.py; test_recover_signing_archive |
| 95 | Owner public keys in approval fixtures are capped at 256 bytes and must be EC | architecture risk | low | overstated | fixed | scripts/owner_approval_fixture.py; scripts/preflight_private_computation_fixture.py; verify_guarded_private_sdk_usb |
| 96 | Plain device archives and unauthenticated manifest | architecture risk | medium | confirmed | fixed | scripts/archive_device_data.py; scripts/export_device_archive.py |
| 97 | Device identifiers in tracked files | verified defect | low | confirmed | partly | scripts are clean and guarded; dated records and history are unchanged |
| 98 | Signing documentation names conflicting keychain services | verified defect | low | confirmed | maintainer | documents name the conflict; only the owner can check |
| 99 | recover accepts a signed backup whose signer is vouched for only by the backup itself | verified defect | high | confirmed | fixed | agent_os/portable/src/identity.rs; agent_os/node/src/identity.rs |
| 100 | Self-asserted timestamps let a broken or stolen classical key backdate records past revocation and rotation | architecture risk | medium | overstated | fixed | agent_os/portable/src/identity.rs; agent_os/node/src/handoff.rs; a_revoked_device_is_refused_whatever_date_it_claims |
| 101 | TRPT key exchange has no post-quantum protection and carries plaintext state | known algorithm risk | high | confirmed | fixed | agent_os/crypto/src/tls.rs; agent_os/node/src/net.rs; negotiates_the_hybrid_group_and_shares_a_binding |
| 102 | TRPT runs in plaintext on any interface unless both sides pass --tls true | verified defect | medium | confirmed | fixed | agent_os/node/src/net.rs; tests/network.rs; trpt_pull_uses_a_device_bound_channel |
| 103 | The tests cited as evidence for I5, I6 and I7 run without TLS | verified defect | low | confirmed | fixed | agent_os/node/tests/network.rs; trpt_rejects_changed_misdirected_and_replayed_requests |
| 104 | TWAS1 segments are signed by the identity root, not the device, and enrollment is never checked | verified defect | medium | confirmed | fixed | agent_os/node/src/audit.rs; tests/handoff.rs; audit_segment_is_signed_and_verifiable |
| 105 | A bearer token alone can pull a handoff by default | verified defect | medium | confirmed | fixed | agent_os/node/src/net.rs; tests/network.rs; signed_challenge_guards_get_handoff |
| 106 | weave-record/1 cannot carry ML-DSA signatures even as ignored entries | external limitation | medium | overstated | limit | agent_os/weave_import/Cargo.toml; agent_os/node/src/weave.rs |
| 107 | Recovery derivation in code differs from the approved design | verified defect | medium | confirmed | fixed | agent_os/crypto/src/recovery.rs; agent_os/node/src/identity.rs |
| 108 | Two design documents disagree on whether the identity root may rotate | architecture risk | medium | confirmed | fixed | note in docs/device_key_rotation_plan_2026-11-14.md |
| 109 | Device identity, vector-clock actor and enrollment key are all derived from the P-256 public key | architecture risk | high | confirmed | fixed | agent_os/node/src/state.rs; agent_os/portable/src/identity.rs; ids_survive_every_key_change |
| 110 | Signed formats carry no algorithm or suite identifier | architecture risk | medium | confirmed | fixed | agent_os/node/src/handoff.rs; agent_os/crypto/src/sign.rs; round_trip_for_every_signing_purpose_and_no_other_purpose_verifies |
| 111 | TLS works only with exportable software device keys | architecture risk | medium | confirmed | fixed | agent_os/crypto/src/tls.rs; agent_os/node/src/keys.rs |
| 112 | The TWX3 wire format is not specified in the document that calls itself authoritative | verified defect | medium | confirmed | fixed | CRYPTO-ARCHITECTURE section 6; note in docs/sync_protocol_design.md |
| 113 | Fixed size limits reject post-quantum keys and signatures | architecture risk | low | overstated | removed | agent_os/crypto/src/sign.rs; agent_os/portable/src/identity.rs |
| 114 | Exports still default to PBKDF2 at 100,000 rounds | verified defect | low | confirmed | fixed | agent_os/node/src/handoff.rs; agent_os/crypto/src/envelope.rs; weak_settings_from_a_file_are_refused |
| 115 | Transport and architecture documents describe an earlier state | verified defect | low | confirmed | fixed | notes at the top of the old documents |
| 116 | security_threat_model residual risks are out of date | verified defect | low | confirmed | fixed | THREAT-MODEL; note in docs/security_threat_model.md |
| 117 | Bearer tokens are compared case-insensitively | verified defect | low | confirmed | fixed | agent_os/node/src/net.rs |
| 118 | The pairing code can be matched by an active attacker (already documented) | architecture risk | high | confirmed | fixed | agent_os/sync/src/pairing.rs; a_man_in_the_middle_gives_different_codes_and_cannot_finish |
| 119 | The release signing key has no rotation path | known algorithm risk | medium | confirmed | maintainer | a rotation path is documented; it needs the release key |
