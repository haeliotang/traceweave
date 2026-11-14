#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: Apache-2.0
#
# Reproducible Portable Substrate continuity demo:
#   Android-like state with payloads -> encrypted handoff to a second node ->
#   continue with a real local model -> revoke the source -> refuse its records.
#
# Requirements: the traceweave-node binary (TRACEWEAVE_NODE_BIN), Ollama with
# qwen2.5:1.5b for the model step. Without Ollama the synthesis step degrades
# to a deterministic record.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
NODE="${TRACEWEAVE_NODE_BIN:-$ROOT/agent_os/node/target/debug/traceweave-node}"
if [[ ! -x "$NODE" ]]; then
  echo "traceweave-node not found at $NODE (set TRACEWEAVE_NODE_BIN)" >&2
  exit 1
fi
WORK="${1:-$(mktemp -d -t traceweave-continuity)}"
A="$WORK/a"
B="$WORK/b"
PASS="demo-passphrase"
echo "== workdir: $WORK"

"$NODE" init --dir "$A" --at 1000 >/dev/null
"$NODE" add-memory --dir "$A" --memory-id mem-1 --content "demo memory one" --at 1100 >/dev/null
"$NODE" add-memory --dir "$A" --memory-id mem-2 --content "demo memory two" --at 1110 >/dev/null
"$NODE" add-task --dir "$A" --task-id demo-task --goal "read and synthesize a note" \
  --steps "demo.note.read:synthetic.welcome,builtin.synthesis:local_inference" --at 1200 >/dev/null
"$NODE" set-payload --dir "$A" --task demo-task --index 0 --text "note body" --at 1210 >/dev/null
"$NODE" set-payload --dir "$A" --task demo-task --index 1 --text "Say hello in one word." --at 1220 >/dev/null

"$NODE" init --dir "$B" --at 1300 >/dev/null
A_KEY="$("$NODE" key --dir "$A")"
A_ID="$(python3 -c 'import json,sys;print(json.loads(sys.argv[1])["device_id"])' "$A_KEY")"
A_SPKI="$(python3 -c 'import json,sys;print(json.loads(sys.argv[1])["device_pubkey"])' "$A_KEY")"
"$NODE" trust --dir "$B" --device-id "$A_ID" --device-pubkey "$A_SPKI" --at 1400 >/dev/null

echo "== an expired signed handoff is refused"
"$NODE" sign-handoff --dir "$A" --out "$WORK/expired.twph" --at 1000 >/dev/null
if "$NODE" import-signed --dir "$B" --in "$WORK/expired.twph" --max-age-ms 1000 >/dev/null 2>&1; then
  echo "FAIL: an expired handoff was accepted"
  exit 1
fi

echo "== a handoff signed in the future is refused"
FUTURE_AT=$(( $(python3 -c 'import time;print(int(time.time()*1000))') + 600000 ))
"$NODE" sign-handoff --dir "$A" --out "$WORK/future.twph" --at "$FUTURE_AT" >/dev/null
if "$NODE" import-signed --dir "$B" --in "$WORK/future.twph" >/dev/null 2>&1; then
  echo "FAIL: a future handoff was accepted"
  exit 1
fi

echo "== encrypted handoff (Argon2id)"
"$NODE" export --dir "$A" --out "$WORK/handoff.twpn" --passphrase "$PASS" --kdf argon2
"$NODE" import --dir "$B" --in "$WORK/handoff.twpn" --passphrase "$PASS" \
  --from-device "$A_ID" --signed-at 1220

echo "== continue on B"
for capability in demo.note.read builtin.synthesis; do
  scope="synthetic.welcome"
  [[ "$capability" == "builtin.synthesis" ]] && scope="local_inference"
  "$NODE" authorize --dir "$B" --task demo-task --capability "$capability" --scope "$scope" \
    --ttl-ms 600000 --at 1500 >/dev/null
done
"$NODE" authorize --dir "$B" --task demo-task --capability engine.run \
  --scope "ollama:qwen2.5:1.5b" --ttl-ms 600000 --at 1500 >/dev/null
"$NODE" run-plan --dir "$B" --task demo-task --at 1600
"$NODE" task --dir "$B" --task demo-task

echo "== revoke A and refuse post-revocation records"
"$NODE" revoke --dir "$B" --device-id "$A_ID" --reason "demo revocation" --at 1700 >/dev/null
"$NODE" add-memory --dir "$A" --content "after revocation" --at 1800 >/dev/null
"$NODE" export --dir "$A" --out "$WORK/late.twpn" --passphrase "$PASS" >/dev/null
if "$NODE" import --dir "$B" --in "$WORK/late.twpn" --passphrase "$PASS" \
  --from-device "$A_ID" --signed-at 1800 2>"$WORK/refusal.txt"; then
  echo "ERROR: revoked device was accepted" >&2
  exit 1
fi
echo "refused: $(cat "$WORK/refusal.txt")"

"$NODE" verify --dir "$B"
"$NODE" show --dir "$B"
echo "== demo completed"
