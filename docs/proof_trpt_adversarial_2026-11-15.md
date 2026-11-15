<!--
SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
SPDX-License-Identifier: Apache-2.0
-->

# TRPT/1 adversarial checks (2026-11-15)

Targeted negative tests for the TRPT/1 transport, kept separate from the happy-path tests. They use
three diagnostic commands that are test tooling, not a product API:

- `trpt-build`: sign an envelope with explicit channel binding, nonce and timestamp;
- `trpt-send`: send a saved envelope (optionally over TLS), optionally twice on one connection;
- `trpt-channel`: complete a TLS handshake and print the exporter value.

## Results

| Check | Test | Result |
| --- | --- | --- |
| request moved to another TLS connection | `trpt_rejects_a_request_carried_to_another_connection` | **403 channel binding mismatch** |
| second request on the same connection | `trpt_closes_the_connection_after_one_request` | first 200, second not 200 (connection closed) |
| replay after a server restart | `trpt_rejects_replays_across_restarts_and_old_timestamps` | **403 nonce replay** from `trpt-nonces.json` |
| request older than the nonce window | same test | **403 timestamp outside the window** |
| revoked device's next request | `trpt_rechecks_revocation_on_every_request` | **403 revoked**, even though the envelope was signed before revocation |
| unregistered client with the right server key | `trpt_tls_rejects_an_unregistered_client` | handshake/request rejected |
| pinned server key mismatch | `trpt_tls_refuses_a_server_key_mismatch` | handshake rejected |
| happy path | `trpt_pull_over_tls_uses_a_device_bound_channel` | imported, binding 64 hex |

Node suite after these tests: **128 tests**, all passing.

## Semantics these tests establish

- The exporter value is per connection: signing it into the envelope makes a request non-transferable
  to another connection.
- The server handles one request per connection and closes it; a second request is not served.
- Replay protection survives a process restart because nonces are persisted; after the 600 s nonce
  prune the 120 s timestamp window still refuses the old request.
- Revocation is checked twice: at the request timestamp (history rule) and at `serve_now()` (current
  authority). A device revoked after signing cannot use that signature next.
- TLS client certificates are mandatory; an unregistered client is refused.

## Known gaps

- There is no long-lived connection to revoke mid-session: every request uses a fresh connection and
  the server closes it. Per-request revocation is therefore the operative rule; a future keep-alive
  transport must re-check on each request or drop the session. The same-connection test proves the
  **single-request connection lifecycle**, not a cryptographic nonce rejection on a second request
  within one connection.
- TLS session resumption/rehandshake is not exercised (each CLI invocation is a fresh process).
- The 600 s nonce retention is longer than the 120 s request window; the timestamp guard is what
  covers requests after the prune. The two windows are consistent today but not derived from one
  constant.
- First trust is still out-of-band (`trust` with an SPKI); there is no signed first-use enrollment.
- `--tls` must be explicit; the URL scheme is only an address notation and never silently selects
  plaintext when TLS is requested.
