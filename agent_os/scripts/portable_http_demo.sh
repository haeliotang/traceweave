#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: Apache-2.0
#
# Reproducible network Portable Substrate demo on this machine:
#   A serves its state over the device channel (TLS 1.3 between enrolled devices, plus a token
#   bound to one device); B checks pins, pulls, and pushes its own state; A revokes B; B is
#   refused.
#
# Requirements: the traceweave-node binary (TRACEWEAVE_NODE_BIN).
set -euo pipefail
source "$(dirname "${BASH_SOURCE[0]}")/portable_demo_lib.sh"

WORK="${1:-$(mktemp -d -t traceweave-http.XXXXXX)}"
mkdir -p "$WORK"
A="$WORK/a"
B="$WORK/b"
PORT="$(python3 - <<'PY'
import socket
s = socket.socket()
s.bind(("127.0.0.1", 0))
print(s.getsockname()[1])
s.close()
PY
)"
SERVER_PID=""
stop_server() {
  if [[ -n "$SERVER_PID" ]]; then
    kill "$SERVER_PID" 2>/dev/null || true
    wait "$SERVER_PID" 2>/dev/null || true
    SERVER_PID=""
  fi
}
trap stop_server EXIT
echo "== workdir: $WORK (port $PORT)"

owner "$A"
"$NODE" init --dir "$B" --join true --key-files true >/dev/null
enrol "$A" "$B"
B_ID="$("$NODE" key --dir "$B" | field device_id)"
"$NODE" add-memory --dir "$A" --memory-id mem-a --content "memory from A" >/dev/null
"$NODE" add-memory --dir "$B" --memory-id mem-b --content "memory from B" >/dev/null
export DEMO_TOKEN="$(random_text)"
export DEMO_TOKENS="b-device:$DEMO_TOKEN:$B_ID"

serve() {
  "$NODE" serve --dir "$A" --port "$PORT" --tokens-env DEMO_TOKENS "$@" >"$WORK/serve.log" 2>&1 &
  SERVER_PID=$!
  python3 - "$PORT" <<'PY' || fail "the server did not start: $(cat "$WORK/serve.log")"
import socket, sys, time
for _ in range(100):
    try:
        socket.create_connection(("127.0.0.1", int(sys.argv[1])), timeout=0.2).close()
        break
    except OSError:
        time.sleep(0.1)
else:
    raise SystemExit(1)
PY
}
sync_b() {
  "$NODE" sync-url --dir "$B" --url "https://127.0.0.1:$PORT" --token-env DEMO_TOKEN --push true "$@"
}

# pin FILE [NAME VALUE]: what A is right now, with one value replaced
pin() {
  "$NODE" status --dir "$A" > "$WORK/status.json"
  python3 - "$WORK/status.json" "$@" <<'PY'
import json, sys
status = json.load(open(sys.argv[1]))
value = {
    "version": 1,
    "max_age_ms": 600000,
    "expected_device_id": status["device_id"],
    "expected_device_key_id": status["device_key_id"],
    "expected_identity": status["identity_id"],
    "expected_audit_head": status["audit_head"],
    "expected_policies_sha256": status["policies_sha256"],
    "expected_state_sha256": status["state_sha256"],
}
if len(sys.argv) > 3:
    assert sys.argv[3] in value
    value[sys.argv[3]] = sys.argv[4]
json.dump(value, open(sys.argv[2], "w"))
PY
}

echo "== a pin signed by the owner; an edited one is refused"
# Signing is itself an entry in A's audit chain, so the signed pin names the device and identity.
pin "$WORK/full.json"
python3 - "$WORK/full.json" "$WORK/pin.json" <<'PY'
import json, sys
pin = json.load(open(sys.argv[1]))
del pin["expected_audit_head"], pin["expected_state_sha256"]
json.dump(pin, open(sys.argv[2], "w"))
PY
"$NODE" pin-sign --dir "$A" --in "$WORK/pin.json" --out "$WORK/pin.signed.json" >/dev/null
sed 's/600000/600001/' "$WORK/pin.signed.json" > "$WORK/pin.edited.json"

serve --tls true
refused "pin signature does not verify" sync_b --pin-file "$WORK/pin.edited.json" --require-signed-pins true
refused "not signed" sync_b --pin-file "$WORK/pin.json" --require-signed-pins true

echo "== every wrong pin is refused"
ZERO64="$(printf '0%.0s' $(seq 64))"
ZERO96="$(printf '0%.0s' $(seq 96))"
wrong_pin() {
  pin "$WORK/wrong.json" "$1" "$2"
  refused "$3" sync_b --pin-file "$WORK/wrong.json"
}
wrong_pin expected_identity "$ZERO96" "identity mismatch"
wrong_pin expected_audit_head "$ZERO64" "audit head mismatch"
wrong_pin expected_device_id "node-0000000000000000" "device mismatch"
wrong_pin expected_policies_sha256 "$ZERO64" "policies mismatch"
wrong_pin expected_state_sha256 "$ZERO64" "state mismatch"
wrong_pin expected_device_key_id "$ZERO96" "tls"

echo "== a wrong token and plain HTTP are refused"
export DEMO_WRONG_TOKEN="$(random_text)"
refused "unauthorized" "$NODE" sync-url --dir "$B" --url "https://127.0.0.1:$PORT" --token-env DEMO_WRONG_TOKEN
refused "plain http is refused" "$NODE" sync-url --dir "$B" --url "http://127.0.0.1:$PORT" --token-env DEMO_TOKEN

echo "== B pulls and pushes"
sync_b --pin-file "$WORK/pin.signed.json" --require-signed-pins true --check-protocol true
stop_server
for node in "$A" "$B"; do
  [[ "$("$NODE" show --dir "$node" | field memories)" == "2" ]] || fail "expected 2 memories in $node"
done

echo "== A revokes B; B is refused"
"$NODE" revoke --dir "$A" --device-id "$B_ID" --reason demo >/dev/null
"$NODE" add-memory --dir "$B" --content "after revocation" >/dev/null
serve --tls true
if sync_b >/dev/null 2>&1; then fail "a revoked device could sync"; fi
grep -q "device is revoked: $B_ID" "$WORK/serve.log" || fail "refused for another reason: $(cat "$WORK/serve.log")"
stop_server
[[ "$("$NODE" show --dir "$A" | field memories)" == "2" ]] || fail "A took a memory from a revoked device"

"$NODE" verify --dir "$A" >/dev/null
"$NODE" verify --dir "$B" >/dev/null
echo "== PASS: encrypted sync between enrolled devices, pins and revocation"
