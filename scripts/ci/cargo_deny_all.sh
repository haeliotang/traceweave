#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# RustSec advisories, licences, sources and banned crates, for every tracked Cargo.lock.
# Usage: scripts/ci/cargo_deny_all.sh [advisories]
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
ONLY="${1:-}"
FAILED=()

check() { # folder, config, checks...
  local folder="$1" config="$2"
  shift 2
  echo "== $folder: $*"
  (cd "$ROOT/$folder" && cargo deny --locked --config "$ROOT/$config" check --hide-inclusion-graph "$@") ||
    FAILED+=("$folder ($*)")
}

COUNT=0
while IFS= read -r lock; do
  [[ -f "$ROOT/$lock" ]] || continue
  folder="$(dirname "$lock")"
  COUNT=$((COUNT + 1))
  if [[ "$ONLY" == advisories ]]; then
    check "$folder" deny.toml advisories
  else
    check "$folder" deny.toml advisories bans licenses sources
  fi
done < <(git -C "$ROOT" ls-files -- 'Cargo.lock' '*/Cargo.lock')

if [[ "$COUNT" -eq 0 ]]; then
  echo "no Cargo.lock found" >&2
  exit 1
fi
if [[ "${#FAILED[@]}" -gt 0 ]]; then
  printf 'FAILED: %s\n' "${FAILED[@]}" >&2
  exit 1
fi
echo "$COUNT lock files checked"
