// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import java.util.Arrays;
import java.util.HashSet;
import java.util.List;
import java.util.Set;

/**
 * The events in the diagnostics file, which users send to other people. An event may carry a hash,
 * an address, the name of an app or, from an archive, any text; so only known names leave the phone.
 */
final class DiagnosticEvents {
    static final String OTHER = "other";
    private static final Set<String> KNOWN = new HashSet<>(Arrays.asList(
        "action_draft_ready", "action_failed", "action_handed_off", "action_launch_accepted", "action_outcome_unknown",
        "action_uncertain", "agent_registered", "archive_export_incomplete", "archive_imported",
        "archive_imported_legacy", "associative_memories_selected", "audit_anchor_migrated", "audit_anchors_rebuilt",
        "audit_history_missing", "capability_denied", "capability_failed", "capability_granted", "capability_invoked",
        "capability_revoked", "capability_source_selected", "cloud_planning_blocked", "cloud_planning_completed",
        "cloud_request_authorized", "cloud_synthesis_blocked", "device_identity_replaced",
        "document_outcome_unknown", "document_picker_cancelled", "document_read_access_selected",
        "document_readback_verified", "document_target_selected", "document_write_claimed", "historical_external_outcome_unknown", "imported_action_outcome_unknown", "internal_synthesis_completed",
        "legacy_active_requeued_for_executor", "legacy_memory_confirmed", "local_rule_planning_completed",
        "local_rule_planning_fallback", "local_rule_planning_started", "memory_candidate_confirmed",
        "memory_candidate_dismissed", "memory_conflict_resolved", "pair_created", "pair_revoked", "pairings_dropped",
        "plan_generated", "status_active", "status_cancelled", "status_completed", "status_failed",
        "status_outcome_unknown", "status_paused", "status_queued", "status_waiting_for_user",
        "storage_key_loss_accepted", "storage_upgraded", "sync_applied", "sync_auto_completed", "sync_auto_error",
        "sync_auto_failed", "sync_auto_skipped", "sync_export_skipped_invalid", "sync_export_skipped_unversioned",
        "sync_session_accepted", "sync_session_failed", "sync_session_refused", "sync_session_rejected",
        "task_created", "task_deleted", "task_deleted_from_archive", "task_imported_paused", "task_job_reconciled",
        "task_restored_from_archive", "task_succeeded", "task_waiting_for_user", "workflow_run_created"));

    private static final String STEP = "executor_step_\\d{1,2}_(started|saved)";

    private DiagnosticEvents() {}

    static String name(String event) {
        String text = event == null ? "" : event;
        int colon = text.indexOf(':');
        String name = colon < 0 ? text : text.substring(0, colon);
        return KNOWN.contains(name) || name.matches(STEP) ? name : OTHER;
    }

    static org.json.JSONArray report(List<AgentStore.AuditEvent> events) throws org.json.JSONException {
        org.json.JSONArray report = new org.json.JSONArray();
        for (AgentStore.AuditEvent event : events) {
            if (event.imported()) continue;
            report.put(new org.json.JSONObject().put("at", event.occurredAt).put("event", name(event.event)));
        }
        return report;
    }
}
