// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import org.json.JSONArray;
import org.json.JSONObject;

import java.util.ArrayList;
import java.util.List;

/** Reads the answer of the network search. The names and addresses in it are only hints. */
final class SyncActions {
    static final class Found {
        final String name;
        final AddressParser.Address address;

        Found(String name, AddressParser.Address address) {
            this.name = name;
            this.address = address;
        }

        String label() {
            return name + " · " + address.host + ":" + address.port;
        }
    }

    private SyncActions() {}

    /** Entries that cannot be used are left out. */
    static List<Found> found(String json) {
        List<Found> result = new ArrayList<>();
        try {
            JSONArray array = new JSONArray(json == null || json.isEmpty() ? "[]" : json);
            for (int index = 0; index < array.length(); index++) {
                JSONObject item = array.getJSONObject(index);
                String name = item.optString("name", "");
                AddressParser.Address address = AddressParser.of(item.optString("host", ""), item.optInt("port", 0));
                if (address != null && name.matches("[A-Za-z0-9-]{1,63}")) result.add(new Found(name, address));
            }
        } catch (org.json.JSONException damaged) {
            result.clear();
        }
        return result;
    }
}
