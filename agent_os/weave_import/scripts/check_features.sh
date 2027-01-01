#!/bin/sh
# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Standing checks on cargo features (run in CI):
# 1. hyphaweave-verify's `test-hooks` feature (the §14.7 check-skip hook) is never enabled in
#    the import crate or in the node;
# 2. the node's default build does not carry the fault injection (cargo tree, and the built
#    binary for the intake point).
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

# 1. test-hooks. Version 2.0.0, for weave-record/2, has no such feature; both must be in the tree.
lib=$(tree -i hyphaweave-verify@1.0.2)
printf '%s\n' "$lib" | grep -q '^hyphaweave-verify v' || fail "import crate: hyphaweave-verify not found in tree"
if printf '%s\n' "$lib" | grep -q 'test-hooks'; then
    printf '%s\n' "$lib" >&2
    fail "import crate enables hyphaweave-verify/test-hooks"
fi
control=$(tree -i hyphaweave-verify@1.0.2 --features hyphaweave-verify/test-hooks)
printf '%s\n' "$control" | grep -q 'feature "test-hooks"' || fail "positive control did not observe test-hooks; check is inert"

node=$(cd ../node && tree -i hyphaweave-verify@1.0.2)
printf '%s\n' "$node" | grep -q '^hyphaweave-verify v' || fail "node: hyphaweave-verify not found in tree"
if printf '%s\n' "$node" | grep -q 'test-hooks'; then
    printf '%s\n' "$node" >&2
    fail "node enables hyphaweave-verify/test-hooks"
fi

for crate in . ../node; do
    second=$(cd "$crate" && tree -i hyphaweave-verify@2.0.0)
    printf '%s\n' "$second" | grep -q '^hyphaweave-verify v2.0.0' || fail "$crate: hyphaweave-verify 2.0.0 not found in tree"
    if printf '%s\n' "$second" | grep -q 'hooks\|ablat'; then
        fail "$crate enables a test feature of hyphaweave-verify 2.0.0"
    fi
done

# 2. fault injection.
node_default=$(cd ../node && tree -i traceweave-weave-import)
printf '%s\n' "$node_default" | grep -q '^traceweave-weave-import v' || fail "node: import crate not found in tree"
if printf '%s\n' "$node_default" | grep -q 'fault-injection'; then
    printf '%s\n' "$node_default" >&2
    fail "node default build carries the fault-injection feature"
fi
node_control=$(cd ../node && tree -i traceweave-weave-import --features weave-fault-injection)
printf '%s\n' "$node_control" | grep -q 'feature "fault-injection"' || fail "positive control did not observe fault-injection; check is inert"

# 3. The same, on the built binary: the per-file intake point (between the lstat and the open)
# reads TRACEWEAVE_WEAVE_FAULT_DELAY_PATH only when compiled in. The default node binary must not
# contain that name; the fault-injection build must (positive control).
node_bin() {
    (cd ../node && $CARGO build --locked --bin traceweave-node --message-format=json "$@" 2>/dev/null) |
        grep -o '"executable":"[^"]*traceweave-node"' | tail -n 1 | sed 's/^"executable":"//; s/"$//'
}
default_bin=$(node_bin)
[ -n "$default_bin" ] && [ -f "$default_bin" ] || fail "node default build: binary not found"
if grep -aq TRACEWEAVE_WEAVE_FAULT_DELAY_PATH "$default_bin"; then
    fail "node default binary carries the intake fault point ($default_bin)"
fi
fault_bin=$(node_bin --features weave-fault-injection)
[ -n "$fault_bin" ] && [ -f "$fault_bin" ] || fail "node fault-injection build: binary not found"
grep -aq TRACEWEAVE_WEAVE_FAULT_DELAY_PATH "$fault_bin" ||
    fail "positive control did not find the intake fault point in the fault-injection binary; check is inert"

echo "ok: no test-hooks (import crate, node); no fault-injection in the node default build or binary; positive controls observed all"
