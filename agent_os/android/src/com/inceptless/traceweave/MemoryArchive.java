// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.IOException;
import java.io.InputStream;
import java.nio.ByteBuffer;
import java.nio.charset.CharacterCodingException;
import java.nio.charset.CodingErrorAction;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashSet;
import java.util.Set;
import java.util.UUID;

/** The records inside an archive. {@link ArchiveContainer} protects them. */
final class MemoryArchive {
    private static final String FORMAT = ArchiveCompat.FORMAT;
    private static final int SCHEMA_VERSION = 7;
    /** The first version that says what is missing and covers the origin of audit rows. */
    private static final int SCHEMA_STATED = 7;
    static final int MAX_RECORDS = 20000;

    static final class Data {
        final ArrayList<AgentStore.Task> tasks = new ArrayList<>();
        final ArrayList<AgentStore.Memory> memories = new ArrayList<>();
        final ArrayList<AgentStore.AuditEvent> audit = new ArrayList<>();
        final ArrayList<AgentStore.Tombstone> tombstones = new ArrayList<>();
        long exportedAt;
        /** Version of the container this came from; 1 to 3 are the old formats. */
        int containerVersion = ArchiveContainer.CURRENT;
        /** Chain head of the audit rows inside this archive, so an outside copy can be checked. */
        String auditHead = "";
        int auditCount;
        /** What the import found out about these rows; never read from the archive. */
        String auditChecked = ArchiveAudit.UNVERIFIED;
        /** True when the archive carries only the newest audit rows; {@link #auditReason} says why. */
        boolean auditTrimmed;
        /** What the exporting device says about its trail; empty if nothing is wrong or missing. */
        String auditReason = "";
        int auditTotal;
        /** Records that were unreadable or invalid on the exporting device and are not in this archive. */
        int omitted;
    }

    private MemoryArchive() {}

    static byte[] encrypt(Data data, char[] passphrase) throws Exception {
        long recordCount = (long) data.tasks.size() + data.memories.size() + data.audit.size() + data.tombstones.size();
        if (recordCount > MAX_RECORDS) throw new IllegalArgumentException("The archive contains too many records");
        byte[] plaintext = toJson(data).getBytes(StandardCharsets.UTF_8);
        try {
            return ArchiveContainer.seal(plaintext, passphrase);
        } finally {
            Arrays.fill(plaintext, (byte) 0);
        }
    }

    /** @param legacyConfirmed the user agreed to read an archive in one of the old formats */
    static Data decrypt(InputStream input, char[] passphrase, boolean legacyConfirmed) throws Exception {
        byte[] archive = ArchiveContainer.read(input);
        byte[] plaintext = ArchiveContainer.open(archive, passphrase, legacyConfirmed);
        try {
            Data data = fromJson(decodeUtf8(plaintext));
            data.containerVersion = ArchiveContainer.version(archive);
            return data;
        } finally {
            Arrays.fill(plaintext, (byte) 0);
        }
    }

