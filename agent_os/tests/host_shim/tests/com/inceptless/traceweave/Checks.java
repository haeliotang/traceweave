// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import java.lang.reflect.Method;
import java.lang.reflect.Modifier;

/** Runs every static method whose name starts with "test". */
final class Checks {
    static int count;

    interface Body {
        void run() throws Exception;
    }

    private Checks() {}

    static void that(boolean condition, String message) {
        if (!condition) throw new AssertionError(message);
        count++;
    }

    static void same(Object expected, Object actual, String message) {
        that(expected == null ? actual == null : expected.equals(actual),
            message + ": expected <" + expected + "> but was <" + actual + ">");
    }

    static Throwable fails(Class<? extends Throwable> type, Body body, String message) {
        try {
            body.run();
        } catch (Throwable error) {
            if (!type.isInstance(error)) throw new AssertionError(message + ": wrong error " + error, error);
            count++;
            return error;
        }
        throw new AssertionError(message + ": nothing was thrown");
    }

    /** Fails with this reason, whatever wraps it. */
    static void broken(String reason, Body body, String message) {
        Throwable error = fails(RuntimeException.class, body, message);
        while (error != null && !(error instanceof AuditAnchorSession.BrokenException)) error = error.getCause();
        that(error != null, message + ": not refused by the audit anchor");
        same(reason, ((AuditAnchorSession.BrokenException) error).reason, message);
    }

    static void runAll(Class<?> type) throws Exception {
        int failed = 0;
        for (Method method : type.getDeclaredMethods()) {
            if (!Modifier.isStatic(method.getModifiers()) || !method.getName().startsWith("test")) continue;
            method.setAccessible(true);
            int before = count;
            try {
                method.invoke(null);
                System.out.println("ok " + method.getName() + " checks=" + (count - before));
            } catch (java.lang.reflect.InvocationTargetException error) {
                failed++;
                System.out.println("FAILED " + method.getName());
                error.getCause().printStackTrace(System.out);
            }
        }
        System.out.println((failed == 0 ? "PASS " : "FAIL ") + type.getSimpleName() + " checks=" + count);
        if (failed != 0) System.exit(1);
    }
}
