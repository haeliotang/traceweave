<!-- SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com> -->
<!-- SPDX-License-Identifier: Apache-2.0 -->

# Hyphaweave public conformance vectors (subset)

Byte-for-byte copies of public `weave-record/1` conformance vectors from
`https://github.com/haeliotang/hyphaweave` at commit
`49dcb71428f56520bf0d4e059da1946ca7221c73` (the commit the import crate embeds):

- `vectors/container/<case>/` for the eleven cases the import tests run;
- `vectors/keys/keyset/*.json`: the published **test** key declarations (public keys and
  self-signatures only; no seed or private key was copied).

These keys are synthetic and published. They are test material only and never a trust root
outside the tests. `SHA256SUMS` lists every copied file; `tests/vectors.rs` checks it so a local
edit cannot pass unnoticed. Licence: Apache-2.0, as upstream.