    private static String toJson(Data data) throws Exception {
        JSONObject root = new JSONObject();
        root.put("format", FORMAT);
        root.put("schemaVersion", SCHEMA_VERSION);
        root.put("exportedAt", data.exportedAt);
        JSONArray tasks = new JSONArray();
        for (AgentStore.Task task : data.tasks) tasks.put(taskToJson(task));
        root.put("tasks", tasks);
        JSONArray memories = new JSONArray();
        for (AgentStore.Memory memory : data.memories) memories.put(memoryToJson(memory));
        root.put("memories", memories);
        JSONArray audit = new JSONArray();
        for (AgentStore.AuditEvent event : data.audit) {
            JSONObject item = new JSONObject().put("id", event.id).put("taskId", event.taskId)
                .put("occurredAt", event.occurredAt).put("event", event.event);
            if (event.hash != null && !event.hash.isEmpty()) {
                item.put("prevHash", event.prevHash).put("hash", event.hash)
                    .put("digestVersion", event.digestVersion);
                if (event.digestVersion >= AuditChain.DIGEST_VERSION_ORIGIN) item.put("origin", event.origin);
            }
            audit.put(item);
        }
        root.put("audit", audit);
        JSONArray tombstones = new JSONArray();
        for (AgentStore.Tombstone tombstone : data.tombstones) {
            tombstones.put(new JSONObject().put("entityType", tombstone.entityType)
                .put("entityId", tombstone.entityId).put("deletedAt", tombstone.deletedAt));
        }
        root.put("tombstones", tombstones);
        root.put("auditHead", data.auditHead == null ? "" : data.auditHead);
        root.put("auditCount", data.auditCount);
        if (data.auditTrimmed) root.put("auditTrimmed", true);
        if (data.auditTrimmed || !data.auditReason.isEmpty()) root.put("auditTotal", data.auditTotal);
        if (!data.auditReason.isEmpty()) root.put("auditReason", data.auditReason);
        if (data.omitted > 0) root.put("omittedRecords", data.omitted);
        return root.toString();
    }

    private static JSONObject taskToJson(AgentStore.Task task) throws Exception {
        JSONObject json = new JSONObject().put("id", task.id).put("title", task.title).put("status", task.status)
            .put("createdAt", task.createdAt).put("updatedAt", task.updatedAt)
            .put("executionVersion", task.executionVersion).put("executionStep", task.executionStep)
            .put("checkpointNote", task.checkpointNote).put("result", task.result);
        if (task.plan != null) json.put("plan", DocumentAction.withoutLocalAccess(task.plan).toJson());
        return json;
    }

    private static JSONObject memoryToJson(AgentStore.Memory memory) throws Exception {
        return new JSONObject().put("id", memory.id).put("kind", memory.kind).put("content", memory.content)
            .put("source", memory.source).put("sourceReference", memory.sourceReference)
            .put("createdAt", memory.createdAt).put("updatedAt", memory.updatedAt).put("expiresAt", memory.expiresAt)
            .put("userEdited", memory.userEdited);
    }

    /** False if an import would refuse this task, and the whole archive with it. */
    static boolean accepts(AgentStore.Task task) {
        try {
            // Through the text, because that is what an import reads.
            taskFromJson(new JSONObject(taskToJson(task).toString()), SCHEMA_VERSION);
            return true;
        } catch (Exception error) {
            return false;
        }
    }

    static boolean accepts(AgentStore.AuditEvent event) {
        return validAudit(event.id, event.taskId, event.occurredAt, event.event);
    }

    private static boolean validAudit(String id, String taskId, long occurredAt, String event) {
        return isRecordId(id) && validAuditSubject(taskId) && occurredAt >= 0 && !event.trim().isEmpty()
            && event.length() <= AgentStore.MAX_AUDIT_EVENT_LENGTH;
    }

    static boolean accepts(AgentStore.Memory memory) {
        try {
            memoryFromJson(new JSONObject(memoryToJson(memory).toString()), SCHEMA_VERSION);
            return true;
        } catch (Exception error) {
            return false;
        }
    }

