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
        RuntimeException[] refusal = new RuntimeException[1];
        try {
            byte[] request = store.syncRequest(peer);
            CheckedKey checked = new CheckedKey(store, peer, key, refusal);
            byte[] response;
            try {
                response = SyncTransport.dial(checked, host, port, peer.publicKey(), request, timeoutMs);
            } catch (Exception error) {
                if (refusal[0] != null) throw refusal[0];
                if (checked.proven() && "closed".equals(SyncFailure.reason(error)))
                    throw new java.io.IOException(SyncFailure.CLOSED_LATE);
                throw error;
            }
            int applied = SyncRecords.merge(store, peer, response);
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
        // The native side reports any refusal of the handler as "handler"; the audit trail needs the reason.
        RuntimeException[] refusal = new RuntimeException[1];
        try {
            store.syncRequest(peer);
            int answered;
            try {
                answered = SyncTransport.serve(key, port, peer.publicKey(), request -> {
                    try {
                        return SyncRecords.handle(store, peer, request);
                    } catch (SyncRefused | AuditAnchorSession.BrokenException error) {
                        refusal[0] = error;
                        throw error;
                    }
                }, timeoutMs);
            } catch (Exception error) {
                throw refusal[0] == null ? error : refusal[0];
            }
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

    /**
     * The device key for one session. It signs twice: the certificate before the connection is made,
     * and the proof after that and before anything is sent. Each time the pairing is checked, so a
     * device that was removed meanwhile gets no records.
     */
    private static final class CheckedKey implements SyncTransport.DeviceKey {
        private final AgentStore store;
        private final AgentStore.Pairing peer;
        private final SyncTransport.DeviceKey key;
        private final RuntimeException[] refusal;
        private int signatures;

        CheckedKey(AgentStore store, AgentStore.Pairing peer, SyncTransport.DeviceKey key, RuntimeException[] refusal) {
            this.store = store;
            this.peer = peer;
            this.key = key;
            this.refusal = refusal;
        }

        @Override public byte[] p256() {
            return key.p256();
        }

        @Override public byte[] seed() throws Exception {
            return key.seed();
        }

        @Override public byte[] sign(byte[] message) throws Exception {
            try {
                store.requirePaired(peer);
            } catch (RuntimeException error) {
                refusal[0] = error;
                throw error;
            }
            byte[] signature = key.sign(message);
            signatures++;
            return signature;
        }

        /** True once the proof was signed, so the other side was reached. */
        boolean proven() {
            return signatures > 1;
        }
    }

    /** Must run on the thread that listened. */
    static void auditRefusals(AgentStore store, String role) {
        if (!SyncTransport.available()) return;
        String event = SyncFailure.refusedEvent(role, SyncTransport.refusals());
        if (event != null) store.appendSystemAudit(event);
    }
}
