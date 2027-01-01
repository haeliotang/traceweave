// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

/** What a user sees when an operation failed. */
final class ErrorText {
    private ErrorText() {}

    static String describe(Throwable error, boolean en) {
        if (error instanceof AuditAnchorSession.BrokenException)
            return T.format("audit.blocked", en, ((AuditAnchorSession.BrokenException) error).reason);
        if (error instanceof DeviceIdentity.DamagedException || error instanceof DeviceIdentity.MissingException)
            return session(error, en);
        String message = error == null ? null : error.getMessage();
        return message == null || message.isEmpty() ? T.s("common.operation_failed", en) : message;
    }

    /** A failed pairing or sync session. */
    static String session(Throwable error, boolean en) {
        return reason(SyncFailure.reason(error), en);
    }

    static String reason(String reason, boolean en) {
        String key = "sync.reason." + reason;
        return T.has(key) ? T.s(key, en) : T.s("sync.reason.internal", en);
    }
}
