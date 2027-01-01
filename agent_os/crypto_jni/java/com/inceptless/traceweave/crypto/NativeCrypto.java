// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave.crypto;

/**
 * The project's crypto layer for the Android apps. Java never names an algorithm, except in the
 * Keystore half of a device key. Every method throws {@link SecurityException} on failure.
 *
 * <p>The caller loads the library: {@code traceweave_sync} in the agent app, which contains these
 * entry points, or {@code traceweave_crypto_jni} elsewhere. If neither loads, the operation must
 * fail; there is no Java fallback.
 */
public final class NativeCrypto {
    public static final int PROOF_APPROVAL = 1;
    public static final int COMPUTE_APPROVAL = 2;

    /** The P-256 half of a device key. */
    public interface EcdsaSigner {
        /** SHA256withECDSA over {@code message}, DER encoded. */
        byte[] sign(byte[] message) throws Exception;
    }

    private NativeCrypto() {}

    /** The encoded hybrid public key. {@code p256} is the uncompressed point (65 bytes). */
    public static native byte[] devicePublicKey(byte[] seed, byte[] p256, EcdsaSigner signer);

    /** The 48-byte id of an encoded device key; refuses any other kind of key. */
    public static native byte[] deviceKeyId(byte[] publicKey);

    /** False if two owner keys share a component. Refuses a key that is not an approval key. */
    public static native boolean distinctOwners(byte[] first, byte[] second);

    /** False if the signature is wrong. Both halves of a hybrid signature must be valid. */
    public static native boolean verifyApproval(int purpose, byte[] publicKey, byte[] message, byte[] signature);

    public static native byte[] sealArchive(byte[] passphraseUtf8, byte[] context, byte[] content);

    public static native byte[] openArchive(byte[] passphraseUtf8, byte[] context, byte[] envelope);
}
