# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later

"""The recovery drill must read both container layouts without touching real keys."""
import base64
import io
import json
import os
import pathlib
import shutil
import subprocess
import sys
import tarfile
import tempfile
import unittest
from unittest import mock

ROOT = pathlib.Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import edge_encrypted_archive as eea  # noqa: E402
import recover_signing_archive as drill  # noqa: E402
import signing_custody_card as card  # noqa: E402

KEY = bytes(range(32))


def write_archive(path, payload):
    with open(path, "wb") as destination:
        eea.encrypt_stream(io.BytesIO(payload), destination, KEY, eea.SIGNING_KEYS)


class RecoverSigningArchiveTests(unittest.TestCase):
    def test_json_payload_is_inspected_and_extracted(self):
        manifest = {"keys": [{"keystore_b64": "MIIB" * 32, "store_password": "synthetic"}],
                    "note": "synthetic"}
        with tempfile.TemporaryDirectory() as directory:
            archive = pathlib.Path(directory) / "backup.edgea"
            write_archive(archive, json.dumps(manifest).encode())
            data, digest = drill.read_plaintext(archive, KEY)
            report = drill.describe_payload(data)
            self.assertEqual(report["format"], "json")
            self.assertIn("keys", report["keys"])
            self.assertEqual(len(digest), 64)

    def test_tar_payload_is_extracted(self):
        with tempfile.TemporaryDirectory() as directory:
            archive = pathlib.Path(directory) / "backup.edgea"
            buffer = io.BytesIO()
            with tarfile.open(fileobj=buffer, mode="w") as bundle:
                payload = b"synthetic keystore placeholder"
                info = tarfile.TarInfo("keys/fake.p12")
                info.size = len(payload)
                bundle.addfile(info, io.BytesIO(payload))
            write_archive(archive, buffer.getvalue())
            target = pathlib.Path(directory) / "out"
            target.mkdir()
            written = drill.extract(archive, KEY, target)
            self.assertEqual(written, ["keys/fake.p12"])
            self.assertEqual((target / "keys/fake.p12").read_bytes(), payload)

    def test_tampered_archive_is_rejected(self):
        with tempfile.TemporaryDirectory() as directory:
            archive = pathlib.Path(directory) / "backup.edgea"
            write_archive(archive, json.dumps({"a": "b"}).encode())
            data = bytearray(archive.read_bytes())
            data[-1] ^= 0xFF  # break the GCM tag
            archive.write_bytes(bytes(data))
            with self.assertRaises(Exception):
                drill.read_plaintext(archive, KEY)

    def test_wrong_key_is_rejected(self):
        with tempfile.TemporaryDirectory() as directory:
            archive = pathlib.Path(directory) / "backup.edgea"
            write_archive(archive, b'{"a":"b"}')
            with self.assertRaises(Exception):
                drill.read_plaintext(archive, bytes(range(1, 33)))

    def test_old_containers_need_the_explicit_option(self):
        from cryptography.hazmat.primitives.ciphers.aead import AESGCM
        header = b"TFEDGE01" + b"n" * 12
        with tempfile.TemporaryDirectory() as directory:
            archive = pathlib.Path(directory) / "backup.edgea"
            archive.write_bytes(header + AESGCM(KEY).encrypt(b"n" * 12, b'{"a":"b"}', header))
            with self.assertRaisesRegex(ValueError, "legacy"):
                drill.read_plaintext(archive, KEY)
            self.assertEqual(drill.read_plaintext(archive, KEY, legacy=True)[0], b'{"a":"b"}')

    def run_command(self, archive, *options, key=KEY):
        """The command line up to the archive. Returns the message, and whether a key was asked for."""
        argv = ["drill", "--archive", str(archive), "--keychain-account", "synthetic", "--output",
                str(archive.parent / "receipt.json"), *options]
        with mock.patch.object(drill, "read_archive_key", return_value=key) as asked, \
                mock.patch.object(sys, "argv", argv), self.assertRaises(SystemExit) as stopped:
            drill.main()
        self.assertFalse((archive.parent / "receipt.json").exists())
        return str(stopped.exception.code), asked.called

    def test_the_command_names_the_option_for_the_container(self):
        with tempfile.TemporaryDirectory() as directory:
            archive = pathlib.Path(directory) / "backup.edgea"
            apk = pathlib.Path(directory) / "unsigned.apk"
            apk.write_bytes(b"synthetic")
            drill_options = ["--unsigned-apk", str(apk), "--expect", "one=" + "a" * 64]
            for options in (["--inspect"], drill_options):
                with self.subTest(options=options[0]):
                    archive.write_bytes(b"TFEDGE01" + bytes(64))
                    message, asked = self.run_command(archive, *options)
                    self.assertIn("with --legacy-container", message)
                    self.assertFalse(asked)
                    write_archive(archive, b"{}")
                    message, asked = self.run_command(archive, "--legacy-container", *options)
                    self.assertIn("without --legacy-container", message)
                    self.assertFalse(asked)

    def test_the_command_says_why_an_archive_cannot_be_read(self):
        with tempfile.TemporaryDirectory() as directory:
            archive = pathlib.Path(directory) / "backup.edgea"
            apk = pathlib.Path(directory) / "unsigned.apk"
            apk.write_bytes(b"synthetic")
            for options in (["--inspect"], ["--unsigned-apk", str(apk), "--expect", "one=" + "a" * 64]):
                with self.subTest(options=options[0]):
                    write_archive(archive, b"{}")
                    self.assertIn("Wrong archive key", self.run_command(archive, *options, key=bytes(32))[0])
                    data = bytearray(archive.read_bytes())
                    data[-1] ^= 1
                    archive.write_bytes(data)
                    self.assertIn("damaged", self.run_command(archive, *options)[0])
                    archive.write_bytes(b"unknown!" + bytes(64))
                    self.assertIn("Unsupported archive format", self.run_command(archive, *options)[0])

    def test_an_archive_for_another_purpose_is_refused(self):
        with tempfile.TemporaryDirectory() as directory:
            archive = pathlib.Path(directory) / "backup.edgea"
            with open(archive, "wb") as destination:
                eea.encrypt_stream(io.BytesIO(b"{}"), destination, KEY, eea.EDGE_DATA)
            with self.assertRaisesRegex(ValueError, "another purpose"):
                drill.read_plaintext(archive, KEY)

    def test_unsafe_tar_paths_are_refused(self):
        with tempfile.TemporaryDirectory() as directory:
            archive = pathlib.Path(directory) / "backup.edgea"
            buffer = io.BytesIO()
            with tarfile.open(fileobj=buffer, mode="w") as bundle:
                info = tarfile.TarInfo("../escape.p12")
                info.size = 1
                bundle.addfile(info, io.BytesIO(b"x"))
            write_archive(archive, buffer.getvalue())
            target = pathlib.Path(directory) / "out"
            target.mkdir()
            with self.assertRaises(SystemExit):
                drill.extract(archive, KEY, target)


