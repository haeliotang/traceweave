// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import static com.inceptless.traceweave.Checks.fails;
import static com.inceptless.traceweave.Checks.same;
import static com.inceptless.traceweave.Checks.that;

import android.content.Context;

import com.inceptless.traceweave.crypto.NativeCrypto;

import java.io.ByteArrayInputStream;
import java.io.File;
import java.io.IOException;
import java.net.ServerSocket;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.Arrays;
import java.util.HashMap;
import java.util.concurrent.Callable;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;
import java.util.concurrent.TimeUnit;

/** Identity, archives, pairing and sync through the real native library. */
public final class SessionHostTest {
    private static final long LONG_MS = 20_000;
    private static final char[] PASSPHRASE = "correct horse battery".toCharArray();
    private static final ExecutorService THREADS = Executors.newCachedThreadPool(task -> {
        Thread thread = new Thread(task);
        thread.setDaemon(true);
        return thread;
    });
    private static File folder;
    private static byte[] oldArchive;
    private static int apps;

    public static void main(String[] args) throws Exception {
        folder = new File(args[0]);
        oldArchive = Files.readAllBytes(new File(args[1]).toPath());
        that(SyncTransport.available(), "the library loads");
        Checks.runAll(SessionHostTest.class);
    }

    private static Context app() {
        KeystoreKeys.ENTRIES.clear();
        KeystoreKeys.HIDDEN.clear();
        KeystoreKeys.broken = false;
        KeystoreKeys.asked = null;
        return more();
    }

    /** One more app; it shares the key store of the test process. */
    private static Context more() {
        return new Context(new File(folder, "app-" + apps++));
    }

    private static boolean recorded(AgentStore store, String start) {
        for (AgentStore.AuditEvent item : store.listRecentAuditEvents(50)) if (item.event.startsWith(start)) return true;
        return false;
    }

    private static int freePort() throws IOException {
        try (ServerSocket socket = new ServerSocket(0)) {
            return socket.getLocalPort();
        }
    }

    private static Throwable cause(Future<?> future) throws Exception {
        try {
            future.get(60, TimeUnit.SECONDS);
            throw new AssertionError("the other side succeeded");
        } catch (java.util.concurrent.ExecutionException error) {
            return error.getCause();
        }
    }

    // Identity

    static void testIdentity() throws Exception {
        Context context = app();
        fails(DeviceIdentity.MissingException.class, () -> DeviceIdentity.open(context, 0), "opening never creates");
        that(KeystoreKeys.ENTRIES.isEmpty(), "no key was made");
        context.getSharedPreferences("agent_os_prefs", 0).edit().putString("sync_seed_wrapped", "old").commit();
        KeystoreKeys.createAes("com.inceptless.traceweave.syncseed.v1");
        DeviceIdentity identity = DeviceIdentity.openOrCreate(context, 0);
        same(96, identity.keyId().length(), "id");
        same(identity.keyId(), KeyedMac.hex(NativeCrypto.deviceKeyId(identity.publicKey())), "id of the key");
        same(identity.keyId(), DeviceIdentity.open(context, 1).keyId(), "the same after a restart");
        same(null, context.getSharedPreferences("agent_os_prefs", 0).getString("sync_seed_wrapped", null), "the old seed is removed");
        that(!KeystoreKeys.ENTRIES.containsKey("com.inceptless.traceweave.syncseed.v1"), "and its key");
        File record = new File(context.getNoBackupFilesDir(), "device_identity.v2");
        byte[] stored = Files.readAllBytes(record.toPath());
        String seed = KeyedMac.hex(identity.seed());
        that(!KeyedMac.hex(stored).contains(seed), "the seed is sealed");

        for (String alias : new String[]{DeviceIdentity.SIGNER_ALIAS, DeviceIdentity.SEED_ALIAS}) {
            Object key = KeystoreKeys.ENTRIES.remove(alias);
            fails(DeviceIdentity.DamagedException.class, () -> DeviceIdentity.openOrCreate(context, 0), "half lost: " + alias);
            that(!KeystoreKeys.ENTRIES.containsKey(alias), "and not replaced");
            KeystoreKeys.ENTRIES.put(alias, key);
        }
        Files.delete(record.toPath());
        fails(DeviceIdentity.DamagedException.class, () -> DeviceIdentity.openOrCreate(context, 1), "record lost while paired");
        for (int index = 0; index < stored.length; index += 7) {
            byte[] changed = stored.clone();
            changed[index] ^= 1;
            Files.write(record.toPath(), changed);
            // The id is only compared where it is used, so ask for every part.
            fails(Exception.class, () -> {
                DeviceIdentity open = DeviceIdentity.open(context, 1);
                open.seed();
                if (!open.keyId().equals(KeyedMac.hex(NativeCrypto.deviceKeyId(open.publicKey())))) throw new IOException("id");
            }, "changed record byte " + index);
        }
        Files.write(record.toPath(), stored);
        KeystoreKeys.broken = true;
        fails(java.security.KeyStoreException.class, () -> DeviceIdentity.openOrCreate(context, 0), "a busy key store makes no new identity");
        KeystoreKeys.broken = false;
        String before = DeviceIdentity.open(context, 1).keyId();
        same(identity.keyId(), before, "unchanged");
        that(!before.equals(DeviceIdentity.replace(context).keyId()), "replaced only on request");
    }

    static void testInterruptedCreationLeavesNoIdentity() throws Exception {
        Context context = app();
        that(new File(context.getNoBackupFilesDir(), "device_identity.v2.new").mkdir(), "the record cannot be written");
        fails(IOException.class, () -> DeviceIdentity.openOrCreate(context, 0), "creation fails");
        that(KeystoreKeys.ENTRIES.isEmpty(), "no half is left");
        fails(DeviceIdentity.MissingException.class, () -> DeviceIdentity.open(context, 0), "no identity");
    }

    // Archives

    private static AgentStore.ImportResult importInto(AgentStore store, byte[] archive, boolean legacy) throws Exception {
        AgentStore.ArchiveReview review = store.reviewArchive(new ByteArrayInputStream(archive), PASSPHRASE, legacy);
        return store.importReviewedArchive(review, new HashMap<>());
    }

