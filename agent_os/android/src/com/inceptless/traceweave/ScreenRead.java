// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import android.database.sqlite.SQLiteDatabaseLockedException;

/** Database access of a screen while a sync or a job on another connection may hold the database. */
final class ScreenRead {
    interface Read<T> {
        T run();
    }

    private ScreenRead() {}

    /** Null if the database is busy now; the screen says so or tries later. Other errors are passed on. */
    static <T> T orNull(Read<T> read) {
        try {
            return read.run();
        } catch (SQLiteDatabaseLockedException busy) {
            return null;
        }
    }
}
