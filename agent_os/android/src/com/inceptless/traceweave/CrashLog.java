// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import android.content.Context;

import java.io.File;
import java.io.FileOutputStream;
import java.nio.charset.StandardCharsets;

/** Keeps the last crash on disk so the user can export it on purpose. Never uploads. */
final class CrashLog {
    private static final int MAX_BYTES = 64 * 1024;
    private static final String FILE_NAME = "last_crash.txt";
    private static final String HISTORY_NAME = "crash_history.txt";
    private static final int HISTORY_LIMIT = 20;

    private CrashLog() {}

    /**
     * Types and frames only. Exception messages can quote record text, file names or addresses,
     * so they are never written to disk.
     */
    static String format(Throwable error) {
        StringBuilder text = new StringBuilder();
        Throwable current = error;
        for (int depth = 0; current != null && depth < 8; depth++, current = current.getCause()) {
            text.append(depth == 0 ? "" : "Caused by: ").append(current.getClass().getName()).append('\n');
            for (StackTraceElement frame : current.getStackTrace()) {
                if (text.length() > MAX_BYTES) return text.substring(0, MAX_BYTES);
                text.append("\tat ").append(frame).append('\n');
            }
        }
        return text.toString();
    }

    private static final java.util.regex.Pattern TYPE = java.util.regex.Pattern.compile(
        "((?:Caused by: |Suppressed: )?(?:[a-z][A-Za-z0-9_]*\\.)+[A-Za-z_$][A-Za-z0-9_$.]*)(?::.*)?");
    private static final java.util.regex.Pattern FRAME = java.util.regex.Pattern.compile(
        "at [A-Za-z0-9_$.<>/@-]+\\([A-Za-z0-9_$. ]*(?::\\d+)?\\)|\\.\\.\\. \\d+ more|\\d{1,19}");

    /**
     * Keeps the lines that are known to be free of content: types, frames, the time stamp. All
     * other lines are dropped, so that a file of an older version cannot leak a message either.
     */
    static String sanitize(String text) {
        if (text == null || text.isEmpty()) return "";
        StringBuilder clean = new StringBuilder();
        for (String line : text.split("\n")) {
            String trimmed = line.trim();
            java.util.regex.Matcher type = TYPE.matcher(trimmed);
            if (type.matches()) clean.append(type.group(1)).append('\n');
            else if (FRAME.matcher(trimmed).matches()) clean.append(trimmed).append('\n');
        }
        return clean.toString().trim();
    }

    /** Short, human-readable summary: exception type and the first few frames. */
    static String summarize(String raw) {
        if (raw == null || raw.isEmpty()) return "";
        String[] lines = raw.split("\n");
        String first = "";
        StringBuilder frames = new StringBuilder();
        int taken = 0;
        for (int index = 0; index < lines.length; index++) {
            String line = lines[index].trim();
            if (index == 0) {
                // The first line may be the timestamp written by record().
                if (line.matches("\\d+")) continue;
            }
            if (first.isEmpty() && !line.isEmpty()) {
                first = line;
                continue;
            }
            if (line.startsWith("at ") && taken < 5) {
                if (frames.length() > 0) frames.append("\n");
                frames.append(line);
                taken++;
            }
            if (taken >= 5) break;
        }
        if (first.isEmpty()) return "";
        return frames.length() == 0 ? first : first + "\n" + frames;
    }

    static void record(Context context, Throwable error) {
        String raw = format(error);
        try (FileOutputStream output = new FileOutputStream(new File(context.getFilesDir(), FILE_NAME))) {
            output.write((System.currentTimeMillis() + "\n" + raw).getBytes(StandardCharsets.UTF_8));
        } catch (Exception ignored) {
        }
        String type = error == null ? "unknown" : error.getClass().getName();
        writeHistory(context, CrashHistory.prepend(history(context),
            new CrashHistory.Entry(System.currentTimeMillis(), type), HISTORY_LIMIT));
    }

    private static void writeHistory(Context context, java.util.List<CrashHistory.Entry> entries) {
        try (FileOutputStream output = new FileOutputStream(new File(context.getFilesDir(), HISTORY_NAME))) {
            output.write(CrashHistory.format(entries).getBytes(StandardCharsets.UTF_8));
        } catch (Exception ignored) {
        }
    }

    /** Files of older versions contain exception messages. */
    private static void removeOldMessages(Context context) {
        if (new File(context.getFilesDir(), HISTORY_NAME).exists()) writeHistory(context, history(context));
        File file = new File(context.getFilesDir(), FILE_NAME);
        if (!file.exists()) return;
        String clean = read(context);
        try (FileOutputStream output = new FileOutputStream(file)) {
            output.write(clean.getBytes(StandardCharsets.UTF_8));
        } catch (Exception ignored) {
        }
    }

    static java.util.ArrayList<CrashHistory.Entry> history(Context context) {
        File file = new File(context.getFilesDir(), HISTORY_NAME);
        if (!file.exists()) return new java.util.ArrayList<>();
        try {
            return CrashHistory.parse(new String(java.nio.file.Files.readAllBytes(file.toPath()), StandardCharsets.UTF_8));
        } catch (Exception ignored) {
            return new java.util.ArrayList<>();
        }
    }

    static void clearHistory(Context context) {
        File file = new File(context.getFilesDir(), HISTORY_NAME);
        if (file.exists()) file.delete();
    }

    /** The last crash without any message. */
    static String read(Context context) {
        File file = new File(context.getFilesDir(), FILE_NAME);
        if (!file.exists()) return "";
        try {
            byte[] data = java.nio.file.Files.readAllBytes(file.toPath());
            String text = new String(data, StandardCharsets.UTF_8);
            return sanitize(text.length() > MAX_BYTES ? text.substring(0, MAX_BYTES) : text);
        } catch (Exception error) {
            return "";
        }
    }

    static void clear(Context context) {
        File file = new File(context.getFilesDir(), FILE_NAME);
        if (file.exists()) file.delete();
    }

    /** Installs a handler that records the crash once and then delegates to the previous one. */
    static void install(Context context) {
        removeOldMessages(context);
        final Thread.UncaughtExceptionHandler previous = Thread.getDefaultUncaughtExceptionHandler();
        Thread.setDefaultUncaughtExceptionHandler((thread, error) -> {
            record(context, error);
            if (previous != null) previous.uncaughtException(thread, error);
        });
    }
}