    static void testArchive() throws Exception {
        AgentStore source = new AgentStore(app());
        source.createTask("Task one");
        source.createMemory("fact", "Memory one");
        byte[] archive = source.exportArchive(PASSPHRASE);
        same(4, ArchiveContainer.version(archive), "current format");
        source.close();
        AgentStore target = new AgentStore(app());
        same(1, importInto(target, archive, false).memoriesImported, "imported");
        same("Memory one", target.listMemories().get(0).content, "content");
        that(recorded(target, "archive_imported:taos4"), "recorded");
        that((Boolean) target.auditIntegrity().get("ok"), "audit trail");

        fails(SecurityException.class, () -> target.reviewArchive(new ByteArrayInputStream(archive),
            "wrong horse battery".toCharArray(), false), "wrong passphrase");
        fails(SecurityException.class, () -> target.reviewArchive(new ByteArrayInputStream(archive),
            "wrong horse battery".toCharArray(), true), "the old reader is not a way around");
        for (int position : new int[]{0, 1, 5, 9, archive.length / 2, archive.length - 1}) {
            byte[] changed = archive.clone();
            changed[position] ^= 1;
            fails(Exception.class, () -> ArchiveContainer.open(changed, PASSPHRASE, true), "changed byte " + position);
        }
        for (int length : new int[]{0, 1, 4, 20, archive.length - 1})
            fails(Exception.class, () -> ArchiveContainer.open(Arrays.copyOf(archive, length), PASSPHRASE, true), "cut at " + length);
        fails(Exception.class, () -> ArchiveContainer.open(Arrays.copyOf(archive, archive.length + 1), PASSPHRASE, true), "longer");
        fails(IOException.class, () -> ArchiveContainer.read(new java.io.InputStream() {
            @Override public int read() { return 1; }
        }), "endless input");
        fails(IllegalArgumentException.class, () -> ArchiveContainer.seal(new byte[1], "short".toCharArray()), "short passphrase");
        byte[] foreign = NativeCrypto.sealArchive(new String(PASSPHRASE).getBytes(StandardCharsets.UTF_8),
            "other".getBytes(StandardCharsets.UTF_8), new byte[]{1});
        fails(SecurityException.class, () -> ArchiveContainer.open(foreign, PASSPHRASE, false), "sealed for another purpose");
        target.close();
    }

    static void testDamagedRowDoesNotBlockTheBackup() throws Exception {
        AgentStore source = new AgentStore(app());
        source.createMemory("fact", "Memory one");
        String damaged = source.createMemory("fact", "Memory two").id;
        source.getWritableDatabase().execSQL("UPDATE memories SET sealed_payload=zeroblob(60) WHERE id='" + damaged + "'");
        byte[] archive = source.exportArchive(PASSPHRASE);
        that(recorded(source, "archive_export_incomplete:left_out=1"), "the trail says what is missing");
        same(1, MemoryArchive.decrypt(new ByteArrayInputStream(archive), PASSPHRASE, false).omitted, "so does the archive");
        source.close();
        AgentStore target = new AgentStore(app());
        same(1, target.reviewArchive(new ByteArrayInputStream(archive), PASSPHRASE, false).omitted(), "and the import tells the user");
        same(1, importInto(target, archive, false).memoriesImported, "the readable memory");
        target.close();
    }

    /** What the exporting device calls a backup can be read back. */
    static void testBackupIsReadBack() throws Exception {
        AgentStore source = new AgentStore(app());
        AgentStore.Memory memory = source.createMemory("fact", "Memory one");
        source.appendSystemAudit("first");
        source.appendSystemAudit("second");
        source.getWritableDatabase().execSQL("UPDATE audit SET event='edited' WHERE event='first'");
        byte[] archive = source.exportArchive(PASSPHRASE);
        MemoryArchive.Data data = MemoryArchive.decrypt(new ByteArrayInputStream(archive), PASSPHRASE, false);
        same("1 true 2", data.audit.size() + " " + data.auditTrimmed + " " + data.auditTotal,
            "of an edited trail only the part that can be checked");
        AgentStore target = new AgentStore(more());
        same(1, importInto(target, archive, false).memoriesImported, "and the archive can be imported");
        target.close();
        // An archive never holds a memory and its deletion. This state is made by hand.
        source.getWritableDatabase().execSQL("INSERT INTO tombstones VALUES ('memory', '" + memory.id + "', 1)");
        same(0, source.exportScope().omitted, "each record alone is valid");
        fails(IOException.class, () -> source.exportArchive(PASSPHRASE), "no backup is reported that nobody can import");
        source.close();
    }

    private static AgentStore.ArchiveReview review(AgentStore store, byte[] archive) throws Exception {
        return store.reviewArchive(new ByteArrayInputStream(archive), PASSPHRASE, false);
    }

    private static String head(AgentStore store) {
        try (android.database.Cursor cursor = store.getReadableDatabase().rawQuery("SELECT hash FROM audit ORDER BY rowid DESC LIMIT 1", null)) {
            cursor.moveToFirst();
            return cursor.getString(0);
        }
    }

    /** A cut or broken trail is named on both devices and in the audit event of the import. */
    static void testBrokenTrailIsNeverSilent() throws Exception {
        String[][] cases = {
            // Reason, what the import finds out, rows carried, change.
            {"", "from_start", "4", null},
            {"rows_unverified", "later_part", "2", "UPDATE audit SET event='edited' WHERE event='first'"},
            {"rows_unverified", "none", "0", "UPDATE audit SET event='edited' WHERE event='third'"},
            {"rows_unverified", "later_part", "3", "DELETE FROM audit WHERE event='zero'"},
            {"anchor_broken", "from_start", "3", "DELETE FROM audit WHERE event='third'"},
        };
        for (String[] item : cases) {
            AgentStore source = new AgentStore(app());
            for (String event : new String[]{"zero", "first", "second", "third"}) source.appendSystemAudit(event);
            source.createMemory("fact", "Memory one");
            if (item[3] != null) source.getWritableDatabase().execSQL(item[3]);
            AgentStore.ExportScope before = source.exportScope();
            AgentStore.Export export = source.export(PASSPHRASE);
            for (AgentStore.ExportScope scope : new AgentStore.ExportScope[]{before, export.scope}) {
                same(item[0] + " " + item[2], scope.auditReason + " " + scope.auditCarried, "the exporting device: " + item[3]);
                same(item[0].isEmpty(), !scope.proofHead.isEmpty(), "only a whole trail offers its head: " + item[3]);
            }
            for (boolean en : new boolean[]{true, false}) {
                String warning = en ? "Warning" : "警告";
                same(!item[0].isEmpty(), ArchiveText.exportScope(before, en).contains(warning), "before the export: " + item[3]);
                String after = ArchiveText.exported(export.scope, en);
                same(!item[0].isEmpty(), after.contains(warning), "after the export: " + item[3]);
                same(item[0].isEmpty(), after.contains(head(source).substring(0, 16)), "the head: " + item[3]);
            }
            source.close();

            AgentStore target = new AgentStore(more());
            AgentStore.ArchiveReview review = review(target, export.archive);
            same(item[0] + " " + item[1] + " " + item[2],
                review.auditStated() + " " + review.auditChecked() + " " + review.auditCarried(), "the importing device: " + item[3]);
            for (boolean en : new boolean[]{true, false}) {
                String text = ArchiveText.importConfirm(review, en);
                that(text.contains(en ? "Checked on this device" : "本机校验"), "what was checked here");
                same(!item[0].isEmpty(), text.contains(en ? "The exporting device says" : "导出设备声明"), "and what is only said: " + item[3]);
            }
            same(1, target.importReviewedArchive(review, new HashMap<>()).memoriesImported, "the backup is kept");
            that(recorded(target, "archive_imported:taos4:history=" + item[1]
                + (item[0].isEmpty() ? "" : ":stated=" + item[0])), "recorded: " + item[3]);
            target.close();
        }

        // The statement is a hint: without it the missing start is still found.
        AgentStore source = new AgentStore(app());
        for (String event : new String[]{"first", "second", "third"}) source.appendSystemAudit(event);
        source.getWritableDatabase().execSQL("UPDATE audit SET event='edited' WHERE event='second'");
        MemoryArchive.Data data = MemoryArchive.decrypt(new ByteArrayInputStream(source.exportArchive(PASSPHRASE)), PASSPHRASE, false);
        data.auditReason = "";
        data.auditTrimmed = false;
        AgentStore.ArchiveReview silent = review(source, MemoryArchive.encrypt(data, PASSPHRASE));
        same(" later_part", silent.auditStated() + " " + silent.auditChecked(), "found here");
        data.auditTrimmed = true;
        same("unstated", review(source, MemoryArchive.encrypt(data, PASSPHRASE)).auditStated(), "cut without a reason");
        data.auditReason = "size_limit";
        AgentStore.ArchiveReview limited = review(source, MemoryArchive.encrypt(data, PASSPHRASE));
        that(ArchiveText.importConfirm(limited, true).contains("size limit"), "another reason, another text");
        data.auditReason = "all_fine";
        byte[] unknown = MemoryArchive.encrypt(data, PASSPHRASE);
        fails(IOException.class, () -> review(source, unknown), "an unknown reason is refused");
        source.close();
    }

