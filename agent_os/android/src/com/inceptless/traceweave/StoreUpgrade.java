// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import android.content.ContentValues;
import android.content.Context;
import android.content.SharedPreferences;
import android.database.Cursor;
import android.database.sqlite.SQLiteDatabase;

import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.UUID;

import javax.crypto.Cipher;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;

/**
 * Moves the contents of databases before version 21 to the current storage rules. Runs inside the
 * upgrade transaction: any error leaves the old database as it was.
 */
final class StoreUpgrade {
    private static final int LEGACY_NONCE = 12;
    private static final int LEGACY_TAG = 16;
    private static final String LEGACY_ANCHOR_STATE = "audit_anchor_state";
    /** The oldest version that anchored its audit trail. */
    private static final int FIRST_ANCHORED = 13;
    static final String PREFERENCES = "store_upgrade";
    private static final String LOSS_ACCEPTED = "storage_key_loss_accepted";

    private final Context context;
    private final SQLiteDatabase database;
    private final StoreKeys keys;
    private final SecretKey legacyKey;
    private final int oldVersion;
    private int unreadable;

    StoreUpgrade(Context context, SQLiteDatabase database, StoreKeys keys, int oldVersion) throws Exception {
        this.oldVersion = oldVersion;
        this.context = context;
        this.database = database;
        this.keys = keys;
        this.legacyKey = KeystoreKeys.secret(StoreKeys.LEGACY_STORAGE);
    }

    /**
     * Sealed rows without their key stop the upgrade, because the next start may find the key. Returns
     * how many rows the user agreed to leave unreadable; 0 in the normal case.
     */
    long requireStorageKey() {
        if (legacyKey != null) return 0;
        long rows = 0;
        for (String table : new String[]{"tasks", "memories", "memory_candidates"})
            if (exists(database, table)) rows += countRows(database, table);
        if (rows > 0 && !context.getSharedPreferences(PREFERENCES, 0).getBoolean(LOSS_ACCEPTED, false))
            throw new StorageKeyMissingException(rows);
        return rows;
    }

    /** Only after the user confirmed it. The rows stay in the database, but nothing can open them. */
    static void acceptLostStorageKey(Context context) {
        if (!context.getSharedPreferences(PREFERENCES, 0).edit().putBoolean(LOSS_ACCEPTED, true).commit())
            throw new IllegalStateException("The choice could not be saved");
    }

    /** Values that the old key cannot open. They stay in the database unchanged. */
    int unreadable() {
        return unreadable;
    }

    /** First step, so that every later step reads and writes only the current format. */
    void sealPayloads() throws Exception {
        sealPayloads("tasks", "id");
        sealPayloads("memories", "id");
        sealPayloads("memory_candidates", "memory_id", "clock");
    }

    private void sealPayloads(final String table, String... keyColumns) throws Exception {
        if (!exists(database, table)) return;
        final List<String[]> rows = keysOf(table, keyColumns);
        final String where = String.join("=? AND ", keyColumns) + "=?";
        final String legacyPrefix = "tasks".equals(table) ? "" : "memory:";
        unreadable += RowMigration.run(new RowMigration.Rows() {
            @Override public int count() {
                return (int) countRows(database, table);
            }

            @Override public byte[] readOld(int row) throws Exception {
                return openLegacy(legacyPrefix + rows.get(row)[0], stored(row));
            }

            @Override public void writeNew(int row, byte[] plaintext) throws Exception {
                ContentValues values = new ContentValues();
                values.put("sealed_payload", SealedBlob.seal(keys, StoreKeys.CURRENT, plaintext,
                    AgentStore.place(table, rows.get(row))));
                if (database.update(table, values, where, rows.get(row)) != 1)
                    throw new IllegalStateException("A row was lost during the storage upgrade");
            }

            @Override public byte[] readNew(int row) throws Exception {
                return SealedBlob.open(keys, stored(row), AgentStore.place(table, rows.get(row)));
            }

            private byte[] stored(int row) {
                try (Cursor cursor = database.query(table, new String[]{"sealed_payload"}, where, rows.get(row),
                        null, null, null)) {
                    if (!cursor.moveToFirst()) throw new IllegalStateException("A row was lost during the storage upgrade");
                    return cursor.getBlob(0);
                }
            }
        });
    }

