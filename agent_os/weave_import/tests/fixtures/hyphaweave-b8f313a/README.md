<!-- SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com> -->
<!-- SPDX-License-Identifier: Apache-2.0 -->

# Two forged containers that version 1 calls valid (S-20)

Byte-for-byte copies from `https://github.com/haeliotang/hyphaweave` at commit
`b8f313a13791b89541ceac30b378e8863ac54d73` (tag `v2.0.0`), directory `archive/v1/vectors/key-lifecycle/`.
In each, a key that nobody declared signs an erasure as `human`. The verifier of 1.0.2, which the import
crate embeds, reports `valid`. This is why `weave-record/1` is retired.

The keyset files of both cases are identical to those in `../hyphaweave-7353a1f/vectors/keys/keyset/` and are
not copied again. The keys are synthetic and published. `SHA256SUMS` lists every copied file. Licence: Apache-2.0, as
upstream.
