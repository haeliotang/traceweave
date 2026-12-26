// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

/** Loads the native library with the crypto layer and the sync channel. There is no replacement in Java. */
final class NativeLibrary {
    private static Boolean loaded;

    private NativeLibrary() {}

    static synchronized boolean available() {
        if (loaded == null) {
            try {
                System.loadLibrary("traceweave_sync");
                loaded = true;
            } catch (LinkageError | SecurityException error) {
                loaded = false;
            }
        }
        return loaded;
    }

    static void require() {
        if (!available()) throw new SecurityException("The crypto library is not part of this build");
    }
}