    /** Each data version has its own fields. An old version with a new field was not made by this app. */
    static void testArchiveDataVersions() throws Exception {
        AgentStore source = new AgentStore(app());
        source.createMemory("fact", "Memory one");
        source.appendSystemAudit("event");
        String current = new String(ArchiveContainer.open(source.exportArchive(PASSPHRASE), PASSPHRASE, false), StandardCharsets.UTF_8);
        source.close();
        that(current.contains("\"schemaVersion\":7") && current.contains("\"digestVersion\":3"), "what is written now");
        String noAudit = new org.json.JSONObject(current).put("audit", new org.json.JSONArray()).toString();
        String old = noAudit.replace("\"schemaVersion\":7", "\"schemaVersion\":6");
        same(1, opened(old).memories.size(), "version 6 is still read");
        same(1, opened(current).memories.size(), "version 7");
        fails(IOException.class, () -> opened(current.replace("\"schemaVersion\":7", "\"schemaVersion\":6")), "a new audit digest in version 6");
        fails(IOException.class, () -> opened(current.replace("\"schemaVersion\":7", "\"schemaVersion\":8")), "a later version");
        for (String field : new String[]{"\"omittedRecords\":1", "\"auditReason\":\"size_limit\""}) {
            opened(noAudit.replace("\"schemaVersion\"", field + ",\"schemaVersion\""));
            fails(IOException.class, () -> opened(old.replace("\"schemaVersion\"", field + ",\"schemaVersion\"")), field + " in version 6");
        }
    }

    private static MemoryArchive.Data opened(String content) throws Exception {
        byte[] archive = ArchiveContainer.seal(content.getBytes(StandardCharsets.UTF_8), PASSPHRASE);
        return MemoryArchive.decrypt(new ByteArrayInputStream(archive), PASSPHRASE, false);
    }

    /** The trail is complete, but more rows than an archive can hold. */
    static void testSizeLimitIsNamed() throws Exception {
        AgentStore source = new AgentStore(app());
        for (int index = 0; index < 3; index++) source.appendSystemAudit("event");
        source.getWritableDatabase().execSQL("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<" + (MemoryArchive.MAX_RECORDS - 1)
            + ") INSERT INTO tombstones SELECT 'memory', printf('%08x-0000-4000-8000-000000000000', i), 1 FROM n");
        AgentStore.Export export = source.export(PASSPHRASE);
        same("size_limit 1 3", export.scope.auditReason + " " + export.scope.auditCarried + " " + export.scope.auditTotal, "the newest row");
        String text = ArchiveText.exported(export.scope, true);
        that(!text.contains("Warning") && text.contains("Only the newest 1 ") && text.contains("Audit head at export"), "no alarm: " + text);
        source.close();
    }

    /** The note cannot be written, but the finished archive is there. */
    static void testFullStorageDoesNotLoseTheArchive() throws Exception {
        AgentStore source = new AgentStore(app());
        source.createMemory("fact", "Memory one");
        String damaged = source.createMemory("fact", "Memory two").id;
        source.getWritableDatabase().execSQL("UPDATE memories SET sealed_payload=zeroblob(60) WHERE id='" + damaged + "'");
        source.getWritableDatabase().execSQL("CREATE TRIGGER full_storage BEFORE INSERT ON audit "
            + "BEGIN SELECT RAISE(ABORT, 'database or disk is full'); END");
        fails(android.database.SQLException.class, () -> source.appendSystemAudit("x"), "nothing can be recorded");
        byte[] archive = source.exportArchive(PASSPHRASE);
        that(!recorded(source, "archive_export_incomplete"), "no note");
        source.close();
        AgentStore target = new AgentStore(more());
        same(1, review(target, archive).omitted(), "the archive names the number");
        same(1, importInto(target, archive, false).memoriesImported, "and can be imported");
        target.close();
    }

    private static String only(AgentStore store) throws Exception {
        return store.listMemories().size() == 1 ? store.listMemories().get(0).content : "not one memory";
    }

    /** The archive with the good copies helps the device whose own copies are damaged. */
    static void testArchiveReplacesDamagedRows() throws Exception {
        AgentStore store = new AgentStore(app());
        String memory = store.createMemory("fact", "Memory one").id;
        String task = store.createTask("Task one").id;
        String healthy = store.createTask("Task two").id;
        byte[] archive = store.exportArchive(PASSPHRASE);
        same("0 0", review(store, archive).conflicts.size() + " " + review(store, archive).damagedTasks.size(), "nothing to replace");
        for (String table : new String[]{"memories WHERE id='" + memory, "tasks WHERE id='" + task})
            store.getWritableDatabase().execSQL("UPDATE " + table.replace(" WHERE", " SET sealed_payload=zeroblob(60) WHERE") + "'");

        AgentStore.ArchiveReview review = review(store, archive);
        same(null, review.conflicts.get(memory).local, "the user sees that the local copy cannot be read");
        same("Memory one", review.conflicts.get(memory).incoming.content, "and the other one");
        same(java.util.Collections.singleton(task), review.damagedTasks, "the damaged task");
        for (boolean en : new boolean[]{true, false})
            that(ArchiveText.importConfirm(review, en).contains(T.format("archive.damaged_tasks", en, 1)), "is named before the import");
        fails(IllegalArgumentException.class, () -> store.importReviewedArchive(review, new HashMap<>()), "the user decides");
        HashMap<String, Boolean> choice = new HashMap<>();
        choice.put(memory, false);
        same(0, store.importReviewedArchive(review, choice).memoriesReplaced, "kept if the user wants that");
        same("Task one", store.getTask(task).title, "the task is back");
        same("Task two", store.getTask(healthy).title, "the other one is not touched");
        that(recorded(store, "task_restored_from_archive"), "recorded");

        fails(IllegalStateException.class, () -> store.importReviewedArchive(review, choice), "the review is out of date now");
        choice.put(memory, true);
        AgentStore.ArchiveReview second = review(store, archive);
        same(0, second.damagedTasks.size(), "nothing left to do for the task");
        same(1, store.importReviewedArchive(second, choice).memoriesReplaced, "replaced");
        same("Memory one", only(store), "the memory is back");
        same(1, store.exportSyncRecords().size(), "and can be synced");
        that((Boolean) store.auditIntegrity().get("ok"), "audit trail");
        store.close();
    }

