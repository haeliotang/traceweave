#!/bin/sh
# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Standing checks on cargo features (run in CI):
# 1. hyphaweave-verify's `test-hooks` feature (the §14.7 check-skip hook) is never enabled in
#    the import crate or in the node;
# 2. the node's default build does not carry the commit-point fault injection.
# Each check has a positive control that enables the feature on purpose, so an inert grep
# (for example a cargo tree output format change) fails instead of passing.
set -eu
cd "$(dirname "$0")/.."
CARGO=${CARGO:-cargo}  # may be a command with arguments, e.g. "rustup run 1.94.0 cargo"

fail() {
    echo "FAIL: $1" >&2
    exit 1
}

tree() {
    $CARGO tree --locked -e features "$@" 2>/dev/null
}

# 1. test-hooks.
lib=$(tree -i hyphaweave-verify)
printf '%s\n' "$lib" | grep -q '^hyphaweave-verify v' || fail "import crate: hyphaweave-verify not found in tree"
if printf '%s\n' "$lib" | grep -q 'test-hooks'; then
    printf '%s\n' "$lib" >&2
    fail "import crate enables hyphaweave-verify/test-hooks"
fi
control=$(tree -i hyphaweave-verify --features hyphaweave-verify/test-hooks)
printf '%s\n' "$control" | grep -q 'feature "test-hooks"' || fail "positive control did not observe test-hooks; check is inert"

node=$(cd ../node && tree -i hyphaweave-verify)
printf '%s\n' "$node" | grep -q '^hyphaweave-verify v' || fail "node: hyphaweave-verify not found in tree"
if printf '%s\n' "$node" | grep -q 'test-hooks'; then
    printf '%s\n' "$node" >&2
    fail "node enables hyphaweave-verify/test-hooks"
fi

# 2. fault injection.
node_default=$(cd ../node && tree -i traceweave-weave-import)
printf '%s\n' "$node_default" | grep -q '^traceweave-weave-import v' || fail "node: import crate not found in tree"
if printf '%s\n' "$node_default" | grep -q 'fault-injection'; then
    printf '%s\n' "$node_default" >&2
    fail "node default build carries the fault-injection feature"
fi
node_control=$(cd ../node && tree -i traceweave-weave-import --features weave-fault-injection)
printf '%s\n' "$node_control" | grep -q 'feature "fault-injection"' || fail "positive control did not observe fault-injection; check is inert"

echo "ok: no test-hooks (import crate, node); no fault-injection in the node default build; positive controls observed both"
