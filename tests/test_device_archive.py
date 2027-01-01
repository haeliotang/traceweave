# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later

"""Device archive transfer: authenticated by the token, encrypted before it reaches the disk."""
import hashlib
from http.server import HTTPServer
import io
import json
from pathlib import Path
import sys
import tarfile
import tempfile
import threading
import unittest
from unittest import mock
import uuid

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'scripts'))
import archive_device_data as receiver
import edge_encrypted_archive as container
import export_device_archive as exporter

TOKEN = 'synthetic-one-time-token'
PASSPHRASE = 'synthetic passphrase'


def archive_bytes(files=(('runtime_data/a.txt', b'synthetic reading'),), change=None, extra=()):
    entries = [{'path': name, 'size': len(data), 'sha256': hashlib.sha256(data).hexdigest()} for name, data in files]
    manifest = {'format_version': 1, 'archive_id': str(uuid.uuid4()), 'device_id': str(uuid.uuid4()),
                'device_model': 'synthetic', 'created_at_utc': '2026-12-26T00:00:00+00:00',
                'file_count': len(entries), 'total_bytes': sum(entry['size'] for entry in entries), 'files': entries}
    if change:
        change(manifest)
    raw = io.BytesIO()
    with tarfile.open(fileobj=raw, mode='w:gz') as archive:
        for name, data in [*files, *extra, ('manifest.json', json.dumps(manifest).encode())]:
            exporter.add_bytes(archive, name, data, 0)
    return raw.getvalue()


class Phone:
    """The real handler of the exporter on a loopback port, with a chosen archive and code."""

    def __init__(self, folder, data, code=None, token=TOKEN):
        path = Path(folder) / 'phone.tar.gz'
        path.write_bytes(data)
        mac = exporter.archive_mac(token)
        mac.update(data)
        self.paths = paths = []

        class Handler(exporter.ArchiveHandler):
            archive_path = path
            path_expected = exporter.request_path(token)
            authentication_code = mac.hexdigest() if code is None else code

            def do_GET(self):
                paths.append(self.path)
                super().do_GET()
        self.server = HTTPServer(('127.0.0.1', 0), Handler)

    def __enter__(self):
        self.thread = threading.Thread(target=self.server.serve_forever)
        self.thread.start()
        self.url = 'http://127.0.0.1:%d' % self.server.server_port
        return self

    def __exit__(self, *_):
        self.server.shutdown()
        self.thread.join()
        self.server.server_close()


class DeviceArchiveTests(unittest.TestCase):
    def receive(self, phone, token=TOKEN):
        output = tempfile.TemporaryFile()
        self.addCleanup(output.close)
        receiver.receive_archive(phone.url, token, PASSPHRASE, output)
        return output

    def test_round_trip_is_encrypted_and_the_token_is_not_sent(self):
        data = archive_bytes()
        with tempfile.TemporaryDirectory() as folder, Phone(folder, data) as phone:
            output = self.receive(phone)
            self.assertFalse(any(TOKEN in path for path in phone.paths))
            verified = receiver.validate_encrypted(output, PASSPHRASE)
            self.assertEqual(verified['manifest']['file_count'], 1)
            output.seek(0)
            stored = Path(folder) / 'stored.edgea'
            stored.write_bytes(output.read())
            self.assertNotIn(b'synthetic reading', stored.read_bytes())
            self.assertNotIn(b'\x1f\x8b\x08', stored.read_bytes()[:200])
            plain = Path(folder) / 'plain.tar.gz'
            with self.assertRaises(container.WrongSecret):
                receiver.decrypt_archive(stored, plain, 'another passphrase')
            self.assertFalse(plain.exists())
            receiver.decrypt_archive(stored, plain, PASSPHRASE)
            self.assertEqual(plain.read_bytes(), data)
            with self.assertRaises(FileExistsError):
                receiver.decrypt_archive(stored, plain, PASSPHRASE)
            self.assertEqual(plain.read_bytes(), data)

    def test_an_archive_the_phone_did_not_authenticate_is_refused(self):
        with tempfile.TemporaryDirectory() as folder:
            for code in ('', '0' * 64):
                with Phone(folder, archive_bytes(), code) as phone, self.assertRaisesRegex(ValueError, 'not authenticated'):
                    self.receive(phone)
            # Replaced on the way, with a manifest that fits the new content.
            with Phone(folder, archive_bytes()) as phone:
                (Path(folder) / 'phone.tar.gz').write_bytes(archive_bytes((('runtime_data/a.txt', b'forged'),)))
                with self.assertRaisesRegex(ValueError, 'not authenticated'):
                    self.receive(phone)

    def test_a_wrong_token_gets_nothing(self):
        with tempfile.TemporaryDirectory() as folder, Phone(folder, archive_bytes()) as phone:
            with self.assertRaises(OSError):
                self.receive(phone, 'another token')

    def test_the_transfer_limit_holds_without_a_length_header(self):
        reader = receiver.AuthenticatedReader(io.BytesIO(b'x' * 100), TOKEN)
        with mock.patch.object(receiver, 'MAX_ARCHIVE_BYTES', 50), self.assertRaisesRegex(RuntimeError, 'limit'):
            while reader.read(20):
                pass

    def test_the_manifest_must_describe_the_content_exactly(self):
        good = archive_bytes()
        receiver.validate_archive(io.BytesIO(good))
        file = ('runtime_data/a.txt', b'synthetic reading')

        def set_entry(**values):
            return lambda manifest: manifest['files'][0].update(values)
        bad = [
            archive_bytes(change=set_entry(sha256='0' * 64)),
            archive_bytes(change=set_entry(size=1)),
            archive_bytes(change=set_entry(path='../a.txt')),
            archive_bytes(change=lambda manifest: manifest.update(format_version=2)),
            archive_bytes(change=lambda manifest: manifest.update(file_count=2)),
            archive_bytes(change=lambda manifest: manifest.update(device_id='../../x')),
            archive_bytes(extra=[('runtime_data/b.txt', b'not listed')]),
            archive_bytes(extra=[file]),
            archive_bytes(extra=[('manifest.json', b'{}')]),
            archive_bytes((('/etc/x', b'1'),)),
            good[:len(good) // 2],
        ]
        for index, data in enumerate(bad):
            with self.subTest(case=index), self.assertRaises((ValueError, tarfile.TarError, EOFError, OSError)):
                receiver.validate_archive(io.BytesIO(data))


if __name__ == '__main__':
    unittest.main()
