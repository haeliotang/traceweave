# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later

from pathlib import Path
import importlib.util
import hashlib
import os
import shutil
import subprocess
import tempfile
import unittest
from unittest import mock


class TestNativeSigningIdentity(unittest.TestCase):
    def build_module(self):
        source = Path(__file__).resolve().parents[1] / 'scripts/build_native_android.py'
        spec = importlib.util.spec_from_file_location('native_signing_build', source)
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        return module

    def test_explicit_key_preserves_upgrade_identity_across_output_directories(self):
        if not shutil.which('keytool'):
            self.skipTest('JDK keytool unavailable')
        module = self.build_module()
        with tempfile.TemporaryDirectory() as directory:
            first, second = Path(directory) / 'first', Path(directory) / 'second'
            first.mkdir(); second.mkdir()
            key = module.prepare_signing_key(first, None)
            digest = hashlib.sha256(key.read_bytes()).hexdigest()
            reused = module.prepare_signing_key(second, key)
            self.assertEqual(reused.resolve(), key.resolve())
            self.assertEqual(hashlib.sha256(reused.read_bytes()).hexdigest(), digest)
            self.assertFalse((second / 'development.keystore').exists())

    def test_missing_explicit_key_never_creates_replacement_identity(self):
        module = self.build_module()
        with tempfile.TemporaryDirectory() as directory:
            base = Path(directory)
            with self.assertRaises(FileNotFoundError):
                module.prepare_signing_key(base, base / 'existing-owner.keystore')
            self.assertEqual(list(base.iterdir()), [])

    def test_generated_key_has_a_random_private_password(self):
        if not shutil.which('keytool'):
            self.skipTest('JDK keytool unavailable')
        module = self.build_module()
        with tempfile.TemporaryDirectory() as directory:
            passwords = set()
            for name in ('first', 'second'):
                build = Path(directory) / name
                build.mkdir()
                key = module.prepare_signing_key(build, None)
                self.assertEqual(module.prepare_signing_key(build, None), key)
                self.assertEqual(module.password_file(key).stat().st_mode & 0o777, 0o600)
                passwords.add(module.signing_password(key, None))
            self.assertEqual(len(passwords), 2)
            self.assertGreaterEqual(min(map(len, passwords)), 32)

    def test_key_without_a_known_password_is_refused(self):
        module = self.build_module()
        with tempfile.TemporaryDirectory() as directory:
            # Such as a key made when the default password was a literal in the script.
            old = Path(directory) / 'development.keystore'
            old.write_bytes(b'old')
            for attempt in (lambda: module.prepare_signing_key(Path(directory), None),
                            lambda: module.signing_password(old, None),
                            lambda: module.signing_password(old, 'TRACEWEAVE_TEST_UNSET_VARIABLE')):
                with self.assertRaises(SystemExit):
                    attempt()
            self.assertEqual(old.read_bytes(), b'old')

    def test_the_named_password_opens_an_existing_development_key(self):
        module = self.build_module()
        with tempfile.TemporaryDirectory() as directory:
            old = Path(directory) / 'development.keystore'
            old.write_bytes(b'old')
            with mock.patch.dict(os.environ, TRACEWEAVE_TEST_STORE='synthetic'):
                self.assertEqual(module.prepare_signing_key(Path(directory), None, 'TRACEWEAVE_TEST_STORE'), old)
            self.assertEqual(old.read_bytes(), b'old')

    def test_a_new_key_uses_the_named_password(self):
        if not shutil.which('keytool'):
            self.skipTest('JDK keytool unavailable')
        module = self.build_module()
        with tempfile.TemporaryDirectory() as directory, \
                mock.patch.dict(os.environ, TRACEWEAVE_TEST_STORE='synthetic-store'):
            key = module.prepare_signing_key(Path(directory), None, 'TRACEWEAVE_TEST_STORE')
            subprocess.run(['keytool', '-list', '-keystore', str(key), '-storepass:env', 'TRACEWEAVE_TEST_STORE'],
                           check=True, capture_output=True)
            self.assertFalse(module.password_file(key).exists())

    def test_a_failed_keytool_does_not_block_the_next_build(self):
        if not shutil.which('keytool'):
            self.skipTest('JDK keytool unavailable')
        module = self.build_module()
        with tempfile.TemporaryDirectory() as directory:
            build = Path(directory)
            for failure in (FileNotFoundError('keytool'), subprocess.CalledProcessError(1, 'keytool')):
                with mock.patch.object(module.subprocess, 'run', side_effect=failure), self.assertRaises(type(failure)):
                    module.prepare_signing_key(build, None)
                self.assertEqual(list(build.iterdir()), [])
            self.assertTrue(module.prepare_signing_key(build, None).is_file())

    def test_a_password_without_its_keystore_is_not_overwritten(self):
        module = self.build_module()
        with tempfile.TemporaryDirectory() as directory:
            password = Path(directory) / 'development.password'
            password.write_text('synthetic')
            with self.assertRaisesRegex(SystemExit, 'development.password'):
                module.prepare_signing_key(Path(directory), None)
            self.assertEqual(password.read_text(), 'synthetic')
