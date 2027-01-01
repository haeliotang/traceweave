#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later

"""Build libtraceweave_sync.so for Android with pinned tools, and record what it was built from.

The report binds the library to its sources, Cargo.lock, compiler and NDK. The release scripts
refuse a library whose report does not match the current tree.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tomllib

ROOT = Path(__file__).resolve().parents[2]
RUST = "1.94.0"
NDK = "26.3.11579264"
TARGET = "aarch64-linux-android"
API = 29
LIBRARY = "libtraceweave_sync.so"
REPORT = "sync_library_build.json"
PAGE = 16384


def sha256(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def crate_folders(root):
    """The sync crate and every crate it reaches through a path dependency."""
    found, queue = [], [(root / "agent_os/sync").resolve()]
    while queue:
        crate = queue.pop()
        if crate in found:
            continue
        found.append(crate)
        manifest = tomllib.loads((crate / "Cargo.toml").read_text())
        tables = [manifest, *manifest.get("target", {}).values()]
        for table in tables:
            for kind in ("dependencies", "build-dependencies"):
                queue += [(crate / entry["path"]).resolve() for entry in table.get(kind, {}).values()
                          if isinstance(entry, dict) and "path" in entry]
    return found


def source_digests(root):
    root = root.resolve()
    files = [root / "agent_os/sync/Cargo.lock"]
    for crate in crate_folders(root):
        files += [crate / "Cargo.toml", *crate.glob("build.rs"), *crate.glob(".cargo/config.toml")]
        files += [path for path in (crate / "src").rglob("*") if path.is_file()]
    return {str(path.relative_to(root)): sha256(path) for path in sorted(set(files))}


def validate_sync_runtime(runtime, root=ROOT):
    """Raise unless `runtime` is the recorded output of this script for the current sources."""
    runtime = Path(runtime)
    if runtime.name != LIBRARY:
        raise ValueError(f"Sync runtime must be named {LIBRARY}")
    report = json.loads((runtime.parent / REPORT).read_text())
    if (report.get("format") != 1 or report.get("target") != TARGET or report.get("android_api") != API
            or report.get("ndk") != NDK or not str(report.get("rustc", "")).startswith(f"rustc {RUST} ")
            or report.get("profile") != "release" or report.get("locked") is not True
            or report.get("runtime_sha256") != sha256(runtime)
            or report.get("source_sha256") != source_digests(root)):
        raise ValueError("Sync runtime provenance does not match the pinned tools and current sources")


def build_environment(ndk, toolchain_bin, target_dir):
    revision = re.search(r"(?m)^Pkg\.Revision\s*=\s*(\S+)$", (ndk / "source.properties").read_text())
    if revision is None or revision[1] != NDK:
        raise SystemExit(f"Android NDK {NDK} is required")
    compilers = list((ndk / "toolchains/llvm/prebuilt").glob(f"*/bin/{TARGET}{API}-clang"))
    if len(compilers) != 1:
        raise SystemExit("Android NDK compiler is missing or ambiguous")
    clang = compilers[0]
    env = {name: os.environ[name] for name in ("PATH", "HOME", "CARGO_HOME", "RUSTUP_HOME", "TMPDIR", "LANG")
           if name in os.environ}
    # A second cargo or rustc on PATH may lack the Android target.
    env["PATH"] = str(toolchain_bin) + os.pathsep + env.get("PATH", "")
    env.update({
        "CARGO_TARGET_DIR": str(target_dir),
        "CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER": str(clang),
        "CC_aarch64_linux_android": str(clang),
        "CXX_aarch64_linux_android": str(clang) + "++",
        "AR_aarch64_linux_android": str(clang.parent / "llvm-ar"),
        "ANDROID_NDK_ROOT": str(ndk),
    })
    return env, clang.parent


def check_library(path, tools):
    """Every LOAD segment must suit 16 KiB pages."""
    segments = subprocess.check_output([str(tools / "llvm-readelf"), "-lW", str(path)], text=True)
    alignments = [int(line.split()[-1], 16) for line in segments.splitlines() if line.strip().startswith("LOAD")]
    if not alignments or any(value % PAGE for value in alignments):
        raise SystemExit("The library is not aligned for 16 KiB pages")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ndk", type=Path, required=True)
    parser.add_argument("--output-dir", type=Path, required=True)
    parser.add_argument("--target-dir", type=Path, help="cargo target directory; default: $CARGO_TARGET_DIR or agent_os/build/sync-target")
    parser.add_argument("--jobs", type=int, default=4)
    args = parser.parse_args()
    rustc = Path(subprocess.check_output(["rustup", "which", "--toolchain", RUST, "rustc"], text=True).strip())
    target_dir = args.target_dir or Path(os.environ.get("CARGO_TARGET_DIR") or ROOT / "agent_os/build/sync-target")
    env, tools = build_environment(args.ndk.resolve(), rustc.parent, target_dir.resolve())
    before = source_digests(ROOT)
    crate = ROOT / "agent_os/sync"
    # From the crate folder, so that its .cargo/config.toml (page size) applies.
    subprocess.run([str(rustc.parent / "cargo"), "build", "--release", "--locked", "--lib",
                    "--target", TARGET, "--jobs", str(args.jobs)], cwd=crate, env=env, check=True)
    built = target_dir.resolve() / TARGET / "release" / LIBRARY
    check_library(built, tools)
    if source_digests(ROOT) != before:
        raise SystemExit("Sources changed during the build")
    args.output_dir.mkdir(parents=True, exist_ok=True)
    report = args.output_dir / REPORT
    report.unlink(missing_ok=True)
    output = args.output_dir / LIBRARY
    shutil.copyfile(built, output)
    report.write_text(json.dumps({
        "format": 1, "target": TARGET, "android_api": API, "ndk": NDK, "profile": "release", "locked": True,
        "rustc": subprocess.check_output([str(rustc), "--version"], text=True).strip(),
        "runtime_sha256": sha256(output), "source_sha256": before}, indent=2) + "\n")
    validate_sync_runtime(output)
    print(f"Built {LIBRARY}, {output.stat().st_size} bytes, sha256 {sha256(output)}")


if __name__ == "__main__":
    main()
