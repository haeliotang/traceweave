// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import java.io.IOException;

import javax.crypto.SecretKey;

/**
 * Keeps the anchor row and the witness in step over one database transaction.
 *
 * <pre>
 * append      check database against witness, sign the next anchor (stored by the caller)
 * committing  witness = (old, new)   on disk before the database commits; a failure aborts
 * committed   witness = (new, -)
 * </pre>
 *
 * After a crash the database holds either the old or the new anchor, and the witness accepts
 * both. A counter value is never used twice, also if a transaction was undone.
 *
 * <p>Not thread safe: the caller holds one lock from the start of a transaction to its end.
 */
final class AuditAnchorSession {
    interface Keys {
        /** The existing anchor key. Never creates one; throws if it is missing. */
        SecretKey key() throws Exception;
    }

    static final class BrokenException extends SecurityException {
        final String reason;

        BrokenException(String reason) {
            super("The audit trail does not match its anchor (" + reason + "). Open the audit page to review it.");
            this.reason = reason;
        }
    }

    private final DurableFile file;
    private final Keys keys;
    private AuditAnchor.State base;
    private AuditAnchor.State next;
    private long floor;

    AuditAnchorSession(DurableFile file, Keys keys) {
        this.file = file;
        this.keys = keys;
    }

    /** Null if there is no witness file. */
    AuditAnchor.Witness witness() {
        try {
            byte[] encoded = file.read();
            return encoded == null ? null : AuditAnchor.decode(key(), encoded);
        } catch (IOException error) {
            throw new BrokenException("anchor_witness_unreadable");
        }
    }

    SecretKey key() {
        try {
            SecretKey key = keys.key();
            if (key != null) return key;
        } catch (Exception error) {
            // Reported as one state below; the cause may name key material.
        }
        throw new BrokenException("anchor_key_unavailable");
    }

    /** Null if everything agrees. Never throws for a broken trail. */
    String problem(AuditAnchor.State anchor, long rows, String last) {
        try {
            return AuditAnchor.problem(key(), anchor, witness(), rows, last);
        } catch (BrokenException error) {
            return error.reason;
        } catch (SecurityException error) {
            return "anchor_witness_invalid";
        }
    }

    /** The anchor for one more row whose hash is {@code hash}; throws if the trail is broken. */
    AuditAnchor.State append(AuditAnchor.State anchor, long rows, String last, String hash) {
        SecretKey key = key();
        if (next == null) {
            String problem = problem(anchor, rows, last);
            if (problem != null) throw new BrokenException(problem);
            base = anchor;
            floor = witness().counter();
        } else {
            String problem = AuditAnchor.rowProblem(key, anchor, rows, last);
            if (problem == null && !anchor.same(next)) problem = "anchor_mismatch";
            if (problem != null) throw new BrokenException(problem);
        }
        AuditAnchor.State signed = AuditAnchor.sign(key, rows + 1, hash, Math.max(floor, anchor.counter) + 1);
        next = signed;
        return signed;
    }

    /**
     * Start a new anchor over rows that exist already: a new database, a migration, or a break the
     * user accepted. The caller writes the audit event that says why.
     */
    AuditAnchor.State start(long rows, String last) {
        long counter = 0;
        try {
            AuditAnchor.Witness known = witness();
            if (known != null) counter = known.counter();
        } catch (SecurityException damaged) {
            // There is nothing to continue from; the event written by the caller records the break.
        }
        base = null;
        next = AuditAnchor.sign(key(), rows, last, counter + 1);
        return next;
    }

    /** Call directly before the database commits. An error must abort the transaction. */
    void committing() {
        if (next == null) return;
        write(new AuditAnchor.Witness(base, next));
    }

    /** Call after the database committed. */
    void committed() {
        AuditAnchor.State done = next;
        forget();
        if (done == null) return;
        try {
            write(new AuditAnchor.Witness(done, null));
        } catch (BrokenException error) {
            // The witness still accepts the new anchor as pending; the next transaction settles it.
        }
    }

    void forget() {
        base = null;
        next = null;
        floor = 0;
    }

    /** After opening the database: settle a commit that was interrupted. */
    void settle(AuditAnchor.State anchor, long rows, String last) {
        if (problem(anchor, rows, last) != null) return;
        AuditAnchor.Witness known = witness();
        if (known.pending == null || !anchor.same(known.pending)) return;
        try {
            write(new AuditAnchor.Witness(anchor, null));
        } catch (BrokenException error) {
            // Still valid as pending.
        }
    }

    private void write(AuditAnchor.Witness witness) {
        try {
            file.write(AuditAnchor.encode(key(), witness));
        } catch (IOException error) {
            throw new BrokenException("anchor_witness_not_written");
        }
    }
}
