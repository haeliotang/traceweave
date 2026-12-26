# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later

"""Keep the CI workflow aligned with the pinned model runtime and scripts."""
import pathlib
import re
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
WORKFLOW = ROOT / ".github/workflows/agent-os-android.yml"
PINNED_LLAMA = "d78f40d9d34d7a72ecdcd2e854f75ff86afc8ca3"
RUNTIME_SCRIPT = ROOT / "agent_os/scripts/build_experimental_model_runtime.py"


class CiWorkflowTests(unittest.TestCase):
    def setUp(self):
        self.text = WORKFLOW.read_text()

    def test_workflow_pins_the_model_runtime_commit(self):
        self.assertIn(PINNED_LLAMA, self.text)

    def test_workflow_commit_matches_the_runtime_script(self):
        match = re.search(r'COMMIT\s*=\s*"([0-9a-f]{40})"', RUNTIME_SCRIPT.read_text())
        self.assertIsNotNone(match, "runtime script should declare a pinned commit")
        self.assertEqual(match.group(1), PINNED_LLAMA)

    def test_every_push_is_tested(self):
        """The repository is public and Actions minutes are free, so no job may be
        gated on the old quota-saving [ci] marker."""
        self.assertNotIn("[ci]')", self.text, "no job may keep the opt-in guard")
        self.assertEqual(self.text.count("contains(github.event.head_commit.message"), 0,
                         "guards must not come back")
        self.assertIn("workflow_dispatch:", self.text)
        self.assertIn("  push:", self.text)
        self.assertIn("  pull_request:", self.text)

    def test_workflow_runs_the_android_gate(self):
        self.assertIn("ci_android.py", self.text)
        self.assertIn("unittest", (ROOT / "agent_os/scripts/ci_android.py").read_text())

    def jobs(self):
        """{job: its text}. No YAML package: this runs with the standard library."""
        body = self.text.split("\njobs:\n", 1)[1]
        parts = re.split(r"(?m)^  ([a-z0-9-]+):\n", body)
        return dict(zip(parts[1::2], parts[2::2]))

    def test_actions_are_pinned_and_permissions_are_minimal(self):
        uses = re.findall(r"uses:\s*(\S+)", self.text)
        self.assertTrue(uses)
        for action in uses:
            self.assertRegex(action, r"^[\w./-]+@[0-9a-f]{40}$", "pin actions by commit")
        self.assertEqual(re.findall(r"(?m)^\s*permissions:.*(?:\n\s+[a-z-]+: .*)*", self.text),
                         ["\npermissions:\n  contents: read"], "one read-only permission block")
        self.assertEqual(self.text.count("persist-credentials: false"), len(uses))
        self.assertNotIn("pull_request_target", self.text)
        self.assertNotIn("secrets.", self.text)
        self.assertNotIn("continue-on-error", self.text)

    def test_every_security_gate_is_a_job(self):
        jobs = self.jobs()
        for job, commands in {
                "advisories": ["scripts/ci/cargo_deny_all.sh advisories"],
                "policy": ["security/check_crypto.py", "test_check_crypto.py", "gitleaks\" git ", "gitleaks\" dir ",
                           "sha256sum --check"],
                "crypto": ["--features tls,rng-fault-injection", "--test malformed", "agent_os/crypto_jni",
                           "TRACEWEAVE_REQUIRE_TOOLS=1", "test_release_signature.py"],
                "rust-core": ["agent_os/core"],
                "sync-transport": ["agent_os/sync", "cargo test --locked"],
                "portable-core": ["agent_os/portable", "agent_os/node", "cargo test --locked"],
                "android-host": ["build_sync_library_android.py", "--sync-runtime", "ndk;26.3.11579264"],
                "license": ["scripts/ci/cargo_deny_all.sh\n", "lint"],
                "edge-approvals": ["run_required_tests.py", "test_private_computation_approval.py",
                                   "test_approved_private_alignment.py", "test_computation_session_reservation.py"],
                "python-suites": ["run_required_tests.py", "test_edge_encrypted_archive.py", "python3 -m pytest"]}.items():
            for command in commands:
                with self.subTest(job=job, command=command):
                    self.assertIn(command, jobs[job])
        for job in ("crypto", "sync-transport", "portable-core"):
            self.assertIn("os: [ubuntu-24.04, macos-15]", jobs[job])

    def test_only_the_advisory_scan_runs_on_the_schedule(self):
        self.assertRegex(self.text, r'(?m)^  schedule:\n    - cron: "\d+ \d+ \* \* \*"$')
        conditions = {name: re.findall(r"(?m)^    if: (.*)$", text) for name, text in self.jobs().items()}
        self.assertEqual([name for name, found in conditions.items() if not found], ["advisories"])
        for name, found in conditions.items():
            if name != "advisories":
                self.assertEqual(found, ["github.event_name != 'schedule'"], name)
        self.assertNotRegex(self.text, r"(?m)^ {6,}if:", "no step may be skipped by a condition")

    def test_tools_and_packages_are_locked(self):
        for line in re.findall(r"(?m)^.*pip\" install.*$", self.text):
            self.assertIn("--require-hashes", line)
        for line in re.findall(r"(?m)^.*cargo (?:install|test|build|check|clippy).*$", self.text):
            self.assertIn("--locked", line)
            self.assertIn("rustup run 1.94.0 cargo", line)
        for name in ("tests", "reuse"):
            text = (ROOT / f"scripts/ci/requirements-{name}.txt").read_text()
            blocks = re.findall(r"(?m)^[a-z0-9].*(?:\n[ ]+.*)*", text)
            self.assertGreater(len(blocks), 5)
            for block in blocks:
                self.assertRegex(block, r"^[a-z0-9-]+(?:\[[^\]]+\])?==\S+")
                self.assertIn("--hash=sha256:", block)

    def test_every_lock_file_is_covered(self):
        """The script asks git, so a new crate cannot be forgotten in a list."""
        script = (ROOT / "scripts/ci/cargo_deny_all.sh").read_text()
        self.assertIn("ls-files -- 'Cargo.lock' '*/Cargo.lock'", script)
        self.assertIn("deny.toml advisories bans licenses sources", script)
        policy = (ROOT / "deny.toml").read_text()
        for setting in ('unknown-registry = "deny"', 'unknown-git = "deny"', '{ crate = "libp2p-noise"', '{ crate = "ring"'):
            self.assertIn(setting, policy)


if __name__ == "__main__":
    unittest.main()
