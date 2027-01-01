<!--
SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
SPDX-License-Identifier: Apache-2.0
-->

# TRPT/1 two-host runbook (not yet executed)

> **Cryptography replaced (2026-12-27).** What this document says about TRPT/1, its commands and
> expected errors is history. The current design is in
> [security/CRYPTO-ARCHITECTURE.md](../security/CRYPTO-ARCHITECTURE.md), section 5.4 (TRPT 2). The
> commands below must be rewritten before anyone runs this. Reviews, tests and sign-offs of the
> old design do not carry over to the new one.

P1 in the review asks for two **physical** hosts. This runbook is ready, but no second host is
available in the current environment, so it has not been run and must not be reported as passed.

## Preconditions

- two hosts on the same network, both able to reach each other on a chosen port;
- the same `traceweave-node` build on both (record `sha256` of the binary);
- out-of-band exchange of each host's device public key (`key --dir`).

## Steps

On host A:

```sh
traceweave-node init --dir ~/tw-a
traceweave-node key --dir ~/tw-a            # send device_id + device_pubkey to B
traceweave-node trust --dir ~/tw-a --device-id <B id> --device-pubkey <B key>
traceweave-node add-memory --dir ~/tw-a --memory-id mem-1 --content "two-host"
traceweave-node serve --dir ~/tw-a --bind 0.0.0.0 --port 47840 \
  --tokens unused:token-unused-123456 --trpt true --tls true
```

On host B:

```sh
traceweave-node init --dir ~/tw-b
traceweave-node key --dir ~/tw-b            # send to A, trust on A first
traceweave-node trust --dir ~/tw-b --device-id <A id> --device-pubkey <A key>
traceweave-node trpt-pull --dir ~/tw-b --url http://<A LAN IP>:47840 \
  --expected-device-pubkey <A key> --tls true
```

Expected: `imported.memories_merged` 1, `trpt.channel_binding` 64 hex, `show` memories 1.

## Negative checks on the same pair

1. Revoke B on A, then repeat `trpt-pull`: must fail (TLS handshake or `revoked`).
2. Restart A (`serve` again), replay a saved request with `trpt-send`: must fail with `nonce replay`.
3. Rebuild a request with `trpt-build` using a channel binding from another connection and send with
   `trpt-send`: must fail with `channel binding mismatch`.

## Evidence to record

- both `key` outputs, binary SHA-256, LAN addresses (redact if needed);
- the pull JSON, `show`/`status` on B;
- each negative command and its error;
- wall-clock timestamps and whether either host restarted.

## Limits

- LAN only; no NAT, WAN, loss or reordering.
- Self-signed device certificates, no hostname validation.
- First trust is still manual/out-of-band.