    private static Data fromJson(String json) throws Exception {
        JSONObject root = new JSONObject(json);
        if (!ArchiveCompat.isFormatAccepted(root.getString("format"))) throw new IOException("Unknown Agent OS archive format");
        int schemaVersion = root.getInt("schemaVersion");
        if (schemaVersion < 1 || schemaVersion > SCHEMA_VERSION)
            throw new IOException("Unsupported archive data version");
        // Older writers did not have these, so an old version with them was made by something else.
        if (schemaVersion < SCHEMA_STATED && (root.has("auditReason") || root.has("omittedRecords")))
            throw new IOException("The archive contains a field of a newer version");
        int newestDigest = schemaVersion < SCHEMA_STATED ? AuditChain.DIGEST_VERSION_LENGTH_PREFIXED : AuditChain.CURRENT_DIGEST_VERSION;
        Data data = new Data();
        data.exportedAt = nonNegative(root.getLong("exportedAt"), "exportedAt");
        JSONArray tasks = root.getJSONArray("tasks");
        JSONArray memories = root.getJSONArray("memories");
        JSONArray audit = root.getJSONArray("audit");
        JSONArray tombstones = root.getJSONArray("tombstones");
        data.auditHead = root.optString("auditHead", "");
        data.auditTrimmed = root.optBoolean("auditTrimmed", false);
        data.auditTotal = Math.max(0, root.optInt("auditTotal", 0));
        if (root.has("auditReason")) {
            data.auditReason = root.getString("auditReason");
            if (!ArchiveAudit.knownReason(data.auditReason)) throw new IOException("The archive contains an unknown audit reason");
        } else if (data.auditTrimmed) {
            data.auditReason = ArchiveAudit.UNSTATED;
        }
        data.auditCount = root.optInt("auditCount", 0);
        data.omitted = Math.max(0, root.optInt("omittedRecords", 0));
        long total = (long) tasks.length() + memories.length() + audit.length() + tombstones.length();
        if (total > MAX_RECORDS) throw new IOException("The archive contains too many records");

        Set<String> taskIds = new HashSet<>();
        for (int index = 0; index < tasks.length(); index++) {
            AgentStore.Task task = taskFromJson(tasks.getJSONObject(index), schemaVersion);
            if (!taskIds.add(task.id)) throw new IOException("The archive contains duplicate task IDs");
            data.tasks.add(task);
        }

        Set<String> memoryIds = new HashSet<>();
        for (int index = 0; index < memories.length(); index++) {
            AgentStore.Memory memory = memoryFromJson(memories.getJSONObject(index), schemaVersion);
            if (!memoryIds.add(memory.id)) throw new IOException("The archive contains duplicate memory IDs");
            data.memories.add(memory);
        }

        Set<String> tombstoneKeys = new HashSet<>();
        for (int index = 0; index < tombstones.length(); index++) {
            JSONObject item = tombstones.getJSONObject(index);
            String entityType = item.getString("entityType");
            String entityId = validId(item.getString("entityId"));
            long deletedAt = nonNegative(item.getLong("deletedAt"), "tombstone.deletedAt");
            if (!"task".equals(entityType) && !"memory".equals(entityType))
                throw new IOException("The archive contains an invalid tombstone");
            String key = entityType + ":" + entityId;
            if (!tombstoneKeys.add(key)) throw new IOException("The archive contains duplicate tombstones");
            if (("task".equals(entityType) && taskIds.contains(entityId))
                    || ("memory".equals(entityType) && memoryIds.contains(entityId)))
                throw new IOException("The archive contains deleted content");
            data.tombstones.add(new AgentStore.Tombstone(entityType, entityId, deletedAt));
        }

        Set<String> auditIds = new HashSet<>();
        for (int index = 0; index < audit.length(); index++) {
            JSONObject item = audit.getJSONObject(index);
            String id = item.getString("id");
            String taskId = item.getString("taskId");
            long occurredAt = nonNegative(item.getLong("occurredAt"), "audit.occurredAt");
            String event = item.getString("event");
            // The audit trail is append-only, so it can reference a task this archive does not
            // carry (the task was deleted and only its history remains). The importer drops
            // events for tasks it does not import.
            if (!auditIds.add(id) || !validAudit(id, taskId, occurredAt, event))
                throw new IOException("The archive contains an invalid task history record");
            String hash = item.optString("hash", "");
            String prevHash = item.optString("prevHash", "");
            int digestVersion = item.has("digestVersion") ? item.getInt("digestVersion")
                : AuditChain.DIGEST_VERSION_LEGACY;
            if (digestVersion < AuditChain.DIGEST_VERSION_LEGACY || digestVersion > newestDigest)
                throw new IOException("The archive contains an unknown audit digest version");
            // Only the digest of version 3 covers the origin; without that it would be a mere claim.
            String origin = digestVersion >= AuditChain.DIGEST_VERSION_ORIGIN ? item.getString("origin") : "";
            data.audit.add(new AgentStore.AuditEvent(id, taskId, occurredAt, event, prevHash, hash, digestVersion, origin));
        }
        return data;
    }

