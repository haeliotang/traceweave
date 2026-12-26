// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import java.net.URI;
import java.util.Locale;

/** One spelling for one endpoint, so that an API key can be bound to it. */
final class EndpointName {
    private EndpointName() {}

    /** Scheme, host, port and path; throws if the text is not a plain http or https address. */
    static String of(String url) {
        URI uri;
        try {
            uri = new URI(url);
        } catch (Exception error) {
            throw new IllegalArgumentException("Invalid endpoint");
        }
        String scheme = uri.getScheme() == null ? "" : uri.getScheme().toLowerCase(Locale.ROOT);
        if (!"https".equals(scheme) && !"http".equals(scheme) || uri.getHost() == null || uri.getRawUserInfo() != null
                || uri.getRawFragment() != null)
            throw new IllegalArgumentException("Invalid endpoint");
        int port = uri.getPort() != -1 ? uri.getPort() : "https".equals(scheme) ? 443 : 80;
        String path = uri.getRawPath() == null || uri.getRawPath().isEmpty() ? "/" : uri.getRawPath();
        return scheme + "://" + uri.getHost().toLowerCase(Locale.ROOT) + ":" + port + path
            + (uri.getRawQuery() == null ? "" : "?" + uri.getRawQuery());
    }

    static boolean same(String left, String right) {
        try {
            return of(left).equals(of(right));
        } catch (IllegalArgumentException error) {
            return false;
        }
    }
}
