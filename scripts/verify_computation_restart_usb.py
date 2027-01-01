#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later

"""Check on a device that an interrupted reservation still counts after the app restarts.

Needs a newly installed probe (com.inceptless.traceweave.edge.synthetic) without a session ledger.
The owners are made for this run and their keys never reach the device. No participant is started.
"""
import argparse
import json
import os
from pathlib import Path
import shlex
import subprocess
import sys
import tempfile
import time
import uuid

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from scripts import owner_approval_fixture as approvals

PACKAGE = 'com.inceptless.traceweave.edge.synthetic'
RECEIVER = PACKAGE + '/com.inceptless.traceweave.edge.SyntheticComputationRestartReceiver'
# The circuit the receiver pins.
APPROVED_CIRCUIT = 'ba00463c74f7899a069305ab7edf8041234dea76ae6fb5a430182191c924dca2'
REQUEST = 'files/restart_computation_request'
LEDGER = 'files/computation_sessions.bin'
REQUEST_FILES = ('bindings.bin', 'owner0.pub', 'owner1.pub', 'owner0.sig', 'owner1.sig')


def make_request(directory):
    """A signed request for a random session and two random model commitments."""
    bindings = bytearray(192)
    for block in range(0, 192, 64):
        value = os.urandom(32)
        bindings[block:block + 31] = value[:31]
        bindings[block + 32] = value[31]
    Path(directory, 'bindings.bin').write_bytes(bindings)
    _, *keys = approvals.owners(directory)
    approvals.approve(directory, keys, 'compute', APPROVED_CIRCUIT, bindings)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--adb', type=Path, required=True)
    parser.add_argument('--serial', required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()

    def adb(command, data=None, check=True):
        return subprocess.run([str(args.adb), '-s', args.serial, 'shell', shlex.join(command)], input=data,
                              capture_output=True, check=check, timeout=30)

    def app(command, data=None, check=True):
        return adb(['run-as', PACKAGE, *command], data, check)

    def broadcast(phase):
        nonce = uuid.uuid4().hex
        adb(['am', 'broadcast', '-n', RECEIVER, '--es', 'phase', phase, '--es', 'nonce', nonce])
        deadline = time.monotonic() + 20
        while time.monotonic() < deadline:
            result = app(['cat', 'files/computation_restart.json'], check=False)
            if result.returncode == 0:
                try:
                    receipt = json.loads(result.stdout)
                except ValueError:  # still being written
                    receipt = {}
                if receipt.get('nonce') == nonce:
                    return receipt
            time.sleep(.2)
        raise RuntimeError('no receipt for phase ' + phase)

    app(['mkdir', '-p', REQUEST])
    with tempfile.TemporaryDirectory() as directory:
        make_request(directory)
        for name in REQUEST_FILES:
            app(['sh', '-c', 'cat > ' + REQUEST + '/' + name], Path(directory, name).read_bytes())
    report = {'passed': False, 'scope': 'synthetic_reservation_and_app_restart_no_participant_no_power_loss',
              'reserve': broadcast('reserve')}
    if report['reserve'].get('passed') is True:
        before = app(['cat', LEDGER]).stdout
        adb(['am', 'force-stop', PACKAGE])
        report['replay'] = broadcast('replay')
        report['app_restarted'] = report['replay'].get('pid') != report['reserve'].get('pid')
        report['ledger_unchanged'] = len(before) == 32 and app(['cat', LEDGER]).stdout == before
        report['passed'] = (report['replay'].get('passed') is True and report['app_restarted']
                            and report['ledger_unchanged'])
    args.output.write_text(json.dumps(report, indent=2) + '\n')
    print(json.dumps({'passed': report['passed']}))
    return 0 if report['passed'] else 1


if __name__ == '__main__':
    sys.exit(main())
