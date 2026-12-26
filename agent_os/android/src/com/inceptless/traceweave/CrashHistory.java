// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import java.util.ArrayList;
import java.util.List;

/**
 * Crash history lines are one per crash: timestamp and type, tab separated. A third column with
 * the message, as older versions wrote it, is dropped.
 * Parsing lives here so the format can be tested without an Android context.
 */
public final class CrashHistory {
    private CrashHistory() {}

    public static String format(List<Entry> entries) {
        StringBuilder out = new StringBuilder();
        for (Entry entry : entries) {
            out.append(entry.occurredAt).append('\t')
                .append(entry.type.replace('\t', ' ').replace('\n', ' ')).append('\n');
        }
        return out.toString();
    }

    public static ArrayList<Entry> parse(String text) {
        ArrayList<Entry> entries = new ArrayList<>();
        if (text == null || text.isEmpty()) return entries;
        for (String line : text.split("\n")) {
            if (line.isEmpty()) continue;
            String[] parts = line.split("\t", 3);
            if (parts.length < 2) continue;
            try {
                entries.add(new Entry(Long.parseLong(parts[0]), parts[1].trim()));
            } catch (NumberFormatException ignored) {
                // A damaged line is skipped instead of hiding the rest of the history.
            }
        }
        return entries;
    }

    /** Newest first, capped so the file stays small on disk. */
    public static ArrayList<Entry> prepend(List<Entry> existing, Entry entry, int limit) {
        ArrayList<Entry> entries = new ArrayList<>();
        entries.add(entry);
        for (Entry each : existing) {
            if (entries.size() >= limit) break;
            entries.add(each);
        }
        return entries;
    }

    public static final class Entry {
        public final long occurredAt;
        public final String type;

        public Entry(long occurredAt, String type) {
            this.occurredAt = occurredAt;
            this.type = type == null ? "" : type;
        }

        /** The type without its package. */
        public String label() {
            return type.substring(type.lastIndexOf('.') + 1);
        }
    }
}
