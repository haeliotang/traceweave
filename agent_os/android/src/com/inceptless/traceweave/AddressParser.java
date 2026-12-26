// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

/** Parses "192.0.2.7:47961". A host name is refused: the channel takes IP addresses only. */
final class AddressParser {
    private AddressParser() {}

    static final class Address {
        final String host;
        final int port;

        Address(String host, int port) {
            this.host = host;
            this.port = port;
        }
    }

    /** Null if the text is not an IPv4 address with a port. */
    static Address parse(String hostPort) {
        String value = hostPort == null ? "" : hostPort.trim();
        int colon = value.indexOf(':');
        if (colon <= 0) return null;
        String port = value.substring(colon + 1).trim();
        if (!port.matches("[0-9]{1,5}")) return null;
        return of(value.substring(0, colon).trim(), Integer.parseInt(port));
    }

    static Address of(String host, int port) {
        if (host == null || port < 1 || port > 65535) return null;
        String[] parts = host.split("\\.", -1);
        if (parts.length != 4) return null;
        for (String part : parts)
            if (!part.matches("0|[1-9][0-9]{0,2}") || Integer.parseInt(part) > 255) return null;
        return new Address(host, port);
    }
}
