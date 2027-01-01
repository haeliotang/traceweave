# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later

"""Scripts and workflows must not contain a device serial, a home folder or a private address."""
import pathlib
import re
import subprocess
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
FOLDERS = ["agent_os/scripts", "scripts", ".github"]
RULES = {
    # Termux has one fixed home folder on every phone.
    "home folder": re.compile(r"(?<!com\.termux/files)/(?:Users|home)/[A-Za-z0-9._-]+/"),
    # Pixel and most other serials: a long word of capitals and digits with at least four digits.
    "device serial": re.compile(r"(?i:serial|device)[A-Za-z_]*\W{1,6}(?:-)?(?=(?:[A-Z]*\d){4})[0-9A-Z]{8,20}\b"),
    "private address": re.compile(r"\b(?:192\.168|10\.\d{1,3}|172\.(?:1[6-9]|2\d|3[01]))\.\d{1,3}\.\d{1,3}\b"),
}


def findings(text):
    return [name for name, pattern in RULES.items() if pattern.search(text)]


class PersonalDataTests(unittest.TestCase):
    def test_the_rules_find_what_they_are_for(self):
        self.assertEqual(findings('DEVICE_ID="${ADB_DEVICE:-12345ABCD67890}"'), ["device serial"])
        self.assertEqual(findings("--serial 12345ABCD67890"), ["device serial"])
        self.assertEqual(findings("cd /Users/someone/project"), ["home folder"])
        self.assertEqual(findings("http://192.168.7.9:1"), ["private address"])
        self.assertEqual(findings('DEVICE_ID="${ADB_DEVICE:-}" 127.0.0.1'), [])

    def test_scripts_are_clean(self):
        names = subprocess.check_output(["git", "ls-files", "--cached", "--others", "--exclude-standard", *FOLDERS],
                                        cwd=ROOT, text=True).splitlines()
        self.assertGreater(len(names), 50)
        found = []
        for name in names:
            path = ROOT / name
            if path.is_file():
                for number, line in enumerate(path.read_text(errors="replace").splitlines(), 1):
                    found += [f"{name}:{number}: {rule}" for rule in findings(line)]
        self.assertEqual(found, [])

    def test_the_device_tool_has_no_default_device(self):
        result = subprocess.run(["bash", str(ROOT / "agent_os/scripts/deploy_substrate.sh"), "status", "android"],
                                env={"PATH": "/usr/bin:/bin"}, capture_output=True, text=True)
        self.assertEqual(result.returncode, 64)
        self.assertIn("ADB_DEVICE", result.stderr)


if __name__ == "__main__":
    unittest.main()