    private static ExecutionPlan calendarPlan(String id) {
        ExecutionPlan.Step step = new ExecutionPlan.Step(0, "Add", LocalCalendarProvider.CAPABILITY, "", "",
            ExecutionPlan.STEP_PENDING, "", 0);
        return new ExecutionPlan(id, "Task", java.util.Collections.singletonList(step), 1, 0);
    }

    private static void damageTask(AgentStore store, String id) {
        store.getWritableDatabase().execSQL("UPDATE tasks SET sealed_payload=zeroblob(60) WHERE id='" + id + "'");
    }

    private static org.json.JSONObject draft() throws Exception {
        return ExternalAction.calendarDraft("Call", 1000, 2000).put("draftId", "draft-1");
    }

    /** A task whose calendar draft waits for the user. */
    private static String readyTask(AgentStore store) throws Exception {
        String id = store.createTask("Task one").id;
        store.savePlan(id, calendarPlan(id));
        store.getWritableDatabase().execSQL("UPDATE tasks SET status='active', execution_version=2 WHERE id='" + id + "'");
        store.prepareExternalDraft(id, 0, draft().toString());
        return id;
    }

    /** The archive is from before the action ran, so its copy must not offer the action again. */
    static void testRestoredTaskDoesNotRepeatAnAction() throws Exception {
        AgentStore store = new AgentStore(app());
        String id = store.createTask("Task one").id;
        byte[] unplanned = store.exportArchive(PASSPHRASE);
        store.savePlan(id, calendarPlan(id));
        store.getWritableDatabase().execSQL("UPDATE tasks SET status='active', execution_version=2 WHERE id='" + id + "'");
        org.json.JSONObject draft = ExternalAction.calendarDraft("Call", 1000, 2000).put("draftId", "draft-1");
        store.prepareExternalDraft(id, 0, draft.toString());
        byte[] ready = store.exportArchive(PASSPHRASE);

        // Nothing was handed off: the copy goes on where it was.
        damageTask(store, id);
        same(1, store.importReviewedArchive(review(store, ready), new HashMap<>()).tasksImported, "restored");
        same(AgentStore.WAITING_FOR_USER, store.getTask(id).status, "still waiting");
        store.claimExternalAction(id, 0, "draft-1", new org.json.JSONObject(draft.toString()));

        damageTask(store, id);
        store.importReviewedArchive(review(store, ready), new HashMap<>());
        AgentStore.Task task = store.getTask(id);
        same(AgentStore.OUTCOME_UNKNOWN + " " + ExecutionPlan.STEP_UNKNOWN, task.status + " " + task.plan.steps.get(0).status, "after the hand-off");
        fails(IllegalStateException.class, () -> store.claimExternalAction(id, 0, "draft-1",
            new org.json.JSONObject(draft.toString())), "the action is not offered again");

        damageTask(store, id);
        store.importReviewedArchive(review(store, unplanned), new HashMap<>());
        same(AgentStore.OUTCOME_UNKNOWN, store.getTask(id).status, "a copy without a plan would be planned again");
        store.close();
    }

    /** The app knows that nothing was handed off, so the user may try again. */
    static void testRestoredTaskAfterAFailedLaunch() throws Exception {
        AgentStore store = new AgentStore(app());
        String id = readyTask(store);
        String attempt = store.claimExternalAction(id, 0, "draft-1", draft());
        that(store.recordExternalOutcome(id, 0, attempt, true, "launch_exception"), "the launch failed");
        byte[] failed = store.exportArchive(PASSPHRASE);
        damageTask(store, id);
        store.importReviewedArchive(review(store, failed), new HashMap<>());
        same(AgentStore.FAILED + " " + ExecutionPlan.STEP_FAILED,
            store.getTask(id).status + " " + store.getTask(id).plan.steps.get(0).status, "retry is possible");
        store.close();
    }

    /** The file picker did not open, or was closed: nothing was written, and the copy says so. */
    static void testRestoredDocumentTaskWithoutAWrite() throws Exception {
        for (boolean closed : new boolean[]{false, true}) {
            AgentStore store = new AgentStore(app());
            String id = store.createDocumentTask("Task one", "# Text", new org.json.JSONArray()).id;
            org.json.JSONObject content = new org.json.JSONObject(store.getTask(id).plan.steps.get(0).observation);
            String attempt = store.claimExternalAction(id, 0, content.getString("draftId"), content);
            if (closed) store.cancelDocumentPicker(id, attempt);
            else that(store.recordExternalOutcome(id, 0, attempt, true, "document_picker_launch_failed"), "the launch failed");
            AgentStore.Task before = store.getTask(id);
            byte[] archive = store.exportArchive(PASSPHRASE);
            damageTask(store, id);
            store.importReviewedArchive(review(store, archive), new HashMap<>());
            AgentStore.Task after = store.getTask(id);
            same(before.status + " " + before.plan.steps.get(0).status,
                after.status + " " + after.plan.steps.get(0).status, "as before");
            same(closed ? AgentStore.CANCELLED : AgentStore.FAILED, after.status, "status");
            store.close();
        }
    }

    /** With the attempt from the audit trail the file can still be verified. */
    static void testRestoredTaskKeepsTheAttempt() throws Exception {
        AgentStore store = new AgentStore(app());
        String id = readyTask(store);
        byte[] ready = store.exportArchive(PASSPHRASE);
        String attempt = store.claimExternalAction(id, 0, "draft-1", draft());
        damageTask(store, id);
        store.importReviewedArchive(review(store, ready), new HashMap<>());
        same(attempt, new org.json.JSONObject(store.getTask(id).plan.steps.get(0).observation).optString("attemptId"), "attempt");
        store.close();
    }

    /** An outcome that is unknown stays so, also if the trail lost the hand-off and the copy has no steps yet. */
    static void testRestoredTaskWithoutItsHistory() throws Exception {
        AgentStore store = new AgentStore(app());
        String id = store.createTask("Task one").id;
        store.savePlan(id, new ExecutionPlan(id, "Task", java.util.Collections.emptyList(), 1, 0));
        byte[] archive = store.exportArchive(PASSPHRASE);
        store.getWritableDatabase().execSQL("UPDATE tasks SET status='outcome_unknown' WHERE id='" + id + "'");
        damageTask(store, id);
        store.importReviewedArchive(review(store, archive), new HashMap<>());
        same(AgentStore.OUTCOME_UNKNOWN, store.getTask(id).status, "not planned again");
        store.close();
    }

    /** A task that never had an external action comes back as the archive has it. */
    static void testRestoredTaskWithoutActionStaysCompleted() throws Exception {
        AgentStore store = new AgentStore(app());
        String id = store.createTask("Task one").id;
        byte[] queued = store.exportArchive(PASSPHRASE);
        // A completed task without a result would not be a valid record.
        android.content.ContentValues values = new android.content.ContentValues();
        values.put("status", AgentStore.COMPLETED);
        values.put("sealed_payload", SealedBlob.seal(new StoreKeys(), StoreKeys.CURRENT, new org.json.JSONObject().put("title", "Task one")
            .put("result", "Done").toString().getBytes(StandardCharsets.UTF_8), AgentStore.place("tasks", id)));
        values.put("execution_version", 2);
        store.getWritableDatabase().update("tasks", values, "id=?", new String[]{id});
        byte[] completed = store.exportArchive(PASSPHRASE);
        for (byte[] archive : new byte[][]{completed, queued}) {
            store.getWritableDatabase().execSQL("UPDATE tasks SET status='completed' WHERE id='" + id + "'");
            damageTask(store, id);
            store.importReviewedArchive(review(store, archive), new HashMap<>());
            same(archive == completed ? AgentStore.COMPLETED : AgentStore.QUEUED, store.getTask(id).status, "as in the archive");
        }
        that(!recorded(store, "imported_action_outcome_unknown"), "no false note");
        store.close();
    }

