# Android TWPH3 plan (G1)

> **Cryptography replaced (2026-12-27).** What this document says about TWPH2 and TWPH3 handoffs
> is history. The current design is in
> [security/CRYPTO-ARCHITECTURE.md](../security/CRYPTO-ARCHITECTURE.md), section 5.3 (format 4,
> `TWPH4`). There is no writer for the older formats, and only `migrate` reads them. Reviews,
> tests and sign-offs of the old design do not carry over to the new one.

Status: implemented and device-tested on an isolated variant. No Android code changes on `main`; the
frozen 0.1.5 app keeps PBKDF2. The writer lives on `trackb/production-export` (`0f06486`, isolated
variant `f8b6b2b`) and does not change the 0.1.5 database schema. A Pixel 6a round-trip passed with
synthetic data: TWPH3 export → macOS verify/import → post-revocation refusal; the 0.1.5 install was
left untouched. See [the device record](proof_trackb_twph3_device_2026-11-14.md).

## Goal

Teach the Track B Android exporter to emit **TWPH3** (Argon2id + AES-256-GCM) handoffs, while the
Android importer keeps reading **TWPH2** for backward compatibility. The host already accepts both.

## Wire format (must match the host exactly)

`TWPH3` is the sealed signed handoff consumed by `open_sealed_handoff` in
`agent_os/node/src/main.rs`:

| Field | Size | Notes |
| --- | --- | --- |
| magic | 5 | `TWPH3` |
| signed_at | 8 | big-endian i64 milliseconds |
| spki_len | 4 | big-endian u32 |
| spki | spki_len | DER SubjectPublicKeyInfo of the **device** key |
| sig_len | 4 | big-endian u32 |
| sig | sig_len | DER ECDSA P-256 over `domain || signed_at || state` |
| salt_len | 2 | big-endian u16; host uses 16 |
| salt | salt_len | random |
| nonce_len | 2 | big-endian u16; host uses 12 |
| nonce | nonce_len | random |
| ct_len | 4 | big-endian u32 |
| ciphertext | ct_len | AES-256-GCM over the canonical state, tag appended |

The **header** (everything before `ct_len`) is the GCM AAD, so any header edit fails decryption.
The key is `Argon2id(password = passphrase UTF-8, salt = salt, m = 19456 KiB, t = 2, p = 1, len = 32)`,
version `0x13`.

## Verified cross-language reference

`agent_os/tools/java/Twph3Vector.java` is a standalone Java 17 + BouncyCastle writer that emits the
layout above with a fixed seed, salt and nonce. `agent_os/scripts/twph3_java_vector.sh` compiles it,
has the Rust node verify and import the result, and prints PASS. This is the byte-level reference the
Android exporter should reproduce; the script needs a BouncyCastle jar (`BCPROV_JAR`) and is not part
of CI because of that dependency.

Two details that cost time and are easy to get wrong:

- the ECDSA signer hashes the message itself, so pass `SHA-256(message)` to BC's `ECDSASigner`;
- `SubjectPublicKeyInfoFactory` emits **explicit** curve parameters, which the host does not accept;
  encode the named-curve SPKI by hand (prefix `3059301306072a8648ce3d020106082a8648ce3d030107034200`).

## Implementation on the branch

Implemented in `agent_os/android/src/com/inceptless/traceweave/Twph3Sealer.java`: the exporter now
calls `Twph3Sealer.seal(...)` for passphrase exports (magic `TWPH3`, Argon2id + AES-256-GCM, header as
AAD). `agent_os/scripts/build_android.py` gained `--extra-classpath` (javac) and `--extra-dex` (d8)
so the packaging step can include the provider jar. A full branch build with BouncyCastle and a
throwaway keystore produced `agent-os.apk` (2,085,895 bytes) with v2/v3 signatures; the release
identity was not used.

1. Add BouncyCastle (`org.bouncycastle:bcprov-jdk18on`) on the Track B branch only and use
   `Argon2BytesGenerator` with `Argon2Parameters.ARGON2_id`, version `0x13`, m=19456, t=2, p=1.
   A pure-Java Argon2 is possible but slower and more code to audit; prefer the vetted provider.
2. In `PortableExportActivity` (branch), factor the current TWPH2 writer into `writeSealedHandoff`
   with a KDF parameter, then emit TWPH3 by default. Keep the TWPH2 writer for tests and for
   older hosts during the transition.
3. Keep the Android **importer** accepting both `TWPH2` and `TWPH3`; reject unknown magic with a
   clear error.
4. Zero key material and passphrase arrays after use; use `SecureRandom` for salt and nonce; never
   reuse a nonce or salt.
5. Do not touch the Room schema, the 0.1.5 wire format, or the release signing identity.

## Device round-trip prerequisites

The Pixel 6a is attached, but the branch APK is signed with a throwaway key while the installed 0.1.5
app uses the development release key. `adb install -r` would be refused; uninstalling would erase the
user's real tasks and memories. Two safe options, neither taken yet:

1. sign the branch APK with the existing development key (needs its password from the release
   runbook environment) and install over 0.1.5, then export from the existing data;
2. build a Track B variant with its own `applicationId` and absolute activity names so it can live
   beside 0.1.5; aapt2's `--rename-manifest-package` alone is not enough because relative activity
   names would point at classes in the old package.

Resolved on 2026-11-14 by option 2: the isolated `com.inceptless.traceweave.trackb` variant was
installed beside 0.1.5 and passed the round-trip (see
[the device record](proof_trackb_twph3_device_2026-11-14.md)). Proof 1 itself remains
`BLOCKED_BY_HARDWARE`.

## Tests

1. **JVM vector test** (no device): build a fixed state, salt, nonce and passphrase in a unit test,
   emit TWPH3, then verify the bytes with the host:
   `traceweave-node verify-state --in handoff.twph3 --passphrase ...` must report `signed: true`
   and the same `state_sha256`. The host side of this vector already exists:
   `twph3_layout_roundtrips_and_binds_the_header` in `agent_os/node/tests/cli.rs` constructs the
   exact layout with fixed salt `[7u8; 16]` and nonce `[9u8; 12]`, imports it, then proves a header
   edit fails the AAD check. The Android test should reproduce those bytes.
2. **Round-trip on the Pixel**: export TWPH3 from the branch app, import on the Mac node with
   `import-sealed`, and check memories/tasks/policies and zero grants.
3. **Negative**: wrong passphrase, one flipped ciphertext byte, one flipped header byte, truncated
   salt/nonce — all must fail before merge.
4. **Cost**: measure KDF wall time on the Pixel 6a; record it next to the TWPH2 number (600k PBKDF2)
   in the Proof H record if it is re-run.

## Compatibility and rollout

- Host already reads TWPH3, so the Mac side needs no change.
- Old Android builds keep writing TWPH2; new builds write TWPH3 by default.
- Nothing here changes 0.1.5 acceptance. Proof 1 remains `BLOCKED_BY_HARDWARE`, and no APK is
  released from the Track B branch.

## Risks

- Memory cost (19 MiB) on low-end devices; Argon2id is deliberately memory-hard.
- Provider licensing and APK size; check BouncyCastle's license before shipping.
- Nonce/salt reuse would be catastrophic; centralize generation in one helper.
- Mistaking `TWPH2` for `TWPH3` in tests would hide AAD or length bugs; assert the magic explicitly.
