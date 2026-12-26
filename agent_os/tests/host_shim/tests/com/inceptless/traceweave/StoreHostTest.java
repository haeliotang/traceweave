// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import static com.inceptless.traceweave.Checks.broken;
import static com.inceptless.traceweave.Checks.fails;
import static com.inceptless.traceweave.Checks.same;
import static com.inceptless.traceweave.Checks.that;

import android.content.Context;
import android.database.Cursor;
import android.database.sqlite.SQLiteDatabase;

import java.io.File;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.StandardCopyOption;
import java.util.List;

import javax.crypto.SecretKey;

/** The real AgentStore over a real SQLite file: storage, upgrade, audit trail and crashes. */
public final class StoreHostTest {
    private static final String NAME = "agent_os.db";
    private static File folder;
    private static int apps;

    public static void main(String[] args) throws Exception {
        folder = new File(args[0]);
        Checks.runAll(StoreHostTest.class);
    }

    /** A freshly installed app with an empty key store. */
    private static Context app() {
        KeystoreKeys.ENTRIES.clear();
        KeystoreKeys.broken = false;
        SQLiteDatabase.killBefore = null;
        SQLiteDatabase.killAfter = null;
        return new Context(new File(folder, "app-" + apps++));
    }

    private static File witness(Context context) {
        return new File(context.getNoBackupFilesDir(), "audit_witness.v2");
    }

    private static void copy(File from, File to) throws Exception {
        Files.copy(from.toPath(), to.toPath(), StandardCopyOption.REPLACE_EXISTING);
    }

    private static String value(SQLiteDatabase database, String sql) {
        try (Cursor cursor = database.rawQuery(sql, null)) {
            return cursor.moveToFirst() ? cursor.getString(0) : null;
        }
    }

    private static boolean contains(File file, String text) throws Exception {
        String content = new String(Files.readAllBytes(file.toPath()), StandardCharsets.ISO_8859_1);
        return content.contains(text);
    }

    private static boolean ok(AgentStore store) {
        return (Boolean) store.auditIntegrity().get("ok");
    }

    private static Object problem(AgentStore store) {
        return store.auditIntegrity().get("anchorProblem");
    }

    /** Edits the database file like somebody with a copy of it, without the app. */
    private static void tamper(Context context, String... statements) {
        Raw raw = new Raw(context);
        for (String statement : statements) raw.getWritableDatabase().execSQL(statement);
        raw.close();
    }

    private static final class Raw extends android.database.sqlite.SQLiteOpenHelper {
        Raw(Context context) { super(context, NAME, null, AgentStore.currentSchemaVersion()); }
        @Override public void onCreate(SQLiteDatabase database) { throw new IllegalStateException("no database"); }
        @Override public void onUpgrade(SQLiteDatabase database, int from, int to) { throw new IllegalStateException("old database"); }
    }

    private static AgentStore seeded(Context context) throws Exception {
        AgentStore store = new AgentStore(context);
        store.createTask("Task one");
        store.createMemory("fact", "Memory one");
        store.appendSystemAudit("first");
        store.appendSystemAudit("second");
        return store;
    }

    // Storage

    static void testNewStore() throws Exception {
        Context context = app();
        AgentStore store = seeded(context);
        same("Task one", store.listTasks().get(0).title, "task");
        AgentStore.Memory memory = store.listMemories().get(0);
        store.reviseMemory(memory, "Memory two", 0);
        store.reviseMemory(store.listMemories().get(0), "Memory three", 0);
        same("Memory two", store.listMemoryHistory(memory.id).get(0).content, "history, newest first");
        same("Memory one", store.listMemoryHistory(memory.id).get(1).content, "history");
        store.restoreMemorySnapshot(memory.id, store.listMemoryHistory(memory.id).get(1));
        same("Memory one", store.listMemories().get(0).content, "restored");
        that(ok(store), "audit trail");
        SQLiteDatabase database = store.getWritableDatabase();
        for (String table : new String[]{"tasks", "memories", "memory_history"})
            same("0202", value(database, "SELECT substr(hex(sealed_payload), 1, 4) FROM " + table), "version and key number in " + table);
        same(256 / 8, ((SecretKey) KeystoreKeys.ENTRIES.get(StoreKeys.STORAGE)).getEncoded().length, "key size");
        String plain = OldDatabase.sha256("Memory one");
        store.close();
        for (String text : new String[]{"Memory one", "Memory two", "Memory three", "Task one", plain})
            that(!contains(context.getDatabasePath(NAME), text), "not readable in the file: " + text);

        AgentStore again = new AgentStore(context);
        same("Memory one", again.listMemories().get(0).content, "after a restart");
        that(ok(again), "audit trail after a restart");
        again.close();
    }

