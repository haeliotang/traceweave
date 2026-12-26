// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

import com.inceptless.traceweave.AuditText;
import com.inceptless.traceweave.T;

/** Host check for audit wording, run by test_audit_text.py. */
public final class AuditTextHostTest {
    private static int checks = 0;

    private static void check(boolean condition, String message) {
        if (!condition) throw new IllegalStateException("FAIL " + message);
        checks++;
    }

    public static void main(String[] args) {
        check(AuditText.describe("task_created", true).equals("Task created"), "known event in english");
        check(AuditText.describe("task_created", false).equals("任务已创建"), "known event in chinese");

        String planned = AuditText.describe("plan_generated:2", true);
        check(planned.equals("Plan generated (2 steps)"), "argument is rendered, got: " + planned);

        String waiting = AuditText.describe("task_waiting_for_user:step_1", false);
        check(waiting.contains("step_1"), "waiting event keeps the step, got: " + waiting);

        // Background sync events keep their reason and never show a leading space.
        String skipped = AuditText.describe("sync_auto_skipped: no paired device", true);
        check(skipped.equals("Background sync skipped: no paired device"), "auto-sync reason, got: " + skipped);
        check(!skipped.contains(":  "), "no double space after trimming");

        // Unknown events stay readable instead of disappearing.
        String unknown = AuditText.describe("sync_cursor_moved", true);
        check(unknown.contains("sync_cursor_moved"), "unknown sync event names itself, got: " + unknown);
        String unknownTask = AuditText.describe("executor_step_3_started", true);
        check(unknownTask.equals("Step 2 started") || unknownTask.contains("executor_step_3_started"),
            "unknown executor event falls back to its name, got: " + unknownTask);

        // Every event of the sync channel and the storage has its own words and keeps its detail.
        for (String event : new String[]{"sync_session_accepted:dial:0123456789abcdef:applied=2",
                "sync_session_rejected:serve:untrusted", "sync_session_failed:dial:timeout",
                "sync_session_refused:serve:proof=1", "pairings_dropped:2", "audit_anchor_migrated:verified",
                "audit_anchors_rebuilt:chain_truncated", "storage_upgraded:unreadable=0", "archive_imported:taos4",
                "archive_imported_legacy:taos1"}) {
            String detail = event.substring(event.indexOf(':') + 1);
            for (boolean en : new boolean[]{true, false}) {
                String text = AuditText.describe(event, en);
                check(!text.contains(event.substring(0, event.indexOf(':'))) && text.contains(detail),
                    "worded with its detail, got: " + text);
            }
        }
        check(!AuditText.describe("audit_history_missing", true).contains("_"), "missing history is worded");
        check(!AuditText.describe("device_identity_replaced:pairings=1", true).contains("_identity_"), "replaced identity is worded");

        check(AuditText.describe("", true).isEmpty(), "empty event renders empty");
        check(AuditText.describe(null, true).isEmpty(), "null event renders empty");
        check(AuditText.describe("weird_event_without_colon", true).equals("weird_event_without_colon"),
            "event without an argument is returned as is");
        check(T.has("audit.event.task_created"), "catalog carries the event keys");
        System.out.println("PASS audit_text checks=" + checks);
    }
}
