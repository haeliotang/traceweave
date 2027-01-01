// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import android.content.ContentValues;
import android.content.Context;
import android.database.sqlite.SQLiteDatabase;
import android.database.sqlite.SQLiteOpenHelper;

import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;

import javax.crypto.Cipher;
import javax.crypto.Mac;
import javax.crypto.SecretKey;

/**
 * Creates the databases of versions 1 to 20 as the old app wrote them, with synthetic content.
 * Test only; used on the host and on a device.
 */
final class OldDatabase extends SQLiteOpenHelper {
    static final String NAME = "agent_os.db";
    static final String TASK = "00000000-0000-4000-8000-000000000001";
    static final String M1 = "00000000-0000-4000-8000-0000000000a1";
    static final String M2 = "00000000-0000-4000-8000-0000000000a2";
    static final int EVENTS = 3;
    private final Context context;
    private final int version;
    private String taskPayload = "{\"title\":\"Old task\"}";
    private String taskStatus = AgentStore.QUEUED;

    OldDatabase(Context context, int version) {
        super(context, NAME, null, version);
        this.context = context;
        this.version = version;
    }

    /** Instead of the plain queued task. */
    OldDatabase withTask(String status, String payload) {
        taskStatus = status;
        taskPayload = payload;
        return this;
    }

    /** The id of an audit row. */
    static String event(int index) {
        return "00000000-0000-4000-8000-0000000000e" + index;
    }

    void create() {
        getWritableDatabase();
        close();
    }

    @Override public void onUpgrade(SQLiteDatabase database, int from, int to) {
        throw new IllegalStateException("The database exists already");
    }

    @Override public void onCreate(SQLiteDatabase database) {
        try {
            tables(database);
            fill(database);
        } catch (Exception error) {
            throw new IllegalStateException("The old database could not be made", error);
        }
    }

    private void since(int first, SQLiteDatabase database, String sql) {
        if (version >= first) database.execSQL(sql);
    }

