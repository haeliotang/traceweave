// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import java.io.IOException;
import java.util.Arrays;
import java.util.HashSet;
import java.util.Map;
import java.util.Set;

/**
 * Turns the result of a session into the one word that may be stored or shown. Free text of an
 * error never gets into the audit trail.
 */
final class SyncFailure {
    /**
     * The other side ended the session after this device had proven itself. The protocol carries no
     * reason; maybe the records of both devices together do not fit.
     */
    static final String CLOSED_LATE = "closed_late";
    /** The other side was refused, or refused us. */
    private static final Set<String> REJECTED = new HashSet<>(Arrays.asList(
        "untrusted", "handshake", "proof", "protocol", "limit", "code", SyncRefused.REVOKED, SyncRefused.INVALID));
    /** The session did not get to a decision. */
    private static final Set<String> FAILED = new HashSet<>(Arrays.asList(
        "timeout", "network", "closed", "cancelled", "handler", "argument", "key", SyncRefused.TOO_LARGE,
        SyncFailure.CLOSED_LATE));

    private SyncFailure() {}

    static String reason(Throwable error) {
        if (error instanceof DeviceIdentity.DamagedException) return "identity_damaged";
        if (error instanceof DeviceIdentity.MissingException) return "identity_missing";
        if (error instanceof AuditAnchorSession.BrokenException) return "audit";
        if (error instanceof SecurityException || error instanceof IOException) {
            String message = error.getMessage() == null ? "" : error.getMessage();
            int colon = message.indexOf(':');
            String word = colon < 0 ? message : message.substring(0, colon);
            if (REJECTED.contains(word) || FAILED.contains(word)) return word;
        }
        return "internal";
    }

    static boolean rejected(String reason) {
        return REJECTED.contains(reason);
    }

    /** The audit event of a session that did not succeed; {@code role} is a fixed word. */
    static String event(String role, Throwable error) {
        String reason = reason(error);
        return "sync_session_" + (rejected(reason) ? "rejected" : "failed") + ":" + role + ":" + reason;
    }

    /** The audit event for connections that a listener turned away, or null if there were none. */
    static String refusedEvent(String role, Map<String, Integer> refusals) {
        StringBuilder text = new StringBuilder();
        for (Map.Entry<String, Integer> entry : refusals.entrySet()) {
            // Not a refused peer: the announcement on the network did not start.
            if ("announce".equals(entry.getKey())) continue;
            text.append(text.length() == 0 ? "" : ",").append(entry.getKey()).append('=').append(entry.getValue());
        }
        return text.length() == 0 ? null : "sync_session_refused:" + role + ":" + text;
    }
}
