# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later

"""SQLite for the host stand-in of android.database: one statement per line, see SQLiteDatabase.java."""
import sqlite3
import sys

# How long Android waits for another connection before it reports a locked database.
BUSY_SECONDS = 2.5


def decode(value):
    kind, rest = value[0], value[1:]
    if kind == "n":
        return None
    if kind == "i":
        return int(rest)
    data = bytes.fromhex(rest)
    return data if kind == "b" else data.decode("utf-8")


def encode(value):
    if value is None:
        return "n"
    if isinstance(value, int):
        return "i%d" % value
    if isinstance(value, bytes):
        return "b" + value.hex()
    return "t" + str(value).encode("utf-8").hex()


def main():
    connection = sqlite3.connect(sys.argv[1], isolation_level=None, timeout=BUSY_SECONDS)
    for line in sys.stdin:
        parts = line.rstrip("\n").split("\t")
        out = []
        try:
            cursor = connection.execute(bytes.fromhex(parts[0]).decode("utf-8"), [decode(part) for part in parts[1:]])
            for row in cursor:
                out.append("\t".join(["W", *map(encode, row)]))
            out.append("D\t%d\t%d" % (max(cursor.rowcount, 0), cursor.lastrowid or 0))
        except sqlite3.Error as error:
            out = ["E\t" + str(error).encode("utf-8").hex()]
        sys.stdout.write("\n".join(out) + "\n")
        sys.stdout.flush()
    connection.close()


if __name__ == "__main__":
    main()
