# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later

from pathlib import Path
import subprocess
import tempfile
import unittest

from scripts import owner_approval_fixture as approvals

EDGE = Path(__file__).resolve().parents[1] / 'android/src/com/inceptless/traceweave/edge'

HARNESS = '''package com.inceptless.traceweave.edge;
import java.io.File;
import java.nio.file.Files;
public final class ComputationApprovalTest {
    static void reject(File root,String pin,byte[][] owners,String reason) throws Exception {
        try { OwnerAuthentication.verifyComputation(root,pin,owners); }
        catch (SecurityException expected) {
            if (!expected.getMessage().contains(reason)) throw new AssertionError(reason + ", not: " + expected.getMessage());
            return;
        }
        throw new AssertionError("invalid computation approval accepted: " + reason);
    }
    static byte[] with(byte[] source,int offset,int value) { byte[] copy=source.clone();copy[offset]=(byte)value;return copy; }
    public static void main(String[] args) throws Exception {
        File root = new File(args[0]);
        String[] signer = {args[1],args[2],args[3]};
        byte[][] owners = OwnerAuthentication.readOwners(root,"owner");
        String pin = new String(new char[64]).replace('\\0','a');
        byte[] body = new byte[192];body[0]=1;body[64]=2;body[128]=3;
        File bindings = new File(root,"bindings.bin"), first = new File(root,"owner0.sig"), second = new File(root,"owner1.sig");
        Files.write(bindings.toPath(),body);
        OwnerSigner.approve(signer,root,"compute",pin,body);
        if (args[4].equals("no-library")) {
            // A correct approval without the verifier library is refused, not waved through.
            reject(root,pin,owners,"approval verifier unavailable");
            return;
        }
        byte[] approved = OwnerAuthentication.verifyComputation(root,pin,owners);
        if (!java.util.Arrays.equals(body,approved)) throw new AssertionError("approved bindings changed");

        // Owners: order, duplicates, missing, wrong kind, damaged.
        reject(root,pin,new byte[][]{owners[1],owners[0]},"signature rejected");
        reject(root,pin,new byte[][]{owners[0],owners[0]},"distinct trusted owner keys");
        byte[] shared = owners[1].clone();System.arraycopy(owners[0],owners[0].length-65,shared,shared.length-65,65);
        reject(root,pin,new byte[][]{owners[0],shared},"distinct trusted owner keys");
        reject(root,pin,new byte[][]{owners[0],null},"two trusted owners");reject(root,pin,null,"two trusted owners");
        reject(root,pin,new byte[][]{owners[0]},"two trusted owners");
        reject(root,pin,new byte[][]{owners[0],with(owners[1],2,3)},"may not be used");
        reject(root,pin,new byte[][]{owners[0],with(owners[1],1,0x77)},"unknown cryptographic suite");
        reject(root,pin,new byte[][]{owners[0],java.util.Arrays.copyOf(owners[1],owners[1].length-1)},"malformed");
        reject(root,pin,new byte[][]{owners[0],new byte[70000]},"too large");
        java.security.KeyPairGenerator old = java.security.KeyPairGenerator.getInstance("EC");old.initialize(256);
        java.security.KeyPair classical = old.generateKeyPair();
        // Its first two bytes (DER) are read as a suite number, which nobody has assigned.
        reject(root,pin,new byte[][]{classical.getPublic().getEncoded(),owners[1]},"unknown cryptographic suite 0x3059");
        reject(root,"b"+pin.substring(1),owners,"signature rejected");reject(root,"x",owners,"pin required");
        reject(root,null,owners,"pin required");

        // Statement.
        for (int offset:new int[]{0,32,64,96,128,160}) {
            Files.write(bindings.toPath(),with(body,offset,body[offset]^1));reject(root,pin,owners,"signature rejected");
        }
        for (int offset:new int[]{31,33,63,95,97,127,159,161,191}) {
            byte[] changed=with(body,offset,1);
            Files.write(bindings.toPath(),changed);
            OwnerSigner.approve(signer,root,"compute",pin,changed);
            reject(root,pin,owners,"noncanonical");
        }
        Files.write(bindings.toPath(),new byte[193]);reject(root,pin,owners,"exceeds limit");
        Files.write(bindings.toPath(),new byte[191]);reject(root,pin,owners,"exact computation bindings");
        Files.write(bindings.toPath(),body);

        // An approval of a proof is not an approval of a computation.
        OwnerSigner.approve(signer,root,"proof",pin,body);reject(root,pin,owners,"signature rejected");
        OwnerSigner.approve(signer,root,"compute",pin,body);
        byte[] good=Files.readAllBytes(first.toPath()), other=Files.readAllBytes(second.toPath());
        // Every part counts: suite number, post-quantum half, classical half, length.
        for (int offset:new int[]{0,1,2,3000,3311,good.length-1}) {
            Files.write(first.toPath(),with(good,offset,good[offset]^1));reject(root,pin,owners,"signature rejected");
        }
        Files.write(first.toPath(),java.util.Arrays.copyOf(good,good.length-1));reject(root,pin,owners,"signature rejected");
        Files.write(first.toPath(),java.util.Arrays.copyOf(good,OwnerAuthentication.MAX_SIGNATURE_BYTES+1));reject(root,pin,owners,"exceeds limit");
        Files.write(first.toPath(),new byte[0]);reject(root,pin,owners,"signature rejected");
        // The retired format: one classical signature over a domain string.
        java.security.Signature legacy=java.security.Signature.getInstance("SHA256withECDSA");legacy.initSign(classical.getPrivate());
        legacy.update("traceform.gw.compute-approval.v2\\0".getBytes("UTF-8"));legacy.update((byte)0);
        legacy.update(pin.getBytes("US-ASCII"));legacy.update(body);
        Files.write(first.toPath(),legacy.sign());reject(root,pin,owners,"signature rejected");
        // One owner cannot approve for both.
        Files.write(first.toPath(),good);
        Files.write(second.toPath(),OwnerSigner.sign(signer,0,1,"compute",pin,body));reject(root,pin,owners,"signature rejected");
        Files.write(second.toPath(),other);
        OwnerAuthentication.verifyComputation(root,pin,owners);
    }
}'''


class TestPrivateComputationApproval(unittest.TestCase):
    def test_distinct_owner_approvals_bind_circuit_session_and_models(self):
        with tempfile.TemporaryDirectory() as directory:
            harness = Path(directory, 'ComputationApprovalTest.java')
            harness.write_text(HARNESS)
            approvals.compile_java(directory, [EDGE / 'OwnerAuthentication.java', harness])
            arguments = [directory, *approvals.owners(directory)]
            main = 'com.inceptless.traceweave.edge.ComputationApprovalTest'
            result = approvals.java(directory, main, *arguments, 'all')
            self.assertEqual(result.returncode, 0, result.stderr.decode())
            result = subprocess.run(['java', '-Djava.library.path=' + directory, '-cp', directory, main, *arguments,
                                     'no-library'], capture_output=True, timeout=30)
            self.assertEqual(result.returncode, 0, result.stderr.decode())
