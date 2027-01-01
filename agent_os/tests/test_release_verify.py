# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later

import hashlib
import importlib.util
import json
import pathlib
import stat
import sys
import tempfile
import unittest
from unittest import mock

ROOT = pathlib.Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("verify_release", ROOT / "agent_os/scripts/verify_github_release.py")
MODULE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MODULE)


class ReleaseVerifyTests(unittest.TestCase):
    def test_matching_assets(self):
        local = {"a.apk": "abc", "SHA256SUMS": "def"}
        remote = [{"name": "a.apk", "digest": "sha256:abc"}, {"name": "SHA256SUMS", "digest": "sha256:def"}]
        report = MODULE.compare(local, remote)
        self.assertTrue(report["ok"])

    def test_extra_asset_fails_the_check(self):
        """An attacker adding a second APK to the release must not pass verification."""
        local = {"a.apk": "abc"}
        remote = [{"name": "a.apk", "digest": "sha256:abc"},
                  {"name": "evil.apk", "digest": "sha256:999"}]
        report = MODULE.compare(local, remote)
        self.assertFalse(report["ok"])
        self.assertEqual(report["extra"], ["evil.apk"])

    def test_identity_checks(self):
        local = {"a.apk": "abc"}
        remote = [{"name": "a.apk", "digest": "sha256:abc"}]
        report = MODULE.compare(local, remote)
        MODULE.check_identity(report, "v1", {"tagName": "v2", "isDraft": False, "body": "x"}, None)
        self.assertFalse(report["ok"])
        self.assertIn("tag mismatch: v2", report["identity_problems"][0])

        report = MODULE.compare(local, remote)
        MODULE.check_identity(report, "v1", {"tagName": "v1", "isDraft": True, "body": "x"}, None)
        self.assertFalse(report["ok"])
        self.assertTrue(any("draft" in item for item in report["identity_problems"]))

        report = MODULE.compare(local, remote)
        MODULE.check_identity(report, "v1", {"tagName": "v1", "isDraft": False, "body": "x"}, None)
        self.assertTrue(report["ok"])

    def test_missing_and_mismatch(self):
        local = {"a.apk": "abc", "b.json": "111"}
        remote = [{"name": "a.apk", "digest": "sha256:zzz"}]
        report = MODULE.compare(local, remote)
        self.assertFalse(report["ok"])
        self.assertEqual(report["missing"], ["b.json"])
        self.assertEqual(report["mismatched"], ["a.apk"])

    def test_a_missing_or_changed_checksum_file_fails(self):
        local = {"a.apk": "abc", "SHA256SUMS": "def"}
        apk = {"name": "a.apk", "digest": "sha256:abc"}
        report = MODULE.compare(local, [apk])
        self.assertFalse(report["ok"])
        self.assertEqual(report["missing"], ["SHA256SUMS"])
        report = MODULE.compare(local, [apk, {"name": "SHA256SUMS", "digest": "sha256:000"}])
        self.assertFalse(report["ok"])
        self.assertEqual(report["mismatched"], ["SHA256SUMS"])
        self.assertFalse(MODULE.compare(local, [apk, {"name": "SHA256SUMS", "digest": None}])["ok"])

    def test_local_checksums_must_match_the_local_files(self):
        with tempfile.TemporaryDirectory() as folder:
            folder = pathlib.Path(folder)
            (folder / "a.apk").write_bytes(b"apk")
            line = hashlib.sha256(b"apk").hexdigest() + "  a.apk\n"
            (folder / "SHA256SUMS").write_text(line)
            self.assertEqual(set(MODULE.local_digests(folder)), {"a.apk", "SHA256SUMS"})
            (folder / "SHA256SUMS").write_text(line + "0" * 64 + "  b.apk\n")
            with self.assertRaises(ValueError):
                MODULE.local_digests(folder)

    def test_an_unsigned_release_needs_the_explicit_option(self):
        for status, allow, ok in [("verified", False, True), ("not_signed", False, False),
                                  ("not_signed", True, True), ("refused", True, False)]:
            with self.subTest(status=status, allow=allow):
                report = MODULE.check_signature({"ok": True}, {"status": status}, allow)
                self.assertEqual(report["ok"], ok)
                self.assertEqual(report["signature"]["status"], status)

    def run_main(self, folder, commit, *options):
        """The whole script with a stand-in for gh that reports the local files."""
        folder = pathlib.Path(folder)
        release = folder / "release"
        assets = [{"name": path.name, "digest": "sha256:" + hashlib.sha256(path.read_bytes()).hexdigest()}
                  for path in release.iterdir()]
        answer = json.dumps({"tagName": "v1.2.3", "isDraft": False, "body": "", "assets": assets})
        (folder / "answer.json").write_text(answer)
        gh = folder / "gh"
        gh.write_text("#!/bin/sh\ncat '%s'\n" % (folder / "answer.json"))
        gh.chmod(gh.stat().st_mode | stat.S_IXUSR)
        output = folder / "report.json"
        argv = ["verify", "--tag", "v1.2.3", "--release-dir", str(release), "--gh", str(gh), "--output", str(output),
                "--public-key", str(folder / "no-key.pub"), *options]
        with mock.patch.object(sys, "argv", argv), mock.patch.object(MODULE, "tag_commit", return_value=commit), \
                self.assertRaises(SystemExit) as stop:
            MODULE.main()
        return stop.exception.code, json.loads(output.read_text()) if output.exists() else None

    def test_whole_run_reports_unsigned_and_checks_the_tag(self):
        with tempfile.TemporaryDirectory() as folder:
            release = pathlib.Path(folder) / "release"
            release.mkdir()
            (release / "build_report.json").write_text(json.dumps({"git_commit": "a" * 40}))
            (release / "SHA256SUMS").write_text(
                hashlib.sha256((release / "build_report.json").read_bytes()).hexdigest() + "  build_report.json\n")
            code, _ = self.run_main(folder, "b" * 40, "--allow-unsigned")
            self.assertEqual(code, 2, "the tag must point to the commit of the build")
            code, report = self.run_main(folder, "a" * 40)
            self.assertEqual((code, report["signature"]["status"]), (1, "not_signed"))
            code, report = self.run_main(folder, "a" * 40, "--allow-unsigned")
            self.assertEqual((code, report["signature"]["status"]), (0, "not_signed"))

    def test_an_unknown_tag_is_an_error(self):
        with self.assertRaises(ValueError):
            MODULE.tag_commit("v0.0.0-does-not-exist")


if __name__ == "__main__":
    unittest.main()
