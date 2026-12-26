// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import com.inceptless.traceweave.crypto.NativeCrypto;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.ByteBuffer;
import java.nio.CharBuffer;
import java.nio.charset.CodingErrorAction;
import java.nio.charset.StandardCharsets;
import java.text.Normalizer;
import java.util.Arrays;

/** The encrypted container of a memory archive. The content is {@link MemoryArchive}'s business. */
final class ArchiveContainer {
    static final int MAX_BYTES = 32 * 1024 * 1024;
    static final int CURRENT = 4;
    private static final int MIN_PASSPHRASE = 12;
    private static final int MAX_PASSPHRASE = 256;
    private static final byte[] CONTEXT = "TAOS4".getBytes(StandardCharsets.US_ASCII);

    /** An old archive was given without the user's consent to read it. */
    static final class LegacyException extends IOException {
        final int version;

        LegacyException(int version) {
            super("This archive uses the old format " + version + " and needs a separate confirmation");
            this.version = version;
        }
    }

    private ArchiveContainer() {}

    static byte[] seal(byte[] content, char[] passphrase) throws Exception {
        requirePassphrase(passphrase);
        if (Character.codePointCount(passphrase, 0, passphrase.length) < MIN_PASSPHRASE)
            throw new IllegalArgumentException("Use a passphrase with at least 12 characters");
        // The envelope adds a small header; the limit applies to the file.
        if (content.length > MAX_BYTES - 1024) throw new IllegalArgumentException("The archive is larger than the 32 MiB limit");
        byte[] secret = encode(passphrase);
        try {
            NativeLibrary.require();
            return NativeCrypto.sealArchive(secret, CONTEXT, content);
        } finally {
            Arrays.fill(secret, (byte) 0);
        }
    }

    /** 4 for a current archive, 1 to 3 for an old one; throws for everything else. */
    static int version(byte[] archive) throws IOException {
        if (LegacyArchiveReader.matches(archive)) return LegacyArchiveReader.version(archive);
        return CURRENT;
    }

    /** @param legacyConfirmed the user agreed to read this archive in its old format */
    static byte[] open(byte[] archive, char[] passphrase, boolean legacyConfirmed) throws Exception {
        requirePassphrase(passphrase);
        int version = version(archive);
        if (version != CURRENT) {
            if (!legacyConfirmed) throw new LegacyException(version);
            return LegacyArchiveReader.open(archive, passphrase);
        }
        byte[] secret = encode(passphrase);
        try {
            NativeLibrary.require();
            return NativeCrypto.openArchive(secret, CONTEXT, archive);
        } finally {
            Arrays.fill(secret, (byte) 0);
        }
    }

    static byte[] read(InputStream input) throws IOException {
        ByteArrayOutputStream output = new ByteArrayOutputStream();
        byte[] buffer = new byte[8192];
        int count;
        while ((count = input.read(buffer)) != -1) {
            if (output.size() + count > MAX_BYTES) throw new IOException("The archive is larger than the 32 MiB limit");
            output.write(buffer, 0, count);
        }
        return output.toByteArray();
    }

    private static void requirePassphrase(char[] passphrase) {
        if (passphrase == null || passphrase.length == 0) throw new IllegalArgumentException("Enter the archive passphrase");
        if (Character.codePointCount(passphrase, 0, passphrase.length) > MAX_PASSPHRASE)
            throw new IllegalArgumentException("The passphrase is limited to 256 characters");
    }

    /** NFC, so that the same typed text gives the same key on every keyboard; then UTF-8. */
    private static byte[] encode(char[] passphrase) throws Exception {
        CharSequence normal = Normalizer.normalize(CharBuffer.wrap(passphrase), Normalizer.Form.NFC);
        ByteBuffer encoded = StandardCharsets.UTF_8.newEncoder().onMalformedInput(CodingErrorAction.REPORT)
            .onUnmappableCharacter(CodingErrorAction.REPORT).encode(CharBuffer.wrap(normal));
        byte[] result = new byte[encoded.remaining()];
        encoded.get(result);
        Arrays.fill(encoded.array(), (byte) 0);
        return result;
    }
}
