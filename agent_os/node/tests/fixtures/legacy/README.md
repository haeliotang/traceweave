<!-- SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com> -->
<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->

Test files in retired formats, passphrase `correct horse battery`. The `.json`, `.twpn1`,
`.twpn2`, `.twph1` and `.twph3` files were written by the node binary built before the
post-quantum migration, from a throwaway node. `.twph2` and `.taos` were written with an
independent implementation (Python `cryptography`); the old node binary opened the `.twph2` file.
Nothing in this repository can write these formats any more.
