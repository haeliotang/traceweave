// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.CharBuffer;
import java.nio.charset.CharacterCodingException;
import java.nio.charset.CodingErrorAction;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;

import javax.crypto.AEADBadTagException;
import javax.crypto.Cipher;
import javax.crypto.SecretKeyFactory;
import javax.crypto.spec.GCMParameterSpec;
import javax.crypto.spec.PBEKeySpec;
import javax.crypto.spec.SecretKeySpec;

/**
 * Reads memory archives of versions 1 to 3. Read only, and only after the user confirmed it: their
 * key derivation is weaker than the current one. There is no writer.
 *
 * <pre>"TAOS" | version u8 | iterations u32 | salt 16 | nonce 12 | ciphertext and tag</pre>
 */
final class LegacyArchiveReader {
    private static final byte[] MAGIC = {'T', 'A', 'O', 'S'};
    private static final int ITERATIONS = 600000;
    private static final int SALT = 16;
    private static final int NONCE = 12;
    private static final int TAG = 16;
    private static final int HEADER = 4 + 1 + 4 + SALT + NONCE;

    private LegacyArchiveReader() {}

    static boolean matches(byte[] archive) {
        return archive.length >= MAGIC.length && Arrays.equals(MAGIC, Arrays.copyOf(archive, MAGIC.length));
    }

    /** The version of a complete legacy archive; throws for anything this reader does not know. */
    static int version(byte[] archive) throws IOException {
        if (!matches(archive)) throw new IOException("This is not a Traceweave memory archive");
        if (archive.length < HEADER + TAG) throw new IOException("The archive is incomplete");
        ByteBuffer header = ByteBuffer.wrap(archive, MAGIC.length, 5);
        int version = header.get() & 255;
        if (version != 1 && version != 2 && version != 3) throw new IOException("Unsupported archive version");
        if (header.getInt() != ITERATIONS) throw new IOException("Unsupported archive key derivation");
        return version;
    }

    static byte[] open(byte[] archive, char[] passphrase) throws Exception {
        version(archive);
        requireEncodable(passphrase);
        PBEKeySpec spec = new PBEKeySpec(passphrase, Arrays.copyOfRange(archive, 9, 9 + SALT), ITERATIONS, 256);
        byte[] key = null;
        try {
            key = SecretKeyFactory.getInstance("PBKDF2WithHmacSHA256").generateSecret(spec).getEncoded();
            Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
            cipher.init(Cipher.DECRYPT_MODE, new SecretKeySpec(key, "AES"),
                new GCMParameterSpec(TAG * 8, archive, 9 + SALT, NONCE));
            cipher.updateAAD(archive, 0, HEADER);
            return cipher.doFinal(archive, HEADER, archive.length - HEADER);
        } catch (AEADBadTagException error) {
            throw new SecurityException("The passphrase is incorrect or the archive is damaged");
        } finally {
            spec.clearPassword();
            if (key != null) Arrays.fill(key, (byte) 0);
        }
    }

    private static void requireEncodable(char[] passphrase) throws CharacterCodingException {
        ByteBuffer encoded = StandardCharsets.UTF_8.newEncoder().onMalformedInput(CodingErrorAction.REPORT)
            .onUnmappableCharacter(CodingErrorAction.REPORT).encode(CharBuffer.wrap(passphrase));
        Arrays.fill(encoded.array(), (byte) 0);
    }
}
