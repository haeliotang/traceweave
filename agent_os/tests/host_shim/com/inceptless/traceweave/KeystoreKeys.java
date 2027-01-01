// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import java.security.KeyPair;
import java.security.KeyPairGenerator;
import java.security.KeyStoreException;
import java.security.Signature;
import java.security.interfaces.ECPublicKey;
import java.security.spec.ECGenParameterSpec;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;

/**
 * Host replacement of the class that talks to the Android Keystore: the same methods over software
 * keys. {@link #broken} makes every call fail, like a key store that does not answer. A name in
 * {@link #HIDDEN} is reported as missing although the key is there, like containsAlias on some errors.
 */
final class KeystoreKeys {
    static final Map<String, Object> ENTRIES = new ConcurrentHashMap<>();
    static final java.util.Set<String> HIDDEN = ConcurrentHashMap.newKeySet();
    static volatile boolean broken;
    /** If set, runs before a secret key is handed out, with its name. */
    static volatile java.util.function.Consumer<String> asked;

    private KeystoreKeys() {}

    private static void check() throws KeyStoreException {
        if (broken) throw new KeyStoreException("the key store does not answer");
    }

    static boolean exists(String alias) throws Exception {
        check();
        return !HIDDEN.contains(alias) && ENTRIES.containsKey(alias);
    }

    static SecretKey secret(String alias) throws Exception {
        check();
        if (asked != null) asked.accept(alias);
        return HIDDEN.contains(alias) ? null : (SecretKey) ENTRIES.get(alias);
    }

    private static SecretKey generate(String alias, String algorithm, int bits) throws Exception {
        requireAbsent(alias);
        KeyGenerator generator = KeyGenerator.getInstance(algorithm);
        generator.init(bits);
        SecretKey key = generator.generateKey();
        ENTRIES.put(alias, key);
        return key;
    }

    static SecretKey createAes(String alias) throws Exception { return generate(alias, "AES", 256); }

    static SecretKey createMac(String alias) throws Exception { return generate(alias, "HmacSHA256", 256); }

    static byte[] createSigner(String alias) throws Exception {
        requireAbsent(alias);
        KeyPairGenerator generator = KeyPairGenerator.getInstance("EC");
        generator.initialize(new ECGenParameterSpec("secp256r1"));
        ENTRIES.put(alias, generator.generateKeyPair());
        return signerPoint(alias);
    }

    static byte[] signerPoint(String alias) throws Exception {
        check();
        KeyPair pair = (KeyPair) ENTRIES.get(alias);
        return pair == null ? null : DeviceKeyRecord.point((ECPublicKey) pair.getPublic());
    }

    static byte[] sign(String alias, byte[] message) throws Exception {
        check();
        KeyPair pair = (KeyPair) ENTRIES.get(alias);
        if (pair == null) throw new KeyStoreException("The device key is missing");
        Signature signature = Signature.getInstance("SHA256withECDSA");
        signature.initSign(pair.getPrivate());
        signature.update(message);
        return signature.sign();
    }

    static void delete(String alias) throws Exception {
        check();
        ENTRIES.remove(alias);
    }

    static String protection(String alias) { return ENTRIES.containsKey(alias) ? "software" : "missing"; }

    private static void requireAbsent(String alias) throws Exception {
        check();
        if (ENTRIES.containsKey(alias)) throw new KeyStoreException("The key store entry exists already");
    }
}
