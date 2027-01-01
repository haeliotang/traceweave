# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later

from pathlib import Path
import re
import unittest

EDGE = Path(__file__).resolve().parents[1] / 'android'


DEBUG_GATES = {'debuggable()', '(getApplicationInfo().flags & android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE) != 0'}
READS = re.compile(r'\.get\w*Extras?\(\s*(?:"(\w+)")?')


def conditions(source):
    """(start, text) of every if condition, found by counting parentheses."""
    for match in re.finditer(r'\bif \(', source):
        depth, end = 1, match.end()
        while depth:
            depth += {'(': 1, ')': -1}.get(source[end], 0)
            end += 1
        yield match.end(), source[match.end():end - 1]


def required_terms(condition):
    """The operands of && at the top level: all of them must hold."""
    terms, depth = [''], 0
    for part in re.split(r'([()]|&&)', condition):
        depth += {'(': 1, ')': -1}.get(part, 0)
        if part == '&&' and not depth:
            terms.append('')
        else:
            terms[-1] += part
    return {' '.join(term.split()) for term in terms}


class TestEdgeFixtureGate(unittest.TestCase):
    def test_every_extra_needs_a_debug_build(self):
        """MainActivity is exported, so another app can send any extra, also start and stop."""
        source = (EDGE / 'src/com/inceptless/traceweave/edge/MainActivity.java').read_text()
        gated, entries = set(), 0
        for start, text in conditions(source):
            reads = {start + match.start() for match in READS.finditer(text)}
            if reads and required_terms(text) & DEBUG_GATES:
                gated |= reads
                entries += 1
        self.assertGreater(entries, 22)
        ungated = {match.group(1) for match in READS.finditer(source) if match.start() not in gated}
        # Options that are only read inside an entry checked here.
        self.assertEqual(ungated, {'verifyBoundStop', 'verifyPrivateOutput', 'colorRecoveryFailureFixture',
                                   'finishPrivateFixture', 'approvedPrivateFixture'})

    def test_released_manifest_is_not_debuggable(self):
        self.assertNotIn('android:debuggable', (EDGE / 'AndroidManifest.xml').read_text())


if __name__ == '__main__':
    unittest.main()
