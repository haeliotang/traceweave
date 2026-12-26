// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import java.security.GeneralSecurityException;
import java.util.Arrays;

/**
 * Seals existing values again under the current rules. The caller runs it inside one database
 * transaction: any exception must undo everything, so the old rows stay until the new ones were
 * read back and compared.
 */
final class RowMigration {
    /** One column of one table. A row is named by its position in {@link #count()}. */
    interface Rows {
        int count() throws Exception;
        /** The plaintext under the old rules; null if the value is damaged or its key is gone. */
        byte[] readOld(int row) throws Exception;
        void writeNew(int row, byte[] plaintext) throws Exception;
        /** Reads the stored new value back from the database and opens it. */
        byte[] readNew(int row) throws Exception;
    }

    private RowMigration() {}

    /** Returns how many rows could not be read; those are left as they are. */
    static int run(Rows rows) throws Exception {
        int unreadable = 0;
        int count = rows.count();
        for (int row = 0; row < count; row++) {
            byte[] plaintext = rows.readOld(row);
            if (plaintext == null) {
                unreadable++;
                continue;
            }
            byte[] check = null;
            try {
                rows.writeNew(row, plaintext);
                check = rows.readNew(row);
                if (!Arrays.equals(plaintext, check))
                    throw new GeneralSecurityException("A row did not survive the storage upgrade");
            } finally {
                Arrays.fill(plaintext, (byte) 0);
                if (check != null) Arrays.fill(check, (byte) 0);
            }
        }
        if (rows.count() != count) throw new GeneralSecurityException("Rows changed during the storage upgrade");
        return unreadable;
    }

    /** True if a stored value can never be opened, as opposed to a key store that failed now. */
    static boolean isDamaged(Throwable error) {
        for (Throwable cause = error; cause != null; cause = cause.getCause())
            if (cause instanceof javax.crypto.AEADBadTagException || cause instanceof SealedBlob.DamagedException) return true;
        return false;
    }
}
