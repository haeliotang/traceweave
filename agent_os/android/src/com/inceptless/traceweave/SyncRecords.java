// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.TreeMap;

/** Wire format for the sync exchange; keeps memory payloads out of logs. */
final class SyncRecords {
    /** One session carries one request and one answer, so everything has to fit into one of them. */
    static final int MAX_RECORDS = 500;
    /** The frame limit of the native session. */
    static final int MAX_BYTES = 1 << 20;

    private SyncRecords() {}

    /** Refuses what the other side could not accept, so call it before connecting. */
    static byte[] encode(List<AgentStore.SyncRecord> records) throws Exception {
        if (records.size() > MAX_RECORDS) throw new SyncRefused(SyncRefused.TOO_LARGE);
        JSONArray array = new JSONArray();
        for (AgentStore.SyncRecord record : records) {
            JSONObject clock = new JSONObject();
            for (java.util.Map.Entry<String, Long> entry : record.clock.entrySet()) clock.put(entry.getKey(), entry.getValue());
            JSONObject value = new JSONObject().put("id", record.id).put("kind", record.kind)
                .put("source", record.source).put("reference", record.reference).put("expiresAt", record.expiresAt)
                .put("clock", clock).put("tombstone", record.tombstone);
            if (record.content != null) value.put("content", record.content);
            if (record.contentHash != null) value.put("hash", record.contentHash);
            array.put(value);
        }
        byte[] payload = new JSONObject().put("records", array).toString().getBytes(StandardCharsets.UTF_8);
        if (payload.length > MAX_BYTES) throw new SyncRefused(SyncRefused.TOO_LARGE);
        return payload;
    }

    static List<AgentStore.SyncRecord> decode(byte[] payload) {
        try {
            return parse(payload);
        } catch (JSONException error) {
            // The message could quote a memory.
            throw new SyncRefused(SyncRefused.INVALID);
        }
    }

    private static List<AgentStore.SyncRecord> parse(byte[] payload) throws JSONException {
        JSONObject root = new JSONObject(new String(payload, StandardCharsets.UTF_8));
        JSONArray array = root.getJSONArray("records");
        if (array.length() > MAX_RECORDS) throw new SyncRefused(SyncRefused.TOO_LARGE);
        ArrayList<AgentStore.SyncRecord> records = new ArrayList<>();
        for (int index = 0; index < array.length(); index++) {
            JSONObject value = array.getJSONObject(index);
            JSONObject clock = value.getJSONObject("clock");
            TreeMap<String, Long> parsed = new TreeMap<>();
            for (java.util.Iterator<String> keys = clock.keys(); keys.hasNext(); ) {
                String actor = keys.next();
                parsed.put(actor, clock.getLong(actor));
            }
            records.add(new AgentStore.SyncRecord(value.getString("id"),
                value.optString("kind", AgentStore.MEMORY_FACT),
                value.has("content") ? value.getString("content") : null,
                value.optString("source", AgentStore.MEMORY_SOURCE_USER), value.optString("reference", ""),
                value.optLong("expiresAt", 0), parsed,
                value.has("hash") ? value.getString("hash") : null, value.getBoolean("tombstone")));
        }
        return records;
    }

    /** Answer one exchange: merge the peer's records, then return ours. */
    static byte[] handle(AgentStore store, AgentStore.Pairing peer, byte[] request) {
        try {
            return store.answerSync(peer, decode(request));
        } catch (SyncRefused | AuditAnchorSession.BrokenException error) {
            throw error;
        } catch (Exception error) {
            // The message could quote a memory; the audit event says that the session failed.
            throw new IllegalStateException("The sync request was not answered");
        }
    }

    static int merge(AgentStore store, AgentStore.Pairing peer, byte[] response) throws Exception {
        return store.applySync(peer, decode(response));
    }
}
