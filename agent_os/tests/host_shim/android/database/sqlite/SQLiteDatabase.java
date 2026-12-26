// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package android.database.sqlite;

import android.content.ContentValues;
import android.database.Cursor;

import java.io.BufferedReader;
import java.io.File;
import java.io.IOException;
import java.io.InputStreamReader;
import java.io.OutputStream;
import java.lang.reflect.Proxy;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;

/**
 * Host stand-in over a real SQLite in a child process (sqlite_server.py). Killing the child is what
 * the tests use for a crash: SQLite then recovers from its journal like on a phone.
 */
public final class SQLiteDatabase {
    public interface CursorFactory {}

    public static final int CONFLICT_IGNORE = 4;
    public static final int CONFLICT_REPLACE = 5;

    /** If set, the process dies directly before or after the statement that starts with this text. */
    public static volatile String killBefore;
    public static volatile String killAfter;

    /** How often the file was rewritten since a test set this to 0. */
    public static final java.util.concurrent.atomic.AtomicInteger REWRITES = new java.util.concurrent.atomic.AtomicInteger();
    /** If set, rewriting the file fails, as it does without enough free space. */
    public static volatile boolean noSpace;

    private final Process process;
    private final OutputStream input;
    private final BufferedReader output;
    private final List<Boolean> transactions = new ArrayList<>();
    private SQLiteTransactionListener listener;
    private boolean failed;
    private long changes;
    private long lastRow;

    SQLiteDatabase(File file) {
        try {
            process = new ProcessBuilder(System.getProperty("test.python"), System.getProperty("test.sqlite"),
                file.getPath()).redirectError(ProcessBuilder.Redirect.INHERIT).start();
        } catch (IOException error) {
            throw new SQLiteException("could not start sqlite");
        }
        input = process.getOutputStream();
        output = new BufferedReader(new InputStreamReader(process.getInputStream(), StandardCharsets.US_ASCII));
    }

    private void kill() {
        process.destroyForcibly();
        try {
            process.waitFor();
        } catch (InterruptedException error) {
            Thread.currentThread().interrupt();
        }
        transactions.clear();
        killBefore = null;
        killAfter = null;
        throw new SQLiteException("the process was killed");
    }

    private static boolean hits(String point, String sql) {
        return point != null && sql.startsWith(point);
    }

    private synchronized List<Object[]> run(String sql, Object... arguments) {
        if (hits(killBefore, sql)) kill();
        if (sql.equals("VACUUM")) {
            REWRITES.incrementAndGet();
            if (noSpace) throw new SQLiteException("database or disk is full");
        }
        StringBuilder line = new StringBuilder(hex(sql.getBytes(StandardCharsets.UTF_8)));
        for (Object argument : arguments) line.append('\t').append(encode(argument));
        List<Object[]> rows = new ArrayList<>();
        try {
            input.write(line.append('\n').toString().getBytes(StandardCharsets.US_ASCII));
            input.flush();
            while (true) {
                String answer = output.readLine();
                if (answer == null) throw new SQLiteException("sqlite is gone");
                String[] parts = answer.split("\t", -1);
                if ("E".equals(parts[0])) {
                    String message = text(parts[1]) + " in " + sql;
                    throw message.startsWith("database is locked") ? new SQLiteDatabaseLockedException(message)
                        : new SQLiteException(message);
                }
                if ("D".equals(parts[0])) {
                    changes = Long.parseLong(parts[1]);
                    lastRow = Long.parseLong(parts[2]);
                    break;
                }
                Object[] row = new Object[parts.length - 1];
                for (int index = 0; index < row.length; index++) row[index] = decode(parts[index + 1]);
                rows.add(row);
            }
        } catch (IOException error) {
            throw new SQLiteException("sqlite is gone");
        }
        if (hits(killAfter, sql)) kill();
        return rows;
    }

    private static String hex(byte[] value) {
        StringBuilder text = new StringBuilder();
        for (byte item : value) text.append(String.format("%02x", item & 255));
        return text.toString();
    }

    private static byte[] bytes(String hex) {
        byte[] value = new byte[hex.length() / 2];
        for (int index = 0; index < value.length; index++)
            value[index] = (byte) Integer.parseInt(hex.substring(index * 2, index * 2 + 2), 16);
        return value;
    }

    private static String text(String hex) { return new String(bytes(hex), StandardCharsets.UTF_8); }

    private static String encode(Object value) {
        if (value == null) return "n";
        if (value instanceof byte[]) return "b" + hex((byte[]) value);
        if (value instanceof Number) return "i" + value;
        return "t" + hex(value.toString().getBytes(StandardCharsets.UTF_8));
    }

    private static Object decode(String value) {
        switch (value.charAt(0)) {
            case 'n': return null;
            case 'b': return bytes(value.substring(1));
            case 'i': return Long.parseLong(value.substring(1));
            default: return text(value.substring(1));
        }
    }

    // Transactions, with the listener rules of android.database.sqlite.SQLiteSession.

    public void beginTransaction() { beginTransactionWithListener(null); }