class EvaluationTests(unittest.TestCase):
    """The drill passes only when every named key is there, opens and signs."""
    A, B = "a" * 64, "b" * 64

    def entry(self, name="k.p12", alias="one", digest=None, signed=None):
        digest = digest or self.A
        return {"keystore": name, "aliases": [
            {"alias": alias, "certificate_sha256": digest, "signed_apk_signer": signed or digest}]}

    def test_all_expected_keys_recovered(self):
        self.assertTrue(drill.evaluate({"one": self.A}, [self.entry()])[1])

    def test_a_missing_expected_alias_fails(self):
        checks, ok = drill.evaluate({"one": self.A, "two": self.B}, [self.entry()])
        self.assertFalse(ok)
        self.assertEqual({c["alias"] for c in checks if not c["ok"]}, {"two"})

    def test_a_keystore_that_did_not_open_fails(self):
        checks, ok = drill.evaluate({"one": self.A}, [self.entry(), {"keystore": "locked.p12", "aliases": []}])
        self.assertFalse(ok)
        self.assertEqual([c["keystore"] for c in checks if not c["ok"]], ["locked.p12"])

    def test_nothing_expected_wrong_certificate_or_no_signature_fail(self):
        self.assertFalse(drill.evaluate({}, [self.entry()])[1])
        self.assertFalse(drill.evaluate({"one": self.B}, [self.entry()])[1])
        self.assertFalse(drill.evaluate({"one": self.A}, [self.entry(signed=self.B)])[1])
        unsigned = self.entry()
        unsigned["aliases"][0]["signed_apk_signer"] = None
        self.assertFalse(drill.evaluate({"one": self.A}, [unsigned])[1])

    def test_expectations_are_strict(self):
        for bad in (["one"], ["=" + self.A], ["one=abc"], ["one=" + self.A, "one=" + self.B]):
            with self.subTest(bad=bad), self.assertRaises(SystemExit):
                drill.parse_expected(bad)
        self.assertEqual(drill.parse_expected(["one=" + ":".join(["AA"] * 32)]), {"one": self.A})


