// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

/** What the user reads about an archive before and after an export, and before an import. */
final class ArchiveText {
    private ArchiveText() {}

    static String exportScope(AgentStore.ExportScope scope, boolean en) {
        return T.format("export.scope", en, scope.memories, scope.tasks, scope.tombstones)
            + (scope.omitted == 0 ? "" : "\n" + T.format("export.left_out", en, scope.omitted))
            + (scope.auditReason.isEmpty() ? "" : "\n" + exportedTrail(scope, en))
            + "\n" + T.s("export.scope_note", en);
    }

    /** Shown when the archive is saved. The head of a broken trail is not offered as proof. */
    static String exported(AgentStore.ExportScope scope, boolean en) {
        String trail = scope.auditReason.isEmpty() ? "" : exportedTrail(scope, en);
        if (scope.proofHead.isEmpty()) return trail;
        return (trail.isEmpty() ? "" : trail + "\n") + T.format("archive.export_head", en,
            scope.proofHead.substring(0, Math.min(16, scope.proofHead.length())), scope.auditTotal);
    }

    private static String exportedTrail(AgentStore.ExportScope scope, boolean en) {
        if (ArchiveAudit.SIZE_LIMIT.equals(scope.auditReason))
            return T.format("export.audit_trimmed", en, scope.auditTotal, scope.auditCarried);
        if (ArchiveAudit.ROWS_UNVERIFIED.equals(scope.auditReason))
            return T.format("export.audit_rows_unverified", en, scope.auditTotal, scope.auditCarried);
        return T.s("export.audit_anchor_broken", en);
    }

    /** What this device checked comes first; what the exporting device says is named as its statement. */
    static String importConfirm(AgentStore.ArchiveReview review, boolean en) {
        return T.format("archive.import_confirm", en, review.localMemoryDeletions, review.localTaskDeletions)
            + (review.damagedTasks.isEmpty() ? "" : "\n" + T.format("archive.damaged_tasks", en, review.damagedTasks.size()))
            + (review.omitted() == 0 ? "" : "\n" + T.format("archive.incomplete", en, review.omitted()))
            + "\n" + checkedTrail(review, en)
            + (review.auditStated().isEmpty() ? "" : "\n" + statedTrail(review, en));
    }

    private static String checkedTrail(AgentStore.ArchiveReview review, boolean en) {
        switch (review.auditChecked()) {
            case ArchiveAudit.NO_HISTORY: return T.s("archive.audit_none", en);
            case ArchiveAudit.FROM_START: return T.format("archive.audit_from_start", en, review.auditCarried());
            case ArchiveAudit.LATER_PART: return T.format("archive.audit_later_part", en, review.auditCarried());
            default: return T.s("archive.audit_unverified", en);
        }
    }

    private static String statedTrail(AgentStore.ArchiveReview review, boolean en) {
        switch (review.auditStated()) {
            case ArchiveAudit.SIZE_LIMIT: return T.format("archive.stated_size_limit", en, review.auditTotalStated());
            case ArchiveAudit.ROWS_UNVERIFIED: return T.format("archive.stated_rows_unverified", en, review.auditTotalStated());
            case ArchiveAudit.ANCHOR_BROKEN: return T.s("archive.stated_anchor_broken", en);
            default: return T.format("archive.stated_cut", en, review.auditTotalStated());
        }
    }
}
