#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: Apache-2.0
#
# Reproducible loopback-HTTP Portable Substrate demo:
#   A serves signed state behind a bearer token and a device challenge;
#   B pulls and pushes its own state; A revokes B; B's next push is refused.
#
# Requirements: the traceweave-node binary (TRACEWEAVE_NODE_BIN).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
NODE="${TRACEWEAVE_NODE_BIN:-$ROOT/agent_os/node/target/debug/traceweave-node}"
if [[ ! -x "$NODE" ]]; then
  echo "traceweave-node not found at $NODE (set TRACEWEAVE_NODE_BIN)" >&2
  exit 1
fi
WORK="${1:-$(mktemp -d -t traceweave-http)}"
A="$WORK/a"
B="$WORK/b"
TOKEN="demo-token-1234567890"
PORT="$(python3 - <<'PY'
import socket
s = socket.socket()
s.bind(("127.0.0.1", 0))
print(s.getsockname()[1])
s.close()
PY
)"
SERVER_PID=""
cleanup() {
  if [[ -n "$SERVER_PID" ]]; then kill "$SERVER_PID" 2>/dev/null || true; fi
}
trap cleanup EXIT
echo "== workdir: $WORK (port $PORT)"

"$NODE" init --dir "$A" --at 1000 >/dev/null
"$NODE" init --dir "$B" --at 1100 >/dev/null
"$NODE" add-memory --dir "$A" --memory-id mem-a --content "memory from A" --at 1200 >/dev/null
"$NODE" add-memory --dir "$B" --memory-id mem-b --content "memory from B" --at 1210 >/dev/null
A_KEY="$("$NODE" key --dir "$A")"
B_KEY="$("$NODE" key --dir "$B")"
A_ID="$(python3 -c 'import json,sys;print(json.loads(sys.argv[1])["device_id"])' "$A_KEY")"
A_SPKI="$(python3 -c 'import json,sys;print(json.loads(sys.argv[1])["device_pubkey"])' "$A_KEY")"
B_ID="$(python3 -c 'import json,sys;print(json.loads(sys.argv[1])["device_id"])' "$B_KEY")"
B_SPKI="$(python3 -c 'import json,sys;print(json.loads(sys.argv[1])["device_pubkey"])' "$B_KEY")"
"$NODE" trust --dir "$B" --device-id "$A_ID" --device-pubkey "$A_SPKI" --at 1400 >/dev/null
"$NODE" trust --dir "$A" --device-id "$B_ID" --device-pubkey "$B_SPKI" --at 1400 >/dev/null

echo "== A serves; B pulls with a signed challenge and pushes its own state"
"$NODE" serve --dir "$A" --port "$PORT" --tokens "b-device:$TOKEN:$B_ID" --require-device true >"$WORK/serve.log" 2>&1 &
SERVER_PID=$!
for _ in $(seq 1 40); do
  if python3 - "$PORT" <<'PY'
import socket, sys
try:
    s = socket.create_connection(("127.0.0.1", int(sys.argv[1])), timeout=0.2)
    s.close()
except OSError:
    raise SystemExit(1)
PY
  then break; fi
  sleep 0.1
done
"$NODE" key --dir "$A" > "$WORK/key.json"
"$NODE" status --dir "$A" > "$WORK/status.json"
python3 -c 'import json,sys; s=json.load(open(sys.argv[1])); k=json.load(open(sys.argv[2])); json.dump({"version":1,"max_age_ms":600000,"expected_device_id":s["device_id"],"expected_device_pubkey":k["device_pubkey"],"expected_identity":s["identity_fingerprint"],"expected_audit_head":s["audit_head"],"expected_policies_sha256":s["policies_sha256"],"expected_state_sha256":s["state_sha256"]}, open(sys.argv[3],"w"))' "$WORK/status.json" "$WORK/key.json" "$WORK/pin.json"
A_IDENTITY="$(python3 -c 'import json,sys;print(json.load(open(sys.argv[1]))["identity_pubkey"])' "$WORK/key.json")"
"$NODE" pin-sign --dir "$A" --in "$WORK/pin.json" --out "$WORK/pin.signed.json" >/dev/null
python3 -c 'import json,sys; s=json.load(open(sys.argv[1])); s["expected_identity"]="0"*64; json.dump(s, open(sys.argv[2],"w"))' "$WORK/pin.json" "$WORK/bad-pin.json"
if "$NODE" sync-url --dir "$B" --url "http://127.0.0.1:$PORT" --token "$TOKEN" --sign-requests true --push true --pin-file "$WORK/bad-pin.json" >/dev/null 2>&1; then
  echo "FAIL: a wrong identity pin was accepted"
  exit 1
fi
python3 -c 'import json,sys; s=json.load(open(sys.argv[1])); s["expected_audit_head"]="0"*64; json.dump(s, open(sys.argv[2],"w"))' "$WORK/pin.json" "$WORK/bad-head.json"
if "$NODE" sync-url --dir "$B" --url "http://127.0.0.1:$PORT" --token "$TOKEN" --sign-requests true --push true --pin-file "$WORK/bad-head.json" >/dev/null 2>&1; then
  echo "FAIL: a wrong audit-head pin was accepted"
  exit 1
