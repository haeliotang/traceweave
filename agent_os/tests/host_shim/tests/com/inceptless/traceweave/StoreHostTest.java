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
import android.database.sqlite.SQLiteDatabaseLockedException;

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
        KeystoreKeys.HIDDEN.clear();
        KeystoreKeys.broken = false;
        SQLiteDatabase.killBefore = null;
        SQLiteDatabase.killAfter = null;
        SQLiteDatabase.noSpace = false;
        return new Context(new File(folder, "app-" + apps++));
    }

    /** An upgrade like the app does it: in the gate, with the clean-up. */
    private static AgentStore upgraded(Context context) {
        StoreGate.prepare(context);
        return new AgentStore(context);
    }

    /** The gate keeps in memory that a database is ready; another app makes it forget this one. */
    private static void restartProcess() {
        StoreGate.prepare(new Context(new File(folder, "app-" + apps++)));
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
        AgentStore store = upgraded(context);
        same("Old task", store.listTasks().get(0).title, "task");
        same(2, store.listMemories().size(), "memories");
        List<AgentStore.MemorySnapshot> history = store.listMemoryHistory(OldDatabase.M1);
        same(3, history.size(), "history");
        same("Plain history 2", history.get(0).content, "newest first");
        same("ref", history.get(0).sourceReference, "reference");
        that(history.get(0).userEdited && history.get(0).recordedAt == 102, "all columns");
        same("Old candidate", store.listMemoryConflicts(OldDatabase.M1).get(0).content, "candidate");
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
            same(version < 16 ? 0 : 3, store.listMemoryHistory(OldDatabase.M1).size(), "history" + from);
            same(version < 8 ? 0 : 1, store.droppedPairings(), "dropped pairings" + from);
            that(ok(store), "audit trail" + from + ": " + store.auditIntegrity());
            that(recorded(store, "audit_anchor_migrated:"
                + (version < 13 ? "unverified:never_anchored" : "verified")), "old anchors" + from);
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
        String[][] cases = {{"chain_truncated", "DELETE FROM audit WHERE id='" + OldDatabase.event(2) + "'"},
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
        Context context = oldApp("UPDATE memories SET sealed_payload=zeroblob(60) WHERE id='" + OldDatabase.M2 + "'");
        AgentStore store = upgraded(context);
        same(1, store.listMemories().size(), "the readable memory");
        same("2", value(store.getReadableDatabase(), "SELECT count(*) FROM memories"), "the damaged row is not deleted");
        that(recorded(store, "storage_upgraded:unreadable=1"), "and reported");
        that(KeystoreKeys.ENTRIES.containsKey(StoreKeys.LEGACY_STORAGE), "its key is kept");
        that(!KeystoreKeys.ENTRIES.containsKey(StoreKeys.LEGACY_ANCHOR), "after a clean-up");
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
            same(3, store.listMemoryHistory(OldDatabase.M1).size(), "the next start upgrades");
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
        StoreGate.prepare(context);
        that(SQLiteDatabase.killBefore == null, "killed after the commit, before the clean-up");
        that(KeystoreKeys.ENTRIES.containsKey(StoreKeys.LEGACY_STORAGE), "not cleaned up yet");
        restartProcess();
        that(StoreGate.needed(context), "the next start does it");
        AgentStore store = upgraded(context);
        that(ok(store), "audit trail");
        same(3, store.listMemoryHistory(OldDatabase.M1).size(), "data");
        same("0", value(store.getReadableDatabase(), "SELECT count(*) FROM store_meta WHERE name='upgrade_cleanup'"), "cleaned up");
        store.close();
        that(!contains(context.getDatabasePath(NAME), "Plain history"), "no plain text left");
        that(!KeystoreKeys.ENTRIES.containsKey(StoreKeys.LEGACY_STORAGE), "old key deleted");
    }

    /** Screens open the database on the main thread, so they must never start the clean-up. */
    static void testCleanupRunsOncePerProcess() throws Exception {
        Context context = oldApp();
        SQLiteDatabase.REWRITES.set(0);
        SQLiteDatabase.noSpace = true;
        StoreGate.prepare(context);
        same(1, SQLiteDatabase.REWRITES.get(), "tried once");
        that(!StoreGate.needed(context), "the app goes on");
        StoreGate.prepare(context);
        for (int screen = 0; screen < 3; screen++) {
            AgentStore store = new AgentStore(context);
            same(2, store.listMemories().size(), "a screen works");
            store.close();
        }
        same(1, SQLiteDatabase.REWRITES.get(), "no screen and no job repeats it");

        // The next start has the space, but then the key store fails.
        SQLiteDatabase.noSpace = false;
        restartProcess();
        that(StoreGate.needed(context), "still pending at the next start");
        KeystoreKeys.broken = true;
        StoreGate.prepare(context);
        KeystoreKeys.broken = false;
        same(2, SQLiteDatabase.REWRITES.get(), "tried again");
        that(!contains(context.getDatabasePath(NAME), "Plain history"), "the old text is gone");
        that(KeystoreKeys.ENTRIES.containsKey(StoreKeys.LEGACY_STORAGE), "the old key is not");

        restartProcess();
        that(StoreGate.needed(context), "the key is still pending");
        StoreGate.prepare(context);
        same(2, SQLiteDatabase.REWRITES.get(), "the file is not rewritten again");
        that(!KeystoreKeys.ENTRIES.containsKey(StoreKeys.LEGACY_STORAGE), "the old key is deleted");
        restartProcess();
        that(!StoreGate.needed(context), "nothing is left");
    }

    static void testOldDatabasePutBack() throws Exception {
        Context context = oldApp();
        File saved = new File(folder, "version20.db");
        copy(context.getDatabasePath(NAME), saved);
        AgentStore store = upgraded(context);
        store.appendSystemAudit("x");
        store.close();
        copy(saved, context.getDatabasePath(NAME));
        AgentStore refused = new AgentStore(context);
        fails(StorageKeyMissingException.class, refused::getWritableDatabase, "its key is gone, so the user has to decide");
        refused.close();
        StoreUpgrade.acceptLostStorageKey(context);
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

    /** Makes the log lines itself: the order of the tests is not fixed. */
    static void testNothingPrivateInTheLog() throws Exception {
        android.util.Log.LINES.setLength(0);
        Context context = oldApp("UPDATE memories SET sealed_payload=zeroblob(60) WHERE id='" + OldDatabase.M2 + "'");
        SQLiteDatabase.killBefore = "VACUUM";
        StoreGate.prepare(context);
        AgentStore store = new AgentStore(context);
        store.createMemory("fact", "Memory one");
        store.createTask("Task one");
        same(2, store.listMemories().size(), "one row cannot be read");
        store.getWritableDatabase().execSQL("UPDATE tasks SET sealed_payload=zeroblob(60)");
        same(0, store.listTasks().size(), "no task can be read");
        store.close();
        String lines = android.util.Log.LINES.toString();
        for (String line : new String[]{"cleanup will be repeated", "unreadable memory row", "unreadable task row"})
            that(lines.contains(line), "the lines under test were written: " + line);
        for (String text : new String[]{"Memory one", "Old memory", "Plain", "Task one", "Old task", OldDatabase.M2, "sk-"})
            that(!lines.contains(text), "log contains: " + text);
    }

    // The old storage key

    static void testMissingOldKeyStopsTheUpgrade() throws Exception {
        Context context = oldApp();
        KeystoreKeys.HIDDEN.add(StoreKeys.LEGACY_STORAGE);
        AgentStore store = new AgentStore(context);
        StorageKeyMissingException stopped = (StorageKeyMissingException) fails(StorageKeyMissingException.class,
            store::getWritableDatabase, "the key store reports no key");
        same(4L, stopped.rows, "a task, two memories and a candidate are at stake");
        store.close();
        OldDatabase old = new OldDatabase(context, 20);
        same("4", value(old.getWritableDatabase(), "SELECT count(*) FROM memory_history WHERE content LIKE 'Plain%'"),
            "the old database was not changed");
        old.close();
        KeystoreKeys.HIDDEN.clear();
        AgentStore next = new AgentStore(context);
        same(2, next.listMemories().size(), "the next start finds the key and upgrades everything");
        that(recorded(next, "storage_upgraded:unreadable=0"), "nothing was lost");
        next.close();
    }

    static void testTheUserMayAcceptTheLoss() throws Exception {
        Context context = oldApp();
        KeystoreKeys.HIDDEN.add(StoreKeys.LEGACY_STORAGE);
        StoreUpgrade.acceptLostStorageKey(context);
        AgentStore store = upgraded(context);
        same(0, store.listMemories().size(), "unreadable");
        that(recorded(store, "storage_key_loss_accepted:rows=4"), "the choice is recorded");
        same("2", value(store.getReadableDatabase(), "SELECT count(*) FROM memories"), "the rows are kept");
        that(KeystoreKeys.ENTRIES.containsKey(StoreKeys.LEGACY_STORAGE), "and a key that was only hidden is not deleted");
        that(!context.getSharedPreferences(StoreUpgrade.PREFERENCES, 0).contains("storage_key_loss_accepted"),
            "the choice is used once");
        store.close();
    }

    // The upgrade screen

    static void testStoreGate() throws Exception {
        Context context = app();
        that(!StoreGate.needed(context), "a new app has nothing to upgrade");
        seeded(context).close();
        that(!StoreGate.needed(context), "nor has a current database");

        Context old = oldApp();
        that(StoreGate.needed(old), "an old database");
        KeystoreKeys.HIDDEN.add(StoreKeys.LEGACY_STORAGE);
        fails(StorageKeyMissingException.class, () -> StoreGate.prepare(old), "the screen gets the reason");
        that(StoreGate.needed(old), "still to do");
        KeystoreKeys.HIDDEN.clear();
        StoreGate.prepare(old);
        that(!StoreGate.needed(old), "done");
        AgentStore store = new AgentStore(old);
        same(2, store.listMemories().size(), "upgraded");
        store.close();

        Context interrupted = oldApp();
        SQLiteDatabase.killBefore = "PRAGMA user_version=21";
        fails(RuntimeException.class, () -> StoreGate.prepare(interrupted), "killed during the upgrade");
        that(StoreGate.needed(interrupted), "the next start shows the screen again");
        SQLiteDatabase.killBefore = "VACUUM";
        // The upgrade is committed, but the old text may still be in the file.
        StoreGate.prepare(interrupted);
        that(interrupted.getSharedPreferences(StoreUpgrade.PREFERENCES, 0).getBoolean("running", false),
            "an unfinished clean-up is remembered");
    }

    // Origin and anchors

    static void testMissingAnchorTableIsNotHarmless() throws Exception {
        for (boolean state : new boolean[]{true, false}) {
            Context context = oldApp("DROP TABLE audit_anchors", "UPDATE audit SET event='edited'");
            if (!state) context.getSharedPreferences("audit_anchor_state", 0).edit().clear().commit();
            AgentStore store = new AgentStore(context);
            that(recorded(store, "audit_anchor_migrated:unverified:anchors_missing"), "recorded, saved state: " + state);
            same(true, store.auditIntegrity().get("anchorBaselineRebuilt"), "and shown");
            store.close();
        }
        Context context = app();
        OldDatabase old = new OldDatabase(context, 12);
        old.getWritableDatabase().execSQL("DELETE FROM audit");
        old.close();
        AgentStore store = new AgentStore(context);
        that(recorded(store, "audit_anchor_migrated:none"), "nothing to verify without rows");
        store.close();
    }

    static void testOriginIsCovered() throws Exception {
        String accepted = " WHERE event LIKE 'audit_anchors_rebuilt:%'";
        for (String attack : new String[]{"UPDATE audit SET origin='imported'" + accepted, "UPDATE audit SET origin=''" + accepted,
                "UPDATE audit SET origin='imported', digest_version=2" + accepted}) {
            Context context = app();
            seeded(context).close();
            tamper(context, "DELETE FROM audit WHERE event='second'");
            AgentStore store = new AgentStore(context);
            store.rebuildAnchors();
            that(ok(store), "accepted");
            store.close();
            tamper(context, attack);
            AgentStore changed = new AgentStore(context);
            that(!ok(changed), "found: " + attack);
            changed.close();
        }
        // Rows of the older digests prove nothing about their origin, so it cannot silence the notice.
        Context context = app();
        seeded(context).close();
        tamper(context, "UPDATE audit SET event='audit_history_missing', digest_version=2, origin='imported' WHERE event='first'");
        AgentStore store = new AgentStore(context);
        same(true, store.auditIntegrity().get("anchorBaselineRebuilt"), "shown for an old row");
        store.close();
    }

    // Records of other devices

    private static final String ID = "11111111-1111-4111-8111-111111111111";

    private static AgentStore.SyncRecord record(String id, String kind, String content, String source, String reference,
                                                long expiresAt) throws Exception {
        java.util.TreeMap<String, Long> clock = new java.util.TreeMap<>();
        clock.put("other-device", 7L);
        return new AgentStore.SyncRecord(id, kind, content, source, reference, expiresAt, clock,
            content == null ? null : OldDatabase.sha256(content), content == null);
    }

    private static AgentStore.Memory memory(AgentStore store, String id) throws Exception {
        for (AgentStore.Memory memory : store.listMemories()) if (memory.id.equals(id)) return memory;
        throw new AssertionError("no memory " + id);
    }

    static void testReceivedRecordsFollowTheArchiveRules() throws Exception {
        AgentStore store = new AgentStore(app());
        String good = "22222222-2222-4222-8222-222222222222";
        char[] large = new char[10001];
        java.util.Arrays.fill(large, 'x');
        AgentStore.SyncRecord fine = record(ID, "fact", "x", "user", "", 0);
        AgentStore.SyncRecord[] bad = {
            record("not-a-uuid", "fact", "x", "user", "", 0), record(ID.toUpperCase().replace('1', 'A'), "fact", "x", "user", "", 0),
            record(ID, "secret", "x", "user", "", 0), record(ID, "fact", "x", "nobody", "", 0),
            record(ID, "fact", "x", "user", new String(large, 0, 513), 0), record(ID, "fact", "x", "user", null, 0),
            record(ID, "fact", "x", "user", "", -1), record(ID, "fact", new String(large), "user", "", 0),
            record(ID, "fact", " ", "user", "", 0), record("not-a-uuid", "fact", null, "user", "", 0),
            new AgentStore.SyncRecord(ID, "fact", "x", "user", "", 0, fine.clock, OldDatabase.sha256("y"), false),
            new AgentStore.SyncRecord(ID, "fact", "x", "user", "", 0, new java.util.TreeMap<>(), fine.contentHash, false)};
        for (int index = 0; index < bad.length; index++) {
            List<AgentStore.SyncRecord> batch = java.util.Arrays.asList(record(good, "fact", "Good", "user", "", 0), bad[index]);
            Throwable refused = fails(SyncRefused.class, () -> store.mergeSyncRecords(batch), "bad record " + index);
            same("invalid_records", SyncFailure.reason(refused), "with this reason " + index);
            same(0, store.listMemories().size(), "nothing of the batch is stored " + index);
        }
        same(2, store.mergeSyncRecords(java.util.Arrays.asList(record(good, "fact", " Good ", "user", "ref", 5),
            record(ID, "preference", new String(large, 0, 10000), "traceform", "", 0))), "good ones are");
        same("traceweave", memory(store, ID).source, "the old name of a source is converted");
        same(" Good ", memory(store, good).content, "the text is stored as it was hashed");
        same(2, store.exportSyncRecords().size(), "and both can be passed on");
        same(0, store.exportScope().omitted, "and exported");
        fails(SyncRefused.class, () -> SyncRecords.decode("{\"records\":[{}]}".getBytes(StandardCharsets.UTF_8)), "a record without fields");
        store.close();
    }

    /** An older version stored whatever it got; the other device would refuse our whole answer. */
    static void testStoredInvalidRecordsAreNotSent() throws Exception {
        AgentStore store = seeded(app());
        store.getWritableDatabase().execSQL("INSERT INTO tombstones VALUES ('memory', 'not-a-uuid', 1)");
        store.getWritableDatabase().execSQL("INSERT INTO memory_versions VALUES ('not-a-uuid', 'a:1', NULL, 1)");
        same(1, store.exportSyncRecords().size(), "the valid memory");
        that(recorded(store, "sync_export_skipped_invalid:1"), "the other is counted");
        store.close();
    }

    static void testSyncLimits() throws Exception {
        java.util.ArrayList<AgentStore.SyncRecord> many = new java.util.ArrayList<>();
        for (int index = 0; index <= 500; index++)
            many.add(record(java.util.UUID.randomUUID().toString(), "fact", "x", "user", "", 0));
        SyncRecords.encode(many.subList(0, 500));
        same("too_large", SyncFailure.reason(fails(SyncRefused.class, () -> SyncRecords.encode(many), "501 records")), "reason");
        char[] text = new char[10000];
        java.util.Arrays.fill(text, '\u4e00');
        java.util.ArrayList<AgentStore.SyncRecord> large = new java.util.ArrayList<>();
        for (int index = 0; index < 36; index++) large.add(record(ID, "fact", new String(text), "user", "", 0));
        same("too_large", SyncFailure.reason(fails(SyncRefused.class, () -> SyncRecords.encode(large), "over 1 MiB")), "reason");
        same("sync_session_failed:dial:too_large", SyncFailure.event("dial", new SyncRefused(SyncRefused.TOO_LARGE)), "event");
        that(!ErrorText.session(new SyncRefused(SyncRefused.TOO_LARGE), true).equals(T.s("sync.reason.internal", true)), "a clear text");
        that(!SyncResultText.describe("failed:too_large", true).equals(T.s("pair.sync_error", true)), "in the list of devices too");
    }

    // Two connections

    static void testBusyDatabaseStopsNoTaskAndNoScreen() throws Exception {
        Context context = app();
        AgentStore store = seeded(context);
        String task = store.listTasks().get(0).id;
        store.transition(task, AgentStore.ACTIVE);
        Raw other = new Raw(context);
        SQLiteDatabase holder = other.getWritableDatabase();
        holder.beginTransaction();
        same(null, ScreenRead.orNull(() -> store.pairingCount()), "a screen gets no number and no error");
        fails(IllegalStateException.class, () -> ScreenRead.orNull(() -> { throw new IllegalStateException(); }), "other errors are passed on");
        Thread release = new Thread(() -> {
            try {
                Thread.sleep(3_500);
            } catch (InterruptedException error) {
                // Release at once.
            }
            holder.endTransaction();
        });
        release.start();
        that(store.isTaskActive(task), "a busy database is asked again");
        release.join();
        same((Integer) 0, ScreenRead.orNull(() -> store.pairingCount()), "later the number is there");

        holder.beginTransaction();
        fails(SQLiteDatabaseLockedException.class, () -> store.isTaskActive(task), "it is never reported as a stopped task");
        same(true, AgentExecutor.mustRunAgain(store, task, new IllegalStateException()), "the job comes back");
        holder.endTransaction();
        same(true, AgentExecutor.mustRunAgain(store, task, new SQLiteDatabaseLockedException("busy")), "also after a read");
        same(AgentStore.ACTIVE, store.getTask(task).status, "the task goes on");
        same(false, AgentExecutor.mustRunAgain(store, task, new IllegalStateException()), "another error");
        same(AgentStore.FAILED, store.getTask(task).status, "ends it visibly");
        other.close();
        store.close();
    }

    // Export of a damaged database

    static void testExportCountsWhatItLeavesOut() throws Exception {
        Context context = app();
        AgentStore store = seeded(context);
        store.createMemory("fact", "Memory two");
        store.createTask("Task two");
        same(0, store.exportScope().omitted, "nothing is missing");
        SQLiteDatabase database = store.getWritableDatabase();
        database.execSQL("UPDATE memories SET sealed_payload=zeroblob(60) WHERE id='" + store.listMemories().get(0).id + "'");
        database.execSQL("UPDATE tasks SET status='strange' WHERE id='" + store.listTasks().get(0).id + "'");
        database.execSQL("INSERT INTO tombstones VALUES ('memory', 'not-a-uuid', 1)");
        AgentStore.ExportScope scope = store.exportScope();
        database.execSQL("UPDATE memories SET updated_at=created_at-1");
        AgentStore.ExportScope early = store.exportScope();
        same(3, early.omitted, "a clock that was set back costs nothing");
        same("1 1 0 3", scope.memories + " " + scope.tasks + " " + scope.tombstones + " " + scope.omitted, "the rest");
        store.close();
        KeystoreKeys.broken = true;
        AgentStore busy = new AgentStore(context);
        fails(Exception.class, busy::exportScope, "a key store that does not answer is not a damaged row");
        busy.close();
    }

    // What the audit trail and the diagnostics say

    private static boolean trailContains(AgentStore store, String text) {
        for (AgentStore.AuditEvent item : store.listRecentAuditEvents(100)) if (item.event.contains(text)) return true;
        return false;
    }

    static void testCloudRequestsLeaveNoPlainHash() throws Exception {
        CloudModelConfig config = new CloudModelConfig(true, "http://127.0.0.1:1/v1", "sk-secret", "m", 20000, 0.1);
        String[] macs = new String[2];
        for (int run = 0; run < 2; run++) {
            AgentStore store = new AgentStore(app());
            for (boolean document : new boolean[]{false, true}) {
                AgentStore.Task created = store.createTask("Task one");
                store.savePlan(created.id, new ExecutionPlan(created.id, created.title, java.util.Collections.emptyList(), 1, 0)
                    .withContext(TaskContext.selected(java.util.Collections.emptyList(), false)));
                AgentStore.Task task = store.getTask(created.id);
                CloudModelClient client = new CloudModelClient();
                CloudRequest request = document ? client.prepareDocument(task, config)
                    : client.preparePlan(task, java.util.Collections.emptyList(), config);
                request.approveOnce();
                fails(java.io.IOException.class, () -> {
                    if (document) client.requestApprovedDocument(request, store);
                    else client.requestApprovedPlan(request, store);
                }, "nobody listens");
                String mac = store.auditMac("cloud_request", request.sha256);
                that(recorded(store, "cloud_request_authorized:" + (document ? "document" : "planning") + ":hmac_" + mac), "recorded");
                that(!trailContains(store, request.sha256), "a guess of the text cannot be tested against the trail");
                if (!document) macs[run] = mac;
            }
            store.close();
        }
        that(!macs[0].equals(macs[1]), "another device writes another value for the same request");
    }

    static void testDocumentReadbackLeavesNoPlainHash() throws Exception {
        AgentStore store = new AgentStore(app());
        AgentStore.Task task = store.createTask("Task one");
        String content = "# Private", hash = OldDatabase.sha256(content);
        org.json.JSONObject observation = new org.json.JSONObject().put("attemptId", "attempt").put("verificationId", "attempt")
            .put("uri", "content://a/1").put("localAccess", true).put("phase", "writing").put("content", content);
        ExecutionPlan.Step step = new ExecutionPlan.Step(0, "Save", DocumentAction.CAPABILITY, DocumentAction.SCOPE, "",
            ExecutionPlan.STEP_HANDED_OFF, observation.toString(), 1);
        ExecutionPlan plan = new ExecutionPlan(task.id, task.title, java.util.Collections.singletonList(step), 1, 0);
        byte[] payload = new org.json.JSONObject().put("title", task.title).put("plan", plan.toJson()).toString()
            .getBytes(StandardCharsets.UTF_8);
        android.content.ContentValues values = new android.content.ContentValues();
        values.put("status", AgentStore.WAITING_FOR_USER);
        values.put("sealed_payload", SealedBlob.seal(new StoreKeys(), StoreKeys.CURRENT, payload, AgentStore.place("tasks", task.id)));
        store.getWritableDatabase().update("tasks", values, "id=?", new String[]{task.id});
        store.completeDocumentVerification(task.id, "attempt", "attempt", "content://a/1", hash, content.length());
        that(recorded(store, "document_readback_verified:hmac_" + store.auditMac("document_readback", hash)), "recorded");
        that(!trailContains(store, hash), "without the hash of the document");
        that(store.getTask(task.id).result.contains(hash), "which is in the sealed result");
        store.close();
    }

    static void testDiagnosticsContainKnownNamesOnly() throws Exception {
        AgentStore store = new AgentStore(app());
        store.appendSystemAudit("cloud_request_authorized:planning:sha256_abc");
        store.appendSystemAudit("my private note");
        store.appendSystemAudit("executor_step_10_saved");
        store.getWritableDatabase().execSQL("UPDATE audit SET origin='imported' WHERE event LIKE 'executor%'");
        for (int index = 0; index < 25; index++)
            store.getWritableDatabase().execSQL("INSERT INTO audit(id, task_id, occurred_at, event, origin) VALUES ('" + index
                + "', 't', 1, 'task_created:Imported " + index + "', 'imported')");
        String report = DiagnosticEvents.report(store.listRecentLocalAuditEvents(20)).toString();
        that(report.contains("\"cloud_request_authorized\"") && report.contains("\"other\""), "names: " + report);
        for (String text : new String[]{"sha256", "abc", "private", "Imported", "task_created", "executor"})
            that(!report.contains(text), "not in the diagnostics: " + text);
        same("[]", DiagnosticEvents.report(java.util.Collections.singletonList(
            new AgentStore.AuditEvent("", "", 1, "task_created", "", "", 3, "imported"))).toString(), "no history of another device");
        same("executor_step_10_saved", DiagnosticEvents.name("executor_step_10_saved"), "a known name");
        store.close();
    }
}
