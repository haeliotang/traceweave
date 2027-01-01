#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later

"""Run tests that must really run: a skipped or missing test is a failure.

    python3 scripts/ci/run_required_tests.py tests/test_private_computation_approval.py ...
"""
import sys

import pytest


class NoSkips:
    def __init__(self):
        self.skipped, self.passed = [], 0

    def pytest_runtest_logreport(self, report):
        if report.skipped:
            self.skipped.append(report.nodeid)
        self.passed += report.when == "call" and report.passed

    def pytest_collectreport(self, report):
        if report.skipped:
            self.skipped.append(report.nodeid)


def main(paths):
    if not paths:
        raise SystemExit("name at least one test file")
    counter = NoSkips()
    code = pytest.main(["-q", *paths], plugins=[counter])
    for name in counter.skipped:
        print("REQUIRED TEST DID NOT RUN: " + name, file=sys.stderr)
    return int(code) or int(bool(counter.skipped) or not counter.passed)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