    private static AgentStore.Task taskFromJson(JSONObject item, int schemaVersion) throws Exception {
        String id = validId(item.getString("id"));
        String title = item.getString("title");
        String status = item.getString("status");
        long createdAt = nonNegative(item.getLong("createdAt"), "task.createdAt");
        long updatedAt = nonNegative(item.getLong("updatedAt"), "task.updatedAt");
        int executionVersion = schemaVersion >= 2 ? item.optInt("executionVersion", 0) : 0;
        int executionStep = schemaVersion >= 2 ? item.optInt("executionStep", 0) : 0;
        String checkpointNote = schemaVersion >= 2 ? item.optString("checkpointNote", "") : "";
        String result = schemaVersion >= 2 ? item.optString("result", "") : "";
        if (title.trim().isEmpty() || title.length() > 2000 || updatedAt < createdAt)
            throw new IOException("The archive contains an invalid task record");
        if (!AgentStore.QUEUED.equals(status) && !AgentStore.ACTIVE.equals(status)
                && !AgentStore.PAUSED.equals(status) && !AgentStore.WAITING_FOR_USER.equals(status)
                && !AgentStore.FAILED.equals(status) && !AgentStore.COMPLETED.equals(status)
                && !AgentStore.CANCELLED.equals(status) && !AgentStore.OUTCOME_UNKNOWN.equals(status))
            throw new IOException("The archive contains an invalid task status");
        int maxStep = executionVersion >= 2 ? AgentStore.MAX_DYNAMIC_STEPS : 2;
        if (executionVersion < 0 || executionVersion > AgentStore.CURRENT_EXECUTION_VERSION
                || executionStep < 0 || executionStep > maxStep || checkpointNote.length() > 4000 || result.length() > 12000)
            throw new IOException("The archive contains an invalid task checkpoint");
        if (executionVersion == 0 && (executionStep != 0 || !checkpointNote.isEmpty() || !result.isEmpty()))
            throw new IOException("The archive contains an inconsistent task checkpoint");
        if (executionVersion == 1) {
            if ((executionStep >= 1 && checkpointNote.isEmpty()) || (executionStep == 2 && result.isEmpty()))
                throw new IOException("The archive contains an inconsistent task checkpoint");
        } else if (executionVersion == 2) {
            if (AgentStore.COMPLETED.equals(status) && result.isEmpty())
                throw new IOException("The archive contains an inconsistent task checkpoint");
        }
        JSONObject planJson = item.has("plan")
            ? new JSONObject(ArchiveCompat.normalizePlanJson(item.getJSONObject("plan").toString()))
            : null;
        if (planJson != null && planJson.getJSONArray("steps").length() > AgentStore.MAX_DYNAMIC_STEPS)
            throw new IOException("The archive contains an execution plan with too many steps");
        ExecutionPlan plan = planJson == null ? null : ExecutionPlan.fromJson(planJson);
        if (schemaVersion >= 6 && plan != null) {
            try { TaskContext.memories(plan); }
            catch (IllegalStateException error) { throw new IOException("The archive contains an invalid task memory snapshot", error); }
        }
        return new AgentStore.Task(id, title, status, createdAt, updatedAt, 0,
            executionVersion, executionStep, checkpointNote, result, plan);
    }

