#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later

"""Check synthetic TLS channel session/circuit binding before MPC setup."""
import argparse
import hashlib
import json
from pathlib import Path
import ssl
import subprocess
import tempfile
import time

# Frame layout: magic and version (8 bytes), role (1), channel (4), session (32), circuit (32).
FRAME_CASES = [('wrong_role', 8, 1), ('wrong_channel', 12, 1), ('legacy_version_1', 7, 1),
               ('legacy_version_2', 7, 2), ('unknown_version', 7, 4)]


def altered_frame(openssl, command, identities, port, offset, value):
    """Run party 1 against an authenticated party 2 that changes one byte of its frame.

    The peer is the openssl program: Python's own ssl module can be linked to a release without
    the hybrid group and ML-DSA.
    """
    child = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    peer = None
    try:
        child.stdin.write(b'0000\n'); child.stdin.close(); child.stdin = None
        deadline = time.monotonic() + 5
        while True:
            peer = subprocess.Popen([str(openssl), 's_client', '-quiet', '-tls1_3', '-groups', 'X25519MLKEM768',
                '-connect', f'127.0.0.1:{port}', '-CAfile', str(identities / '1.pem'), '-verify_return_error',
                '-cert', str(identities / '2.pem'), '-key', str(identities / '2.key')], bufsize=0,
                stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
            ready = peer.stdout.read(1)
            if ready or child.poll() is not None or time.monotonic() >= deadline:
                break
            peer.communicate()
            time.sleep(.05)
        if ready != b'\1':
            raise ValueError('authenticated peer was not accepted')
        peer.stdin.write(b'\1')
        frame = bytearray()
        while len(frame) < 77:
            part = peer.stdout.read(77 - len(frame))
            if not part:
                raise ValueError('missing protocol frame')
            frame.extend(part)
        frame[8] = 2
        frame[offset] = value
        peer.stdin.write(frame)
        stdout, stderr = child.communicate(timeout=15)
        return child.returncode, stdout, stderr
    finally:
        for process in (child, peer):
            if process is not None and process.poll() is None:
                process.kill()
                process.communicate()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('binary', 'identities', 'circuit', 'output'):
        parser.add_argument('--' + name, type=Path, required=True)
    parser.add_argument('--openssl', type=Path, default='openssl', help='OpenSSL 3.5 or newer')
    args = parser.parse_args()
    receipts = []
    with tempfile.TemporaryDirectory(prefix='traceform-tls-binding-') as directory:
        changed = Path(directory) / 'different-circuit.txt'
        source = args.circuit.read_text()
        if ' AND' not in source:
            raise ValueError('synthetic AND circuit required')
        changed.write_text(source.replace(' AND', ' XOR', 1))
        for case in ('matching', 'session_mismatch', 'circuit_mismatch'):
            children = []
            try:
                for role in (1, 2):
                    peer = 3 - role
                    root = args.identities
                    pin = hashlib.sha256(ssl.PEM_cert_to_DER_cert((root / f'{peer}.pem').read_text())).hexdigest()
                    session = '22' * 32 if role == 2 and case == 'session_mismatch' else '11' * 32
                    circuit = changed if role == 2 and case == 'circuit_mismatch' else args.circuit
                    child = subprocess.Popen([str(args.binary), str(role), '23793', str(circuit),
                        str(root / f'{role}.pem'), str(root / f'{role}.key'), str(root / f'{peer}.pem'), pin, session],
                        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
                    children.append(child)
                    child.stdin.write(b'0000\n')
                    child.stdin.close()
                    child.stdin = None
                    if role == 1: time.sleep(.1)
                parties = []
                for child in children:
                    stdout, stderr = child.communicate(timeout=15)
                    passed = (child.returncode == 0 and b'PUBLIC_OUTPUT=000010' in stdout if case == 'matching'
                              else child.returncode != 0 and b'PUBLIC_OUTPUT=' not in stdout
                              and b'protocol channel binding rejected' in stderr)
                    parties.append({'passed': passed, 'exit_code': child.returncode, 'stderr': stderr.decode()})
                assert all(p['passed'] for p in parties), (case, parties)
                receipts.append({'case': case, 'passed': True, 'parties': parties})
            finally:
                for child in children:
                    if child.poll() is None:
                        child.kill()
                        child.communicate()
        # A correctly authenticated synthetic peer deliberately sends wrong
        # protocol metadata. TLS identity alone must not accept these frames.
        for case, offset, value in FRAME_CASES:
            root = args.identities
            pin = hashlib.sha256(ssl.PEM_cert_to_DER_cert((root / '2.pem').read_text())).hexdigest()
            code, stdout, stderr = altered_frame(args.openssl, [str(args.binary), '1', '23793', str(args.circuit),
                str(root / '1.pem'), str(root / '1.key'), str(root / '2.pem'), pin, '11' * 32], root, 23793, offset, value)
            assert code != 0 and b'PUBLIC_OUTPUT=' not in stdout
            assert b'protocol channel binding rejected' in stderr
            receipts.append({'case': case, 'passed': True, 'authenticated_peer_metadata_rejected': True})
    args.output.write_text(json.dumps({'passed': True, 'cases': receipts,
        'binary_sha256': hashlib.sha256(args.binary.read_bytes()).hexdigest(),
        'scope': 'synthetic_loopback_tls_session_and_circuit_binding_not_replay_policy'}, indent=2) + '\n')
    print(json.dumps({'passed': True, 'cases': len(receipts)}))


if __name__ == '__main__':
    main()
