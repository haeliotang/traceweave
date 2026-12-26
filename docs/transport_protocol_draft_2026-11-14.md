# Transport protocol draft: TRPT/1

> **Cryptography replaced (2026-12-27).** What this document says about TRPT/1, its certificates,
> channel binding and signatures is history. The current design is in
> [security/CRYPTO-ARCHITECTURE.md](../security/CRYPTO-ARCHITECTURE.md), section 5.4 (TRPT 2) and
> section 4 (channels). Reviews, tests and sign-offs of the old design do not carry over to the
> new one.

Status: **implemented** with TLS 1.3, device-key certificates and channel binding
(`trpt-pull` + `POST /trpt/handoff`):

- TLS 1.3 only, self-signed certificate per device key (no CA); the server checks the client SPKI
  against its identity book, the client pins the server SPKI;
- channel binding from `TLS-Exporter("EXPORTER-traceweave-channel-v1", "trpt", 32)` is carried in the
  signed request and checked by the server;
- requests and responses are signed (`traceweave-trpt-request-v1` /
  `traceweave-trpt-response-v1`), nonces are replay-checked from `<node>/trpt-nonces.json`, timestamps
  are bounded, and the signer must be enrolled and active **at the request time and again at
  `serve_now()`**, so revocation applies to the next request;
- client certificates are mandatory; each connection serves one request then closes;
- the handoff is carried as `body_hex` and verified against a pinned server key.

Deviations from the target design: no hostname validation (key pinning instead), no TLS-layer
revocation check (the server enforces revocation during the handshake), TLS 1.2 disabled. See
[the TLS/remote record](proof_trpt_tls_remote_2026-11-14.md). The rest of this document remains the
target design; it is not part of the frozen 0.1.5 transport.

## 1. Transport and identity

- TLS 1.3 with mutual authentication. Each side presents a self-signed certificate whose
  SubjectPublicKeyInfo **is** the enrolled device key; there is no CA.
- Each side verifies that the peer key is enrolled and not revoked at the request timestamp. A valid
  certificate for an unenrolled key is rejected.
- Channel binding: `cb = TLS-Exporter("EXPORTER-traceweave-channel-v1", "", 32)` computed after the
  handshake. Both sides include `cb` in every application request, so a MITM that terminates TLS on
  both sides cannot forward a signature.

## 2. Request envelope

Every request carries a JSON envelope (one per HTTP request) with:

| Field | Meaning |
| --- | --- |
| `version` | `1` |
| `method` | `GET` or `POST` |
| `path` | fixed endpoint path without identifiers (`/status`, `/protocol`, `/handoff`) |
| `body_sha256` | SHA-256 of the body, or 64 zeros for empty |
| `nonce` | 16 random bytes, hex; never reused per device |
| `timestamp_ms` | sender clock, big-endian semantics |
| `channel_binding` | `cb` from the handshake, hex |
| `signer_spki` | device SPKI that signed this envelope |
| `token` | optional short-lived authorization token (audience, expiry, label) |
| `signature` | DER ECDSA P-256 over `domain || canonical(envelope-without-signature)` |

`domain = "traceweave-trpt-request-v1"`. The canonical form is sorted-key JSON with no whitespace.
The server checks: timestamp within ±120 s, nonce unseen for that device, signer enrolled and active at
`timestamp_ms`, `channel_binding` equals its own `cb`, body digest matches.

## 3. Response envelope

| Field | Meaning |
| --- | --- |
| `version` | `1` |
| `status` | HTTP-like code |
| `body_sha256` | digest of the response body |
| `request_nonce` | echo of the request nonce |
| `state_audit_head` | server head when the response was produced |
| `server_spki` | server device SPKI |
| `signature` | DER ECDSA over `domain || canonical(fields)` |

`domain = "traceweave-trpt-response-v1"`. The client verifies the server key is the pinned device and
that `request_nonce` matches, which binds request and response.

## 4. Message flow

```
client                                  server
  |-- TLS 1.3 ClientHello (device cert) -->|
  |<-- ServerHello + server cert ----------|
  |-- Finished --------------------------->|
  |<-- Finished ---------------------------|
  |  cb = exporter(...) on both sides
  |-- GET /status  + signed envelope ------>|
  |<-- 200 + signed response --------------|
  |-- GET /handoff + signed envelope ------>|
  |<-- 200 + handoff + signed response ----|
  |-- POST /handoff (import) + signed ----->|
  |<-- 200 + import result + signed -------|
```

## 5. Errors

| Code | Reason |
| --- | --- |
| 400 | malformed envelope or body |
| 401 | missing/invalid signature or token |
| 403 | device not enrolled, revoked, or not active at timestamp |
| 409 | nonce replay |
| 412 | pin mismatch (device, identity, head, policy) |
| 426 | unsupported version (downgrade attempt) |
| 429 | rate limit |
| 500 | internal |

Errors are signed like normal responses; the server does not leak whether a device exists beyond the
403/409 distinction chosen by policy.

## 6. Versioning and downgrade

- The TLS handshake offers `trpt=1` in an ALPN protocol list. A peer that only offers a lower version
  is rejected unless the client explicitly allowed it.
- The envelope `version` is part of the signature; a mismatch with ALPN is a 426.
- Future versions add fields, never reinterpret existing ones; unknown fields are rejected.

## 7. State and tokens

- The server stores: its state copy, audit, enrolled device keys, nonce window, and optional
  short-lived tokens. It never stores device private keys or recovery material.
- Tokens are `{label, audience, expires_at, scopes}` signed by the server and bound to a device key;
  they are an authorization hint, not the credential.
- Device revocation invalidates its tokens at the next request and at the next handshake.

## 8. Test vectors

1. A signed request with a modified `path` fails signature verification.
2. Replaying the same nonce within the window returns 409.
3. A timestamp 10 minutes ahead returns 403.
4. A channel binding from another connection fails.
5. A server response with a different `request_nonce` is rejected.
6. A revoked device with a valid token gets 403 at the handshake.
7. An ALPN downgrade is rejected with 426.

## 9. Open questions

- certificate encoding for a raw SPKI (self-signed X.509 vs a raw-key TLS profile);
- whether the nonce window is per device or per (device, endpoint);
- how to bound server-side nonce storage;
- how to rotate a device key without rotating the identity root;
- whether POST bodies can stream, and how `body_sha256` is computed then.