    static void testRestoredTaskStaysCancelled() throws Exception {
        AgentStore store = new AgentStore(app());
        String id = readyTask(store);
        byte[] archive = store.exportArchive(PASSPHRASE);
        store.getWritableDatabase().execSQL("UPDATE tasks SET status='cancelled' WHERE id='" + id + "'");
        damageTask(store, id);
        store.importReviewedArchive(review(store, archive), new HashMap<>());
        AgentStore.Task task = store.getTask(id);
        same(AgentStore.CANCELLED + " " + ExecutionPlan.STEP_CANCELLED + " Task one",
            task.status + " " + task.plan.steps.get(0).status + " " + task.title, "cancelled");
        store.close();
    }

    /** A key store that fails now says nothing about the row, so nothing is replaced. */
    static void testBusyKeyStoreStopsTheImport() throws Exception {
        Context context = app();
        AgentStore store = new AgentStore(context);
        store.createMemory("fact", "Memory one");
        store.createTask("Task one");
        byte[] archive = store.exportArchive(PASSPHRASE);
        store.close();
        // The store remembers a key once it had it, so ask a new one.
        AgentStore busy = new AgentStore(context);
        busy.countTasks();
        KeystoreKeys.broken = true;
        fails(java.security.KeyStoreException.class, () -> review(busy, archive), "the import fails");
        KeystoreKeys.broken = false;
        same("Memory one", only(busy), "nothing was changed");
        busy.close();
    }

    static void testArchiveAfterALostStorageKey() throws Exception {
        Context context = app();
        new OldDatabase(context, 20).create();
        AgentStore copy = new AgentStore(context);
        byte[] archive = copy.exportArchive(PASSPHRASE);
        copy.close();
        Context lost = more();
        new OldDatabase(lost, 20).create();
        KeystoreKeys.HIDDEN.add(StoreKeys.LEGACY_STORAGE);
        StoreUpgrade.acceptLostStorageKey(lost);
        StoreGate.prepare(lost);
        AgentStore store = new AgentStore(lost);
        same(0, store.listMemories().size() + store.listTasks().size(), "nothing can be read");
        AgentStore.ArchiveReview review = review(store, archive);
        HashMap<String, Boolean> choices = new HashMap<>();
        for (String id : review.conflicts.keySet()) choices.put(id, true);
        same(2, store.importReviewedArchive(review, choices).memoriesReplaced, "both memories are back");
        same("Old task", store.getTask(OldDatabase.TASK).title, "and the task");
        KeystoreKeys.HIDDEN.clear();
        store.close();
    }

    static void testOriginTravelsWithTheArchive() throws Exception {
        AgentStore source = new AgentStore(app());
        source.appendSystemAudit("first");
        byte[] archive = source.exportArchive(PASSPHRASE);
        MemoryArchive.Data data = MemoryArchive.decrypt(new ByteArrayInputStream(archive), PASSPHRASE, false);
        same(AuditChain.DIGEST_VERSION_ORIGIN, data.audit.get(0).digestVersion, "version");
        same("local", data.audit.get(0).origin, "origin");
        AgentStore.AuditEvent row = data.audit.get(0);
        data.audit.set(0, new AgentStore.AuditEvent(row.id, row.taskId, row.occurredAt, row.event, row.prevHash, row.hash,
            row.digestVersion, "imported"));
        byte[] changed = MemoryArchive.encrypt(data, PASSPHRASE);
        fails(IOException.class, () -> source.reviewArchive(new ByteArrayInputStream(changed), PASSPHRASE, false), "another origin");
        source.close();
    }

    static void testComposedAndDecomposedPassphrase() throws Exception {
        byte[] archive = ArchiveContainer.seal(new byte[]{7}, "caf\u00e9 caf\u00e9 caf\u00e9".toCharArray());
        same(7, (int) ArchiveContainer.open(archive, "cafe\u0301 cafe\u0301 cafe\u0301".toCharArray(), false)[0], "same text, same key");
    }

    static void testOldArchive() throws Exception {
        char[] passphrase = "traceweave-migration-2026".toCharArray();
        AgentStore store = new AgentStore(app());
        ArchiveContainer.LegacyException refused = (ArchiveContainer.LegacyException) fails(
            ArchiveContainer.LegacyException.class,
            () -> store.reviewArchive(new ByteArrayInputStream(oldArchive), passphrase, false), "needs a confirmation");
        that(refused.version >= 1 && refused.version <= 3, "names the format");
        fails(ArchiveContainer.LegacyException.class,
            () -> store.importArchive(new ByteArrayInputStream(oldArchive), passphrase, false), "no way around it");
        AgentStore.ArchiveReview review = store.reviewArchive(new ByteArrayInputStream(oldArchive), passphrase, true);
        that(review.legacy(), "marked");
        store.importReviewedArchive(review, new HashMap<>());
        that(recorded(store, "archive_imported_legacy:taos" + refused.version), "recorded as legacy");
        that(store.listMemories().size() > 0, "content");
        for (int version : new int[]{0, 4, 5, 255}) {
            byte[] changed = oldArchive.clone();
            changed[4] = (byte) version;
            fails(IOException.class, () -> ArchiveContainer.open(changed, passphrase, true), "unknown version " + version);
        }
        byte[] relabelled = oldArchive.clone();
        relabelled[4] = (byte) (oldArchive[4] == 1 ? 2 : 1);
        fails(SecurityException.class, () -> ArchiveContainer.open(relabelled, passphrase, true), "another old version");
        byte[] cheap = oldArchive.clone();
        cheap[8] ^= 1;
        fails(IOException.class, () -> ArchiveContainer.open(cheap, passphrase, true), "another iteration count");
        fails(SecurityException.class, () -> ArchiveContainer.open(oldArchive, "traceweave-migration-2027".toCharArray(), true), "wrong passphrase");
        store.close();
    }

    // Pairing and sync