    /** The keys are made when the database is opened, whatever the first operation is. */
    static void testFirstOperation() throws Exception {
        AgentStore store = new AgentStore(app());
        store.createMemory("fact", "Memory one");
        same(1, store.listMemories().size(), "a memory");
        store.close();
        store = new AgentStore(oldApp());
        store.createMemory("fact", "Memory one");
        same(3, store.listMemories().size(), "a memory in an old database");
        store.close();
    }

    static void testDeletedMemoryLeavesNothing() throws Exception {
        Context context = app();
        AgentStore store = seeded(context);
        AgentStore.Memory memory = store.listMemories().get(0);
        store.reviseMemory(memory, "Memory two", 0);
        store.deleteMemory(memory.id);
        same("0", value(store.getReadableDatabase(), "SELECT count(*) FROM memory_history"), "history is gone");
        same(1, store.tombstoneCount(), "the marker stays");
        that(store.exportSyncRecords().get(0).tombstone, "the deletion is synced");
        store.close();
    }

    static void testValuesCannotBeMoved() throws Exception {
        Context context = app();
        AgentStore store = seeded(context);
        store.createMemory("fact", "Memory two");
        AgentStore.Memory first = store.listMemories().get(0);
        store.reviseMemory(first, "Changed", 0);
        String id = first.id;
        store.close();
        tamper(context, "UPDATE memories SET sealed_payload=(SELECT sealed_payload FROM memories WHERE id<>'" + id
            + "') WHERE id='" + id + "'");
        AgentStore changed = new AgentStore(context);
        same(1, changed.listMemories().size(), "a row with the value of another row is not shown");
        same(1, changed.countUnreadableRows(), "but counted");
        changed.close();
        tamper(context, "UPDATE memories SET sealed_payload=(SELECT sealed_payload FROM memory_history LIMIT 1) WHERE id='" + id + "'");
        changed = new AgentStore(context);
        same(1, changed.listMemories().size(), "an older value of the same memory cannot be put back");
        changed.close();
        tamper(context, "UPDATE memory_history SET recorded_at=recorded_at+1");
        changed = new AgentStore(context);
        same(0, changed.listMemoryHistory(id).size(), "the time of a history row is authenticated");
        changed.close();
    }

    static void testMissingKeysFail() throws Exception {
        Context context = app();
        seeded(context).close();
        KeystoreKeys.broken = true;
        AgentStore store = new AgentStore(context);
        fails(Exception.class, () -> store.createMemory("fact", "x"), "the key store does not answer");
        broken("anchor_key_unavailable", () -> store.appendSystemAudit("x"), "no audit event without the key");
        store.close();
        KeystoreKeys.broken = false;
        AgentStore back = new AgentStore(context);
        that(ok(back), "nothing was changed meanwhile");
        same(1, back.listMemories().size(), "and nothing was lost");
        back.close();

        KeystoreKeys.ENTRIES.remove(StoreKeys.STORAGE);
        AgentStore lost = new AgentStore(context);
        fails(Exception.class, () -> lost.createMemory("fact", "x"), "a lost key is not replaced");
        that(!KeystoreKeys.ENTRIES.containsKey(StoreKeys.STORAGE), "no new key was made");
        lost.close();
    }

    // Audit trail

