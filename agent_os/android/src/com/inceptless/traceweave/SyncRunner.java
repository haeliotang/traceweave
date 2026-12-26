// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

/** One sync session with a paired device, recorded in the audit trail whatever the result is. */
final class SyncRunner {
    private SyncRunner() {}

    /** Sends the local changes to the peer and merges its answer. Returns the applied changes. */
    static int dial(AgentStore store, SyncTransport.DeviceKey key, AgentStore.Pairing peer, String host, int port,
                    long timeoutMs) throws Exception {
        store.requireAuditTrail();
        try {
            byte[] request = SyncRecords.encode(store.exportSyncRecords());
            byte[] response = SyncTransport.dial(key, host, port, peer.publicKey(), request, timeoutMs);
            int applied = SyncRecords.merge(store, response);
            store.appendSystemAudit("sync_session_accepted:dial:" + peer.shortId() + ":applied=" + applied);
            store.recordSyncCursor(peer.deviceId, System.currentTimeMillis(), host, port, "ok:" + applied);
            return applied;
        } catch (Exception error) {
            store.appendSystemAudit(SyncFailure.event("dial", error));
            // The list of paired devices shows the failed attempt.
            store.recordSyncCursor(peer.deviceId, System.currentTimeMillis(), host, port,
                "failed:" + SyncFailure.reason(error));
            throw error;
        }
    }

    /** Waits for one session of the peer and answers it. Returns the number of answered requests. */
    static int serve(AgentStore store, SyncTransport.DeviceKey key, AgentStore.Pairing peer, int port, long timeoutMs)
            throws Exception {
        store.requireAuditTrail();
        try {
            int answered = SyncTransport.serve(key, port, peer.publicKey(),
                request -> SyncRecords.handle(store, request), timeoutMs);
            store.appendSystemAudit("sync_session_accepted:serve:" + peer.shortId() + ":requests=" + answered);
            store.recordSyncServed(peer.deviceId, System.currentTimeMillis());
            return answered;
        } catch (Exception error) {
            store.appendSystemAudit(SyncFailure.event("serve", error));
            throw error;
        } finally {
            auditRefusals(store, "serve");
        }
    }

    /** Must run on the thread that listened. */
    static void auditRefusals(AgentStore store, String role) {
        if (!SyncTransport.available()) return;
        String event = SyncFailure.refusedEvent(role, SyncTransport.refusals());
        if (event != null) store.appendSystemAudit(event);
    }
}
