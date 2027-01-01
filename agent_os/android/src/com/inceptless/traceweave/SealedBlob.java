// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;

import javax.crypto.Cipher;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;

/**
 * Values sealed by a Keystore AES key.
 *
 * <pre>version u8 | key number u8 | nonce 12 | ciphertext and tag</pre>
 *
 * The version, the key number and the place of the value (table, column, row, or purpose and
 * alias) are authenticated, so a value cannot be moved or read under other rules.
 */
final class SealedBlob {
    static final int VERSION = 2;
    private static final int HEADER = 2;
    private static final int NONCE = 12;
    private static final int TAG = 16;
    private static final String LABEL = "traceweave/phone/sealed/v2";

    /** Finds the key for a number that a blob names; throws for a number that is not in use. */
    interface Keys {
        SecretKey key(int number) throws Exception;
    }

    /** The stored bytes are not a value of this format; a retry cannot help. */
    static final class DamagedException extends SecurityException {
        DamagedException(String message) {
            super(message);
        }
    }

    private SealedBlob() {}

    static byte[] seal(Keys keys, int number, byte[] plaintext, String... place) throws Exception {
        if (number < 1 || number > 255) throw new IllegalArgumentException("Invalid key number");
        Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
        // The key store chooses the nonce.
        cipher.init(Cipher.ENCRYPT_MODE, required(keys, number));
        byte[] nonce = cipher.getIV();
        if (nonce == null || nonce.length != NONCE) throw new SecurityException("Unexpected nonce size");
        cipher.updateAAD(context(number, place));
        byte[] body = cipher.doFinal(plaintext);
        return ByteBuffer.allocate(HEADER + NONCE + body.length)
            .put((byte) VERSION).put((byte) number).put(nonce).put(body).array();
    }

    static byte[] open(Keys keys, byte[] sealed, String... place) throws Exception {
        if (sealed == null || sealed.length < HEADER + NONCE + TAG) throw new DamagedException("Incomplete sealed value");
        if ((sealed[0] & 255) != VERSION) throw new DamagedException("Unknown sealed value version");
        int number = sealed[1] & 255;
        Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
        cipher.init(Cipher.DECRYPT_MODE, required(keys, number), new GCMParameterSpec(TAG * 8, sealed, HEADER, NONCE));
        cipher.updateAAD(context(number, place));
        return cipher.doFinal(sealed, HEADER + NONCE, sealed.length - HEADER - NONCE);
    }

    private static SecretKey required(Keys keys, int number) throws Exception {
        SecretKey key = keys.key(number);
        if (key == null) throw new SecurityException("The storage key is missing");
        return key;
    }

    private static byte[] context(int number, String... place) {
        if (place.length == 0) throw new IllegalArgumentException("A sealed value needs a place");
        byte[][] fields = new byte[place.length + 1][];
        fields[0] = LABEL.getBytes(StandardCharsets.UTF_8);
        int size = HEADER + 4 + fields[0].length;
        for (int index = 0; index < place.length; index++) {
            fields[index + 1] = place[index].getBytes(StandardCharsets.UTF_8);
            size += 4 + fields[index + 1].length;
        }
        ByteBuffer out = ByteBuffer.allocate(size).put((byte) VERSION).put((byte) number);
        for (byte[] field : fields) out.putInt(field.length).put(field);
        return out.array();
    }
}