    static void testTamperingIsFoundAndBlocks() throws Exception {
        String newest = "(SELECT max(rowid) FROM audit)";
        String[][] attacks = {
            {"chain_truncated", "DELETE FROM audit WHERE rowid=" + newest},
            {"chain_truncated", "DELETE FROM audit WHERE rowid=(SELECT min(rowid) FROM audit)"},
            {"chain_truncated", "DELETE FROM audit"},
            {"chain_extended", "INSERT INTO audit SELECT 'x', task_id, occurred_at, event, hash, 'y', digest_version, origin FROM audit WHERE rowid=" + newest},
            {"anchor_missing", "DELETE FROM audit_anchor"},
            {"anchor_missing", "DELETE FROM audit", "DELETE FROM audit_anchor"},
            {"anchor_invalid", "UPDATE audit_anchor SET length=length-1", "DELETE FROM audit WHERE rowid=" + newest},
            {"anchor_invalid", "UPDATE audit_anchor SET counter=counter+1"},
        };
        for (String[] attack : attacks) {
            Context context = app();
            seeded(context).close();
            tamper(context, java.util.Arrays.copyOfRange(attack, 1, attack.length));
            AgentStore store = new AgentStore(context);
            same(attack[0], problem(store), attack[1]);
            broken(attack[0], () -> store.appendSystemAudit("cover up"), "no append after: " + attack[1]);
            broken(attack[0], store::requireAuditTrail, "no session after: " + attack[1]);
            fails(Exception.class, () -> store.createTask("x"), "no task without its audit row");
            same(1, store.listTasks().size(), "the task was undone too");
            same(attack[0], problem(store), "still reported");
            store.close();
        }
    }

    static void testReorderedAndChangedRows() throws Exception {
        Context context = app();
        seeded(context).close();
        tamper(context, "UPDATE audit SET event='other' WHERE event='first'");
        AgentStore store = new AgentStore(context);
        that(!ok(store) && (Integer) store.auditIntegrity().get("brokenAt") >= 0, "a changed row is found");
        store.close();
        context = app();
        seeded(context).close();
        tamper(context, "UPDATE audit SET rowid=1000 WHERE event='first'", "UPDATE audit SET rowid=(SELECT min(rowid)-1 FROM audit) WHERE event='second'");
        store = new AgentStore(context);
        that(!ok(store), "changed order is found");
        store.close();
    }

    static void testRollback() throws Exception {
        Context context = app();
        AgentStore store = seeded(context);
        store.close();
        File database = context.getDatabasePath(NAME);
        File oldDatabase = new File(folder, "old.db"), oldWitness = new File(folder, "old.witness");
        copy(database, oldDatabase);
        copy(witness(context), oldWitness);
        store = new AgentStore(context);
        store.appendSystemAudit("third");
        store.close();
        copy(oldDatabase, database);
        AgentStore rolled = new AgentStore(context);
        same("anchor_rolled_back", problem(rolled), "an older database");
        broken("anchor_rolled_back", () -> rolled.appendSystemAudit("x"), "is not continued");
        rolled.close();

        context = app();
        store = seeded(context);
        store.close();
        copy(witness(context), oldWitness);
        store = new AgentStore(context);
        store.appendSystemAudit("third");
        store.close();
        copy(oldWitness, witness(context));
        AgentStore older = new AgentStore(context);
        same("anchor_witness_older", problem(older), "an older witness");
        older.close();
        that(witness(context).delete(), "remove the witness");
        AgentStore none = new AgentStore(context);
        same("anchor_witness_missing", problem(none), "no witness");
        broken("anchor_witness_missing", () -> none.appendSystemAudit("x"), "is not made again silently");
        none.close();
    }

    static void testDatabaseRemovedBehindTheApp() throws Exception {
        Context context = app();
        seeded(context).close();
        that(context.deleteDatabase(NAME), "remove the database");
        AgentStore store = new AgentStore(context);
        same("anchor_missing", problem(store), "the witness remembers the old trail");
        broken("anchor_missing", () -> store.appendSystemAudit("x"), "nothing is recorded");
        store.rebuildAnchors();
        store.appendSystemAudit("x");
        that(ok(store), "until the user accepts it");
        same(true, store.auditIntegrity().get("anchorBaselineRebuilt"), "which stays visible");
        store.close();

        context = app();
        seeded(context).close();
        context.deleteDatabase(NAME);
        that(witness(context).delete(), "the witness too");
        AgentStore both = new AgentStore(context);
        that(ok(both), "a new trail");
        same("audit_history_missing", both.listRecentAuditEvents(5).get(0).event, "that says what is missing");
        both.close();
    }

