// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package org.json;

import java.util.Iterator;
import java.util.LinkedHashMap;

/** Host stand-in for the part of org.json that the app uses. */
public class JSONObject {
    public static final Object NULL = new Object() {
        @Override public boolean equals(Object other) { return other == this || other == null; }
        @Override public int hashCode() { return 0; }
        @Override public String toString() { return "null"; }
    };

    final LinkedHashMap<String, Object> values = new LinkedHashMap<>();

    public JSONObject() {}

    public JSONObject(String text) throws JSONException {
        Object value = new JsonReader(text).read();
        if (!(value instanceof JSONObject)) throw new JSONException("not an object");
        values.putAll(((JSONObject) value).values);
    }

    public JSONObject put(String key, Object value) throws JSONException {
        if (key == null) throw new JSONException("no name");
        if (value == null) values.remove(key);
        else values.put(key, value);
        return this;
    }

    public JSONObject put(String key, int value) throws JSONException { return put(key, (Object) value); }
    public JSONObject put(String key, long value) throws JSONException { return put(key, (Object) value); }
    public JSONObject put(String key, double value) throws JSONException { return put(key, (Object) value); }
    public JSONObject put(String key, boolean value) throws JSONException { return put(key, (Object) value); }

    public int length() { return values.size(); }
    public boolean has(String key) { return values.containsKey(key); }
    public boolean isNull(String key) { return values.get(key) == null || values.get(key) == NULL; }
    public Object remove(String key) { return values.remove(key); }
    public Iterator<String> keys() { return values.keySet().iterator(); }
    public Object opt(String key) { return values.get(key); }

    public Object get(String key) throws JSONException {
        Object value = values.get(key);
        if (value == null) throw new JSONException("No value for " + key);
        return value;
    }

    public String getString(String key) throws JSONException { return get(key).toString(); }
    public String optString(String key) { return optString(key, ""); }
    public String optString(String key, String fallback) { return has(key) ? values.get(key).toString() : fallback; }

    private static Number number(Object value) {
        if (value instanceof Number) return (Number) value;
        if (value instanceof String) {
            try { return Double.valueOf((String) value); } catch (NumberFormatException error) { return null; }
        }
        return null;
    }

    private Number required(String key) throws JSONException {
        Number value = number(get(key));
        if (value == null) throw new JSONException("not a number: " + key);
        return value;
    }

    public int getInt(String key) throws JSONException { return required(key).intValue(); }
    public long getLong(String key) throws JSONException { return required(key).longValue(); }
    public double getDouble(String key) throws JSONException { return required(key).doubleValue(); }
    public int optInt(String key) { return optInt(key, 0); }
    public int optInt(String key, int fallback) { return number(opt(key)) == null ? fallback : number(opt(key)).intValue(); }
    public long optLong(String key) { return optLong(key, 0); }
    public long optLong(String key, long fallback) { return number(opt(key)) == null ? fallback : number(opt(key)).longValue(); }
    public double optDouble(String key, double fallback) { return number(opt(key)) == null ? fallback : number(opt(key)).doubleValue(); }

    public boolean getBoolean(String key) throws JSONException {
        if (get(key) instanceof Boolean) return (Boolean) get(key);
        throw new JSONException("not a boolean: " + key);
    }

    public boolean optBoolean(String key) { return optBoolean(key, false); }
    public boolean optBoolean(String key, boolean fallback) { return opt(key) instanceof Boolean ? (Boolean) opt(key) : fallback; }

    public JSONObject getJSONObject(String key) throws JSONException {
        if (get(key) instanceof JSONObject) return (JSONObject) get(key);
        throw new JSONException("not an object: " + key);
    }

    public JSONObject optJSONObject(String key) { return opt(key) instanceof JSONObject ? (JSONObject) opt(key) : null; }

    public JSONArray getJSONArray(String key) throws JSONException {
        if (get(key) instanceof JSONArray) return (JSONArray) get(key);
        throw new JSONException("not an array: " + key);
    }

    public JSONArray optJSONArray(String key) { return opt(key) instanceof JSONArray ? (JSONArray) opt(key) : null; }

    @Override public String toString() { return JsonReader.write(this); }
}
