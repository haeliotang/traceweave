# Transport threat model (G3)

> **Cryptography replaced (2026-12-27).** What this document says about channels, keys and planned
> controls is history. The current design is in
> [security/CRYPTO-ARCHITECTURE.md](../security/CRYPTO-ARCHITECTURE.md), section 4; the current
> threat model is [security/THREAT-MODEL.md](../security/THREAT-MODEL.md). Reviews, tests and
> sign-offs of the old design do not carry over to the new one.

Status: design only. HTTP is still loopback research code with bearer tokens; nothing here is
implemented, and the 0.1.5 release is unaffected.

## Assets and trust boundaries

| Asset | Where it lives | Why it matters |
| --- | --- | --- |
| personal identity root | recovery material / state identity book | decides which devices belong to the person |
| device key | device keystore or software key file | signs handoffs and HTTP requests |
| state (memories, tasks, policies, grants) | node `state.bin` | the continuous personal state |
| audit chain | `state.bin` | evidence of what happened |
| bearer tokens | server config | authorise HTTP calls today |

The trust boundary is the device key. A remote peer is trusted only as far as its enrolled device
key, its recorded audit head and its policy digest; a bearer token alone must never be enough to
change state.

## Adversaries

1. **Passive network attacker** — reads traffic, metadata, timing.
2. **Active MITM** — terminates or relays, tries downgrade or replay.
3. **Malicious or compromised peer** — holds a valid token or a revoked device key.
4. **Stolen device** — has the device key and local state until revoked.
5. **Server compromise** — has whatever the server stores.
6. **Operator error** — wrong pins, stale heads, misconfigured tokens.

## What loopback HTTP defends today

- bearer tokens with labels and optional device binding;
- a signed `/challenge` nonce for GET handoffs, so a token alone cannot pull a handoff;
- pinned device id, device public key, identity root, audit head, policy digest and max age;
- future-skew and stale-handoff guards;
- `Cache-Control: no-store`, `X-Content-Type-Options: nosniff`;
- audit records correlated with the state head.

## What it does not defend

- confidentiality or integrity **in transit** beyond loopback: no TLS, no channel binding;
- a stolen token on loopback can call `/status` and `/protocol`;
- replay on a non-loopback link, because there is no channel nonce binding the whole request;
- metadata leakage (who talks to whom, sizes, timing);
- a compromised server can serve stale state within the max-age window;
- denial of service is only bounded by connection/body caps.

## Proposed remote design

1. **Channel**: TLS 1.3 with mutual authentication, or a Noise XX handshake. The certificate or
   static key must be the enrolled **device** key, not a separate PKI identity, so device revocation
   also revokes transport access. Do not add a CA that can mint new devices.
2. **Channel binding**: bind the handshake transcript to the pinned identity root and audit head
   (`tls-exporter` or Noise handshake hash). A handoff accepted on a channel must name the same
   device key and head that the channel proved.
3. **No bearer tokens for state changes**: replace them with per-request signatures over
   `method || path || body_digest || nonce || timestamp || channel_binding`. Keep short-lived
   tokens only as an additional rate-limit/authorisation layer, never as the sole credential.
4. **Replay window**: monotonic nonce per device plus a bounded timestamp window; reject duplicates
   for the window. The current 2-minute future skew is reused.
5. **Downgrade protection**: the protocol version is part of the signed request; a peer that offers
   a lower version is rejected unless the client explicitly allowed it.
6. **Token rotation**: tokens carry an expiry and a label; rotation is an audited state change, and
   revocation of a device invalidates its tokens without touching other devices.
7. **Metadata**: do not send memory/task identifiers in URLs; use opaque request ids and POST bodies.
8. **Server compromise**: the server stores only what it needs (state copy, audit). It must not be
   able to mint device keys or alter the identity root. Recovery material stays offline.
9. **Stolen device**: revocation is honoured at the next handshake; already-issued handoffs are
   rejected by `signed_at` against `revoked_at` (already implemented).

A companion message-level draft (envelopes, flow, errors, versioning, test vectors) is in
[the transport protocol draft](transport_protocol_draft_2026-11-14.md).

## Test matrix for the future implementation

| Test | Expectation |
| --- | --- |
| MITM with a different key | handshake fails; no state change |
| replayed signed request | rejected by nonce/timestamp |
| downgrade offer | rejected; audit records the attempt |
| revoked device handshake | fails even with a valid token |
| pin mismatch on channel | fails before any body is read |
| server serves stale head | client pin/max-age rejects |
| token expiry/rotation | old token fails; rotation audited |

## Explicit non-goals

- hiding that two devices talk at all;
- protecting a device whose key is already compromised before revocation;
- replacing Proof 1: this is a transport design, not physical-device acceptance.