    static void testAcceptedBreakIsRecorded() throws Exception {
        Context context = app();
        seeded(context).close();
        tamper(context, "DELETE FROM audit WHERE event='second'");
        AgentStore store = new AgentStore(context);
        store.rebuildAnchors();
        that(ok(store), "accepted");
        same("audit_anchors_rebuilt:chain_truncated", store.listRecentAuditEvents(1).get(0).event, "with the reason");
        same(true, store.auditIntegrity().get("anchorBaselineRebuilt"), "visible");
        store.close();
        AgentStore again = new AgentStore(context);
        that(ok(again), "after a restart");
        again.close();
    }

    static void testReset() throws Exception {
        Context context = app();
        AgentStore store = seeded(context);
        store.resetLocalDatabase();
        for (String alias : new String[]{StoreKeys.STORAGE, StoreKeys.CONTENT, StoreKeys.ANCHOR})
            that(!KeystoreKeys.ENTRIES.containsKey(alias), "deleted key " + alias);
        AgentStore fresh = new AgentStore(context);
        same(0, fresh.listTasks().size(), "empty");
        that(ok(fresh), "a reset by the user is not an alarm");
        fresh.appendSystemAudit("x");
        that(ok(fresh), "and works");
        fresh.close();
    }

    static void testCrashAroundCommit() throws Exception {
        Context context = app();
        AgentStore store = seeded(context);
        SQLiteDatabase.killBefore = "COMMIT";
        fails(RuntimeException.class, () -> store.appendSystemAudit("lost"), "killed before the commit");
        AgentStore second = new AgentStore(context);
        that(ok(second), "no false alarm");
        same("second", second.listRecentAuditEvents(1).get(0).event, "the event was not committed");
        second.appendSystemAudit("third");
        SQLiteDatabase.killAfter = "COMMIT";
        fails(RuntimeException.class, () -> second.appendSystemAudit("fourth"), "killed after the commit");
        // The other order: the database is newer than the last confirmed witness.
        AgentStore third = new AgentStore(context);
        that(ok(third), "no false alarm");
        same("fourth", third.listRecentAuditEvents(1).get(0).event, "the event was committed");
        third.close();
        // A settled crash gives no room for an older state.
        tamper(context, "DELETE FROM audit WHERE event='fourth'");
        AgentStore fourth = new AgentStore(context);
        same("chain_truncated", problem(fourth), "tampering after the crash is found");
        fourth.close();
    }

    static void testCrashWhileCreating() throws Exception {
        for (String point : new String[]{"CREATE TABLE audit_anchor", "PRAGMA user_version=", "COMMIT"}) {
            Context context = app();
            SQLiteDatabase.killBefore = point;
            fails(RuntimeException.class, () -> new AgentStore(context).getWritableDatabase(), "killed at " + point);
            AgentStore store = new AgentStore(context);
            store.appendSystemAudit("x");
            that(ok(store), "the next start works after a kill at " + point);
            store.close();
        }
    }

    static void testWitnessNotWrittenAborts() throws Exception {
        Context context = app();
        AgentStore store = seeded(context);
        File block = new File(witness(context).getPath() + ".new");
        that(block.mkdir(), "block the witness file");
        broken("anchor_witness_not_written", () -> store.appendSystemAudit("lost"), "the commit is refused");
        fails(RuntimeException.class, () -> store.createTask("lost"), "also for a task");
        that(block.delete(), "unblock");
        same("second", store.listRecentAuditEvents(1).get(0).event, "nothing was written");
        same(1, store.listTasks().size(), "no task either");
        store.appendSystemAudit("third");
        that(ok(store), "and it goes on");
        store.close();
    }