    static void testPairingAndSync() throws Exception {
        Context phone = app();
        AgentStore store = new AgentStore(phone), other = new AgentStore(more());
        DeviceIdentity key = DeviceIdentity.openOrCreate(phone, 0);
        SyncProbe.SoftwareKey otherKey = new SyncProbe.SoftwareKey();
        int pairPort = freePort();
        int users = freePort();
        Future<AgentStore.Pairing> server = THREADS.submit(
            () -> SyncPairing.serve(other, otherKey, pairPort, SyncProbe.user(users, true), LONG_MS));
        AgentStore.Pairing peer = SyncPairingRetry.dial(store, key, pairPort, SyncProbe.user(users, false));
        AgentStore.Pairing back = server.get(30, TimeUnit.SECONDS);
        that(Arrays.equals(otherKey.publicKey(), peer.publicKey()), "the full key of the other device");
        same(key.keyId(), back.deviceId, "and ours over there");
        same(1, store.pairingCount(), "stored");
        that(recorded(store, "sync_session_accepted:pair_dial") && recorded(other, "sync_session_accepted:pair_serve"), "recorded");
        that(recorded(store, "pair_created:" + peer.shortId()), "pairing recorded");

        store.createMemory("fact", "From the phone");
        other.createMemory("fact", "From the other device");
        int port = freePort();
        Future<Integer> serving = THREADS.submit(() -> SyncRunner.serve(other, otherKey, back, port, LONG_MS));
        int applied = SyncRunnerRetry.dial(store, key, peer, port);
        // The answer repeats our own record, which counts as well.
        same(2, applied, "applied here");
        same(1, serving.get(30, TimeUnit.SECONDS), "requests answered");
        same(2, store.listMemories().size(), "both memories here");
        same(2, other.listMemories().size(), "both memories there");
        that(recorded(store, "sync_session_accepted:dial:" + peer.shortId()), "recorded here");
        that(recorded(other, "sync_session_accepted:serve:" + back.shortId()), "recorded there");
        same("ok:2", store.syncCursor(peer.deviceId).lastResult, "result");
        that((Boolean) store.auditIntegrity().get("ok") && (Boolean) other.auditIntegrity().get("ok"), "audit trails");

        // Revoked: the other device does not know us any more, so our session is refused.
        SyncPairing.revoke(other, back.deviceId);
        same(0, other.pairingCount(), "revoked");
        same(null, other.pairing(back.deviceId), "gone");
        that(recorded(other, "pair_revoked:" + back.shortId()), "recorded");
        SyncProbe.SoftwareKey third = new SyncProbe.SoftwareKey();
        AgentStore.Pairing thirdPairing = other.savePairing(third.publicKey(), "sync_session_accepted:test");
        int nextPort = freePort();
        Future<Integer> refusing = THREADS.submit(() -> SyncRunner.serve(other, otherKey, thirdPairing, nextPort, 4_000));
        Throwable refused = fails(Exception.class, () -> SyncRunnerRetry.dial(store, key, peer, nextPort), "a revoked device");
        that(!"internal".equals(SyncFailure.reason(refused)), "named: " + refused);
        that(cause(refusing) instanceof IOException, "the listener waited for its own peer");
        that(recorded(other, "sync_session_refused:serve:"), "the refusal is recorded");
        that(recorded(other, "sync_session_failed:serve:timeout"), "and the end of the wait");
        that(recorded(store, "sync_session_rejected:dial:") || recorded(store, "sync_session_failed:dial:"), "and here");
        that(store.syncCursor(peer.deviceId).lastResult.startsWith("failed:"), "shown to the user");
        store.close();
        other.close();
    }

    /** Runs {@code action} once, when the session has made its first checks and is about to connect. */
    private static SyncTransport.DeviceKey interrupted(SyncTransport.DeviceKey key, Runnable action) {
        return new SyncTransport.DeviceKey() {
            @Override public byte[] p256() { return key.p256(); }
            @Override public byte[] sign(byte[] message) throws Exception { return key.sign(message); }
            @Override public byte[] seed() throws Exception {
                action.run();
                return key.seed();
            }
        };
    }

    /** Runs {@code action} directly after the first signature, so the second one comes too late. */
    private static SyncTransport.DeviceKey afterFirstSignature(SyncTransport.DeviceKey key, int[] signatures, Runnable action) {
        return new SyncTransport.DeviceKey() {
            @Override public byte[] p256() { return key.p256(); }
            @Override public byte[] seed() throws Exception { return key.seed(); }
            @Override public byte[] sign(byte[] message) throws Exception {
                byte[] signature = key.sign(message);
                if (++signatures[0] == 1) action.run();
                return signature;
            }
        };
    }

    static void testRevokedWhileWaiting() throws Exception {
        AgentStore store = new AgentStore(app()), other = new AgentStore(more());
        SyncProbe.SoftwareKey key = new SyncProbe.SoftwareKey(), otherKey = new SyncProbe.SoftwareKey();
        AgentStore.Pairing peer = store.savePairing(otherKey.publicKey(), "sync_session_accepted:test");
        AgentStore.Pairing back = other.savePairing(key.publicKey(), "sync_session_accepted:test");
        store.createMemory("fact", "From the removed device");
        other.createMemory("fact", "Private");
        int port = freePort();
        Future<Integer> serving = THREADS.submit(() -> SyncRunner.serve(other,
            interrupted(otherKey, () -> other.deletePairing(back.deviceId)), back, port, LONG_MS));
        fails(Exception.class, () -> SyncRunnerRetry.dial(store, key, peer, port), "the listener was waiting already");
        same("revoked", SyncFailure.reason(cause(serving)), "the listener names the reason");
        that(recorded(other, "sync_session_rejected:serve:revoked"), "recorded");
        same(1, other.listMemories().size(), "nothing was stored there");
        same(1, store.listMemories().size(), "and nothing was sent back");
        same(null, other.syncCursor(back.deviceId), "no trace of the removed device");

        // The dialling side: removed after the certificate was signed, while the connection is made.
        AgentStore.Pairing again = other.savePairing(key.publicKey(), "sync_session_accepted:test");
        int nextPort = freePort();
        boolean[] asked = new boolean[1];
        byte[] otherPublic = otherKey.publicKey();
        Future<java.util.Map<String, Integer>> listener = THREADS.submit(() -> {
            fails(IOException.class, () -> SyncTransport.serve(key, nextPort, otherPublic, request -> {
                asked[0] = true;
                return request;
            }, 6_000), "nobody asked");
            return SyncTransport.refusals();
        });
        int[] signatures = new int[1];
        // A listener that is not ready yet would end the first try too early to test the last check.
        Thread.sleep(1_000);
        Throwable refused = fails(SyncRefused.class, () -> SyncRunnerRetry.dial(other,
            afterFirstSignature(otherKey, signatures, () -> other.deletePairing(again.deviceId)), again, nextPort), "removed before sending");
        same("revoked", SyncFailure.reason(refused), "reason");
        same(1, signatures[0], "the proof was not signed");
        that(!listener.get(30, TimeUnit.SECONDS).isEmpty(), "although the listener had accepted the connection");
        that(!asked[0], "no request was sent");
        that(recorded(other, "sync_session_rejected:dial:revoked"), "recorded");
        same(null, other.syncCursor(again.deviceId), "no trace here either");

        fails(SyncRefused.class, () -> other.answerSync(again, new java.util.ArrayList<>()), "no answer");
        fails(SyncRefused.class, () -> other.applySync(again, new java.util.ArrayList<>()), "no merge");
        fails(SyncRefused.class, () -> other.syncRequest(again), "no request");
        store.close();
        other.close();
    }

    private static java.util.List<AgentStore.SyncRecord> records(int count) throws Exception {
        java.util.ArrayList<AgentStore.SyncRecord> records = new java.util.ArrayList<>();
        java.util.TreeMap<String, Long> clock = new java.util.TreeMap<>();
        clock.put("other-device", 7L);
        for (int index = 0; index < count; index++) records.add(new AgentStore.SyncRecord(java.util.UUID.randomUUID().toString(),
            "fact", "x", "user", "", 0, clock, OldDatabase.sha256("x"), false));
        return records;
    }

