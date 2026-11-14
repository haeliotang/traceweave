<!--
SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
SPDX-License-Identifier: Apache-2.0
-->

# TRPT/1 over TLS 1.3 and a non-loopback path (2026-11-14)

## Implementation

- rustls 0.23 with the ring provider, TLS 1.3 only.
- Each side presents a self-signed certificate whose SPKI is its **device key**; there is no CA.
- The server verifies the client certificate SPKI against its identity book (enrolled and active at
  handshake time); the client verifies the server SPKI against the pinned
  `--expected-device-pubkey`.
- Channel binding: `TLS-Exporter("EXPORTER-traceweave-channel-v1", "trpt", 32)` on both sides; the
  hex value is carried in the signed TRPT request and checked by the server.
- Nonces are persisted in `<node>/trpt-nonces.json` and pruned after 600 s.
- TLS 1.2 is refused by the verifier.

## Tests

`agent_os/node/tests/cli.rs`:

- `trpt_pull_over_tls_uses_a_device_bound_channel` — TLS pull imports a memory, channel binding is 64
  hex characters and not the loopback placeholder;
- `trpt_tls_refuses_a_server_key_mismatch` — a client pinning the wrong server key fails during the
  handshake.

Node suite: **123 tests**, all passing (2026-11-14).

## Non-loopback run

```
server: serve --dir A --bind 0.0.0.0 --port 47840 --tokens ... --trpt true --tls true
client: trpt-pull --dir B --url http://192.168.0.32:47840 \
          --expected-device-pubkey <A device key> --tls true
result: remote_imported 1, channel_binding length 64
```

The two nodes were separate processes with separate state directories, connected through the Mac's
LAN address rather than loopback. It is still **one physical machine**; this is not a two-host WAN
test and says nothing about NAT, firewalls, or long-haul loss.

## Limitations

- Self-signed device certificates and a custom verifier; no hostname validation, no revocation check
  at the TLS layer (revocation is enforced by the server's identity book during the handshake).
- No forward-secret identity binding beyond TLS 1.3 itself; the device key signs the certificate, and
  the TRPT envelope is still signed separately.
- Nonce storage is a single JSON file with no compaction beyond the time prune.
- `--bind 0.0.0.0` is opt-in and still research code.
