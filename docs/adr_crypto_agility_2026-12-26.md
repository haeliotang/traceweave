# ADR: cryptographic agility and post-quantum suites

Date: 2026-12-26. Status: accepted on branch `security/pqc-migration`.

## Context

Identity, devices, handoffs, approvals and releases depended on P-256 or Ed25519 alone, and ids
were derived from those keys. Recorded traffic could be read by a future quantum computer. No
format said which algorithm it used.

## Decision

1. No algorithm is permanent. Ownership and identity are never bound to one key or algorithm.
2. Replacing an algorithm must not change ids, memories, tasks or evidence.
3. Policy is explicit, versioned and in one place. Anything it does not name is refused.
4. No silent downgrade and no negotiation of weaker options.
5. Published standards and maintained implementations only. No own primitives. One own combination:
   suite 0x0102 requires an SLH-DSA signature next to the published composite, so it can only be
   harder to forge than either.
6. Security claims say what was tested. Limits of platforms and others are written down.

The design is in `security/CRYPTO-ARCHITECTURE.md`, the choices in `security/CRYPTO-POLICY.md`.

## Alternatives

- **Keep the formats and add an optional post-quantum signature.** Refused: "optional" is a
  downgrade path, and there are no users to migrate.
- **Pure ML-DSA.** Refused for now: P-256 keys can stay in hardware key stores, and one new kind
  of mathematics should not carry everything.
- **Keep libp2p for phone sync.** Refused: its security handshake has no published hybrid
  variant, and only TCP and discovery were used.
- **Change every hash and cipher as well.** Refused: SHA-256 and AES-256-GCM were not the problem.

## Consequences

- Signatures are about 3.4 kB and public keys about 2 kB; formats and limits were changed.
- Old states and archives need an explicit migration. Devices and phones must enrol or pair again.
- Earlier protocol revisions, test vectors and sign-offs stay in the repository as history. They
  say nothing about the new revisions.
- Another project may adopt the same specification later. This repository does not depend on one.
