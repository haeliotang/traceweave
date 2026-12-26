# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later

"""Packaging and verification of a release: signature, checksums and the link to the preflight.

The tests that sign run the real tool with a throwaway key. Set TRACEWEAVE_RELEASE_SIGN to a built
traceweave-release-sign; without it they are skipped, and with TRACEWEAVE_REQUIRE_TOOLS=1 they fail.
"""
import argparse
import hashlib
import json
import os
import pathlib
import subprocess
import sys
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
SCRIPTS = ROOT / "agent_os/scripts"
sys.path.insert(0, str(SCRIPTS))
import release_signature  # noqa: E402
import verify_github_release  # noqa: E402
import verify_release_android  # noqa: E402

COMMIT = "0123456789abcdef0123456789abcdef01234567"
PASSPHRASE = "throwaway release passphrase\n"


def digest(data):
    return hashlib.sha256(data).hexdigest()


class Release:
    """A synthetic preflight result, and the packager run on it."""

    def __init__(self, folder):
        self.folder = pathlib.Path(folder)
        self.preflight = self.folder / "preflight"
        self.preflight.mkdir()
        self.out = self.folder / "release"
        self.key, self.public = self.folder / "key", self.folder / "release-key.pub"
        apk = b"synthetic apk"
        (self.preflight / "agent-os.apk").write_bytes(apk)
        self.write("preflight.json", ok=True, skipped=[], apk_sha256=digest(apk), git_commit=COMMIT)
        self.write("build_report.json", apk_sha256=digest(apk), version="1.2.3", git_commit=COMMIT, git_dirty=False)
        self.write("release_verification.json", apk_sha256=digest(apk), version="1.2.3")
        (self.preflight / "release_notes.md").write_text("notes\n")

    def write(self, name, **values):
        (self.preflight / name).write_text(json.dumps(values))

    def update(self, name, **values):
        path = self.preflight / name
        path.write_text(json.dumps({**json.loads(path.read_text()), **values}))

    def package(self, *extra, version="1.2.3", passphrase=PASSPHRASE):
        return subprocess.run([sys.executable, str(SCRIPTS / "package_release_android.py"), "--preflight-dir",
                               str(self.preflight), "--output-dir", str(self.out), "--version", version,
                               "--public-key", str(self.public), *map(str, extra)],
                              input=passphrase, capture_output=True, text=True)


class PackagingTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.release = Release(folder.name)

    def test_an_unsigned_release_fails_unless_it_is_allowed_and_is_reported(self):
        result = self.release.package()
        self.assertEqual(result.returncode, 2)
        self.assertIn("NOT SIGNED", result.stderr)
        self.assertFalse(self.release.out.exists())
        result = self.release.package("--allow-unsigned")
        self.assertEqual(result.returncode, 0, result.stderr)
        report = json.loads(result.stdout.splitlines()[-1])
        self.assertEqual(report["signature"]["status"], "not_signed")
        self.assertEqual(report["files"], ["RELEASE_NOTES.md", "SHA256SUMS", "build_report.json",
                                           "release_verification.json", "traceweave-1.2.3.apk"])
        self.assertEqual(self.release.package("--allow-unsigned").returncode, 2, "a used directory is refused")

    def test_the_apk_must_be_the_one_the_preflight_checked(self):
        def refused(reason, **options):
            result = self.release.package("--allow-unsigned", **options)
            self.assertEqual(result.returncode, 2, result.stdout)
            self.assertIn(reason, result.stderr)
            self.assertFalse(self.release.out.exists())
        refused("--version is 1.2.4", version="1.2.4")
        for name, values, reason in [
                ("preflight.json", {"ok": False}, "did not pass"),
                ("preflight.json", {"skipped": ["host_tests"]}, "skipped the host tests"),
                ("preflight.json", {"apk_sha256": None}, "recorded in the preflight"),
                ("preflight.json", {"git_commit": "f" * 40}, "same git commit"),
                ("build_report.json", {"apk_sha256": "0" * 64}, "recorded in the build report"),
                ("build_report.json", {"git_dirty": True}, "dirty"),
                ("build_report.json", {"git_dirty": None}, "dirty"),
                ("build_report.json", {"git_commit": ""}, "same git commit"),
                ("release_verification.json", {"apk_sha256": "0" * 64}, "recorded in the release verification"),
                ("release_verification.json", {"version": "1.2.2"}, "release verification says")]:
            with self.subTest(name=name, values=values):
                path = self.release.preflight / name
                before = path.read_text()
                self.release.update(name, **values)
                refused(reason)
                path.write_text(before)
        (self.release.preflight / "agent-os.apk").write_bytes(b"rebuilt afterwards")
        refused("not the one recorded")

    def test_signing_needs_the_tool_and_a_pinned_key(self):
        missing = self.release.folder / "missing"
        result = self.release.package("--sign-key", missing, "--release-sign-tool", missing)
        self.assertEqual(result.returncode, 2)
        self.assertIn("was not found", result.stderr)