    static void testTooMuchIsRefusedBeforeConnecting() throws Exception {
        AgentStore store = new AgentStore(app()), other = new AgentStore(more());
        SyncProbe.SoftwareKey key = new SyncProbe.SoftwareKey(), otherKey = new SyncProbe.SoftwareKey();
        AgentStore.Pairing peer = store.savePairing(otherKey.publicKey(), "sync_session_accepted:test");
        AgentStore.Pairing back = other.savePairing(key.publicKey(), "sync_session_accepted:test");
        store.mergeSyncRecords(records(300));
        other.mergeSyncRecords(records(250));
        // Each side alone fits, both together do not: the listener undoes the merge.
        int port = freePort();
        Future<Integer> serving = THREADS.submit(() -> SyncRunner.serve(other, otherKey, back, port, LONG_MS));
        Throwable closed = fails(IOException.class, () -> SyncRunnerRetry.dial(store, key, peer, port), "the answer would be too large");
        same("closed_late", SyncFailure.reason(closed), "the dialling side knows only that it was closed late");
        same("failed:closed_late", store.syncCursor(peer.deviceId).lastResult, "shown in its list of devices");
        that(recorded(store, "sync_session_failed:dial:closed_late"), "and recorded");
        for (boolean en : new boolean[]{true, false}) {
            that(ErrorText.session(closed, en).contains("500"), "with a hint at the limit");
            that(!ErrorText.reason("closed", en).contains("500"), "which another closed connection does not get");
        }
        same("too_large", SyncFailure.reason(cause(serving)), "the listener says why");
        same("300 250", store.countMemories() + " " + other.countMemories(), "both sides are unchanged");

        store.mergeSyncRecords(records(201));
        SyncTransport.DeviceKey unused = interrupted(key, () -> { throw new AssertionError("a connection was started"); });
        for (Checks.Body side : new Checks.Body[]{() -> SyncRunner.dial(store, unused, peer, "127.0.0.1", port, 1_000),
                () -> SyncRunner.serve(store, unused, peer, port, 1_000)})
            same("too_large", SyncFailure.reason(fails(SyncRefused.class, side, "501 records")), "reason");
        that(recorded(store, "sync_session_failed:dial:too_large") && recorded(store, "sync_session_failed:serve:too_large"), "recorded");
        same("failed:too_large", store.syncCursor(peer.deviceId).lastResult, "shown in the list of devices");
        store.close();
        other.close();
    }

    /** A deletion takes the place of its memory, so the user must know that it counts. */
    static void testDeletionsCountTowardsTheLimit() throws Exception {
        AgentStore store = new AgentStore(app());
        AgentStore.Pairing peer = store.savePairing(new SyncProbe.SoftwareKey().publicKey(), "sync_session_accepted:test");
        java.util.ArrayList<AgentStore.SyncRecord> deletions = new java.util.ArrayList<>();
        java.util.TreeMap<String, Long> clock = new java.util.TreeMap<>();
        clock.put("other-device", 7L);
        for (int index = 0; index < 500; index++)
            deletions.add(new AgentStore.SyncRecord(java.util.UUID.randomUUID().toString(), "fact", null, "user", "", 0, clock, null, true));
        store.mergeSyncRecords(deletions);
        store.syncRequest(peer);
        String last = store.createMemory("fact", "The only memory").id;
        fails(SyncRefused.class, () -> store.syncRequest(peer), "one memory and 500 deletions");
        store.deleteMemory(last);
        fails(SyncRefused.class, () -> store.syncRequest(peer), "deleting it does not help");
        for (String reason : new String[]{"too_large", "closed_late"}) {
            String english = ErrorText.reason(reason, true), chinese = ErrorText.reason(reason, false);
            that(english.contains("500 records") && english.contains("eleted memories and open conflicts count"), "said for " + reason);
            that(chinese.contains("500") && chinese.contains("已删除的记忆和未解决的冲突也"), "in Chinese for " + reason);
        }
        store.close();
    }

    /** Opening the records takes long on a phone. Meanwhile another screen must be able to read. */
    static void testSyncRequestDoesNotLockTheDatabase() throws Exception {
        Context context = app();
        AgentStore first = new AgentStore(context);
        first.createMemory("fact", "Memory one");
        byte[] key = new SyncProbe.SoftwareKey().publicKey();
        AgentStore.Pairing peer = first.savePairing(key, "sync_session_accepted:test");
        first.close();
        AgentStore job = new AgentStore(context), screen = new AgentStore(context);
        same(1, screen.countMemories(), "the screen is open");
        int[] read = new int[1];
        // The first record needs this key.
        KeystoreKeys.asked = alias -> {
            if (alias.equals(StoreKeys.CONTENT)) read[0] = screen.countMemories();
        };
        try {
            that(job.syncRequest(peer).length > 0, "the request");
        } finally {
            KeystoreKeys.asked = null;
        }
        same(1, read[0], "read while the records are opened");
        job.close();
        screen.close();
    }

    /** A device that answers at the right address with another key must not get our records. */
    static void testWrongPeer() throws Exception {
        Context phone = app();
        AgentStore store = new AgentStore(phone);
        store.createMemory("fact", "Private");
        DeviceIdentity key = DeviceIdentity.openOrCreate(phone, 0);
        AgentStore.Pairing expected = store.savePairing(new SyncProbe.SoftwareKey().publicKey(), "sync_session_accepted:test");
        SyncProbe.SoftwareKey impostor = new SyncProbe.SoftwareKey();
        byte[] phoneKey = key.publicKey();
        int port = freePort();
        boolean[] asked = new boolean[1];
        Future<Integer> serving = THREADS.submit(() -> SyncTransport.serve(impostor, port, phoneKey, request -> {
            asked[0] = true;
            return request;
        }, 4_000));
        Throwable error = fails(SecurityException.class, () -> SyncRunnerRetry.dial(store, key, expected, port), "impostor");
        that(SyncFailure.rejected(SyncFailure.reason(error)), "rejected: " + error);
        that(recorded(store, "sync_session_rejected:dial:"), "recorded");
        cause(serving);
        that(!asked[0], "no request was sent");
        store.close();
    }

    static void testWrongPairingCode() throws Exception {
        Context phone = app();
        AgentStore store = new AgentStore(phone);
        DeviceIdentity key = DeviceIdentity.openOrCreate(phone, 0);
        SyncProbe.SoftwareKey otherKey = new SyncProbe.SoftwareKey();
        // The user types what is on the same screen.
        for (boolean own : new boolean[]{true, false}) {
            int port = freePort();
            int[] asked = new int[1];
            SyncTransport.PairPrompt wrong = (shown, left) -> {
                asked[0]++;
                return own ? shown : null;
            };
            Future<byte[]> server = THREADS.submit(() -> SyncTransport.pairServe(otherKey, port, (shown, left) -> shown, 15_000));
            Throwable error = fails(Exception.class, () -> SyncPairingRetry.dial(store, key, port, wrong),
                own ? "own digits" : "cancelled");
            that(asked[0] >= 1, "the user was asked");
            that(!"internal".equals(SyncFailure.reason(error)), "named: " + error);
            cause(server);
            same(0, store.pairingCount(), "nothing is trusted");
        }
        that(recorded(store, "sync_session_rejected:pair_dial:") || recorded(store, "sync_session_failed:pair_dial:"), "recorded");
        that(!recorded(store, "pair_created:"), "no pairing");
        store.close();
    }