    static void testTwoStoresAtOnce() throws Exception {
        Context context = app();
        AgentStore first = seeded(context), second = new AgentStore(context);
        Throwable[] problem = new Throwable[1];
        Thread[] threads = new Thread[4];
        for (int index = 0; index < threads.length; index++) {
            AgentStore store = index % 2 == 0 ? first : second;
            threads[index] = new Thread(() -> {
                try {
                    for (int round = 0; round < 10; round++) store.appendSystemAudit("parallel");
                } catch (Throwable error) {
                    problem[0] = error;
                }
            });
        }
        for (Thread thread : threads) thread.start();
        for (Thread thread : threads) thread.join();
        that(problem[0] == null, "no error: " + problem[0]);
        that(ok(first) && ok(second), "the job and the screen share one trail");
        same("40", value(first.getReadableDatabase(), "SELECT count(*) FROM audit WHERE event='parallel'"), "all events");
        first.close();
        second.close();
    }

    // Upgrade from version 20

    private static Context oldApp(String... changes) {
        Context context = app();
        OldDatabase old = new OldDatabase(context, 20);
        SQLiteDatabase database = old.getWritableDatabase();
        for (String change : changes) database.execSQL(change);
        old.close();
        return context;
    }

    private static boolean recorded(AgentStore store, String event) {
        for (AgentStore.AuditEvent item : store.listRecentAuditEvents(50)) if (item.event.equals(event)) return true;
        return false;
    }

    static void testUpgradeKeepsEverything() throws Exception {
        Context context = oldApp();
        that(contains(context.getDatabasePath(NAME), "Plain history 1"), "the old file is readable");
        AgentStore store = new AgentStore(context);
        same("Old task", store.listTasks().get(0).title, "task");
        same(2, store.listMemories().size(), "memories");
        List<AgentStore.MemorySnapshot> history = store.listMemoryHistory("m1");
        same(3, history.size(), "history");
        same("Plain history 2", history.get(0).content, "newest first");
        same("ref", history.get(0).sourceReference, "reference");
        that(history.get(0).userEdited && history.get(0).recordedAt == 102, "all columns");
        same("Old candidate", store.listMemoryConflicts("m1").get(0).content, "candidate");
        same(3, store.exportSyncRecords().size(), "both memories and the candidate can be synced");
        that(ok(store), "audit trail");
        same(false, store.auditIntegrity().get("anchorBaselineRebuilt"), "the old anchors were checked and carried over");
        that(recorded(store, "audit_anchor_migrated:verified"), "recorded as verified");
        that(recorded(store, "pairings_dropped:1"), "old pairings are gone");
        same(1, store.droppedPairings(), "the user is told");
        same(0, store.pairingCount(), "no pairing left");
        store.acknowledgeDroppedPairings();
        same(0, store.droppedPairings(), "once");
        store.close();
        for (String text : new String[]{"Plain history", "Plain deleted memory", OldDatabase.sha256("Old memory current"),
                OldDatabase.sha256("Old candidate")})
            that(!contains(context.getDatabasePath(NAME), text), "no rest in the file: " + text);
        that(!KeystoreKeys.ENTRIES.containsKey(StoreKeys.LEGACY_STORAGE), "the old storage key is deleted");
        that(!KeystoreKeys.ENTRIES.containsKey(StoreKeys.LEGACY_ANCHOR), "the old anchor key is deleted");
        AgentStore again = new AgentStore(context);
        that(ok(again), "after a restart");
        again.close();
    }

    static void testUpgradeFromEveryVersion() throws Exception {
        for (int version = 1; version < AgentStore.currentSchemaVersion(); version++) {
            Context context = app();
            new OldDatabase(context, version).create();
            AgentStore store = new AgentStore(context);
            String from = " from version " + version;
            same("Old task", store.listTasks().get(0).title, "task" + from);
            same(version < 2 ? 0 : 2, store.listMemories().size(), "memories" + from);
            if (version >= 2) that(store.exportSyncRecords().size() >= 2, "every memory has a version" + from);
            same(version < 16 ? 0 : 3, store.listMemoryHistory("m1").size(), "history" + from);
            same(version < 8 ? 0 : 1, store.droppedPairings(), "dropped pairings" + from);
            that(ok(store), "audit trail" + from + ": " + store.auditIntegrity());
            that(recorded(store, "audit_anchor_migrated:" + (version < 13 ? "none" : "verified")), "old anchors" + from);
            store.createMemory("fact", "New");
            store.close();
        }
    }

