// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import android.content.Context;

/** Headless sync attempt used by the background job. Writes an audit event and a log line either way. */
final class AutoSync {
    private static final long TIMEOUT_MS = 60_000L;

    private AutoSync() {}

    /** The next device to sync with: it has a usable key and a known address. Null if there is none. */
    static AgentStore.Pairing pick(AgentStore store) {
        java.util.List<AgentStore.Pairing> usable = new java.util.ArrayList<>();
        java.util.List<Long> lastSeen = new java.util.ArrayList<>();
        for (AgentStore.Pairing pairing : store.listPairings()) {
            AgentStore.SyncCursor known = store.syncCursor(pairing.deviceId);
            if (!pairing.usable() || known == null || known.host.isEmpty()) continue;
            usable.add(pairing);
            lastSeen.add(known.lastSyncedAt);
        }
        if (usable.isEmpty()) return null;
        long[] stamps = new long[lastSeen.size()];
        for (int index = 0; index < stamps.length; index++) stamps[index] = lastSeen.get(index);
        return usable.get(AutoSyncPolicy.pickTarget(usable.size(), stamps));
    }

    /**
     * The result is one of a few fixed texts and is safe for the system log, which other tools can
     * read. The device and the number of changes are in the audit trail only.
     */
    static String runOnce(Context context) {
        String result = attempt(context);
        android.util.Log.i("AgentOsAutoSync", "auto_sync " + result);
        return result;
    }

    private static String attempt(Context context) {
        try {
            StoreGate.prepare(context);
        } catch (RuntimeException error) {
            // The screen shows why; nothing can be recorded before the database is open.
            return "failed: storage";
        }
        AgentStore store = new AgentStore(context);
        try {
            if (!SyncTransport.available()) return record(store, "skipped: runtime unavailable");
            int pairings = store.pairingCount();
            if (pairings == 0) return record(store, "skipped: no paired device");
            AgentStore.Pairing target = pick(store);
            if (target == null) return record(store, "skipped: no known address");
            AgentStore.SyncCursor cursor = store.syncCursor(target.deviceId);
            // Opens the identity, never makes one: only pairing does that.
            int applied = SyncRunner.dial(store, DeviceIdentity.open(context, pairings), target, cursor.host,
                cursor.port, TIMEOUT_MS);
            return record(store, "completed", ": " + target.shortId() + " applied=" + applied);
        } catch (Exception error) {
            return record(store, "failed: " + SyncFailure.reason(error));
        } finally {
            store.close();
        }
    }

    private static String record(AgentStore store, String result) {
        return record(store, result, "");
    }

    private static String record(AgentStore store, String result, String details) {
        try {
            store.appendSystemAudit("sync_auto_" + result + details);
            return result;
        } catch (RuntimeException error) {
            return "failed: " + SyncFailure.reason(error);
        }
    }
}
