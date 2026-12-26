// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import java.nio.charset.StandardCharsets;

import javax.crypto.SecretKey;

/**
 * The anchor of the audit chain: (length, head, counter) under a Keystore MAC.
 *
 * <p>The anchor row lives in the database and changes in the transaction that adds an audit row. A
 * witness outside the database remembers the last committed anchor, and during a commit also the
 * one being committed. The database must agree with the witness; if it does not, rows were
 * removed, changed or rolled back, and nothing is written until the user accepts the break.
 *
 * <p>Limit: somebody who puts back old copies of the database and of the witness together is not
 * detected. A phone offers apps no counter that would show it.
 */
final class AuditAnchor {
    private static final String ANCHOR = "traceweave/phone/audit-anchor/v2";
    private static final String WITNESS = "traceweave/phone/audit-witness/v2";
    private static final String FORMAT = "TWAA2";

    private AuditAnchor() {}

    static final class State {
        final long length;
        final String head;
        final long counter;
        final String mac;

        State(long length, String head, long counter, String mac) {
            this.length = length;
            this.head = head == null ? "" : head;
            this.counter = counter;
            this.mac = mac == null ? "" : mac;
        }

        boolean same(State other) {
            return other != null && length == other.length && counter == other.counter && head.equals(other.head);
        }
    }

    static State sign(SecretKey key, long length, String head, long counter) {
        if (length < 0 || counter < 1 || (length == 0) != head.isEmpty())
            throw new IllegalArgumentException("Invalid audit anchor");
        return new State(length, head, counter, mac(key, length, head, counter));
    }

    private static String mac(SecretKey key, long length, String head, long counter) {
        return KeyedMac.compute(key, ANCHOR, Long.toString(length), head, Long.toString(counter));
    }

    static boolean valid(SecretKey key, State state) {
        return KeyedMac.matches(mac(key, state.length, state.head, state.counter), state.mac);
    }

    /** What is remembered outside the database. */
    static final class Witness {
        /** The last anchor known to be committed; null until the first commit is confirmed. */
        final State stable;
        /** The anchor of a commit in progress, or null. */
        final State pending;

        Witness(State stable, State pending) {
            this.stable = stable;
            this.pending = pending;
        }

        long counter() {
            return Math.max(stable == null ? 0 : stable.counter, pending == null ? 0 : pending.counter);
        }
    }

    static byte[] encode(SecretKey key, Witness witness) {
        String body = FORMAT + "\n" + line(witness.stable) + "\n" + line(witness.pending) + "\n";
        return (body + KeyedMac.compute(key, WITNESS, body) + "\n").getBytes(StandardCharsets.UTF_8);
    }

    /** Throws if the witness is damaged or was not written by this device. */
    static Witness decode(SecretKey key, byte[] encoded) {
        String[] lines = new String(encoded, StandardCharsets.UTF_8).split("\n", -1);
        if (lines.length != 5 || !FORMAT.equals(lines[0]) || !lines[4].isEmpty())
            throw new SecurityException("anchor_witness_invalid");
        String body = lines[0] + "\n" + lines[1] + "\n" + lines[2] + "\n";
        if (!KeyedMac.matches(KeyedMac.compute(key, WITNESS, body), lines[3]))
            throw new SecurityException("anchor_witness_invalid");
        return new Witness(state(lines[1]), state(lines[2]));
    }

    private static String line(State state) {
        return state == null ? "-" : state.length + " " + state.counter + " " + (state.head.isEmpty() ? "-" : state.head)
            + " " + state.mac;
    }

    private static State state(String line) {
        if ("-".equals(line)) return null;
        String[] parts = line.split(" ", -1);
        if (parts.length != 4) throw new SecurityException("anchor_witness_invalid");
        try {
            return new State(Long.parseLong(parts[0]), "-".equals(parts[2]) ? "" : parts[2],
                Long.parseLong(parts[1]), parts[3]);
        } catch (NumberFormatException error) {
            throw new SecurityException("anchor_witness_invalid");
        }
    }

    /**
     * Null if the rows, the anchor row and the witness agree, otherwise a short reason.
     *
     * @param rows number of audit rows, {@code last} the hash of the newest one or ""
     */
    static String problem(SecretKey key, State anchor, Witness witness, long rows, String last) {
        String rowProblem = rowProblem(key, anchor, rows, last);
        if (rowProblem != null) return rowProblem;
        if (witness == null) return "anchor_witness_missing";
        if (anchor.same(witness.stable) || anchor.same(witness.pending)) return null;
        if (anchor.counter < witness.counter()) return "anchor_rolled_back";
        return anchor.counter > witness.counter() ? "anchor_witness_older" : "anchor_mismatch";
    }

    /** The part of {@link #problem} that needs only the database. */
    static String rowProblem(SecretKey key, State anchor, long rows, String last) {
        if (anchor == null) return "anchor_missing";
        if (!valid(key, anchor)) return "anchor_invalid";
        if (rows < anchor.length) return "chain_truncated";
        if (rows > anchor.length) return "chain_extended";
        return anchor.head.equals(last) ? null : "head_mismatch";
    }
}