    static void testHistoricalFalseSuccessIsNormalised() throws Exception {
        ExecutionPlan.Step done = new ExecutionPlan.Step(0, "SYNTHETIC historical draft", LocalCalendarProvider.CAPABILITY,
            LocalCalendarProvider.SCOPE, "", ExecutionPlan.STEP_DONE, "{\"status\":\"prepared\",\"title\":\"kept\"}", 100);
        ExecutionPlan plan = new ExecutionPlan(OldDatabase.TASK, "Old task", java.util.Collections.singletonList(done), 100, 1);
        String payload = new org.json.JSONObject().put("title", "Old task").put("checkpointNote", "note").put("result", "text")
            .put("plan", plan.toJson()).toString();
        Context context = app();
        new OldDatabase(context, 4).withTask(AgentStore.COMPLETED, payload).create();
        AgentStore store = new AgentStore(context);
        AgentStore.Task task = store.getTask(OldDatabase.TASK);
        same(AgentStore.OUTCOME_UNKNOWN, task.status, "an unverified external action is not a success");
        same("text", task.result, "the result text is kept");
        that(task.plan.steps.get(0).observation.contains("kept"), "and the draft");
        that(ok(store), "audit trail");
        store.close();
    }

    static void testUpgradeNamesABrokenOldTrail() throws Exception {
        String[][] cases = {{"chain_truncated", "DELETE FROM audit WHERE id='a2'"},
            {"anchor_missing", "DELETE FROM audit_anchors"},
            {"anchor_invalid", "UPDATE audit_anchors SET mac='00' WHERE idx=1"}};
        for (String[] item : cases) {
            Context context = oldApp(item[1]);
            AgentStore store = new AgentStore(context);
            that(recorded(store, "audit_anchor_migrated:unverified:" + item[0]), "recorded: " + item[0]);
            same(true, store.auditIntegrity().get("anchorBaselineRebuilt"), "visible: " + item[0]);
            store.close();
        }
    }

    static void testUpgradeKeepsUnreadableRows() throws Exception {
        Context context = oldApp("UPDATE memories SET sealed_payload=zeroblob(60) WHERE id='m2'");
        AgentStore store = new AgentStore(context);
        same(1, store.listMemories().size(), "the readable memory");
        same("2", value(store.getReadableDatabase(), "SELECT count(*) FROM memories"), "the damaged row is not deleted");
        that(recorded(store, "storage_upgraded:unreadable=1"), "and reported");
        that(KeystoreKeys.ENTRIES.containsKey(StoreKeys.LEGACY_STORAGE), "its key is kept");
        store.close();
    }

    static void testDamagedClockDoesNotStopTheUpgrade() throws Exception {
        AgentStore store = new AgentStore(oldApp("UPDATE memory_versions SET clock='nonsense'"));
        same(2, store.listMemories().size(), "memories");
        that(ok(store), "audit trail");
        store.close();
    }

    static void testFailedUpgradeKeepsTheOldDatabase() throws Exception {
        for (String point : new String[]{"UPDATE memories", "DROP TABLE memory_history", "ALTER TABLE memory_history_sealed",
                "INSERT OR REPLACE INTO audit_anchor", "PRAGMA user_version=21", "COMMIT"}) {
            Context context = oldApp();
            SQLiteDatabase.killBefore = point;
            fails(RuntimeException.class, () -> new AgentStore(context).getWritableDatabase(), "killed at " + point);
            that(SQLiteDatabase.killBefore == null, "the point was reached: " + point);
            OldDatabase old = new OldDatabase(context, 20);
            same("4", value(old.getWritableDatabase(), "SELECT count(*) FROM memory_history WHERE content LIKE 'Plain%'"),
                "the old rows are there after a kill at " + point);
            old.close();
            AgentStore store = new AgentStore(context);
            same(3, store.listMemoryHistory("m1").size(), "the next start upgrades");
            that(ok(store) && recorded(store, "audit_anchor_migrated:verified"), "with a verified trail after " + point);
            store.close();
        }
        Context context = oldApp();
        KeystoreKeys.broken = true;
        fails(RuntimeException.class, () -> new AgentStore(context).getWritableDatabase(), "the key store does not answer");
        KeystoreKeys.broken = false;
        AgentStore store = new AgentStore(context);
        same(2, store.listMemories().size(), "nothing was lost");
        store.close();
    }

