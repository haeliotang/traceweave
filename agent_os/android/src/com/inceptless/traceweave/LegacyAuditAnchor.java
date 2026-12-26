// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import java.nio.charset.StandardCharsets;
import java.util.HashSet;
import java.util.List;
import java.util.Set;

import javax.crypto.Mac;
import javax.crypto.SecretKey;

/**
 * Checks the anchors of database versions 13 to 20, once, during the upgrade. Read only: nothing
 * writes this format any more. See {@link AuditAnchor}.
 */
final class LegacyAuditAnchor {
    private LegacyAuditAnchor() {}

    static final class Entry {
        final int index;
        final String hash;
        final long anchoredAt;
        final String mac;

        Entry(int index, String hash, long anchoredAt, String mac) {
            this.index = index;
            this.hash = hash;
            this.anchoredAt = anchoredAt;
            this.mac = mac == null ? "" : mac;
        }
    }

    static boolean valid(SecretKey key, Entry entry) {
        try {
            Mac mac = Mac.getInstance("HmacSHA256");
            mac.init(key);
            String payload = entry.index + "|" + entry.hash + "|" + entry.anchoredAt;
            return KeyedMac.matches(KeyedMac.hex(mac.doFinal(payload.getBytes(StandardCharsets.UTF_8))), entry.mac);
        } catch (Exception error) {
            throw new SecurityException("The device key could not compute a MAC", error);
        }
    }

    /**
     * Null if every row is anchored and the state outside the database names the newest one.
     *
     * @param state the newest anchor as stored outside the database; null if there was none
     */
    static String problem(SecretKey key, List<String> hashes, List<Entry> anchors, Entry state) {
        if (hashes.isEmpty() && anchors.isEmpty() && state == null) return null;
        if (key == null) return "anchor_key_unavailable";
        if (state == null) return "anchor_state_missing";
        if (!valid(key, state)) return "anchor_state_invalid";
        if (hashes.size() <= state.index) return "chain_truncated";
        if (hashes.size() > state.index + 1) return "chain_extended";
        if (!hashes.get(state.index).equals(state.hash)) return "head_mismatch";
        Set<Integer> anchored = new HashSet<>();
        for (Entry anchor : anchors) {
            if (anchor.index < 0 || anchor.index >= hashes.size()) return "anchor_out_of_range";
            if (!anchor.hash.equals(hashes.get(anchor.index))) return "anchor_hash_mismatch";
            if (!valid(key, anchor)) return "anchor_invalid";
            anchored.add(anchor.index);
        }
        return anchored.size() == hashes.size() ? null : "anchor_missing";
    }
}