    private void tables(SQLiteDatabase database) {
        database.execSQL("CREATE TABLE tasks (id TEXT PRIMARY KEY NOT NULL, created_at INTEGER NOT NULL, "
            + "updated_at INTEGER NOT NULL, status TEXT NOT NULL, "
            + (version < 3 ? "" : "job_id INTEGER NOT NULL, execution_version INTEGER NOT NULL, execution_step INTEGER NOT NULL, ")
            + "sealed_payload BLOB NOT NULL)");
        since(3, database, "CREATE UNIQUE INDEX tasks_job_id_unique ON tasks(job_id)");
        database.execSQL("CREATE TABLE audit (id TEXT PRIMARY KEY NOT NULL, task_id TEXT NOT NULL, "
            + "occurred_at INTEGER NOT NULL, event TEXT NOT NULL"
            + (version < 12 ? "" : ", prev_hash TEXT NOT NULL DEFAULT '', hash TEXT NOT NULL DEFAULT ''")
            + (version < 14 ? "" : ", digest_version INTEGER NOT NULL DEFAULT 1")
            + (version < 15 ? "" : ", origin TEXT NOT NULL DEFAULT ''") + ")");
        since(2, database, "CREATE TABLE memories (id TEXT PRIMARY KEY NOT NULL, kind TEXT NOT NULL, "
            + "created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, sealed_payload BLOB NOT NULL)");
        since(2, database, "CREATE TABLE tombstones (entity_type TEXT NOT NULL, entity_id TEXT NOT NULL, "
            + "deleted_at INTEGER NOT NULL, PRIMARY KEY (entity_type, entity_id))");
        since(7, database, "CREATE TABLE memory_versions (memory_id TEXT NOT NULL, clock TEXT NOT NULL, "
            + "content_hash TEXT, tombstone INTEGER NOT NULL, PRIMARY KEY (memory_id, clock))");
        since(8, database, "CREATE TABLE pairings (device_id TEXT PRIMARY KEY NOT NULL, fingerprint TEXT NOT NULL, "
            + "peer_id TEXT NOT NULL, status TEXT NOT NULL, paired_at INTEGER NOT NULL"
            + (version < 18 ? "" : ", p256_fingerprint TEXT NOT NULL DEFAULT ''") + ")");
        since(9, database, "CREATE TABLE memory_candidates (memory_id TEXT NOT NULL, clock TEXT NOT NULL, "
            + "content_hash TEXT NOT NULL, sealed_payload BLOB NOT NULL, PRIMARY KEY (memory_id, clock))");
        since(10, database, "CREATE TABLE sync_cursor (device_id TEXT PRIMARY KEY NOT NULL, last_synced_at INTEGER NOT NULL, "
            + "last_address TEXT NOT NULL, last_port INTEGER NOT NULL, last_result TEXT NOT NULL)");
        since(13, database, "CREATE TABLE audit_anchors (idx INTEGER PRIMARY KEY NOT NULL, hash TEXT NOT NULL, "
            + "anchored_at INTEGER NOT NULL, mac TEXT NOT NULL)");
        since(16, database, "CREATE TABLE memory_history (id INTEGER PRIMARY KEY AUTOINCREMENT, memory_id TEXT NOT NULL, "
            + "content TEXT NOT NULL, source TEXT NOT NULL, source_ref TEXT NOT NULL DEFAULT '', "
            + "expires_at INTEGER NOT NULL DEFAULT 0, user_edited INTEGER NOT NULL DEFAULT 0, recorded_at INTEGER NOT NULL)");
        since(17, database, "CREATE TABLE agent_links (identity TEXT PRIMARY KEY NOT NULL, pkg TEXT NOT NULL, "
            + "signer TEXT NOT NULL, first_seen INTEGER NOT NULL, last_seen INTEGER NOT NULL)");
        since(19, database, "CREATE TABLE sync_binding (device_id TEXT PRIMARY KEY NOT NULL, "
            + "expected_challenge TEXT NOT NULL DEFAULT '', next_challenge TEXT NOT NULL DEFAULT '', "
            + "previous_challenges TEXT NOT NULL DEFAULT '')");
    }

    private void fill(SQLiteDatabase database) throws Exception {
        KeystoreKeys.delete(StoreKeys.LEGACY_STORAGE);
        KeystoreKeys.delete(StoreKeys.LEGACY_ANCHOR);
        SecretKey storage = KeystoreKeys.createAes(StoreKeys.LEGACY_STORAGE);
        ContentValues task = new ContentValues();
        task.put("id", TASK);
        task.put("created_at", 1000);
        task.put("updated_at", 1000);
        task.put("status", taskStatus);
        if (version >= 3) {
            task.put("job_id", 1000);
            task.put("execution_version", 2);
            task.put("execution_step", 0);
        }
        task.put("sealed_payload", seal(storage, TASK, taskPayload));
        database.insertOrThrow("tasks", null, task);
        if (version >= 2) {
            memory(database, storage, M1, "Old memory current");
            memory(database, storage, M2, "Old memory unversioned");
        }
        if (version >= 7) {
            ContentValues clock = new ContentValues();
            clock.put("memory_id", M1);
            clock.put("clock", "local-device:5");
            clock.put("content_hash", sha256("Old memory current"));
            clock.put("tombstone", 0);
            database.insertOrThrow("memory_versions", null, clock);
        }
        if (version >= 8) database.execSQL("INSERT INTO pairings(device_id, fingerprint, peer_id, status, paired_at) "
            + "VALUES ('d1', 'f', 'p', 'active', 1)");
        if (version >= 9) {
            ContentValues candidate = new ContentValues();
            candidate.put("memory_id", M1);
            candidate.put("clock", "other-device:7");
            candidate.put("content_hash", sha256("Old candidate"));
            candidate.put("sealed_payload", seal(storage, "memory:" + M1, payload("Old candidate")));
            database.insertOrThrow("memory_candidates", null, candidate);
        }
        if (version >= 16) {
            for (int index = 0; index < 3; index++)
                database.execSQL("INSERT INTO memory_history(memory_id, content, source, source_ref, expires_at, "
                    + "user_edited, recorded_at) VALUES ('" + M1 + "', 'Plain history " + index + "', 'user', 'ref', 0, 1, "
                    + (100 + index) + ")");
            database.execSQL("INSERT INTO memory_history(memory_id, content, source, recorded_at) "
                + "VALUES ('gone', 'Plain deleted memory', 'user', 50)");
        }
        audit(database);
    }

