// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import android.content.ContentValues;
import android.content.Context;
import android.database.Cursor;
import android.database.sqlite.SQLiteDatabase;
import android.database.sqlite.SQLiteDatabaseLockedException;
import android.database.sqlite.SQLiteOpenHelper;
import android.database.sqlite.SQLiteTransactionListener;

import com.inceptless.traceweave.crypto.NativeCrypto;

import org.json.JSONObject;

import java.io.File;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.LinkedHashMap;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.locks.ReentrantLock;

final class AgentStore extends SQLiteOpenHelper {
    private static final String DATABASE_NAME = "agent_os.db";
    private static final int DATABASE_VERSION = 21;
    private static final java.util.regex.Pattern ACTION_STEP =
        java.util.regex.Pattern.compile("action_(handed_off|failed):step_(\\d{1,4}):(?:attempt_)?(.*)");
    /** Outside the database and never backed up; see {@link AuditAnchor}. */
    private static final String WITNESS_FILE = "audit_witness.v2";
    private static final String MEMORY_PAYLOAD_FORMAT = "com.inceptless.traceweave.memory_record";

    static final String QUEUED = "queued";
    static final String ACTIVE = "active";
    static final String PAUSED = "paused";
    static final String WAITING_FOR_USER = "waiting_for_user";
    static final String FAILED = "failed";
    static final String COMPLETED = "completed";
    static final String CANCELLED = "cancelled";
    static final String OUTCOME_UNKNOWN = "outcome_unknown";
    static final int CURRENT_EXECUTION_VERSION = 2;
    static final int MAX_DYNAMIC_STEPS = 10;
    static final int MAX_AUDIT_EVENT_LENGTH = 2048;
    static final String MEMORY_PREFERENCE = "preference";
    static final String MEMORY_FACT = "fact";
    static final String MEMORY_WORKFLOW = "workflow";
    static final String MEMORY_SOURCE_USER = "user";
    static final String LOCAL_ACTOR = "local-device";
    static final String MEMORY_SOURCE_TRACEWEAVE = "traceweave";
    static final String MEMORY_SOURCE_CONSOLIDATION = "agent_consolidation";

    static final class Task {
        final String id;
        final String title;
        final String status;
        final long createdAt;
        final long updatedAt;
        final int jobId;
        final int executionVersion;
        final int executionStep;
        final String checkpointNote;
        final String result;
        final ExecutionPlan plan;

        Task(String id, String title, String status, long createdAt, long updatedAt, int jobId,
                int executionVersion, int executionStep, String checkpointNote, String result,
                ExecutionPlan plan) {
            this.id = id;
            this.title = title;
            this.status = status;
            this.createdAt = createdAt;
            this.updatedAt = updatedAt;
            this.jobId = jobId;
            this.executionVersion = executionVersion;
            this.executionStep = executionStep;
            this.checkpointNote = checkpointNote;
            this.result = result;
            this.plan = plan;
        }

        Task(String id, String title, String status, long createdAt, long updatedAt, int jobId,
                int executionVersion, int executionStep, String checkpointNote, String result) {
            this(id, title, status, createdAt, updatedAt, jobId, executionVersion, executionStep, checkpointNote, result, null);
        }

        Task(String id, String title, String status, long createdAt, long updatedAt) {
            this(id, title, status, createdAt, updatedAt, 0, 0, 0, "", "", null);
        }
    }

    static final class Memory {
        final String id;
        final String kind;
        final String content;
        final String source;
        final String sourceReference;
        final long createdAt;
        final long updatedAt;
        final long expiresAt;
        final boolean userEdited;

        Memory(String id, String kind, String content, String source, String sourceReference,
                long createdAt, long updatedAt) {
            this(id, kind, content, source, sourceReference, createdAt, updatedAt, 0);
        }

        Memory(String id, String kind, String content, String source, String sourceReference,
                long createdAt, long updatedAt, long expiresAt) {
            this(id, kind, content, source, sourceReference, createdAt, updatedAt, expiresAt, false);
        }

        Memory(String id, String kind, String content, String source, String sourceReference,
                long createdAt, long updatedAt, long expiresAt, boolean userEdited) {
            this.id = id;
            this.kind = kind;
            this.content = content;
            this.source = source;
            this.sourceReference = sourceReference;
            this.createdAt = createdAt;
            this.updatedAt = updatedAt;
            this.expiresAt = expiresAt;
            this.userEdited = userEdited;
        }

        boolean isExpired(long now) { return expiresAt > 0 && now >= expiresAt; }

        Memory(String id, String kind, String content, long createdAt, long updatedAt) {
            this(id, kind, content, MEMORY_SOURCE_USER, "", createdAt, updatedAt);
        }
    }

    static final class AuditEvent {
        final String id;
        final String taskId;
        final long occurredAt;
        final String event;
        /** Empty for archives written before schema 14. */
        final String prevHash;
        final String hash;
        final int digestVersion;
        final String origin;

        AuditEvent(String id, String taskId, long occurredAt, String event) {
            this(id, taskId, occurredAt, event, "", "", AuditChain.DIGEST_VERSION_LEGACY, "");
        }

        AuditEvent(String id, String taskId, long occurredAt, String event,
                   String prevHash, String hash, int digestVersion) {
            this(id, taskId, occurredAt, event, prevHash, hash, digestVersion, "");
        }

        AuditEvent(String id, String taskId, long occurredAt, String event,
                   String prevHash, String hash, int digestVersion, String origin) {
            this.id = id;
            this.taskId = taskId;
            this.occurredAt = occurredAt;
            this.event = event;
            this.prevHash = prevHash == null ? "" : prevHash;
            this.hash = hash == null ? "" : hash;
            this.digestVersion = digestVersion;
            this.origin = origin == null ? "" : origin;
        }

        boolean imported() {
            return "imported".equals(origin);
        }
    }

    static final class Tombstone {
        final String entityType;
        final String entityId;
        final long deletedAt;

        Tombstone(String entityType, String entityId, long deletedAt) {
            this.entityType = entityType;
            this.entityId = entityId;
            this.deletedAt = deletedAt;
        }
    }

    static final class ImportResult {
        final int tasksImported;
        final int memoriesImported;
        final int tombstonesApplied;
        final int memoryConflicts;
        final int memoriesReplaced;
        final int recordsSkipped;

        ImportResult(int tasksImported, int memoriesImported, int tombstonesApplied,
                int memoryConflicts, int memoriesReplaced, int recordsSkipped) {
            this.tasksImported = tasksImported;
            this.memoriesImported = memoriesImported;
            this.tombstonesApplied = tombstonesApplied;
            this.memoryConflicts = memoryConflicts;
            this.memoriesReplaced = memoriesReplaced;
            this.recordsSkipped = recordsSkipped;
        }
    }

    private final Context appContext;
    private final StoreKeys keys = new StoreKeys();
    private final AuditAnchorSession anchors;
    /** Audit events of a running upgrade; written when the audit tables have their final form. */
    private ArrayList<AuditEvent> deferredAudit;

    AgentStore(Context context) {
        super(context, DATABASE_NAME, null, DATABASE_VERSION);
        this.appContext = context.getApplicationContext();
        this.anchors = new AuditAnchorSession(witnessFile(), keys);
        setWriteAheadLoggingEnabled(false);
    }

    static File databaseFile(Context context) {
        return context.getDatabasePath(DATABASE_NAME);
    }

    private DurableFile witnessFile() {
        return new DurableFile(new File(appContext.getNoBackupFilesDir(), WITNESS_FILE));
    }

    /**
     * One transaction at a time in this process. The witness file and the database change together,
     * so nobody may look at them in between.
     */
    private static final ReentrantLock TRANSACTIONS = new ReentrantLock();
    private boolean commitStarted;

    private final SQLiteTransactionListener anchorListener = new SQLiteTransactionListener() {
        @Override public void onBegin() {}

        /** Directly before the commit; an exception here rolls the transaction back. */
        @Override public void onCommit() {
            anchors.committing();
            commitStarted = true;
        }

        @Override public void onRollback() {}
    };

    private void begin(SQLiteDatabase database) {
        TRANSACTIONS.lock();
        boolean started = false;
        try {
            if (database.inTransaction()) {
                database.beginTransaction();
            } else {
                commitStarted = false;
                anchors.forget();
                database.beginTransactionWithListener(anchorListener);
            }
            started = true;
        } finally {
            if (!started) TRANSACTIONS.unlock();
        }
    }

    private void end(SQLiteDatabase database) {
        try {
            boolean ended = false;
            try {
                database.endTransaction();
                ended = true;
            } finally {
                if (!database.inTransaction()) {
                    if (ended && commitStarted) anchors.committed();
                    else anchors.forget();
                    commitStarted = false;
                }
            }
        } finally {
            TRANSACTIONS.unlock();
        }
    }

    static final class AgentLink {
        final String identity;
        final String packageName;
        final String signer;
        final long firstSeen;
        final long lastSeen;

        AgentLink(String identity, String packageName, String signer, long firstSeen, long lastSeen) {
            this.identity = identity;
            this.packageName = packageName;
            this.signer = signer;
            this.firstSeen = firstSeen;
            this.lastSeen = lastSeen;
        }
    }

    int auditRowCount() {
        try (Cursor cursor = getReadableDatabase().rawQuery("SELECT COUNT(*) FROM audit", null)) {
            return cursor.moveToFirst() ? cursor.getInt(0) : 0;
        }
    }

    void recordAgentLink(String identity, String packageName, String signer) {
        long now = System.currentTimeMillis();
        SQLiteDatabase database = getWritableDatabase();
        try (Cursor cursor = database.rawQuery("SELECT first_seen FROM agent_links WHERE identity=?",
                new String[]{identity})) {
            if (cursor.moveToFirst()) {
                ContentValues values = new ContentValues();
                values.put("last_seen", now);
                values.put("signer", signer);
                values.put("pkg", packageName);
                database.update("agent_links", values, "identity=?", new String[]{identity});
                return;
            }
        }
        ContentValues values = new ContentValues();
        values.put("identity", identity);
        values.put("pkg", packageName);
        values.put("signer", signer);
        values.put("first_seen", now);
        values.put("last_seen", now);
        database.insertWithOnConflict("agent_links", null, values, SQLiteDatabase.CONFLICT_REPLACE);
    }

    java.util.List<AgentLink> listAgentLinks() {
        java.util.ArrayList<AgentLink> links = new java.util.ArrayList<>();
        try (Cursor cursor = getReadableDatabase().query("agent_links",
                new String[]{"identity", "pkg", "signer", "first_seen", "last_seen"},
                null, null, null, null, "last_seen DESC")) {
            while (cursor.moveToNext()) {
                links.add(new AgentLink(cursor.getString(0), cursor.getString(1), cursor.getString(2),
                    cursor.getLong(3), cursor.getLong(4)));
            }
        }
        return links;
    }

    void forgetAgentLink(String identity) {
        getWritableDatabase().delete("agent_links", "identity=?", new String[]{identity});
    }

    /**
     * Deletes the local database so a device that received a copy without the Keystore key can
     * start again. Callers must warn the user first: this drops tasks, memories and the audit
     * trail that lives in this database.
     */
    void resetLocalDatabase() {
        TRANSACTIONS.lock();
        try {
            close();
            if (!appContext.deleteDatabase(DATABASE_NAME)) throw new IllegalStateException("The local database could not be deleted");
            witnessFile().delete();
            keys.deleteAll();
        } catch (IllegalStateException error) {
            throw error;
        } catch (Exception error) {
            throw new IllegalStateException("The keys of the deleted database could not be removed", error);
        } finally {
            TRANSACTIONS.unlock();
        }
    }

    /** Counts rows that fail to decrypt, without keeping the decrypted payloads. */
    int countUnreadableRows() {
        int unreadable = 0;
        try {
            unreadable += listTasks().isEmpty() ? 0 : 0;
            unreadable += skippedUndecryptable;
            listMemories();
            unreadable += skippedUndecryptable;
        } catch (Exception ignored) {
        }
        skippedUndecryptable = 0;
        return unreadable;
    }

    private static final String CLOCK_PREFS = "agent_os_clock";
    private static final String CLOCK_LAST = "last_issued";

    /**
     * Wall clock time with a monotonic floor. Using System.currentTimeMillis() alone made a
     * clock correction or a device clock edit look like an older edit, so a merge could keep
     * the stale content.
     */
    synchronized long nextLocalClock() {
        android.content.SharedPreferences prefs = appContext.getSharedPreferences(CLOCK_PREFS, 0);
        long last = prefs.getLong(CLOCK_LAST, 0L);
        long now = Math.max(System.currentTimeMillis(), last + 1);
        prefs.edit().putLong(CLOCK_LAST, now).commit();
        return now;
    }

    /** Cheap counters for the home screen; these never decrypt a payload. */
    int countTasks() {
        try (Cursor cursor = getReadableDatabase().rawQuery("SELECT COUNT(*) FROM tasks", null)) {
            return cursor.moveToFirst() ? cursor.getInt(0) : 0;
        }
    }

    int countMemories() {
        try (Cursor cursor = getReadableDatabase().rawQuery("SELECT COUNT(*) FROM memories", null)) {
            return cursor.moveToFirst() ? cursor.getInt(0) : 0;
        }
    }

    /**
     * Changes whenever a task row is created, updated or advanced. The home screen polls this
     * instead of decrypting every task once a second.
     */
    String taskListSignature() {
        try (Cursor cursor = getReadableDatabase().rawQuery(
                "SELECT COUNT(*), COALESCE(MAX(updated_at), 0), COALESCE(MAX(execution_step), 0) FROM tasks", null)) {
            if (cursor.moveToFirst()) return cursor.getInt(0) + ":" + cursor.getLong(1) + ":" + cursor.getInt(2);
        }
        return "";
    }

    /** Current schema version; tests and the audit page use it instead of literals. */
    static int currentSchemaVersion() {
        return DATABASE_VERSION;
    }

    /**
     * The write-ahead log is off and every commit is synced: after a power cut the database must
     * not be older than the witness of the audit trail. Deleted content is overwritten.
     */
    @Override
    public void onConfigure(SQLiteDatabase database) {
        database.disableWriteAheadLogging();
        pragma(database, "journal_mode=TRUNCATE");
        pragma(database, "synchronous=FULL");
        pragma(database, "secure_delete=ON");
    }

    private static void pragma(SQLiteDatabase database, String setting) {
        try (Cursor cursor = database.rawQuery("PRAGMA " + setting, null)) {
            cursor.moveToFirst();
        }
    }

    @Override
    public void onCreate(SQLiteDatabase database) {
        try {
            keys.createStorage();
            createTaskTables(database);
            createMemoryTables(database);
            createMemoryHistoryTable(database, "memory_history");
            createMemoryVersionTable(database);
            createPairingTable(database);
            createMemoryCandidateTable(database);
            createSyncCursorTable(database);
            createAnchorTables(database);
            startTrailOfNewDatabase(database);
        } catch (RuntimeException error) {
            throw error;
        } catch (Exception error) {
            throw new IllegalStateException("Could not create the local database", error);
        }
    }

    /**
     * A new database next to a witness of an older one means that the old database was removed
     * behind the app's back. Then no anchor is written, so nothing can be recorded until the user
     * has seen that and accepted it on the audit page.
     */
    private void startTrailOfNewDatabase(SQLiteDatabase database) throws Exception {
        boolean anchorKey = KeystoreKeys.exists(StoreKeys.ANCHOR);
        boolean witnessFile = witnessFile().read() != null;
        if (witnessFile) {
            if (!anchorKey) return;
            try {
                AuditAnchor.Witness known = anchors.witness();
                // Only a creation that was interrupted leaves a witness without a confirmed anchor.
                if (known.stable != null || known.pending == null || known.pending.length > 1) return;
            } catch (SecurityException damaged) {
                return;
            }
        }
        keys.createAnchor();
        storeAnchor(database, anchors.start(0, AuditChain.GENESIS));
        if (anchorKey && !witnessFile)
            appendAudit(database, "system", "audit_history_missing", System.currentTimeMillis());
        anchors.committing();
    }

    @Override
    public void onOpen(SQLiteDatabase database) {
        TRANSACTIONS.lock();
        try {
            // Whatever this thread started in onCreate or onUpgrade is committed now.
            anchors.forget();
            anchors.settle(anchorRow(database), rowCount(database), lastAuditHash(database));
        } finally {
            TRANSACTIONS.unlock();
        }
    }

    /**
     * After an upgrade the freed pages still hold old plain text. Rewriting the file removes it, and
     * then the old keys can go. This can take long, so only {@link StoreGate} calls it. False if
     * something is left to do at a later start.
     */
    boolean finishUpgrade() {
        TRANSACTIONS.lock();
        try {
            SQLiteDatabase database = getWritableDatabase();
            String pending = meta(database, META_CLEANUP);
            if (pending == null) return true;
            if (!pending.endsWith(REWRITTEN)) {
                database.execSQL("VACUUM");
                pragma(database, "wal_checkpoint(TRUNCATE)");
                pending += REWRITTEN;
                setMeta(database, META_CLEANUP, pending);
            }
            StoreUpgrade.removeLegacy(appContext, pending.equals("all" + REWRITTEN));
            database.delete("store_meta", "name=?", new String[]{META_CLEANUP});
            return true;
        } catch (Exception error) {
            android.util.Log.w("AgentStore", "The storage upgrade cleanup will be repeated");
            return false;
        } finally {
            TRANSACTIONS.unlock();
        }
    }

    /** Added to the pending clean-up once the file was rewritten, so that this is not done twice. */
    private static final String REWRITTEN = ":rewritten";
    private static final String META_CLEANUP = "upgrade_cleanup";
    private static final String META_DROPPED_PAIRINGS = "dropped_pairings";

    private static String meta(SQLiteDatabase database, String name) {
        try (Cursor cursor = database.query("store_meta", new String[]{"value"}, "name=?", new String[]{name},
                null, null, null)) {
            return cursor.moveToFirst() ? cursor.getString(0) : null;
        }
    }

    private static void setMeta(SQLiteDatabase database, String name, String value) {
        ContentValues values = new ContentValues();
        values.put("name", name);
        values.put("value", value);
        database.insertWithOnConflict("store_meta", null, values, SQLiteDatabase.CONFLICT_REPLACE);
    }

    /** How many pairings an upgrade removed, until the user has seen the notice. */
    int droppedPairings() {
        String count = meta(getReadableDatabase(), META_DROPPED_PAIRINGS);
        return count == null ? 0 : Integer.parseInt(count);
    }

    void acknowledgeDroppedPairings() {
        getWritableDatabase().delete("store_meta", "name=?", new String[]{META_DROPPED_PAIRINGS});
    }

    static final class SyncCursor {
        final String deviceId;
        /** 0 until the first sync. */
        final long lastSyncedAt;
        /** Empty if the address of the device is not known. */
        final String host;
        final int port;
        final String lastResult;

        SyncCursor(String deviceId, long lastSyncedAt, String host, int port, String lastResult) {
            this.deviceId = deviceId;
            this.lastSyncedAt = lastSyncedAt;
            this.host = host;
            this.port = port;
            this.lastResult = lastResult;
        }
    }

