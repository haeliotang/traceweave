# Key lifecycle

Where keys live: `CRYPTO-ARCHITECTURE.md`, section 3.

| Event | Identity key | Device key | Recovery key | State key |
| --- | --- | --- | --- | --- |
| Create | `init` on the owner's node | on the device itself; a signed request goes to the owner | from the recovery code, shown once | with the state |
| Prove possession | signature inside the record that names it | signature inside the request | signature inside the genesis or record | – |
| Rotate | signed by the old **and** the new key | new request, signed into the log by the identity key | signed by the old and the new recovery key | reseal the state |
| Revoke | by replacement | identity key signs a revocation; final | by replacement | – |
| Lost | recovery code | revoke, then enrol a new one under a new id | rotate it while the old code still exists; without it, a new identity is the only way | restore from a backup |
| Destroyed | key store item deleted after the log shows the new key | app or node removal | paper destroyed | key store item deleted |

## Three different reasons to replace an identity key

1. **Migration** (`Scheduled`, `AlgorithmMigration`). The old key is healthy and signs its
   successor. Devices stay enrolled.
2. **Compromise** (`KeyLost`, `KeyCompromised`). The old key proves nothing. Only the recovery key
   signs. All devices are revoked and enrol again. After a theft the owner first goes back to the
   last good record; peers follow the recovery, not the longer log.
3. **Algorithm failure** (`AlgorithmFailure`). As in 2, but the new key must belong to a suite that
   does not contain the broken algorithm. The recovery key needs ML-DSA, ECDSA and SLH-DSA
   together, so a break of the lattice part does not let anyone forge a recovery.
   This version has one approved suite only. `recover` therefore refuses this reason, unless the
   user adds `--accept-same-suite true`: useful while the other half of the suite still holds.

What recovery does not do: it restores no grants and no authorisations. Tasks wait until the owner
authorises them again. Two different recoveries of one identity mean that the recovery code itself
leaked; nodes stop and ask.

## A leaked recovery code

`rotate-recovery-key` replaces it. From then on every node that knows the change refuses whatever
the old code signs, also a recovery that branches off before the change, and `--keep-records`
cannot go back behind it. Two limits remain, because nobody can prove a change to a node that has
not heard of it:

- A node that has not received the new log can still be taken over with the old code. Send the
  log to every node at once.
- A backup from before the change opens with the old code. Make a new backup and destroy old ones.

A node that was taken over reports a conflict when it meets the true log. It does not switch by
itself: recover it from a good backup in a new directory.

## Phones

Phones pair with each other and store the peer's full public key. They have no identity log yet.
Replacing a phone key therefore means pairing again; revoking a phone means removing the pairing
on the other phone.

## Rules

- A key is never used for a second purpose, and never comes back after rotation or revocation.
- A key store error stops the operation. It never leads to a new key.
- Secrets go through standard input or a file descriptor, are wiped from memory after use, and
  never appear in arguments, logs, errors or Git.
- Exporting a private key is not a feature. Backups contain state, not keys.