fi
python3 -c 'import json,sys; s=json.load(open(sys.argv[1])); s["expected_device_id"]="node-0000000000000000"; json.dump(s, open(sys.argv[2],"w"))' "$WORK/pin.json" "$WORK/bad-device.json"
if "$NODE" sync-url --dir "$B" --url "http://127.0.0.1:$PORT" --token "$TOKEN" --sign-requests true --push true --pin-file "$WORK/bad-device.json" >/dev/null 2>&1; then
  echo "FAIL: a wrong device pin was accepted"
  exit 1
fi
python3 -c 'import json,sys; s=json.load(open(sys.argv[1])); s["expected_policies_sha256"]="0"*64; json.dump(s, open(sys.argv[2],"w"))' "$WORK/pin.json" "$WORK/bad-policies.json"
if "$NODE" sync-url --dir "$B" --url "http://127.0.0.1:$PORT" --token "$TOKEN" --sign-requests true --push true --pin-file "$WORK/bad-policies.json" >/dev/null 2>&1; then
  echo "FAIL: a wrong policy digest pin was accepted"
  exit 1
fi
python3 -c 'import json,sys; s=json.load(open(sys.argv[1])); s["expected_state_sha256"]="0"*64; json.dump(s, open(sys.argv[2],"w"))' "$WORK/pin.json" "$WORK/bad-state.json"
if "$NODE" sync-url --dir "$B" --url "http://127.0.0.1:$PORT" --token "$TOKEN" --sign-requests true --push true --pin-file "$WORK/bad-state.json" >/dev/null 2>&1; then
  echo "FAIL: a wrong state pin was accepted"
  exit 1
fi
python3 -c 'import json,sys; s=json.load(open(sys.argv[1])); s["expected_device_pubkey"]="00"; json.dump(s, open(sys.argv[2],"w"))' "$WORK/pin.json" "$WORK/bad-key.json"
if "$NODE" sync-url --dir "$B" --url "http://127.0.0.1:$PORT" --token "$TOKEN" --sign-requests true --push true --pin-file "$WORK/bad-key.json" >/dev/null 2>&1; then
  echo "FAIL: a wrong device-key pin was accepted"
  exit 1
fi
"$NODE" sync-url --dir "$B" --url "http://127.0.0.1:$PORT" --token "$TOKEN" --sign-requests true --push true --pin-file "$WORK/pin.signed.json" --expected-pin-signer "$A_IDENTITY" >/dev/null

A_MEMORIES="$("$NODE" show --dir "$A" | python3 -c 'import json,sys;print(json.load(sys.stdin)["memories"])')"
B_MEMORIES="$("$NODE" show --dir "$B" | python3 -c 'import json,sys;print(json.load(sys.stdin)["memories"])')"
[[ "$A_MEMORIES" == "2" && "$B_MEMORIES" == "2" ]] || { echo "FAIL: expected 2/2 memories, got $A_MEMORIES/$B_MEMORIES"; exit 1; }

echo "== A revokes B; B's next push is refused"
# Writes take the node lock, so stop the server before mutating A.
kill "$SERVER_PID" 2>/dev/null || true
wait "$SERVER_PID" 2>/dev/null || true
SERVER_PID=""
"$NODE" revoke --dir "$A" --device-id "$B_ID" --reason demo --at 5000 >/dev/null
"$NODE" serve --dir "$A" --port "$PORT" --tokens "b-device:$TOKEN:$B_ID" --require-device true >"$WORK/serve2.log" 2>&1 &
SERVER_PID=$!
for _ in $(seq 1 40); do
  if python3 - "$PORT" <<'PROBE'
import socket, sys
try:
    s = socket.create_connection(("127.0.0.1", int(sys.argv[1])), timeout=0.2)
    s.close()
except OSError:
    raise SystemExit(1)
PROBE
  then break; fi
  sleep 0.1
done
if "$NODE" status --dir "$A" > "$WORK/status.json"
python3 -c 'import json,sys; s=json.load(open(sys.argv[1])); json.dump({"version":1,"max_age_ms":600000,"expected_device_id":s["device_id"],"expected_identity":s["identity_fingerprint"],"expected_audit_head":s["audit_head"],"expected_policies_sha256":s["policies_sha256"],"expected_state_sha256":s["state_sha256"]}, open(sys.argv[2],"w"))' "$WORK/status.json" "$WORK/pin.json"
"$NODE" sync-url --dir "$B" --url "http://127.0.0.1:$PORT" --token "$TOKEN" --sign-requests true --push true --pin-file "$WORK/pin.json" >/dev/null 2>&1; then
  echo "FAIL: push from a revoked device succeeded"
  exit 1
fi

"$NODE" verify --dir "$A" >/dev/null
"$NODE" verify --dir "$B" >/dev/null
echo "== PASS: HTTP continuity, signed requests, and revocation"
