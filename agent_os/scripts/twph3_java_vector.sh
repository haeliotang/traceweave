#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: Apache-2.0
#
# Cross-language TWPH3 check: a small Java/BouncyCastle writer produces a sealed handoff that the
# Rust node verifies and imports. This is the reference the Android exporter should follow.
#
# Requirements: java/javac 17+, a BouncyCastle provider jar, and the traceweave-node binary.
# Set BCPROV_JAR if the jar is not in the common Homebrew Android command-line-tools path.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
NODE="${TRACEWEAVE_NODE_BIN:-$ROOT/agent_os/node/target/debug/traceweave-node}"
BCPROV_JAR="${BCPROV_JAR:-/opt/homebrew/share/android-commandlinetools/cmdline-tools/latest/lib/external/org/bouncycastle/bcprov-jdk18on/1.79/bcprov-jdk18on-1.79.jar}"
WORK="${1:-$(mktemp -d -t traceweave-twph3-java)}"

if [[ ! -x "$NODE" ]]; then
  echo "traceweave-node not found at $NODE (set TRACEWEAVE_NODE_BIN)" >&2
  exit 1
fi
if ! command -v java >/dev/null || ! command -v javac >/dev/null; then
  echo "java/javac not found; skipping the Java TWPH3 vector" >&2
  exit 0
fi
if [[ ! -f "$BCPROV_JAR" ]]; then
  echo "BouncyCastle jar not found at $BCPROV_JAR (set BCPROV_JAR)" >&2
  exit 1
fi

CLASSES="$WORK/classes"
mkdir -p "$CLASSES" "$WORK/node"
javac -cp "$BCPROV_JAR" -d "$CLASSES" "$ROOT/agent_os/tools/java/Twph3Vector.java"

NOW="$(python3 -c 'import time; print(int(time.time()*1000))')"
"$NODE" init --dir "$WORK/node" --at "$NOW" >/dev/null
SPKI="$(java -cp "$CLASSES:$BCPROV_JAR" Twph3Vector "$WORK/node/state.bin" "$WORK/handoff.twph3" "java-vector-pass")"
"$NODE" trust --dir "$WORK/node" --device-id java-device --device-pubkey "$SPKI" --at "$((NOW + 1000))" >/dev/null
"$NODE" import-sealed --dir "$WORK/node" --in "$WORK/handoff.twph3" --passphrase "java-vector-pass" >/dev/null
"$NODE" verify-state --in "$WORK/handoff.twph3" --passphrase "java-vector-pass" \
  | python3 -c 'import json,sys; v=json.load(sys.stdin); assert v["signed"] is True, v; print("== PASS: Java TWPH3 verified by the Rust node, digest", v["plaintext_sha256"][:16])'
