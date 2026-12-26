// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.util.Locale;

import javax.crypto.Mac;
import javax.crypto.SecretKey;

/**
 * MACs under a Keystore key. The label separates the uses of a key and every field is
 * length-prefixed, so no field can take over a part of another one.
 */
final class KeyedMac {
    private static final String CONTENT = "traceweave/phone/content/v1";
    private static final String AUDIT_CONTENT = "traceweave/phone/audit-content/v1";

    private KeyedMac() {}

    static String compute(SecretKey key, String label, String... fields) {
        if (key == null) throw new SecurityException("The device key is unavailable");
        try {
            Mac mac = Mac.getInstance("HmacSHA256");
            mac.init(key);
            field(mac, label);
            for (String field : fields) field(mac, field);
            return hex(mac.doFinal());
        } catch (Exception error) {
            throw new SecurityException("The device key could not compute a MAC", error);
        }
    }

    static boolean matches(String expected, String actual) {
        if (expected == null || actual == null) return false;
        return MessageDigest.isEqual(expected.getBytes(StandardCharsets.UTF_8), actual.getBytes(StandardCharsets.UTF_8));
    }

    /**
     * What the database stores instead of a plain content hash. It is computed from the hash, so
     * that rows of older databases can be converted without their content.
     */
    static String content(SecretKey key, String sha256Hex) {
        return compute(key, CONTENT, sha256(sha256Hex));
    }

    /**
     * What an audit event names instead of the hash of a request or document: a plain hash would let
     * anybody who reads the trail test guesses of the text. {@code use} is a fixed word per event.
     */
    static String audit(SecretKey key, String use, String sha256Hex) {
        return compute(key, AUDIT_CONTENT, use, sha256(sha256Hex));
    }

    private static String sha256(String hex) {
        if (hex == null || !hex.matches("[0-9a-f]{64}")) throw new IllegalArgumentException("A SHA-256 value is required");
        return hex;
    }

    private static void field(Mac mac, String value) {
        byte[] bytes = value.getBytes(StandardCharsets.UTF_8);
        mac.update(ByteBuffer.allocate(4).putInt(bytes.length).array());
        mac.update(bytes);
    }

    static String hex(byte[] bytes) {
        StringBuilder result = new StringBuilder(bytes.length * 2);
        for (byte value : bytes) result.append(String.format(Locale.ROOT, "%02x", value & 255));
        return result.toString();
    }
}
