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
import re
import shutil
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

    def package(self, *extra, version="1.2.3", passphrase=PASSPHRASE, env=None):
        return subprocess.run([sys.executable, str(SCRIPTS / "package_release_android.py"), "--preflight-dir",
                               str(self.preflight), "--output-dir", str(self.out), "--version", version,
                               "--public-key", str(self.public), *map(str, extra)],
                              input=passphrase, capture_output=True, text=True, env={**os.environ, **(env or {})})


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

    def test_the_change_list_comes_from_git_and_no_placeholder_is_published(self):
        repository = self.release.folder / "repository"
        env = {"GIT_DIR": str(repository / ".git"), "GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_SYSTEM": os.devnull}

        def git(*arguments):
            return subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@example.invalid", *arguments],
                                  env={**os.environ, **env}, check=True, capture_output=True, text=True).stdout.strip()
        git("init", "-q", str(repository))
        commits = []
        for subject in ("first", "second change", "third change", "after the build"):
            git("commit", "-q", "--allow-empty", "-m", subject)
            commits.append(git("rev-parse", "HEAD"))
        for name in ("preflight.json", "build_report.json"):
            self.release.update(name, git_commit=commits[2])
        (self.release.preflight / "release_notes.md").write_text("## 变更\n\n- （未填写）\n")
        for extra in ((), ("--changes-from", "no-such-tag"), ("--changes-from", commits[2])):
            with self.subTest(extra=extra):
                result = self.release.package("--allow-unsigned", *extra, env=env)
                self.assertEqual(result.returncode, 2)
                self.assertIn("--changes-from", result.stderr)
                self.assertFalse(self.release.out.exists())
        result = self.release.package("--allow-unsigned", "--changes-from", commits[0], env=env)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual((self.release.out / "RELEASE_NOTES.md").read_text(), "## 变更\n\n- third change\n- second change\n")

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


def commands(name):
    """The commands in the shell blocks of a document, with continued lines joined."""
    blocks = re.findall(r"(?ms)^ *```(?:bash|sh)\n(.*?)^ *```", (ROOT / name).read_text())
    return [line for block in blocks for line in block.replace("\\\n", " ").splitlines()]


class DocumentedStepsTests(unittest.TestCase):
    PROCESS, RUNBOOK = "docs/agent_os_release_process.md", "docs/release_runbook_2026-10-31.md"
    CUSTODY = "docs/signing_custody_checklist.md"
    DOCUMENTS = (PROCESS, RUNBOOK, CUSTODY, "docs/sync_android_build.md", "docs/local_device_archives.md")

    def test_documented_options_exist(self):
        checked = 0
        for name in self.DOCUMENTS:
            for line in commands(name):
                script = re.search(r"python3 ((?:agent_os/)?scripts/\w+\.py)", line)
                if not script:
                    continue
                source = (ROOT / script[1]).read_text()
                if "release_signature.add_arguments(" in source:
                    source += (SCRIPTS / "release_signature.py").read_text()
                for option in re.findall(r"\s(--[a-z-]+)", line[script.end():]):
                    checked += 1
                    with self.subTest(document=name, script=script[1], option=option):
                        self.assertRegex(source, rf"['\"]{option}['\"]")
        self.assertGreater(checked, 40)

    def test_the_signing_tool_is_called_as_it_expects(self):
        usage = (ROOT / "agent_os/crypto/src/bin/release_sign.rs").read_text().split('const USAGE: &str = "', 1)[1].split('";', 1)[0]
        calls = [re.search(r'RELEASE_SIGN" (\w+) (.*)', line) for line in commands(self.PROCESS)]
        calls = {call[1]: re.findall(r"--[a-z]+", call[2].split("$(", 1)[0]) for call in calls if call}
        self.assertEqual(set(calls), {"keygen", "verify"})
        for command, options in calls.items():
            expected = re.search(rf"traceweave-release-sign {command} +(.*)", usage)[1]
            self.assertEqual(options, re.findall(r"--[a-z]+", expected))

    def test_a_release_is_signed_and_its_libraries_have_a_build_report(self):
        for name in (self.PROCESS, self.RUNBOOK):
            lines = commands(name)
            self.assertTrue(any("build_sync_library_android.py" in line for line in lines))
            packaging = [line for line in lines if "package_release_android.py" in line]
            self.assertTrue(packaging)
            for line in packaging:
                self.assertIn("--sign-key", line)
            self.assertNotIn("--allow-unsigned", "\n".join(lines))
        for name in (self.PROCESS, self.RUNBOOK, "docs/sync_android_build.md"):
            self.assertNotIn("target/aarch64-linux-android/release", (ROOT / name).read_text())
        self.assertIn("## 什么时候可以用 `--allow-unsigned`", (ROOT / self.PROCESS).read_text())

    def test_the_old_container_is_named_in_the_drill(self):
        drill = next(line for line in commands(self.CUSTODY) if "recover_signing_archive.py" in line)
        self.assertIn("--legacy-container", drill)
        self.assertTrue(any("edge_encrypted_archive.py migrate" in line for line in commands(self.CUSTODY)))

    def test_a_failed_password_lookup_stops_the_documented_commands(self):
        blocks = re.findall(r"(?ms)^```bash\n(\(\n.*?^\))\n```", (ROOT / self.RUNBOOK).read_text())
        self.assertEqual(len(blocks), 2)
        self.assertEqual((ROOT / self.RUNBOOK).read_text().count("find-generic-password"), 4, "every lookup is in such a block, or shows no secret")
        with tempfile.TemporaryDirectory() as folder:
            tools = pathlib.Path(folder)
            (tools / "python3").write_text('#!/bin/sh\nprintf "ran with %s" "$AGENT_OS_KEYSTORE_PASSWORD"\n')
            (tools / "python3").chmod(0o755)
            for block in blocks:
                script = re.sub(r"<[^<>\n]+>|\.\.\.", "x", block)
                for body, expected in [("exit 44", ""), ("exit 0", ""), ("echo secret", "ran with secret")]:
                    (tools / "security").write_text("#!/bin/sh\n" + body + "\n")
                    (tools / "security").chmod(0o755)
                    for shell in filter(shutil.which, ("bash", "zsh")):
                        with self.subTest(shell=shell, body=body):
                            result = subprocess.run([shutil.which(shell), "-c", script], capture_output=True, text=True,
                                                    env={"PATH": f"{tools}:/usr/bin:/bin", "HOME": folder, "SIGNING_SERVICE": "s"})
                            self.assertEqual(result.stdout, expected)
                            self.assertEqual(result.returncode == 0, bool(expected))

    def test_users_are_told_to_compare_the_certificate_before_they_install(self):
        signer = "9effee32f57b35c256529e97cd8db435813e84025d48601c00770b6adf95a6db"
        for name, required, unsigned in [("README.md", "This step is required", "no signed release manifest"),
                                         ("README.zh-CN.md", "首次安装前必须核对签名证书", "没有签名的发布清单")]:
            with self.subTest(name=name):
                before = (ROOT / name).read_text().split("adb install", 1)[0]
                for text in (required, unsigned, "apksigner verify --print-certs", signer):
                    self.assertIn(text, before)
        self.assertIn("apksigner verify --print-certs", (SCRIPTS / "release_notes_android.py").read_text())

    def test_the_archive_guide_names_the_passphrase_and_the_way_back(self):
        text = (ROOT / "docs/local_device_archives.md").read_text()
        for word in ("passphrase", ".edgea", "--decrypt", "stay unencrypted"):
            self.assertIn(word, text)
        self.assertNotIn("<archive-id>.tar.gz", text)


if __name__ == "__main__":
    unittest.main()
