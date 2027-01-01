// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package android.os;

/** Host stand-in: a clock that only goes forward. */
public final class SystemClock {
    public static long elapsedRealtime() { return System.nanoTime() / 1_000_000; }
}
