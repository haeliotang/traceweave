#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: Apache-2.0
#
# Reproducible PC-2 recovery drill:
#   A owns the identity and holds a memory, a task and a grant; A is lost;
#   B takes the identity back from the sealed backup with the recovery code;
#   history migrates, grants do not, and nothing A signs later is accepted.
#
# Requirements: the traceweave-node binary (TRACEWEAVE_NODE_BIN).
set -euo pipefail
source "$(dirname "${BASH_SOURCE[0]}")/portable_demo_lib.sh"

WORK="${1:-$(mktemp -d -t traceweave-recovery.XXXXXX)}"
mkdir -p "$WORK"
A="$WORK/a"
B="$WORK/b"
C="$WORK/c"
export DEMO_PASSPHRASE="$(random_text)"
echo "== workdir: $WORK"

owner "$A"
owner "$WORK/stranger"
IDENTITY="$("$NODE" key --dir "$A" | field identity_id)"
A_ID="$("$NODE" key --dir "$A" | field device_id)"
"$NODE" init --dir "$C" --join true --key-files true >/dev/null
enrol "$A" "$C"
C_ID="$("$NODE" key --dir "$C" | field device_id)"
"$NODE" add-memory --dir "$A" --memory-id mem-1 --content "survives recovery" >/dev/null
"$NODE" add-task --dir "$A" --task-id task-1 --goal "surviving task" --steps "file.write:note.md" >/dev/null
"$NODE" authorize --dir "$A" --task task-1 --capability file.write --scope note.md >/dev/null

"$NODE" export --dir "$A" --out "$WORK/a.backup" --passphrase-env DEMO_PASSPHRASE >/dev/null
"$NODE" seal-handoff --dir "$A" --to "$C_ID" --out "$WORK/a.twph" --passphrase-env DEMO_PASSPHRASE >/dev/null

recover() {
  "$NODE" recover --dir "$B" --key-files true --in "$1" --passphrase-env DEMO_PASSPHRASE \
    --identity-id "$2" --reason key-lost --recovery-code-file "$3"
}

echo "== recovery needs the backup, the identity id and the current code"
refused "recovery code does not match" recover "$WORK/a.backup" "$IDENTITY" "$WORK/stranger.code"
refused "identity id mismatch" recover "$WORK/a.backup" "$(printf '0%.0s' $(seq 96))" "$A.code"
refused "not a backup" recover "$WORK/a.twph" "$IDENTITY" "$A.code"
[[ ! -e "$B" ]] || fail "a refused recovery left a node behind"

echo "== B recovers; the old devices are revoked"
recover "$WORK/a.backup" "$IDENTITY" "$A.code" | tee "$WORK/recovered.json"
python3 - "$WORK/recovered.json" "$IDENTITY" <<'PY'
import json, sys
value = json.load(open(sys.argv[1]))
wanted = {"identity_id": sys.argv[2], "memories": 1, "tasks": 1, "grants": 0, "devices_revoked": 2, "records_discarded": 0}
assert {name: value[name] for name in wanted} == wanted, value
PY
[[ "$("$NODE" task --dir "$B" --task task-1 | field needs_authorization)" == "true" ]] || fail "the task kept its authority"

echo "== re-authorize and continue the recovered task"
effect() {
  "$NODE" effect-execute --dir "$B" --task task-1 --operation write-note --capability file.write \
    --scope note.md --content "recovered note"
}
if effect >/dev/null 2>&1; then fail "an effect ran without a new grant"; fi
"$NODE" authorize --dir "$B" --task task-1 --capability file.write --scope note.md >/dev/null
effect >/dev/null
[[ -f "$B/effects/note.md" ]] || fail "the effect file was not written"
if effect >/dev/null 2>&1; then fail "a duplicate effect was accepted"; fi
"$NODE" complete-step --dir "$B" --task task-1 --index 0 >/dev/null
"$NODE" task --dir "$B" --task task-1 > "$WORK/task.json"
[[ "$(field status < "$WORK/task.json")" == "completed" ]] || fail "the task is not completed"
[[ "$(field needs_authorization < "$WORK/task.json")" == "false" ]] || fail "the task still needs authorization"

echo "== C learns of the recovery; A and its old handoff are refused"
"$NODE" identity-export --dir "$B" --out "$WORK/b.log" >/dev/null
"$NODE" identity-import --dir "$C" --in "$WORK/b.log" >/dev/null
[[ "$("$NODE" key --dir "$C" | field device_status)" == "revoked" ]] || fail "C still counts as active"
refused "handoff refused" "$NODE" import-handoff --dir "$C" --in "$WORK/a.twph" --passphrase-env DEMO_PASSPHRASE
"$NODE" verify-state --in "$WORK/a.twph" --passphrase-env DEMO_PASSPHRASE --dir "$B" > "$WORK/old.json"
python3 - "$WORK/old.json" "$A_ID" <<'PY'
import json, sys
sender = json.load(open(sys.argv[1]))["sender"]
assert sender["device_id"] == sys.argv[2] and sender["status_in_our_log"] == "revoked", sender
PY

echo "== the recovery code can be replaced; the old one stops working"
"$NODE" rotate-recovery-key --dir "$B" --recovery-code-file "$A.code" | field recovery_code > "$B.code"
refused "not the current recovery code" "$NODE" rotate-recovery-key --dir "$B" --recovery-code-file "$A.code"

"$NODE" verify --dir "$B" >/dev/null
echo "== PASS: history migrated, grants dropped, old devices revoked"