    void recordSyncCursor(String deviceId, long at, String host, int port, String result) {
        ContentValues values = new ContentValues();
        values.put("device_id", deviceId);
        values.put("last_synced_at", at);
        values.put("host", host == null ? "" : host);
        values.put("port", port);
        values.put("last_result", result == null ? "" : result);
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            // The device may have been removed during the session; then nothing about it is kept.
            if (pairing(deviceId) != null)
                database.insertWithOnConflict("sync_cursor", null, values, SQLiteDatabase.CONFLICT_REPLACE);
            database.setTransactionSuccessful();
        } finally {
            end(database);
        }
    }

    /** Where the device was reachable while it was paired. */
    void rememberSyncAddress(String deviceId, String host, int port) {
        recordSyncCursor(deviceId, 0, host, port, "");
    }

    /** The other device came to us; its listening address stays as it was. */
    void recordSyncServed(String deviceId, long at) {
        SyncCursor known = syncCursor(deviceId);
        recordSyncCursor(deviceId, at, known == null ? "" : known.host, known == null ? 0 : known.port, "ok");
    }

    SyncCursor syncCursor(String deviceId) {
        try (Cursor cursor = getReadableDatabase().query("sync_cursor",
                new String[]{"device_id", "last_synced_at", "host", "port", "last_result"},
                "device_id=?", new String[]{deviceId}, null, null, null)) {
            if (!cursor.moveToNext()) return null;
            return new SyncCursor(cursor.getString(0), cursor.getLong(1), cursor.getString(2), cursor.getInt(3), cursor.getString(4));
        }
    }

    private static void createTaskTables(SQLiteDatabase database) {
        database.execSQL("CREATE TABLE tasks ("
            + "id TEXT PRIMARY KEY NOT NULL, "
            + "created_at INTEGER NOT NULL, "
            + "updated_at INTEGER NOT NULL, "
            + "status TEXT NOT NULL, "
            + "job_id INTEGER NOT NULL, "
            + "execution_version INTEGER NOT NULL, "
            + "execution_step INTEGER NOT NULL, "
            + "sealed_payload BLOB NOT NULL)");
        database.execSQL("CREATE UNIQUE INDEX tasks_job_id_unique ON tasks(job_id)");
        database.execSQL("CREATE TABLE audit ("
            + "id TEXT PRIMARY KEY NOT NULL, "
            + "task_id TEXT NOT NULL, "
            + "occurred_at INTEGER NOT NULL, "
            + "event TEXT NOT NULL, "
            + "prev_hash TEXT NOT NULL DEFAULT '', "
            + "hash TEXT NOT NULL DEFAULT '', "
            + "digest_version INTEGER NOT NULL DEFAULT "
            + AuditChain.DIGEST_VERSION_LEGACY + ", "
            + "origin TEXT NOT NULL DEFAULT '')");
        database.execSQL("CREATE TABLE agent_links ("
            + "identity TEXT PRIMARY KEY NOT NULL, "
            + "pkg TEXT NOT NULL, "
            + "signer TEXT NOT NULL, "
            + "first_seen INTEGER NOT NULL, "
            + "last_seen INTEGER NOT NULL)");
    }

    /** {@code row_id} is part of the authenticated place, so rows cannot be swapped. */
    static void createMemoryHistoryTable(SQLiteDatabase database, String name) {
        database.execSQL("CREATE TABLE " + name + " ("
            + "id INTEGER PRIMARY KEY AUTOINCREMENT, "
            + "row_id TEXT NOT NULL UNIQUE, "
            + "memory_id TEXT NOT NULL, "
            + "recorded_at INTEGER NOT NULL, "
            + "sealed_payload BLOB NOT NULL)");
    }

    private static void createAnchorTables(SQLiteDatabase database) {
        database.execSQL("CREATE TABLE audit_anchor ("
            + "id INTEGER PRIMARY KEY NOT NULL CHECK (id = 1), "
            + "length INTEGER NOT NULL, "
            + "head TEXT NOT NULL, "
            + "counter INTEGER NOT NULL, "
            + "mac TEXT NOT NULL)");
        database.execSQL("CREATE TABLE store_meta (name TEXT PRIMARY KEY NOT NULL, value TEXT NOT NULL)");
    }

    private static void createMemoryTables(SQLiteDatabase database) {
        database.execSQL("CREATE TABLE memories ("
            + "id TEXT PRIMARY KEY NOT NULL, "
            + "kind TEXT NOT NULL, "
            + "created_at INTEGER NOT NULL, "
            + "updated_at INTEGER NOT NULL, "
            + "sealed_payload BLOB NOT NULL)");
        database.execSQL("CREATE TABLE tombstones ("
            + "entity_type TEXT NOT NULL, "
            + "entity_id TEXT NOT NULL, "
            + "deleted_at INTEGER NOT NULL, "
            + "PRIMARY KEY (entity_type, entity_id))");
    }

    static void createMemoryCandidateTable(SQLiteDatabase database) {
        database.execSQL("CREATE TABLE memory_candidates ("
            + "memory_id TEXT NOT NULL, "
            + "clock TEXT NOT NULL, "
            + "content_mac TEXT NOT NULL, "
            + "sealed_payload BLOB NOT NULL, "
            + "PRIMARY KEY (memory_id, clock))");
    }

    /** Memories created before clocks existed could never be exported; give them a first version. */
    private void backfillMemoryVersions(SQLiteDatabase database) throws Exception {
        try (Cursor cursor = database.query("memories", new String[]{"id", "updated_at", "sealed_payload"},
                null, null, null, null, null)) {
            // rows are read through the cursor below
            ArrayList<String[]> rows = new ArrayList<>();
            while (cursor.moveToNext()) rows.add(new String[]{cursor.getString(0), String.valueOf(cursor.getLong(1))});
            for (String[] row : rows) {
                // Only looks whether there is a version: a damaged one must not stop the upgrade.
                try (Cursor version = database.query("memory_versions", new String[]{"1"}, "memory_id=?",
                        new String[]{row[0]}, null, null, null)) {
                    if (version.moveToFirst()) continue;
                }
                String content;
                try {
                    content = memoryFromPayload(row[0], MEMORY_FACT, 0, 0,
                        unseal(memoryPlace(row[0]), sealedPayload(database, row[0]))).content;
                } catch (Exception error) {
                    if (RowMigration.isDamaged(error)) continue;
                    throw error;
                }
                java.util.TreeMap<String, Long> clock = new java.util.TreeMap<>();
                clock.put(localActor(), Math.max(1, Long.parseLong(row[1])));
                replaceMemoryVersions(database, row[0], java.util.Collections.singletonList(
                    new MemoryMerge.Version(clock, contentMac(content), false)));
            }
        }
    }

    private byte[] sealedPayload(SQLiteDatabase database, String memoryId) throws Exception {
        try (Cursor cursor = database.query("memories", new String[]{"sealed_payload"}, "id=?",
                new String[]{memoryId}, null, null, null)) {
            return cursor.moveToNext() ? cursor.getBlob(0) : null;
        }
    }

    private static void createSyncCursorTable(SQLiteDatabase database) {
        database.execSQL("CREATE TABLE sync_cursor ("
            + "device_id TEXT PRIMARY KEY NOT NULL, "
            + "last_synced_at INTEGER NOT NULL, "
            + "host TEXT NOT NULL, "
            + "port INTEGER NOT NULL, "
            + "last_result TEXT NOT NULL)");
    }

    private static void createPairingTable(SQLiteDatabase database) {
        database.execSQL("CREATE TABLE pairings ("
            + "device_id TEXT PRIMARY KEY NOT NULL, "
            + "paired_at INTEGER NOT NULL, "
            + "sealed_public_key BLOB NOT NULL)");
    }

    static void createMemoryVersionTable(SQLiteDatabase database) {
        database.execSQL("CREATE TABLE memory_versions ("
            + "memory_id TEXT NOT NULL, "
            + "clock TEXT NOT NULL, "
            + "content_mac TEXT, "
            + "tombstone INTEGER NOT NULL, "
            + "PRIMARY KEY (memory_id, clock))");
    }

    /**
     * Runs in one transaction: if any step fails the old database stays as it was. Values are
     * moved to the current seal first, so every later step knows only one format.
     */
    @Override
    public void onUpgrade(SQLiteDatabase database, int oldVersion, int newVersion) {
        try {
            keys.createStorage();
            deferredAudit = new ArrayList<>();
            StoreUpgrade upgrade = new StoreUpgrade(appContext, database, keys, oldVersion);
            long lost = upgrade.requireStorageKey();
            if (lost > 0) appendAudit(database, "system", "storage_key_loss_accepted:rows=" + lost, System.currentTimeMillis());
            upgrade.sealPayloads();
            int version = oldVersion;
            while (version < newVersion) version = upgradeStep(database, version, upgrade);
        } catch (RuntimeException error) {
            throw error;
        } catch (Exception error) {
            throw new IllegalStateException("The storage upgrade failed; the old database was kept", error);
        } finally {
            deferredAudit = null;
        }
    }

    private int upgradeStep(SQLiteDatabase database, int version, StoreUpgrade upgrade) throws Exception {
        if (version == 1) {
            createMemoryTables(database);
            version = 2;
        } else if (version == 2) {
            upgradeTasksForExecutor(database);
            version = 3;
        } else if (version == 3) {
            upgradeMemoryProvenance(database);
            version = 4;
        } else if (version == 4) {
            upgradeExternalOutcomes(database);
            version = 5;
        } else if (version == 5) {
            // Gate older code from reopening task-context and document-receipt semantics.
            version = 6;
        } else if (version == 6) {
            // The tables of the steps without a body are made or converted in the last step.
            version = 7;
        } else if (version == 7) {
            version = 8;
        } else if (version == 8) {
            version = 9;
        } else if (version == 9) {
            version = 10;
        } else if (version == 10) {
            version = 11;
        } else if (version == 11) {
            upgradeAuditChain(database);
            version = 12;
        } else if (version == 12) {
            version = 13;
        } else if (version == 13) {
            upgradeAuditDigestVersion(database);
            version = 14;
        } else if (version == 14) {
            upgradeAuditOrigin(database);
            version = 15;
        } else if (version == 15) {
            version = 16;
        } else if (version == 16) {
            createAgentLinks(database);
            version = 17;
        } else if (version == 17) {
            version = 18;
        } else if (version == 18) {
            version = 19;
        } else if (version == 19) {
            version = 20;
        } else if (version == 20) {
            upgradeSealedStorage(database, upgrade);
            version = 21;
        } else {
            throw new IllegalStateException("No Agent OS database migration exists for version " + version);
        }
        return version;
    }

    /** Version 20 -> 21: sealed history, keyed content MACs, full peer keys, one audit anchor. */
    private void upgradeSealedStorage(SQLiteDatabase database, StoreUpgrade upgrade) throws Exception {
        upgrade.sealHistory();
        upgrade.replaceContentHashes();
        backfillMemoryVersions(database);
        int dropped = upgrade.dropPairings();
        createPairingTable(database);
        createSyncCursorTable(database);

        String verdict = upgrade.takeLegacyAnchors();
        createAnchorTables(database);
        keys.createAnchor();
        if (witnessFile().read() != null && confirmedWitness()) verdict = "unverified:older_database";
        storeAnchor(database, anchors.start(rowCount(database), lastAuditHash(database)));
        ArrayList<AuditEvent> waiting = deferredAudit;
        deferredAudit = null;
        for (AuditEvent event : waiting) appendAudit(database, event.taskId, event.event, event.occurredAt);
        long now = System.currentTimeMillis();
        appendAudit(database, "system", "audit_anchor_migrated:" + verdict, now);
        appendAudit(database, "system", "storage_upgraded:unreadable=" + upgrade.unreadable(), now);
        if (dropped > 0) {
            appendAudit(database, "system", "pairings_dropped:" + dropped, now);
            setMeta(database, META_DROPPED_PAIRINGS, Integer.toString(dropped));
        }
        setMeta(database, META_CLEANUP, upgrade.unreadable() == 0 ? "all" : "keep_storage_key");
        anchors.committing();
    }

    /** True if this device already completed the upgrade once, so an old database was put back. */
    private boolean confirmedWitness() {
        try {
            AuditAnchor.Witness known = anchors.witness();
            return known != null && known.stable != null;
        } catch (SecurityException damaged) {
            return true;
        }
    }

    /** Version 13 -> 14: new audit rows use the unambiguous length-prefixed digest. */
    private static void upgradeAuditDigestVersion(SQLiteDatabase database) {
        database.execSQL("ALTER TABLE audit ADD COLUMN digest_version INTEGER NOT NULL DEFAULT "
            + AuditChain.DIGEST_VERSION_LEGACY);
    }

    /** Version 16 -> 17: remember which apps registered as agents, so they can be reviewed and revoked. */
    private static void createAgentLinks(SQLiteDatabase database) {
        database.execSQL("CREATE TABLE IF NOT EXISTS agent_links ("
            + "identity TEXT PRIMARY KEY NOT NULL, "
            + "pkg TEXT NOT NULL, "
            + "signer TEXT NOT NULL, "
            + "first_seen INTEGER NOT NULL, "
            + "last_seen INTEGER NOT NULL)");
    }

    /** Version 14 -> 15: record where an audit row came from (local device or an archive). */
    private static void upgradeAuditOrigin(SQLiteDatabase database) {
        database.execSQL("ALTER TABLE audit ADD COLUMN origin TEXT NOT NULL DEFAULT ''");
    }

    private static AuditAnchor.State anchorRow(SQLiteDatabase database) {
        try (Cursor cursor = database.query("audit_anchor", new String[]{"length", "head", "counter", "mac"},
                null, null, null, null, null)) {
            return cursor.moveToFirst() ? new AuditAnchor.State(cursor.getLong(0), cursor.getString(1),
                cursor.getLong(2), cursor.getString(3)) : null;
        }
    }

    private static void storeAnchor(SQLiteDatabase database, AuditAnchor.State state) {
        ContentValues values = new ContentValues();
        values.put("id", 1);
        values.put("length", state.length);
        values.put("head", state.head);
        values.put("counter", state.counter);
        values.put("mac", state.mac);
        database.insertWithOnConflict("audit_anchor", null, values, SQLiteDatabase.CONFLICT_REPLACE);
    }

    private static String lastAuditHash(SQLiteDatabase database) {
        try (Cursor cursor = database.rawQuery("SELECT hash FROM audit ORDER BY rowid DESC LIMIT 1", null)) {
            return cursor.moveToFirst() ? cursor.getString(0) : AuditChain.GENESIS;
        }
    }

    private String anchorProblem(SQLiteDatabase database) {
        return anchors.problem(anchorRow(database), rowCount(database), lastAuditHash(database));
    }

    /** Throws if nothing can be recorded. For work that must not start without an audit trail. */
    void requireAuditTrail() {
        SQLiteDatabase database = getReadableDatabase();
        begin(database);
        try {
            String problem = anchorProblem(database);
            if (problem != null) throw new AuditAnchorSession.BrokenException(problem);
            database.setTransactionSuccessful();
        } finally {
            end(database);
        }
    }

    /** Version 11 -> 12: give the audit trail a hash chain and seal the existing rows. */
    private void upgradeAuditChain(SQLiteDatabase database) {
        database.execSQL("ALTER TABLE audit ADD COLUMN prev_hash TEXT NOT NULL DEFAULT ''");
        database.execSQL("ALTER TABLE audit ADD COLUMN hash TEXT NOT NULL DEFAULT ''");
        String previous = AuditChain.GENESIS;
        java.util.ArrayList<String[]> rows = new java.util.ArrayList<>();
        try (Cursor cursor = database.rawQuery(
                "SELECT id, task_id, occurred_at, event FROM audit ORDER BY rowid", null)) {
            while (cursor.moveToNext()) {
                rows.add(new String[]{cursor.getString(0), cursor.getString(1),
                    String.valueOf(cursor.getLong(2)), cursor.getString(3)});
            }
        }
        for (String[] row : rows) {
            // The next steps label these rows as version 1.
            String hash = AuditChain.digestV1(previous, row[0], row[1], Long.parseLong(row[2]), row[3]);
            ContentValues values = new ContentValues();
            values.put("prev_hash", previous);
            values.put("hash", hash);
            database.update("audit", values, "id=?", new String[]{row[0]});
            previous = hash;
        }
    }

    /**
     * The user has seen that the audit trail does not match its anchor and continues with what is
     * there. All rows stay; the new event names the reason. Never called automatically.
     */
    int rebuildAnchors() {
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            int rows = rowCount(database);
            String problem = anchorProblem(database);
            if (problem == null) return rows;
            try {
                keys.createAnchor();
            } catch (Exception error) {
                throw new IllegalStateException("The device key is unavailable", error);
            }
            storeAnchor(database, anchors.start(rows, lastAuditHash(database)));
            appendAudit(database, "system", "audit_anchors_rebuilt:" + problem, System.currentTimeMillis());
            database.setTransactionSuccessful();
            return rows;
        } finally {
            end(database);
        }
    }

    /** Verifies the whole chain and its anchor; reports the first row that does not match. */
    java.util.Map<String, Object> auditIntegrity() {
        java.util.ArrayList<AuditChain.Row> rows = new java.util.ArrayList<>();
        String problem;
        boolean accepted;
        SQLiteDatabase database = getReadableDatabase();
        begin(database);
        try {
            try (Cursor cursor = database.rawQuery(
                    "SELECT id, task_id, occurred_at, event, prev_hash, hash, digest_version, origin "
                        + "FROM audit ORDER BY rowid", null)) {
                while (cursor.moveToNext()) {
                    rows.add(new AuditChain.Row(cursor.getString(0), cursor.getString(1), cursor.getLong(2),
                        cursor.getString(3), cursor.getString(4), cursor.getString(5), cursor.getInt(6),
                        cursor.getString(7)));
                }
            }
            problem = anchorProblem(database);
            // The digest of an old row does not cover its origin, so that column cannot hide the notice.
            try (Cursor cursor = database.rawQuery("SELECT 1 FROM audit WHERE (origin<>'imported' OR digest_version<"
                    + AuditChain.DIGEST_VERSION_ORIGIN + ") AND (event LIKE "
                    + "'audit_anchors_rebuilt:%' OR event LIKE 'audit_anchor_migrated:unverified:%' "
                    + "OR event='audit_history_missing') LIMIT 1", null)) {
                accepted = cursor.moveToFirst();
            }
            database.setTransactionSuccessful();
        } finally {
            end(database);
        }
        int broken = AuditChain.firstBrokenIndex(rows);
        java.util.Map<String, Object> report = new java.util.LinkedHashMap<>();
        report.put("checked", rows.size());
        report.put("brokenAt", broken);
        report.put("anchorProblem", problem);
        report.put("reconcilable", problem != null);
        // The trail starts over somewhere: what came before that point is not proven.
        report.put("anchorBaselineRebuilt", accepted);
        report.put("ok", broken < 0 && problem == null);
        return report;
    }

    private void upgradeExternalOutcomes(SQLiteDatabase database) {
        ArrayList<Task> historical = new ArrayList<>();
        try (Cursor cursor = database.query("tasks", new String[]{"id", "created_at", "updated_at", "status", "sealed_payload",
                "job_id", "execution_version", "execution_step"}, "status=?", new String[]{COMPLETED}, null, null, null)) {
            while (cursor.moveToNext()) {
                try {
                    historical.add(taskFromCursor(cursor));
                } catch (Exception error) {
                    if (!RowMigration.isDamaged(error)) throw error;
                }
            }
        } catch (Exception error) { throw new IllegalStateException("Could not read historical task outcomes", error); }
        for (Task task : historical) {
            int index = firstUnverifiedAction(task.plan);
            if (index < 0) continue;
            try {
                ExecutionPlan plan = task.plan.withStepUpdated(index, unknownStep(task.plan.steps.get(index)), index);
                persistPlan(database, task, plan, OUTCOME_UNKNOWN, "historical_external_outcome_unknown:step_" + (index + 1));
                ContentValues values = new ContentValues();
                values.put("execution_step", index);
                database.update("tasks", values, "id=?", new String[]{task.id});
            } catch (Exception error) { throw new IllegalStateException("Could not preserve historical action outcome", error); }
        }
    }

    private static int firstUnverifiedAction(ExecutionPlan plan) {
        if (plan != null) {
            for (int index = 0; index < plan.totalSteps(); index++) {
                ExecutionPlan.Step step = plan.steps.get(index);
                if (step.isExternalAction() && !ExternalAction.hasVerifiedEffect(step)) return index;
            }
        }
        return -1;
    }

    private static ExecutionPlan.Step unknownStep(ExecutionPlan.Step step) {
        String observation = step.observation;
        try {
            JSONObject payload = new JSONObject(observation);
            payload.put("previousStatus", payload.optString("status", ""));
            payload.put("status", "outcome_unknown").put("verification", "none");
            observation = payload.toString();
        } catch (Exception ignored) { /* Preserve non-JSON historical observations. */ }
        return step.withStatusAndObservation(ExecutionPlan.STEP_UNKNOWN, observation, step.executedAt);
    }

    private void upgradeMemoryProvenance(SQLiteDatabase database) {
        ArrayList<Object[]> rows = new ArrayList<>();
        try (Cursor cursor = database.query("memories", new String[]{"id", "sealed_payload"},
                null, null, null, null, null)) {
            while (cursor.moveToNext()) {
                rows.add(new Object[]{cursor.getString(0), cursor.getBlob(1)});
            }
        }
        for (Object[] row : rows) {
            String id = (String) row[0];
            byte[] sealed = (byte[]) row[1];
            try {
                Memory memory = memoryFromPayload(id, MEMORY_FACT, 0, 0, unseal(memoryPlace(id), sealed));
                byte[] payload = memoryPayload(memory.content, memory.source, memory.sourceReference);
                ContentValues values = new ContentValues();
                values.put("sealed_payload", seal(memoryPlace(id), payload));
                database.update("memories", values, "id=?", new String[]{id});
            } catch (Exception error) {
                if (RowMigration.isDamaged(error)) continue;
                throw new IllegalStateException("Could not preserve encrypted memory provenance", error);
            }
        }
    }

    private void upgradeTasksForExecutor(SQLiteDatabase database) {
        database.execSQL("ALTER TABLE tasks ADD COLUMN job_id INTEGER NOT NULL DEFAULT 0");
        database.execSQL("ALTER TABLE tasks ADD COLUMN execution_version INTEGER NOT NULL DEFAULT 0");
        database.execSQL("ALTER TABLE tasks ADD COLUMN execution_step INTEGER NOT NULL DEFAULT 0");

        ArrayList<String> taskIds = new ArrayList<>();
        ArrayList<String> activeTaskIds = new ArrayList<>();
        try (Cursor cursor = database.query("tasks", new String[]{"id", "status"}, null, null, null, null, null)) {
            while (cursor.moveToNext()) {
                taskIds.add(cursor.getString(0));
                if (ACTIVE.equals(cursor.getString(1))) activeTaskIds.add(cursor.getString(0));
            }
        }
        Set<Integer> jobIds = new HashSet<>();
        for (String taskId : taskIds) {
            int jobId = allocateJobId(taskId, jobIds);
            ContentValues values = new ContentValues();
            values.put("job_id", jobId);
            database.update("tasks", values, "id=?", new String[]{taskId});
        }
        long now = System.currentTimeMillis();
        for (String taskId : activeTaskIds) {
            ContentValues values = new ContentValues();
            values.put("status", QUEUED);
            values.put("updated_at", now);
            database.update("tasks", values, "id=?", new String[]{taskId});
            appendAudit(database, taskId, "legacy_active_requeued_for_executor", now);
        }
        database.execSQL("CREATE UNIQUE INDEX tasks_job_id_unique ON tasks(job_id)");
    }

    @Override
    public void onDowngrade(SQLiteDatabase database, int oldVersion, int newVersion) {
        throw new IllegalStateException("Agent OS database downgrade is not supported");
    }

    Task createTask(String title) throws Exception {
        String normalized = title == null ? "" : title.trim();
        if (normalized.isEmpty()) throw new IllegalArgumentException("Enter a task description");
        if (normalized.length() > 2000) throw new IllegalArgumentException("Task descriptions are limited to 2000 characters");

        long now = System.currentTimeMillis();
        String id = UUID.randomUUID().toString();
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            int jobId = allocateJobId(database, id);
            JSONObject payload = new JSONObject().put("title", normalized)
                .put("checkpointNote", "").put("result", "");
            byte[] sealed = seal(taskPlace(id), payload.toString().getBytes(StandardCharsets.UTF_8));
            ContentValues values = new ContentValues();
            values.put("id", id);
            values.put("created_at", now);
            values.put("updated_at", now);
            values.put("status", QUEUED);
            values.put("job_id", jobId);
            values.put("execution_version", CURRENT_EXECUTION_VERSION);
            values.put("execution_step", 0);
            values.put("sealed_payload", sealed);
            database.insertOrThrow("tasks", null, values);
            appendAudit(database, id, "task_created", now);
            database.setTransactionSuccessful();
            return new Task(id, normalized, QUEUED, now, now, jobId,
                CURRENT_EXECUTION_VERSION, 0, "", "");
        } finally {
            end(database);
        }
    }

    List<Task> listTasks() throws Exception {
        ArrayList<Task> tasks = new ArrayList<>();
        skippedUndecryptable = 0;
        try (Cursor cursor = getReadableDatabase().query(
                "tasks", new String[]{"id", "created_at", "updated_at", "status", "sealed_payload",
                    "job_id", "execution_version", "execution_step"},
                null, null, null, null, "updated_at DESC")) {
            while (cursor.moveToNext()) {
                try {
                    tasks.add(taskFromCursor(cursor));
                } catch (Exception unreadable) {
                    // One unreadable payload (lost Keystore key, half-migrated database) used to
                    // hide the whole list; keep the rest and report the count.
                    skippedUndecryptable++;
                    android.util.Log.w("AgentStore", "Skipping an unreadable task row");
                }
            }
        }
        return tasks;
    }

    /** Rows the last list/export call could not decrypt; surfaced in diagnostics. */
    int skippedUndecryptable;

    Task getTask(String taskId) throws Exception {
        try (Cursor cursor = getReadableDatabase().query(
                "tasks", new String[]{"id", "created_at", "updated_at", "status", "sealed_payload",
                    "job_id", "execution_version", "execution_step"},
                "id=?", new String[]{taskId}, null, null, null)) {
            return cursor.moveToFirst() ? taskFromCursor(cursor) : null;
        }
    }

    private Task taskFromCursor(Cursor cursor) throws Exception {
        return taskFromPayload(cursor, cursor.getLong(2), unseal(taskPlace(cursor.getString(0)), cursor.getBlob(4)));
    }

    private static Task taskFromPayload(Cursor cursor, long updatedAt, byte[] plaintext) throws org.json.JSONException {
        JSONObject payload = new JSONObject(new String(plaintext, StandardCharsets.UTF_8));
        ExecutionPlan plan = payload.has("plan") ? ExecutionPlan.fromJson(payload.getJSONObject("plan")) : null;
        return new Task(cursor.getString(0), payload.getString("title"), cursor.getString(3), cursor.getLong(1), updatedAt,
            cursor.getInt(5), cursor.getInt(6), cursor.getInt(7), payload.optString("checkpointNote", ""),
            payload.optString("result", ""), plan);
    }

    void transition(String taskId, String targetStatus) throws Exception {
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            String currentStatus = null;
            int executionVersion = 0;
            try (Cursor cursor = database.query("tasks", new String[]{"status", "execution_version", "sealed_payload"}, "id=?",
                    new String[]{taskId}, null, null, null)) {
                if (cursor.moveToFirst()) {
                    currentStatus = cursor.getString(0);
                    executionVersion = cursor.getInt(1);
                }
            }
            if (currentStatus == null) throw new IllegalArgumentException("Task no longer exists");
            if (!isAllowedTransition(currentStatus, targetStatus))
                throw new IllegalStateException("This task cannot move from " + currentStatus + " to " + targetStatus);

            long now = System.currentTimeMillis();
            ContentValues values = new ContentValues();
            values.put("status", targetStatus);
            values.put("updated_at", now);
            Task current = getTask(taskId);
            if (ACTIVE.equals(targetStatus) && TaskContext.isDocument(current.plan) && current.plan.steps.isEmpty())
                throw new IllegalStateException("Review the document workflow before execution");
            if (current.plan != null && current.executionStep < current.plan.totalSteps()) {
                ExecutionPlan.Step step = current.plan.steps.get(current.executionStep);
                if (ACTIVE.equals(targetStatus) && step.isExternalAction()
                        && (ExecutionPlan.STEP_DRAFT_READY.equals(step.status)
                            || ExecutionPlan.STEP_HANDED_OFF.equals(step.status)
                            || ExecutionPlan.STEP_UNKNOWN.equals(step.status)))
                    throw new IllegalStateException("Review the external action; it cannot be replayed by resume");
                if (CANCELLED.equals(targetStatus) && step.isExternalAction()) {
                    boolean dispatched = ExecutionPlan.STEP_HANDED_OFF.equals(step.status);
                    String observation = step.observation;
                    if (dispatched && DocumentAction.CAPABILITY.equals(step.capability))
                        observation = new JSONObject(observation).put("trackingStopped", true).toString();
                    JSONObject payload = taskPayload(database, taskId);
                    ExecutionPlan updated = current.plan.withStepUpdated(current.executionStep,
                        step.withStatusAndObservation(dispatched ? ExecutionPlan.STEP_UNKNOWN : ExecutionPlan.STEP_CANCELLED,
                            observation, now), current.executionStep);
                    payload.put("plan", updated.toJson());
                    values.put("sealed_payload", seal(taskPlace(taskId), payload.toString().getBytes(StandardCharsets.UTF_8)));
                    if (dispatched) values.put("status", OUTCOME_UNKNOWN);
                }
            }
            if (ACTIVE.equals(targetStatus) && executionVersion == 0) {
                byte[] sealed = null;
                try (Cursor cursor = database.query("tasks", new String[]{"sealed_payload"}, "id=?",
                        new String[]{taskId}, null, null, null)) {
                    if (cursor.moveToFirst()) sealed = cursor.getBlob(0);
                }
                if (sealed == null) throw new IllegalArgumentException("Task no longer exists");
                JSONObject payload = new JSONObject(new String(unseal(taskPlace(taskId), sealed), StandardCharsets.UTF_8));
                payload.put("checkpointNote", "").put("result", "");
                payload.remove("plan");
                values.put("sealed_payload", seal(taskPlace(taskId), payload.toString().getBytes(StandardCharsets.UTF_8)));
                values.put("execution_version", CURRENT_EXECUTION_VERSION);
                values.put("execution_step", 0);
            }
            database.update("tasks", values, "id=?", new String[]{taskId});
            appendAudit(database, taskId, "status_" + values.getAsString("status"), now);
            database.setTransactionSuccessful();
        } finally {
            end(database);
        }
    }

    void recordStepStarted(String taskId, int step) {
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            requireActiveStep(database, taskId, step);
            appendAudit(database, taskId, "executor_step_" + (step + 1) + "_started", System.currentTimeMillis());
            database.setTransactionSuccessful();
        } finally {
            end(database);
        }
    }

    void savePlan(String taskId, ExecutionPlan plan) throws Exception {
        if (plan == null) throw new IllegalArgumentException("Plan cannot be null");
        if (plan.totalSteps() > MAX_DYNAMIC_STEPS)
            throw new IllegalArgumentException("Execution plans are limited to " + MAX_DYNAMIC_STEPS + " steps");
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            JSONObject payload = taskPayload(database, taskId);
            if (plan.context.isEmpty() && payload.has("plan")) {
                ExecutionPlan previous = ExecutionPlan.fromJson(payload.getJSONObject("plan"));
                plan = plan.withContext(previous.context);
            }
            payload.put("plan", plan.toJson());
            ContentValues values = new ContentValues();
            values.put("updated_at", System.currentTimeMillis());
            values.put("sealed_payload", seal(taskPlace(taskId), payload.toString().getBytes(StandardCharsets.UTF_8)));
            database.update("tasks", values, "id=?", new String[]{taskId});
            appendAudit(database, taskId, "plan_generated:" + plan.totalSteps(), System.currentTimeMillis());
            database.setTransactionSuccessful();
        } finally {
            end(database);
        }
    }

    void saveStepCheckpoint(String taskId, int stepIndex, String observation) throws Exception {
        if (observation == null) observation = "";
        if (observation.length() > 12000)
            throw new IllegalArgumentException("Step observation exceeded size limit");
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            requireActiveStep(database, taskId, stepIndex);
            JSONObject payload = taskPayload(database, taskId);
            ExecutionPlan plan = payload.has("plan") ? ExecutionPlan.fromJson(payload.getJSONObject("plan")) : null;
            if (plan != null && stepIndex < plan.totalSteps()) {
                ExecutionPlan.Step current = plan.steps.get(stepIndex);
                if (current.isExternalAction())
                    throw new IllegalStateException("An external action draft is not a completed effect");
                long now = System.currentTimeMillis();
                ExecutionPlan.Step updated = current.withStatusAndObservation(ExecutionPlan.STEP_DONE, observation, now);
                plan = plan.withStepUpdated(stepIndex, updated, stepIndex + 1);
                payload.put("plan", plan.toJson());
                if (stepIndex == 0 && CapabilityBroker.DEMO_NOTE_CAPABILITY.equals(current.capability)) {
                    payload.put("checkpointNote", observation);
                }
            } else {
                payload.put("checkpointNote", observation);
            }
            ContentValues values = new ContentValues();
            values.put("execution_step", stepIndex + 1);
            values.put("updated_at", System.currentTimeMillis());
            values.put("sealed_payload", seal(taskPlace(taskId), payload.toString().getBytes(StandardCharsets.UTF_8)));
            database.update("tasks", values, "id=?", new String[]{taskId});
            appendAudit(database, taskId, "executor_step_" + (stepIndex + 1) + "_saved", System.currentTimeMillis());
            database.setTransactionSuccessful();
        } finally {
            end(database);
        }
    }

    void saveReviewedPlan(String taskId, ExecutionPlan plan, String expectedContextFingerprint) throws Exception {
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            Task task = getTask(taskId);
            if (task == null || !QUEUED.equals(task.status) || !expectedContextFingerprint.equals(TaskContext.fingerprint(task)))
                throw new SecurityException("Task or context changed before the reviewed plan was saved");
            savePlan(taskId, plan);
            database.setTransactionSuccessful();
        } finally { end(database); }
    }

    void prepareExternalDraft(String taskId, int stepIndex, String draft) throws Exception {
        if (draft == null || draft.length() > 128000) throw new IllegalArgumentException("Invalid action draft");
        new JSONObject(draft).getString("draftId");
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            requireActiveStep(database, taskId, stepIndex);
            Task task = getTask(taskId);
            ExecutionPlan.Step step = task.plan.steps.get(stepIndex);
            if (!DocumentAction.CAPABILITY.equals(step.capability) && !LocalShareProvider.CAPABILITY.equals(step.capability)
                    && draft.length() > 12000) throw new IllegalArgumentException("Invalid action draft");
            if (!step.isExternalAction() || ExecutionPlan.STEP_DRAFT_READY.equals(step.status)
                    || ExecutionPlan.STEP_HANDED_OFF.equals(step.status) || ExecutionPlan.STEP_UNKNOWN.equals(step.status))
                throw new IllegalStateException("External draft already prepared or dispatched");
            persistPlan(database, task, task.plan.withStepUpdated(stepIndex,
                step.withStatusAndObservation(ExecutionPlan.STEP_DRAFT_READY, draft, System.currentTimeMillis()), stepIndex),
                WAITING_FOR_USER, "action_draft_ready:step_" + (stepIndex + 1));
            database.setTransactionSuccessful();
        } finally { end(database); }
    }

    String claimExternalAction(String taskId, int stepIndex, String draftId, JSONObject draft) throws Exception {
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            Task task = getTask(taskId);
            if (task == null || !WAITING_FOR_USER.equals(task.status) || task.executionStep != stepIndex
                    || task.plan == null || stepIndex >= task.plan.totalSteps())
                throw new IllegalStateException("This action is no longer awaiting confirmation");
            ExecutionPlan.Step step = task.plan.steps.get(stepIndex);
            if (!step.isExternalAction() || !ExecutionPlan.STEP_DRAFT_READY.equals(step.status)
                    || !draftId.equals(new JSONObject(step.observation).getString("draftId")))
                throw new IllegalStateException("Stale or already dispatched action");
            ExternalAction.intent(step.capability, draft);
            String attempt = UUID.randomUUID().toString();
            draft.put("draftId", draftId).put("attemptId", attempt).put("status", "handed_off");
            if (DocumentAction.CAPABILITY.equals(step.capability)) {
                draft.put("phase", "picking").put("taskId", taskId)
                    .put("sha256", DocumentAction.sha256(draft.getString("content").getBytes(StandardCharsets.UTF_8)));
                draft.remove("uri");
            }
            int draftLimit = DocumentAction.CAPABILITY.equals(step.capability) || LocalShareProvider.CAPABILITY.equals(step.capability)
                ? 128000 : 12000;
            if (draft.toString().length() > draftLimit) throw new IllegalArgumentException("Action draft is too large");
            persistPlan(database, task, task.plan.withStepUpdated(stepIndex,
                step.withStatusAndObservation(ExecutionPlan.STEP_HANDED_OFF, draft.toString(), System.currentTimeMillis()), stepIndex),
                WAITING_FOR_USER, "action_handed_off:step_" + (stepIndex + 1) + ":attempt_" + attempt);
            database.setTransactionSuccessful();
            return attempt;
        } finally { end(database); }
    }

    boolean recordExternalOutcome(String taskId, int stepIndex, String attempt, boolean launchFailed, String reason) throws Exception {
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            Task task = getTask(taskId);
            if (task == null || task.plan == null || task.executionStep != stepIndex
                    || stepIndex >= task.plan.totalSteps()) return false;
            ExecutionPlan.Step step = task.plan.steps.get(stepIndex);
            if (!ExecutionPlan.STEP_HANDED_OFF.equals(step.status)) return false;
            JSONObject observation = new JSONObject(step.observation);
            if (!attempt.equals(observation.optString("attemptId"))) return false;
            observation.put("status", launchFailed ? "launch_failed" : "outcome_unknown");
            observation.put("verification", "none");
            String state = launchFailed ? ExecutionPlan.STEP_FAILED : ExecutionPlan.STEP_UNKNOWN;
            persistPlan(database, task, task.plan.withStepUpdated(stepIndex,
                step.withStatusAndObservation(state, observation.toString(), System.currentTimeMillis()), stepIndex),
                launchFailed ? FAILED : OUTCOME_UNKNOWN,
                "action_" + state + ":step_" + (stepIndex + 1) + ":" + reason);
            database.setTransactionSuccessful();
            return true;
        } finally { end(database); }
    }

    int recoverExternalActions() throws Exception {
        int recovered = 0;
        for (Task task : listTasks()) {
            if (task.plan == null || task.executionStep >= task.plan.totalSteps()) continue;
            ExecutionPlan.Step step = task.plan.steps.get(task.executionStep);
            if (ExecutionPlan.STEP_HANDED_OFF.equals(step.status)
                    && recordExternalOutcome(task.id, task.executionStep,
                        new JSONObject(step.observation).getString("attemptId"), false, "recovered_without_receipt")) recovered++;
        }
        return recovered;
    }

    Task createDocumentTask(String goal, String content, org.json.JSONArray sources) throws Exception {
        JSONObject draft = DocumentAction.draft(content, sources);
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            Task task = createTask(goal);
            ExecutionPlan.Step step = new ExecutionPlan.Step(0, "保存 Markdown 并读回核验", DocumentAction.CAPABILITY,
                DocumentAction.SCOPE, "", ExecutionPlan.STEP_PENDING, "", 0);
            savePlan(task.id, new ExecutionPlan(task.id, task.title, java.util.Collections.singletonList(step),
                System.currentTimeMillis(), 0));
            transition(task.id, ACTIVE);
            prepareExternalDraft(task.id, 0, draft.toString());
            database.setTransactionSuccessful();
            return getTask(task.id);
        } finally { end(database); }
    }

    Task createCalendarFollowup(String parentId) throws Exception {
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            Task parent = requireDocument(parentId);
            if (!DocumentAction.locallyVerified(parent))
                throw new IllegalStateException("Verify the document on this device first");
            for (Task existing : listTasks()) {
                if (existing.plan == null || existing.plan.context.isEmpty()) continue;
                JSONObject link = new JSONObject(existing.plan.context).optJSONObject("workflowLink");
                if (link != null && "document_to_calendar".equals(link.optString("kind"))
                        && parentId.equals(link.optString("parentTaskId"))) {
                    if (CANCELLED.equals(existing.status) && existing.plan.totalSteps() == 1) {
                        ExecutionPlan.Step step = existing.plan.steps.get(0);
                        if (ExecutionPlan.STEP_CANCELLED.equals(step.status)
                                && new JSONObject(step.observation).optString("attemptId").isEmpty()) continue;
                    }
                    database.setTransactionSuccessful();
                    return existing;
                }
            }
            String hash = new JSONObject(parent.plan.steps.get(0).observation).getString("sha256");
            JSONObject context = new JSONObject(TaskContext.selected(java.util.Collections.emptyList(), true));
            context.put("workflowLink", new JSONObject().put("kind", "document_to_calendar")
                .put("parentTaskId", parentId).put("parentSha256", hash));
            Task child = createTask(parent.title);
            ExecutionPlan.Step step = new ExecutionPlan.Step(0, "创建日历草稿", LocalCalendarProvider.CAPABILITY,
                LocalCalendarProvider.SCOPE, "", ExecutionPlan.STEP_PENDING, "", 0);
            savePlan(child.id, new ExecutionPlan(child.id, child.title, java.util.Collections.singletonList(step),
                System.currentTimeMillis(), 0).withContext(context.toString()));
            transition(child.id, ACTIVE);
            Task active = getTask(child.id);
            prepareExternalDraft(child.id, 0, ExternalAction.prepare(active, active.plan.steps.get(0)).toString());
            database.setTransactionSuccessful();
            return getTask(child.id);
        } finally { end(database); }
    }

    Task createShareFollowup(String parentId, String content, String expectedUri) throws Exception {
        DocumentAction.validateContent(content);
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            Task parent = requireDocument(parentId);
            if (!DocumentAction.locallyVerified(parent)) throw new IllegalStateException("Verify the document on this device first");
            JSONObject receipt = new JSONObject(parent.plan.steps.get(0).observation);
            JSONObject parentContext = parent.plan.context.isEmpty() ? null : new JSONObject(parent.plan.context);
            JSONObject workflow = parentContext == null ? null : parentContext.optJSONObject("workflow");
            JSONObject guard = workflow == null ? null : workflow.optJSONObject("guard");
            if (guard != null && !WorkflowTemplate.guardAllows(guard, content.getBytes(StandardCharsets.UTF_8).length))
                throw new IllegalStateException("Workflow guard stopped the run: verified content exceeds the limit");
            String hash = DocumentAction.sha256(content.getBytes(StandardCharsets.UTF_8));
            if (!expectedUri.equals(receipt.optString("uri")) || !hash.equals(receipt.optString("sha256")))
                throw new IllegalStateException("The document changed during review");
            for (Task existing : listTasks()) {
                if (existing.plan == null || existing.plan.context.isEmpty()) continue;
                JSONObject link = new JSONObject(existing.plan.context).optJSONObject("workflowLink");
                if (link == null || !"document_to_share".equals(link.optString("kind")) || !parentId.equals(link.optString("parentTaskId"))) continue;
                if (CANCELLED.equals(existing.status) && existing.plan.totalSteps() == 1) {
                    ExecutionPlan.Step step = existing.plan.steps.get(0);
                    if (ExecutionPlan.STEP_CANCELLED.equals(step.status) && new JSONObject(step.observation).optString("attemptId").isEmpty()) continue;
                }
                database.setTransactionSuccessful();
                return existing;
            }
            JSONObject context = new JSONObject(TaskContext.selected(java.util.Collections.emptyList(), true));
            context.put("workflowLink", new JSONObject().put("kind", "document_to_share").put("parentTaskId", parentId).put("parentSha256", hash));
            Task child = createTask(parent.title);
            ExecutionPlan.Step step = new ExecutionPlan.Step(0, "审核分享草稿", LocalShareProvider.CAPABILITY,
                LocalShareProvider.SCOPE, "", ExecutionPlan.STEP_PENDING, "", 0);
            savePlan(child.id, new ExecutionPlan(child.id, child.title, java.util.Collections.singletonList(step),
                System.currentTimeMillis(), 0).withContext(context.toString()));
            transition(child.id, ACTIVE);
            JSONObject draft = new JSONObject().put("provider", "system.share").put("status", "ready_for_sharing")
                .put("subject", parent.title).put("content", content).put("draftId", UUID.randomUUID().toString());
            prepareExternalDraft(child.id, 0, draft.toString());
            database.setTransactionSuccessful();
            return getTask(child.id);
        } finally { end(database); }
    }

    Task prepareReviewedDocument(String taskId, String content, String expectedFingerprint, String requestSha256) throws Exception {
        return prepareReviewedDocument(taskId, content, expectedFingerprint, requestSha256,
            requestSha256.isEmpty() ? "local_template" : "model");
    }

    Task prepareLocalModelDocument(String taskId, String content, String expectedFingerprint) throws Exception {
        return prepareReviewedDocument(taskId, content, expectedFingerprint, "", "on_device_model");
    }

    private Task prepareReviewedDocument(String taskId, String content, String expectedFingerprint,
                                         String requestSha256, String origin) throws Exception {
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            Task task = getTask(taskId);
            if (task == null || !QUEUED.equals(task.status) || !expectedFingerprint.equals(TaskContext.fingerprint(task)))
                throw new SecurityException("Task changed while its document was being prepared");
            if ("on_device_model".equals(origin) && (!TaskContext.isDocument(task.plan) || !TaskContext.localOnly(task.plan)))
                throw new SecurityException("On-device drafts require a local-only document task");
            org.json.JSONArray sources = new org.json.JSONArray();
            for (Memory memory : TaskContext.memories(task.plan))
                sources.put(new JSONObject().put("id", memory.id).put("kind", memory.kind).put("source", memory.source)
                    .put("sourceReference", memory.sourceReference).put("updatedAt", memory.updatedAt));
            JSONObject draft = DocumentAction.draft(content, sources).put("draftOrigin", origin);
            if (!requestSha256.isEmpty()) draft.put("requestSha256", requestSha256);
            ExecutionPlan.Step step = new ExecutionPlan.Step(0, "保存 Markdown 并读回核验", DocumentAction.CAPABILITY,
                DocumentAction.SCOPE, "", ExecutionPlan.STEP_PENDING, "", 0);
            savePlan(taskId, new ExecutionPlan(taskId, task.title, java.util.Collections.singletonList(step),
                System.currentTimeMillis(), 0).withContext(task.plan.context));
            transition(taskId, ACTIVE);
            prepareExternalDraft(taskId, 0, draft.toString());
            database.setTransactionSuccessful();
            return getTask(taskId);
        } finally { end(database); }
    }

    private Task requireDocument(String taskId) throws Exception {
        Task task = getTask(taskId);
        if (task == null || task.plan == null || task.plan.totalSteps() != 1
                || !DocumentAction.CAPABILITY.equals(task.plan.steps.get(0).capability))
            throw new IllegalStateException("This is not a document task");
        return task;
    }

    void bindDocumentTarget(String taskId, String attempt, String uri) throws Exception {
        DocumentAction.contentUri(uri);
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            Task task = requireDocument(taskId);
            ExecutionPlan.Step step = task.plan.steps.get(0);
            JSONObject value = new JSONObject(step.observation);
            if (!WAITING_FOR_USER.equals(task.status) || !ExecutionPlan.STEP_HANDED_OFF.equals(step.status)
                    || !attempt.equals(value.optString("attemptId")) || !"picking".equals(value.optString("phase")))
                throw new IllegalStateException("The file selection is stale or already consumed");
            value.put("uri", uri).put("phase", "target_ready").put("localAccess", true).put("verificationId", attempt);
            persistPlan(database, task, task.plan.withStepUpdated(0,
                step.withStatusAndObservation(ExecutionPlan.STEP_HANDED_OFF, value.toString(), System.currentTimeMillis()), 0),
                WAITING_FOR_USER, "document_target_selected");
            database.setTransactionSuccessful();
        } finally { end(database); }
    }

    JSONObject claimDocumentWrite(String taskId) throws Exception {
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            Task task = requireDocument(taskId);
            ExecutionPlan.Step step = task.plan.steps.get(0);
            JSONObject value = new JSONObject(step.observation);
            if (!WAITING_FOR_USER.equals(task.status) || !ExecutionPlan.STEP_HANDED_OFF.equals(step.status)
                    || !"target_ready".equals(value.optString("phase")) || !value.optBoolean("localAccess"))
                throw new IllegalStateException("Document write is not authorized or was already claimed");
            DocumentAction.contentUri(value.getString("uri"));
            value.put("phase", "writing");
            persistPlan(database, task, task.plan.withStepUpdated(0,
                step.withStatusAndObservation(ExecutionPlan.STEP_HANDED_OFF, value.toString(), System.currentTimeMillis()), 0),
                WAITING_FOR_USER, "document_write_claimed:attempt_" + value.getString("attemptId"));
            database.setTransactionSuccessful();
            return value;
        } finally { end(database); }
    }

    void selectDocumentForVerification(String taskId, String uri) throws Exception {
        DocumentAction.contentUri(uri);
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            Task task = requireDocument(taskId);
            ExecutionPlan.Step step = task.plan.steps.get(0);
            JSONObject value = new JSONObject(step.observation);
            if ((!OUTCOME_UNKNOWN.equals(task.status) && !COMPLETED.equals(task.status))
                    || value.optString("attemptId").isEmpty())
                throw new IllegalStateException("No dispatched document exists to verify");
            value.put("uri", uri).put("phase", "verify_only").put("localAccess", true).put("trackingStopped", false)
                .put("verificationId", UUID.randomUUID().toString());
            persistPlan(database, task, task.plan.withStepUpdated(0,
                step.withStatusAndObservation(ExecutionPlan.STEP_UNKNOWN, value.toString(), System.currentTimeMillis()), 0),
                OUTCOME_UNKNOWN, "document_read_access_selected");
            ContentValues checkpoint = new ContentValues();
            checkpoint.put("execution_step", 0);
            database.update("tasks", checkpoint, "id=?", new String[]{taskId});
            database.setTransactionSuccessful();
        } finally { end(database); }
    }

    void completeDocumentVerification(String taskId, String attempt, String verificationId, String uri, String hash, int size) throws Exception {
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            Task task = requireDocument(taskId);
            ExecutionPlan.Step step = task.plan.steps.get(0);
            JSONObject value = new JSONObject(step.observation);
            boolean currentRead = attempt.equals(value.optString("attemptId"))
                && verificationId.equals(value.optString("verificationId", attempt)) && uri.equals(value.optString("uri"));
            if (currentRead && COMPLETED.equals(task.status) && DocumentAction.hasReceipt(value)
                    && hash.equals(value.optString("sha256")) && size == value.optInt("byteCount")) return;
            if ((!WAITING_FOR_USER.equals(task.status) && !OUTCOME_UNKNOWN.equals(task.status))
                    || !currentRead
                    || !value.optBoolean("localAccess") || value.optBoolean("trackingStopped")
                    || (!"writing".equals(value.optString("phase")) && !"verify_only".equals(value.optString("phase"))))
                throw new IllegalStateException("This readback does not match a current document attempt");
            byte[] expected = value.getString("content").getBytes(StandardCharsets.UTF_8);
            if (size != expected.length || !hash.equals(DocumentAction.sha256(expected)))
                throw new IllegalStateException("Document readback does not match the approved content");
            long now = System.currentTimeMillis();
            value.put("status", "verify_only".equals(value.optString("phase")) ? "verified_existing" : "created")
                .put("phase", "verified").put("verification", "document_readback").put("sha256", hash)
                .put("byteCount", size).put("verifiedAt", now).put("receiptOrigin", "this_installation");
            persistPlan(database, task, task.plan.withStepUpdated(0,
                step.withStatusAndObservation(ExecutionPlan.STEP_DONE, value.toString(), now), 1), COMPLETED,
                "document_readback_verified:hmac_" + auditMac("document_readback", hash));
            JSONObject payload = taskPayload(database, taskId);
            payload.put("result", "Markdown 读回核验一致 / Markdown readback matched\nSHA-256: " + hash);
            ContentValues completed = new ContentValues();
            completed.put("execution_step", 1);
            completed.put("sealed_payload", seal(taskPlace(taskId), payload.toString().getBytes(StandardCharsets.UTF_8)));
            database.update("tasks", completed, "id=?", new String[]{taskId});
            appendAudit(database, taskId, "task_succeeded", now);
            database.setTransactionSuccessful();
        } finally { end(database); }
    }

    void documentOutcomeUnknown(String taskId, String attempt, String verificationId, String reason) throws Exception {
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            Task task = requireDocument(taskId);
            ExecutionPlan.Step step = task.plan.steps.get(0);
            JSONObject value = new JSONObject(step.observation);
            if (!attempt.equals(value.optString("attemptId")) || !verificationId.equals(value.optString("verificationId", attempt))
                    || CANCELLED.equals(task.status)) return;
            if (OUTCOME_UNKNOWN.equals(task.status) && "none".equals(value.optString("verification"))) return;
            value.put("status", "outcome_unknown").put("verification", "none");
            persistPlan(database, task, task.plan.withStepUpdated(0,
                step.withStatusAndObservation(ExecutionPlan.STEP_UNKNOWN, value.toString(), System.currentTimeMillis()), 0),
                OUTCOME_UNKNOWN, "document_outcome_unknown:" + reason);
            ContentValues checkpoint = new ContentValues();
            checkpoint.put("execution_step", 0);
            database.update("tasks", checkpoint, "id=?", new String[]{taskId});
            database.setTransactionSuccessful();
        } finally { end(database); }
    }

    void cancelDocumentPicker(String taskId, String attempt) throws Exception {
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            Task task = requireDocument(taskId);
            ExecutionPlan.Step step = task.plan.steps.get(0);
            JSONObject value = new JSONObject(step.observation);
            if (!ExecutionPlan.STEP_HANDED_OFF.equals(step.status) || !attempt.equals(value.optString("attemptId"))
                    || !"picking".equals(value.optString("phase")) || value.has("uri"))
                throw new IllegalStateException("The file picker is no longer pending");
            value.put("status", "cancelled");
            persistPlan(database, task, task.plan.withStepUpdated(0,
                step.withStatusAndObservation(ExecutionPlan.STEP_CANCELLED, value.toString(), System.currentTimeMillis()), 0),
                CANCELLED, "document_picker_cancelled");
            database.setTransactionSuccessful();
        } finally { end(database); }
    }

    int reviewMemoryCandidates(String taskId, boolean accept) throws Exception {
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            Task task = getTask(taskId);
            if (task == null || !COMPLETED.equals(task.status) || task.plan == null
                    || !"pending".equals(task.plan.memoryReview)) return 0;
            List<MemoryConsolidator.ConsolidatedItem> candidates = MemoryConsolidator.extractItems(task);
            int saved = 0;
            for (int index = 0; index < candidates.size(); index++)
                saved += reviewMemoryCandidate(taskId, index, accept, candidates.get(index).content);
            database.setTransactionSuccessful();
            return saved;
        } finally { end(database); }
    }

    int reviewMemoryCandidate(String taskId, int index, boolean accept, String editedContent) throws Exception {
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            Task task = getTask(taskId);
            if (task == null || !COMPLETED.equals(task.status) || task.plan == null
                    || !"pending".equals(task.plan.memoryReview)) return 0;
            List<MemoryConsolidator.ConsolidatedItem> candidates = MemoryConsolidator.extractItems(task);
            if (index < 0 || index >= candidates.size()) throw new IllegalArgumentException("Candidate no longer exists");
            JSONObject decisions = new JSONObject(task.plan.memoryDecisions);
            String key = String.valueOf(index);
            if (decisions.has(key)) return 0;
            String content = editedContent == null ? "" : editedContent.trim();
            if (accept && (content.isEmpty() || content.length() > 10000))
                throw new IllegalArgumentException("Confirmed memory must contain 1–10000 characters");
            JSONObject choice = new JSONObject().put("decision", accept ? "accepted" : "dismissed")
                .put("kind", candidates.get(index).kind).put("reviewedAt", System.currentTimeMillis());
            if (accept) {
                Memory memory = createMemory(candidates.get(index).kind, content, MEMORY_SOURCE_CONSOLIDATION, "confirmed:" + task.id);
                choice.put("memoryId", memory.id).put("content", content);
            }
            decisions.put(key, choice);
            boolean accepted = false;
            for (int item = 0; item < candidates.size(); item++)
                if (decisions.has(String.valueOf(item)) && "accepted".equals(decisions.getJSONObject(String.valueOf(item)).optString("decision"))) accepted = true;
            String review = decisions.length() < candidates.size() ? "pending" : accepted ? "accepted" : "dismissed";
            persistPlan(database, task, task.plan.withMemoryDecisions(review, decisions.toString()), task.status,
                "memory_candidate_" + (accept ? "confirmed" : "dismissed") + ":index=" + index);
            database.setTransactionSuccessful();
            return accept ? 1 : 0;
        } finally { end(database); }
    }

    List<Memory> listPlanningMemories() throws Exception {
        ArrayList<Memory> trusted = new ArrayList<>();
        for (Memory memory : listMemories()) {
            if (!memory.isExpired(System.currentTimeMillis()) && (!MEMORY_SOURCE_CONSOLIDATION.equals(memory.source) || memory.sourceReference.startsWith("confirmed:")))
                trusted.add(memory);
        }
        return trusted;
    }

    boolean reviewLegacyMemory(String memoryId, long expectedUpdatedAt) throws Exception {
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            Memory memory;
            try (Cursor cursor = database.query("memories", new String[]{"kind", "created_at", "updated_at", "sealed_payload"},
                    "id=?", new String[]{memoryId}, null, null, null)) {
                if (!cursor.moveToFirst()) throw new IllegalArgumentException("Memory no longer exists");
                memory = memoryFromPayload(memoryId, cursor.getString(0), cursor.getLong(1), cursor.getLong(2),
                    unseal(memoryPlace(memoryId), cursor.getBlob(3)));
            }
            if (!MEMORY_SOURCE_CONSOLIDATION.equals(memory.source) || memory.sourceReference.startsWith("confirmed:")) return false;
            if (memory.updatedAt != expectedUpdatedAt) throw new IllegalStateException("Memory changed; review its latest version");
            updateMemory(memory.id, memory.kind, memory.content, memory.source, "confirmed:" + memory.sourceReference);
            if (exists(database, "tasks", memory.sourceReference))
                appendAudit(database, memory.sourceReference, "legacy_memory_confirmed:" + memory.id, System.currentTimeMillis());
            database.setTransactionSuccessful();
            return true;
        } finally { end(database); }
    }

    private void persistPlan(SQLiteDatabase database, Task task, ExecutionPlan plan, String status, String event) throws Exception {
        JSONObject payload = taskPayload(database, task.id);
        payload.put("plan", plan.toJson());
        ContentValues values = new ContentValues();
        values.put("status", status);
        values.put("updated_at", System.currentTimeMillis());
        values.put("sealed_payload", seal(taskPlace(task.id), payload.toString().getBytes(StandardCharsets.UTF_8)));
        database.update("tasks", values, "id=?", new String[]{task.id});
        appendAudit(database, task.id, event, System.currentTimeMillis());
    }

    void saveNoteCheckpoint(String taskId, String note) throws Exception {
        saveStepCheckpoint(taskId, 0, note);
    }

    void completeExecution(String taskId, String result) throws Exception {
        if (result == null || result.trim().isEmpty() || result.length() > 12000)
            throw new IllegalArgumentException("The local executor returned invalid output");
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            int currentStep = 0;
            int execVersion = 1;
            try (Cursor cursor = database.query("tasks", new String[]{"execution_step", "execution_version"}, "id=?",
                    new String[]{taskId}, null, null, null)) {
                if (cursor.moveToFirst()) {
                    currentStep = cursor.getInt(0);
                    execVersion = cursor.getInt(1);
                }
            }
            requireActiveStep(database, taskId, currentStep);
            JSONObject payload = taskPayload(database, taskId);
            if (execVersion >= 2 && (!payload.has("plan")
                    || !ExecutionPlan.fromJson(payload.getJSONObject("plan")).isComplete()))
                throw new IllegalStateException("Unverified steps cannot complete a task");
            if (execVersion == 1 && payload.optString("checkpointNote", "").isEmpty())
                throw new IllegalStateException("The local note checkpoint is missing");
            payload.put("result", result);
            long now = System.currentTimeMillis();
            ContentValues values = new ContentValues();
            values.put("status", COMPLETED);
            values.put("execution_step", execVersion == 1 ? currentStep + 1 : currentStep);
            values.put("updated_at", now);
            values.put("sealed_payload", seal(taskPlace(taskId), payload.toString().getBytes(StandardCharsets.UTF_8)));
            database.update("tasks", values, "id=?", new String[]{taskId});
            if (execVersion == 1) appendAudit(database, taskId, "executor_step_" + (currentStep + 1) + "_saved", now);
            appendAudit(database, taskId, "task_succeeded", now);
            database.setTransactionSuccessful();
        } finally {
            end(database);
        }
    }

    void markWaitingForUser(String taskId, int stepIndex) throws Exception {
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            requireActiveStep(database, taskId, stepIndex);
            JSONObject payload = taskPayload(database, taskId);
            ExecutionPlan plan = payload.has("plan") ? ExecutionPlan.fromJson(payload.getJSONObject("plan")) : null;
            if (plan != null && stepIndex >= 0 && stepIndex < plan.totalSteps()) {
                ExecutionPlan.Step current = plan.steps.get(stepIndex);
                ExecutionPlan.Step updated = current.withStatusAndObservation(
                    ExecutionPlan.STEP_AWAITING_GRANT, current.observation, System.currentTimeMillis());
                plan = plan.withStepUpdated(stepIndex, updated, stepIndex);
                payload.put("plan", plan.toJson());
                ContentValues values = new ContentValues();
                values.put("status", WAITING_FOR_USER);
                values.put("updated_at", System.currentTimeMillis());
                values.put("sealed_payload", seal(taskPlace(taskId), payload.toString().getBytes(StandardCharsets.UTF_8)));
                database.update("tasks", values, "id=?", new String[]{taskId});
            } else {
                ContentValues values = new ContentValues();
                values.put("status", WAITING_FOR_USER);
                values.put("updated_at", System.currentTimeMillis());
                database.update("tasks", values, "id=?", new String[]{taskId});
            }
            appendAudit(database, taskId, "task_waiting_for_user:step_" + (stepIndex + 1), System.currentTimeMillis());
            database.setTransactionSuccessful();
        } finally {
            end(database);
        }
    }

    void markWaitingForUser(String taskId) throws Exception {
        Task task = getTask(taskId);
        int step = task != null ? task.executionStep : 0;
        markWaitingForUser(taskId, step);
    }

    void markExecutionFailed(String taskId) {
        try {
            transition(taskId, FAILED);
        } catch (Exception ignored) {
            // The task may have been paused or cancelled while the provider was running.
        }
    }

    /** How often a busy database is asked; SQLite itself waits a few seconds each time. */
    private static final int BUSY_ATTEMPTS = 5;

    /** A database that stays busy is an error: it must not look like a task that was stopped. */
    boolean isTaskActive(String taskId) {
        for (int attempt = 1; ; attempt++) {
            try {
                Task task = getTask(taskId);
                return task != null && ACTIVE.equals(task.status);
            } catch (SQLiteDatabaseLockedException busy) {
                if (attempt == BUSY_ATTEMPTS) throw busy;
            } catch (Exception error) {
                return false;
            }
        }
    }

    private static void requireActiveStep(SQLiteDatabase database, String taskId, int expectedStep) {
        try (Cursor cursor = database.query("tasks", new String[]{"status", "execution_step"}, "id=?",
                new String[]{taskId}, null, null, null)) {
            if (!cursor.moveToFirst()) throw new IllegalArgumentException("Task no longer exists");
            if (!ACTIVE.equals(cursor.getString(0)) || cursor.getInt(1) != expectedStep)
                throw new IllegalStateException("The task is no longer ready for this execution step");
        }
    }

    private JSONObject taskPayload(SQLiteDatabase database, String taskId) throws Exception {
        try (Cursor cursor = database.query("tasks", new String[]{"sealed_payload"}, "id=?",
                new String[]{taskId}, null, null, null)) {
            if (!cursor.moveToFirst()) throw new IllegalArgumentException("Task no longer exists");
            return new JSONObject(new String(unseal(taskPlace(taskId), cursor.getBlob(0)), StandardCharsets.UTF_8));
        }
    }

    void appendCapabilityAudit(String taskId, String event) {
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            try (Cursor cursor = database.query("tasks", new String[]{"id"}, "id=?",
                    new String[]{taskId}, null, null, null)) {
                if (!cursor.moveToFirst()) throw new IllegalArgumentException("Task no longer exists");
            }
            appendAudit(database, taskId, event, System.currentTimeMillis());
            database.setTransactionSuccessful();
        } finally {
            end(database);
        }
    }

    void appendTaskEvent(String taskId, String event) {
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            if (!exists(database, "tasks", taskId)) throw new IllegalArgumentException("Task no longer exists");
            appendAudit(database, taskId, event, System.currentTimeMillis());
            database.setTransactionSuccessful();
        } finally {
            end(database);
        }
    }

    List<AuditEvent> listRecentAuditEvents(int limit) {
        return recentAuditEvents(null, limit);
    }

    /** Without the history that came from archives. */
    List<AuditEvent> listRecentLocalAuditEvents(int limit) {
        return recentAuditEvents("origin<>'imported'", limit);
    }

    private List<AuditEvent> recentAuditEvents(String selection, int limit) {
        java.util.ArrayList<AuditEvent> events = new java.util.ArrayList<>();
        try (Cursor cursor = getReadableDatabase().query("audit",
                new String[]{"id", "task_id", "occurred_at", "event", "origin"}, selection, null, null, null,
                "rowid DESC", String.valueOf(Math.max(1, Math.min(limit, 500))))) {
            while (cursor.moveToNext()) {
                events.add(new AuditEvent(cursor.getString(0), cursor.getString(1),
                    cursor.getLong(2), cursor.getString(3), "", "", AuditChain.DIGEST_VERSION_LEGACY,
                    cursor.getString(4)));
            }
        }
        return events;
    }

    public List<String> listAuditEvents(String taskId, int limit) {
        SQLiteDatabase database = getReadableDatabase();
        List<String> list = new ArrayList<>();
        String selection = (taskId != null && !taskId.isEmpty()) ? "task_id=?" : null;
        String[] selectionArgs = (taskId != null && !taskId.isEmpty()) ? new String[]{taskId} : null;
        String limitStr = limit > 0 ? String.valueOf(limit) : "50";
        try (Cursor cursor = database.query("audit", new String[]{"occurred_at", "event"},
                selection, selectionArgs, null, null, "occurred_at DESC", limitStr)) {
            while (cursor.moveToNext()) {
                list.add(cursor.getLong(0) + ":" + cursor.getString(1));
            }
        }
        return list;
    }

    void deleteTask(String taskId) {
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            long now = System.currentTimeMillis();
            addTombstone(database, "task", taskId, now);
            int deleted = database.delete("tasks", "id=?", new String[]{taskId});
            if (deleted == 0) throw new IllegalArgumentException("Task no longer exists");
            // History is append-only: deleting the rows would break the hash chain and make
            // every later verification look like tampering.
            appendAudit(database, taskId, "task_deleted", now);
            database.setTransactionSuccessful();
        } finally {
            end(database);
        }
    }

    /** A device whose user and ours compared the pairing code. */
    static final class Pairing {
        /** The id of the device key, 96 hexadecimal digits. */
        final String deviceId;
        final long pairedAt;
        private final byte[] publicKey;

        Pairing(String deviceId, long pairedAt, byte[] publicKey) {
            this.deviceId = deviceId;
            this.pairedAt = pairedAt;
            this.publicKey = publicKey;
        }

        /** False if the stored key was damaged; the device must be removed and paired again. */
        boolean usable() {
            return publicKey != null;
        }

        /** The full public key that the channel is pinned to. */
        byte[] publicKey() {
            if (publicKey == null) throw new SecurityException("key: the stored key of the paired device is damaged");
            return publicKey.clone();
        }

        /** Enough to tell devices apart on screen and in the audit trail; never used to trust one. */
        String shortId() {
            return deviceId.substring(0, 16);
        }
    }

    /** @param event the audit event of the session that proved the key */
    Pairing savePairing(byte[] publicKey, String event) throws Exception {
        NativeLibrary.require();
        String deviceId = KeyedMac.hex(NativeCrypto.deviceKeyId(publicKey));
        long now = System.currentTimeMillis();
        // Opened first: that creates the storage key of a new database.
        SQLiteDatabase database = getWritableDatabase();
        ContentValues values = new ContentValues();
        values.put("device_id", deviceId);
        values.put("paired_at", now);
        values.put("sealed_public_key", seal(pairingPlace(deviceId), publicKey));
        begin(database);
        try {
            database.insertWithOnConflict("pairings", null, values, SQLiteDatabase.CONFLICT_REPLACE);
            database.delete("sync_cursor", "device_id=?", new String[]{deviceId});
            Pairing pairing = new Pairing(deviceId, now, publicKey.clone());
            appendAudit(database, "system", event, now);
            appendAudit(database, "system", "pair_created:" + pairing.shortId(), now);
            database.setTransactionSuccessful();
            return pairing;
        } finally {
            end(database);
        }
    }

    List<Pairing> listPairings() {
        ArrayList<Pairing> pairings = new ArrayList<>();
        try (Cursor cursor = getReadableDatabase().query("pairings",
                new String[]{"device_id", "paired_at", "sealed_public_key"}, null, null, null, null, "paired_at")) {
            while (cursor.moveToNext()) {
                String deviceId = cursor.getString(0);
                byte[] publicKey = null;
                try {
                    publicKey = unseal(pairingPlace(deviceId), cursor.getBlob(2));
                } catch (Exception error) {
                    // Shown as damaged and refused for sync.
                }
                pairings.add(new Pairing(deviceId, cursor.getLong(1), publicKey));
            }
        }
        return pairings;
    }

    int pairingCount() {
        return (int) StoreUpgrade.countRows(getReadableDatabase(), "pairings");
    }

    Pairing pairing(String deviceId) {
        for (Pairing pairing : listPairings()) if (pairing.deviceId.equals(deviceId)) return pairing;
        return null;
    }

    /** Refuses a device that was removed or paired again with another key since {@code peer} was read. */
    void requirePaired(Pairing peer) {
        Pairing current = pairing(peer.deviceId);
        if (current == null || !java.security.MessageDigest.isEqual(current.publicKey(), peer.publicKey()))
            throw new SyncRefused(SyncRefused.REVOKED);
    }

    /**
     * What this device sends to {@code peer}. Opening the records takes long, so no transaction keeps
     * the other screens and jobs waiting; the pairing is checked again before the records are sent.
     */
    byte[] syncRequest(Pairing peer) throws Exception {
        requirePaired(peer);
        return SyncRecords.encode(exportSyncRecords());
    }

    /** Removing a device waits for this step or comes before it; there is nothing in between. */
    byte[] answerSync(Pairing peer, List<SyncRecord> records) throws Exception {
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            requirePaired(peer);
            mergeSyncRecords(records);
            // If the answer does not fit, the merge is undone as well: both sides stay as they were.
            byte[] answer = SyncRecords.encode(exportSyncRecords());
            database.setTransactionSuccessful();
            return answer;
        } finally {
            end(database);
        }
    }

    int applySync(Pairing peer, List<SyncRecord> records) throws Exception {
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            requirePaired(peer);
            int applied = mergeSyncRecords(records);
            database.setTransactionSuccessful();
            return applied;
        } finally {
            end(database);
        }
    }

    /** From now on a session of this device is refused, also one that is waiting already. */
    void deletePairing(String deviceId) {
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            if (database.delete("pairings", "device_id=?", new String[]{deviceId}) == 0) return;
            database.delete("sync_cursor", "device_id=?", new String[]{deviceId});
            appendAudit(database, "system", "pair_revoked:" + deviceId.substring(0, Math.min(16, deviceId.length())),
                System.currentTimeMillis());
            database.setTransactionSuccessful();
        } finally {
            end(database);
        }
    }

    /** Before this device gets a new identity: the other devices know only the old one. */
    void deleteAllPairings() {
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            int count = database.delete("pairings", null, null);
            database.delete("sync_cursor", null, null);
            appendAudit(database, "system", "device_identity_replaced:pairings=" + count, System.currentTimeMillis());
            database.setTransactionSuccessful();
        } finally {
            end(database);
        }
    }

    long syncAutoIntervalMs() {
        return appContext.getSharedPreferences("agent_os_prefs", 0)
            .getLong("sync_auto_interval_ms", AutoSyncPolicy.DEFAULT_INTERVAL_MS);
    }

    /** Newest background-sync audit line, so Settings can show when it last ran. */
    String lastAutoSyncEvent() {
        try (Cursor cursor = getReadableDatabase().rawQuery(
                "SELECT event, occurred_at FROM audit WHERE event LIKE 'sync_auto_%' ORDER BY occurred_at DESC LIMIT 1", null)) {
            if (!cursor.moveToFirst()) return "";
            return cursor.getString(0) + "\t" + cursor.getLong(1);
        }
    }

    void setSyncAutoIntervalMs(long intervalMs) {
        appContext.getSharedPreferences("agent_os_prefs", 0).edit()
            .putLong("sync_auto_interval_ms", AutoSyncPolicy.clampInterval(intervalMs)).apply();
    }

    boolean syncAutoEnabled() {
        return appContext.getSharedPreferences("agent_os_prefs", 0).getBoolean("sync_auto", false);
    }

    void setSyncAutoEnabled(boolean enabled) {
        appContext.getSharedPreferences("agent_os_prefs", 0).edit().putBoolean("sync_auto", enabled).apply();
    }

    static final class SyncRecord {
        final String id;
        final String kind;
        final String content;
        final String source;
        final String reference;
        final long expiresAt;
        final java.util.TreeMap<String, Long> clock;
        /** SHA-256 of the content, for the other device. Never stored; see {@link #contentMac}. */
        final String contentHash;
        final boolean tombstone;

        SyncRecord(String id, String kind, String content, String source, String reference, long expiresAt,
                   java.util.TreeMap<String, Long> clock, String contentHash, boolean tombstone) {
            this.id = id;
            this.kind = kind;
            this.content = content;
            this.source = source;
            this.reference = reference;
            this.expiresAt = expiresAt;
            this.clock = clock;
            this.contentHash = contentHash;
            this.tombstone = tombstone;
        }
    }

    private void saveCandidate(SQLiteDatabase database, String memoryId, MemoryMerge.Version version,
                               String content, String source, String reference, long expiresAt) throws Exception {
        ContentValues values = new ContentValues();
        values.put("memory_id", memoryId);
        values.put("clock", encodeClock(version.clock));
        values.put("content_mac", version.contentHash);
        values.put("sealed_payload", seal(candidatePlace(memoryId, encodeClock(version.clock)),
            memoryPayload(content, source, reference, expiresAt)));
        database.insertWithOnConflict("memory_candidates", null, values, SQLiteDatabase.CONFLICT_REPLACE);
    }

    static final class MemoryConflict {
        final String clock;
        final String content;
        final String source;
        final String reference;
        final long expiresAt;

        MemoryConflict(String clock, String content, String source, String reference, long expiresAt) {
            this.clock = clock;
            this.content = content;
            this.source = source;
            this.reference = reference;
            this.expiresAt = expiresAt;
        }
    }

    /** Conflicting versions recorded for a memory, newest first. */
    java.util.List<MemoryConflict> listMemoryConflicts(String memoryId) {
        java.util.ArrayList<MemoryConflict> conflicts = new java.util.ArrayList<>();
        try (Cursor cursor = getReadableDatabase().query("memory_candidates",
                new String[]{"clock", "sealed_payload"}, "memory_id=?", new String[]{memoryId},
                null, null, null)) {
            while (cursor.moveToNext()) {
                try {
                    org.json.JSONObject payload = new org.json.JSONObject(new String(
                        unseal(candidatePlace(memoryId, cursor.getString(0)), cursor.getBlob(1)), StandardCharsets.UTF_8));
                    conflicts.add(new MemoryConflict(cursor.getString(0), payload.getString("content"),
                        payload.optString("source", MEMORY_SOURCE_USER), payload.optString("sourceReference", ""),
                        payload.optLong("expiresAt", 0)));
                } catch (Exception ignored) {
                }
            }
        }
        conflicts.sort((left, right) -> Long.compare(
            MemoryMerge.recency(right.clock), MemoryMerge.recency(left.clock)));
        return conflicts;
    }

    /** Keeps the chosen version, drops the competing candidates, and writes an audit note. */
    void resolveMemoryConflict(String memoryId, String chosenContent, String chosenSource, String chosenReference,
                               long chosenExpiresAt) throws Exception {
        String normalized = validateMemory(MEMORY_FACT, chosenContent);
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            String hash = contentMac(normalized);
            java.util.TreeMap<String, Long> clock = versionClock(memoryId, hash);
            if (clock == null) {
                clock = new java.util.TreeMap<>();
                clock.put(localActor(), nextLocalClock());
            }
            // Keep the version that is about to be replaced so the choice can be undone.
            for (Memory current : listMemories()) {
                if (!current.id.equals(memoryId) || current.content.equals(normalized)) continue;
                java.util.TreeMap<String, Long> previousClock = versionClock(memoryId, contentMac(current.content));
                if (previousClock == null) {
                    previousClock = new java.util.TreeMap<>();
                    previousClock.put(localActor(), System.currentTimeMillis() - 1);
                }
                saveCandidate(database, memoryId,
                    new MemoryMerge.Version(previousClock, contentMac(current.content), false),
                    current.content, current.source, current.sourceReference, current.expiresAt);
            }
            database.update("memories", memoryPayloadValues(memoryId, MEMORY_FACT, normalized,
                chosenSource, chosenReference, chosenExpiresAt), "id=?", new String[]{memoryId});
            replaceMemoryVersions(database, memoryId, java.util.Collections.singletonList(
                new MemoryMerge.Version(clock, hash, false)));
            deleteCandidateByClock(database, memoryId, encodeClock(clock));
            appendAudit(database, memoryId, "memory_conflict_resolved", System.currentTimeMillis());
            database.setTransactionSuccessful();
        } finally {
            end(database);
        }
    }

    private ContentValues memoryPayloadValues(String id, String kind, String content, String source,
                                              String reference, long expiresAt) throws Exception {
        ContentValues values = new ContentValues();
        values.put("updated_at", System.currentTimeMillis());
        values.put("sealed_payload", seal(memoryPlace(id), memoryPayload(content, source, reference, expiresAt)));
        return values;
    }

    /** True when a conflict candidate exists for this memory. */
    boolean hasMemoryCandidate(String memoryId) {
        try (Cursor cursor = getReadableDatabase().query("memory_candidates", new String[]{"memory_id"},
                "memory_id=?", new String[]{memoryId}, null, null, null)) {
            return cursor.moveToFirst();
        }
    }

    private org.json.JSONObject candidatePayload(String memoryId, MemoryMerge.Version version) throws Exception {
        try (Cursor cursor = getReadableDatabase().query("memory_candidates", new String[]{"sealed_payload"},
                "memory_id=? AND clock=?", new String[]{memoryId, encodeClock(version.clock)}, null, null, null)) {
            if (!cursor.moveToFirst()) return null;
            return new org.json.JSONObject(new String(unseal(candidatePlace(memoryId, encodeClock(version.clock)), cursor.getBlob(0)), StandardCharsets.UTF_8));
        }
    }

    private void deleteCandidateByClock(SQLiteDatabase database, String memoryId, String clock) {
        database.delete("memory_candidates", "memory_id=? AND clock=?", new String[]{memoryId, clock});
    }

    private void deleteCandidates(SQLiteDatabase database, String memoryId) {
        database.delete("memory_candidates", "memory_id=?", new String[]{memoryId});
    }

    /** The stored rows of one moment. Opening them asks the key store for each one, so that comes later. */
    private static final class StoredRecords {
        /** Id, kind and sealed payload. */
        final ArrayList<Object[]> memories = new ArrayList<>();
        /** Id, clock and sealed payload. */
        final ArrayList<Object[]> candidates = new ArrayList<>();
        final ArrayList<String> tombstones = new ArrayList<>();
        /** Clock, content MAC and "1" for a deletion, by memory id. */
        final Map<String, ArrayList<String[]>> versions = new java.util.HashMap<>();

        /** Null if there is no version of this content; a null hash asks for the deletion. */
        java.util.TreeMap<String, Long> clock(String id, String hash) {
            ArrayList<String[]> known = versions.get(id);
            if (known == null) return null;
            for (String[] version : known)
                if (hash == null ? "1".equals(version[2]) : hash.equals(version[1])) return decodeClock(version[0]);
            return null;
        }
    }

    private StoredRecords storedRecords() {
        StoredRecords stored = new StoredRecords();
        SQLiteDatabase database = getReadableDatabase();
        begin(database);
        try {
            try (Cursor cursor = database.query("memories", new String[]{"id", "kind", "sealed_payload"},
                    null, null, null, null, null)) {
                while (cursor.moveToNext())
                    stored.memories.add(new Object[]{cursor.getString(0), cursor.getString(1), cursor.getBlob(2)});
            }
            try (Cursor cursor = database.query("memory_candidates", new String[]{"memory_id", "clock", "sealed_payload"},
                    null, null, null, null, null)) {
                while (cursor.moveToNext())
                    stored.candidates.add(new Object[]{cursor.getString(0), cursor.getString(1), cursor.getBlob(2)});
            }
            try (Cursor cursor = database.query("tombstones", new String[]{"entity_id"},
                    "entity_type=?", new String[]{"memory"}, null, null, null)) {
                while (cursor.moveToNext()) stored.tombstones.add(cursor.getString(0));
            }
            try (Cursor cursor = database.query("memory_versions", new String[]{"memory_id", "clock", "content_mac", "tombstone"},
                    null, null, null, null, "clock")) {
                while (cursor.moveToNext()) {
                    ArrayList<String[]> known = stored.versions.get(cursor.getString(0));
                    if (known == null) stored.versions.put(cursor.getString(0), known = new ArrayList<>());
                    known.add(new String[]{cursor.getString(1), cursor.isNull(2) ? null : cursor.getString(2), cursor.getString(3)});
                }
            }
            database.setTransactionSuccessful();
            return stored;
        } finally {
            end(database);
        }
    }

    /** Memories that carry a version, plus memory tombstones. Unversioned rows are counted and audited. */
    List<SyncRecord> exportSyncRecords() throws Exception {
        ArrayList<SyncRecord> records = new ArrayList<>();
        int unversioned = 0;
        int invalid = 0;
        StoredRecords stored = storedRecords();
        for (Object[] row : stored.memories) {
            String id = (String) row[0];
            String kind = (String) row[1];
            String content;
            String source;
            String reference;
            long expiresAt;
            try {
                org.json.JSONObject payload = new org.json.JSONObject(
                    new String(unseal(memoryPlace(id), (byte[]) row[2]), StandardCharsets.UTF_8));
                content = payload.getString("content");
                source = ArchiveCompat.normalizeSource(payload.optString("source", MEMORY_SOURCE_USER));
                reference = payload.optString("sourceReference", "");
                expiresAt = payload.optLong("expiresAt", 0);
            } catch (Exception error) {
                continue;
            }
            java.util.TreeMap<String, Long> clock = stored.clock(id, contentMac(content));
            if (clock == null) {
                unversioned++;
                continue;
            }
            // An older version stored such records; the other device would refuse the whole batch.
            if (!MemoryArchive.validMemory(id, kind, content, source, reference, expiresAt)) {
                invalid++;
                continue;
            }
            records.add(new SyncRecord(id, kind, content, source, reference, expiresAt, clock, sha256Hex(content), false));
        }
        for (Object[] row : stored.candidates) {
            String id = (String) row[0];
            java.util.TreeMap<String, Long> clock = decodeClock((String) row[1]);
            try {
                org.json.JSONObject payload = new org.json.JSONObject(
                    new String(unseal(candidatePlace(id, (String) row[1]), (byte[]) row[2]), StandardCharsets.UTF_8));
                String content = payload.getString("content");
                SyncRecord record = new SyncRecord(id, MEMORY_FACT, content,
                    ArchiveCompat.normalizeSource(payload.optString("source", MEMORY_SOURCE_USER)), payload.optString("sourceReference", ""),
                    payload.optLong("expiresAt", 0), clock, sha256Hex(content), false);
                if (validRecord(record)) records.add(record);
                else invalid++;
            } catch (Exception ignored) {
            }
        }
        for (String id : stored.tombstones) {
            java.util.TreeMap<String, Long> clock = stored.clock(id, null);
            if (clock == null) unversioned++;
            else if (!MemoryArchive.isRecordId(id)) invalid++;
            else records.add(new SyncRecord(id, MEMORY_FACT, null, MEMORY_SOURCE_USER, "", 0, clock, null, true));
        }
        if (unversioned > 0) {
            // Visible in the audit trail: records exist locally but cannot be merged because
            // they have no version row.
            appendSystemAudit("sync_export_skipped_unversioned:" + unversioned);
        }
        if (invalid > 0) appendSystemAudit("sync_export_skipped_invalid:" + invalid);
        return records;
    }

    private java.util.TreeMap<String, Long> versionClock(String memoryId, String hash) {
        for (MemoryMerge.Version version : listMemoryVersions(memoryId)) {
            if (hash == null ? version.tombstone : hash.equals(version.contentHash)) return version.clock;
        }
        return null;
    }

    /** The rules of the archive: what is stored here must be possible to back up and restore. */
    private static boolean validRecord(SyncRecord record) {
        if (record.tombstone) return MemoryArchive.isRecordId(record.id);
        return MemoryArchive.validMemory(record.id, record.kind, record.content,
            ArchiveCompat.normalizeSource(record.source), record.reference, record.expiresAt);
    }

    /** Merge remote records transactionally; a single surviving version applies its content. */
    int mergeSyncRecords(List<SyncRecord> records) throws Exception {
        if (records == null || records.size() > SyncRecords.MAX_RECORDS) throw new SyncRefused(SyncRefused.TOO_LARGE);
        // One bad record refuses all of them, before anything is written.
        for (SyncRecord record : records) {
            if (!validRecord(record) || (!record.tombstone && !sha256Hex(record.content).equals(record.contentHash)))
                throw new SyncRefused(SyncRefused.INVALID);
        }
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            int applied = 0;
            for (SyncRecord record : records) {
                String source = ArchiveCompat.normalizeSource(record.source);
                MemoryMerge.Version version;
                if (record.tombstone) {
                    version = new MemoryMerge.Version(record.clock, null, true);
                } else {
                    version = new MemoryMerge.Version(record.clock, contentMac(record.content), false);
                }
                List<MemoryMerge.Version> merged;
                try {
                    merged = MemoryMerge.merge(listMemoryVersions(record.id), java.util.Collections.singletonList(version));
                } catch (IllegalArgumentException error) {
                    throw new SyncRefused(SyncRefused.INVALID);
                }
                replaceMemoryVersions(database, record.id, merged);
                if (!record.tombstone && merged.size() > 1) {
                    boolean survives = false;
                    for (MemoryMerge.Version item : merged) if (item.sameAs(version)) survives = true;
                    if (survives) saveCandidate(database, record.id, version, record.content, source,
                        record.reference, record.expiresAt);
                }
                if (merged.size() == 1 && merged.get(0).tombstone) {
                    database.delete("memories", "id=?", new String[]{record.id});
                    ContentValues marker = new ContentValues();
                    marker.put("entity_type", "memory");
                    marker.put("entity_id", record.id);
                    marker.put("deleted_at", System.currentTimeMillis());
                    database.insertWithOnConflict("tombstones", null, marker, SQLiteDatabase.CONFLICT_REPLACE);
                    forgetContent(database, record.id);
                    applied++;
                } else if (!record.tombstone && merged.size() == 1
                        && version.contentHash.equals(merged.get(0).contentHash)) {
                    // Unchanged, because the stored version is the MAC of exactly this text.
                    byte[] sealed = seal(memoryPlace(record.id),
                        memoryPayload(record.content, source, record.reference, record.expiresAt));
                    long now = System.currentTimeMillis();
                    ContentValues values = new ContentValues();
                    values.put("kind", record.kind);
                    values.put("updated_at", now);
                    values.put("sealed_payload", sealed);
                    int updated = database.update("memories", values, "id=?", new String[]{record.id});
                    if (updated == 0) {
                        values.put("id", record.id);
                        values.put("created_at", now);
                        database.insertOrThrow("memories", null, values);
                    }
                    database.delete("tombstones", "entity_type=? AND entity_id=?", new String[]{"memory", record.id});
                    deleteCandidates(database, record.id);
                    applied++;
                }
            }
            // In the same transaction: changes from another device are never applied unrecorded.
            if (applied > 0) appendAudit(database, "system", "sync_applied:" + applied, System.currentTimeMillis());
            database.setTransactionSuccessful();
            return applied;
        } finally {
            end(database);
        }
    }

    /** Versions known for one memory id, as persisted by merge or resolve. */
    List<MemoryMerge.Version> listMemoryVersions(String memoryId) {
        return listMemoryVersions(getReadableDatabase(), memoryId);
    }

    private static ArrayList<MemoryMerge.Version> listMemoryVersions(SQLiteDatabase database, String memoryId) {
        ArrayList<MemoryMerge.Version> versions = new ArrayList<>();
        try (Cursor cursor = database.query("memory_versions",
                new String[]{"clock", "content_mac", "tombstone"}, "memory_id=?", new String[]{memoryId},
                null, null, "clock")) {
            while (cursor.moveToNext()) {
                versions.add(new MemoryMerge.Version(decodeClock(cursor.getString(0)),
                    cursor.isNull(1) ? null : cursor.getString(1), cursor.getInt(2) == 1));
            }
        }
        return versions;
    }

    /**
     * Merge remote versions for one memory inside a transaction.
     * A single surviving tombstone deletes the memory row and keeps the deletion marker.
     */
    List<MemoryMerge.Version> mergeMemoryVersions(String memoryId, List<MemoryMerge.Version> incoming) throws Exception {
        if (memoryId == null || memoryId.isEmpty() || memoryId.length() > 64)
            throw new IllegalArgumentException("Invalid memory identifier");
        if (incoming == null) throw new IllegalArgumentException("Missing incoming versions");
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            List<MemoryMerge.Version> merged = MemoryMerge.merge(listMemoryVersions(memoryId), incoming);
            replaceMemoryVersions(database, memoryId, merged);
            if (merged.size() == 1 && merged.get(0).tombstone) {
                database.delete("memories", "id=?", new String[]{memoryId});
                ContentValues marker = new ContentValues();
                marker.put("entity_type", "memory");
                marker.put("entity_id", memoryId);
                marker.put("deleted_at", System.currentTimeMillis());
                database.insertWithOnConflict("tombstones", null, marker, SQLiteDatabase.CONFLICT_REPLACE);
                forgetContent(database, memoryId);
            }
            database.setTransactionSuccessful();
            return merged;
        } finally {
            end(database);
        }
    }

    /**
     * Apply a version the user picked from an earlier review. The reviewed candidate
     * set is re-read inside the transaction and must be unchanged.
     */
    void resolveMemoryVersion(String memoryId, List<MemoryMerge.Version> reviewed, MemoryMerge.Version chosen)
            throws Exception {
        org.json.JSONObject payload = candidatePayload(memoryId, chosen);
        if (payload == null) throw new IllegalArgumentException("Reviewed candidate content is missing");
        resolveMemoryVersion(memoryId, reviewed, chosen, MEMORY_FACT, payload.getString("content"),
            payload.optString("source", MEMORY_SOURCE_USER), payload.optString("sourceReference", ""),
            payload.optLong("expiresAt", 0));
    }

    void resolveMemoryVersion(String memoryId, List<MemoryMerge.Version> reviewed, MemoryMerge.Version chosen,
                              String kind, String content, String source, String reference, long expiresAt) throws Exception {
        if (reviewed == null || chosen == null) throw new IllegalArgumentException("Choose a reviewed version");
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            List<MemoryMerge.Version> current = listMemoryVersions(memoryId);
            if (!sameVersions(current, reviewed))
                throw new IllegalStateException("Reviewed versions changed; review again");
            if (!containsVersion(reviewed, chosen)) throw new IllegalArgumentException("Chosen version was not reviewed");
            java.util.TreeMap<String, Long> resolved = MemoryMerge.resolvedClock(reviewed, LOCAL_ACTOR);
            if (chosen.tombstone) {
                database.delete("memories", "id=?", new String[]{memoryId});
                ContentValues marker = new ContentValues();
                marker.put("entity_type", "memory");
                marker.put("entity_id", memoryId);
                marker.put("deleted_at", System.currentTimeMillis());
                database.insertWithOnConflict("tombstones", null, marker, SQLiteDatabase.CONFLICT_REPLACE);
                forgetContent(database, memoryId);
                replaceMemoryVersions(database, memoryId,
                    java.util.Collections.singletonList(new MemoryMerge.Version(resolved, null, true)));
            } else {
                String normalized = validateMemory(kind, content);
                String hash = contentMac(normalized);
                if (!hash.equals(chosen.contentHash))
                    throw new IllegalArgumentException("Content does not match the reviewed version");
                String trimmedReference = reference == null ? "" : reference.trim();
                byte[] sealed = seal(memoryPlace(memoryId), memoryPayload(normalized, source, trimmedReference, expiresAt));
                boolean exists;
                try (Cursor cursor = database.query("memories", new String[]{"id"}, "id=?", new String[]{memoryId}, null, null, null)) {
                    exists = cursor.moveToFirst();
                }
                ContentValues values = new ContentValues();
                values.put("kind", kind);
                values.put("updated_at", System.currentTimeMillis());
                values.put("sealed_payload", sealed);
                if (exists) {
                    database.update("memories", values, "id=?", new String[]{memoryId});
                } else {
                    values.put("id", memoryId);
                    values.put("created_at", System.currentTimeMillis());
                    database.insertOrThrow("memories", null, values);
                }
                database.delete("tombstones", "entity_type=? AND entity_id=?", new String[]{"memory", memoryId});
                replaceMemoryVersions(database, memoryId,
                    java.util.Collections.singletonList(new MemoryMerge.Version(resolved, hash, false)));
                deleteCandidates(database, memoryId);
            }
            database.setTransactionSuccessful();
        } finally {
            end(database);
        }
    }

    private static void replaceMemoryVersions(SQLiteDatabase database, String memoryId, List<MemoryMerge.Version> versions) {
        database.delete("memory_versions", "memory_id=?", new String[]{memoryId});
        for (MemoryMerge.Version version : versions) {
            ContentValues values = new ContentValues();
            values.put("memory_id", memoryId);
            values.put("clock", encodeClock(version.clock));
            if (version.contentHash == null) values.putNull("content_mac");
            else values.put("content_mac", version.contentHash);
            values.put("tombstone", version.tombstone ? 1 : 0);
            database.insertOrThrow("memory_versions", null, values);
        }
    }

    private static boolean sameVersions(List<MemoryMerge.Version> left, List<MemoryMerge.Version> right) {
        if (left.size() != right.size()) return false;
        for (MemoryMerge.Version version : left) if (!containsVersion(right, version)) return false;
        return true;
    }

    private static boolean containsVersion(List<MemoryMerge.Version> versions, MemoryMerge.Version wanted) {
        for (MemoryMerge.Version version : versions) if (version.sameAs(wanted)) return true;
        return false;
    }

    private static String encodeClock(Map<String, Long> clock) {
        StringBuilder builder = new StringBuilder();
        for (Map.Entry<String, Long> entry : new java.util.TreeMap<>(clock).entrySet()) {
            if (builder.length() > 0) builder.append('|');
            builder.append(entry.getKey()).append(':').append(entry.getValue());
        }
        return builder.toString();
    }

    private static java.util.TreeMap<String, Long> decodeClock(String value) {
        java.util.TreeMap<String, Long> clock = new java.util.TreeMap<>();
        if (value == null || value.isEmpty()) return clock;
        for (String part : value.split("\\|")) {
            int index = part.lastIndexOf(':');
            if (index <= 0) throw new IllegalStateException("Corrupt memory clock");
            clock.put(part.substring(0, index), Long.parseLong(part.substring(index + 1)));
        }
        return clock;
    }

    private static String sha256Hex(String content) throws Exception {
        java.security.MessageDigest digest = java.security.MessageDigest.getInstance("SHA-256");
        byte[] hashed = digest.digest(content.getBytes(StandardCharsets.UTF_8));
        StringBuilder builder = new StringBuilder();
        for (byte item : hashed) builder.append(String.format("%02x", item));
        return builder.toString();
    }

    /**
     * What the database keeps to recognise a memory text. A plain hash would let anyone with the
     * file test guesses about the sealed content.
     */
    String contentMac(String content) throws Exception {
        return KeyedMac.content(keys.content(), sha256Hex(content));
    }

    /** Stable per-install actor id so locally created memories carry a clock. */
    private String localActor() {
        android.content.SharedPreferences prefs = appContext.getSharedPreferences("agent_os_prefs", 0);
        String actor = prefs.getString("sync_actor", "");
        if (actor == null || actor.isEmpty()) {
            actor = "local-" + java.util.UUID.randomUUID().toString().substring(0, 8);
            prefs.edit().putString("sync_actor", actor).apply();
        }
        return actor;
    }

    Memory createMemory(String kind, String content) throws Exception {
        return createMemory(kind, content, MEMORY_SOURCE_USER, "");
    }

    Memory createMemory(String kind, String content, String source, String sourceReference) throws Exception {
        return createMemory(kind, content, source, sourceReference, 0);
    }

    Memory createMemory(String kind, String content, String source, String sourceReference, long expiresAt) throws Exception {
        if (expiresAt < 0) throw new IllegalArgumentException("Memory expiration must be non-negative");
        String normalized = validateMemory(kind, content);
        String reference = sourceReference == null ? "" : sourceReference.trim();
        if (!MEMORY_SOURCE_USER.equals(source) && !MEMORY_SOURCE_TRACEWEAVE.equals(source)
                && !MEMORY_SOURCE_CONSOLIDATION.equals(source))
            throw new IllegalArgumentException("Choose a valid memory source");
        if (reference.length() > 512) throw new IllegalArgumentException("Memory source references are limited to 512 characters");
        long now = System.currentTimeMillis();
        String id = UUID.randomUUID().toString();
        // Opened first: that creates the storage key of a new database.
        SQLiteDatabase database = getWritableDatabase();
        byte[] sealed = seal(memoryPlace(id), memoryPayload(normalized, source, reference, expiresAt));
        ContentValues values = new ContentValues();
        values.put("id", id);
        values.put("kind", kind);
        values.put("created_at", now);
        values.put("updated_at", now);
        values.put("sealed_payload", sealed);
        begin(database);
        try {
            database.insertOrThrow("memories", null, values);
            java.util.TreeMap<String, Long> clock = new java.util.TreeMap<>();
            clock.put(localActor(), now);
            replaceMemoryVersions(database, id, java.util.Collections.singletonList(
                new MemoryMerge.Version(clock, contentMac(normalized), false)));
            database.setTransactionSuccessful();
        } finally {
            end(database);
        }
        return new Memory(id, kind, normalized, source, reference, now, now, expiresAt);
    }

    Memory confirmSensorObservation(JSONObject event, String content, long expiresAt) throws Exception {
        if (event == null || !"motion_change".equals(event.optString("kind"))
                || !"accelerometer+gyroscope".equals(event.optString("source"))
                || !"three_second_rule_window".equals(event.optString("method")) || event.optLong("observedAt") <= 0)
            throw new IllegalArgumentException("Invalid sensor observation");
        String from = event.optString("from"), to = event.optString("to");
        if (!("LowMotion".equals(from) || "MotionDetected".equals(from))
                || !("LowMotion".equals(to) || "MotionDetected".equals(to)) || from.equals(to))
            throw new IllegalArgumentException("Invalid sensor observation");
        String reference = "confirmed:sensor:motion:" + event.getLong("observedAt");
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            for (Memory memory : listMemories()) if (reference.equals(memory.sourceReference))
                throw new IllegalStateException("This observation has already been saved");
            Memory memory = createMemory(MEMORY_FACT, content, MEMORY_SOURCE_CONSOLIDATION, reference, expiresAt);
            database.setTransactionSuccessful();
            return memory;
        } finally { end(database); }
    }

    void updateMemory(String id, String kind, String content, String source, String sourceReference) throws Exception {
        Memory current = getMemory(id);
        if (current == null) throw new IllegalArgumentException("Memory not found: " + id);
        updateMemoryChecked(current, kind, content, source, sourceReference, current.expiresAt, false);
    }

    void reviseMemory(Memory expected, String content, long expiresAt) throws Exception {
        if (expected == null) throw new IllegalArgumentException("Memory is required");
        updateMemoryChecked(expected, expected.kind, content, expected.source, expected.sourceReference, expiresAt, true);
    }

    private Memory getMemory(String id) throws Exception {
        try (Cursor cursor = getReadableDatabase().query("memories", new String[]{"kind", "created_at", "updated_at", "sealed_payload"},
                "id=?", new String[]{id}, null, null, null)) {
            if (!cursor.moveToFirst()) return null;
            return memoryFromPayload(id, cursor.getString(0), cursor.getLong(1), cursor.getLong(2),
                unseal(memoryPlace(id), cursor.getBlob(3)));
        }
    }

    private void updateMemoryChecked(Memory expected, String kind, String content, String source, String sourceReference, long expiresAt, boolean userEdit) throws Exception {
        if (expiresAt < 0) throw new IllegalArgumentException("Memory expiration must be non-negative");
        String normalized = validateMemory(kind, content);
        String reference = sourceReference == null ? "" : sourceReference.trim();
        if (!MEMORY_SOURCE_USER.equals(source) && !MEMORY_SOURCE_TRACEWEAVE.equals(source)
                && !MEMORY_SOURCE_CONSOLIDATION.equals(source))
            throw new IllegalArgumentException("Choose a valid memory source");
        if (reference.length() > 512) throw new IllegalArgumentException("Memory source references are limited to 512 characters");
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            Memory current = getMemory(expected.id);
            if (current == null || current.updatedAt != expected.updatedAt || current.expiresAt != expected.expiresAt || current.userEdited != expected.userEdited
                    || !current.kind.equals(expected.kind) || !current.content.equals(expected.content)
                    || !current.source.equals(expected.source) || !current.sourceReference.equals(expected.sourceReference))
                throw new IllegalStateException("Memory changed or was deleted; review it again");
            if (current.updatedAt == Long.MAX_VALUE) throw new IllegalStateException("Memory timestamp cannot be advanced");
            recordMemoryHistory(database, current);
            long now = Math.max(nextLocalClock(), current.updatedAt + 1);
            boolean edited = current.userEdited || (userEdit && !current.content.equals(normalized));
            byte[] sealed = seal(memoryPlace(current.id), memoryPayload(normalized, source, reference, expiresAt, edited));
            ContentValues values = new ContentValues();
            values.put("kind", kind);
            values.put("updated_at", now);
            values.put("sealed_payload", sealed);
            database.update("memories", values, "id=?", new String[]{current.id});
            // Without a version row the edit would be invisible to sync, and the next merge
            // from a peer would silently restore the old content.
            java.util.TreeMap<String, Long> clock = new java.util.TreeMap<>();
            clock.put(localActor(), now);
            replaceMemoryVersions(database, current.id, java.util.Collections.singletonList(
                new MemoryMerge.Version(clock, contentMac(normalized), false)));
            database.setTransactionSuccessful();
        } finally { end(database); }
    }

    private static final int MEMORY_HISTORY_LIMIT = 5;

    private void recordMemoryHistory(SQLiteDatabase database, Memory memory) throws Exception {
        if (memory == null) return;
        database.insertOrThrow("memory_history", null, historyValues(keys, UUID.randomUUID().toString(), memory.id,
            System.currentTimeMillis(), historyPayload(memory.content, memory.source,
                memory.sourceReference == null ? "" : memory.sourceReference, memory.expiresAt, memory.userEdited)));
        // Keep only the newest snapshots; the table must not grow without bound.
        database.execSQL("DELETE FROM memory_history WHERE memory_id=? AND id NOT IN "
            + "(SELECT id FROM memory_history WHERE memory_id=? ORDER BY id DESC LIMIT ?)",
            new Object[]{memory.id, memory.id, MEMORY_HISTORY_LIMIT});
    }

    /** For an audit event about {@code sha256}; {@code use} keeps equal texts in other events apart. */
    String auditMac(String use, String sha256) throws Exception {
        getReadableDatabase();
        return KeyedMac.audit(keys.content(), use, sha256);
    }

    static byte[] historyPayload(String content, String source, String reference, long expiresAt, boolean userEdited)
            throws Exception {
        return memoryPayload(content, source, reference, expiresAt, userEdited);
    }

    static ContentValues historyValues(StoreKeys keys, String rowId, String memoryId, long recordedAt, byte[] payload)
            throws Exception {
        ContentValues values = new ContentValues();
        values.put("row_id", rowId);
        values.put("memory_id", memoryId);
        values.put("recorded_at", recordedAt);
        values.put("sealed_payload", SealedBlob.seal(keys, StoreKeys.CURRENT, payload,
            historyPlace(rowId, memoryId, recordedAt)));
        return values;
    }

    /** The cursor holds row_id, memory_id, recorded_at and sealed_payload. */
    static byte[] openHistory(StoreKeys keys, Cursor cursor) throws Exception {
        return SealedBlob.open(keys, cursor.getBlob(3),
            historyPlace(cursor.getString(0), cursor.getString(1), cursor.getLong(2)));
    }

    /** A deleted memory leaves no copies of its text behind, only the marker that it was deleted. */
    private void forgetContent(SQLiteDatabase database, String memoryId) {
        database.delete("memory_history", "memory_id=?", new String[]{memoryId});
        deleteCandidates(database, memoryId);
    }

    static final class MemorySnapshot {
        final String content;
        final String source;
        final String sourceReference;
        final long expiresAt;
        final boolean userEdited;
        final long recordedAt;

        MemorySnapshot(String content, String source, String sourceReference, long expiresAt,
                       boolean userEdited, long recordedAt) {
            this.content = content;
            this.source = source;
            this.sourceReference = sourceReference == null ? "" : sourceReference;
            this.expiresAt = expiresAt;
            this.userEdited = userEdited;
            this.recordedAt = recordedAt;
        }
    }

    /** Previous contents of one memory, newest first. */
    java.util.List<MemorySnapshot> listMemoryHistory(String memoryId) {
        java.util.ArrayList<MemorySnapshot> snapshots = new java.util.ArrayList<>();
        try (Cursor cursor = getReadableDatabase().query("memory_history",
                new String[]{"row_id", "memory_id", "recorded_at", "sealed_payload"},
                "memory_id=?", new String[]{memoryId}, null, null, "id DESC",
                String.valueOf(MEMORY_HISTORY_LIMIT))) {
            while (cursor.moveToNext()) {
                try {
                    Memory old = memoryFromPayload(memoryId, MEMORY_FACT, 0, 0, openHistory(keys, cursor));
                    snapshots.add(new MemorySnapshot(old.content, old.source, old.sourceReference, old.expiresAt,
                        old.userEdited, cursor.getLong(2)));
                } catch (Exception unreadable) {
                    skippedUndecryptable++;
                }
            }
        }
        return snapshots;
    }

    /** Restores one previous snapshot; the current content is recorded in the history first. */
    void restoreMemorySnapshot(String memoryId, MemorySnapshot snapshot) throws Exception {
        if (snapshot == null) throw new IllegalArgumentException("Snapshot is required");
        Memory current = getMemory(memoryId);
        if (current == null) throw new IllegalArgumentException("Memory not found: " + memoryId);
        updateMemoryChecked(current, current.kind, snapshot.content, snapshot.source,
            snapshot.sourceReference, snapshot.expiresAt, true);
    }

    List<Memory> listMemories() throws Exception {
        ArrayList<Memory> memories = new ArrayList<>();
        try (Cursor cursor = getReadableDatabase().query(
                "memories", new String[]{"id", "kind", "created_at", "updated_at", "sealed_payload"},
                null, null, null, null, "updated_at DESC")) {
            skippedUndecryptable = 0;
            while (cursor.moveToNext()) {
                String id = cursor.getString(0);
                try {
                    memories.add(memoryFromPayload(id, cursor.getString(1), cursor.getLong(2), cursor.getLong(3),
                        unseal(memoryPlace(id), cursor.getBlob(4))));
                } catch (Exception unreadable) {
                    skippedUndecryptable++;
                    android.util.Log.w("AgentStore", "Skipping an unreadable memory row");
                }
            }
        }
        return memories;
    }

    void deleteMemory(String memoryId) throws Exception {
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            long now = nextLocalClock();
            addTombstone(database, "memory", memoryId, now);
            int deleted = database.delete("memories", "id=?", new String[]{memoryId});
            if (deleted == 0) throw new IllegalArgumentException("Memory no longer exists");
            forgetContent(database, memoryId);
            java.util.TreeMap<String, Long> clock = new java.util.TreeMap<>();
            clock.put(localActor(), now);
            replaceMemoryVersions(database, memoryId, java.util.Collections.singletonList(
                new MemoryMerge.Version(clock, null, true)));
            database.setTransactionSuccessful();
        } finally {
            end(database);
        }
    }

    void deleteMemoriesReviewed(List<Memory> expected) throws Exception {
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            java.util.HashSet<String> ids = new java.util.HashSet<>();
            for (Memory item : expected) {
                if (item == null || !ids.add(item.id)) throw new IllegalArgumentException("Invalid memory selection");
                Memory current = getMemory(item.id);
                if (current == null || current.updatedAt != item.updatedAt || current.expiresAt != item.expiresAt || current.userEdited != item.userEdited
                        || !current.kind.equals(item.kind) || !current.content.equals(item.content)
                        || !current.source.equals(item.source) || !current.sourceReference.equals(item.sourceReference))
                    throw new IllegalStateException("A memory changed or was deleted; review the selection again");
            }
            long now = nextLocalClock();
            for (Memory item : expected) {
                addTombstone(database, "memory", item.id, now);
                database.delete("memories", "id=?", new String[]{item.id});
                forgetContent(database, item.id);
                java.util.TreeMap<String, Long> clock = new java.util.TreeMap<>();
                clock.put(localActor(), now);
                replaceMemoryVersions(database, item.id, java.util.Collections.singletonList(
                    new MemoryMerge.Version(clock, null, true)));
            }
            database.setTransactionSuccessful();
        } finally { end(database); }
    }

    List<Task> memoryReferences(String memoryId) throws Exception {
        ArrayList<Task> references = new ArrayList<>();
        for (Task task : listTasks()) {
            if (task.plan != null && !task.plan.context.isEmpty()) {
                JSONObject workflow = new JSONObject(task.plan.context).optJSONObject("workflow");
                if (workflow != null && memoryId.equals(workflow.optString("id"))) { references.add(task); continue; }
            }
            for (Memory memory : TaskContext.memories(task.plan)) {
                if (memoryId.equals(memory.id)) { references.add(task); break; }
            }
        }
        return references;
    }

    /** What an export would contain now. */
    static final class ExportScope {
        final int memories;
        final int tasks;
        final int tombstones;
        /** Records that cannot be read or that no import would accept. */
        final int omitted;
        final int auditCarried;
        final int auditTotal;
        /** One of the words of {@link ArchiveAudit}, or empty if the whole trail goes along. */
        final String auditReason;
        /** The chain head the user can keep as proof; empty if the trail proves nothing. */
        final String proofHead;

        private ExportScope(MemoryArchive.Data data) {
            memories = data.memories.size();
            tasks = data.tasks.size();
            tombstones = data.tombstones.size();
            omitted = data.omitted;
            auditCarried = data.audit.size();
            auditTotal = data.auditTotal;
            auditReason = data.auditReason;
            proofHead = ArchiveAudit.broken(auditReason) ? "" : data.auditHead;
        }
    }

    ExportScope exportScope() throws Exception {
        SQLiteDatabase database = getReadableDatabase();
        MemoryArchive.Data data = new MemoryArchive.Data();
        begin(database);
        try {
            collectRecords(database, data);
            collectTrail(database, data);
            database.setTransactionSuccessful();
        } finally { end(database); }
        return new ExportScope(data);
    }

    /**
     * One damaged row must not keep the user from saving the others, so it is counted and left out.
     * A key store that fails now is an error: the same export may work later. An archive needs times
     * in order, which a clock that was set back does not give; that alone costs no record.
     */
    private void collectRecords(SQLiteDatabase database, MemoryArchive.Data data) throws Exception {
        try (Cursor cursor = database.query(
                "tasks", new String[]{"id", "created_at", "updated_at", "status", "sealed_payload",
                    "job_id", "execution_version", "execution_step"},
                null, null, null, null, "updated_at DESC")) {
            while (cursor.moveToNext()) {
                byte[] payload = unsealOrNull(taskPlace(cursor.getString(0)), cursor.getBlob(4));
                Task task = null;
                try {
                    if (payload != null) task = taskFromPayload(cursor, Math.max(cursor.getLong(1), cursor.getLong(2)), payload);
                } catch (org.json.JSONException | RuntimeException invalid) {
                    // Counted below.
                }
                if (task != null && MemoryArchive.accepts(task)) data.tasks.add(task);
                else data.omitted++;
            }
        }
        try (Cursor cursor = database.query(
                "memories", new String[]{"id", "kind", "created_at", "updated_at", "sealed_payload"},
                null, null, null, null, "updated_at DESC")) {
            while (cursor.moveToNext()) {
                String id = cursor.getString(0);
                byte[] payload = unsealOrNull(memoryPlace(id), cursor.getBlob(4));
                Memory memory = null;
                try {
                    if (payload != null) memory = memoryFromPayload(id, cursor.getString(1), cursor.getLong(2),
                        Math.max(cursor.getLong(2), cursor.getLong(3)), payload);
                } catch (RuntimeException invalid) {
                    // Counted below.
                }
                if (memory != null && MemoryArchive.accepts(memory)) data.memories.add(memory);
                else data.omitted++;
            }
        }
        try (Cursor cursor = database.query("tombstones", new String[]{"entity_type", "entity_id", "deleted_at"},
                null, null, null, null, "deleted_at ASC")) {
            while (cursor.moveToNext()) {
                if (MemoryArchive.isRecordId(cursor.getString(1)))
                    data.tombstones.add(new Tombstone(cursor.getString(0), cursor.getString(1), cursor.getLong(2)));
                else data.omitted++;
            }
        }
    }

    /** Null if the value is damaged for good. */
    private byte[] unsealOrNull(String[] place, byte[] sealed) throws Exception {
        try {
            return unseal(place, sealed);
        } catch (Exception error) {
            if (RowMigration.isDamaged(error)) return null;
            throw error;
        }
    }

    /**
     * The part of the audit trail that an import can check: a broken trail must not make the backup
     * useless. The archive says why something is missing or proves nothing.
     */
    private void collectTrail(SQLiteDatabase database, MemoryArchive.Data data) {
        // Chain order is insertion order (rowid). Sorting by occurred_at produced archives whose
        // declared head could not be reproduced whenever two rows shared a millisecond or the
        // clock moved backwards.
        ArrayList<AuditEvent> rows = new ArrayList<>();
        try (Cursor cursor = database.rawQuery("SELECT id, task_id, occurred_at, event, prev_hash, hash, digest_version, origin "
                + "FROM audit ORDER BY rowid", null)) {
            while (cursor.moveToNext()) {
                rows.add(new AuditEvent(cursor.getString(0), cursor.getString(1), cursor.getLong(2),
                    cursor.getString(3), cursor.getString(4), cursor.getString(5), cursor.getInt(6),
                    cursor.getString(7)));
            }
        }
        int verified = ArchiveAudit.verifiableFrom(auditRows(rows));
        for (int index = verified; index < rows.size(); index++)
            if (!MemoryArchive.accepts(rows.get(index))) verified = index + 1;
        int budget = Math.max(0, MemoryArchive.MAX_RECORDS - data.tombstones.size() - data.tasks.size() - data.memories.size());
        int first = Math.max(rows.size() - budget, verified);
        // The size limit never hides a worse reason.
        if (verified > 0 || !ArchiveAudit.fromStart(auditRows(rows))) data.auditReason = ArchiveAudit.ROWS_UNVERIFIED;
        else if (anchorProblem(database) != null) data.auditReason = ArchiveAudit.ANCHOR_BROKEN;
        else if (first > 0) data.auditReason = ArchiveAudit.SIZE_LIMIT;
        data.audit.addAll(rows.subList(first, rows.size()));
        data.auditTrimmed = first > 0;
        data.auditTotal = rows.size();
        if (!data.audit.isEmpty()) {
            data.auditHead = data.audit.get(data.audit.size() - 1).hash;
            data.auditCount = data.audit.size();
        }
    }

    /** An archive and what the user has to know about it. */
    static final class Export {
        final byte[] archive;
        final ExportScope scope;

        private Export(byte[] archive, ExportScope scope) {
            this.archive = archive;
            this.scope = scope;
        }
    }

    byte[] exportArchive(char[] passphrase) throws Exception {
        return export(passphrase).archive;
    }

    Export export(char[] passphrase) throws Exception {
        SQLiteDatabase database = getReadableDatabase();
        MemoryArchive.Data data = new MemoryArchive.Data();
        begin(database);
        try {
            collectRecords(database, data);
            collectTrail(database, data);
            data.exportedAt = System.currentTimeMillis();
            database.setTransactionSuccessful();
        } finally { end(database); }
        byte[] archive = MemoryArchive.encrypt(data, passphrase);
        requireRestorable(archive, passphrase, data);
        if (data.omitted > 0) {
            try {
                appendSystemAudit("archive_export_incomplete:left_out=" + data.omitted);
            } catch (RuntimeException error) {
                // A broken trail or full storage must not cost the user the backup; the archive and the
                // screen name the number as well.
                android.util.Log.w("AgentStore", "The incomplete export could not be recorded");
            }
        }
        return new Export(archive, new ExportScope(data));
    }

    /** Opens the sealed archive like an import does, before anybody is told that a backup exists. */
    private void requireRestorable(byte[] archive, char[] passphrase, MemoryArchive.Data data) throws Exception {
        try {
            MemoryArchive.Data back = MemoryArchive.decrypt(new java.io.ByteArrayInputStream(archive), passphrase, false);
            verifyArchiveAudit(back);
            if (back.tasks.size() == data.tasks.size() && back.memories.size() == data.memories.size()
                && back.tombstones.size() == data.tombstones.size() && back.audit.size() == data.audit.size()
                && back.auditReason.equals(data.auditReason)) return;
        } catch (java.io.IOException | org.json.JSONException | RuntimeException error) {
            // Reported below without the text of the error, which could quote a record.
        }
        throw new java.io.IOException(T.s("archive.readback_failed", false));
    }

    ImportResult importArchive(java.io.InputStream input, char[] passphrase, boolean preferArchiveMemories) throws Exception {
        MemoryArchive.Data data = MemoryArchive.decrypt(input, passphrase, false);
        verifyArchiveAudit(data);
        return importArchiveData(data, preferArchiveMemories, null, null);
    }

    static final class ArchiveConflict {
        /** Null if the local copy is damaged for good. */
        final Memory local;
        final Memory incoming;
        ArchiveConflict(Memory local, Memory incoming) { this.local = local; this.incoming = incoming; }
    }

    static final class ArchiveReview {
        private final MemoryArchive.Data data;
        final Map<String, ArchiveConflict> conflicts;
        private final Map<String, String> deletionSnapshots;
        final int localMemoryDeletions;
        final int localTaskDeletions;
        /** Tasks whose local copy is damaged for good; the import puts the archive copy in its place. */
        final Set<String> damagedTasks;

        /** True for an archive in one of the old formats. */
        boolean legacy() {
            return data.containerVersion != ArchiveContainer.CURRENT;
        }

        /** How many records the exporting device had to leave out. */
        int omitted() {
            return data.omitted;
        }

        /** What this device found out about the audit history in the archive; a word of {@link ArchiveAudit}. */
        String auditChecked() {
            return data.auditChecked;
        }

        int auditCarried() {
            return data.audit.size();
        }

        /** What the exporting device says about its trail, or empty. Only a hint: nothing here proves it. */
        String auditStated() {
            return data.auditReason;
        }

        int auditTotalStated() {
            return data.auditTotal;
        }

        private ArchiveReview(MemoryArchive.Data data, Map<String, ArchiveConflict> conflicts, Set<String> damagedTasks,
                              Map<String, String> deletionSnapshots, int localMemoryDeletions, int localTaskDeletions) {
            this.data = data;
            this.conflicts = java.util.Collections.unmodifiableMap(conflicts);
            this.damagedTasks = java.util.Collections.unmodifiableSet(damagedTasks);
            this.deletionSnapshots = java.util.Collections.unmodifiableMap(deletionSnapshots);
            this.localMemoryDeletions = localMemoryDeletions;
            this.localTaskDeletions = localTaskDeletions;
        }
    }

    /** @param legacyConfirmed the user agreed to read an archive in one of the old formats */
    ArchiveReview reviewArchive(java.io.InputStream input, char[] passphrase, boolean legacyConfirmed) throws Exception {
        MemoryArchive.Data data = MemoryArchive.decrypt(input, passphrase, legacyConfirmed);
        verifyArchiveAudit(data);
        SQLiteDatabase database = getReadableDatabase();
        begin(database);
        try {
            Map<String, ArchiveConflict> conflicts = archiveConflicts(database, data);
            Map<String, String> deletions = deletionSnapshots(database, data);
            int memories = 0, tasks = 0;
            for (Tombstone item : data.tombstones) {
                if ("memory".equals(item.entityType) && exists(database, "memories", item.entityId)) memories++;
                if ("task".equals(item.entityType) && exists(database, "tasks", item.entityId)) tasks++;
            }
            database.setTransactionSuccessful();
            return new ArchiveReview(data, conflicts, damagedTasks(database, data), deletions, memories, tasks);
        } finally { end(database); }
    }

    ImportResult importReviewedArchive(ArchiveReview review, Map<String, Boolean> choices) throws Exception {
        if (review == null || choices == null) throw new IllegalArgumentException("A choice for every reviewed conflict is required");
        Map<String, Boolean> snapshot = new LinkedHashMap<>(choices);
        if (!snapshot.keySet().equals(review.conflicts.keySet()) || snapshot.containsValue(null))
            throw new IllegalArgumentException("A choice for every reviewed conflict is required");
        return importArchiveData(review.data, false, review, snapshot);
    }

    /**
     * The archive declares the head of its own audit rows; recomputing the chain over
     * those rows catches an edit that did not also update the declared head.
     */
    private void verifyArchiveAudit(MemoryArchive.Data data) throws Exception {
        ArchiveAudit.Verdict verdict = ArchiveAudit.verify(data.auditHead, data.auditCount, auditRows(data.audit));
        if (!verdict.verified && "no_head".equals(verdict.reason)) {
            // No rows, or an archive from before the chain: import it, but say that nothing was verified.
            data.auditChecked = data.audit.isEmpty() ? ArchiveAudit.NO_HISTORY : ArchiveAudit.UNVERIFIED;
            return;
        }
        if (!verdict.verified) throw new java.io.IOException(T.s("archive.audit_mismatch", false));
        data.auditChecked = ArchiveAudit.fromStart(auditRows(data.audit)) ? ArchiveAudit.FROM_START : ArchiveAudit.LATER_PART;
    }

    private static List<ArchiveAudit.Row> auditRows(List<AuditEvent> events) {
        ArrayList<ArchiveAudit.Row> rows = new ArrayList<>();
        for (AuditEvent event : events) rows.add(new ArchiveAudit.Row(event.id, event.taskId, event.occurredAt,
            event.event, event.prevHash, event.hash, event.digestVersion, event.origin));
        return rows;
    }

    private Map<String, ArchiveConflict> archiveConflicts(SQLiteDatabase database, MemoryArchive.Data data) throws Exception {
        Set<String> deleted = new HashSet<>();
        for (Tombstone tombstone : data.tombstones) if ("memory".equals(tombstone.entityType)) deleted.add(tombstone.entityId);
        Map<String, ArchiveConflict> conflicts = new LinkedHashMap<>();
        for (Memory incoming : data.memories) {
            if (deleted.contains(incoming.id) || hasTombstone(database, "memory", incoming.id)) continue;
            Memory local = damaged(database, "memories", incoming.id) ? null : getMemory(incoming.id);
            if (local == null ? exists(database, "memories", incoming.id) : !sameMemory(local, incoming))
                conflicts.put(incoming.id, new ArchiveConflict(local, incoming));
        }
        return conflicts;
    }

    private Set<String> damagedTasks(SQLiteDatabase database, MemoryArchive.Data data) throws Exception {
        Set<String> tasks = new HashSet<>();
        for (Task incoming : data.tasks)
            if (!hasTombstone(database, "task", incoming.id) && damaged(database, "tasks", incoming.id)) tasks.add(incoming.id);
        return tasks;
    }

    private static String taskStatus(SQLiteDatabase database, String id) {
        try (Cursor cursor = database.query("tasks", new String[]{"status"}, "id=?", new String[]{id}, null, null, null)) {
            return cursor.moveToFirst() ? cursor.getString(0) : "";
        }
    }

    /** The steps whose external action was handed off, with the attempt, as the audit trail of the
     *  task has it. Not those that this device then failed to start. */
    private static java.util.TreeMap<Integer, String> dispatchedSteps(SQLiteDatabase database, String id) {
        java.util.TreeMap<Integer, String> steps = new java.util.TreeMap<>();
        try (Cursor cursor = database.query("audit", new String[]{"event", "origin"}, "task_id=? AND (event LIKE 'action_%' OR event='document_picker_cancelled')",
                new String[]{id}, null, null, "rowid ASC")) {
            while (cursor.moveToNext()) {
                if ("document_picker_cancelled".equals(cursor.getString(0))) {
                    // Nothing was written. A document task has one step.
                    if ("local".equals(cursor.getString(1))) steps.remove(0);
                    continue;
                }
                java.util.regex.Matcher step = ACTION_STEP.matcher(cursor.getString(0));
                if (!step.matches()) continue;
                int index = Integer.parseInt(step.group(2)) - 1;
                if ("handed_off".equals(step.group(1))) steps.put(index, step.group(3));
                // A failure in the history of another device may belong to an earlier attempt.
                else if ("local".equals(cursor.getString(1))) steps.remove(index);
            }
        }
        return steps;
    }

    /** Whether the trail reaches back to the creation of the task. Only its oldest rows are ever missing. */
    private static boolean trailIsComplete(SQLiteDatabase database, String id) {
        try (Cursor cursor = database.query("audit", new String[]{"event"}, "task_id=? AND event='task_created'",
                new String[]{id}, null, null, null)) {
            return cursor.moveToFirst();
        }
    }

    /** Keeps the attempt, without which the effect could never be verified later. */
    private static ExecutionPlan.Step unknownStep(ExecutionPlan.Step step, String taskId, String attempt) throws Exception {
        if (attempt.isEmpty()) return unknownStep(step);
        JSONObject value = step.observation.isEmpty() ? new JSONObject() : new JSONObject(step.observation);
        value.put("attemptId", attempt).put("taskId", taskId);
        return unknownStep(step.withStatusAndObservation(step.status, value.toString(), step.executedAt));
    }

    /** True if the row exists and can never be opened again. Throws if the key store fails now. */
    private boolean damaged(SQLiteDatabase database, String table, String id) throws Exception {
        try (Cursor cursor = database.query(table, new String[]{"sealed_payload"}, "id=?", new String[]{id}, null, null, null)) {
            return cursor.moveToFirst() && unsealOrNull(place(table, id), cursor.getBlob(0)) == null;
        }
    }

    private Map<String, String> deletionSnapshots(SQLiteDatabase database, MemoryArchive.Data data) throws Exception {
        Map<String, String> snapshots = new LinkedHashMap<>();
        for (Tombstone item : data.tombstones) {
            String table = "memory".equals(item.entityType) ? "memories" : "tasks";
            java.security.MessageDigest digest = java.security.MessageDigest.getInstance("SHA-256");
            hashRows(digest, database, table, "id=?", item.entityId, null);
            if ("task".equals(item.entityType)) hashRows(digest, database, "audit", "task_id=?", item.entityId, "id ASC");
            StringBuilder result = new StringBuilder();
            for (byte value : digest.digest()) result.append(String.format(java.util.Locale.ROOT, "%02x", value & 255));
            snapshots.put(item.entityType + ":" + item.entityId, result.toString());
        }
        return snapshots;
    }

    private static void hashRows(java.security.MessageDigest digest, SQLiteDatabase database, String table,
                                 String selection, String id, String order) {
        try (Cursor cursor = database.query(table, null, selection, new String[]{id}, null, null, order)) {
            while (cursor.moveToNext()) {
                digest.update((byte) 1);
                for (int i = 0; i < cursor.getColumnCount(); i++) {
                    int type = cursor.getType(i);
                    byte[] value = type == Cursor.FIELD_TYPE_NULL ? new byte[0] : type == Cursor.FIELD_TYPE_BLOB
                        ? cursor.getBlob(i) : cursor.getString(i).getBytes(StandardCharsets.UTF_8);
                    digest.update((byte) type);
                    digest.update(ByteBuffer.allocate(4).putInt(value.length).array());
                    digest.update(value);
                }
            }
        }
        digest.update((byte) 0);
    }

    private static boolean sameMemory(Memory a, Memory b) {
        return a.id.equals(b.id) && a.kind.equals(b.kind) && a.content.equals(b.content)
            && a.source.equals(b.source) && a.sourceReference.equals(b.sourceReference)
            && a.createdAt == b.createdAt && a.updatedAt == b.updatedAt
            && a.expiresAt == b.expiresAt && a.userEdited == b.userEdited;
    }

    /**
     * Imported events are history from another device; they still have to join this
     * device's chain, otherwise the first imported row starts with an empty hash and
     * every verification reports tampering.
     */
    private void appendImportedAudit(SQLiteDatabase database, AuditEvent event) {
        try (Cursor existing = database.rawQuery("SELECT 1 FROM audit WHERE id=?", new String[]{event.id})) {
            if (existing.moveToFirst()) return;
        }
        insertAudit(database, event.id, event.taskId, event.occurredAt, event.event, "imported");
    }

    /** The row and the anchor over it change in one transaction, or not at all. */
    private void insertAudit(SQLiteDatabase database, String id, String taskId, long occurredAt, String event,
                             String origin) {
        String previous = lastAuditHash(database);
        String hash = AuditChain.digest(previous, id, taskId, occurredAt, event, origin);
        // Throws if the rows do not match the anchor or the device key is missing.
        AuditAnchor.State next = anchors.append(anchorRow(database), rowCount(database), previous, hash);
        ContentValues values = new ContentValues();
        values.put("id", id);
        values.put("task_id", taskId);
        values.put("occurred_at", occurredAt);
        values.put("event", event);
        values.put("prev_hash", previous);
        values.put("hash", hash);
        values.put("digest_version", AuditChain.CURRENT_DIGEST_VERSION);
        // History imported from an archive is shown with its origin, never as local evidence.
        values.put("origin", origin);
        database.insertOrThrow("audit", null, values);
        storeAnchor(database, next);
    }

    private ImportResult importArchiveData(MemoryArchive.Data data, boolean preferArchiveMemories,
            ArchiveReview review, Map<String, Boolean> choices) throws Exception {
        SQLiteDatabase database = getWritableDatabase();
        int tasksImported = 0;
        int memoriesImported = 0;
        int tombstonesApplied = 0;
        int memoryConflicts = 0;
        int memoriesReplaced = 0;
        int recordsSkipped = 0;
        begin(database);
        try {
            if (review != null) {
                if (!review.deletionSnapshots.equals(deletionSnapshots(database, data)))
                    throw new IllegalStateException("Records affected by archive deletions changed; review again");
                Map<String, ArchiveConflict> current = archiveConflicts(database, data);
                if (!current.keySet().equals(review.conflicts.keySet())) throw new IllegalStateException("Memory conflicts changed since review");
                for (String id : current.keySet()) {
                    Memory now = current.get(id).local, seen = review.conflicts.get(id).local;
                    if (now == null || seen == null ? now != seen : !sameMemory(now, seen))
                        throw new IllegalStateException("Memory conflicts changed since review");
                }
                if (!review.damagedTasks.equals(damagedTasks(database, data)))
                    throw new IllegalStateException("Damaged tasks changed since review");
            }
            for (Tombstone tombstone : data.tombstones) {
                boolean newTombstone = addTombstone(database, tombstone.entityType, tombstone.entityId, tombstone.deletedAt);
                int deleted;
                if ("task".equals(tombstone.entityType)) {
                    deleted = database.delete("tasks", "id=?", new String[]{tombstone.entityId});
                    if (deleted > 0) appendAudit(database, tombstone.entityId, "task_deleted_from_archive",
                        System.currentTimeMillis());
                } else {
                    deleted = database.delete("memories", "id=?", new String[]{tombstone.entityId});
                    forgetContent(database, tombstone.entityId);
                }
                if (newTombstone || deleted > 0) tombstonesApplied++;
            }

            Set<String> importedTaskIds = new HashSet<>();
            for (Task task : data.tasks) {
                if (hasTombstone(database, "task", task.id)) {
                    recordsSkipped++;
                    continue;
                }
                String lostStatus = "";
                java.util.TreeMap<Integer, String> dispatched = new java.util.TreeMap<>();
                boolean lostHistory = false;
                if (exists(database, "tasks", task.id)) {
                    if (!(review == null ? preferArchiveMemories && damaged(database, "tasks", task.id)
                            : review.damagedTasks.contains(task.id))) {
                        recordsSkipped++;
                        continue;
                    }
                    lostStatus = taskStatus(database, task.id);
                    dispatched = dispatchedSteps(database, task.id);
                    lostHistory = !trailIsComplete(database, task.id);
                    database.delete("tasks", "id=?", new String[]{task.id});
                    appendAudit(database, task.id, "task_restored_from_archive", System.currentTimeMillis());
                }
                String importedStatus = ACTIVE.equals(task.status) ? PAUSED : task.status;
                int jobId = allocateJobId(database, task.id);
                int importedStep = task.executionStep;
                JSONObject payload = new JSONObject().put("title", task.title)
                    .put("checkpointNote", task.checkpointNote).put("result", task.result);
                ExecutionPlan importedPlan = DocumentAction.withoutLocalAccess(task.plan);
                if (importedPlan != null) importedPlan = importedPlan.withContext(TaskContext.imported(importedPlan.context));
                if (importedPlan != null && task.executionStep < importedPlan.totalSteps()) {
                    ExecutionPlan.Step step = importedPlan.steps.get(task.executionStep);
                    if (ExecutionPlan.STEP_HANDED_OFF.equals(step.status)) {
                        JSONObject observation = new JSONObject(step.observation);
                        observation.put("status", "outcome_unknown").put("verification", "none");
                        importedPlan = importedPlan.withStepUpdated(task.executionStep,
                            step.withStatusAndObservation(ExecutionPlan.STEP_UNKNOWN, observation.toString(), step.executedAt), task.executionStep);
                        importedStatus = OUTCOME_UNKNOWN;
                    }
                    if (DocumentAction.CAPABILITY.equals(step.capability)
                            && !ExecutionPlan.STEP_DRAFT_READY.equals(step.status) && !ExecutionPlan.STEP_CANCELLED.equals(step.status)
                            && !(ExecutionPlan.STEP_FAILED.equals(step.status)
                                && "launch_failed".equals(new JSONObject(step.observation).optString("status")))
                            && !DocumentAction.hasReceipt(new JSONObject(step.observation))) {
                        importedPlan = importedPlan.withStepUpdated(task.executionStep, unknownStep(step), task.executionStep);
                        importedStatus = OUTCOME_UNKNOWN;
                    }
                }
                int historicalAction = COMPLETED.equals(task.status) ? firstUnverifiedAction(importedPlan) : -1;
                if (historicalAction >= 0) {
                    importedPlan = importedPlan.withStepUpdated(historicalAction, unknownStep(importedPlan.steps.get(historicalAction)), historicalAction);
                    importedStep = historicalAction;
                    importedStatus = OUTCOME_UNKNOWN;
                }
                // The archive may be older than what this device did: the copy must not offer an action
                // again that was handed off here, nor revive a task that was cancelled.
                boolean unplanned = importedPlan == null || importedPlan.steps.isEmpty();
                if (OUTCOME_UNKNOWN.equals(lostStatus) || (COMPLETED.equals(lostStatus) && lostHistory && !COMPLETED.equals(task.status))) {
                    int open = firstUnverifiedAction(importedPlan);
                    if (open >= 0) dispatched.putIfAbsent(open, "");
                    else if (unplanned) importedStatus = OUTCOME_UNKNOWN;
                }
                for (Map.Entry<Integer, String> action : dispatched.descendingMap().entrySet()) {
                    int index = action.getKey();
                    ExecutionPlan.Step step = !unplanned && index >= 0 && index < importedPlan.totalSteps()
                        ? importedPlan.steps.get(index) : null;
                    if (step != null && step.isExternalAction()) {
                        if (ExecutionPlan.STEP_DONE.equals(step.status) || ExecutionPlan.STEP_UNKNOWN.equals(step.status)) continue;
                        importedPlan = importedPlan.withStepUpdated(index, unknownStep(step, task.id, action.getValue()), index);
                        importedStep = index;
                    }
                    // Without a matching step the archive has no plan yet, or another one.
                    importedStatus = OUTCOME_UNKNOWN;
                }
                if (CANCELLED.equals(lostStatus)) {
                    importedStatus = CANCELLED;
                    ExecutionPlan.Step step = !unplanned && importedStep < importedPlan.totalSteps() ? importedPlan.steps.get(importedStep) : null;
                    if (step != null && step.isExternalAction() && !ExecutionPlan.STEP_DONE.equals(step.status)
                            && !ExecutionPlan.STEP_UNKNOWN.equals(step.status))
                        importedPlan = importedPlan.withStepUpdated(importedStep,
                            step.withStatusAndObservation(ExecutionPlan.STEP_CANCELLED, step.observation, step.executedAt), importedStep);
                }
                if (importedPlan != null) payload.put("plan", importedPlan.toJson());
                ContentValues values = new ContentValues();
                values.put("id", task.id);
                values.put("created_at", task.createdAt);
                values.put("updated_at", task.updatedAt);
                values.put("status", importedStatus);
                values.put("job_id", jobId);
                values.put("execution_version", task.executionVersion);
                values.put("execution_step", importedStep);
                values.put("sealed_payload", seal(taskPlace(task.id), payload.toString().getBytes(StandardCharsets.UTF_8)));
                database.insertOrThrow("tasks", null, values);
                if (ACTIVE.equals(task.status)) appendAudit(database, task.id, "task_imported_paused", System.currentTimeMillis());
                if (OUTCOME_UNKNOWN.equals(importedStatus) && !OUTCOME_UNKNOWN.equals(task.status))
                    appendAudit(database, task.id, "imported_action_outcome_unknown", System.currentTimeMillis());
                tasksImported++;
                importedTaskIds.add(task.id);
            }
            for (AuditEvent event : data.audit) {
                if (!importedTaskIds.contains(event.taskId)) continue;
                appendImportedAudit(database, event);
            }

            for (Memory memory : data.memories) {
                if (hasTombstone(database, "memory", memory.id)) {
                    recordsSkipped++;
                    continue;
                }
                if (exists(database, "memories", memory.id)) {
                    if (review != null && !review.conflicts.containsKey(memory.id)) {
                        recordsSkipped++;
                        continue;
                    }
                    memoryConflicts++;
                    if (!(review == null ? preferArchiveMemories : Boolean.TRUE.equals(choices.get(memory.id)))) {
                        recordsSkipped++;
                        continue;
                    }
                    ContentValues values = new ContentValues();
                    values.put("kind", memory.kind);
                    values.put("created_at", memory.createdAt);
                    values.put("updated_at", memory.updatedAt);
                    values.put("sealed_payload", seal(memoryPlace(memory.id), memoryPayload(
                        memory.content, memory.source, memory.sourceReference, memory.expiresAt, memory.userEdited)));
                    database.update("memories", values, "id=?", new String[]{memory.id});
                    java.util.TreeMap<String, Long> replacedClock = new java.util.TreeMap<>();
                    replacedClock.put(localActor(), nextLocalClock());
                    replaceMemoryVersions(database, memory.id, java.util.Collections.singletonList(
                        new MemoryMerge.Version(replacedClock, contentMac(memory.content), false)));
                    memoriesReplaced++;
                    continue;
                }
                ContentValues values = new ContentValues();
                values.put("id", memory.id);
                values.put("kind", memory.kind);
                values.put("created_at", memory.createdAt);
                values.put("updated_at", memory.updatedAt);
                values.put("sealed_payload", seal(memoryPlace(memory.id), memoryPayload(
                    memory.content, memory.source, memory.sourceReference, memory.expiresAt, memory.userEdited)));
                database.insertOrThrow("memories", null, values);
                java.util.TreeMap<String, Long> importedClock = new java.util.TreeMap<>();
                importedClock.put(localActor(), nextLocalClock());
                replaceMemoryVersions(database, memory.id, java.util.Collections.singletonList(
                    new MemoryMerge.Version(importedClock, contentMac(memory.content), false)));
                memoriesImported++;
            }
            appendAudit(database, "system", (data.containerVersion == ArchiveContainer.CURRENT ? "archive_imported:taos"
                : "archive_imported_legacy:taos") + data.containerVersion + ":history=" + data.auditChecked
                + (data.auditReason.isEmpty() ? "" : ":stated=" + data.auditReason), System.currentTimeMillis());
            database.setTransactionSuccessful();
        } finally {
            end(database);
        }
        return new ImportResult(tasksImported, memoriesImported, tombstonesApplied,
            memoryConflicts, memoriesReplaced, recordsSkipped);
    }

    private static byte[] memoryPayload(String content, String source, String sourceReference) throws Exception {
        return memoryPayload(content, source, sourceReference, 0);
    }

    private static byte[] memoryPayload(String content, String source, String sourceReference, long expiresAt) throws Exception {
        return memoryPayload(content, source, sourceReference, expiresAt, false);
    }

    private static byte[] memoryPayload(String content, String source, String sourceReference, long expiresAt, boolean userEdited) throws Exception {
        return new JSONObject().put("format", MEMORY_PAYLOAD_FORMAT).put("content", content).put("source", source)
            .put("sourceReference", sourceReference).put("expiresAt", expiresAt).put("userEdited", userEdited).toString().getBytes(StandardCharsets.UTF_8);
    }

    private static Memory memoryFromPayload(String id, String kind, long createdAt, long updatedAt,
            byte[] plaintext) throws Exception {
        String decoded = new String(plaintext, StandardCharsets.UTF_8);
        try {
            JSONObject payload = new JSONObject(decoded);
            if (MEMORY_PAYLOAD_FORMAT.equals(payload.optString("format"))) {
                Object rawExpiry = payload.has("expiresAt") ? payload.get("expiresAt") : 0;
                if (!(rawExpiry instanceof Integer) && !(rawExpiry instanceof Long)) throw new IllegalStateException("Invalid memory expiration");
                long expiry = ((Number) rawExpiry).longValue();
                if (expiry < 0) throw new IllegalStateException("Invalid memory expiration");
                Object rawEdited = payload.has("userEdited") ? payload.get("userEdited") : false;
                if (!(rawEdited instanceof Boolean)) throw new IllegalStateException("Invalid memory edit marker");
                return new Memory(id, kind, payload.getString("content"),
                    payload.optString("source", MEMORY_SOURCE_USER), payload.optString("sourceReference", ""),
                    createdAt, updatedAt, expiry, (Boolean) rawEdited);
            }
        } catch (org.json.JSONException ignored) {}
        return new Memory(id, kind, decoded, MEMORY_SOURCE_USER, "", createdAt, updatedAt);
    }

    private static String validateMemory(String kind, String content) {
        if (!MEMORY_PREFERENCE.equals(kind) && !MEMORY_FACT.equals(kind) && !MEMORY_WORKFLOW.equals(kind))
            throw new IllegalArgumentException("Choose a valid memory type");
        String normalized = content == null ? "" : content.trim();
        if (normalized.isEmpty()) throw new IllegalArgumentException("Enter memory content");
        if (normalized.length() > 10000) throw new IllegalArgumentException("Memory entries are limited to 10000 characters");
        return normalized;
    }

    private static boolean addTombstone(SQLiteDatabase database, String entityType, String entityId, long deletedAt) {
        ContentValues values = new ContentValues();
        values.put("entity_type", entityType);
        values.put("entity_id", entityId);
        values.put("deleted_at", deletedAt);
        return database.insertWithOnConflict("tombstones", null, values, SQLiteDatabase.CONFLICT_IGNORE) != -1;
    }

    private static boolean hasTombstone(SQLiteDatabase database, String entityType, String entityId) {
        try (Cursor cursor = database.query("tombstones", new String[]{"entity_id"}, "entity_type=? AND entity_id=?",
                new String[]{entityType, entityId}, null, null, null)) {
            return cursor.moveToFirst();
        }
    }

    private static boolean exists(SQLiteDatabase database, String table, String id) {
        try (Cursor cursor = database.query(table, new String[]{"id"}, "id=?", new String[]{id}, null, null, null)) {
            return cursor.moveToFirst();
        }
    }

    private static int allocateJobId(SQLiteDatabase database, String taskId) {
        Set<Integer> allocated = new HashSet<>();
        try (Cursor cursor = database.query("tasks", new String[]{"job_id"}, null, null, null, null, null)) {
            while (cursor.moveToNext()) allocated.add(cursor.getInt(0));
        }
        return allocateJobId(taskId, allocated);
    }

    private static int allocateJobId(String taskId, Set<Integer> allocated) {
        int candidate = taskId.hashCode() & Integer.MAX_VALUE;
        if (candidate == 0) candidate = 1;
        while (allocated.contains(candidate)) candidate = candidate == Integer.MAX_VALUE ? 1 : candidate + 1;
        allocated.add(candidate);
        return candidate;
    }

    private static boolean isAllowedTransition(String from, String to) {
        if (QUEUED.equals(from)) return ACTIVE.equals(to) || CANCELLED.equals(to);
        if (ACTIVE.equals(from)) return QUEUED.equals(to) || PAUSED.equals(to)
            || WAITING_FOR_USER.equals(to) || FAILED.equals(to) || CANCELLED.equals(to);
        if (PAUSED.equals(from) || WAITING_FOR_USER.equals(from) || FAILED.equals(from))
            return ACTIVE.equals(to) || CANCELLED.equals(to);
        return false;
    }

    int tombstoneCount() {
        try (Cursor cursor = getReadableDatabase().query("tombstones", new String[]{"entity_id"},
                null, null, null, null, null)) {
            return cursor.getCount();
        }
    }

    void appendSystemAudit(String event) {
        SQLiteDatabase database = getWritableDatabase();
        begin(database);
        try {
            appendAudit(database, "system", event, System.currentTimeMillis());
            database.setTransactionSuccessful();
        } finally {
            end(database);
        }
    }

    private void appendAudit(SQLiteDatabase database, String taskId, String event, long occurredAt) {
        if (event == null || event.isEmpty() || event.length() > MAX_AUDIT_EVENT_LENGTH)
            throw new IllegalArgumentException("Task history event is invalid or too long");
        if (deferredAudit != null) {
            deferredAudit.add(new AuditEvent("", taskId, occurredAt, event));
            return;
        }
        insertAudit(database, UUID.randomUUID().toString(), taskId, occurredAt, event, "local");
    }

    private static int rowCount(SQLiteDatabase database) {
        try (Cursor cursor = database.rawQuery("SELECT COUNT(*) FROM audit", null)) {
            return cursor.moveToFirst() ? cursor.getInt(0) : 0;
        }
    }

    static String[] place(String table, String... row) {
        String[] place = new String[row.length + 2];
        place[0] = table;
        place[1] = "sealed_payload";
        System.arraycopy(row, 0, place, 2, row.length);
        return place;
    }

    private static String[] taskPlace(String id) {
        return place("tasks", id);
    }

    private static String[] memoryPlace(String id) {
        return place("memories", id);
    }

    private static String[] candidatePlace(String memoryId, String clock) {
        return place("memory_candidates", memoryId, clock);
    }

    private static String[] historyPlace(String rowId, String memoryId, long recordedAt) {
        return place("memory_history", rowId, memoryId, Long.toString(recordedAt));
    }

    private static String[] pairingPlace(String deviceId) {
        return new String[]{"pairings", "sealed_public_key", deviceId};
    }

    private byte[] seal(String[] place, byte[] plaintext) throws Exception {
        return SealedBlob.seal(keys, StoreKeys.CURRENT, plaintext, place);
    }

    private byte[] unseal(String[] place, byte[] sealed) throws Exception {
        return SealedBlob.open(keys, sealed, place);
    }
}
