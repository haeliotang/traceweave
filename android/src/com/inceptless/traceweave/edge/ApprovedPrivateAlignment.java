// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave.edge;

import java.io.File;
import java.nio.file.Files;
import java.security.MessageDigest;

/** Internal; apps enter through ProofVerifier.computeAndVerify, which holds the lease. */
final class ApprovedPrivateAlignment {
    // This circuit reveals the score before anyone compares it with the approval. The session is
    // therefore spent before the participant starts, whatever happens afterwards: a second attempt
    // would let the peer try another model against ours.
    static String run(String[] command, File circuit, File privateCache, String trustedCircuitDigest,
                      File publicPackage, String trustedKeyHash, byte[][] trustedOwners,
                      String privateBits, File privateFiles, AlignmentQueryLease lease) throws Exception {
        File snapshot = Files.createTempDirectory(privateCache.toPath(), "approved-alignment-").toFile();
        try {
            for (String name : new String[]{"verifying_key.bin", "proof.bin", "public_inputs.bin", "owner0.sig", "owner1.sig"}) {
                int maximum = name.equals("verifying_key.bin") ? 4096 : name.equals("proof.bin") ? 192 : name.equals("public_inputs.bin") ? 224 : OwnerAuthentication.MAX_SIGNATURE_BYTES;
                Files.write(new File(snapshot, name).toPath(), OwnerAuthentication.readBounded(new File(publicPackage, name), maximum));
            }
            byte[] key = OwnerAuthentication.readBounded(new File(snapshot, "verifying_key.bin"), 4096);
            StringBuilder hash = new StringBuilder();
            for (byte value : MessageDigest.getInstance("SHA-256").digest(key)) hash.append(String.format("%02x", value & 255));
            if (!hash.toString().equals(trustedKeyHash)) throw new SecurityException("untrusted verifying key");
            OwnerAuthentication.verify(snapshot, trustedKeyHash, trustedOwners);
            byte[] inputs = OwnerAuthentication.readBounded(new File(snapshot, "public_inputs.bin"), 224);
            byte[] session = java.util.Arrays.copyOfRange(inputs, 32, 64);
            session[31] = inputs[64];
            // Sessions the proof verifier has consumed. It writes this ledger itself, after the computation.
            File usedSessions = new File(privateFiles, "zk_sessions.bin");
            if (usedSessions.exists()) {
                byte[] prior = OwnerAuthentication.readBounded(usedSessions, 131072);
                if (prior.length % 32 != 0) throw new SecurityException("invalid session ledger");
                byte[] tag = MessageDigest.getInstance("SHA-256").digest(session);
                for (int offset = 0; offset < prior.length; offset += 32)
                    if (MessageDigest.isEqual(tag, java.util.Arrays.copyOfRange(prior, offset, offset + 32)))
                        throw new SecurityException("replayed session");
                if (prior.length == 131072) throw new SecurityException("session ledger capacity reached");
            }
            ComputationSessions.checkAvailable(privateFiles, session, lease);
            return PrivateParticipant.runPinnedStatement(command, circuit, privateCache, trustedCircuitDigest, privateBits,
                inputs, () -> {
                    ComputationSessions.reserve(privateFiles, session, lease);
                    return null;
                });
        } finally {
            File[] files = snapshot.listFiles();
            if (files != null) for (File file : files) Files.deleteIfExists(file.toPath());
            Files.deleteIfExists(snapshot.toPath());
        }
    }
}
