# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later

import io
import json
import stat
import subprocess
import sys
import tarfile
import tempfile
import unittest
from pathlib import Path
from cryptography.exceptions import InvalidTag
from cryptography.hazmat.primitives.ciphers.aead import AESGCM

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'scripts'))
import edge_encrypted_archive as container
from edge_encrypted_archive import CHUNK, EDGE_DATA, SIGNING_KEYS, WrongSecret

KEY = b'a' * 32


# The tests below are about one purpose unless they say otherwise.
def encrypt_stream(source, destination, key):
    return container.encrypt_stream(source, destination, key, EDGE_DATA)


def verify_archive(source, key):
    return container.verify_archive(source, key, EDGE_DATA)


def VerifiedPlaintext(source, key):
    return container.VerifiedPlaintext(source, key, EDGE_DATA)


def inspect_recovery_archive(source, key):
    return container.inspect_recovery_archive(source, key)


def legacy_archive(data, key=KEY, nonce=b'n' * 12):
    """The TFEDGE01 format, written by the test: the product can only read it."""
    header = b'TFEDGE01' + nonce
    return header + AESGCM(key).encrypt(nonce, data, header)


class EdgeEncryptedArchiveTests(unittest.TestCase):
    def test_stream_roundtrip_across_chunks(self):
        data = b'synthetic-only' * (CHUNK // 10)
        encrypted = io.BytesIO()
        expected = encrypt_stream(io.BytesIO(data), encrypted, b'a' * 32)
        self.assertNotIn(b'synthetic-only', encrypted.getvalue())
        self.assertEqual(verify_archive(encrypted, b'a' * 32), expected)
        reader = VerifiedPlaintext(encrypted, b'a' * 32)
        self.assertEqual(reader.read(), data)
        self.assertTrue(reader.finished)

    def test_tampering_wrong_key_and_truncation_are_rejected(self):
        archive = io.BytesIO()
        encrypt_stream(io.BytesIO(b'synthetic'), archive, b'a' * 32)
        data = archive.getvalue()
        altered = bytearray(data); altered[25] ^= 1
        for invalid, key in [(bytes(altered), b'a' * 32), (data, b'b' * 32), (data[:-5], b'a' * 32)]:
            with self.assertRaises((InvalidTag, ValueError)):
                verify_archive(io.BytesIO(invalid), key)
        with self.assertRaises(ValueError):
            verify_archive(io.BytesIO(data[:5]), b'a' * 32)
        with self.assertRaises(WrongSecret):
            VerifiedPlaintext(io.BytesIO(data), b'b' * 32)

    def test_change_after_initial_authentication_is_detected_on_completion(self):
        archive = io.BytesIO()
        encrypt_stream(io.BytesIO(b'synthetic'), archive, b'a' * 32)
        reader = VerifiedPlaintext(archive, b'a' * 32)
        start = len(archive.getvalue()) - 16 - len(b'synthetic')
        # Flip a bit: a fixed value would be the old one in one of 256 runs.
        changed = archive.getvalue()[start] ^ 1
        archive.seek(start)
        archive.write(bytes([changed]))
        archive.seek(start)
        with self.assertRaises(InvalidTag):
            reader.read()

    def test_streaming_archive_reader_authenticates_after_tar_iteration(self):
        raw = io.BytesIO()
        with tarfile.open(fileobj=raw, mode='w') as tar:
            fixture = b'synthetic database bytes'
            info = tarfile.TarInfo('databases/edge.sqlite')
            info.size = len(fixture)
            tar.addfile(info, io.BytesIO(fixture))
        encrypted = io.BytesIO()
        encrypt_stream(io.BytesIO(raw.getvalue()), encrypted, b'a' * 32)
        plaintext = io.BufferedReader(VerifiedPlaintext(encrypted, b'a' * 32))
        with tarfile.open(fileobj=plaintext, mode='r|') as tar:
            member = next(iter(tar))
            self.assertEqual(tar.extractfile(member).read(), fixture)
        while plaintext.read(CHUNK):
            pass
        self.assertTrue(plaintext.raw.finished)

    def test_recovery_manifest_rejects_unsafe_or_ambiguous_entries(self):
        def archive(entries):
            raw = io.BytesIO()
            with tarfile.open(fileobj=raw, mode='w') as tar:
                for name, kind in entries:
                    info = tarfile.TarInfo(name)
                    if kind == 'link':
                        info.type = tarfile.SYMTYPE; info.linkname = '../outside'
                        tar.addfile(info)
                    else:
                        info.size = 1; tar.addfile(info, io.BytesIO(b'x'))
            encrypted = io.BytesIO()
            encrypt_stream(io.BytesIO(raw.getvalue()), encrypted, b'a' * 32)
            return encrypted
        valid = [('databases/edge.sqlite', 'file'), ('files/model/data', 'file')]
        manifest = inspect_recovery_archive(archive(valid), b'a' * 32)
        self.assertEqual(set(manifest), {item[0] for item in valid})
        for invalid in [valid + [('files/../outside', 'file')],
                        valid + [('files/model/data', 'file')],
                        valid + [('files/alias', 'link')],
                        [('databases/edge.sqlite', 'file'), ('files/model', 'file'), ('files/model/data', 'file')],
                        [('other/secret', 'file')], [('.', 'file')], [('files/data', 'file')]]:
            with self.assertRaises(ValueError):
                inspect_recovery_archive(archive(invalid), b'a' * 32)

    def test_every_header_byte_and_every_length_is_checked(self):
        archive = io.BytesIO()
        encrypt_stream(io.BytesIO(b'synthetic'), archive, KEY)
        data = archive.getvalue()
        for position in range(len(data)):
            altered = bytearray(data); altered[position] ^= 1
            with self.subTest(position=position), self.assertRaises((InvalidTag, ValueError)):
                verify_archive(io.BytesIO(bytes(altered)), KEY)
        for length in range(len(data)):
            with self.subTest(length=length), self.assertRaises((InvalidTag, ValueError)):
                verify_archive(io.BytesIO(data[:length]), KEY)
        with self.assertRaises(InvalidTag):
            verify_archive(io.BytesIO(data + b'x'), KEY)

    def test_a_purpose_cannot_be_exchanged(self):
        """One secret for two purposes still gives two keys, and the label is authenticated."""
        archive = io.BytesIO()
        container.encrypt_stream(io.BytesIO(b'keystores'), archive, KEY, SIGNING_KEYS)
        with self.assertRaisesRegex(ValueError, 'another purpose'):
            container.verify_archive(archive, KEY, container.DEVICE_DATA)
        label = SIGNING_KEYS.encode()
        relabelled = archive.getvalue().replace(bytes([len(label)]) + label, bytes([len(b'edge-data')]) + b'edge-data')
        with self.assertRaises(WrongSecret):
            container.verify_archive(io.BytesIO(relabelled), KEY, EDGE_DATA)
        with self.assertRaises(ValueError):
            container.encrypt_stream(io.BytesIO(b''), io.BytesIO(), KEY, 'other')

    def test_passphrase_archives(self):
        archive = io.BytesIO()
        expected = container.encrypt_stream(io.BytesIO(b'data'), archive, 'a long passphrase', container.DEVICE_DATA)
        self.assertEqual(container.verify_archive(archive, 'a long passphrase', container.DEVICE_DATA), expected)
        with self.assertRaises(WrongSecret):
            container.verify_archive(archive, 'another passphrase', container.DEVICE_DATA)
        with self.assertRaisesRegex(ValueError, 'passphrase'):
            container.verify_archive(archive, KEY, container.DEVICE_DATA)
        with self.assertRaisesRegex(ValueError, '12 characters'):
            container.encrypt_stream(io.BytesIO(b''), io.BytesIO(), 'short', container.DEVICE_DATA)
        data = archive.getvalue()
        for suite, profile in [(0x0201, 0), (0x0201, 2), (0x0202, 1), (0x0002, 1), (0xffff, 0)]:
            altered = data[:8] + suite.to_bytes(2, 'big') + bytes([profile]) + data[11:]
            with self.subTest(suite=suite, profile=profile), self.assertRaises(ValueError):
                container.verify_archive(io.BytesIO(altered), 'a long passphrase', container.DEVICE_DATA)

    def test_suites_are_the_approved_ones_of_the_policy(self):
        policy = json.loads((ROOT / 'security/crypto-policy.json').read_text())
        names = {int(suite['id'], 16): suite['name'] for suite in policy['suites'] if suite['status'] == 'approved'}
        self.assertEqual(names[container.SUITE_PASSPHRASE], 'argon2id-hkdf-sha384-aes256gcm')
        self.assertEqual(names[container.SUITE_KEY], 'hkdf-sha384-aes256gcm')

    def test_legacy_archives_are_read_only_on_request(self):
        old = legacy_archive(b'old content')
        with self.assertRaisesRegex(ValueError, 'TFEDGE01'):
            container.verify_archive(io.BytesIO(old), KEY, SIGNING_KEYS)
        self.assertEqual(container.verify_archive(io.BytesIO(old), KEY, SIGNING_KEYS, legacy=True)[0], 11)
        for data, key in [(old[:-1], KEY), (old[:20], KEY), (old, b'b' * 32),
                          (old[:30] + bytes([old[30] ^ 1]) + old[31:], KEY)]:
            with self.assertRaises((InvalidTag, ValueError)):
                container.verify_archive(io.BytesIO(data), key, SIGNING_KEYS, legacy=True)
        new = io.BytesIO()
        encrypt_stream(io.BytesIO(b'x'), new, KEY)
        with self.assertRaisesRegex(ValueError, 'not a legacy'):
            container.verify_archive(new, KEY, EDGE_DATA, legacy=True)

    def test_migrate_copies_and_never_touches_the_old_archive(self):
        with tempfile.TemporaryDirectory() as folder:
            old, new = Path(folder) / 'old.edgea', Path(folder) / 'new.edgea'
            old.write_bytes(legacy_archive(b'keystores'))
            before = old.read_bytes()

            def migrate(old_key, new_key):
                return subprocess.run([sys.executable, str(ROOT / 'scripts/edge_encrypted_archive.py'), 'migrate',
                                       '--input', str(old), '--output', str(new), '--purpose', SIGNING_KEYS],
                                      input=old_key.hex() + '\n' + new_key.hex() + '\n', capture_output=True, text=True)
            for wrong in [(b'b' * 32, b'c' * 32), (KEY, KEY), (KEY, b'short')]:
                result = migrate(*wrong)
                self.assertNotEqual(result.returncode, 0)
                self.assertFalse(new.exists())
                self.assertNotIn(wrong[0].hex(), result.stdout + result.stderr)
            result = migrate(KEY, b'c' * 32)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(old.read_bytes(), before)
            self.assertEqual(stat.S_IMODE(new.stat().st_mode), 0o600)
            with new.open('rb') as source:
                self.assertEqual(container.VerifiedPlaintext(source, b'c' * 32, SIGNING_KEYS).read(), b'keystores')
            self.assertNotEqual(migrate(KEY, b'd' * 32).returncode, 0, 'an existing file is not replaced')


if __name__ == '__main__':
    unittest.main()