    private List<String[]> keysOf(String table, String... columns) {
        ArrayList<String[]> rows = new ArrayList<>();
        try (Cursor cursor = database.query(table, columns, null, null, null, null, null)) {
            while (cursor.moveToNext()) {
                String[] row = new String[columns.length];
                for (int index = 0; index < row.length; index++) row[index] = cursor.getString(index);
                rows.add(row);
            }
        }
        return rows;
    }

    /** Null if this value cannot be opened by the old key; a key store that fails now is an error. */
    private byte[] openLegacy(String aad, byte[] sealed) throws Exception {
        if (legacyKey == null || sealed == null || sealed.length < LEGACY_NONCE + LEGACY_TAG) return null;
        try {
            Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
            cipher.init(Cipher.DECRYPT_MODE, legacyKey, new GCMParameterSpec(LEGACY_TAG * 8, sealed, 0, LEGACY_NONCE));
            cipher.updateAAD(aad.getBytes(StandardCharsets.UTF_8));
            return cipher.doFinal(sealed, LEGACY_NONCE, sealed.length - LEGACY_NONCE);
        } catch (Exception error) {
            if (RowMigration.isDamaged(error)) return null;
            throw error;
        }
    }

    /** Earlier contents of memories were stored as plain text. */
    void sealHistory() throws Exception {
        if (!exists(database, "memory_history")) {
            AgentStore.createMemoryHistoryTable(database, "memory_history");
            return;
        }
        AgentStore.createMemoryHistoryTable(database, "memory_history_sealed");
        final List<String[]> rows = keysOf("memory_history", "id");
        final String[] rowIds = new String[rows.size()];
        RowMigration.run(new RowMigration.Rows() {
            @Override public int count() {
                return (int) countRows(database, "memory_history");
            }

            @Override public byte[] readOld(int row) throws Exception {
                try (Cursor cursor = old(row)) {
                    return AgentStore.historyPayload(cursor.getString(1), cursor.getString(2), cursor.getString(3),
                        cursor.getLong(4), cursor.getInt(5) != 0);
                }
            }

            @Override public void writeNew(int row, byte[] plaintext) throws Exception {
                try (Cursor cursor = old(row)) {
                    rowIds[row] = UUID.randomUUID().toString();
                    database.insertOrThrow("memory_history_sealed", null,
                        AgentStore.historyValues(keys, rowIds[row], cursor.getString(0), cursor.getLong(6), plaintext));
                }
            }

            @Override public byte[] readNew(int row) throws Exception {
                try (Cursor cursor = database.query("memory_history_sealed",
                        new String[]{"row_id", "memory_id", "recorded_at", "sealed_payload"}, "row_id=?",
                        new String[]{rowIds[row]}, null, null, null)) {
                    if (!cursor.moveToFirst()) throw new IllegalStateException("A row was lost during the storage upgrade");
                    return AgentStore.openHistory(keys, cursor);
                }
            }

            private Cursor old(int row) {
                Cursor cursor = database.query("memory_history", new String[]{"memory_id", "content", "source", "source_ref",
                    "expires_at", "user_edited", "recorded_at"}, "id=?", rows.get(row), null, null, null);
                if (cursor.moveToFirst()) return cursor;
                cursor.close();
                throw new IllegalStateException("A row was lost during the storage upgrade");
            }
        });
        if (countRows(database, "memory_history_sealed") != rows.size())
            throw new IllegalStateException("A row was lost during the storage upgrade");
        // Overwritten because secure_delete is on; the clean-up also rewrites the whole file.
        database.execSQL("DROP TABLE memory_history");
        database.execSQL("ALTER TABLE memory_history_sealed RENAME TO memory_history");
    }

    /** Plain hashes of memory texts become MACs under a device key. */
    void replaceContentHashes() throws Exception {
        if (exists(database, "memory_versions")) {
            database.execSQL("ALTER TABLE memory_versions RENAME TO memory_versions_old");
            AgentStore.createMemoryVersionTable(database);
            copyWithMac("memory_versions_old", "memory_versions", "tombstone");
        } else {
            AgentStore.createMemoryVersionTable(database);
        }
        if (exists(database, "memory_candidates")) {
            database.execSQL("ALTER TABLE memory_candidates RENAME TO memory_candidates_old");
            AgentStore.createMemoryCandidateTable(database);
            copyWithMac("memory_candidates_old", "memory_candidates", "sealed_payload");
        } else {
            AgentStore.createMemoryCandidateTable(database);
        }
    }

