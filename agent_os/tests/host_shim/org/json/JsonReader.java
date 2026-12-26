// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package org.json;

import java.util.Map;

final class JsonReader {
    private final String text;
    private int at;

    JsonReader(String text) { this.text = text; }

    Object read() throws JSONException {
        Object value = value();
        return value;
    }

    private char next() throws JSONException {
        while (at < text.length() && Character.isWhitespace(text.charAt(at))) at++;
        if (at >= text.length()) throw new JSONException("End of input");
        return text.charAt(at);
    }

    private void expect(char wanted) throws JSONException {
        if (next() != wanted) throw new JSONException("Expected " + wanted + " at " + at);
        at++;
    }

    private Object value() throws JSONException {
        char start = next();
        if (start == '{') {
            JSONObject object = new JSONObject();
            at++;
            if (next() == '}') { at++; return object; }
            while (true) {
                next();
                String key = string();
                expect(':');
                object.values.put(key, value());
                if (next() == '}') { at++; return object; }
                expect(',');
            }
        }
        if (start == '[') {
            JSONArray array = new JSONArray();
            at++;
            if (next() == ']') { at++; return array; }
            while (true) {
                array.values.add(value());
                if (next() == ']') { at++; return array; }
                expect(',');
            }
        }
        if (start == '"') return string();
        int from = at;
        while (at < text.length() && ",]}: \n\t\r".indexOf(text.charAt(at)) < 0) at++;
        String word = text.substring(from, at);
        if ("true".equals(word)) return true;
        if ("false".equals(word)) return false;
        if ("null".equals(word)) return JSONObject.NULL;
        try {
            if (word.indexOf('.') < 0 && word.indexOf('e') < 0 && word.indexOf('E') < 0) {
                long number = Long.parseLong(word);
                if (number == (int) number) return (int) number;
                return number;
            }
            return Double.valueOf(word);
        } catch (NumberFormatException error) {
            throw new JSONException("Unexpected text at " + from);
        }
    }

    private String string() throws JSONException {
        expect('"');
        StringBuilder result = new StringBuilder();
        while (at < text.length()) {
            char item = text.charAt(at++);
            if (item == '"') return result.toString();
            if (item != '\\') { result.append(item); continue; }
            char escape = text.charAt(at++);
            switch (escape) {
                case 'n': result.append('\n'); break;
                case 't': result.append('\t'); break;
                case 'r': result.append('\r'); break;
                case 'b': result.append('\b'); break;
                case 'f': result.append('\f'); break;
                case 'u': result.append((char) Integer.parseInt(text.substring(at, at + 4), 16)); at += 4; break;
                default: result.append(escape);
            }
        }
        throw new JSONException("Unterminated string");
    }

    static String write(Object value) {
        StringBuilder out = new StringBuilder();
        write(value, out);
        return out.toString();
    }

    private static void write(Object value, StringBuilder out) {
        if (value instanceof JSONObject) {
            out.append('{');
            boolean first = true;
            for (Map.Entry<String, Object> entry : ((JSONObject) value).values.entrySet()) {
                if (!first) out.append(',');
                first = false;
                quote(entry.getKey(), out);
                out.append(':');
                write(entry.getValue(), out);
            }
            out.append('}');
        } else if (value instanceof JSONArray) {
            out.append('[');
            for (int index = 0; index < ((JSONArray) value).values.size(); index++) {
                if (index > 0) out.append(',');
                write(((JSONArray) value).values.get(index), out);
            }
            out.append(']');
        } else if (value instanceof Number || value instanceof Boolean || value == JSONObject.NULL || value == null) {
            out.append(value);
        } else {
            quote(value.toString(), out);
        }
    }

    private static void quote(String value, StringBuilder out) {
        out.append('"');
        for (char item : value.toCharArray()) {
            if (item == '"' || item == '\\') out.append('\\').append(item);
            else if (item < 0x20) out.append(String.format("\\u%04x", (int) item));
            else out.append(item);
        }
        out.append('"');
    }
}
