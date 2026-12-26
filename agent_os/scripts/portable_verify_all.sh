#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: Apache-2.0
#
# Local smoke command: substrate tests plus the three continuity/recovery demos.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
WORK="${1:-$(mktemp -d -t traceweave-verify)}"
TOOLCHAIN="${TRACEWEAVE_RUST_TOOLCHAIN:-1.94.0}"
CARGO=(cargo)
if command -v rustup >/dev/null 2>&1 && rustup run "$TOOLCHAIN" cargo --version >/dev/null 2>&1; then
  CARGO=(rustup run "$TOOLCHAIN" cargo)
fi
echo "== workdir: $WORK"

echo "== portable core tests"
(cd "$ROOT/agent_os/portable" && "${CARGO[@]}" test --locked)

echo "== reference node tests"
(cd "$ROOT/agent_os/node" && "${CARGO[@]}" test --locked)

echo "== continuity demo"
"$ROOT/agent_os/scripts/portable_continuity_demo.sh" "$WORK/continuity" >/dev/null

echo "== HTTP demo"
"$ROOT/agent_os/scripts/portable_http_demo.sh" "$WORK/http" >/dev/null

echo "== recovery demo"
"$ROOT/agent_os/scripts/portable_recovery_demo.sh" "$WORK/recovery" >/dev/null

echo "== PASS: tests and demos"
