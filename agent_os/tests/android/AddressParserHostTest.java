// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

public final class AddressParserHostTest {
    public static void main(String[] args) {
        check("127.0.0.1/47961".equals(text("127.0.0.1:47961")), "loopback address");
        check("192.168.0.25/47961".equals(text(" 192.168.0.25:47961 ")), "trimmed address");
        check(text("127.0.0.1") == null, "missing port rejected");
        check(text(":47961") == null, "missing host rejected");
        check(text("127.0.0.1:port") == null, "non numeric port rejected");
        check(text("127.0.0.1:70000") == null, "out of range port rejected");
        check(text("127.0.0.1:0") == null, "zero port rejected");
        check(text(null) == null, "null rejected");
        for (String host : new String[]{"example.com", "256.0.0.1", "1.2.3", "1.2.3.4.5", "01.2.3.4", "::1", "1.2.3.4/x"})
            check(text(host + ":47961") == null, "not an IPv4 address: " + host);
        check(text("127.0.0.1:4796\u0661") == null, "only ASCII digits");
        check(AddressParser.of("10.0.0.1", 47960).port == 47960, "separate parts");
        check(AddressParser.of("10.0.0.1", 0) == null && AddressParser.of(null, 1) == null, "separate parts rejected");
        System.out.println("ADDRESS_OK");
    }

    private static String text(String value) {
        AddressParser.Address address = AddressParser.parse(value);
        return address == null ? null : address.host + "/" + address.port;
    }

    private static void check(boolean value, String label) {
        if (!value) throw new AssertionError(label);
    }
}
