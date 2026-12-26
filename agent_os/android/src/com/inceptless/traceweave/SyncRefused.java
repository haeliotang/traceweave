// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

/** This device ended a sync session by its own rules. The message is one fixed word. */
final class SyncRefused extends SecurityException {
    /** The user removed the other device, maybe while the session was waiting for it. */
    static final String REVOKED = "revoked";
    /** The records do not fit into one exchange. */
    static final String TOO_LARGE = "too_large";
    /** The other device sent something that an archive could not hold either. */
    static final String INVALID = "invalid_records";

    SyncRefused(String reason) {
        super(reason);
    }
}
