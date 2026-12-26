# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later

from pathlib import Path
import re
import unittest

EDGE = Path(__file__).resolve().parents[1] / 'android'


class TestEdgeFixtureGate(unittest.TestCase):
    def test_every_fixture_request_needs_a_debug_build(self):
        """MainActivity is exported, so another app can send any extra."""
        source = (EDGE / 'src/com/inceptless/traceweave/edge/MainActivity.java').read_text()
        conditions = re.findall(r'\bif \((.*?)\) \{', source, re.DOTALL)
        entries = [text for text in conditions if 'intent.getBooleanExtra("verify' in text]
        named = {name for text in entries for name in re.findall(r'getBooleanExtra\("(verify\w+)"', text)}
        # Options that are only read inside an entry checked here.
        nested = {'verifyBoundStop'}
        self.assertEqual(set(re.findall(r'getBooleanExtra\("(verify\w+)"', source)) - named, nested)
        self.assertGreater(len(entries), 20)
        for text in entries:
            with self.subTest(entry=re.search(r'verify\w+', text).group()):
                self.assertTrue('debuggable()' in text or 'ApplicationInfo.FLAG_DEBUGGABLE' in text, text)

    def test_released_manifest_is_not_debuggable(self):
        self.assertNotIn('android:debuggable', (EDGE / 'AndroidManifest.xml').read_text())


if __name__ == '__main__':
    unittest.main()