class SignedReleaseTests(unittest.TestCase):
    def setUp(self):
        self.tool = os.environ.get(release_signature.TOOL_ENV)
        if not self.tool:
            if os.environ.get("TRACEWEAVE_REQUIRE_TOOLS") == "1":
                self.fail(release_signature.TOOL_ENV + " is not set")
            self.skipTest(release_signature.TOOL_ENV + " is not set")
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.release = Release(folder.name)
        subprocess.run([self.tool, "keygen", "--key", str(self.release.key), "--public", str(self.release.public)],
                       input=PASSPHRASE, text=True, check=True, capture_output=True)

    def check(self, version="1.2.3", commit=COMMIT):
        return release_signature.check(self.release.out, version, commit, self.release.public, self.tool)["status"]

    def test_package_sign_verify_and_refuse(self):
        release = self.release
        result = release.package("--sign-key", release.key)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertNotIn(PASSPHRASE.strip(), result.stdout + result.stderr)
        self.assertEqual(json.loads(result.stdout.splitlines()[-1])["signature"]["status"], "verified")
        self.assertEqual(self.check(), "verified")
        self.assertEqual(self.check(version="1.2.2"), "refused")
        self.assertEqual(self.check(commit="f" * 40), "refused")

        # The same directory through the APK verifier's --release-dir.
        report = release.preflight / "build_report.json"
        args = argparse.Namespace(release_dir=release.out, report=report, public_key=release.public,
                                  release_sign_tool=self.tool, allow_unsigned=False)
        apk = digest(b"synthetic apk")
        self.assertEqual(verify_release_android.check_release(args, {"version": "1.2.3", "apk_sha256": apk})["status"], "verified")
        with self.assertRaises(ValueError):
            verify_release_android.check_release(args, {"version": "1.2.3", "apk_sha256": "0" * 64})

        # Both the APK and SHA256SUMS replaced: the checksums agree, the signature does not.
        name = release.out / "traceweave-1.2.3.apk"
        name.write_bytes(b"evil apk")
        sums = "".join(f"{digest(path.read_bytes())}  {path.name}\n" for path in sorted(release.out.iterdir())
                       if path.name not in verify_github_release.NOT_IN_SUMS)
        (release.out / "SHA256SUMS").write_text(sums)
        verify_github_release.local_digests(release.out)
        self.assertEqual(self.check(), "refused")
        # An invalid signature is not "unsigned", so --allow-unsigned does not help.
        self.assertFalse(release_signature.accepted({"status": self.check()}, True))
        # Removing the signature is reported as not signed.
        (release.out / release_signature.SIGNATURE).unlink()
        self.assertEqual(self.check(), "not_signed")
        self.assertFalse(release_signature.accepted({"status": "not_signed"}, False))

    def test_a_wrong_passphrase_or_another_pinned_key_fails(self):
        release = self.release
        result = release.package("--sign-key", release.key, "--allow-unsigned", passphrase="another passphrase\n")
        self.assertEqual(result.returncode, 2)
        self.assertFalse((release.out / release_signature.MANIFEST).exists())
        release.out = release.folder / "second"
        subprocess.run([self.tool, "keygen", "--key", str(release.folder / "k2"), "--public", str(release.folder / "p2")],
                       input=PASSPHRASE, text=True, check=True, capture_output=True)
        result = release.package("--sign-key", release.folder / "k2", "--allow-unsigned")
        self.assertEqual(result.returncode, 1, "a signature by a key that is not pinned is refused")
        self.assertFalse(json.loads(result.stdout.splitlines()[-1])["ok"])


if __name__ == "__main__":
    unittest.main()