    /** The audit trail is broken: no session starts, on either side. */
    static void testNoSessionWithoutAuditTrail() throws Exception {
        Context phone = app();
        AgentStore store = new AgentStore(phone);
        DeviceIdentity key = DeviceIdentity.openOrCreate(phone, 0);
        AgentStore.Pairing peer = store.savePairing(new SyncProbe.SoftwareKey().publicKey(), "sync_session_accepted:test");
        that(new File(phone.getNoBackupFilesDir(), "audit_witness.v2").delete(), "remove the witness");
        int port = freePort();
        Checks.broken("anchor_witness_missing", () -> wrap(() -> SyncRunner.dial(store, key, peer, "127.0.0.1", port, 1_000)), "dial");
        Checks.broken("anchor_witness_missing", () -> wrap(() -> SyncRunner.serve(store, key, peer, port, 1_000)), "serve");
        Checks.broken("anchor_witness_missing", () -> wrap(() -> SyncPairing.serve(store, key, port, (shown, left) -> null, 1_000)), "pair");
        store.close();
    }

    private static void wrap(Callable<?> body) throws Exception {
        body.call();
    }

    static void testBadArguments() throws Exception {
        SyncProbe.SoftwareKey key = new SyncProbe.SoftwareKey();
        byte[] peer = new SyncProbe.SoftwareKey().publicKey();
        fails(SecurityException.class, () -> SyncTransport.dial(key, "example.com", 1, peer, new byte[1], 1_000), "a host name");
        fails(SecurityException.class, () -> SyncTransport.dial(key, "127.0.0.1", 0, peer, new byte[1], 1_000), "port 0");
        fails(SecurityException.class, () -> SyncTransport.dial(key, "127.0.0.1", 1, new byte[65], new byte[1], 1_000), "not a device key");
        fails(SecurityException.class, () -> SyncTransport.dial(key, "127.0.0.1", 1, peer, new byte[(1 << 20) + 1], 1_000), "a large request");
        AgentStore store = new AgentStore(app());
        byte[] changed = peer.clone();
        changed[0] ^= 1;
        fails(SecurityException.class, () -> store.savePairing(changed, "x"), "an unknown kind of key is not stored");
        fails(SecurityException.class, () -> store.savePairing(Arrays.copyOf(peer, peer.length - 1), "x"), "a cut key");
        same(0, store.pairingCount(), "nothing stored");
        AgentStore.Pairing pairing = store.savePairing(peer, "sync_session_accepted:test");
        store.getWritableDatabase().execSQL("UPDATE pairings SET sealed_public_key=zeroblob(100)");
        AgentStore.Pairing damaged = store.pairing(pairing.deviceId);
        that(!damaged.usable(), "a damaged key is not used");
        fails(SecurityException.class, damaged::publicKey, "nor returned");
        store.close();
    }

    static void testBackgroundSync() throws Exception {
        Context phone = app();
        AgentStore store = new AgentStore(phone);
        same("skipped: no paired device", AutoSync.runOnce(phone), "nothing to do");
        AgentStore.Pairing first = store.savePairing(new SyncProbe.SoftwareKey().publicKey(), "sync_session_accepted:test");
        AgentStore.Pairing second = store.savePairing(new SyncProbe.SoftwareKey().publicKey(), "sync_session_accepted:test");
        same("skipped: no known address", AutoSync.runOnce(phone), "no address");
        int port = freePort();
        store.rememberSyncAddress(first.deviceId, "127.0.0.1", port);
        store.rememberSyncAddress(second.deviceId, "127.0.0.1", port);
        same("failed: identity_damaged", AutoSync.runOnce(phone), "paired without an identity: none is made");
        that(!KeystoreKeys.ENTRIES.containsKey(DeviceIdentity.SIGNER_ALIAS), "no key was made");
        DeviceIdentity.replace(phone);
        AgentStore.Pairing target = AutoSync.pick(store);
        same("failed: network", AutoSync.runOnce(phone), "nobody listens");
        same("failed:network", store.syncCursor(target.deviceId).lastResult, "and the list of devices shows it");
        that(recorded(store, "sync_auto_failed: network") && recorded(store, "sync_session_failed:dial:network"), "recorded");
        store.close();
    }

    /** The system log is open to other tools: it names no device and no numbers. */
    static void testBackgroundSyncLogsFixedWords() throws Exception {
        Context phone = app();
        AgentStore store = new AgentStore(phone), other = new AgentStore(more());
        SyncProbe.SoftwareKey otherKey = new SyncProbe.SoftwareKey();
        DeviceIdentity key = DeviceIdentity.openOrCreate(phone, 0);
        AgentStore.Pairing peer = store.savePairing(otherKey.publicKey(), "sync_session_accepted:test");
        AgentStore.Pairing back = other.savePairing(key.publicKey(), "sync_session_accepted:test");
        store.createMemory("fact", "Memory one");
        int port = freePort();
        store.rememberSyncAddress(peer.deviceId, "127.0.0.1", port);
        Future<Integer> serving = THREADS.submit(() -> SyncRunner.serve(other, otherKey, back, port, LONG_MS));
        String result = "";
        for (int attempt = 0; attempt < 40 && !result.equals("completed"); attempt++) {
            android.util.Log.LINES.setLength(0);
            result = AutoSync.runOnce(phone);
            if (!result.equals("completed")) Thread.sleep(100);
        }
        same("completed", result, "one fixed word");
        same(1, serving.get(30, TimeUnit.SECONDS), "answered");
        same("AgentOsAutoSync auto_sync completed\n", android.util.Log.LINES.toString(), "the whole log");
        that(recorded(store, "sync_auto_completed: " + peer.shortId() + " applied=1"), "the details are in the audit trail");
        store.close();
        other.close();
    }

    static void testBackgroundSyncWaitsForTheUpgrade() throws Exception {
        Context phone = app();
        new OldDatabase(phone, 20).create();
        KeystoreKeys.HIDDEN.add(StoreKeys.LEGACY_STORAGE);
        same("failed: storage", AutoSync.runOnce(phone), "the old database cannot be upgraded now");
        KeystoreKeys.HIDDEN.clear();
        same("skipped: no paired device", AutoSync.runOnce(phone), "later it works");
    }

    /** Small helpers that retry until the listener of the other thread is there. */
    private static final class SyncPairingRetry {
        static AgentStore.Pairing dial(AgentStore store, SyncTransport.DeviceKey key, int port, SyncTransport.PairPrompt prompt) throws Exception {
            return SyncProbe.dialing(() -> SyncPairing.dial(store, key, new AddressParser.Address("127.0.0.1", port), prompt, LONG_MS));
        }
    }

    private static final class SyncRunnerRetry {
        static int dial(AgentStore store, SyncTransport.DeviceKey key, AgentStore.Pairing peer, int port) throws Exception {
            return SyncProbe.dialing(() -> SyncRunner.dial(store, key, peer, "127.0.0.1", port, LONG_MS));
        }
    }
}
