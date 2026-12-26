# Cryptographic policy

The machine-readable policy is `crypto-policy.json`; the code is `agent_os/crypto/src/policy.rs`.
A test fails if they differ. This page gives the reasons.

## States

- **Approved**: may create and accept.
- **Deprecated**: may be read by a `migrate` command, never created.
- **Forbidden**: refused everywhere.
- **External**: used by a platform or a third party. Listed in the inventory with an owner and a
  reason. Grants no authority inside Traceweave.

Unknown means refused.

`check_crypto.py` enforces this outside tests: no status permits a forbidden algorithm, a replaced
certificate check, or an algorithm name in Rust outside the capability layer. Exceptions are listed
there with a reason. "Deprecated" is accepted only for the readers of old data named there.

## Decisions

| Topic | Decision | Reason |
| --- | --- | --- |
| Key establishment | X25519MLKEM768 only | RFC 10024, recommended by IANA; hybrid; the one group every supported stack has. No classical group is offered, so nothing can be downgraded |
| Signatures | ML-DSA-65 with ECDSA P-256, composite | RFC 10073 is a published standard; P-256 can stay in phone and Mac key stores |
| Recovery | plus SLH-DSA-SHA2-192s | hash-based: another kind of mathematics for the one key that overrules all others. Large and slow, but used only a few times |
| Not chosen | FN-DSA, HQC | no final standard on 2026-12-26 |
| Not chosen | composite X.509 certificates in TLS | still a draft; the device statement in a certificate extension gives the same binding with published parts |
| Symmetric | AES-256-GCM, a new data key for each envelope | already strong enough; a key is used once, so nonces cannot repeat |
| Hashes | SHA-256 stays for the audit chain, SHA-384 for new labels and ids | SHA-256 is not weakened in a way that matters here; replacing it would only change history |
| Passphrases | Argon2id, 64 MiB, 3 passes, 4 lanes, at least 12 characters | RFC 9106, second recommended profile |
| Randomness | operating system / AWS-LC; an error stops the operation | |

## Transition dates (NIST IR 8547, final, October 2026)

ECDSA, EdDSA, RSA and ECDH are deprecated after 2030 and disallowed after 2035. In this project
they are already not accepted alone. The P-256 and X25519 halves may be removed by a new suite
number when policy requires pure post-quantum suites.

## Changing the policy

1. Check the standard and the library at their sources; note the date.
2. Add a suite number. Never change the meaning of an existing one.
3. Update `policy.rs`, `crypto-policy.json`, the inventory and the test vectors in one change.
4. Review again when a standard, advisory or library version used here changes, and at least every
   six months.
