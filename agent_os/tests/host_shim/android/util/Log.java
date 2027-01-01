// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package android.util;

/** Host stand-in: keeps the lines so that tests can check that nothing private is logged. */
public final class Log {
    public static final StringBuilder LINES = new StringBuilder();

    private static synchronized int add(String tag, String message, Throwable error) {
        LINES.append(tag).append(' ').append(message).append(error == null ? "" : " " + error).append('\n');
        return 0;
    }

    public static int i(String tag, String message) { return add(tag, message, null); }
    public static int w(String tag, String message) { return add(tag, message, null); }
    public static int e(String tag, String message) { return add(tag, message, null); }
    public static int w(String tag, String message, Throwable error) { return add(tag, message, error); }
    public static int e(String tag, String message, Throwable error) { return add(tag, message, error); }
}
