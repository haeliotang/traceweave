// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.nio.channels.FileChannel;
import java.nio.file.Files;
import java.nio.file.NoSuchFileException;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.nio.file.StandardOpenOption;

/** A small file that is replaced as a whole and is on disk when {@link #write} returns. */
final class DurableFile {
    private static final int MAX_BYTES = 64 * 1024;
    private final File file;

    DurableFile(File file) {
        this.file = file;
    }

    /** Null only if the file does not exist; every other problem is an error. */
    byte[] read() throws IOException {
        try {
            if (Files.size(file.toPath()) > MAX_BYTES) throw new IOException("The file is too large");
            return Files.readAllBytes(file.toPath());
        } catch (NoSuchFileException missing) {
            return null;
        }
    }

    void write(byte[] content) throws IOException {
        if (content.length > MAX_BYTES) throw new IOException("The file is too large");
        File next = new File(file.getPath() + ".new");
        try (FileOutputStream output = new FileOutputStream(next)) {
            output.write(content);
            output.getFD().sync();
        }
        Path target = file.toPath();
        Files.move(next.toPath(), target, StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING);
        syncDirectory(target);
    }

    void delete() throws IOException {
        if (Files.deleteIfExists(file.toPath())) syncDirectory(file.toPath());
    }

    /** Without this a power cut could bring the old file back after the database moved on. */
    private static void syncDirectory(Path target) throws IOException {
        try (FileChannel directory = FileChannel.open(target.toAbsolutePath().getParent(), StandardOpenOption.READ)) {
            directory.force(true);
        }
    }
}
