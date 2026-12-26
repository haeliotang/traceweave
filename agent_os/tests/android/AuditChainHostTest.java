// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

import com.inceptless.traceweave.AuditChain;
import java.util.ArrayList;
import java.util.List;

/** Host check for digest versioning, run by test_audit_chain.py. */
public final class AuditChainHostTest {
    private static int checks = 0;

    private static void check(boolean condition, String label) {
        if (!condition) throw new IllegalStateException("FAIL " + label);
        checks++;
    }

    public static void main(String[] args) {
        // The legacy ambiguity the auditor found: two different (taskId, occurredAt, event)
        // tuples joined with '|' produce the same preimage.
        String legacy = AuditChain.digestV1("", "id", "x|1000", 2000, "e");
        String shifted = AuditChain.digestV1("", "id", "x", 1000, "2000|e");
        check(legacy.equals(shifted), "v1 is ambiguous by construction");

        String v2 = AuditChain.digestV2("", "id", "x|1000", 2000, "e");
        String v2shifted = AuditChain.digestV2("", "id", "x", 1000, "2000|e");
        check(!v2.equals(v2shifted), "v2 separates the fields");

        // Fixed values: a change of a digest would make every stored trail look edited.
        check("72aa6ca3aa320a5c53611070ecab9e75fbcb3546b466a2daed5f1c19c49627de".equals(AuditChain.digestV2("", "id", "task", 2000, "event")), "v2 vector");
        check("1a1c383fef6099da3f2d96e4bf4e72caf9c4c766f2c83d48740e92c7745f36b3".equals(AuditChain.digestV3("", "id", "task", 2000, "event", "local")), "v3 vector");

        // Existing v1 rows must still verify after the upgrade.
        List<AuditChain.Row> rows = new ArrayList<>();
        String firstHash = AuditChain.digestV1("", "a", "task", 1, "task_created");
        rows.add(new AuditChain.Row("a", "task", 1, "task_created", "", firstHash));
        String secondHash = AuditChain.digest(firstHash, "b", "task", 2, "task_succeeded", "local");
        rows.add(new AuditChain.Row("b", "task", 2, "task_succeeded", firstHash, secondHash,
            AuditChain.CURRENT_DIGEST_VERSION, "local"));
        String thirdHash = AuditChain.digestV2(secondHash, "c", "task", 3, "status_active");
        rows.add(new AuditChain.Row("c", "task", 3, "status_active", secondHash, thirdHash,
            AuditChain.DIGEST_VERSION_LENGTH_PREFIXED));
        check(AuditChain.firstBrokenIndex(rows) == -1, "mixed v1/v2/v3 chain verifies");

        // Version 3 covers where a row came from; nobody can relabel it or claim an older version.
        for (String origin : new String[]{"imported", ""}) {
            List<AuditChain.Row> relabelled = new ArrayList<>(rows);
            relabelled.set(1, new AuditChain.Row("b", "task", 2, "task_succeeded", firstHash, secondHash, 3, origin));
            check(AuditChain.firstBrokenIndex(relabelled) == 1, "another origin: " + origin);
        }
        List<AuditChain.Row> older = new ArrayList<>(rows);
        older.set(1, new AuditChain.Row("b", "task", 2, "task_succeeded", firstHash, secondHash, 2, "imported"));
        check(AuditChain.firstBrokenIndex(older) == 1, "a row relabelled as version 2");

        // A rewritten v1 row is still detected because the hash is committed.
        List<AuditChain.Row> tampered = new ArrayList<>(rows);
        tampered.set(0, new AuditChain.Row("a", "other", 1, "task_created", "", firstHash));
        check(AuditChain.firstBrokenIndex(tampered) == 0, "tampered row detected");

        // A version this app does not know is never checked by the rules of another one.
        for (int version : new int[]{0, 4, 255}) {
            List<AuditChain.Row> unknown = new ArrayList<>(rows);
            unknown.set(1, new AuditChain.Row("b", "task", 2, "task_succeeded", firstHash, secondHash, version, "local"));
            check(AuditChain.firstBrokenIndex(unknown) == 1, "unknown digest version " + version);
        }
        List<AuditChain.Row> downgraded = new ArrayList<>(rows);
        downgraded.set(1, new AuditChain.Row("b", "task", 2, "task_succeeded", firstHash, secondHash,
            AuditChain.DIGEST_VERSION_LEGACY));
        check(AuditChain.firstBrokenIndex(downgraded) == 1, "a row relabelled as version 1");

        // Empty chain is intact.
        check(AuditChain.firstBrokenIndex(new ArrayList<>()) == -1, "empty chain");

        System.out.println("PASS audit_chain checks=" + checks);
    }
}
