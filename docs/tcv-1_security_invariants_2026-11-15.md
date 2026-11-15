<!--
SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
SPDX-License-Identifier: Apache-2.0
-->

# TCV-1: security invariants (frozen 2026-11-15)

These are the semantics the Portable Substrate must keep. A change that weakens one is a security
change, not a refactor, and needs an explicit note, a test, and a review of the threat model.

Status vocabulary: `PASS_HOST_SCOPE` means verified on the local host only; it is not production
acceptance and not an external reproduction.

## Invariants

| # | Invariant | Enforced by | Evidence |
| --- | --- | --- | --- |
| I1 | Personal identity root, device key and Agent Session are distinct; history can migrate without inheriting authority | `identity`, `recover`, grants, `needs_authorization` | identity/recovery tests, Proof H |
| I2 | A device is authenticated by its enrolled device key, not by a bearer token or a CA | TLS client cert verifier, `trust`/`revoke`, envelope signatures | `trpt_*`, import tests |
| I3 | TLS is 1.3 only; client certificates are mandatory; a client key not enrolled is refused | `trpt_server_config`, `TrptClientVerifier` | `trpt_tls_rejects_an_unregistered_client` |
| I4 | The channel binding is per connection and signed; a request moved to another connection is refused | TLS exporter, `trpt_handle_request` | `trpt_rejects_a_request_carried_to_another_connection` |
| I5 | Replay is refused across connections and process restarts | `trpt-nonces.json`, nonce + timestamp checks | `trpt_rejects_replays_across_restarts_and_old_timestamps` |
| I6 | Revocation applies at the next protected request, not only at the next handshake | `ensure_handoff_device_active(signed_at)` **and** `serve_now()` | `trpt_rechecks_revocation_on_every_request` |
| I7 | A connection serves one request and is then closed; there is no long-lived authorized session | server loop / `Connection: close` | `trpt_closes_the_connection_after_one_request` |
| I8 | Imported history does not grant local capabilities or effects | grants dropped on import, `needs_authorization` | import/grant tests |
| I9 | A step regression is fail-closed: refused by default, and explicit acceptance records a conflict | import guard + `--accept-incoming` | `import_refuses_to_regress_completed_steps` |
| I10 | Conflict domains are separate: memory candidates are not task conflicts; policies are true-wins with tombstones | `ConflictRecord`, policy merge | `docs/conflict_model_2026-11-14.md` |
| I11 | Pins cover device id/key, identity, audit head, policy digest, state hash and max age; pin files can be signed | `sync-url`, `import-*`, `pin-sign` | contract/CLI tests |
| I12 | The URL scheme is notation only; TLS is selected explicitly and never silently downgraded | `--tls true` required; `https://` rejected by the parser | code + README |
| I13 | Previews are read-only and report signer trust and policy deltas | `preview-import` | preview tests |

## Explicitly open (not invariants yet)

- first-use enrollment of a device key (current `trust` is out-of-band);
- TLS hostname validation (key pinning is the identity mechanism; they are different semantics);
- TLS session resumption/rehandshake behavior;
- long-lived connection revocation (I7 currently avoids the problem by closing);
- nonce retention derived from the timestamp window (today 600 s vs 120 s, with timestamp as the
  backstop);
- real Android database migration.

## Change rule

Any change to I1–I13 must state the invariant, add or update a negative test, and record the new
receipt. Removing a check "because tests pass" is not acceptable; the negative tests are the point.
