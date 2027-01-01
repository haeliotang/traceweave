#!/bin/sh
# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Upgrade-path check for an H1 pin change (see docs/weave_record_import_2026-11-15.md,
# "Upgrading H1"). Run by hand after changing the pin; it needs two node binaries, so it is not
# part of CI.
#
#   check_pin_upgrade.sh OLD_NODE NEW_NODE [VECTORS_DIR]
#
# OLD_NODE is a `traceweave-node` built at the previous pin, NEW_NODE one built at the new pin
# (build each from its own tree; check `sha256` of the binary against the tree it came from).
# The script
#   1. stores the public H1 vectors with OLD_NODE (init, weave-trust, weave-import);
#   2. runs `weave-verify` of NEW_NODE on a copy of that store;
#   3. requires exit 0 and "reproduced":true, and that every report OLD_NODE stored
#      (reports/<old rev>/<context>.json) is byte-identical to the report NEW_NODE wrote next
#      to it (reports/<new rev>/<context>.json), for every stored container. The one allowed
#      difference is the verifier package version: when OLD_VERIFIER_VERSION and
#      NEW_VERIFIER_VERSION are both set (so far H1 0.1.0 to 1.0.0, 1.0.0 to 1.0.1, and 1.0.1 to 1.0.2),
#      the old report must contain the line `"version": "<old>"` exactly once and must become
#      byte-identical to the new one after that line is rewritten to `"version": "<new>"`;
#   4. runs a positive control: a one-byte change to a report must be seen by the comparison.
# The old store is never rewritten by NEW_NODE: it works on the copy.
set -eu

[ $# -ge 2 ] || { echo "usage: $0 OLD_NODE NEW_NODE [VECTORS_DIR]" >&2; exit 2; }
old=$1
new=$2
here=$(cd "$(dirname "$0")" && pwd)
vectors=${3:-$here/../tests/fixtures/hyphaweave-7353a1f/vectors}
[ -x "$old" ] && [ -x "$new" ] || { echo "OLD_NODE and NEW_NODE must be executable files" >&2; exit 2; }
[ -d "$vectors/container" ] || { echo "no vectors at $vectors" >&2; exit 2; }

fail() {
    echo "FAIL: $1" >&2
    exit 1
}

scratch=$(mktemp -d "${TMPDIR:-/tmp}/pin-upgrade.XXXXXX")
trap 'rm -rf "$scratch"' EXIT INT TERM
store=$scratch/old-store
"$old" init --dir "$store" --at 1000 >/dev/null || fail "init"
"$old" weave-trust --dir "$store" --declaration "$vectors/keys/keyset/key-declared-human-1.json" --at 2000 >/dev/null \
    || fail "weave-trust"
at=3000
for input in \
    previous-device-key-target-context/previous-container \
    previous-device-key-target-context/container \
    l0-minimal/container \
    zip-valid/container.zip; do
    at=$((at + 100))
    "$old" weave-import --dir "$store" --in "$vectors/container/$input" --at "$at" \
        --accept-retired-format true >/dev/null \
        || fail "weave-import $input at the old pin"
done

old_reports=$(find "$store/weave/containers" -path '*/traceweave/reports/*/*.json' | wc -l | tr -d ' ')
[ "$old_reports" -ge 3 ] || fail "expected at least 3 stored reports, found $old_reports"

copy=$scratch/new-store
cp -R "$store" "$copy"
"$new" weave-verify --dir "$copy" >"$scratch/verify.json" || fail "weave-verify with the new node exited non-zero"
grep -q '"reproduced":true' "$scratch/verify.json" || fail "weave-verify did not report reproduced:true"

compared=0
for context in "$store"/weave/containers/*/traceweave/reports/*/*.json; do
    rev_dir=$(dirname "$context")
    rev=$(basename "$rev_dir")
    base=$(basename "$context")
    twdir=$(dirname "$rev_dir")
    found=0
    for other in "$copy/${twdir#"$store"/}"/*/"$base"; do
        [ -f "$other" ] || continue
        other_rev=$(basename "$(dirname "$other")")
        [ "$other_rev" != "$rev" ] || continue
        found=$((found + 1))
        expected=$context
        if [ -n "${OLD_VERIFIER_VERSION:-}" ] && [ -n "${NEW_VERIFIER_VERSION:-}" ]; then
            line="    \"version\": \"$OLD_VERIFIER_VERSION\""
            [ "$(grep -cxF "$line" "$context")" -eq 1 ] \
                || fail "report $base: expected the verifier version line ($OLD_VERIFIER_VERSION) exactly once"
            expected=$scratch/expected-$base
            # Literal whole-line replacement (awk string equality, no pattern): a `.` in a version
            # string is not a wildcard. The line occurs only in the `verifier` object: at four spaces
            # of indentation only the members of container, input, summary and verifier sit, and
            # only verifier has `version` (the grep above requires exactly one such line).
            awk -v old="$line" -v new="    \"version\": \"$NEW_VERIFIER_VERSION\"" '$0 == old { print new; next } { print }' "$context" >"$expected"
        fi
        cmp -s "$expected" "$other" || fail "report $base differs between $rev and $other_rev"
        compared=$((compared + 1))
    done
    [ "$found" -eq 1 ] || fail "report $base: expected one report of another pin next to $rev, found $found"
done
[ "$compared" -eq "$old_reports" ] || fail "compared $compared of $old_reports reports"

# Positive control: the comparison must notice a changed byte.
sample=$(find "$store/weave/containers" -path '*/traceweave/reports/*/*.json' | head -n 1)
cp "$sample" "$scratch/control.json"
printf ' ' >>"$scratch/control.json"
if cmp -s "$sample" "$scratch/control.json"; then
    fail "positive control: a changed report compared equal"
fi

if [ -n "${OLD_VERIFIER_VERSION:-}" ] && [ -n "${NEW_VERIFIER_VERSION:-}" ]; then
    echo "OK: $compared stored reports are byte-identical at the new pin except verifier.version $OLD_VERIFIER_VERSION to $NEW_VERIFIER_VERSION; weave-verify reproduced"
else
    echo "OK: $compared stored reports are byte-identical at the new pin; weave-verify reproduced"
fi