    private static AgentStore.Memory memoryFromJson(JSONObject item, int schemaVersion) throws Exception {
        String id = validId(item.getString("id"));
        String kind = item.getString("kind");
        String content = item.getString("content");
        String source = schemaVersion >= 3
            ? ArchiveCompat.normalizeSource(item.optString("source", AgentStore.MEMORY_SOURCE_USER))
            : AgentStore.MEMORY_SOURCE_USER;
        String sourceReference = schemaVersion >= 3 ? item.optString("sourceReference", "") : "";
        long createdAt = nonNegative(item.getLong("createdAt"), "memory.createdAt");
        long updatedAt = nonNegative(item.getLong("updatedAt"), "memory.updatedAt");
        Object rawExpiry = schemaVersion >= 6 ? item.get("expiresAt") : 0;
        if (!(rawExpiry instanceof Integer) && !(rawExpiry instanceof Long)) throw new IOException("Invalid memory expiration");
        long expiresAt = nonNegative(((Number) rawExpiry).longValue(), "memory.expiresAt");
        Object rawEdited = schemaVersion >= 6 && item.has("userEdited") ? item.get("userEdited") : false;
        if (!(rawEdited instanceof Boolean)) throw new IOException("Invalid memory edit marker");
        if (!validMemory(id, kind, content, source, sourceReference, expiresAt) || updatedAt < createdAt)
            throw new IOException("The archive contains an invalid memory record");
        return new AgentStore.Memory(id, kind, content, source, sourceReference, createdAt, updatedAt, expiresAt, (Boolean) rawEdited);
    }

    private static String decodeUtf8(byte[] bytes) throws CharacterCodingException {
        return StandardCharsets.UTF_8.newDecoder()
            .onMalformedInput(CodingErrorAction.REPORT)
            .onUnmappableCharacter(CodingErrorAction.REPORT)
            .decode(ByteBuffer.wrap(bytes)).toString();
    }

    private static long nonNegative(long value, String field) throws IOException {
        if (value < 0) throw new IOException("The archive contains an invalid " + field);
        return value;
    }

    private static String validId(String value) throws IOException {
        if (!isRecordId(value)) throw new IOException("The archive contains an invalid ID");
        return value;
    }

    static boolean isRecordId(String value) {
        try {
            return value != null && UUID.fromString(value).toString().equals(value);
        } catch (IllegalArgumentException error) {
            return false;
        }
    }

    /** What an archive can hold. Records of other devices follow the same rules before they are stored. */
    static boolean validMemory(String id, String kind, String content, String source, String sourceReference,
                               long expiresAt) {
        return isRecordId(id) && validMemoryKind(kind)
            && content != null && !content.trim().isEmpty() && content.length() <= 10000
            && (AgentStore.MEMORY_SOURCE_USER.equals(source) || AgentStore.MEMORY_SOURCE_TRACEWEAVE.equals(source)
                || AgentStore.MEMORY_SOURCE_CONSOLIDATION.equals(source))
            && sourceReference != null && sourceReference.length() <= 512 && expiresAt >= 0;
    }

    /**
     * Audit rows can point at synthetic subjects such as {@code system}; they are not UUIDs,
     * so they get a safe-character check instead of the UUID shape check.
     */
    private static boolean validAuditSubject(String value) {
        if (value == null || value.isEmpty() || value.length() > 64) return false;
        for (int index = 0; index < value.length(); index++) {
            char ch = value.charAt(index);
            boolean safe = (ch >= 'a' && ch <= 'z') || (ch >= 'A' && ch <= 'Z')
                || (ch >= '0' && ch <= '9') || ch == '-' || ch == '_' || ch == '.' || ch == ':';
            if (!safe) return false;
        }
        return true;
    }

    private static boolean validMemoryKind(String kind) {
        return AgentStore.MEMORY_PREFERENCE.equals(kind) || AgentStore.MEMORY_FACT.equals(kind)
            || AgentStore.MEMORY_WORKFLOW.equals(kind);
    }
}
