#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: Apache-2.0
#
# Reproducible Portable Substrate continuity demo:
#   state with step payloads -> sealed handoff to a second node -> continue with a real local
#   model -> the owner revokes the source -> its records are refused.
#
# Requirements: the traceweave-node binary (TRACEWEAVE_NODE_BIN), Ollama with qwen2.5:1.5b for
# the model step. Without Ollama the synthesis step degrades to a deterministic record.
set -euo pipefail
source "$(dirname "${BASH_SOURCE[0]}")/portable_demo_lib.sh"

WORK="${1:-$(mktemp -d -t traceweave-continuity.XXXXXX)}"
mkdir -p "$WORK"
A="$WORK/a"
B="$WORK/b"
export DEMO_PASSPHRASE="$(random_text)"
export DEMO_WRONG_PASSPHRASE="$(random_text)"
echo "== workdir: $WORK"

# B owns the identity, so that B can revoke A.
owner "$B"
"$NODE" init --dir "$A" --join true --key-files true >/dev/null
enrol "$B" "$A"
A_ID="$("$NODE" key --dir "$A" | field device_id)"
B_ID="$("$NODE" key --dir "$B" | field device_id)"

"$NODE" add-memory --dir "$A" --memory-id mem-1 --content "demo memory one" >/dev/null
"$NODE" add-memory --dir "$A" --memory-id mem-2 --content "demo memory two" >/dev/null
"$NODE" add-task --dir "$A" --task-id demo-task --goal "read and synthesize a note" \
  --steps "demo.note.read:synthetic.welcome,builtin.synthesis:local_inference" >/dev/null
"$NODE" set-payload --dir "$A" --task demo-task --index 0 --text "note body" >/dev/null
"$NODE" set-payload --dir "$A" --task demo-task --index 1 --text "Say hello in one word." >/dev/null

seal() {
  local out="$1"
  shift
  "$NODE" seal-handoff --dir "$A" --to "$B_ID" --out "$out" --passphrase-env DEMO_PASSPHRASE "$@" >/dev/null
}
import() {
  "$NODE" import-handoff --dir "$B" --in "$1" --passphrase-env "${2:-DEMO_PASSPHRASE}" "${@:3}"
}

echo "== a passphrase in the arguments is refused"
refused "command line arguments" "$NODE" seal-handoff --dir "$A" --to "$B_ID" --out "$WORK/x" --passphrase demo

echo "== handoffs that are too old, from the future, damaged or replayed are refused"
seal "$WORK/old.twph" --at "$(( $(now_ms) - 60000 ))"
refused "too old" import "$WORK/old.twph" DEMO_PASSPHRASE --max-age-ms 1000
seal "$WORK/future.twph" --at "$(( $(now_ms) + 600000 ))"
refused "in the future" import "$WORK/future.twph"
seal "$WORK/handoff.twph"
refused "sealed handoff" import "$WORK/handoff.twph" DEMO_WRONG_PASSPHRASE
python3 - "$WORK/handoff.twph" "$WORK/damaged.twph" <<'PY'
import sys
data = bytearray(open(sys.argv[1], "rb").read())
data[len(data) // 2] ^= 1
open(sys.argv[2], "wb").write(data)
PY
refused "sealed handoff" import "$WORK/damaged.twph"

echo "== sealed handoff"
import "$WORK/handoff.twph"
refused "not newer" import "$WORK/handoff.twph"

echo "== continue on B"
for grant in demo.note.read=synthetic.welcome builtin.synthesis=local_inference engine.run=ollama:qwen2.5:1.5b; do
  "$NODE" authorize --dir "$B" --task demo-task --capability "${grant%%=*}" --scope "${grant#*=}" \
    --ttl-ms 600000 >/dev/null
done
"$NODE" run-plan --dir "$B" --task demo-task
"$NODE" task --dir "$B" --task demo-task

echo "== revoke A and refuse what it sends later"
"$NODE" revoke --dir "$B" --device-id "$A_ID" --reason "demo revocation" >/dev/null
"$NODE" add-memory --dir "$A" --content "after revocation" >/dev/null
seal "$WORK/late.twph"
refused "handoff refused" import "$WORK/late.twph"
[[ "$("$NODE" show --dir "$B" | field memories)" == "2" ]] || fail "B took a memory from a revoked device"

"$NODE" verify --dir "$B"
"$NODE" show --dir "$B"
echo "== PASS: sealed handoff, continuation and revocation"
