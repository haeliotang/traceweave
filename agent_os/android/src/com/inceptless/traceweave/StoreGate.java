// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import android.content.Context;
import android.content.SharedPreferences;

import java.io.File;
import java.io.IOException;
import java.io.RandomAccessFile;

/**
 * An upgrade seals every row again and rewrites the file, which can take long. It runs here, on a
 * background thread, before a screen or a service opens the database. If only the clean-up fails,
 * the app goes on with the new database, and the next start of the process tries it again.
 */
final class StoreGate {
    /** Set before an upgrade and removed when its clean-up is done, so an interrupted one is seen. */
    private static final String RUNNING = "running";
    /** Where SQLite keeps user_version in the file header. */
    private static final int VERSION_OFFSET = 60;
    private static volatile String ready;

    private StoreGate() {}

    /** Cheap enough for the main thread; does not open the database. */
    static boolean needed(Context context) {
        File file = AgentStore.databaseFile(context);
        if (file.getPath().equals(ready) || !file.exists()) return false;
        if (preferences(context).getBoolean(RUNNING, false)) return true;
        int version = version(file);
        // 0: the creation was interrupted; it starts again and has nothing to convert.
        return version != 0 && version != AgentStore.currentSchemaVersion();
    }

    /** Waits for a running upgrade or runs it. Never call it on the main thread. */
    static synchronized void prepare(Context context) {
        if (needed(context)) {
            if (!preferences(context).edit().putBoolean(RUNNING, true).commit())
                throw new IllegalStateException("The upgrade could not be started");
            try (AgentStore store = new AgentStore(context)) {
                store.getWritableDatabase();
                if (store.finishUpgrade()) preferences(context).edit().remove(RUNNING).commit();
            }
        }
        ready = AgentStore.databaseFile(context).getPath();
    }

    private static SharedPreferences preferences(Context context) {
        return context.getSharedPreferences(StoreUpgrade.PREFERENCES, Context.MODE_PRIVATE);
    }

    /** -1 if the file cannot be read; then opening it on a background thread shows the reason. */
    private static int version(File file) {
        try (RandomAccessFile header = new RandomAccessFile(file, "r")) {
            if (header.length() < VERSION_OFFSET + 4) return 0;
            header.seek(VERSION_OFFSET);
            return header.readInt();
        } catch (IOException error) {
            return -1;
        }
    }
}
