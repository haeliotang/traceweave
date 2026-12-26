# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later

from pathlib import Path
import sys
import tempfile
import unittest

from scripts import owner_approval_fixture as approvals


class TestApprovedPrivateAlignment(unittest.TestCase):
    def test_signatures_and_key_pin_gate_private_input_release(self):
        root = Path(__file__).resolve().parents[1]
        with tempfile.TemporaryDirectory() as directory:
            script = Path(directory, 'child.py')
            script.write_text("import sys\nfrom pathlib import Path\nassert sys.stdin.read() == '101\\n'\nroot = Path(sys.argv[3]).parent\nassert root.joinpath('computation_sessions.bin').stat().st_size == 32\nPath(sys.argv[3]).write_text('launched')\nassert not root.joinpath('crash').exists()\nprint('PUBLIC_OUTPUT=' + '1' + ('1' if root.joinpath('mismatch').exists() else '0') + '0'*847)\n")
            harness = Path(directory, 'ApprovedTest.java')
            harness.write_text('''package com.inceptless.traceweave.edge;
import java.io.File;
import java.nio.file.Files;
import java.security.MessageDigest;
public final class ApprovedTest {
    static String hash(byte[] bytes) throws Exception {
        StringBuilder value = new StringBuilder();
        for (byte b : MessageDigest.getInstance("SHA-256").digest(bytes)) value.append(String.format("%02x", b & 255));
        return value.toString();
    }
    static File root, circuit;
    static String pin;
    static byte[][] owners;
    static String run(String[] command) throws Exception {
        try (AlignmentQueryLease lease = AlignmentQueryLease.acquire(root)) {
            return ApprovedPrivateAlignment.run(command, circuit, root, hash(new byte[]{3}), root, pin, owners, "101", root, lease);
        }
    }
    static void rejected(String[] command, String reason) throws Exception {
        try { run(command); }
        catch (SecurityException expected) {
            if (!reason.equals(expected.getMessage())) throw expected;
            return;
        }
        throw new AssertionError("accepted, expected: " + reason);
    }
    public static void main(String[] args) throws Exception {
        root = new File(args[2]); File marker = new File(root, "launched");
        circuit = new File(root, "circuit"); Files.write(circuit.toPath(), new byte[]{3});
        byte[] key = new byte[]{7}, inputs = new byte[224], proof = new byte[192];
        pin = hash(key);
        Files.write(new File(root, "verifying_key.bin").toPath(), key);
        Files.write(new File(root, "public_inputs.bin").toPath(), inputs);
        Files.write(new File(root, "proof.bin").toPath(), proof);
        String[] signer = {args[3], args[4], args[5]};
        owners = OwnerAuthentication.readOwners(root, "owner"); byte[][] signatures = new byte[2][];
        OwnerSigner.approve(signer, root, "proof", pin, inputs, proof);
        for (int owner = 0; owner < 2; owner++)
            signatures[owner] = Files.readAllBytes(new File(root, "owner" + owner + ".sig").toPath());
        String[] command = new String[]{args[0], args[1], "1", "unused", marker.getAbsolutePath(), "", "", "",
            new String(new char[64]).replace('\\0', '0')};
        byte[] computeApproval = OwnerSigner.sign(signer, 0, 0, "compute", pin, inputs, proof);
        File reservations = new File(root, "computation_sessions.bin");
        for (int test = 0; test < 6; test++) {
            if (test == 0) Files.write(new File(root, "owner0.sig").toPath(), signatures[1]);
            if (test == 3) Files.write(new File(root, "owner0.sig").toPath(), computeApproval);
            if (test == 4) Files.write(new File(root, "owner0.sig").toPath(), new byte[OwnerAuthentication.MAX_SIGNATURE_BYTES + 1]);
            if (test == 5) Files.write(new File(root, "public_inputs.bin").toPath(), new byte[]{1});
            if (test == 1) Files.write(new File(root, "verifying_key.bin").toPath(), new byte[]{8});
            if (test == 2) Files.write(new File(root, "proof.bin").toPath(), new byte[191]);
            boolean rejected = false;
            try { run(command); }
            catch (Exception expected) { rejected = true; }
            if (!rejected || marker.exists()) throw new AssertionError("unapproved private input released");
            if (reservations.exists()) throw new AssertionError("unapproved request spent the session");
            Files.write(new File(root, "owner0.sig").toPath(), signatures[0]);
            Files.write(new File(root, "verifying_key.bin").toPath(), key);
            Files.write(new File(root, "proof.bin").toPath(), proof);
            Files.write(new File(root, "public_inputs.bin").toPath(), inputs);
        }
        try { ApprovedPrivateAlignment.run(command, circuit, root, hash(new byte[]{3}), root, pin, owners, "101", root, null); }
        catch (SecurityException expected) { }
        if (marker.exists() || reservations.exists()) throw new AssertionError("ran without a query lease");
        String output = run(command);
        if (!marker.exists() || output.length() != 849) throw new AssertionError("approved execution failed");
        Files.delete(marker.toPath());
        rejected(command, "replayed computation session");
        if (marker.exists() || reservations.length() != 32) throw new AssertionError("session used twice");

        // The peer used another model, or the participant died: the session stays spent.
        for (String failure : new String[]{"mismatch", "crash"}) {
            Files.delete(reservations.toPath());
            File trigger = new File(root, failure);
            Files.write(trigger.toPath(), new byte[0]);
            rejected(command, failure.equals("crash") ? "private computation rejected"
                : "private alignment output does not match public statement");
            if (!marker.exists() || reservations.length() != 32) throw new AssertionError("failed computation not recorded");
            Files.delete(marker.toPath());
            Files.delete(trigger.toPath());
            rejected(command, "replayed computation session");
            if (marker.exists()) throw new AssertionError("failed computation gave the peer a second try");
        }
        Files.delete(reservations.toPath());
        for (Class<?> internal : new Class<?>[]{ApprovedPrivateAlignment.class, PrivateParticipant.class})
            if (java.lang.reflect.Modifier.isPublic(internal.getModifiers()))
                throw new AssertionError("exported without a session ledger: " + internal);
        File ledger = new File(root, "zk_sessions.bin");
        byte[][] ledgers = new byte[][]{MessageDigest.getInstance("SHA-256").digest(new byte[32]), new byte[1], new byte[131072]};
        for (byte[] records : ledgers) {
            Files.write(ledger.toPath(), records);
            boolean rejected = false;
            try { run(command); }
            catch (SecurityException expected) { rejected = true; }
            if (!rejected || marker.exists()) throw new AssertionError("session preflight released private input");
            if (reservations.exists()) throw new AssertionError("spent session reserved again");
            if (!java.util.Arrays.equals(records, Files.readAllBytes(ledger.toPath()))) throw new AssertionError("preflight modified ledger");
        }
        Files.write(ledger.toPath(), new byte[0]);
        run(command);
        if (!marker.exists() || ledger.length() != 0) throw new AssertionError("empty ledger preflight failed");
        for (File file : root.listFiles())
            if (file.getName().startsWith("approved-alignment-") || file.getName().startsWith("private-circuit-"))
                throw new AssertionError("snapshot retained");
    }
}''')
            sources = ['PrivateAlignmentOutput', 'PrivateParticipant', 'OwnerAuthentication', 'ApprovedPrivateAlignment',
                       'AlignmentQueryLease', 'ComputationSessions']
            approvals.compile_java(directory, [
                *(root / f'android/src/com/inceptless/traceweave/edge/{name}.java' for name in sources), harness])
            result = approvals.java(directory, 'com.inceptless.traceweave.edge.ApprovedTest',
                                    sys.executable, script, directory, *approvals.owners(directory))
            self.assertEqual(result.returncode, 0, result.stderr.decode())
