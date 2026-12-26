# Device key rotation plan (PC-2)

> **Cryptography replaced (2026-12-27).** What this document says about keys and rotation is
> history. The current design is in
> [security/CRYPTO-ARCHITECTURE.md](../security/CRYPTO-ARCHITECTURE.md), section 3. The line "the
> personal identity root does not rotate" no longer holds: the identity **id** is constant, while
> the identity key and the recovery key can be replaced, see
> [security/KEY-LIFECYCLE.md](../security/KEY-LIFECYCLE.md). Reviews, tests and sign-offs of the
> old design do not carry over to the new one.

Status: design only. No rotation command exists today; this is the contract a future command must
satisfy without weakening the identity model.

## What must not change

- the **personal identity root** (the recovery secret / root key) does not rotate;
- the audit chain is append-only: rotation is an event, not a reset;
- grants are per device: a rotated device starts with none;
- other devices keep their own keys and history.

## Two distinct cases

1. **Routine rotation** (hardware refresh, key hygiene): old device is still trusted and cooperates.
2. **Compromise rotation** (stolen or suspected key): old device must be treated as hostile; rotation
   must be possible with recovery material alone.

## Routine rotation

```
old device                              identity book
  |-- create new device key (keystore) -->|
  |-- rotation record signed by OLD key -->|  {old: enc(old_sk), new: spki_new, at}
  |-- enroll new device id -------------->|  devices[new] = Active
  |-- revoke old device ----------------->|  devices[old] = Revoked{at: now}
```

- the new key is enrolled with the same identity root;
- the old key is revoked at the rotation timestamp, so records it signs later are refused;
- tasks recovered on the new device need fresh grants (history migrates, authority does not);
- the audit chain gets `device-rotated:<old>:<new>:<at>` signed by the old key while it is still
  active.

## Compromise rotation

There is no cooperating old key. The path is recovery:

1. restore the encrypted state on a new device with the recovery material;
2. `recover` keeps the identity root, drops grants, forces `needs_authorization` (already implemented);
3. the lost device is revoked at `now`; any handoff it signs afterwards is refused, and pre-revocation
   history remains readable;
4. re-enroll the new device and re-authorize the tasks that should continue.

The open question is whether the new device should carry a **rotation proof** signed by the identity
root, so peers can distinguish "recovered by the owner" from "a fresh node that imported a copy".
The current model trusts the identity root; adding a root signature over `{old_device, new_device, at}`
would make the event portable.

## Invariants and tests

| Invariant | Test |
| --- | --- |
| root unchanged after rotation | `status.identity_fingerprint` before/after equal |
| old device refused after revocation | signed handoff at `at >= revoked_at` fails |
| pre-revocation history accepted | handoff at `at < revoked_at` imports |
| grants do not follow the key | rotated device has zero grants; tasks need authorization |
| audit append-only | chain length grows; head links to previous entry |
| recovery without old key works | `recover` with recovery material on a new node |
| no private key export | rotation never serializes a private key |

## Open questions

- should rotation be a device-local command or an identity-book operation that peers co-sign?
- how long should the old device remain "revoked but history-readable"?
- do we need a `device_key_history` field in the identity book for offline verification?
- how does recovery-secret rotation interact with device rotation (two separate roots)?
