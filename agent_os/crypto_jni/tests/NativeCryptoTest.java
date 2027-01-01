// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

import com.inceptless.traceweave.crypto.NativeCrypto;
import java.security.KeyPair;
import java.security.KeyPairGenerator;
import java.security.SecureRandom;
import java.security.Signature;
import java.security.spec.ECGenParameterSpec;
import java.util.Arrays;

/** Runs the real library in a desktop JVM. A software P-256 key stands in for the Keystore. */
public final class NativeCryptoTest {
    interface Body { Object run() throws Exception; }

    static void refused(String what, Body body) throws Exception {
        try {
            body.run();
        } catch (SecurityException expected) {
            return;
        }
        throw new AssertionError(what + " was accepted");
    }

    static void check(boolean condition, String what) {
        if (!condition) throw new AssertionError(what);
    }

    static byte[] hex(String text) {
        byte[] out = new byte[text.length() / 2];
        for (int i = 0; i < out.length; i++) out[i] = (byte) Integer.parseInt(text.substring(2 * i, 2 * i + 2), 16);
        return out;
    }

    public static void main(String[] args) throws Exception {
        System.load(args[0]);
        KeyPairGenerator generator = KeyPairGenerator.getInstance("EC");
        generator.initialize(new ECGenParameterSpec("secp256r1"));
        KeyPair pair = generator.generateKeyPair();
        byte[] spki = pair.getPublic().getEncoded();
        byte[] point = Arrays.copyOfRange(spki, spki.length - 65, spki.length);
        byte[] seed = new byte[32];
        new SecureRandom().nextBytes(seed);
        NativeCrypto.EcdsaSigner signer = message -> {
            Signature signature = Signature.getInstance("SHA256withECDSA");
            signature.initSign(pair.getPrivate());
            signature.update(message);
            return signature.sign();
        };

        byte[] key = NativeCrypto.devicePublicKey(seed, point, signer);
        check(Arrays.equals(key, NativeCrypto.devicePublicKey(seed, point, signer)), "public key is stable");
        check(NativeCrypto.deviceKeyId(key).length == 48, "key id length");
        refused("short seed", () -> NativeCrypto.devicePublicKey(new byte[31], point, signer));
        refused("P-256 key alone", () -> NativeCrypto.deviceKeyId(spki));
        refused("null", () -> NativeCrypto.deviceKeyId(null));
        byte[] truncated = Arrays.copyOf(key, key.length - 1);
        refused("truncated key", () -> NativeCrypto.deviceKeyId(truncated));

        // An approval made by the Rust layer (tests/jvm.rs): key, message, signature.
        byte[] owner = hex(args[1]), message = hex(args[2]), signature = hex(args[3]);
        check(NativeCrypto.verifyApproval(NativeCrypto.COMPUTE_APPROVAL, owner, message, signature), "approval");
        check(!NativeCrypto.verifyApproval(NativeCrypto.PROOF_APPROVAL, owner, message, signature), "other purpose");
        message[0] ^= 1;
        check(!NativeCrypto.verifyApproval(NativeCrypto.COMPUTE_APPROVAL, owner, message, signature), "changed message");
        message[0] ^= 1;
        for (int at : new int[] {5, 3000, signature.length - 1}) {
            signature[at] ^= 1;
            check(!NativeCrypto.verifyApproval(NativeCrypto.COMPUTE_APPROVAL, owner, message, signature), "byte " + at);
            signature[at] ^= 1;
        }
        refused("unknown purpose", () -> NativeCrypto.verifyApproval(3, owner, message, signature));
        refused("device key as owner", () -> NativeCrypto.verifyApproval(2, key, message, signature));

        // Swapping one half of an owner key does not make a second owner.
        check(!NativeCrypto.distinctOwners(owner, owner), "same owner twice");
        byte[] second = hex(args[4]);
        check(NativeCrypto.distinctOwners(owner, second), "two owners");
        byte[] half = second.clone();
        System.arraycopy(owner, owner.length - 65, half, half.length - 65, 65);
        check(!NativeCrypto.distinctOwners(owner, half), "shared classical half");
        half = owner.clone();
        System.arraycopy(second, second.length - 65, half, half.length - 65, 65);
        byte[] mixed = half;
        check(!NativeCrypto.distinctOwners(owner, mixed), "shared post-quantum half");
        refused("device key as an owner", () -> NativeCrypto.distinctOwners(owner, key));
        refused("missing owner", () -> NativeCrypto.distinctOwners(owner, null));

        byte[] pass = "correct horse battery".getBytes("UTF-8"), context = {1}, content = "memories".getBytes("UTF-8");
        byte[] sealed = NativeCrypto.sealArchive(pass, context, content);
        check(Arrays.equals(content, NativeCrypto.openArchive(pass, context, sealed)), "archive round trip");
        refused("other context", () -> NativeCrypto.openArchive(pass, new byte[] {2}, sealed));
        refused("wrong passphrase", () -> NativeCrypto.openArchive("correct horse batterx".getBytes(), context, sealed));
        refused("weak passphrase", () -> NativeCrypto.sealArchive("short".getBytes(), context, content));
        sealed[sealed.length - 1] ^= 1;
        refused("changed archive", () -> NativeCrypto.openArchive(pass, context, sealed));
        System.out.println("ok");
    }
}
