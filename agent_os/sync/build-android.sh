#!/bin/sh
# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Build libtraceweave_sync.so for arm64 as the app ships it, without paths of the build machine.
# Needs ANDROID_NDK_HOME (26.3.11579264) and the 1.94.0 toolchain with the Android target.
set -eu
: "${ANDROID_NDK_HOME:?set it to the NDK folder}"
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
cargo_home=${CARGO_HOME:-$HOME/.cargo}
rust=$(rustup run 1.94.0 rustc --print sysroot)
tools=$(echo "$ANDROID_NDK_HOME"/toolchains/llvm/prebuilt/*/bin)
target=${CARGO_TARGET_DIR:-$here/target}

PATH="$rust/bin:$PATH"
export PATH
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$tools/aarch64-linux-android29-clang"
export CC_aarch64_linux_android="$tools/aarch64-linux-android29-clang"
export AR_aarch64_linux_android="$tools/llvm-ar"
export CFLAGS_aarch64_linux_android="-ffile-prefix-map=$cargo_home=/cargo -ffile-prefix-map=$target=/target"

cd "$here" # .cargo/config.toml sets the 16 KB page alignment; the flags below are added to it
cargo build --locked --release --target aarch64-linux-android --lib "$@" --config \
  "target.aarch64-linux-android.rustflags=['--remap-path-prefix=$cargo_home=/cargo','--remap-path-prefix=$root=/src','--remap-path-prefix=$target=/target','--remap-path-prefix=$rust=/rust']"

library="$target/aarch64-linux-android/release/libtraceweave_sync.so"
if "$tools/llvm-strings" "$library" | grep -F "$HOME" >/dev/null; then
  echo "the library contains paths of this machine" >&2
  exit 1
fi
if "$tools/llvm-readelf" -lW "$library" | grep ' LOAD ' | grep -v '0x4000$' >/dev/null; then
  echo "the library is not aligned to 16 KB pages" >&2
  exit 1
fi
echo "$library"