    static void testInterruptedCleanupIsRepeated() throws Exception {
        Context context = oldApp();
        SQLiteDatabase.killBefore = "VACUUM";
        new AgentStore(context).getWritableDatabase();
        that(SQLiteDatabase.killBefore == null, "killed after the commit, before the clean-up");
        that(KeystoreKeys.ENTRIES.containsKey(StoreKeys.LEGACY_STORAGE), "not cleaned up yet");
        AgentStore store = new AgentStore(context);
        that(ok(store), "audit trail");
        same(3, store.listMemoryHistory("m1").size(), "data");
        same("0", value(store.getReadableDatabase(), "SELECT count(*) FROM store_meta WHERE name='upgrade_cleanup'"), "cleaned up");
        store.close();
        that(!contains(context.getDatabasePath(NAME), "Plain history"), "no plain text left");
        that(!KeystoreKeys.ENTRIES.containsKey(StoreKeys.LEGACY_STORAGE), "old key deleted");
    }

    static void testOldDatabasePutBack() throws Exception {
        Context context = oldApp();
        File saved = new File(folder, "version20.db");
        copy(context.getDatabasePath(NAME), saved);
        AgentStore store = new AgentStore(context);
        store.appendSystemAudit("x");
        store.close();
        copy(saved, context.getDatabasePath(NAME));
        AgentStore back = new AgentStore(context);
        that(recorded(back, "audit_anchor_migrated:unverified:older_database"), "recognised");
        same(0, back.listMemories().size(), "its key is gone");
        same("2", value(back.getReadableDatabase(), "SELECT count(*) FROM memories"), "the rows are kept");
        back.close();
    }

    // The API key

    static void testApiKey() throws Exception {
        Context context = app();
        android.content.SharedPreferences prefs = context.getSharedPreferences("agent_os_cloud_model_prefs", 0);
        that(new CloudModelConfig(true, "https://api.example.com/v1", "sk-secret", "m", 20000, 0.1).save(context), "saved");
        same("sk-secret", CloudModelConfig.load(context).apiKey, "round trip");
        that(!prefs.getAll().toString().contains("sk-secret"), "not stored in plain text");
        same(false, CloudModelConfig.needsApiKeyAgain(context), "usable");
        prefs.edit().putString("cloud_endpoint_url", "https://evil.example.com/v1").commit();
        same("", CloudModelConfig.load(context).apiKey, "another endpoint does not get the key");
        same(true, CloudModelConfig.needsApiKeyAgain(context), "the user is asked");
        prefs.edit().putString("cloud_endpoint_url", "https://api.example.com/v1").commit();
        KeystoreKeys.broken = true;
        same("", CloudModelConfig.load(context).apiKey, "no key store, no key");
        that(!new CloudModelConfig(true, "https://api.example.com/v1", "sk-new", "m", 20000, 0.1).save(context), "not saved in plain text");
        KeystoreKeys.broken = false;
        for (String old : new String[]{"sk-plain", "android-keystore:v1:AAAA"}) {
            prefs.edit().putString("cloud_api_key", old).commit();
            same("", CloudModelConfig.load(context).apiKey, "an old value is not used: " + old);
            same(true, CloudModelConfig.needsApiKeyAgain(context), "but asked for again");
            that(!prefs.getAll().toString().contains(old), "and removed");
        }
    }

    static void testNothingPrivateInTheLog() {
        String lines = android.util.Log.LINES.toString();
        for (String text : new String[]{"Memory", "memory current", "Plain", "Task one", "sk-"})
            that(!lines.contains(text), "log contains: " + text);
    }
}
