// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

/**
 * Pairing: each device shows six digits and asks for the other six. The native side derives both
 * halves from the whole session and compares the typed half, so this code sees only the result.
 * Nothing about a peer is stored before that.
 */
final class SyncPairing {
    private SyncPairing() {}

    /** Waits for one device to pair. Blocks; not for the UI thread. */
    static AgentStore.Pairing serve(AgentStore store, SyncTransport.DeviceKey key, int port,
                                    SyncTransport.PairPrompt prompt, long timeoutMs) throws Exception {
        store.requireAuditTrail();
        try {
            return trust(store, "pair_serve", SyncTransport.pairServe(key, port, prompt, timeoutMs));
        } catch (Exception error) {
            throw failed(store, "pair_serve", error);
        } finally {
            SyncRunner.auditRefusals(store, "pair_serve");
        }
    }

    static AgentStore.Pairing dial(AgentStore store, SyncTransport.DeviceKey key, AddressParser.Address address,
                                   SyncTransport.PairPrompt prompt, long timeoutMs) throws Exception {
        store.requireAuditTrail();
        try {
            AgentStore.Pairing pairing = trust(store, "pair_dial",
                SyncTransport.pairDial(key, address.host, address.port, prompt, timeoutMs));
            // The other device listens for sync on its fixed port, not on the pairing port.
            store.rememberSyncAddress(pairing.deviceId, address.host, SyncTransport.SYNC_PORT);
            return pairing;
        } catch (Exception error) {
            throw failed(store, "pair_dial", error);
        }
    }

    private static AgentStore.Pairing trust(AgentStore store, String role, byte[] publicKey) throws Exception {
        return store.savePairing(publicKey, "sync_session_accepted:" + role);
    }

    private static Exception failed(AgentStore store, String role, Exception error) {
        store.appendSystemAudit(SyncFailure.event(role, error));
        return error;
    }

    static void revoke(AgentStore store, String deviceId) {
        store.deletePairing(deviceId);
    }

    /** Six ASCII digits, the only shape a typed code can have. */
    static boolean validCode(String typed) {
        return typed != null && typed.matches("[0-9]{6}");
    }
}
