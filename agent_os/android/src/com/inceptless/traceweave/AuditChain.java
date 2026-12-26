// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.util.List;

/**
 * Hash chain over the audit rows. Every row commits to the previous row's hash, so
 * editing, deleting or reordering a historical event breaks the chain at that point.
 * This is tamper-evident, not tamper-proof: whoever owns the file can still rewrite
 * the whole chain.
 *
 * <p>Version 1 concatenated fields with {@code |}, so field boundaries were ambiguous:
 * {@code taskId="x|1000", occurredAt=2000} and {@code taskId="x", occurredAt=1000} hash
 * the same string when the event starts with {@code 2000|}. Version 2 length-prefixes every
 * field. Version 3 also covers the origin, so that an event of this device cannot be relabelled
 * as imported history. Old rows keep their version, so existing chains (and the anchors over
 * them) stay valid; the origin of those rows proves nothing.
 */
public final class AuditChain {
    public static final String GENESIS = "";
    public static final int DIGEST_VERSION_LEGACY = 1;
    public static final int DIGEST_VERSION_LENGTH_PREFIXED = 2;
    public static final int DIGEST_VERSION_ORIGIN = 3;
    public static final int CURRENT_DIGEST_VERSION = DIGEST_VERSION_ORIGIN;

    private AuditChain() {}

    /** Legacy digest: fields joined by '|'. Kept to verify rows written before schema 14. */
    public static String digestV1(String previousHash, String id, String taskId, long occurredAt, String event) {
        String payload = (previousHash == null ? "" : previousHash) + "|" + id + "|" + taskId
            + "|" + occurredAt + "|" + event;
        return sha256Hex(payload);
    }

    /** Length-prefixed digest: no field can impersonate another field's content. */
    public static String digestV2(String previousHash, String id, String taskId, long occurredAt, String event) {
        return sha256Hex(fields(previousHash, id, taskId, occurredAt, event).toString());
    }

    /** Six fields where version 2 has five, so no row has a valid digest of both versions. */
    public static String digestV3(String previousHash, String id, String taskId, long occurredAt, String event,
                                  String origin) {
        StringBuilder payload = fields(previousHash, id, taskId, occurredAt, event);
        appendField(payload, origin);
        return sha256Hex(payload.toString());
    }

    /** Current write path. */
    public static String digest(String previousHash, String id, String taskId, long occurredAt, String event,
                                String origin) {
        return digestV3(previousHash, id, taskId, occurredAt, event, origin);
    }

    /** The digest that a stored row must have, or null for a version this app does not know. */
    public static String expected(int digestVersion, String previousHash, String id, String taskId, long occurredAt,
                                  String event, String origin) {
        switch (digestVersion) {
            case DIGEST_VERSION_LEGACY: return digestV1(previousHash, id, taskId, occurredAt, event);
            case DIGEST_VERSION_LENGTH_PREFIXED: return digestV2(previousHash, id, taskId, occurredAt, event);
            case DIGEST_VERSION_ORIGIN: return digestV3(previousHash, id, taskId, occurredAt, event, origin);
            default: return null;
        }
    }

    private static StringBuilder fields(String previousHash, String id, String taskId, long occurredAt, String event) {
        StringBuilder payload = new StringBuilder();
        appendField(payload, previousHash);
        appendField(payload, id);
        appendField(payload, taskId);
        appendField(payload, Long.toString(occurredAt));
        appendField(payload, event);
        return payload;
    }

    private static void appendField(StringBuilder payload, String value) {
        String text = value == null ? "" : value;
        payload.append(text.length()).append(':').append(text);
    }

    private static String sha256Hex(String payload) {
        try {
            MessageDigest sha = MessageDigest.getInstance("SHA-256");
            byte[] hashed = sha.digest(payload.getBytes(StandardCharsets.UTF_8));
            StringBuilder hex = new StringBuilder(hashed.length * 2);
            for (byte value : hashed) hex.append(String.format(java.util.Locale.ROOT, "%02x", value));
            return hex.toString();
        } catch (Exception error) {
            throw new IllegalStateException("SHA-256 unavailable", error);
        }
    }

    /** Rows arrive in insertion order; returns the first index that does not verify, or -1. */
    public static int firstBrokenIndex(List<Row> rows) {
        String previous = GENESIS;
        for (int index = 0; index < rows.size(); index++) {
            Row row = rows.get(index);
            if (!previous.equals(row.prevHash)) return index;
            // Null, and so not equal, for an unknown version.
            if (!row.hash.equals(expected(row.digestVersion, previous, row.id, row.taskId, row.occurredAt, row.event,
                    row.origin))) return index;
            previous = row.hash;
        }
        return -1;
    }

    public static final class Row {
        public final String id;
        public final String taskId;
        public final long occurredAt;
        public final String event;
        public final String prevHash;
        public final String hash;
        public final int digestVersion;
        public final String origin;

        public Row(String id, String taskId, long occurredAt, String event, String prevHash, String hash) {
            this(id, taskId, occurredAt, event, prevHash, hash, DIGEST_VERSION_LEGACY);
        }

        public Row(String id, String taskId, long occurredAt, String event, String prevHash, String hash,
                   int digestVersion) {
            this(id, taskId, occurredAt, event, prevHash, hash, digestVersion, "");
        }

        public Row(String id, String taskId, long occurredAt, String event, String prevHash, String hash,
                   int digestVersion, String origin) {
            this.id = id;
            this.taskId = taskId;
            this.occurredAt = occurredAt;
            this.event = event;
            this.prevHash = prevHash == null ? "" : prevHash;
            this.hash = hash == null ? "" : hash;
            this.digestVersion = digestVersion;
            this.origin = origin == null ? "" : origin;
        }
    }
}
