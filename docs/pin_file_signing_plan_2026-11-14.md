# Pin file signing plan (G9)

> **Cryptography replaced (2026-12-27).** What this document says about the signature and format
> of pin files is history. The current design is in
> [security/CRYPTO-ARCHITECTURE.md](../security/CRYPTO-ARCHITECTURE.md), section 5.6. Reviews,
> tests and sign-offs of the old design do not carry over to the new one.

Status: implemented for the identity-key case. `pin-sign` signs a pin file with the node identity
key, and `sync-url` verifies signed envelopes before any network access when
`--expected-pin-signer` is supplied; `--require-signed-pins true` refuses plain files. The identity
key is the root key as used elsewhere in the node, not an offline HSM.

## What signing can and cannot fix

A signature proves the pin file came from a holder of a key. It does **not** help if the attacker can
also replace the key material or the expected signer. The useful cases are:

- a pin file carried over an untrusted channel (chat, USB, cloud sync) where the signer is already
  trusted on the client;
- detecting accidental edits;
- letting a stronger offline key bless the pins while the daily device key stays online.

It does **not** protect against malware that can rewrite both the pin file and the client's trust
configuration.

## Which key should sign

| Option | Strength | Problem |
| --- | --- | --- |
| node device key | easy; already loaded | the same online key the pins are meant to constrain |
| personal identity root (offline) | strongest | signing needs the recovery material; a manual step |
| dedicated pin-signing key, pinned at first use | good | needs a TOFU or enrollment story |

Recommended: sign with the **identity root** when recovery material is at hand; otherwise allow the
device key but require the client to pin the signer explicitly. Never trust a signer embedded in the
file itself.

## Envelope

```json
{
  "version": 1,
  "pin": { "version": 1, "expected_identity": "...", "expected_audit_head": "..." },
  "signer_spki": "<hex DER>",
  "signature": "<hex DER ECDSA P-256>"
}
```

Signature input: `domain || canonical(pin)` where
`domain = "traceweave-pin-file-v1"` and canonical JSON is sorted-key, no whitespace, UTF-8. The
`version` field is part of the signed object.

## Client behaviour

1. Read the file. If it has `pin`/`signer_spki`/`signature`, treat it as signed; otherwise as plain
   (current behaviour) and print a warning.
2. Verify the signature **before** any network access, using `--pin-signer <spki-hex>` or
   `--expected-pin-signer`. If the signer does not match the pinned value, refuse.
3. Validate the inner pin object exactly as today (keys, hex lengths, max age).
4. Refuse unknown top-level keys; refuse extra keys inside `pin`.

## Test matrix

| Test | Expectation |
| --- | --- |
| signed pin, correct signer | accepted, pins applied |
| signed pin, tampered `expected_audit_head` | signature fails before network |
| signed pin, different signer | refused before network |
| plain pin without `--require-signed-pins` | accepted with a warning |
| plain pin with `--require-signed-pins true` | refused |
| malformed envelope | refused |

## Open questions

- where the identity-root signing key lives on a desktop client;
- whether `pin-sign` is a node command or a separate offline tool;
- key rotation of the pin-signing key;
- whether to bind the pin to a specific peer URL.
