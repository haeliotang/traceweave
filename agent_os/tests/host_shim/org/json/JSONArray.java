// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package org.json;

import java.util.ArrayList;
import java.util.List;

public class JSONArray {
    final List<Object> values = new ArrayList<>();

    public JSONArray() {}

    public JSONArray(String text) throws JSONException {
        Object value = new JsonReader(text).read();
        if (!(value instanceof JSONArray)) throw new JSONException("not an array");
        values.addAll(((JSONArray) value).values);
    }

    public int length() { return values.size(); }
    public JSONArray put(Object value) { values.add(value); return this; }
    public JSONArray put(int value) { values.add(value); return this; }
    public JSONArray put(long value) { values.add(value); return this; }
    public JSONArray put(boolean value) { values.add(value); return this; }

    public Object get(int index) throws JSONException {
        if (index < 0 || index >= values.size() || values.get(index) == null) throw new JSONException("no value at " + index);
        return values.get(index);
    }

    public Object opt(int index) { return index < 0 || index >= values.size() ? null : values.get(index); }

    public JSONObject getJSONObject(int index) throws JSONException {
        Object value = get(index);
        if (value instanceof JSONObject) return (JSONObject) value;
        throw new JSONException("not an object at " + index);
    }

    public JSONObject optJSONObject(int index) {
        return opt(index) instanceof JSONObject ? (JSONObject) opt(index) : null;
    }

    public String getString(int index) throws JSONException { return get(index).toString(); }
    public String optString(int index) { return opt(index) == null ? "" : opt(index).toString(); }
    public int getInt(int index) throws JSONException { return ((Number) get(index)).intValue(); }

    @Override public String toString() { return JsonReader.write(this); }
}