class CardTests(unittest.TestCase):
    """The card and the drill have to agree on the key."""

    def text(self, container, *options):
        with tempfile.TemporaryDirectory() as directory:
            archive, output = pathlib.Path(directory) / "backup.edgea", pathlib.Path(directory) / "card.md"
            archive.write_bytes(container + bytes(64))
            subprocess.run([sys.executable, str(ROOT / "scripts/signing_custody_card.py"), "--archive", str(archive),
                            "--keychain-account", "account-123", "--output", str(output), *options],
                           check=True, capture_output=True)
            return output.read_text()

    def test_a_named_service_is_the_only_one_on_the_card(self):
        for container in (b"TFEDGE01", b"TFEDGE02"):
            with self.subTest(container=container):
                text = self.text(container, "--keychain-service", "org.example.new-key")
                self.assertIn("  --keychain-service org.example.new-key \\\n", text)
                self.assertIn("| archive key | `org.example.new-key` | `account-123` |", text)
                self.assertNotIn("com.inceptless.traceform.edge.archive", text)
                self.assertNotIn("both entries", text)

    def test_without_a_name_the_drill_reads_the_first_entry(self):
        default = "  --keychain-service com.inceptless.traceform.edge.archive \\\n"
        old = self.text(b"TFEDGE01")
        self.assertIn(default, old)
        self.assertIn("com.inceptless.traceform.edge.archive.recovery", old)
        # These entries hold the key from before the migration, so a new archive must name its own.
        with self.assertRaises(subprocess.CalledProcessError) as refusal:
            self.text(b"TFEDGE02")
        self.assertIn(b"--keychain-service", refusal.exception.stderr)


class DrillRunTests(unittest.TestCase):
    """The whole drill with throwaway keys. The key store lookup is replaced; nothing real is read."""

    def setUp(self):
        self.keytool = drill.tool("keytool")
        if not shutil.which(self.keytool) or subprocess.run([self.keytool, "-help"], capture_output=True).returncode:
            self.skipTest("a JDK is needed")

    def run_drill(self, folder, manifest, expected, password="throwaway-store-1"):
        folder = pathlib.Path(folder)
        archive, apk, output = folder / "backup.edgea", folder / "unsigned.apk", folder / "receipt.json"
        write_archive(archive, json.dumps(manifest).encode())
        apk.write_bytes(b"synthetic")
        commands = []
        real = subprocess.run

        def record(command, **options):
            commands.append([str(part) for part in command])
            return real(command, **options)
        argv = ["drill", "--archive", str(archive), "--keychain-account", "synthetic", "--unsigned-apk", str(apk),
                "--output", str(output)]
        for item in expected:
            argv += ["--expect", item]
        with mock.patch.object(drill, "read_archive_key", return_value=KEY), \
                mock.patch.object(drill, "sign_and_verify", side_effect=lambda store, alias, *_: (
                    drill.certificate_digest(store, alias, password)[0], None)), \
                mock.patch.object(drill.subprocess, "run", side_effect=record), \
                mock.patch.object(sys, "argv", argv):
            code = drill.main()
        for command in commands:
            self.assertFalse(any(password in part for part in command), "a password reached a command line")
        text = output.read_text()
        self.assertNotIn(password, text)
        self.assertNotIn(str(folder), text)
        return code, json.loads(text)

    def make_store(self, folder, alias, password):
        path = pathlib.Path(folder) / (alias + ".p12")
        subprocess.run([self.keytool, "-genkeypair", "-alias", alias, "-keyalg", "EC", "-groupname", "secp256r1",
                        "-validity", "2", "-dname", "CN=synthetic", "-storetype", "PKCS12", "-keystore", str(path),
                        "-storepass:env", "P", "-noprompt"], env={**os.environ, "P": password}, check=True, capture_output=True)
        return base64.b64encode(path.read_bytes()).decode(), drill.certificate_digest(path, alias, password)[0]

    def test_full_drill_and_the_two_ways_to_lose_a_key(self):
        with tempfile.TemporaryDirectory() as folder:
            one, digest_one = self.make_store(folder, "one", "throwaway-store-1")
            two, digest_two = self.make_store(folder, "two", "throwaway-store-2")
            expected = ["one=" + digest_one, "two=" + digest_two]
            both = {"one": {"store": one, "password": "throwaway-store-1"}, "two": {"store": two}}
            code, receipt = self.run_drill(folder, {"one": both["one"]}, expected[:1])
            self.assertEqual((code, receipt["verified"]), (0, True))
            # The second key is not in the archive.
            code, receipt = self.run_drill(folder, {"one": both["one"]}, expected)
            self.assertEqual((code, receipt["verified"]), (1, False))
            # The second key store is there, but no password opens it. It fails even if not named.
            for names in (expected, expected[:1]):
                code, receipt = self.run_drill(folder, both, names)
                self.assertEqual((code, receipt["verified"]), (1, False))
            self.assertTrue(receipt["temporary_key_material_removed"])


if __name__ == "__main__":
    unittest.main()
