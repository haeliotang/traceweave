# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later

"""Synthetic approval owners for tests: the real signer and the real verifier library.

Both come from agent_os/crypto. There is no stand-in: without cargo the caller fails.
"""
import functools
import json
import os
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
CRYPTO = ROOT / 'agent_os/crypto'
CRYPTO_JNI = ROOT / 'agent_os/crypto_jni'
JAVA_SOURCE = CRYPTO_JNI / 'java/com/inceptless/traceweave/crypto/NativeCrypto.java'
TOOLCHAIN = '1.94.0'


def _cargo(crate, *selection):
    """Build and return the artifact paths cargo reports."""
    result = subprocess.run(['rustup', 'run', TOOLCHAIN, 'cargo', 'build', '--locked', '-j4', '--message-format=json',
                             '--manifest-path', str(crate / 'Cargo.toml'), *selection],
                            stdout=subprocess.PIPE, check=True, text=True)
    messages = [json.loads(line) for line in result.stdout.splitlines() if line.startswith('{')]
    return [Path(name) for message in messages if message.get('reason') == 'compiler-artifact'
            and message['manifest_path'] == str(crate / 'Cargo.toml')
            for name in [*message['filenames'], message.get('executable')] if name]


@functools.lru_cache(maxsize=None)
def signer():
    """The test-only signing program."""
    return next(path for path in _cargo(CRYPTO, '--example', 'approval_fixture') if os.access(path, os.X_OK))


@functools.lru_cache(maxsize=None)
def library_directory():
    """The folder that holds the host build of the library the Edge app loads."""
    return next(path for path in _cargo(CRYPTO_JNI, '--lib') if path.suffix in ('.dylib', '.so')).parent


# Lets a Java harness ask the signer for a signature. Compile it together with the harness.
JAVA_SIGNER = '''package com.inceptless.traceweave.edge;
import java.io.File;
import java.nio.file.Files;
final class OwnerSigner {
    /** args: signer program, key file of owner 0, key file of owner 1. */
    static byte[] sign(String[] args, int key, int owner, String purpose, String pin, byte[]... body) throws Exception {
        Process process = new ProcessBuilder(args[0], "sign", args[1 + key], String.valueOf(owner), purpose, pin)
            .redirectError(ProcessBuilder.Redirect.INHERIT).start();
        try (java.io.OutputStream input = process.getOutputStream()) { for (byte[] part : body) input.write(part); }
        java.io.ByteArrayOutputStream signature = new java.io.ByteArrayOutputStream();
        byte[] buffer = new byte[8192];
        for (int count; (count = process.getInputStream().read(buffer)) > 0;) signature.write(buffer, 0, count);
        if (process.waitFor() != 0) throw new AssertionError("signer failed");
        return signature.toByteArray();
    }
    static void approve(String[] args, File root, String purpose, String pin, byte[]... body) throws Exception {
        for (int owner = 0; owner < 2; owner++)
            Files.write(new File(root, "owner" + owner + ".sig").toPath(), sign(args, owner, owner, purpose, pin, body));
    }
}'''


def compile_java(directory, sources):
    """Compile files into `directory` with the Java face of the verifier and the signer helper."""
    helper = Path(directory, 'OwnerSigner.java')
    helper.write_text(JAVA_SIGNER)
    result = subprocess.run(['javac', '--release', '8', '-d', str(directory), str(JAVA_SOURCE), str(helper),
                             *map(str, sources)], capture_output=True, text=True)
    if result.returncode != 0:
        raise AssertionError(result.stderr)


def owners(directory):
    """Two new owners in `directory`: owner0/1.key and .pub. Returns the harness arguments."""
    keys = [Path(directory, f'owner{owner}') for owner in range(2)]
    for key in keys:
        keygen(key)
    return [str(signer()), *(f'{key}.key' for key in keys)]


def java(classpath, main, *args, timeout=30):
    """Run a Java harness that can load the verifier library."""
    return subprocess.run(['java', f'-Djava.library.path={library_directory()}', '-cp', str(classpath), main,
                           *map(str, args)], capture_output=True, timeout=timeout)


def keygen(prefix):
    """Create PREFIX.key and PREFIX.pub; never overwrites."""
    subprocess.run([str(signer()), 'keygen', str(prefix)], check=True, capture_output=True)


def sign(key, owner, purpose, pin, body):
    """One approval signature. `purpose` is proof or compute."""
    return subprocess.run([str(signer()), 'sign', str(key), str(owner), purpose, pin], input=bytes(body),
                          check=True, capture_output=True).stdout


def approve(directory, keys, purpose, pin, body):
    """Write owner0.sig and owner1.sig, made by the two key files."""
    for owner, key in enumerate(keys):
        Path(directory, f'owner{owner}.sig').write_bytes(sign(key, owner, purpose, pin, body))
