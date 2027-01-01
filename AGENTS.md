# Engineering rules for agents and contributors

## Cryptography

These rules follow from `docs/adr_crypto_agility_2026-12-26.md`.

1. Use `agent_os/crypto`. Do not call a crypto library, name an algorithm or open a TLS
   configuration anywhere else. The exceptions are in the inventory: Android Keystore keys, the reader
   for old phone archives, the key agent, and the Edge channel and backup. Do not add one.
2. Pick a purpose from `policy::purpose`. A new kind of signed or sealed data needs a new purpose.
3. Refuse what you do not know: unknown suite, version, usage, extra bytes. Never fall back.
4. If a check, a key store or the random source fails, stop. Never continue in plaintext and never
   create a new identity because an old one could not be read.
5. Ask `IdentityBook::authorize` whether a key may act. Do not decide from a time a signer wrote.
6. No secrets in arguments, logs, errors, fixtures or Git. Tests make their own keys.
7. Changing a format means a new version number, new test vectors and an update of
   `security/CRYPTO-INVENTORY.json`. Do not edit old frozen specs or evidence, and do not carry an
   old sign-off over to a new revision.
8. Do not delete, skip or loosen a test to hide a security defect.
9. Write claims that match the evidence. Say what was not tested. Name external limits.

Check before you finish:

```bash
python3 security/check_crypto.py
```