    private void audit(SQLiteDatabase database) throws Exception {
        SecretKey key = version >= 13 ? KeystoreKeys.createMac(StoreKeys.LEGACY_ANCHOR) : null;
        String previous = "";
        for (int index = 0; index < EVENTS; index++) {
            long at = 1000 + index;
            ContentValues row = new ContentValues();
            row.put("id", event(index));
            row.put("task_id", TASK);
            row.put("occurred_at", at);
            row.put("event", "task_created");
            if (version >= 12) {
                String hash = version >= 14 ? AuditChain.digestV2(previous, event(index), TASK, at, "task_created")
                    : AuditChain.digestV1(previous, event(index), TASK, at, "task_created");
                row.put("prev_hash", previous);
                row.put("hash", hash);
                previous = hash;
            }
            if (version >= 14) row.put("digest_version", 2);
            if (version >= 15) row.put("origin", "local");
            database.insertOrThrow("audit", null, row);
            if (key == null) continue;
            String mac = anchorMac(key, index, previous, at);
            database.execSQL("INSERT INTO audit_anchors VALUES (" + index + ", '" + previous + "', " + at + ", '" + mac + "')");
            context.getSharedPreferences("audit_anchor_state", 0).edit().putInt("count", index + 1)
                .putString("head", previous).putLong("at", at).putString("mac", mac).commit();
        }
    }

    static String anchorMac(SecretKey key, int index, String hash, long at) throws Exception {
        Mac mac = Mac.getInstance("HmacSHA256");
        mac.init(key);
        return KeyedMac.hex(mac.doFinal((index + "|" + hash + "|" + at).getBytes(StandardCharsets.UTF_8)));
    }

    /** Before version 4 the payload of a memory was its text. */
    private String payload(String content) {
        return version < 4 ? content : "{\"format\":\"com.inceptless.traceweave.memory_record\",\"content\":\"" + content
            + "\",\"source\":\"user\",\"sourceReference\":\"\",\"expiresAt\":0,\"userEdited\":false}";
    }

    private void memory(SQLiteDatabase database, SecretKey key, String id, String content) throws Exception {
        ContentValues values = new ContentValues();
        values.put("id", id);
        values.put("kind", "fact");
        values.put("created_at", 1000);
        values.put("updated_at", 1000);
        values.put("sealed_payload", seal(key, "memory:" + id, payload(content)));
        database.insertOrThrow("memories", null, values);
    }

    private static byte[] seal(SecretKey key, String place, String text) throws Exception {
        Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
        cipher.init(Cipher.ENCRYPT_MODE, key);
        cipher.updateAAD(place.getBytes(StandardCharsets.UTF_8));
        byte[] body = cipher.doFinal(text.getBytes(StandardCharsets.UTF_8));
        byte[] sealed = java.util.Arrays.copyOf(cipher.getIV(), 12 + body.length);
        System.arraycopy(body, 0, sealed, 12, body.length);
        return sealed;
    }

    static String sha256(String text) throws Exception {
        return KeyedMac.hex(MessageDigest.getInstance("SHA-256").digest(text.getBytes(StandardCharsets.UTF_8)));
    }
}
