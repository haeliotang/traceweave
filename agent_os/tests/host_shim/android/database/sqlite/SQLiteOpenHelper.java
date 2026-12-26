// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package android.database.sqlite;

import android.content.Context;
import android.database.Cursor;

/** The open sequence of the platform class: configure, create or upgrade in one transaction, open. */
public abstract class SQLiteOpenHelper {
    private final Context context;
    private final String name;
    private final int version;
    private SQLiteDatabase database;

    public SQLiteOpenHelper(Context context, String name, SQLiteDatabase.CursorFactory factory, int version) {
        this.context = context;
        this.name = name;
        this.version = version;
    }

    public void setWriteAheadLoggingEnabled(boolean enabled) {}
    public void onConfigure(SQLiteDatabase database) {}
    public abstract void onCreate(SQLiteDatabase database);
    public abstract void onUpgrade(SQLiteDatabase database, int oldVersion, int newVersion);
    public void onDowngrade(SQLiteDatabase database, int oldVersion, int newVersion) {}
    public void onOpen(SQLiteDatabase database) {}

    public SQLiteDatabase getReadableDatabase() { return getWritableDatabase(); }

    public synchronized SQLiteDatabase getWritableDatabase() {
        if (database != null) return database;
        SQLiteDatabase opened = new SQLiteDatabase(context.getDatabasePath(name));
        boolean ready = false;
        try {
            onConfigure(opened);
            int found;
            try (Cursor cursor = opened.rawQuery("PRAGMA user_version", null)) {
                cursor.moveToFirst();
                found = cursor.getInt(0);
            }
            if (found != version) {
                opened.beginTransaction();
                try {
                    if (found == 0) onCreate(opened);
                    else if (found > version) onDowngrade(opened, found, version);
                    else onUpgrade(opened, found, version);
                    opened.execSQL("PRAGMA user_version=" + version);
                    opened.setTransactionSuccessful();
                } finally {
                    if (opened.inTransaction()) opened.endTransaction();
                }
            }
            onOpen(opened);
            ready = true;
            database = opened;
            return opened;
        } finally {
            if (!ready) opened.close();
        }
    }

    public synchronized void close() {
        if (database != null) database.close();
        database = null;
    }
}
