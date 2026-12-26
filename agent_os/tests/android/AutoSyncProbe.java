// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import android.app.Activity;
import android.os.Bundle;
import android.util.Log;

/**
 * Test-only probe: a second device in this process is paired with the app, then the real
 * AutoSync path runs, so that session, merge, cursor and audit can be checked with one device.
 */
public final class AutoSyncProbe extends Activity {
    private static final String TAG = "AgentOsAutoSyncProbe";

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        new Thread(() -> {
            String result;
            try {
                result = run();
            } catch (Exception error) {
                result = "error: " + error;
            }
            Log.i(TAG, "AUTO_SYNC_PROBE " + result);
        }, "auto-sync-probe").start();
    }

    private String run() throws Exception {
        try (AgentStore store = new AgentStore(this)) {
            if (!SyncTransport.available()) return "sync runtime unavailable";
            for (AgentStore.Pairing existing : store.listPairings()) SyncPairing.revoke(store, existing.deviceId);
            byte[] appKey = DeviceIdentity.openOrCreate(this, 0).publicKey();
            SyncProbe.SoftwareKey other = new SyncProbe.SoftwareKey();
            AgentStore.Pairing peer = store.savePairing(other.publicKey(), "sync_session_accepted:test");
            store.recordSyncCursor(peer.deviceId, 0L, "127.0.0.1", SyncTransport.SYNC_PORT, "seeded");

            Thread server = new Thread(() -> {
                try {
                    SyncTransport.serve(other, SyncTransport.SYNC_PORT, appKey,
                        request -> SyncRecords.handle(store, peer, request), 20_000);
                } catch (Exception ignored) {
                    // The outcome of the dialling side is what counts.
                }
            }, "auto-sync-probe-server");
            server.start();
            Thread.sleep(1500);

            String outcome = AutoSync.runOnce(this);
            server.join(25_000);
            String cursor = "none";
            AgentStore.SyncCursor row = store.syncCursor(peer.deviceId);
            if (row != null) cursor = row.lastResult;
            SyncPairing.revoke(store, peer.deviceId);
            return "outcome=" + outcome + " cursor=" + cursor;
        }
    }
}
