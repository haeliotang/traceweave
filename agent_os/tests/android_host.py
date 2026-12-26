# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later

"""Runs the app's own Java classes on the host, over a real SQLite and the real native library.

host_shim/ replaces the few Android classes that must work; android.jar is used for compiling only.
Without an Android SDK or cargo the tests are skipped. Set TRACEWEAVE_REQUIRE_HOST_TESTS=1 where
both are expected, so that a missing tool is a failure.
"""
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
APP = ROOT / "agent_os/android/src"
SRC = APP / "com/inceptless/traceweave"
CRYPTO = ROOT / "agent_os/crypto_jni/java"
SHIM = ROOT / "agent_os/tests/host_shim"
TESTS = ROOT / "agent_os/tests/android"
RUST = "1.94.0"
# The classes under test; javac finds what they use.
ENTRY_CLASSES = ["AgentExecutor", "AgentStore", "ArchiveText", "AutoSync", "CloudModelClient", "CloudModelConfig", "CrashLog", "DeviceIdentity",
                 "DiagnosticEvents", "ErrorText", "KeyPresence", "ScreenRead", "StoreGate", "SyncPairing", "SyncResultText",
                 "SyncRunner"]
# Helpers that the device checks use as well.
SHARED = ["OldDatabase.java", "SyncProbe.java"]

_build = None
_library = None


def missing(reason):
    if os.environ.get("TRACEWEAVE_REQUIRE_HOST_TESTS") == "1":
        raise AssertionError(reason)
    raise unittest.SkipTest(reason)


def _run(command, **options):
    result = subprocess.run([str(part) for part in command], capture_output=True, text=True, **options)
    if result.returncode:
        raise AssertionError("%s failed\n%s\n%s" % (command[0], result.stdout[-6000:], result.stderr[-6000:]))
    return result.stdout


def _newest(folder, name):
    found = [path for path in folder.glob("*/" + name) if path.is_file()]
    return max(found, key=lambda path: [int(part) for part in "".join(
        char if char.isdigit() else " " for char in path.parent.name).split()] or [0], default=None)


def _sdk():
    places = [os.environ.get("ANDROID_HOME"), os.environ.get("ANDROID_SDK_ROOT"),
              pathlib.Path.home() / "Library/Android/sdk", pathlib.Path.home() / "Android/Sdk"]
    for place in filter(None, places):
        jar = _newest(pathlib.Path(place) / "platforms", "android.jar")
        aidl = _newest(pathlib.Path(place) / "build-tools", "aidl")
        if jar and aidl:
            return jar, aidl
    return missing("an Android SDK with a platform and build-tools is needed")


def classes():
    """The class path with the app over the stand-ins; compiled once per test run."""
    global _build
    if _build is None:
        jar, aidl = _sdk()
        if not shutil.which("javac"):
            missing("javac is needed")
        _build = tempfile.TemporaryDirectory(prefix="traceweave-host-")
        base = pathlib.Path(_build.name)
        for name in ("gen", "app", "shim", "tests"):
            (base / name).mkdir()
        for path in sorted(APP.rglob("*.aidl")):
            _run([aidl, "--lang=java", "-I", APP, "-o", base / "gen", path])
        # The replaced KeystoreKeys is named here, so javac does not look for the real one.
        _run(["javac", "--release", "8", "-nowarn", "-cp", jar, "-implicit:class", "-d", base / "app",
              "-sourcepath", os.pathsep.join(map(str, (APP, base / "gen", CRYPTO))),
              SHIM / "com/inceptless/traceweave/KeystoreKeys.java",
              *(SRC / (name + ".java") for name in ENTRY_CLASSES)])
        _run(["javac", "--release", "8", "-nowarn", "-cp", jar, "-d", base / "shim",
              *sorted((SHIM / "android").rglob("*.java")), *sorted((SHIM / "org").rglob("*.java"))])
        path = os.pathsep.join(map(str, (base / "shim", base / "app", base / "tests", jar)))
        _run(["javac", "--release", "8", "-nowarn", "-cp", path, "-d", base / "tests",
              *sorted((SHIM / "tests").rglob("*.java")), *(TESTS / name for name in SHARED)])
        _build.path = path
    return _build.path


# What device_regression_android.py puts into the validation app, and the probes built the same way.
DEVICE_CHECKS = ["ActionFlowValidationActivity", "AutoSyncProbe", "BackgroundProbeActivity", "BackgroundProbeJob",
                 "ControlledProbeService", "DeviceIdentityValidationActivity", "DeviceValidationActivity",
                 "DocumentFixtureProvider", "DocumentFlowValidationActivity", "MergeConflictProbe", "OldDatabase",
                 "SyncExchange", "SyncProbe", "WorkflowValidationActivity"]


def compile_device_checks():
    """The checks need a device to run; this only shows that they still fit the app."""
    jar, _ = _sdk()
    classes()
    base = pathlib.Path(_build.name)
    (base / "device").mkdir(exist_ok=True)
    _run(["javac", "--release", "8", "-nowarn", "-cp", jar, "-d", base / "device",
          *(path for folder in (APP, base / "gen", CRYPTO) for path in sorted(folder.rglob("*.java"))),
          *(TESTS / (name + ".java") for name in DEVICE_CHECKS)])


def native_library():
    """The folder of the sync library, built from the working tree for this computer."""
    global _library
    if _library is None:
        crate = ROOT / "agent_os/sync"
        rustup = shutil.which("rustup")
        if rustup:
            cargo = [rustup, "run", RUST, "cargo"]
            if subprocess.run([*cargo, "--version"], capture_output=True).returncode:
                missing("Rust " + RUST + " is needed")
        else:
            missing("rustup is needed")
        _run([*cargo, "build", "--locked", "--lib", "-j3"], cwd=crate)
        target = pathlib.Path(os.environ.get("CARGO_TARGET_DIR") or crate / "target") / "debug"
        if not list(target.glob("libtraceweave_sync.*")):
            raise AssertionError("cargo made no library in " + str(target))
        _library = target
    return _library


def run_main(name, *arguments, native=False):
    """Runs a test class of host_shim/tests and returns what it printed."""
    path = classes()
    options = ["-Dtest.python=" + sys.executable, "-Dtest.sqlite=" + str(SHIM / "sqlite_server.py")]
    if native:
        options.append("-Djava.library.path=" + str(native_library()))
    with tempfile.TemporaryDirectory(prefix="traceweave-host-data-") as data:
        return _run(["java", *options, "-cp", path, "com.inceptless.traceweave." + name, data, *arguments],
                    timeout=300)
