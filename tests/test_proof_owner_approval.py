# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later

from pathlib import Path
import tempfile
import unittest

from scripts import owner_approval_fixture as approvals

EDGE = Path(__file__).resolve().parents[1] / 'android/src/com/inceptless/traceweave/edge'

HARNESS = '''package com.inceptless.traceweave.edge;
import java.io.File;
public final class ProofApprovalTest {
    public static void main(String[] args) throws Exception {
        String reason = args[2];
        try { OwnerAuthentication.verify(new File(args[0]), args[1], OwnerAuthentication.readOwners(new File(args[0]), "owner")); }
        catch (SecurityException refused) {
            if (reason.isEmpty() || !refused.getMessage().contains(reason)) throw refused;
            return;
        }
        if (!reason.isEmpty()) throw new AssertionError("accepted, expected: " + reason);
    }
}'''


class TestProofOwnerApproval(unittest.TestCase):
    """A proof package counts only with both owners' approval of exactly this proof, statement and key."""

    def test_package_changes_and_replaced_owners_are_refused(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            harness = root / 'ProofApprovalTest.java'
            harness.write_text(HARNESS)
            approvals.compile_java(directory, [EDGE / 'OwnerAuthentication.java', harness])
            _, *keys = approvals.owners(directory)
            inputs, proof, pin = bytes(range(224)), bytes(range(192)), 'c' * 64
            files = {'public_inputs.bin': inputs, 'proof.bin': proof,
                     **{f'owner{owner}.pub': Path(root, f'owner{owner}.pub').read_bytes() for owner in range(2)}}
            for name, content in files.items():
                root.joinpath(name).write_bytes(content)
            approvals.approve(root, keys, 'proof', pin, inputs + proof)
            for owner in range(2):
                files[f'owner{owner}.sig'] = root.joinpath(f'owner{owner}.sig').read_bytes()
            approvals.keygen(root / 'stranger')
            stranger = root.joinpath('stranger.pub').read_bytes()

            def check(reason, pin=pin, **changed):
                for name, content in changed.items():
                    root.joinpath(name.replace('__', '.')).write_bytes(content)
                result = approvals.java(directory, 'com.inceptless.traceweave.edge.ProofApprovalTest', directory, pin, reason)
                self.assertEqual(result.returncode, 0, (reason, result.stderr.decode()))
                for name in changed:
                    root.joinpath(name.replace('__', '.')).write_bytes(files[name.replace('__', '.')])

            rejected = 'owner signature rejected'
            check('')
            check(rejected, pin='d' * 64)
            check(rejected, owner1__pub=stranger)
            check(rejected, public_inputs__bin=b'\1' + inputs[1:])
            check(rejected, proof__bin=proof[:-1] + b'\0')
            check('invalid public material', proof__bin=proof[:-1])
            check('exceeds limit', public_inputs__bin=inputs + b'\0')
            check('distinct trusted owner keys', owner1__pub=files['owner0.pub'])
            check(rejected, owner0__sig=files['owner1.sig'])
            check(rejected, owner0__sig=approvals.sign(keys[0], 0, 'compute', pin, inputs + proof))
            check('')


if __name__ == '__main__':
    unittest.main()
