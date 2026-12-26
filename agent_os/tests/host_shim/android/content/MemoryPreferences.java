// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package android.content;

import java.util.HashMap;
import java.util.Map;
import java.util.Set;

public final class MemoryPreferences implements SharedPreferences {
    private final Map<String, Object> values = new HashMap<>();

    @SuppressWarnings("unchecked")
    private <T> T value(String key, T fallback) {
        synchronized (values) { return values.containsKey(key) ? (T) values.get(key) : fallback; }
    }

    @Override public Map<String, ?> getAll() { return new HashMap<>(values); }
    @Override public String getString(String key, String fallback) { return value(key, fallback); }
    @Override public Set<String> getStringSet(String key, Set<String> fallback) { return value(key, fallback); }
    @Override public int getInt(String key, int fallback) { return value(key, fallback); }
    @Override public long getLong(String key, long fallback) { return value(key, fallback); }
    @Override public float getFloat(String key, float fallback) { return value(key, fallback); }
    @Override public boolean getBoolean(String key, boolean fallback) { return value(key, fallback); }
    @Override public boolean contains(String key) { return values.containsKey(key); }
    @Override public void registerOnSharedPreferenceChangeListener(OnSharedPreferenceChangeListener listener) {}
    @Override public void unregisterOnSharedPreferenceChangeListener(OnSharedPreferenceChangeListener listener) {}

    @Override public Editor edit() {
        return new Editor() {
            private final Map<String, Object> changes = new HashMap<>();
            private boolean clear;

            private Editor set(String key, Object value) { changes.put(key, value); return this; }
            @Override public Editor putString(String key, String value) { return set(key, value); }
            @Override public Editor putStringSet(String key, Set<String> value) { return set(key, value); }
            @Override public Editor putInt(String key, int value) { return set(key, value); }
            @Override public Editor putLong(String key, long value) { return set(key, value); }
            @Override public Editor putFloat(String key, float value) { return set(key, value); }
            @Override public Editor putBoolean(String key, boolean value) { return set(key, value); }
            @Override public Editor remove(String key) { return set(key, this); }
            @Override public Editor clear() { clear = true; return this; }
            @Override public void apply() { commit(); }

            @Override public boolean commit() {
                synchronized (values) {
                    if (clear) values.clear();
                    for (Map.Entry<String, Object> change : changes.entrySet()) {
                        if (change.getValue() == this || change.getValue() == null) values.remove(change.getKey());
                        else values.put(change.getKey(), change.getValue());
                    }
                }
                return true;
            }
        };
    }
}