    private void copyWithMac(String from, String to, String extra) throws Exception {
        try (Cursor cursor = database.query(from, new String[]{"memory_id", "clock", "content_hash", extra},
                null, null, null, null, null)) {
            while (cursor.moveToNext()) {
                ContentValues values = new ContentValues();
                values.put("memory_id", cursor.getString(0));
                values.put("clock", cursor.getString(1));
                if (cursor.isNull(2)) values.putNull("content_mac");
                else values.put("content_mac", KeyedMac.content(keys.content(), cursor.getString(2)));
                if (cursor.getType(3) == Cursor.FIELD_TYPE_BLOB) values.put(extra, cursor.getBlob(3));
                else values.put(extra, cursor.getLong(3));
                database.insertOrThrow(to, null, values);
            }
        }
        if (countRows(database, from) != countRows(database, to))
            throw new IllegalStateException("A row was lost during the storage upgrade");
        database.execSQL("DROP TABLE " + from);
    }

    /** The old pairing protocol is gone, so its pairings prove nothing. Returns how many there were. */
    int dropPairings() {
        int count = exists(database, "pairings") ? (int) countRows(database, "pairings") : 0;
        for (String table : new String[]{"pairings", "sync_binding", "sync_cursor"})
            database.execSQL("DROP TABLE IF EXISTS " + table);
        return count;
    }

    /** "verified", "none" (nothing to verify) or "unverified:reason". Removes the old anchors. */
    String takeLegacyAnchors() throws Exception {
        SharedPreferences saved = context.getSharedPreferences(LEGACY_ANCHOR_STATE, 0);
        if (!exists(database, "audit_anchors")) {
            // Somebody who edits the trail can drop the table too, so its absence proves nothing.
            if (saved.contains("count")) return "unverified:anchors_missing";
            if (countRows(database, "audit") == 0) return "none";
            return oldVersion < FIRST_ANCHORED ? "unverified:never_anchored" : "unverified:anchors_missing";
        }
        ArrayList<String> hashes = new ArrayList<>();
        try (Cursor cursor = database.rawQuery("SELECT hash FROM audit ORDER BY rowid", null)) {
            while (cursor.moveToNext()) hashes.add(cursor.getString(0));
        }
        ArrayList<LegacyAuditAnchor.Entry> anchors = new ArrayList<>();
        try (Cursor cursor = database.rawQuery(
                "SELECT idx, hash, anchored_at, mac FROM audit_anchors ORDER BY idx", null)) {
            while (cursor.moveToNext()) anchors.add(new LegacyAuditAnchor.Entry(cursor.getInt(0), cursor.getString(1),
                cursor.getLong(2), cursor.getString(3)));
        }
        LegacyAuditAnchor.Entry state = !saved.contains("count") ? null : new LegacyAuditAnchor.Entry(
            saved.getInt("count", 0) - 1, saved.getString("head", ""), saved.getLong("at", 0), saved.getString("mac", ""));
        String problem = LegacyAuditAnchor.problem(KeystoreKeys.secret(StoreKeys.LEGACY_ANCHOR), hashes, anchors, state);
        database.execSQL("DROP TABLE audit_anchors");
        if (problem != null) return "unverified:" + problem;
        return hashes.isEmpty() ? "none" : "verified";
    }

    /** After the upgrade is committed and the file was rewritten. Safe to repeat. */
    static void removeLegacy(Context context, boolean storageKey) throws Exception {
        if (storageKey) KeystoreKeys.delete(StoreKeys.LEGACY_STORAGE);
        KeystoreKeys.delete(StoreKeys.LEGACY_ANCHOR);
        if (!context.getSharedPreferences(LEGACY_ANCHOR_STATE, 0).edit().clear().commit())
            throw new IllegalStateException("The old anchor state could not be removed");
        if (!context.getSharedPreferences(PREFERENCES, 0).edit().remove(LOSS_ACCEPTED).commit())
            throw new IllegalStateException("The choice for the last upgrade could not be removed");
    }

    static boolean exists(SQLiteDatabase database, String table) {
        try (Cursor cursor = database.rawQuery("SELECT 1 FROM sqlite_master WHERE type='table' AND name=?",
                new String[]{table})) {
            return cursor.moveToFirst();
        }
    }

    static long countRows(SQLiteDatabase database, String table) {
        try (Cursor cursor = database.rawQuery("SELECT COUNT(*) FROM " + table, null)) {
            return cursor.moveToFirst() ? cursor.getLong(0) : 0;
        }
    }
}
