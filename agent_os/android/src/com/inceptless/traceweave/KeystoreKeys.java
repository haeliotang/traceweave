// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyInfo;
import android.security.keystore.KeyProperties;

import java.security.Key;
import java.security.KeyFactory;
import java.security.KeyPairGenerator;
import java.security.KeyStore;
import java.security.KeyStoreException;
import java.security.PrivateKey;
import java.security.Signature;
import java.security.cert.Certificate;
import java.security.interfaces.ECPublicKey;
import java.security.spec.ECGenParameterSpec;

import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.SecretKeyFactory;

/**
 * The only place that talks to the Android Keystore. Looking a key up and creating one are
 * separate calls, so that a lost key is seen as a loss and not replaced by an empty new one.
 *
 * <p>The keys need no user presence and no unlocked screen: tasks and sync run in the background.
 */
final class KeystoreKeys {
    private static final String PROVIDER = "AndroidKeyStore";
    private static final int AES_BITS = 256;
    private static final int MAC_BITS = 256;

    private KeystoreKeys() {}

    private static KeyStore store() throws Exception {
        KeyStore store = KeyStore.getInstance(PROVIDER);
        store.load(null);
        return store;
    }

    static boolean exists(String alias) throws Exception {
        return KeyPresence.contains(store(), alias);
    }

    /** An existing AES or MAC key. Null only if there is none; a key store error is thrown. */
    static SecretKey secret(String alias) throws Exception {
        KeyStore store = store();
        if (!KeyPresence.contains(store, alias)) return null;
        Key key = store.getKey(alias, null);
        if (!(key instanceof SecretKey)) throw new KeyStoreException("The key store entry cannot be used");
        return (SecretKey) key;
    }

    static synchronized SecretKey createAes(String alias) throws Exception {
        requireAbsent(alias);
        KeyGenerator generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, PROVIDER);
        generator.init(new KeyGenParameterSpec.Builder(alias,
                KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
            .setKeySize(AES_BITS)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setRandomizedEncryptionRequired(true)
            .build());
        return generator.generateKey();
    }

    static synchronized SecretKey createMac(String alias) throws Exception {
        requireAbsent(alias);
        KeyGenerator generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_HMAC_SHA256, PROVIDER);
        generator.init(new KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_SIGN | KeyProperties.PURPOSE_VERIFY)
            .setKeySize(MAC_BITS)
            .setDigests(KeyProperties.DIGEST_SHA256)
            .build());
        return generator.generateKey();
    }

    /** Creates a P-256 signing key and returns its public point, 65 bytes, uncompressed. */
    static synchronized byte[] createSigner(String alias) throws Exception {
        requireAbsent(alias);
        KeyPairGenerator generator = KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_EC, PROVIDER);
        generator.initialize(new KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_SIGN)
            .setAlgorithmParameterSpec(new ECGenParameterSpec("secp256r1"))
            .setDigests(KeyProperties.DIGEST_SHA256)
            .build());
        generator.generateKeyPair();
        return signerPoint(alias);
    }

    /** Null only if the key does not exist. */
    static byte[] signerPoint(String alias) throws Exception {
        KeyStore store = store();
        if (!KeyPresence.contains(store, alias)) return null;
        Certificate certificate = store.getCertificate(alias);
        if (certificate == null || !(certificate.getPublicKey() instanceof ECPublicKey))
            throw new KeyStoreException("The key store entry cannot be used");
        return DeviceKeyRecord.point((ECPublicKey) certificate.getPublicKey());
    }

    static byte[] sign(String alias, byte[] message) throws Exception {
        Key key = store().getKey(alias, null);
        if (!(key instanceof PrivateKey)) throw new KeyStoreException("The device key is missing");
        Signature signature = Signature.getInstance("SHA256withECDSA");
        signature.initSign((PrivateKey) key);
        signature.update(message);
        return signature.sign();
    }

    static synchronized void delete(String alias) throws Exception {
        KeyStore store = store();
        if (KeyPresence.contains(store, alias)) store.deleteEntry(alias);
    }

    /** Where the key lives, for the diagnostics page. Not a security decision. */
    static String protection(String alias) {
        try {
            Key key = store().getKey(alias, null);
            if (key == null) return "missing";
            KeyInfo info = key instanceof PrivateKey
                ? KeyFactory.getInstance(key.getAlgorithm(), PROVIDER).getKeySpec(key, KeyInfo.class)
                : (KeyInfo) SecretKeyFactory.getInstance(key.getAlgorithm(), PROVIDER)
                    .getKeySpec((SecretKey) key, KeyInfo.class);
            return info.isInsideSecureHardware() ? "secure_hardware" : "software";
        } catch (Exception error) {
            return "unknown";
        }
    }

    private static void requireAbsent(String alias) throws Exception {
        if (KeyPresence.contains(store(), alias)) throw new KeyStoreException("The key store entry exists already");
    }
}
