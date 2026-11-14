#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: Apache-2.0
#
# Reproducible PC-2 recovery drill:
#   A (personal identity root from a recovery secret) holds memories, a task and a grant;
#   B initializes with the same recovery secret, recovers the encrypted backup, and revokes A;
#   history migrates, grants do not, and A's later handoff is refused.
#
# Requirements: the traceweave-node binary (TRACEWEAVE_NODE_BIN).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
NODE="${TRACEWEAVE_NODE_BIN:-$ROOT/agent_os/node/target/debug/traceweave-node}"
if [[ ! -x "$NODE" ]]; then
  echo "traceweave-node not found at $NODE (set TRACEWEAVE_NODE_BIN)" >&2
  exit 1
fi
WORK="${1:-$(mktemp -d -t traceweave-recovery)}"
A="$WORK/a"
B="$WORK/b"
SECRET="demo-recovery-secret-0123456789"
PASS="demo-passphrase"
echo "== workdir: $WORK"

"$NODE" init --dir "$A" --at 1000 --recovery-secret "$SECRET" >/dev/null
"$NODE" add-memory --dir "$A" --memory-id mem-1 --content "survives recovery" --at 1100 >/dev/null
"$NODE" add-task --dir "$A" --task-id task-1 --goal "surviving task" \
  --steps "file.write:note.md" --at 1200 >/dev/null
"$NODE" authorize --dir "$A" --task task-1 --capability file.write --scope note.md --at 1300 >/dev/null

"$NODE" export --dir "$A" --out "$WORK/a.twpn" --passphrase "$PASS" --kdf argon2 >/dev/null

echo "== B recovers with the same recovery secret and revokes A"
"$NODE" init --dir "$B" --at 2000 --recovery-secret "$SECRET" >/dev/null
RECOVER="$("$NODE" recover --dir "$B" --in "$WORK/a.twpn" --passphrase "$PASS" \
  --revoke-others true --at 3000)"
echo "$RECOVER"
python3 - "$RECOVER" <<'PY'
import json, sys
value = json.loads(sys.argv[1])
assert value["memories"] == 1, value
assert value["tasks"] == 1, value
assert value["grants"] == 0, value
assert value["devices_revoked"] == 1, value
PY

TASK="$("$NODE" task --dir "$B" --task task-1)"
python3 - "$TASK" <<'PY'
import json, sys
value = json.loads(sys.argv[1])
assert value["needs_authorization"] is True, value
PY

echo "== re-authorize and continue the recovered task"
"$NODE" authorize --dir "$B" --task task-1 --capability file.write --scope note.md --at 3500 >/dev/null
"$NODE" effect-execute --dir "$B" --task task-1 --operation write-note --capability file.write \
  --scope note.md --content "recovered note" --at 3600 >/dev/null
[[ -f "$B/effects/note.md" ]] || { echo "FAIL: effect file was not written"; exit 1; }
if "$NODE" effect-execute --dir "$B" --task task-1 --operation write-note --capability file.write \
  --scope note.md --content "recovered note" --at 3650 >/dev/null 2>&1; then
  echo "FAIL: duplicate effect was accepted"
  exit 1
fi
"$NODE" complete-step --dir "$B" --task task-1 --index 0 --at 3700 >/dev/null
TASK2="$("$NODE" task --dir "$B" --task task-1)"
python3 - "$TASK2" <<'JSON'
import json, sys
value = json.loads(sys.argv[1])
assert value["status"] == "completed", value
assert value["needs_authorization"] is False, value
JSON

A_KEY="$("$NODE" key --dir "$A")"
A_ID="$(python3 -c 'import json,sys;print(json.loads(sys.argv[1])["device_id"])' "$A_KEY")"
echo "== A is revoked; its later handoff is refused"
"$NODE" sign-handoff --dir "$A" --out "$WORK/a.twph" --at 9500 >/dev/null
if "$NODE" import-signed --dir "$B" --in "$WORK/a.twph" >/dev/null 2>&1; then
  echo "FAIL: handoff from a revoked device succeeded"
  exit 1
fi
"$NODE" verify --dir "$B" >/dev/null
echo "== PASS: history migrated, grants dropped, A revoked"

handoff_case() {
  local name="$1" sealed="$2" base="$WORK/handoff-$1"
  local ha="$base/a" hb="$base/b"
  "$NODE" init --dir "$ha" --at 5000 --recovery-secret "$SECRET" >/dev/null
  "$NODE" add-memory --dir "$ha" --memory-id mem-1 --content "history via $name" --at 5100 >/dev/null
  local handoff="$base/a.twph"
  if [[ "$sealed" == "true" ]]; then
    handoff="$base/a.twph3"
    "$NODE" seal-handoff --dir "$ha" --out "$handoff" --passphrase "$PASS" --at 5200 >/dev/null
  else
    "$NODE" sign-handoff --dir "$ha" --out "$handoff" --at 5200 >/dev/null
  fi
  "$NODE" init --dir "$hb" --at 6000 --recovery-secret "$SECRET" >/dev/null
  local recovered
  if [[ "$sealed" == "true" ]]; then
    recovered="$("$NODE" recover --dir "$hb" --in "$handoff" --passphrase "$PASS" --revoke-others true --at 7000)"
  else
    recovered="$("$NODE" recover --dir "$hb" --in "$handoff" --revoke-others true --at 7000)"
  fi
  python3 - "$recovered" <<'JSON'
import json, sys
value = json.loads(sys.argv[1])
assert value["memories"] == 1, value
assert value["devices_revoked"] == 1, value
JSON
}

echo "== recovery from a signed handoff"
handoff_case signed false
echo "== recovery from a sealed handoff"
handoff_case sealed true
echo "== PASS: envelope and handoff recovery"
