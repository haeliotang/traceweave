// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import android.content.Context;

import com.inceptless.traceweave.crypto.NativeCrypto;

import java.io.File;
import java.io.IOException;
import java.security.SecureRandom;
import java.util.Arrays;

import javax.crypto.SecretKey;

/**
 * The identity of this device: a P-256 key inside the Keystore and an ML-DSA seed that a Keystore
 * AES key seals. Both are created together. If one of them is lost the identity is damaged; a new
 * one is made only when the user asks for it, because paired devices know the old one.
 */
final class DeviceIdentity implements SyncTransport.DeviceKey {
    static final String SIGNER_ALIAS = "com.inceptless.traceweave.device-identity.p256.v2";
    static final String SEED_ALIAS = "com.inceptless.traceweave.device-identity.seed.v2";
    private static final String RECORD = "device_identity.v2";
    private static final String[] OLD_ALIASES = {
        "com.inceptless.traceweave.device-identity.v1", "com.inceptless.traceweave.syncseed.v1"};
    private static final String[] OLD_PREFERENCES = {"sync_seed_wrapped", "sync_seed"};
    private static final int SEED_KEY = 1;
    private static final int SEED_BYTES = 32;

    /** One half of the identity is gone or does not fit the other one. */
    static final class DamagedException extends IOException {
        DamagedException() {
            super("The identity of this device is damaged. Replace it and pair the devices again.");
        }
    }

    /** There is no identity yet. */
    static final class MissingException extends IOException {
        MissingException() {
            super("This device has no identity yet. Pair a device first.");
        }
    }

    private final DeviceKeyRecord record;

    private DeviceIdentity(DeviceKeyRecord record) {
        this.record = record;
    }

    /** The existing identity. Never creates one. */
    static synchronized DeviceIdentity open(Context context, int pairings) throws Exception {
        DeviceKeyRecord record = read(context);
        switch (DeviceKeyRecord.decide(record, KeystoreKeys.signerPoint(SIGNER_ALIAS),
                KeystoreKeys.exists(SEED_ALIAS), pairings)) {
            case OPEN: return new DeviceIdentity(record);
            case CREATE: throw new MissingException();
            default: throw new DamagedException();
        }
    }

    /** The existing identity, or a new one if this device never had one. */
    static synchronized DeviceIdentity openOrCreate(Context context, int pairings) throws Exception {
        try {
            return open(context, pairings);
        } catch (MissingException missing) {
            return create(context);
        }
    }

    /** The user gave up the old identity. The caller must have removed all pairings. */
    static synchronized DeviceIdentity replace(Context context) throws Exception {
        file(context).delete();
        return create(context);
    }

    static synchronized void delete(Context context) throws Exception {
        file(context).delete();
        KeystoreKeys.delete(SIGNER_ALIAS);
        KeystoreKeys.delete(SEED_ALIAS);
    }

    private static DeviceIdentity create(Context context) throws Exception {
        NativeLibrary.require();
        // Halves of an attempt that never got its record.
        KeystoreKeys.delete(SIGNER_ALIAS);
        KeystoreKeys.delete(SEED_ALIAS);
        byte[] seed = new byte[SEED_BYTES];
        DeviceIdentity identity;
        try {
            byte[] point = KeystoreKeys.createSigner(SIGNER_ALIAS);
            SecretKey sealKey = KeystoreKeys.createAes(SEED_ALIAS);
            new SecureRandom().nextBytes(seed);
            byte[] sealed = SealedBlob.seal(number -> sealKey, SEED_KEY, seed, place());
            byte[] publicKey = NativeCrypto.devicePublicKey(seed, point, message -> KeystoreKeys.sign(SIGNER_ALIAS, message));
            DeviceKeyRecord record = new DeviceKeyRecord(point, NativeCrypto.deviceKeyId(publicKey), sealed);
            identity = new DeviceIdentity(record);
            // Read everything back before the identity counts as made.
            if (!Arrays.equals(publicKey, identity.publicKey())) throw new DamagedException();
            file(context).write(record.encode());
        } catch (Exception error) {
            file(context).delete();
            KeystoreKeys.delete(SIGNER_ALIAS);
            KeystoreKeys.delete(SEED_ALIAS);
            throw error;
        } finally {
            Arrays.fill(seed, (byte) 0);
        }
        removeOld(context);
        return identity;
    }

    /** Keys of the removed pairing protocol. Nothing uses them, so a failure here is harmless. */
    private static void removeOld(Context context) {
        try {
            for (String alias : OLD_ALIASES) KeystoreKeys.delete(alias);
        } catch (Exception ignored) {
            // Tried again when an identity is made the next time.
        }
        android.content.SharedPreferences.Editor editor = context.getSharedPreferences("agent_os_prefs", 0).edit();
        for (String name : OLD_PREFERENCES) editor.remove(name);
        editor.commit();
    }

    byte[] publicKey() throws Exception {
        byte[] seed = seed();
        try {
            return NativeCrypto.devicePublicKey(seed, record.point, this);
        } finally {
            Arrays.fill(seed, (byte) 0);
        }
    }

    String keyId() {
        return KeyedMac.hex(record.keyId);
    }

    @Override public byte[] p256() {
        return record.point.clone();
    }

    @Override public byte[] seed() throws Exception {
        byte[] seed = SealedBlob.open(number -> {
            if (number != SEED_KEY) throw new DamagedException();
            return KeystoreKeys.secret(SEED_ALIAS);
        }, record.sealedSeed, place());
        if (seed.length != SEED_BYTES) throw new DamagedException();
        return seed;
    }

    @Override public byte[] sign(byte[] message) throws Exception {
        return KeystoreKeys.sign(SIGNER_ALIAS, message);
    }

    private static String[] place() {
        return new String[]{"device_identity", "ml_dsa_seed", SEED_ALIAS};
    }

    private static DurableFile file(Context context) {
        return new DurableFile(new File(context.getNoBackupFilesDir(), RECORD));
    }

    private static DeviceKeyRecord read(Context context) throws Exception {
        byte[] encoded = file(context).read();
        if (encoded == null) return null;
        try {
            return DeviceKeyRecord.decode(encoded);
        } catch (IOException damaged) {
            throw new DamagedException();
        }
    }
}
