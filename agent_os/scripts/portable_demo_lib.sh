# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: Apache-2.0
#
# Shared by the portable_*_demo.sh scripts. Everything here is throwaway: keys are plain files
# in the work folder, and the passphrase and token are made for one run.

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
NODE="${TRACEWEAVE_NODE_BIN:-$ROOT/agent_os/node/target/debug/traceweave-node}"
if [[ ! -x "$NODE" ]]; then
  echo "traceweave-node not found at $NODE (set TRACEWEAVE_NODE_BIN)" >&2
  exit 1
fi
umask 077

fail() {
  echo "FAIL: $1" >&2
  exit 1
}

# field NAME: one value of the JSON object on standard input
field() {
  python3 -c 'import json, sys; print(json.dumps(json.load(sys.stdin)[sys.argv[1]]).strip("\""))' "$1"
}

random_text() {
  python3 -c 'import secrets; print(secrets.token_hex(16))'
}

now_ms() {
  python3 -c 'import time; print(int(time.time() * 1000))'
}

# refused REASON COMMAND...: the command must fail, and for this reason
refused() {
  local reason="$1" output
  shift
  if output="$("$@" 2>&1)"; then
    fail "accepted, but should be refused ($reason)"
  fi
  [[ "$output" == *"$reason"* ]] || fail "refused for another reason than '$reason': $output"
  echo "refused as expected: $reason"
}

# owner DIR: a new identity. Its recovery code goes to DIR.code and nowhere else.
owner() {
  "$NODE" init --dir "$1" --key-files true | field recovery_code > "$1.code"
}

# enrol OWNER DEVICE: the owner's node trusts the device, the device takes over the identity log
enrol() {
  local key_id
  "$NODE" key-request --dir "$2" --out "$2.request" >/dev/null
  key_id="$("$NODE" key --dir "$2" | field device_key_id)"
  "$NODE" trust --dir "$1" --request "$2.request" --device-key-id "$key_id" >/dev/null
  "$NODE" identity-export --dir "$1" --out "$2.log" >/dev/null
  "$NODE" identity-import --dir "$2" --in "$2.log" \
    --identity-id "$("$NODE" key --dir "$1" | field identity_id)" >/dev/null
}
