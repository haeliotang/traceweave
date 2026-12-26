// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import java.io.IOException;
import java.math.BigInteger;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.security.interfaces.ECPublicKey;
import java.util.Arrays;

/**
 * The file that ties the two halves of the device identity together, and the decision what to do
 * with what is found.
 *
 * <pre>"TWDK" | version u8 | P-256 point 65 | key id 48 | length u16 | sealed ML-DSA seed</pre>
 *
 * It is written last, so its presence means that the identity was completed once.
 */
final class DeviceKeyRecord {
    static final int POINT = 65;
    static final int KEY_ID = 48;
    private static final byte[] MAGIC = "TWDK".getBytes(StandardCharsets.US_ASCII);
    private static final int VERSION = 2;
    private static final int MAX_SEALED = 512;

    enum Action { OPEN, CREATE, DAMAGED }

    final byte[] point;
    final byte[] keyId;
    final byte[] sealedSeed;

    DeviceKeyRecord(byte[] point, byte[] keyId, byte[] sealedSeed) {
        if (point == null || point.length != POINT || point[0] != 4 || keyId == null || keyId.length != KEY_ID
                || sealedSeed == null || sealedSeed.length == 0 || sealedSeed.length > MAX_SEALED)
            throw new IllegalArgumentException("Invalid device key record");
        this.point = point.clone();
        this.keyId = keyId.clone();
        this.sealedSeed = sealedSeed.clone();
    }

    byte[] encode() {
        return ByteBuffer.allocate(MAGIC.length + 1 + POINT + KEY_ID + 2 + sealedSeed.length)
            .put(MAGIC).put((byte) VERSION).put(point).put(keyId)
            .putShort((short) sealedSeed.length).put(sealedSeed).array();
    }

    static DeviceKeyRecord decode(byte[] encoded) throws IOException {
        int fixed = MAGIC.length + 1 + POINT + KEY_ID + 2;
        if (encoded.length < fixed) throw new IOException("The device key record is damaged");
        ByteBuffer input = ByteBuffer.wrap(encoded);
        byte[] magic = new byte[MAGIC.length];
        input.get(magic);
        if (!Arrays.equals(magic, MAGIC) || (input.get() & 255) != VERSION)
            throw new IOException("The device key record is damaged");
        byte[] point = new byte[POINT];
        byte[] keyId = new byte[KEY_ID];
        input.get(point).get(keyId);
        int length = input.getShort() & 0xffff;
        if (length != input.remaining()) throw new IOException("The device key record is damaged");
        byte[] sealed = new byte[length];
        input.get(sealed);
        try {
            return new DeviceKeyRecord(point, keyId, sealed);
        } catch (IllegalArgumentException error) {
            throw new IOException("The device key record is damaged");
        }
    }

    /**
     * @param storedPoint the point of the signing key in the key store, or null if there is none
     * @param sealKey     whether the key that seals the seed exists
     * @param pairings    how many devices trust the identity
     */
    static Action decide(DeviceKeyRecord record, byte[] storedPoint, boolean sealKey, int pairings) {
        if (record != null)
            return sealKey && storedPoint != null && Arrays.equals(record.point, storedPoint) ? Action.OPEN : Action.DAMAGED;
        // Without a record nothing was ever shown to a peer, unless pairings say otherwise.
        return pairings == 0 ? Action.CREATE : Action.DAMAGED;
    }

    static byte[] point(ECPublicKey key) {
        byte[] point = new byte[POINT];
        point[0] = 4;
        coordinate(key.getW().getAffineX(), point, 1);
        coordinate(key.getW().getAffineY(), point, 33);
        return point;
    }

    private static void coordinate(BigInteger value, byte[] target, int offset) {
        byte[] bytes = value.toByteArray();
        int from = bytes.length > 32 ? bytes.length - 32 : 0;
        for (int index = 0; index < from; index++)
            if (bytes[index] != 0) throw new IllegalArgumentException("Not a P-256 key");
        System.arraycopy(bytes, from, target, offset + 32 - (bytes.length - from), bytes.length - from);
    }
}
