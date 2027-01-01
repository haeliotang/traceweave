// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave.edge;

import com.inceptless.traceweave.crypto.NativeCrypto;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;

/**
 * Checks owner approvals. Owners sign outside the app; it holds no signing key. The message
 * formats are in security/CRYPTO-ARCHITECTURE.md, section 8.
 */
public final class OwnerAuthentication {
    /** Upper bound of an approval signature. */
    static final int MAX_SIGNATURE_BYTES = 3383;
    /** Exact size of an encoded owner key. */
    static final int OWNER_KEY_BYTES = 2020;

    static byte[] readBounded(File file, int maximum) throws Exception {
        byte[] buffer = new byte[maximum + 1];
        int count = 0;
        try (FileInputStream input = new FileInputStream(file)) {
            while (count < buffer.length) {
                int read = input.read(buffer, count, buffer.length - count);
                if (read < 0) break;
                count += read;
            }
        }
        if (count > maximum) throw new SecurityException("public material exceeds limit");
        return java.util.Arrays.copyOf(buffer, count);
    }

    /** Reads {@code <prefix>0.pub} and {@code <prefix>1.pub}. The caller decides to trust them. */
    static byte[][] readOwners(File directory, String prefix) throws Exception {
        byte[][] owners = new byte[2][];
        for (int owner = 0; owner < 2; owner++)
            owners[owner] = readBounded(new File(directory, prefix + owner + ".pub"), OWNER_KEY_BYTES);
        return owners;
    }

    public static void verify(File publicPackage, String trustedKeyHash, byte[][] trustedOwners) throws Exception {
        byte[][] owners = requireOwners(trustedKeyHash, trustedOwners);
        byte[] inputs = readBounded(new File(publicPackage, "public_inputs.bin"), 224);
        byte[] proof = readBounded(new File(publicPackage, "proof.bin"), 192);
        if (inputs.length != 224 || proof.length != 192) throw new SecurityException("invalid public material");
        requireSignatures(NativeCrypto.PROOF_APPROVAL, publicPackage, trustedKeyHash, owners,
            "owner signature rejected", inputs, proof);
    }

    // A computation request authorizes bindings before the objective is known.
    // It does not authorize replay or certify the resulting public proof.
    static byte[] verifyComputation(File request, String trustedCircuitHash, byte[][] trustedOwners) throws Exception {
        byte[][] owners = requireOwners(trustedCircuitHash, trustedOwners);
        byte[] bindings = readBounded(new File(request, "bindings.bin"), 192);
        if (bindings.length != 192) throw new SecurityException("exact computation bindings required");
        for (int binding = 0; binding < 3; binding++)
            for (int offset = 31; offset < 64; offset++)
                if (offset != 32 && bindings[binding * 64 + offset] != 0)
                    throw new SecurityException("noncanonical computation bindings");
        requireSignatures(NativeCrypto.COMPUTE_APPROVAL, request, trustedCircuitHash, owners,
            "computation owner signature rejected", bindings);
        return bindings;
    }

    private interface Check { boolean run(); }

    /** Without the native verifier every approval is refused. There is no Java verifier. */
    private static boolean checked(Check check) {
        try {
            System.loadLibrary("traceweave_crypto_jni");
            return check.run();
        } catch (LinkageError error) {
            throw new SecurityException("approval verifier unavailable", error);
        }
    }

    private static byte[][] requireOwners(String pin, byte[][] trusted) {
        if (trusted == null || trusted.length != 2 || trusted[0] == null || trusted[1] == null
            || pin == null || !pin.matches("[0-9a-f]{64}"))
            throw new SecurityException("two trusted owners and a pin required");
        byte[][] owners = {trusted[0].clone(), trusted[1].clone()};
        if (!checked(() -> NativeCrypto.distinctOwners(owners[0], owners[1])))
            throw new SecurityException("distinct trusted owner keys required");
        return owners;
    }

    private static void requireSignatures(int purpose, File directory, String pin, byte[][] owners,
                                          String rejection, byte[]... body) throws Exception {
        for (int owner = 0; owner < 2; owner++) {
            ByteArrayOutputStream message = new ByteArrayOutputStream();
            message.write(owner);
            message.write(pin.getBytes("US-ASCII"));
            for (byte[] part : body) message.write(part);
            byte[] key = owners[owner];
            byte[] signature = readBounded(new File(directory, "owner" + owner + ".sig"), MAX_SIGNATURE_BYTES);
            if (!checked(() -> NativeCrypto.verifyApproval(purpose, key, message.toByteArray(), signature)))
                throw new SecurityException(rejection);
        }
    }
}