    public void beginTransactionWithListener(SQLiteTransactionListener next) {
        if (transactions.isEmpty()) {
            run("BEGIN EXCLUSIVE");
            listener = next;
            failed = false;
        }
        transactions.add(false);
        if (transactions.size() == 1 && listener != null) listener.onBegin();
    }

    public void setTransactionSuccessful() {
        if (transactions.isEmpty()) throw new IllegalStateException("no transaction");
        transactions.set(transactions.size() - 1, true);
    }

    public void endTransaction() {
        if (transactions.isEmpty()) throw new IllegalStateException("no transaction");
        boolean successful = transactions.remove(transactions.size() - 1);
        if (!successful) failed = true;
        if (!transactions.isEmpty()) return;
        RuntimeException problem = null;
        if (listener != null) {
            try {
                if (failed) listener.onRollback();
                else listener.onCommit();
            } catch (RuntimeException error) {
                problem = error;
                failed = true;
            }
        }
        run(failed ? "ROLLBACK" : "COMMIT");
        if (problem != null) throw problem;
    }

    public boolean inTransaction() { return !transactions.isEmpty(); }

    public void disableWriteAheadLogging() {}

    // Statements

    public void execSQL(String sql) { run(sql); }

    public void execSQL(String sql, Object[] arguments) { run(sql, arguments); }

    public Cursor rawQuery(String sql, String[] arguments) {
        return cursor(run(sql, arguments == null ? new Object[0] : (Object[]) arguments));
    }

    public Cursor query(String table, String[] columns, String selection, String[] arguments, String group,
                        String having, String order) {
        return query(table, columns, selection, arguments, group, having, order, null);
    }

    public Cursor query(String table, String[] columns, String selection, String[] arguments, String group,
                        String having, String order, String limit) {
        return rawQuery("SELECT " + (columns == null ? "*" : String.join(", ", columns)) + " FROM " + table
            + (selection == null ? "" : " WHERE " + selection) + (order == null ? "" : " ORDER BY " + order)
            + (limit == null ? "" : " LIMIT " + limit), arguments);
    }

    public long insertOrThrow(String table, String hack, ContentValues values) {
        return insertWithOnConflict(table, hack, values, 0);
    }

    public long insertWithOnConflict(String table, String hack, ContentValues values, int conflict) {
        String mode = conflict == CONFLICT_REPLACE ? " OR REPLACE" : conflict == CONFLICT_IGNORE ? " OR IGNORE" : "";
        run("INSERT" + mode + " INTO " + table + "(" + String.join(", ", values.values.keySet()) + ") VALUES ("
            + String.join(", ", java.util.Collections.nCopies(values.values.size(), "?")) + ")",
            values.values.values().toArray());
        return changes > 0 ? lastRow : -1;
    }

    public int update(String table, ContentValues values, String selection, String[] arguments) {
        List<Object> all = new ArrayList<>(values.values.values());
        if (arguments != null) all.addAll(java.util.Arrays.asList(arguments));
        StringBuilder set = new StringBuilder();
        for (Map.Entry<String, Object> entry : values.values.entrySet())
            set.append(set.length() == 0 ? "" : ", ").append(entry.getKey()).append("=?");
        run("UPDATE " + table + " SET " + set + (selection == null ? "" : " WHERE " + selection), all.toArray());
        return (int) changes;
    }

    public int delete(String table, String selection, String[] arguments) {
        run("DELETE FROM " + table + (selection == null ? "" : " WHERE " + selection),
            arguments == null ? new Object[0] : (Object[]) arguments);
        return (int) changes;
    }

    void close() {
        try {
            input.close();
            process.waitFor();
        } catch (IOException error) {
            process.destroyForcibly();
        } catch (InterruptedException error) {
            Thread.currentThread().interrupt();
        }
    }

    private static Cursor cursor(List<Object[]> rows) {
        int[] position = {-1};
        return (Cursor) Proxy.newProxyInstance(SQLiteDatabase.class.getClassLoader(), new Class<?>[]{Cursor.class},
            (proxy, method, arguments) -> {
                Object value = arguments != null && arguments.length == 1 && !method.getName().startsWith("move")
                    ? rows.get(position[0])[(Integer) arguments[0]] : null;
                switch (method.getName()) {
                    case "moveToFirst": position[0] = 0; return !rows.isEmpty();
                    case "moveToNext": return ++position[0] < rows.size();
                    case "getCount": return rows.size();
                    case "getColumnCount": return rows.get(position[0]).length;
                    case "close": return null;
                    case "isNull": return value == null;
                    case "getString": return value == null ? null : value.toString();
                    case "getLong": return value == null ? 0L : Long.parseLong(value.toString());
                    case "getInt": return value == null ? 0 : (int) Long.parseLong(value.toString());
                    case "getBlob": return value;
                    case "getType": return value == null ? Cursor.FIELD_TYPE_NULL : value instanceof byte[]
                        ? Cursor.FIELD_TYPE_BLOB : value instanceof Long ? Cursor.FIELD_TYPE_INTEGER : Cursor.FIELD_TYPE_STRING;
                    default: throw new UnsupportedOperationException(method.getName());
                }
            });
    }
}
