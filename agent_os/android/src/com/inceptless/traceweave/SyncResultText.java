// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

/** Pure mapping from a stored sync result to readable text. */
final class SyncResultText {
    private SyncResultText() {}

    /** Turns a stored sync result into a short sentence a user can read. */
    static String describe(String result, boolean en) {
        if (result == null || result.isEmpty()) return T.s("pair.never_synced", en);
        if ("ok".equals(result)) return T.s("pair.sync_served", en);
        if (result.startsWith("ok:")) {
            String applied = result.substring(3).trim();
            return T.format("pair.sync_done", en, applied.isEmpty() ? "0" : applied);
        }
        if ("failed:timeout".equals(result) || "failed:network".equals(result)) return T.s("pair.peer_offline", en);
        if ("failed:too_large".equals(result)) return T.s("pair.sync_too_large", en);
        if ("failed:closed_late".equals(result)) return T.s("pair.sync_closed_late", en);
        if (result.startsWith("failed:")) return T.s("pair.sync_error", en);
        return result;
    }
}
