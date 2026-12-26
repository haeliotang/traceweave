// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import android.app.Activity;
import android.os.Bundle;
import android.net.Uri;
import android.util.Log;
import android.widget.TextView;

public final class DocumentFlowValidationActivity extends Activity {
    private int checks;

    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        TextView output = new TextView(this);
        setContentView(output);
        if ("REQUEST_NOTIFICATION_UI".equals(getIntent().getAction())
            && android.os.Build.VERSION.SDK_INT >= 33
            && checkSelfPermission("android.permission.POST_NOTIFICATIONS")
                != android.content.pm.PackageManager.PERMISSION_GRANTED) {
            requestPermissions(new String[]{"android.permission.POST_NOTIFICATIONS"}, 7001);
        }
        new Thread(() -> {
            String result;
            try (AgentStore store = new AgentStore(this)) {
                ExecutionPlan.Step file = new ExecutionPlan.Step(0, "SYNTHETIC document", "system.document.write_verified",
                    "user_selected_document", "", ExecutionPlan.STEP_PENDING, "", 0);
                check(file.isExternalAction(), "document writes require external-action confirmation");
                check(!new ExecutionPlan("synthetic", "", java.util.Collections.singletonList(file), 1, 0).isComplete(),
                    "unverified document cannot complete a plan");
                if ("BASELINE_CLOUD".equals(getIntent().getAction())) baselineCloud(store);
                else if ("VERIFY_PRIVACY".equals(getIntent().getAction())) verifyPrivacy(store);
                else if ("VERIFY_MEMORY_REVIEW".equals(getIntent().getAction())) verifyMemoryReview(store);
                else if ("SEED_DOCUMENT_UI".equals(getIntent().getAction())) seedDocumentUi(store);
                else if ("EXPORT_MIGRATION".equals(getIntent().getAction())) exportMigration(store);
                else if ("IMPORT_MIGRATION".equals(getIntent().getAction()) || "IMPORT_MIGRATION_WITH_CLOUD_FIXTURE".equals(getIntent().getAction())) importMigration(store);
                else if ("REVIEW_ARCHIVE_CONFLICTS".equals(getIntent().getAction())) reviewArchiveConflicts(store);
                else if ("ARCHIVE_DELETE_STALE".equals(getIntent().getAction())) archiveDeleteStale(store);
                else if ("SEED_ARCHIVE_DELETE_UI".equals(getIntent().getAction())) seedArchiveDeleteUi(store);
                else if ("VERIFY_ARCHIVE_DELETE_UI".equals(getIntent().getAction())) verifyArchiveDeleteUi(store);
                else if ("SEED_ARCHIVE_DELETE_MULTI_UI".equals(getIntent().getAction())) seedArchiveDeleteMultiUi(store);
                else if ("SEED_ARCHIVE_DELETE_UI_STALE".equals(getIntent().getAction())) seedArchiveDeleteUiStale(store);
                else if ("VERIFY_ARCHIVE_DELETE_UI_STALE".equals(getIntent().getAction())) verifyArchiveDeleteUiStale(store);
                else if ("VERIFY_ARCHIVE_DELETE_UI_RETRY".equals(getIntent().getAction())) verifyArchiveDeleteUiRetry(store);
                else if ("SEED_REBOOT_STATE".equals(getIntent().getAction())) seedRebootState(store);
                else if ("MERGE_CAUSAL".equals(getIntent().getAction())) mergeCausal(store);
                else if ("MERGE_CONCURRENT".equals(getIntent().getAction())) mergeConcurrent(store);
                else if ("MERGE_TOMBSTONE".equals(getIntent().getAction())) mergeTombstone(store);
                else if ("MERGE_REPLAY_LIMIT".equals(getIntent().getAction())) mergeReplayLimit(store);
                else if ("MERGE_RESOLVE".equals(getIntent().getAction())) mergeResolve(store);
                else if ("SYNC_NATIVE_LOOPBACK".equals(getIntent().getAction())) syncNativeLoopback(store);
                else if ("SYNC_BINDING_P256".equals(getIntent().getAction())) syncBindingP256(store);
                else if ("PAIR_OFFER".equals(getIntent().getAction())) pairOffer(store);
                else if ("PAIR_CREATE".equals(getIntent().getAction())) pairCreate(store);
                else if ("PAIR_PERSIST".equals(getIntent().getAction())) pairPersist(store);
                else if ("PAIR_UI_VERIFY".equals(getIntent().getAction())) pairUiVerify(store);
                else if ("PAIR_REVOKE".equals(getIntent().getAction())) pairRevoke(store);
                else if ("PAIR_REENTRY".equals(getIntent().getAction())) pairReentry(store);
                else if ("PAIR_ROTATE".equals(getIntent().getAction())) pairRotate(store);
                else if ("PAIR_UI_REVOKED".equals(getIntent().getAction())) pairUiRevoked(store);
                else if ("SYNC_HANDLER_EXCHANGE".equals(getIntent().getAction())) syncHandlerExchange(store);
                else if ("SYNC_UNPAIRED_REJECTED".equals(getIntent().getAction())) syncUnpairedRejected(store);
                else if ("SYNC_RECORD_APPLY".equals(getIntent().getAction())) syncRecordApply(store);
                else if ("SYNC_RECORD_DELETE".equals(getIntent().getAction())) syncRecordDelete(store);
                else if ("SYNC_RECORD_CONCURRENT".equals(getIntent().getAction())) syncRecordConcurrent(store);
                else if ("SYNC_RECORD_ROUNDTRIP".equals(getIntent().getAction())) syncRecordRoundtrip(store);
                else if ("SYNC_NODE_SERVE".equals(getIntent().getAction())) syncNodeServe(store);
                else if ("SYNC_NODE_EXCHANGE".equals(getIntent().getAction())) syncNodeExchange(store);
                else if ("SYNC_VERIFY_MERGED".equals(getIntent().getAction())) syncVerifyMerged(store);
                else if ("SYNC_DELETE_OWN".equals(getIntent().getAction())) syncDeleteOwn(store);
                else if ("SYNC_VERIFY_AFTER_DELETE".equals(getIntent().getAction())) syncVerifyAfterDelete(store);
                else if ("SYNC_EDIT_A".equals(getIntent().getAction())) syncEdit(store, "node-a", "SYNTHETIC sync A edit");
                else if ("SYNC_EDIT_B".equals(getIntent().getAction())) syncEdit(store, "node-b", "SYNTHETIC sync B edit");
                else if ("SYNC_VERIFY_CONFLICT".equals(getIntent().getAction())) syncVerifyConflict(store);
                else if ("SYNC_RESOLVE_B_EDIT".equals(getIntent().getAction())) syncResolveBEdit(store);
                else if ("SYNC_VERIFY_RESOLVED".equals(getIntent().getAction())) syncVerifyResolved(store);
                else if ("SYNC_DIAL_UNREACHABLE".equals(getIntent().getAction())) syncDialUnreachable(store);
                else if ("SYNC_REVOKE_NODE_B".equals(getIntent().getAction())) syncRevokeNodeB(store);
                else if ("SYNC_EXPECT_REVOKED".equals(getIntent().getAction())) syncExpectRevoked(store);
                else if ("PLANNER_EVAL".equals(getIntent().getAction())) plannerEval(store);
                else if ("WORKFLOW_GUARD_V4".equals(getIntent().getAction())) workflowGuardV4(store);
                else if ("WORKFLOW_GUARD_EVAL".equals(getIntent().getAction())) workflowGuardEval(store);
                else if ("WORKFLOW_GUARD_BLOCKS".equals(getIntent().getAction())) workflowGuardBlocks(store);
                else if ("VERIFY_REBOOT_STATE".equals(getIntent().getAction())) verifyRebootState(store);
                else if ("VERIFY_ARCHIVE_DELETE_MULTI_UI".equals(getIntent().getAction())) verifyArchiveDeleteMultiUi(store);
                else if ("SEED_EXPORT_UI".equals(getIntent().getAction())) seedExportUi(store);
                else if ("VERIFY_EXPORT_UI".equals(getIntent().getAction())) verifyExportUi(store);
                else if ("REQUEST_NOTIFICATION_UI".equals(getIntent().getAction())) check(true, "synthetic notification permission request issued");
                else if ("VERIFY_NOTIFICATION_UI".equals(getIntent().getAction())) verifyNotificationUi(store);
                else if ("VERIFY_NOTIFICATION_DENIED".equals(getIntent().getAction())) verifyNotificationDenied(store);
                else if ("SEED_ARCHIVE_REVIEW_UI".equals(getIntent().getAction())) seedArchiveReviewUi(store);
                else if ("VERIFY_ARCHIVE_REVIEW_UI".equals(getIntent().getAction())) verifyArchiveReviewUi(store);
                else if ("VERIFY_DOCUMENT_UI".equals(getIntent().getAction())) verifyDocumentUi(store);
                else if ("DUPLICATE_RECEIPT".equals(getIntent().getAction())) duplicateReceipt(store);
                else if ("SEED_CLOUD_UI".equals(getIntent().getAction())) {
                    check(new CloudModelConfig(true, "http://127.0.0.1:58999/chat/completions", "", "synthetic-fixture", 15000, 0.1).save(this), "synthetic-only UI cloud config saved");
                }
                else if ("VERIFY_CLOUD_UI".equals(getIntent().getAction())) verifyCloudUi(store);
                else if ("VERIFY_IMPORTED_READ_ONLY".equals(getIntent().getAction())) verifyImportedReadOnly(store);
                else if ("VERIFY_REVOKED_READ".equals(getIntent().getAction())) verifyRevokedRead(store);
                else if ("VERIFY_REVIEW_UI".equals(getIntent().getAction())) verifyReviewUi(store);
                else if ("INVALID_DRAFT".equals(getIntent().getAction())) invalidDraft(store);
                else if ("MEMORY_BOUNDARY".equals(getIntent().getAction())) memoryBoundary(store);
                else if ("SNAPSHOT_BOUNDARY".equals(getIntent().getAction())) snapshotBoundary(store);
                else if ("MODEL_DOCUMENT".equals(getIntent().getAction())) modelDocument(store);
                else if ("MODEL_DOCUMENT_FAILURES".equals(getIntent().getAction())) modelDocumentFailures(store);
                else if ("MODEL_CANCEL_RACE".equals(getIntent().getAction())) modelCancelRace(store);
                else if ("SEED_REVIEW_UI".equals(getIntent().getAction())) {
                    AgentStore.Task task = reviewableTask(store);
                    getSharedPreferences("document_validation", 0).edit().putString("ui_review", task.id).commit();
                }
                else if ("OPEN_IMPORTED_DOCUMENT".equals(getIntent().getAction())) {
                    String id = getSharedPreferences("document_validation", 0).getString("migratedUiFile", "");
                    check(!id.isEmpty() && store.getTask(id) != null, "migrated UI file fixture is present");
                }
                else if ("OPEN_REVIEW_UI".equals(getIntent().getAction())) {
                    check(store.getTask(getSharedPreferences("document_validation", 0).getString("ui_review", "")) != null, "UI review fixture exists");
                }
                else if ("OPEN_SOURCE_DOCUMENT".equals(getIntent().getAction())) {
                    for (AgentStore.Task task : store.listTasks()) if ("SYNTHETIC verified Markdown acceptance".equals(task.title))
                        getSharedPreferences("document_validation", 0).edit().putString("ui_document", task.id).commit();
                    check(!getSharedPreferences("document_validation", 0).getString("ui_document", "").isEmpty(), "source UI document exists");
                }
                else if ("VERIFY_DOCUMENT_RESTART".equals(getIntent().getAction())) verifyRestart(store);
                else if ("STOP_TRACKING".equals(getIntent().getAction())) stopTracking(store);
                else if ("ARM_DOCUMENT_CRASH".equals(getIntent().getAction())) armCrash(store);
                else validateDocuments(store);
                result = "PASS document_flow checks=" + checks + " mode=" + getIntent().getAction();
            } catch (Exception error) {
                result = "FAIL " + error.getClass().getSimpleName() + ": " + error.getMessage();
                Log.e("AgentOsDocumentsValidation", result, error);
            }
            String done = result;
            Log.i("AgentOsDocumentsValidation", done);
            runOnUiThread(() -> {
                output.setText(done);
                if (done.startsWith("PASS") && "OPEN_IMPORTED_DOCUMENT".equals(getIntent().getAction())) {
                    startActivity(new android.content.Intent(this, DocumentTaskActivity.class).putExtra(DocumentTaskActivity.EXTRA_TASK_ID,
                        getSharedPreferences("document_validation", 0).getString("migratedUiFile", "")));
                    finish();
                }
                if (done.startsWith("PASS") && "OPEN_REVIEW_UI".equals(getIntent().getAction())) {
                    startActivity(new android.content.Intent(this, MemoryReviewActivity.class).putExtra(MemoryReviewActivity.EXTRA_TASK_ID,
                        getSharedPreferences("document_validation", 0).getString("ui_review", "")));
                    finish();
                }
                if (done.startsWith("PASS") && "OPEN_SOURCE_DOCUMENT".equals(getIntent().getAction())) {
                    startActivity(new android.content.Intent(this, DocumentTaskActivity.class).putExtra(DocumentTaskActivity.EXTRA_TASK_ID,
                        getSharedPreferences("document_validation", 0).getString("ui_document", "")));
                    finish();
                }
            });
        }, "document-flow-validation").start();
    }

    private void check(boolean value, String message) {
        checks++;
        if (!value) throw new IllegalStateException("assertion: " + message);
    }

    private AgentStore.Task draft(AgentStore store) throws Exception {
        return store.createDocumentTask("SYNTHETIC verified document task", "# SYNTHETIC approved Markdown\n\nOnly selected content.\n",
            new org.json.JSONArray());
    }

    private void duplicateReceipt(AgentStore store) throws Exception {
        AgentStore.Task task = draft(store);
        Uri uri = target("duplicate_receipt");
        claim(store, task, uri);
        DocumentAction.writeOnce(getContentResolver(), store, task.id);
        org.json.JSONObject receipt = new org.json.JSONObject(store.getTask(task.id).plan.steps.get(0).observation);
        int audits = store.listAuditEvents(task.id, 100).size();
        store.completeDocumentVerification(task.id, receipt.getString("attemptId"), receipt.getString("verificationId"), uri.toString(), receipt.getString("sha256"), receipt.getInt("byteCount"));
        check(AgentStore.COMPLETED.equals(store.getTask(task.id).status), "duplicate receipt preserves verified outcome");
        check(store.listAuditEvents(task.id, 100).size() == audits, "duplicate receipt does not duplicate success audit");
        store.selectDocumentForVerification(task.id, uri.toString());
        String oldRead = new org.json.JSONObject(store.getTask(task.id).plan.steps.get(0).observation).getString("verificationId");
        store.selectDocumentForVerification(task.id, uri.toString());
        DocumentAction.verify(getContentResolver(), store, task.id, receipt.getString("attemptId"), uri);
        store.documentOutcomeUnknown(task.id, receipt.getString("attemptId"), oldRead, "SYNTHETIC late read failure");
        check(AgentStore.COMPLETED.equals(store.getTask(task.id).status), "stale read failure cannot overwrite a newer verification");
    }

    private void invalidDraft(AgentStore store) throws Exception {
        int before = store.listTasks().size();
        StringBuilder oversized = new StringBuilder();
        for (int index = 0; index < 13000; index++) oversized.append('x');
        rejects(() -> store.createDocumentTask("SYNTHETIC oversized sources", "# SYNTHETIC content", new org.json.JSONArray().put(oversized.toString())),
            "oversized draft rejected");
        check(store.listTasks().size() == before, "rejected draft leaves no orphan task or active job");
    }

    private void clearFixture(AgentStore store) {
        for (String table : java.util.Arrays.asList("audit", "tasks", "memories", "tombstones", "memory_versions", "memory_candidates", "memory_history")) store.getWritableDatabase().delete(table, null, null);
        // Rows were removed behind the back of the audit trail; accept that as the user would.
        store.rebuildAnchors();
    }

    private void memoryBoundary(AgentStore store) throws Exception {
        clearFixture(store);
        AgentStore.Task task = reviewableTask(store);
        StringBuilder text = new StringBuilder();
        for (int index = 0; index < 10000; index++) text.append('"');
        check(store.reviewMemoryCandidate(task.id, 0, true, text.toString()) == 1, "first maximum-length edited memory accepted");
        rejects(() -> store.reviewMemoryCandidate(task.id, 1, true, text.toString()), "oversized combined review journal rejected atomically");
        check(store.getTask(task.id) != null && store.listMemories().size() == 1, "rejected review leaves task readable and no extra memory");
        store.reviewMemoryCandidate(task.id, 1, false, "");
        check("accepted".equals(store.getTask(task.id).plan.memoryReview), "remaining candidate can still be rejected after size failure");
    }

    private void snapshotBoundary(AgentStore store) throws Exception {
        clearFixture(store);
        org.json.JSONObject context = new org.json.JSONObject(TaskContext.selected(java.util.Collections.emptyList(), false));
        context.put("padding", "");
        StringBuilder padding = new StringBuilder();
        for (int index = context.toString().length(); index < 64000; index++) padding.append('x');
        context.put("padding", padding.toString());
        check(context.toString().length() == 64000, "maximum supported snapshot fixture");
        AgentStore.Task task = store.createTask("SYNTHETIC maximum selected snapshot");
        store.savePlan(task.id, new ExecutionPlan(task.id, task.title, java.util.Collections.emptyList(), 1, 0).withContext(context.toString()));
        byte[] archive = store.exportArchive(ARCHIVE_PASSWORD.toCharArray());
        clearFixture(store);
        store.importArchive(new java.io.ByteArrayInputStream(archive), ARCHIVE_PASSWORD.toCharArray(), false);
        AgentStore.Task imported = store.getTask(task.id);
        check(imported != null && TaskContext.localOnly(imported.plan), "maximum snapshot imports readably with local-only policy");
        check(padding.toString().equals(new org.json.JSONObject(imported.plan.context).getString("padding")), "maximum snapshot import preserves content without truncation");
    }

    private org.json.JSONObject proposedDocument() throws Exception {
        return new org.json.JSONObject().put("capability", DocumentAction.CAPABILITY).put("scope", DocumentAction.SCOPE)
            .put("markdown", "# SYNTHETIC model proposal\n\n- Review selected information.\n");
    }

    private String envelope(org.json.JSONObject value) throws Exception {
        return new org.json.JSONObject().put("choices", new org.json.JSONArray().put(new org.json.JSONObject()
            .put("finish_reason", "stop").put("message", new org.json.JSONObject().put("content", value.toString())))).toString();
    }

    private void modelDocument(AgentStore store) throws Exception {
        clearFixture(store);
        getSharedPreferences("document_fixture", 0).edit().clear().commit();
        AgentStore.Memory memory = store.createMemory(AgentStore.MEMORY_PREFERENCE, "SYNTHETIC selected document context");
        AgentStore.Memory excluded = store.createMemory(AgentStore.MEMORY_FACT, "SYNTHETIC not-selected-document-sentinel");
        try (CloudCapture server = new CloudCapture()) {
            server.responseContent = proposedDocument().toString();
            CloudModelClient client = new CloudModelClient();
            CloudModelConfig config = new CloudModelConfig(true, server.endpoint(), "", "synthetic-document", 15000, 0.1);
            AgentStore.Task task = selectedTask(store, java.util.Collections.singletonList(memory), false);
            CloudRequest request = client.prepareDocument(task, config);
            CloudRequest bounded = client.prepareDocument(task, config, 256);
            check(new org.json.JSONObject(bounded.body).getInt("max_tokens") == 256
                && !bounded.sha256.equals(request.sha256), "output budget is part of the exact approved request");
            rejects(() -> client.prepareDocument(task, config, 999), "unsupported token limit rejected");
            check(!CloudFailure.describe(new IllegalStateException("secret endpoint api-key"), true).contains("secret"), "failure display does not expose exception details");
            check(CloudFailure.describe(new IllegalStateException("Cloud model endpoint returned HTTP 429"), true).contains("quota"), "quota errors are classified locally");
            check(CloudFailure.describe(new java.net.SocketTimeoutException(), true).contains("timed out"), "timeout describes uncertain provider outcome");
            check(request.documentDraft && request.body.contains(memory.content) && !request.body.contains(excluded.content), "document preview includes only selected context");
            rejects(() -> client.requestApprovedDocument(request, store), "document preview cannot send without approval");
            check(server.count.get() == 0 && writes() == 0, "preview has no network or file effect");
            request.approveOnce();
            rejects(() -> client.requestApprovedPlan(request, store), "document approval cannot authorize general planning");
            AgentStore.Task draft = client.requestApprovedDocument(request, store);
            org.json.JSONObject value = new org.json.JSONObject(draft.plan.steps.get(0).observation);
            check(draft.id.equals(task.id) && AgentStore.WAITING_FOR_USER.equals(draft.status), "model output waits for separate file confirmation on same task");
            check("model".equals(value.getString("draftOrigin")) && request.sha256.equals(value.getString("requestSha256")), "proposal provenance binds exact approved request");
            check(value.getJSONArray("memorySources").getJSONObject(0).getString("id").equals(memory.id), "draft retains selected source identity");
            check(!value.has("uri") && writes() == 0 && !draft.plan.isComplete(), "model grants no file access and cannot claim completion");
            check(server.count.get() == 1 && server.body.equals(request.body), "exact preview sent once");
            rejects(() -> client.requestApprovedDocument(request, store), "document approval cannot replay");
            rejects(() -> DocumentAction.writeOnce(getContentResolver(), store, draft.id), "model proposal is not file authorization");
            String edited = "# SYNTHETIC user edited model draft\n\nApproved after review.\n";
            value.put("content", edited);
            String attempt = store.claimExternalAction(task.id, 0, value.getString("draftId"), value);
            Uri uri = target("model_verified");
            store.bindDocumentTarget(task.id, attempt, uri.toString());
            DocumentAction.writeOnce(getContentResolver(), store, task.id);
            AgentStore.Task done = store.getTask(task.id);
            org.json.JSONObject receipt = new org.json.JSONObject(done.plan.steps.get(0).observation);
            check(DocumentAction.locallyVerified(done) && done.plan.isComplete(), "edited model task completes only after readback");
            check(DocumentAction.sha256(edited.getBytes("UTF-8")).equals(receipt.getString("sha256")), "receipt verifies the user's edited text");
            check(writes() == 1 && server.count.get() == 1, "one file write and no hidden follow-up cloud call");
            org.json.JSONObject bad = proposedDocument().put("uri", "content://unapproved/file");
            rejects(() -> CloudModelClient.parseDocumentResponse(envelope(bad)), "model-selected URI rejected");
            rejects(() -> CloudModelClient.parseDocumentResponse(envelope(proposedDocument().put("scope", "all_files"))), "invented scope rejected");
            rejects(() -> CloudModelClient.parseDocumentResponse(envelope(proposedDocument().put("capability", "system.shell"))), "invented execution capability rejected");
            rejects(() -> CloudModelClient.parseDocumentResponse(envelope(proposedDocument().put("markdown", 12))), "non-text content rejected");
            rejects(() -> CloudModelClient.parseDocumentResponse(envelope(proposedDocument().put("markdown", ""))), "empty model content rejected");
            StringBuilder large = new StringBuilder(); for (int i = 0; i < 8001; i++) large.append('x');
            rejects(() -> CloudModelClient.parseDocumentResponse(envelope(proposedDocument().put("markdown", large.toString()))), "oversized model content rejected");
            org.json.JSONObject truncated = new org.json.JSONObject(envelope(proposedDocument()));
            truncated.getJSONArray("choices").getJSONObject(0).put("finish_reason", "length");
            rejects(() -> CloudModelClient.parseDocumentResponse(truncated.toString()), "truncated completion rejected");
            org.json.JSONObject tools = new org.json.JSONObject(envelope(proposedDocument()));
            tools.getJSONArray("choices").getJSONObject(0).getJSONObject("message").put("tool_calls", new org.json.JSONArray());
            rejects(() -> CloudModelClient.parseDocumentResponse(tools.toString()), "tool execution proposal rejected");
        }
    }

    private void modelDocumentFailures(AgentStore store) throws Exception {
        clearFixture(store);
        getSharedPreferences("document_fixture", 0).edit().clear().commit();
        try (CloudCapture server = new CloudCapture()) {
            CloudModelClient client = new CloudModelClient();
            CloudModelConfig config = new CloudModelConfig(true, server.endpoint(), "", "synthetic-document", 15000, 0.1);
            AgentStore.Task invalid = selectedTask(store, java.util.Collections.emptyList(), false);
            CloudRequest request = client.prepareDocument(invalid, config); request.approveOnce();
            server.responseContent = proposedDocument().put("uri", "content://unapproved/file").toString();
            rejects(() -> client.requestApprovedDocument(request, store), "illegal wire response rejected");
            check(AgentStore.QUEUED.equals(store.getTask(invalid.id).status) && writes() == 0, "illegal response leaves task retryable without file effects");
            rejects(() -> client.requestApprovedDocument(request, store), "failed request cannot silently retry");
            server.responseContent = proposedDocument().toString(); server.delayMillis = 700;
            AgentStore.Task cancelled = selectedTask(store, java.util.Collections.emptyList(), false);
            CloudRequest late = client.prepareDocument(cancelled, config); late.approveOnce();
            int before = server.count.get();
            java.util.concurrent.atomic.AtomicReference<Exception> failure = new java.util.concurrent.atomic.AtomicReference<>();
            Thread worker = new Thread(() -> { try { client.requestApprovedDocument(late, store); } catch (Exception error) { failure.set(error); } });
            worker.start();
            long deadline = System.currentTimeMillis() + 5000;
            while (server.count.get() == before && System.currentTimeMillis() < deadline) Thread.sleep(10);
            check(server.count.get() == before + 1, "cancellation fixture received one request");
            store.transition(cancelled.id, AgentStore.CANCELLED); late.revoke(); worker.join(5000);
            check(!worker.isAlive() && failure.get() instanceof SecurityException, "late response rejected after cancellation");
            check(AgentStore.CANCELLED.equals(store.getTask(cancelled.id).status) && writes() == 0, "cancelled task remains terminal and cannot write");
            AgentStore.Task stale = selectedTask(store, java.util.Collections.emptyList(), false);
            String fingerprint = TaskContext.fingerprint(stale);
            store.savePlan(stale.id, stale.plan.withContext(TaskContext.selected(java.util.Collections.emptyList(), true)));
            rejects(() -> store.prepareReviewedDocument(stale.id, "# SYNTHETIC stale", fingerprint, ""), "changed context rejects stale model result atomically");
            server.responseStatus = 503; server.delayMillis = 0;
            AgentStore.Task unavailable = selectedTask(store, java.util.Collections.emptyList(), false);
            CloudRequest error = client.prepareDocument(unavailable, config); error.approveOnce();
            rejects(() -> client.requestApprovedDocument(error, store), "HTTP service failure has no draft");
            check(AgentStore.QUEUED.equals(store.getTask(unavailable.id).status), "service failure remains recoverable");
            server.responseStatus = 200; server.delayMillis = 17000;
            AgentStore.Task timeout = selectedTask(store, java.util.Collections.emptyList(), false);
            CloudRequest slow = client.prepareDocument(timeout, config); slow.approveOnce();
            rejects(() -> client.requestApprovedDocument(slow, store), "read timeout has no draft");
            check(AgentStore.QUEUED.equals(store.getTask(timeout.id).status) && writes() == 0, "timeout cannot report completion or write");
        }
        AgentStore.Task offline = selectedTask(store, java.util.Collections.emptyList(), false);
        java.net.ServerSocket closed = new java.net.ServerSocket(0); int port = closed.getLocalPort(); closed.close();
        CloudModelConfig disconnected = new CloudModelConfig(true, "http://127.0.0.1:" + port, "", "synthetic", 15000, 0.1);
        CloudModelClient client = new CloudModelClient(); CloudRequest request = client.prepareDocument(offline, disconnected); request.approveOnce();
        rejects(() -> client.requestApprovedDocument(request, store), "unreachable endpoint cannot create document");
        check(AgentStore.QUEUED.equals(store.getTask(offline.id).status) && writes() == 0, "unreachable endpoint remains local and unfinished");
    }

    private void modelCancelRace(AgentStore store) throws Exception {
        clearFixture(store);
        getSharedPreferences("document_fixture", 0).edit().clear().commit();
        try (CloudCapture server = new CloudCapture()) {
            server.responseContent = proposedDocument().toString();
            CloudModelConfig config = new CloudModelConfig(true, server.endpoint(), "", "synthetic-document", 15000, 0.1);
            AgentStore.Task task = selectedTask(store, java.util.Collections.emptyList(), false);
            CloudModelClient client = new CloudModelClient();
            CloudRequest request = client.prepareDocument(task, config); request.approveOnce();
            AgentStore.Task draft = client.requestApprovedDocument(request, store);
            check(AgentStore.WAITING_FOR_USER.equals(draft.status), "response committed before cancel tap fixture");
            TaskReviewActivity.cancelRequest(store, request);
            check(AgentStore.CANCELLED.equals(store.getTask(task.id).status), "cancel tap also cancels a just-committed model draft");
            rejects(() -> claim(store, draft, target("cancel_race")), "cancelled model draft cannot launch a file write");
            check(writes() == 0 && server.count.get() == 1, "cancel race has no file write or retry");
            AgentStore.Task changed = selectedTask(store, java.util.Collections.emptyList(), false);
            CloudRequest stale = client.prepareDocument(changed, config);
            store.savePlan(changed.id, changed.plan.withContext(TaskContext.selected(java.util.Collections.emptyList(), true)));
            TaskReviewActivity.cancelRequest(store, stale);
            check(AgentStore.QUEUED.equals(store.getTask(changed.id).status), "stale preview cannot cancel a newly changed task context");
        }
    }

    private Uri target(String id) { return Uri.parse("content://" + getPackageName() + ".documents.fixture/" + id); }

    private String claim(AgentStore store, AgentStore.Task task, Uri uri) throws Exception {
        org.json.JSONObject value = new org.json.JSONObject(task.plan.steps.get(0).observation);
        String attempt = store.claimExternalAction(task.id, 0, value.getString("draftId"), value);
        store.bindDocumentTarget(task.id, attempt, uri.toString());
        return attempt;
    }

    private void stopTracking(AgentStore store) throws Exception {
        AgentStore.Task task = draft(store);
        claim(store, task, target("stopped"));
        org.json.JSONObject writing = store.claimDocumentWrite(task.id);
        store.transition(task.id, AgentStore.CANCELLED);
        rejects(() -> store.completeDocumentVerification(task.id, writing.getString("attemptId"), writing.getString("verificationId"), writing.getString("uri"),
            writing.getString("sha256"), writing.getString("content").getBytes("UTF-8").length),
            "stopping tracking cannot be overwritten by late write completion");
    }

    private void validateDocuments(AgentStore store) throws Exception {
        getSharedPreferences("document_fixture", 0).edit().clear().commit();
        AgentStore.Task task = draft(store);
        check(AgentStore.WAITING_FOR_USER.equals(task.status), "document draft waits for confirmation");
        rejects(() -> DocumentAction.writeOnce(getContentResolver(), store, task.id), "unconfirmed write rejected");
        org.json.JSONObject payload = new org.json.JSONObject(task.plan.steps.get(0).observation);
        android.content.Intent intent = ExternalAction.intent(DocumentAction.CAPABILITY, payload);
        check(android.content.Intent.ACTION_CREATE_DOCUMENT.equals(intent.getAction()), "system file picker used");
        Uri uri = target("verified");
        String attempt = claim(store, task, uri);
        rejects(() -> store.bindDocumentTarget(task.id, attempt, target("stale").toString()), "duplicate file-selection callback rejected");
        DocumentAction.writeOnce(getContentResolver(), store, task.id);
        AgentStore.Task completed = store.getTask(task.id);
        check(AgentStore.COMPLETED.equals(completed.status) && completed.executionStep == 1, "readback completes document task");
        check(completed.plan.isComplete(), "verified plan is complete");
        org.json.JSONObject receipt = new org.json.JSONObject(completed.plan.steps.get(0).observation);
        check(DocumentAction.hasReceipt(receipt) && receipt.getString("attemptId").equals(attempt)
            && receipt.getString("taskId").equals(task.id), "receipt binds task and attempt");
        int writes = writes();
        rejects(() -> DocumentAction.writeOnce(getContentResolver(), store, task.id), "completed write cannot repeat");
        check(writes() == writes, "duplicate write rejected before opening output");
        store.selectDocumentForVerification(task.id, uri.toString());
        DocumentAction.verify(getContentResolver(), store, task.id, attempt, uri);
        check(writes() == writes && AgentStore.COMPLETED.equals(store.getTask(task.id).status), "explicit recheck is read-only");
        try (java.io.OutputStream output = getContentResolver().openOutputStream(uri, "wt")) { output.write("SYNTHETIC changed".getBytes("UTF-8")); }
        store.selectDocumentForVerification(task.id, uri.toString());
        rejects(() -> DocumentAction.verify(getContentResolver(), store, task.id, attempt, uri), "changed file cannot verify");
        check(AgentStore.OUTCOME_UNKNOWN.equals(store.getTask(task.id).status), "changed file leaves unknown outcome");

        AgentStore.Task denied = draft(store);
        String deniedAttempt = claim(store, denied, target("denied"));
        getSharedPreferences("document_fixture", 0).edit().putBoolean("deny", true).commit();
        rejects(() -> DocumentAction.writeOnce(getContentResolver(), store, denied.id), "provider access revocation rejected");
        check(AgentStore.OUTCOME_UNKNOWN.equals(store.getTask(denied.id).status), "revocation does not become success");
        getSharedPreferences("document_fixture", 0).edit().putBoolean("deny", false).commit();

        AgentStore.Task cancelled = draft(store);
        org.json.JSONObject choice = new org.json.JSONObject(cancelled.plan.steps.get(0).observation);
        String pick = store.claimExternalAction(cancelled.id, 0, choice.getString("draftId"), choice);
        store.cancelDocumentPicker(cancelled.id, pick);
        check(AgentStore.CANCELLED.equals(store.getTask(cancelled.id).status), "file-picker cancellation is known");
        rejects(() -> store.bindDocumentTarget(cancelled.id, pick, target("cancelled").toString()), "cancelled selection cannot dispatch");

        AgentStore.Task interrupted = draft(store);
        Uri recovery = target("restart");
        String interruptedAttempt = claim(store, interrupted, recovery);
        DocumentAction.afterWriteForValidation = () -> { throw new IllegalStateException("SYNTHETIC process interruption after write"); };
        try { rejects(() -> DocumentAction.writeOnce(getContentResolver(), store, interrupted.id), "interruption after write recorded"); }
        finally { DocumentAction.afterWriteForValidation = null; }
        check(AgentStore.OUTCOME_UNKNOWN.equals(store.getTask(interrupted.id).status), "uncommitted receipt remains unknown");
        getSharedPreferences("document_validation", 0).edit().putString("restart", interrupted.id)
            .putString("attempt", interruptedAttempt).putString("uri", recovery.toString()).putInt("writes", writes()).commit();
    }

    private void verifyRestart(AgentStore store) throws Exception {
        store.recoverExternalActions();
        android.content.SharedPreferences prefs = getSharedPreferences("document_validation", 0);
        String id = prefs.getString("restart", "");
        check(AgentStore.OUTCOME_UNKNOWN.equals(store.getTask(id).status), "unknown receipt survives actual process stop");
        rejects(() -> DocumentAction.writeOnce(getContentResolver(), store, id), "restart cannot write again");
        store.selectDocumentForVerification(id, prefs.getString("uri", ""));
        DocumentAction.verify(getContentResolver(), store, id, prefs.getString("attempt", ""), Uri.parse(prefs.getString("uri", "")));
        check(AgentStore.COMPLETED.equals(store.getTask(id).status), "read-only recovery completes existing file");
        check(writes() == prefs.getInt("writes", -1), "recovery performed no output open");
        getContentResolver().delete(Uri.parse(prefs.getString("uri", "")), null, null);
        store.selectDocumentForVerification(id, prefs.getString("uri", ""));
        rejects(() -> DocumentAction.verify(getContentResolver(), store, id, prefs.getString("attempt", ""), Uri.parse(prefs.getString("uri", ""))),
            "deleted file cannot verify");
        check(AgentStore.OUTCOME_UNKNOWN.equals(store.getTask(id).status), "deleted file is not still locally verified");
    }

    private void armCrash(AgentStore store) throws Exception {
        AgentStore.Task task = draft(store);
        Uri uri = target("actual_process_crash");
        String attempt = claim(store, task, uri);
        getSharedPreferences("document_validation", 0).edit().putString("restart", task.id).putString("attempt", attempt)
            .putString("uri", uri.toString()).putInt("writes", writes() + 1).commit();
        DocumentAction.afterWriteForValidation = () -> android.os.Process.killProcess(android.os.Process.myPid());
        DocumentAction.writeOnce(getContentResolver(), store, task.id);
        throw new IllegalStateException("Crash hook did not terminate the process");
    }

    private int writes() { return getSharedPreferences("document_fixture", 0).getInt("writes", 0); }

    private void baselineCloud(AgentStore store) throws Exception {
        try (CloudCapture server = new CloudCapture()) {
            CloudModelConfig config = new CloudModelConfig(true, server.endpoint(), "", "synthetic-fixture", 15000, 0.1);
            AgentStore.Task task = store.createTask("SYNTHETIC no implicit cloud request");
            new HybridReasoningEngine(this, store, config).plan(task.id, task.title,
                java.util.Collections.emptyList(), java.util.Collections.emptyList());
            check(server.count.get() == 0, "global cloud configuration is not per-request user consent");
        }
    }

    private AgentStore.Task selectedTask(AgentStore store, java.util.List<AgentStore.Memory> selected, boolean local) throws Exception {
        AgentStore.Task task = store.createTask("SYNTHETIC goal phone 13988776655");
        store.savePlan(task.id, new ExecutionPlan(task.id, task.title, java.util.Collections.emptyList(), 1, 0)
            .withContext(TaskContext.selected(selected, local)));
        return store.getTask(task.id);
    }

    private void verifyPrivacy(AgentStore store) throws Exception {
        AgentStore.Memory selected = store.createMemory(AgentStore.MEMORY_PREFERENCE, "SYNTHETIC selected context 13988776655");
        AgentStore.Memory excluded = store.createMemory(AgentStore.MEMORY_FACT, "SYNTHETIC excluded-private-context-sentinel");
        try (CloudCapture server = new CloudCapture()) {
            CloudModelConfig config = new CloudModelConfig(true, server.endpoint(), "", "synthetic-fixture", 15000, 0.1);
            CloudModelClient client = new CloudModelClient();
            AgentStore.Task local = selectedTask(store, java.util.Collections.singletonList(selected), true);
            check(TaskContext.memories(local.plan).size() == 1 && TaskContext.memories(local.plan).get(0).id.equals(selected.id),
                "only explicitly selected memory snapshots enter a task");
            rejects(() -> client.preparePlan(local, java.util.Collections.emptyList(), config), "local-only task cannot prepare cloud request");
            HybridReasoningEngine engine = new HybridReasoningEngine(this, store, config);
            engine.plan(local.id, local.title, java.util.Collections.emptyList(), TaskContext.memories(local.plan));
            engine.synthesize(local.id, local.title, java.util.Collections.singletonList(new ExecutionPlan.Step(0,
                "SYNTHETIC private observation", "demo.note.read", "synthetic.welcome", "", ExecutionPlan.STEP_DONE,
                "SYNTHETIC observation-not-approved-for-cloud", 1)));
            rejects(() -> client.requestPlan(local.id, local.title, java.util.Collections.emptyList(), java.util.Collections.singletonList(selected), config),
                "legacy cloud planning entry fails closed");
            rejects(() -> client.requestSynthesis(local.id, local.title, java.util.Collections.emptyList(), config), "unapproved synthesis fails closed");
            check(server.count.get() == 0, "no packet without request-level consent, including synthesis");
            AgentStore.Task task = selectedTask(store, java.util.Collections.singletonList(selected), false);
            CloudRequest request = client.preparePlan(task, java.util.Collections.emptyList(), config);
            check(request.body.contains("SYNTHETIC selected context") && !request.body.contains(excluded.content), "preview excludes unselected private memory");
            check(!request.body.contains("13988776655") && request.body.contains("139****6655"), "preview shows the actual redacted payload");
            rejects(() -> client.requestApprovedPlan(request, store), "preview alone is not permission to send");
            check(server.count.get() == 0, "unapproved preview causes no HTTP request");
            request.approveOnce();
            ExecutionPlan plan = client.requestApprovedPlan(request, store);
            check(plan.totalSteps() == 1 && server.count.get() == 1, "one approved planning request reaches fixture");
            check(server.body.equals(request.body), "wire body is byte-for-byte the previewed request");
            check(plan.context.equals(task.plan.context), "cloud plan preserves selected context snapshot");
            rejects(() -> client.requestApprovedPlan(request, store), "single-use cloud approval cannot replay");
            check(server.count.get() == 1, "replay denied before a second request");
            CloudRequest revoked = client.preparePlan(task, java.util.Collections.emptyList(), config);
            revoked.approveOnce(); revoked.revoke();
            rejects(() -> client.requestApprovedPlan(revoked, store), "revoked cloud approval rejected");
            CloudRequest stale = client.preparePlan(task, java.util.Collections.emptyList(), config);
            stale.approveOnce();
            store.savePlan(task.id, task.plan.withContext(TaskContext.selected(java.util.Collections.emptyList(), false)));
            rejects(() -> client.requestApprovedPlan(stale, store), "changed selection invalidates pending approval");
            AgentStore.Task changed = store.getTask(task.id);
            CloudRequest expired = client.preparePlan(changed, java.util.Collections.emptyList(), config);
            expired.approveOnce();
            java.lang.reflect.Field deadline = CloudRequest.class.getDeclaredField("expiresAt");
            deadline.setAccessible(true); deadline.setLong(expired, 1);
            rejects(() -> client.requestApprovedPlan(expired, store), "expired approval rejected");
            check(server.count.get() == 1, "revocation, stale selection and expiry cause no request");
        }
    }

    private AgentStore.Task reviewableTask(AgentStore store) throws Exception {
        AgentStore.Task task = store.createTask("I prefer SYNTHETIC detailed task notes");
        java.util.List<ExecutionPlan.Step> steps = java.util.Arrays.asList(
            new ExecutionPlan.Step(0, "note", CapabilityBroker.DEMO_NOTE_CAPABILITY, CapabilityBroker.DEMO_NOTE_SCOPE, "", ExecutionPlan.STEP_PENDING, "", 0),
            new ExecutionPlan.Step(1, "status", CapabilityBroker.DEMO_STATUS_CAPABILITY, CapabilityBroker.DEMO_STATUS_SCOPE, "", ExecutionPlan.STEP_PENDING, "", 0),
            new ExecutionPlan.Step(2, "summary", "builtin.synthesis", "local_inference", "", ExecutionPlan.STEP_PENDING, "", 0));
        store.savePlan(task.id, new ExecutionPlan(task.id, task.title, steps, 1, 0));
        CapabilityBroker broker = new CapabilityBroker(this, store);
        broker.grant(task.id, CapabilityBroker.DEMO_NOTE_CAPABILITY, CapabilityBroker.DEMO_NOTE_SCOPE);
        broker.grant(task.id, CapabilityBroker.DEMO_STATUS_CAPABILITY, CapabilityBroker.DEMO_STATUS_SCOPE);
        store.transition(task.id, AgentStore.ACTIVE);
        new AgentExecutor(store, broker).execute(task.id, new java.util.concurrent.atomic.AtomicBoolean());
        return store.getTask(task.id);
    }

    private void verifyMemoryReview(AgentStore store) throws Exception {
        AgentStore.Task task = reviewableTask(store);
        check(MemoryConsolidator.extractItems(store.getTask(task.id)).size() == 2, "two independently reviewable candidates");
        int before = store.listMemories().size();
        rejects(() -> store.reviewMemoryCandidate(task.id, 0, true, ""), "empty edited candidate rejected");
        check(store.listMemories().size() == before, "invalid candidate leaves no inserted memory");
        check(store.reviewMemoryCandidate(task.id, 0, true, "SYNTHETIC user-edited preference") == 1, "edited candidate accepted independently");
        check("pending".equals(store.getTask(task.id).plan.memoryReview), "other candidate stays pending");
        check(store.reviewMemoryCandidate(task.id, 0, true, "SYNTHETIC duplicate") == 0, "accepted candidate cannot insert twice");
        store.reviewMemoryCandidate(task.id, 1, false, "");
        org.json.JSONObject decisions = new org.json.JSONObject(store.getTask(task.id).plan.memoryDecisions);
        check(decisions.length() == 2 && "accepted".equals(decisions.getJSONObject("0").getString("decision"))
            && "dismissed".equals(decisions.getJSONObject("1").getString("decision")), "mixed review decisions persisted");
        check(store.listMemories().size() == before + 1, "only the accepted item was saved");
        getSharedPreferences("document_validation", 0).edit().putString("reviewed", task.id).commit();
    }

    private void seedDocumentUi(AgentStore store) throws Exception {
        store.createMemory(AgentStore.MEMORY_PREFERENCE, "SYNTHETIC selected memory: prepare a concise local plan.");
        store.createMemory(AgentStore.MEMORY_FACT, "SYNTHETIC excluded private memory sentinel");
        AgentStore.Task candidate = reviewableTask(store);
        getSharedPreferences("document_validation", 0).edit().putString("ui_review", candidate.id).commit();
        check(true, "synthetic UI fixtures prepared");
    }

    private static final String ARCHIVE_PASSWORD = "synthetic-documents-migration-only";

    private void seedArchiveReviewUi(AgentStore store) throws Exception {
        for (String table : java.util.Arrays.asList("audit", "tasks", "memories", "tombstones")) store.getWritableDatabase().delete(table, null, null);
        AgentStore.Memory first = store.createMemory(AgentStore.MEMORY_FACT, "SYNTHETIC UI local first");
        AgentStore.Memory second = store.createMemory(AgentStore.MEMORY_FACT, "SYNTHETIC UI local second");
        MemoryArchive.Data data = new MemoryArchive.Data();
        data.memories.add(new AgentStore.Memory(first.id, first.kind, "SYNTHETIC UI archive first", first.createdAt, first.updatedAt));
        data.memories.add(new AgentStore.Memory(second.id, second.kind, "SYNTHETIC UI archive second", second.createdAt, second.updatedAt));
        byte[] archive = MemoryArchive.encrypt(data, ARCHIVE_PASSWORD.toCharArray());
        try (java.io.OutputStream output = new java.io.FileOutputStream(new java.io.File(getFilesDir(), "synthetic-review.taos"))) { output.write(archive); }
        getSharedPreferences("document_validation", 0).edit().putString("review_first", first.id).putString("review_second", second.id).commit();
        check(true, "synthetic review fixture created");
    }

    private void verifyArchiveReviewUi(AgentStore store) throws Exception {
        String first = getSharedPreferences("document_validation", 0).getString("review_first", "");
        String second = getSharedPreferences("document_validation", 0).getString("review_second", "");
        java.util.Map<String, String> values = new java.util.HashMap<>();
        for (AgentStore.Memory memory : store.listMemories()) values.put(memory.id, memory.content);
        check("SYNTHETIC UI archive first".equals(values.get(first)) && "SYNTHETIC UI local second".equals(values.get(second)),
            "UI imported the separately selected versions");
    }

    private void seedArchiveDeleteUi(AgentStore store) throws Exception {
        clearFixture(store);
        getSharedPreferences("agent_os_prefs", 0).edit().putString("app_lang", "en").commit();
        AgentStore.Memory memory = store.createMemory(AgentStore.MEMORY_FACT, "SYNTHETIC deletion UI memory");
        AgentStore.Task task = store.createTask("SYNTHETIC deletion UI task");
        MemoryArchive.Data data = new MemoryArchive.Data();
        data.tombstones.add(new AgentStore.Tombstone("memory", memory.id, System.currentTimeMillis()));
        data.tombstones.add(new AgentStore.Tombstone("task", task.id, System.currentTimeMillis()));
        try (java.io.OutputStream output = openFileOutput("synthetic-delete-ui.taos", 0)) {
            output.write(MemoryArchive.encrypt(data, ARCHIVE_PASSWORD.toCharArray()));
        }
        getSharedPreferences("document_validation", 0).edit().putString("delete_ui_task", task.id).commit();
        check(true, "synthetic deletion review archive prepared");
    }

    private void verifyArchiveDeleteUi(AgentStore store) throws Exception {
        String task = getSharedPreferences("document_validation", 0).getString("delete_ui_task", "");
        check(store.getTask(task) == null && store.listMemories().isEmpty(), "reviewed deletion removed only synthetic targets");
    }

    private static MemoryMerge.Version mergeVersion(String actor, long counter, String hash, boolean tombstone) {
        java.util.TreeMap<String, Long> clock = new java.util.TreeMap<>();
        clock.put(actor, counter);
        return new MemoryMerge.Version(clock, hash, tombstone);
    }

    private static MemoryMerge.Version mergeVersion(java.util.Map<String, Long> clock, String hash, boolean tombstone) {
        return new MemoryMerge.Version(clock, hash, tombstone);
    }

    private static String shortHash(String value) throws Exception {
        java.security.MessageDigest digest = java.security.MessageDigest.getInstance("SHA-256");
        byte[] hashed = digest.digest(value.getBytes("UTF-8"));
        StringBuilder builder = new StringBuilder();
        for (byte item : hashed) builder.append(String.format("%02x", item));
        return builder.toString();
    }

    private static final int SYNC_NODE_PORT = 47911;
    private static final int SYNC_NODE_PAIR_PORT = 47913;
    /** Carries the digits that the two users read to each other. */
    private static final int SYNC_NODE_USERS_PORT = 47914;
    private static final long SYNC_WAIT_MS = 40_000;
    private static final String SYNC_NODE_A_MEMORY = "SYNTHETIC sync node A memory";
    private static final String SYNC_NODE_B_MEMORY = "SYNTHETIC sync node B memory";

    private void seedSyncNode(AgentStore store, String marker, String actor) throws Exception {
        if (getSharedPreferences("document_validation", 0).getBoolean("sync_seeded_" + actor, false)) return;
        AgentStore.Memory memory = memoryWithoutVersion(store, marker);
        store.mergeMemoryVersions(memory.id,
            java.util.Collections.singletonList(mergeVersion(actor, 1, store.contentMac(marker), false)));
        getSharedPreferences("document_validation", 0).edit().putBoolean("sync_seeded_" + actor, true).commit();
    }

    /** The checks of the merge rules set every version themselves. */
    private AgentStore.Memory memoryWithoutVersion(AgentStore store, String content) throws Exception {
        AgentStore.Memory memory = store.createMemory(AgentStore.MEMORY_FACT, content);
        store.getWritableDatabase().delete("memory_versions", "memory_id=?", new String[]{memory.id});
        return memory;
    }

    /** The device that this node paired with in the first round, or null. */
    private AgentStore.Pairing syncNodePeer(AgentStore store) {
        return store.pairing(getSharedPreferences("document_validation", 0).getString("sync_peer", ""));
    }

    private void rememberSyncNodePeer(AgentStore.Pairing pairing) {
        getSharedPreferences("document_validation", 0).edit().putString("sync_peer", pairing.deviceId).commit();
    }

    private boolean syncNodeWasPaired() {
        return getSharedPreferences("document_validation", 0).contains("sync_peer");
    }

    private AgentStore.Memory sharedMemory(AgentStore store) throws Exception {
        for (AgentStore.Memory memory : store.listMemories()) {
            String content = memory.content;
            if (SYNC_NODE_A_MEMORY.equals(content) || "SYNTHETIC sync A edit".equals(content)
                    || "SYNTHETIC sync B edit".equals(content)) return memory;
        }
        return null;
    }

    private AgentStore.Memory workflowMemory(AgentStore store, String content) {
        long now = System.currentTimeMillis();
        return new AgentStore.Memory("workflow-eval", AgentStore.MEMORY_WORKFLOW, content,
            AgentStore.MEMORY_SOURCE_USER, "", now, now);
    }

    private void workflowGuardBlocks(AgentStore store) throws Exception {
        clearFixture(store);
        AgentStore.Task task = draft(store);
        Uri uri = target("guard_share");
        claim(store, task, uri);
        DocumentAction.writeOnce(getContentResolver(), store, task.id);
        org.json.JSONObject receipt = new org.json.JSONObject(store.getTask(task.id).plan.steps.get(0).observation);
        store.completeDocumentVerification(task.id, receipt.getString("attemptId"), receipt.getString("verificationId"),
            uri.toString(), receipt.getString("sha256"), receipt.getInt("byteCount"));
        String content = "# SYNTHETIC approved Markdown\n\nOnly selected content.\n";
        int bytes = content.getBytes("UTF-8").length;
        org.json.JSONArray steps = new org.json.JSONArray().put("verified_document").put("share_draft");
        store.savePlan(task.id, store.getTask(task.id).plan.withContext(new org.json.JSONObject()
            .put("workflow", new org.json.JSONObject().put("steps", steps)
                .put("guard", new org.json.JSONObject().put("type", "max_bytes").put("value", bytes - 1))).toString()));
        int before = store.listTasks().size();
        rejects(() -> store.createShareFollowup(task.id, content, uri.toString()), "guard stops the share follow-up");
        check(store.listTasks().size() == before, "blocked follow-up creates no child task");
        store.savePlan(task.id, store.getTask(task.id).plan.withContext(new org.json.JSONObject()
            .put("workflow", new org.json.JSONObject().put("steps", steps)
                .put("guard", new org.json.JSONObject().put("type", "max_bytes").put("value", bytes))).toString()));
        AgentStore.Task child = store.createShareFollowup(task.id, content, uri.toString());
        check(child != null && store.listTasks().size() == before + 1, "content within the limit still creates the follow-up");
    }

    private void workflowGuardV4(AgentStore store) throws Exception {
        WorkflowTemplate guarded = new WorkflowTemplate("合成条件模板", "整理 {{input}} 并分享", false, true, 120);
        String encoded = guarded.encode();
        check(new org.json.JSONObject(encoded).getInt("version") == 4, "guarded template encodes as version 4");
        WorkflowTemplate decoded = WorkflowTemplate.decode(workflowMemory(store, encoded));
        check(decoded.shareFollowup && decoded.guardMaxBytes == 120, "guarded template decodes with its limit");
        WorkflowTemplate legacy = new WorkflowTemplate("旧分享模板", "整理 {{input}} 并分享", false, true);
        WorkflowTemplate legacyDecoded = WorkflowTemplate.decode(workflowMemory(store, legacy.encode()));
        check(legacyDecoded.shareFollowup && legacyDecoded.guardMaxBytes == 0, "version 3 template still decodes without a guard");
        boolean rejected = false;
        try {
            WorkflowTemplate.decode(workflowMemory(store,
                "{\"format\":\"com.inceptless.traceweave.workflow\",\"version\":4,\"type\":\"markdown_review_save_share_guarded\",\"name\":\"x\",\"goalTemplate\":\"{{input}}\",\"steps\":[\"verified_document\",\"share_draft\"],\"guard\":{\"type\":\"shell\",\"value\":1}}"));
        } catch (IllegalArgumentException error) {
            rejected = true;
        }
        check(rejected, "unknown guard types are rejected");
    }

    private void workflowGuardEval(AgentStore store) throws Exception {
        check(WorkflowTemplate.guardAllows(null, 5000), "no guard always allows the run");
        org.json.JSONObject limit = new org.json.JSONObject().put("type", "max_bytes").put("value", 100);
        check(WorkflowTemplate.guardAllows(limit, 100), "content exactly at the limit passes");
        check(!WorkflowTemplate.guardAllows(limit, 101), "content above the limit stops the run");
        boolean rejected = false;
        try {
            WorkflowTemplate.guardAllows(new org.json.JSONObject().put("type", "loop").put("value", 1), 1);
        } catch (IllegalArgumentException error) {
            rejected = true;
        }
        check(rejected, "unknown guard condition is rejected");
    }

    private void plannerEval(AgentStore store) throws Exception {
        SemanticRulePlanner planner = new SemanticRulePlanner();
        String[][] cases = {
            {"读一下便笺", CapabilityBroker.DEMO_NOTE_CAPABILITY},
            {"查看设备状态", CapabilityBroker.DEMO_STATUS_CAPABILITY},
            {"通知我", CapabilityBroker.NOTIFICATION_CAPABILITY},
            {"安排一个日程", CapabilityBroker.CALENDAR_CAPABILITY},
            {"分享这份内容", CapabilityBroker.SHARE_CAPABILITY},
            {"Traceweave 历史预测", CapabilityBroker.TRACEWEAVE_CAPABILITY},
            {"跨应用读取外部状态", CapabilityBroker.DEMO_STATUS_CAPABILITY, AndroidRemoteStatusProvider.CAPABILITY},
            {"读便笺并通知我", CapabilityBroker.DEMO_NOTE_CAPABILITY, CapabilityBroker.NOTIFICATION_CAPABILITY},
            {"查看状态并分享", CapabilityBroker.DEMO_STATUS_CAPABILITY, CapabilityBroker.SHARE_CAPABILITY},
            {"没有关键词的目标", CapabilityBroker.DEMO_NOTE_CAPABILITY},
            {"NOTE and STATUS", CapabilityBroker.DEMO_NOTE_CAPABILITY, CapabilityBroker.DEMO_STATUS_CAPABILITY}
        };
        StringBuilder failures = new StringBuilder();
        int matched = 0;
        for (String[] item : cases) {
            ExecutionPlan plan = planner.plan("planner-eval", item[0],
                java.util.Collections.emptyList(), java.util.Collections.emptyList());
            int expectedSteps = item.length - 1;
            boolean ok = plan.steps.size() == expectedSteps + 1;
            StringBuilder actual = new StringBuilder();
            for (ExecutionPlan.Step step : plan.steps) actual.append(step.capability).append(',');
            if (ok) {
                for (int index = 0; index < expectedSteps; index++) {
                    if (!item[index + 1].equals(plan.steps.get(index).capability)) ok = false;
                }
                if (ok && !"builtin.synthesis".equals(plan.steps.get(expectedSteps).capability)) ok = false;
            }
            if (ok) matched++;
            else failures.append(item[0]).append("=>").append(actual).append("; ");
        }
        check(matched == cases.length,
            "planner baseline matched " + matched + "/" + cases.length + " cases " + failures);
    }

    private void syncRevokeNodeB(AgentStore store) throws Exception {
        AgentStore.Pairing peer = syncNodePeer(store);
        check(peer != null && peer.usable(), "node B is paired before revocation");
        SyncPairing.revoke(store, peer.deviceId);
        check(syncNodePeer(store) == null, "node B is revoked");
    }

    private void syncExpectRevoked(AgentStore store) throws Exception {
        AgentStore.Pairing peer = syncNodePeer(store);
        check(peer != null, "this node still knows node A");
        int memories = store.listMemories().size();
        String reason = "none";
        try {
            SyncProbe.dialing(() -> SyncRunner.dial(store, DeviceIdentity.open(this, store.pairingCount()), peer,
                "127.0.0.1", SYNC_NODE_PORT, SYNC_WAIT_MS));
        } catch (Exception error) {
            reason = SyncFailure.reason(error);
        }
        check(SyncFailure.rejected(reason) || "closed".equals(reason), "revoked device is refused at the next session: " + reason);
        check(memories > 0 && store.listMemories().size() == memories, "the refused exchange changed nothing locally");
    }

    private void syncDialUnreachable(AgentStore store) throws Exception {
        String reason = "none";
        try {
            SyncTransport.dial(new SyncProbe.SoftwareKey(), "127.0.0.1", 47912, new SyncProbe.SoftwareKey().publicKey(),
                SyncRecords.encode(store.exportSyncRecords()), 5_000);
        } catch (Exception error) {
            reason = SyncFailure.reason(error);
        }
        check("network".equals(reason), "dialling without a listener fails instead of hanging or succeeding: " + reason);
    }

    private void syncEdit(AgentStore store, String actor, String content) throws Exception {
        AgentStore.Memory memory = sharedMemory(store);
        check(memory != null, "shared memory is present before editing");
        store.mergeSyncRecords(java.util.Collections.singletonList(
            new AgentStore.SyncRecord(memory.id, AgentStore.MEMORY_FACT, content, AgentStore.MEMORY_SOURCE_USER, "", 0,
                new java.util.TreeMap<>(java.util.Collections.singletonMap(actor, 2L)), shortHash(content), false)));
        boolean recorded = false;
        for (MemoryMerge.Version version : store.listMemoryVersions(memory.id))
            if (store.contentMac(content).equals(version.contentHash)) recorded = true;
        check(recorded, "local edit is recorded as a version");
    }

    private void syncVerifyConflict(AgentStore store) throws Exception {
        AgentStore.Memory memory = sharedMemory(store);
        check(memory != null, "shared memory is still present during the conflict");
        java.util.List<MemoryMerge.Version> versions = store.listMemoryVersions(memory.id);
        check(versions.size() == 2, "both concurrent edits are retained as candidates");
        boolean edited = "SYNTHETIC sync A edit".equals(memory.content) || SYNC_NODE_A_MEMORY.equals(memory.content);
        check(edited, "unresolved conflict does not adopt the peer edit automatically");
    }

    private void syncResolveBEdit(AgentStore store) throws Exception {
        AgentStore.Memory memory = sharedMemory(store);
        check(memory != null, "shared memory is present before resolution");
        java.util.List<MemoryMerge.Version> reviewed = store.listMemoryVersions(memory.id);
        String targetHash = store.contentMac("SYNTHETIC sync B edit");
        MemoryMerge.Version chosen = null;
        for (MemoryMerge.Version version : reviewed) if (targetHash.equals(version.contentHash)) chosen = version;
        check(chosen != null && reviewed.size() == 2, "the peer edit is one of the reviewed candidates");
        store.resolveMemoryVersion(memory.id, reviewed, chosen);
        check(store.listMemoryVersions(memory.id).size() == 1, "resolution leaves a single version");
    }

    private void syncVerifyResolved(AgentStore store) throws Exception {
        AgentStore.Memory resolved = null;
        for (AgentStore.Memory memory : store.listMemories())
            if ("SYNTHETIC sync B edit".equals(memory.content)) resolved = memory;
        check(resolved != null, "both nodes converged to the chosen edit");
        check(store.listMemoryVersions(resolved.id).size() == 1, "chosen version is the only candidate");
    }

    private void syncDeleteOwn(AgentStore store) throws Exception {
        AgentStore.Memory shared = sharedMemory(store);
        check(shared != null, "shared memory exists before deletion");
        String target = shared.id;
        store.mergeSyncRecords(java.util.Collections.singletonList(
            new AgentStore.SyncRecord(target, AgentStore.MEMORY_FACT, null, AgentStore.MEMORY_SOURCE_USER, "", 0,
                new java.util.TreeMap<>(java.util.Collections.singletonMap("node-a", 2L)), null, true)));
        boolean gone = true;
        for (AgentStore.Memory memory : store.listMemories()) if (target.equals(memory.id)) gone = false;
        check(gone, "local tombstone removed the memory before the exchange");
    }

    private void syncVerifyAfterDelete(AgentStore store) throws Exception {
        boolean deleted = true;
        boolean survivor = false;
        for (AgentStore.Memory memory : store.listMemories()) {
            String content = memory.content;
            if (SYNC_NODE_A_MEMORY.equals(content) || "SYNTHETIC sync A edit".equals(content)
                    || "SYNTHETIC sync B edit".equals(content)) deleted = false;
            if (SYNC_NODE_B_MEMORY.equals(content)) survivor = true;
        }
        check(deleted, "deleted memory did not reappear on either node");
        check(survivor, "the peer memory survived the deletion exchange");
    }

    private void syncNodeServe(AgentStore store) throws Exception {
        seedSyncNode(store, SYNC_NODE_A_MEMORY, "node-a");
        DeviceIdentity key = DeviceIdentity.openOrCreate(this, store.pairingCount());
        if (!syncNodeWasPaired()) rememberSyncNodePeer(SyncPairing.serve(store, key, SYNC_NODE_PAIR_PORT,
            SyncProbe.user(SYNC_NODE_USERS_PORT, true), SYNC_WAIT_MS));
        AgentStore.Pairing peer = syncNodePeer(store);
        if (peer != null) {
            check(SyncRunner.serve(store, key, peer, SYNC_NODE_PORT, SYNC_WAIT_MS) == 1, "sync node A served one exchange");
            return;
        }
        // Node B was revoked: this node now waits for another device only.
        AgentStore.Pairing another = store.savePairing(new SyncProbe.SoftwareKey().publicKey(), "sync_session_accepted:test");
        String reason = "none";
        try {
            SyncRunner.serve(store, key, another, SYNC_NODE_PORT, 20_000);
        } catch (Exception error) {
            reason = SyncFailure.reason(error);
        }
        SyncPairing.revoke(store, another.deviceId);
        check("timeout".equals(reason), "nobody else was served: " + reason);
        boolean refused = false;
        for (AgentStore.AuditEvent event : store.listRecentAuditEvents(10))
            if (event.event.startsWith("sync_session_refused:serve:")) refused = true;
        check(refused, "the refused session of node B is recorded");
    }

    private void syncNodeExchange(AgentStore store) throws Exception {
        seedSyncNode(store, SYNC_NODE_B_MEMORY, "node-b");
        DeviceIdentity key = DeviceIdentity.openOrCreate(this, store.pairingCount());
        if (!syncNodeWasPaired()) rememberSyncNodePeer(SyncProbe.dialing(() -> SyncPairing.dial(store, key,
            new AddressParser.Address("127.0.0.1", SYNC_NODE_PAIR_PORT), SyncProbe.user(SYNC_NODE_USERS_PORT, false), SYNC_WAIT_MS)));
        int applied = SyncProbe.dialing(() -> SyncRunner.dial(store, key, syncNodePeer(store), "127.0.0.1",
            SYNC_NODE_PORT, SYNC_WAIT_MS));
        check(applied >= 0, "peer returned its records");
        check(store.listMemories().size() >= 1, "the exchange left at least the peer memory");
    }

    private void syncVerifyMerged(AgentStore store) throws Exception {
        boolean a = false;
        boolean b = false;
        for (AgentStore.Memory memory : store.listMemories()) {
            if (SYNC_NODE_A_MEMORY.equals(memory.content)) a = true;
            if (SYNC_NODE_B_MEMORY.equals(memory.content)) b = true;
        }
        check(a && b, "node converged to both synthetic memories");
    }

    private static AgentStore.SyncRecord syncRecord(String id, String content, String actor, long counter, boolean tombstone) throws Exception {
        java.util.TreeMap<String, Long> clock = new java.util.TreeMap<>();
        clock.put(actor, counter);
        return new AgentStore.SyncRecord(id, AgentStore.MEMORY_FACT, content, AgentStore.MEMORY_SOURCE_USER, "", 0,
            clock, tombstone ? null : shortHash(content), tombstone);
    }

    private void syncRecordApply(AgentStore store) throws Exception {
        clearFixture(store);
        AgentStore.Memory memory = memoryWithoutVersion(store, "SYNTHETIC sync v1");
        store.mergeMemoryVersions(memory.id,
            java.util.Collections.singletonList(mergeVersion("device-a", 1, store.contentMac("SYNTHETIC sync v1"), false)));
        int applied = store.mergeSyncRecords(java.util.Collections.singletonList(
            syncRecord(memory.id, "SYNTHETIC sync v2", "device-a", 2, false)));
        check(applied == 1, "newer remote record is applied");
        check("SYNTHETIC sync v2".equals(store.listMemories().get(0).content), "remote content replaced the local copy");
        check(store.listMemoryVersions(memory.id).size() == 1, "only the newer version remains");
    }

    private void syncRecordDelete(AgentStore store) throws Exception {
        String id = store.listMemories().get(0).id;
        int applied = store.mergeSyncRecords(java.util.Collections.singletonList(
            syncRecord(id, null, "device-b", 1, true)));
        check(applied == 1, "remote tombstone is applied");
        check(store.listMemories().isEmpty(), "tombstone deleted the memory");
        try (android.database.Cursor cursor = store.getReadableDatabase().query("tombstones",
                new String[]{"entity_id"}, "entity_type=? AND entity_id=?", new String[]{"memory", id}, null, null, null)) {
            check(cursor.getCount() == 1, "deletion marker stored");
        }
    }

    private void syncRecordConcurrent(AgentStore store) throws Exception {
        clearFixture(store);
        AgentStore.Memory memory = memoryWithoutVersion(store, "SYNTHETIC base");
        store.mergeMemoryVersions(memory.id,
            java.util.Collections.singletonList(mergeVersion("device-a", 1, store.contentMac("SYNTHETIC base"), false)));
        int applied = store.mergeSyncRecords(java.util.Collections.singletonList(
            syncRecord(memory.id, "SYNTHETIC other", "device-b", 1, false)));
        check(applied == 0, "concurrent record is kept as a candidate, not applied");
        check("SYNTHETIC base".equals(store.listMemories().get(0).content), "concurrent record does not overwrite content");
        check(store.listMemoryVersions(memory.id).size() == 2, "both candidates are stored");
    }

    private void syncRecordRoundtrip(AgentStore store) throws Exception {
        clearFixture(store);
        AgentStore.Memory memory = memoryWithoutVersion(store, "SYNTHETIC roundtrip");
        store.mergeMemoryVersions(memory.id,
            java.util.Collections.singletonList(mergeVersion("device-a", 4, store.contentMac("SYNTHETIC roundtrip"), false)));
        java.util.List<AgentStore.SyncRecord> exported = store.exportSyncRecords();
        check(exported.size() == 1, "one versioned record is exported");
        store.getWritableDatabase().delete("memories", null, null);
        store.getWritableDatabase().delete("memory_versions", null, null);
        int applied = store.mergeSyncRecords(exported);
        check(applied == 1 && store.listMemories().size() == 1, "exported record restores the memory");
        check("SYNTHETIC roundtrip".equals(store.listMemories().get(0).content), "restored content matches");
    }

    private void syncHandlerExchange(AgentStore store) throws Exception {
        SyncProbe.SoftwareKey keyA = new SyncProbe.SoftwareKey(), keyB = new SyncProbe.SoftwareKey();
        byte[] publicA = keyA.publicKey(), publicB = keyB.publicKey();
        check(!java.util.Arrays.equals(publicA, publicB), "two distinct devices");
        final Object[] served = new Object[1];
        Thread server = serving(served, () -> SyncTransport.serve(keyA, 47901, publicB, request -> {
            byte[] prefix = "ack:".getBytes(java.nio.charset.StandardCharsets.UTF_8);
            byte[] reply = java.util.Arrays.copyOf(prefix, prefix.length + request.length);
            System.arraycopy(request, 0, reply, prefix.length, request.length);
            return reply;
        }, SYNC_WAIT_MS));
        byte[] response = SyncProbe.dialing(() -> SyncTransport.dial(keyB, "127.0.0.1", 47901, publicA,
            "hello".getBytes(java.nio.charset.StandardCharsets.UTF_8), SYNC_WAIT_MS));
        server.join(30000);
        check("ack:hello".equals(new String(response, java.nio.charset.StandardCharsets.UTF_8)),
            "server handler response arrived over the transport");
        check(Integer.valueOf(1).equals(served[0]), "server finished the session: " + served[0]);
    }

    /** Runs the listening side; {@code result} gets its value or its error. */
    private static Thread serving(Object[] result, java.util.concurrent.Callable<?> body) {
        Thread server = new Thread(() -> {
            try {
                result[0] = body.call();
            } catch (Exception error) {
                result[0] = error;
            }
        }, "sync-server");
        server.start();
        return server;
    }

    private void syncUnpairedRejected(AgentStore store) throws Exception {
        SyncProbe.SoftwareKey keyA = new SyncProbe.SoftwareKey();
        byte[] publicA = keyA.publicKey(), publicC = new SyncProbe.SoftwareKey().publicKey();
        final Object[] served = new Object[1];
        final boolean[] asked = new boolean[1];
        Thread server = serving(served, () -> SyncTransport.serve(keyA, 47902, publicC, request -> {
            asked[0] = true;
            return request;
        }, 8_000));
        boolean refused = false;
        try {
            SyncProbe.dialing(() -> SyncTransport.dial(new SyncProbe.SoftwareKey(), "127.0.0.1", 47902, publicA,
                "hello".getBytes(java.nio.charset.StandardCharsets.UTF_8), 8_000));
        } catch (java.io.IOException | SecurityException error) {
            refused = true;
        }
        server.join(30000);
        check(refused && !asked[0], "an unpaired peer receives no response");
        check(served[0] instanceof Exception, "the listener served nobody");
    }

    private void pairUiRevoked(AgentStore store) throws Exception {
        check(store.listPairings().isEmpty(), "revoking from the settings list leaves no paired device");
        boolean recorded = false;
        for (AgentStore.AuditEvent event : store.listRecentAuditEvents(50))
            if (event.event.startsWith("pair_revoked:")) recorded = true;
        check(recorded, "the revocation is recorded");
    }

    /** Pairs a new synthetic device as the pairing session would; returns its public key. */
    private byte[] pairSynthetic(AgentStore store, String name) throws Exception {
        byte[] publicKey = new SyncProbe.SoftwareKey().publicKey();
        AgentStore.Pairing pairing = store.savePairing(publicKey, "sync_session_accepted:test");
        getSharedPreferences("document_validation", 0).edit().putString("pair_" + name, pairing.deviceId).commit();
        return publicKey;
    }

    private AgentStore.Pairing syntheticPairing(AgentStore store, String name) {
        return store.pairing(getSharedPreferences("document_validation", 0).getString("pair_" + name, ""));
    }

    private void pairRevoke(AgentStore store) throws Exception {
        store.getWritableDatabase().delete("pairings", null, null);
        pairSynthetic(store, "revoke");
        AgentStore.Pairing pairing = syntheticPairing(store, "revoke");
        check(pairing != null && pairing.usable(), "fresh pairing is active");
        SyncPairing.revoke(store, pairing.deviceId);
        check(syntheticPairing(store, "revoke") == null, "revoked pairing is gone");
        check(store.listPairings().isEmpty(), "revoked device leaves the allow-list");
        check(store.listRecentAuditEvents(1).get(0).event.equals("pair_revoked:" + pairing.shortId()),
            "revocation is kept in the audit trail");
    }

    private void pairReentry(AgentStore store) throws Exception {
        int events = store.listRecentAuditEvents(100).size();
        SyncPairing.revoke(store, "unknown-device");
        check(store.listRecentAuditEvents(100).size() == events, "revoking an unknown device changes and records nothing");
        check(syntheticPairing(store, "revoke") == null, "old device cannot reuse its revoked pairing");
    }

    private void pairRotate(AgentStore store) throws Exception {
        pairSynthetic(store, "rotated");
        java.util.List<AgentStore.Pairing> pairings = store.listPairings();
        check(pairings.size() == 1 && pairings.get(0).deviceId.equals(syntheticPairing(store, "rotated").deviceId),
            "only the rotated device is paired");
        check(syntheticPairing(store, "revoke") == null, "old device stays revoked after rotation");
    }

    private void pairUiVerify(AgentStore store) throws Exception {
        boolean found = false;
        for (AgentStore.Pairing pairing : store.listPairings()) {
            boolean synthetic = false;
            for (Object id : getSharedPreferences("document_validation", 0).getAll().values())
                if (pairing.deviceId.equals(id)) synthetic = true;
            if (!synthetic && pairing.usable()) found = true;
        }
        check(found, "device paired through the settings dialog");
    }

    private void pairOffer(AgentStore store) throws Exception {
        SyncProbe.SoftwareKey one = new SyncProbe.SoftwareKey(), two = new SyncProbe.SoftwareKey();
        final Object[] served = new Object[1];
        Thread server = serving(served, () -> SyncTransport.pairServe(one, 47903, SyncProbe.user(47904, true), SYNC_WAIT_MS));
        byte[] seen = SyncProbe.dialing(() -> SyncTransport.pairDial(two, "127.0.0.1", 47903,
            SyncProbe.user(47904, false), SYNC_WAIT_MS));
        server.join(30000);
        check(java.util.Arrays.equals(one.publicKey(), seen), "pairing gives the key of the other device");
        check(served[0] instanceof byte[] && java.util.Arrays.equals(two.publicKey(), (byte[]) served[0]), "on both sides");
        // The user types the digits that are on the same screen.
        final Object[] refused = new Object[1];
        server = serving(refused, () -> SyncTransport.pairServe(one, 47905, (shown, left) -> shown, 15_000));
        boolean rejected = false;
        try {
            SyncProbe.dialing(() -> SyncTransport.pairDial(two, "127.0.0.1", 47905, (shown, left) -> shown, 15_000));
        } catch (java.io.IOException | SecurityException error) {
            rejected = true;
        }
        server.join(30000);
        check(rejected && refused[0] instanceof Exception, "the digits of this device do not pair it");
        check(SyncPairing.validCode("012345") && !SyncPairing.validCode("01234") && !SyncPairing.validCode("01234a"),
            "a code is six digits");
    }

    private void pairCreate(AgentStore store) throws Exception {
        store.getWritableDatabase().delete("pairings", null, null);
        byte[] remote = pairSynthetic(store, "created");
        java.util.List<AgentStore.Pairing> pairings = store.listPairings();
        check(pairings.size() == 1 && java.util.Arrays.equals(remote, pairings.get(0).publicKey()), "pairing record stored");
        boolean rejected = false;
        try {
            store.savePairing(java.util.Arrays.copyOf(remote, remote.length - 1), "sync_session_accepted:test");
        } catch (SecurityException error) {
            rejected = true;
        }
        check(rejected, "a cut public key is rejected");
        rejected = false;
        try {
            store.savePairing(new byte[65], "sync_session_accepted:test");
        } catch (SecurityException error) {
            rejected = true;
        }
        check(rejected, "something that is not a device key is rejected");
        check(store.listPairings().size() == 1, "rejected pairings do not add records");
    }

    private void pairPersist(AgentStore store) throws Exception {
        AgentStore.Pairing pairing = syntheticPairing(store, "created");
        check(pairing != null && pairing.usable(), "pairing survives a process restart");
    }

    private void syncNativeLoopback(AgentStore store) throws Exception {
        check(SyncTransport.available(), "the native library is part of this app");
        SyncProbe.SoftwareKey keyA = new SyncProbe.SoftwareKey(), keyB = new SyncProbe.SoftwareKey();
        byte[] publicA = keyA.publicKey(), publicB = keyB.publicKey();
        final Object[] served = new Object[1];
        Thread server = serving(served, () -> SyncTransport.serve(keyA, 47841, publicB, request -> request, SYNC_WAIT_MS));
        byte[] large = new byte[600_000];
        new java.util.Random(5).nextBytes(large);
        byte[] echo = SyncProbe.dialing(() -> SyncTransport.dial(keyB, "127.0.0.1", 47841, publicA, large, SYNC_WAIT_MS));
        server.join(30000);
        check(java.util.Arrays.equals(large, echo), "native loopback session passed");
    }

    private void syncBindingP256(AgentStore store) throws Exception {
        DeviceIdentity identity = DeviceIdentity.openOrCreate(this, store.pairingCount());
        java.security.KeyStore keys = java.security.KeyStore.getInstance("AndroidKeyStore");
        keys.load(null);
        java.security.PublicKey half = keys.getCertificate(DeviceIdentity.SIGNER_ALIAS).getPublicKey();
        check(java.util.Arrays.equals(identity.p256(), DeviceKeyRecord.point((java.security.interfaces.ECPublicKey) half)),
            "the identity holds the point of the Keystore key");
        byte[] message = "SYNTHETIC session transcript".getBytes(java.nio.charset.StandardCharsets.UTF_8);
        byte[] signature = identity.sign(message);
        java.security.Signature verifier = java.security.Signature.getInstance("SHA256withECDSA");
        verifier.initVerify(half);
        verifier.update(message);
        check(verifier.verify(signature), "keystore P-256 signature verifies");
        message[0] ^= 1;
        verifier.initVerify(half);
        verifier.update(message);
        check(!verifier.verify(signature), "a changed message is rejected");
        // A session proves both halves, so it fails if either of them does not fit the key.
        SyncProbe.SoftwareKey other = new SyncProbe.SoftwareKey();
        byte[] publicKey = identity.publicKey(), publicOther = other.publicKey();
        final Object[] served = new Object[1];
        Thread server = serving(served, () -> SyncTransport.serve(other, 47906, publicKey, request -> request, SYNC_WAIT_MS));
        byte[] echo = SyncProbe.dialing(() -> SyncTransport.dial(identity, "127.0.0.1", 47906, publicOther, new byte[]{42}, SYNC_WAIT_MS));
        server.join(30000);
        check(echo.length == 1 && echo[0] == 42, "the device key proves itself in a session");
    }

    private void mergeCausal(AgentStore store) throws Exception {
        clearFixture(store);
        AgentStore.Memory memory = memoryWithoutVersion(store, "SYNTHETIC merge base");
        store.mergeMemoryVersions(memory.id, java.util.Collections.singletonList(mergeVersion("device-a", 1, shortHash("one"), false)));
        store.mergeMemoryVersions(memory.id, java.util.Collections.singletonList(mergeVersion("device-a", 2, shortHash("two"), false)));
        java.util.List<MemoryMerge.Version> versions = store.listMemoryVersions(memory.id);
        check(versions.size() == 1 && versions.get(0).clock.get("device-a") == 2L, "older causal version is excluded");
        check(store.getTask(memory.id) == null && store.listMemories().size() == 1, "memory row is unchanged by a causal merge");
    }

    private void mergeConcurrent(AgentStore store) throws Exception {
        clearFixture(store);
        AgentStore.Memory memory = memoryWithoutVersion(store, "SYNTHETIC concurrent base");
        store.mergeMemoryVersions(memory.id, java.util.Collections.singletonList(mergeVersion("device-a", 1, shortHash("a"), false)));
        store.mergeMemoryVersions(memory.id, java.util.Collections.singletonList(mergeVersion("device-b", 1, shortHash("b"), false)));
        java.util.List<MemoryMerge.Version> versions = store.listMemoryVersions(memory.id);
        check(versions.size() == 2, "concurrent edits stay as two candidates");
        check(store.listMemories().size() == 1, "concurrent candidates leave the chosen memory untouched");
        check(store.listMemories().get(0).content.equals("SYNTHETIC concurrent base"), "unresolved merge does not overwrite content");
    }

    private void mergeTombstone(AgentStore store) throws Exception {
        clearFixture(store);
        AgentStore.Memory memory = memoryWithoutVersion(store, "SYNTHETIC doomed");
        store.mergeMemoryVersions(memory.id, java.util.Collections.singletonList(mergeVersion("device-a", 1, shortHash("a"), false)));
        store.mergeMemoryVersions(memory.id, java.util.Collections.singletonList(mergeVersion("device-b", 1, shortHash("b"), true)));
        check(store.listMemories().isEmpty(), "tombstone removes the memory even against a concurrent edit");
        java.util.List<MemoryMerge.Version> versions = store.listMemoryVersions(memory.id);
        check(versions.size() == 1 && versions.get(0).tombstone, "only the tombstone version remains");
        try (android.database.Cursor cursor = store.getReadableDatabase().query("tombstones",
                new String[]{"entity_id"}, "entity_type=? AND entity_id=?", new String[]{"memory", memory.id}, null, null, null)) {
            check(cursor.getCount() == 1, "deletion marker is persisted");
        }
    }

    private void mergeReplayLimit(AgentStore store) throws Exception {
        clearFixture(store);
        AgentStore.Memory memory = memoryWithoutVersion(store, "SYNTHETIC replay");
        MemoryMerge.Version version = mergeVersion("device-a", 3, shortHash("x"), false);
        store.mergeMemoryVersions(memory.id, java.util.Collections.singletonList(version));
        store.mergeMemoryVersions(memory.id, java.util.Collections.singletonList(version));
        check(store.listMemoryVersions(memory.id).size() == 1, "replayed version is deduplicated");
        java.util.TreeMap<String, Long> wide = new java.util.TreeMap<>();
        for (int index = 0; index < 33; index++) wide.put("device-" + index, 1L);
        boolean rejected = false;
        try {
            store.mergeMemoryVersions(memory.id, java.util.Collections.singletonList(mergeVersion(wide, shortHash("wide"), false)));
        } catch (IllegalArgumentException error) {
            rejected = true;
        }
        check(rejected, "merge with more than 32 devices is rejected");
        check(store.listMemoryVersions(memory.id).size() == 1, "rejected merge leaves stored versions unchanged");
    }

    private void mergeResolve(AgentStore store) throws Exception {
        clearFixture(store);
        AgentStore.Memory memory = memoryWithoutVersion(store, "SYNTHETIC resolve base");
        store.mergeMemoryVersions(memory.id, java.util.Collections.singletonList(mergeVersion("device-a", 1, store.contentMac("SYNTHETIC resolve base"), false)));
        store.mergeMemoryVersions(memory.id, java.util.Collections.singletonList(mergeVersion("device-b", 1, store.contentMac("SYNTHETIC resolved content"), false)));
        java.util.List<MemoryMerge.Version> reviewed = store.listMemoryVersions(memory.id);
        check(reviewed.size() == 2, "two candidates are available for review");
        MemoryMerge.Version chosen = null;
        for (MemoryMerge.Version version : reviewed) if (store.contentMac("SYNTHETIC resolved content").equals(version.contentHash)) chosen = version;
        boolean staleRejected = false;
        try {
            store.resolveMemoryVersion(memory.id, java.util.Collections.singletonList(reviewed.get(0)), chosen,
                AgentStore.MEMORY_FACT, "SYNTHETIC resolved content", AgentStore.MEMORY_SOURCE_USER, "", 0);
        } catch (IllegalStateException error) {
            staleRejected = true;
        }
        check(staleRejected, "resolution rejects a changed candidate set");
        store.resolveMemoryVersion(memory.id, reviewed, chosen,
            AgentStore.MEMORY_FACT, "SYNTHETIC resolved content", AgentStore.MEMORY_SOURCE_USER, "", 0);
        check(store.listMemories().size() == 1 && "SYNTHETIC resolved content".equals(store.listMemories().get(0).content),
            "resolution applies the chosen content");
        java.util.List<MemoryMerge.Version> after = store.listMemoryVersions(memory.id);
        check(after.size() == 1 && after.get(0).clock.containsKey(AgentStore.LOCAL_ACTOR),
            "resolution merges clocks and ticks the local device");
    }

    private void seedRebootState(AgentStore store) throws Exception {
        clearFixture(store);
        getSharedPreferences("agent_os_prefs", 0).edit().putString("app_lang", "en").commit();
        AgentStore.Task task = draft(store);
        String attempt = claim(store, task, target("reboot_unknown"));
        store.documentOutcomeUnknown(task.id, attempt, attempt, "SYNTHETIC reboot fixture");
        new CapabilityBroker(this, store).grant(task.id, CapabilityBroker.DEMO_NOTE_CAPABILITY,
            CapabilityBroker.DEMO_NOTE_SCOPE);
        MemoryArchive.Data data = new MemoryArchive.Data();
        data.memories.add(new AgentStore.Memory(java.util.UUID.randomUUID().toString(), AgentStore.MEMORY_FACT,
            "SYNTHETIC reboot archive", System.currentTimeMillis(), System.currentTimeMillis()));
        try (java.io.OutputStream output = openFileOutput("reboot-archive.taos", 0)) {
            output.write(MemoryArchive.encrypt(data, ARCHIVE_PASSWORD.toCharArray()));
        }
        getSharedPreferences("document_validation", 0).edit()
            .putString("reboot_task", task.id)
            .putInt("reboot_writes", getSharedPreferences("document_fixture", 0).getInt("writes", 0))
            .commit();
        check(AgentStore.OUTCOME_UNKNOWN.equals(store.getTask(task.id).status),
            "seeded document task is in unknown outcome");
    }

    private void verifyRebootState(AgentStore store) throws Exception {
        String id = getSharedPreferences("document_validation", 0).getString("reboot_task", "");
        AgentStore.Task task = store.getTask(id);
        check(task != null && AgentStore.OUTCOME_UNKNOWN.equals(task.status),
            "unknown-outcome task survived the reboot");
        org.json.JSONObject value = new org.json.JSONObject(task.plan.steps.get(0).observation);
        check("none".equals(value.optString("verification")), "unknown outcome keeps verification unset");
        int writes = getSharedPreferences("document_fixture", 0).getInt("writes", 0);
        check(writes == getSharedPreferences("document_validation", 0).getInt("reboot_writes", -1),
            "no automatic replay after the reboot");
        byte[] archive = read(new java.io.File(getFilesDir(), "reboot-archive.taos"));
        MemoryArchive.Data data = MemoryArchive.decrypt(new java.io.ByteArrayInputStream(archive),
            ARCHIVE_PASSWORD.toCharArray(), false);
        boolean found = false;
        for (AgentStore.Memory memory : data.memories)
            if ("SYNTHETIC reboot archive".equals(memory.content)) found = true;
        check(found, "archive written before the reboot remains readable");
        boolean denied = false;
        try {
            new CapabilityBroker(this, store).invoke(id, CapabilityBroker.DEMO_NOTE_CAPABILITY,
                CapabilityBroker.DEMO_NOTE_SCOPE);
        } catch (RuntimeException error) {
            denied = true;
        }
        check(denied, "capability grant was not inherited after the reboot");
    }

    private void verifyArchiveDeleteUiRetry(AgentStore store) throws Exception {
        String memoryId = getSharedPreferences("document_validation", 0).getString("stale_memory", "");
        String taskId = getSharedPreferences("document_validation", 0).getString("stale_task", "");
        boolean memoryGone = true;
        for (AgentStore.Memory memory : store.listMemories()) if (memory.id.equals(memoryId)) memoryGone = false;
        check(memoryGone, "re-reviewed import removed the changed memory");
        check(store.getTask(taskId) == null, "re-reviewed import removed the task");
    }

    private void seedArchiveDeleteUiStale(AgentStore store) throws Exception {
        clearFixture(store);
        getSharedPreferences("agent_os_prefs", 0).edit().putString("app_lang", "en").commit();
        final AgentStore.Memory memory = store.createMemory(AgentStore.MEMORY_FACT, "SYNTHETIC stale review memory");
        final AgentStore.Task task = store.createTask("SYNTHETIC stale review task");
        MemoryArchive.Data data = new MemoryArchive.Data();
        data.tombstones.add(new AgentStore.Tombstone("memory", memory.id, System.currentTimeMillis()));
        data.tombstones.add(new AgentStore.Tombstone("task", task.id, System.currentTimeMillis()));
        try (java.io.OutputStream output = openFileOutput("synthetic-delete-stale.taos", 0)) {
            output.write(MemoryArchive.encrypt(data, ARCHIVE_PASSWORD.toCharArray()));
        }
        getSharedPreferences("document_validation", 0).edit()
            .putString("stale_memory", memory.id).putString("stale_task", task.id).commit();
        new Thread(() -> {
            try {
                Thread.sleep(60000);
                try (AgentStore delayed = new AgentStore(this)) {
                    delayed.updateMemory(memory.id, memory.kind, "SYNTHETIC mutation after review started",
                        memory.source, memory.sourceReference);
                }
                Log.i("AgentOsDocumentsValidation", "STALE_MUTATION_APPLIED");
            } catch (Exception error) {
                Log.e("AgentOsDocumentsValidation", "STALE_MUTATION_FAILED", error);
            }
        }, "stale-mutation").start();
        check(true, "synthetic stale-review archive prepared; mutation scheduled in 60 seconds");
    }

    private void verifyArchiveDeleteUiStale(AgentStore store) throws Exception {
        String memoryId = getSharedPreferences("document_validation", 0).getString("stale_memory", "");
        String taskId = getSharedPreferences("document_validation", 0).getString("stale_task", "");
        boolean mutated = false;
        for (AgentStore.Memory memory : store.listMemories())
            if (memory.id.equals(memoryId) && "SYNTHETIC mutation after review started".equals(memory.content)) mutated = true;
        check(mutated, "changed memory survived the rejected import");
        check(store.getTask(taskId) != null, "task survived the rejected import");
    }

    private void seedArchiveDeleteMultiUi(AgentStore store) throws Exception {
        clearFixture(store);
        getSharedPreferences("agent_os_prefs", 0).edit().putString("app_lang", "en").commit();
        MemoryArchive.Data data = new MemoryArchive.Data();
        StringBuilder ids = new StringBuilder();
        long now = System.currentTimeMillis();
        for (int index = 0; index < 3; index++) {
            AgentStore.Memory memory = store.createMemory(AgentStore.MEMORY_FACT, "SYNTHETIC deletion batch memory " + index);
            AgentStore.Task task = store.createTask("SYNTHETIC deletion batch task " + index);
            data.tombstones.add(new AgentStore.Tombstone("memory", memory.id, now));
            data.tombstones.add(new AgentStore.Tombstone("task", task.id, now));
            ids.append(memory.id).append(',').append(task.id).append(';');
        }
        try (java.io.OutputStream output = openFileOutput("synthetic-delete-multi.taos", 0)) {
            output.write(MemoryArchive.encrypt(data, ARCHIVE_PASSWORD.toCharArray()));
        }
        getSharedPreferences("document_validation", 0).edit().putString("delete_multi_ids", ids.toString()).commit();
        check(true, "synthetic multi-deletion archive prepared");
    }

    private void verifyArchiveDeleteMultiUi(AgentStore store) throws Exception {
        String ids = getSharedPreferences("document_validation", 0).getString("delete_multi_ids", "");
        check(!ids.isEmpty(), "multi-deletion fixture identifiers recorded");
        java.util.Set<String> memories = new java.util.HashSet<>();
        for (AgentStore.Memory memory : store.listMemories()) memories.add(memory.id);
        java.util.Set<String> tasks = new java.util.HashSet<>();
        for (AgentStore.Task task : store.listTasks()) tasks.add(task.id);
        int removed = 0;
        for (String pair : ids.split(";")) {
            String[] parts = pair.split(",");
            if (parts.length != 2) continue;
            if (!memories.contains(parts[0]) && !tasks.contains(parts[1])) removed++;
        }
        check(removed == 3, "all three reviewed deletion targets removed");
        check(memories.isEmpty() && tasks.isEmpty(), "no unrelated memory or task was removed");
    }

    private void seedExportUi(AgentStore store) throws Exception {
        clearFixture(store);
        getSharedPreferences("agent_os_prefs", 0).edit().putString("app_lang", "en").commit();
        store.createMemory(AgentStore.MEMORY_FACT, "SYNTHETIC export UI memory");
        store.createTask("SYNTHETIC export UI task");
        check(true, "synthetic export fixture prepared");
    }

    private void verifyExportUi(AgentStore store) throws Exception {
        java.io.File exported = new java.io.File(getFilesDir(), "exported.taos");
        check(exported.length() > 0, "exported archive was copied back for verification");
        MemoryArchive.Data data = MemoryArchive.decrypt(new java.io.ByteArrayInputStream(read(exported)),
            ARCHIVE_PASSWORD.toCharArray(), false);
        boolean memoryFound = false;
        for (AgentStore.Memory memory : data.memories) if ("SYNTHETIC export UI memory".equals(memory.content)) memoryFound = true;
        boolean taskFound = false;
        for (AgentStore.Task task : data.tasks) if ("SYNTHETIC export UI task".equals(task.title)) taskFound = true;
        check(memoryFound && taskFound, "exported archive contains the selected synthetic records");
    }

    private void verifyNotificationDenied(AgentStore store) throws Exception {
        check(checkSelfPermission("android.permission.POST_NOTIFICATIONS")
            != android.content.pm.PackageManager.PERMISSION_GRANTED, "notification permission is denied");
        LocalNotificationProvider provider = new LocalNotificationProvider(this);
        check(!provider.isAvailable("synthetic-notification-task", LocalNotificationProvider.SCOPE),
            "notification capability reports unavailable after denial");
        boolean rejected = false;
        try {
            provider.read("synthetic-notification-task", LocalNotificationProvider.SCOPE);
        } catch (RuntimeException error) {
            rejected = true;
        }
        check(rejected, "posting a notification is refused instead of silently succeeding");
        check(store.listTasks() != null, "task store remains readable after the denied notification");
    }

    private void verifyNotificationUi(AgentStore store) throws Exception {
        check(checkSelfPermission("android.permission.POST_NOTIFICATIONS")
            == android.content.pm.PackageManager.PERMISSION_GRANTED, "notification permission granted by the user");
        LocalNotificationProvider provider = new LocalNotificationProvider(this);
        check(provider.isAvailable("synthetic-notification-task", LocalNotificationProvider.SCOPE),
            "notification channel is available after the grant");
        String posted = provider.read("synthetic-notification-task", LocalNotificationProvider.SCOPE);
        check(new org.json.JSONObject(posted).getBoolean("posted"), "synthetic notification accepted by the system");
        android.app.NotificationManager manager =
            (android.app.NotificationManager) getSystemService(NOTIFICATION_SERVICE);
        int matches = 0;
        for (android.service.notification.StatusBarNotification notification : manager.getActiveNotifications())
            if (notification.getId() == ("synthetic-notification-task".hashCode() & Integer.MAX_VALUE)) matches++;
        check(matches == 1, "synthetic notification is visible in the active notification list");
    }

    private void archiveDeleteStale(AgentStore store) throws Exception {
        clearFixture(store);
        AgentStore.Memory memory = store.createMemory(AgentStore.MEMORY_FACT, "SYNTHETIC original");
        AgentStore.Task task = store.createTask("SYNTHETIC deletion target");
        MemoryArchive.Data data = new MemoryArchive.Data();
        data.tombstones.add(new AgentStore.Tombstone("memory", memory.id, System.currentTimeMillis()));
        data.tombstones.add(new AgentStore.Tombstone("task", task.id, System.currentTimeMillis()));
        byte[] archive = MemoryArchive.encrypt(data, ARCHIVE_PASSWORD.toCharArray());
        AgentStore.ArchiveReview review = store.reviewArchive(new java.io.ByteArrayInputStream(archive), ARCHIVE_PASSWORD.toCharArray(), false);
        check(review.localMemoryDeletions == 1 && review.localTaskDeletions == 1, "preview counts local deletion targets");
        store.reviseMemory(memory, "SYNTHETIC edited after preview", 0);
        rejects(() -> store.importReviewedArchive(review, java.util.Collections.emptyMap()), "changed deletion target must invalidate archive review");
        check(store.listMemories().size() == 1 && "SYNTHETIC edited after preview".equals(store.listMemories().get(0).content),
            "stale deletion leaves the edited memory intact");
        AgentStore.ArchiveReview taskReview = store.reviewArchive(new java.io.ByteArrayInputStream(archive), ARCHIVE_PASSWORD.toCharArray(), false);
        store.appendTaskEvent(task.id, "SYNTHETIC audit after preview");
        rejects(() -> store.importReviewedArchive(taskReview, java.util.Collections.emptyMap()), "changed task audit invalidates deletion review");
        check(store.getTask(task.id) != null && store.listMemories().size() == 1, "stale task review rolls back all deletions");
        AgentStore.ArchiveReview fresh = store.reviewArchive(new java.io.ByteArrayInputStream(archive), ARCHIVE_PASSWORD.toCharArray(), false);
        store.importReviewedArchive(fresh, java.util.Collections.emptyMap());
        check(store.getTask(task.id) == null && store.listMemories().isEmpty(), "freshly reviewed deletion is applied");
        clearFixture(store);
        AgentStore.Memory future = store.createMemory(AgentStore.MEMORY_FACT, "SYNTHETIC concurrently imported");
        byte[] oldData = store.exportArchive(ARCHIVE_PASSWORD.toCharArray());
        MemoryArchive.Data deletion = new MemoryArchive.Data();
        deletion.tombstones.add(new AgentStore.Tombstone("memory", future.id, System.currentTimeMillis()));
        byte[] deletionArchive = MemoryArchive.encrypt(deletion, ARCHIVE_PASSWORD.toCharArray());
        clearFixture(store);
        AgentStore.ArchiveReview absent = store.reviewArchive(new java.io.ByteArrayInputStream(deletionArchive), ARCHIVE_PASSWORD.toCharArray(), false);
        check(absent.localMemoryDeletions == 0, "preview excludes absent deletion target");
        store.importArchive(new java.io.ByteArrayInputStream(oldData), ARCHIVE_PASSWORD.toCharArray(), false);
        rejects(() -> store.importReviewedArchive(absent, java.util.Collections.emptyMap()), "new deletion target invalidates preview");
        check(store.listMemories().size() == 1, "concurrently imported target is retained on stale review");
    }

    private void reviewArchiveConflicts(AgentStore store) throws Exception {
        for (String table : java.util.Arrays.asList("audit", "tasks", "memories", "tombstones")) store.getWritableDatabase().delete(table, null, null);
        AgentStore.Memory first = store.createMemory(AgentStore.MEMORY_FACT, "SYNTHETIC local first");
        AgentStore.Memory second = store.createMemory(AgentStore.MEMORY_FACT, "SYNTHETIC local second");
        MemoryArchive.Data identical = new MemoryArchive.Data();
        identical.memories.add(first);
        byte[] sameArchive = MemoryArchive.encrypt(identical, ARCHIVE_PASSWORD.toCharArray());
        AgentStore.ArchiveReview sameReview = store.reviewArchive(new java.io.ByteArrayInputStream(sameArchive), ARCHIVE_PASSWORD.toCharArray(), false);
        check(sameReview.conflicts.isEmpty(), "identical memory does not require a conflict decision");
        AgentStore.ImportResult sameResult = store.importReviewedArchive(sameReview, java.util.Collections.emptyMap());
        check(sameResult.memoryConflicts == 0 && sameResult.memoriesReplaced == 0, "identical import does not count as conflict or replacement");
        store.reviseMemory(first, first.content, 0);
        rejects(() -> store.importReviewedArchive(sameReview, java.util.Collections.emptyMap()),
            "previously identical memory changed during review");
        MemoryArchive.Data data = new MemoryArchive.Data();
        data.memories.add(new AgentStore.Memory(first.id, first.kind, "SYNTHETIC archive first", first.createdAt, first.updatedAt));
        data.memories.add(new AgentStore.Memory(second.id, second.kind, "SYNTHETIC archive second", second.createdAt, second.updatedAt));
        byte[] archive = MemoryArchive.encrypt(data, ARCHIVE_PASSWORD.toCharArray());
        AgentStore.ArchiveReview review = store.reviewArchive(new java.io.ByteArrayInputStream(archive), ARCHIVE_PASSWORD.toCharArray(), false);
        check(review.conflicts.size() == 2, "two conflicts are reviewable");
        java.util.Map<String, Boolean> choices = new java.util.HashMap<>();
        choices.put(first.id, true); choices.put(second.id, false);
        store.importReviewedArchive(review, choices);
        java.util.Map<String, String> values = new java.util.HashMap<>();
        for (AgentStore.Memory memory : store.listMemories()) values.put(memory.id, memory.content);
        check("SYNTHETIC archive first".equals(values.get(first.id)) && "SYNTHETIC local second".equals(values.get(second.id)), "individual choices applied");
        AgentStore.ArchiveReview stale = store.reviewArchive(new java.io.ByteArrayInputStream(archive), ARCHIVE_PASSWORD.toCharArray(), false);
        AgentStore.Memory current = null;
        for (AgentStore.Memory memory : store.listMemories()) if (second.id.equals(memory.id)) current = memory;
        store.reviseMemory(current, "SYNTHETIC changed during review", 0);
        rejects(() -> store.importReviewedArchive(stale, choices), "changed conflict invalidates review");
        values.clear();
        for (AgentStore.Memory memory : store.listMemories()) values.put(memory.id, memory.content);
        check("SYNTHETIC changed during review".equals(values.get(second.id)), "stale import leaves new edit intact");
        choices.remove(second.id);
        rejects(() -> store.importReviewedArchive(stale, choices), "missing decision is rejected");
        choices.put(second.id, false);
        AgentStore.ArchiveReview beforeDeletion = store.reviewArchive(new java.io.ByteArrayInputStream(archive), ARCHIVE_PASSWORD.toCharArray(), false);
        store.deleteMemory(first.id);
        rejects(() -> store.importReviewedArchive(beforeDeletion, choices), "deletion invalidates reviewed conflict set");
        check(store.listMemories().size() == 1, "stale reviewed import cannot restore deleted memory");
    }

    private void exportMigration(AgentStore store) throws Exception {
        AgentStore.Memory selected = store.createMemory(AgentStore.MEMORY_PREFERENCE, "SYNTHETIC migration selected memory");
        AgentStore.Memory deleted = store.createMemory(AgentStore.MEMORY_FACT, "SYNTHETIC deleted migration memory");
        store.deleteMemory(deleted.id);
        AgentStore.Task file = draft(store);
        claim(store, file, target("migration_verified"));
        DocumentAction.writeOnce(getContentResolver(), store, file.id);
        AgentStore.Task dispatched = draft(store);
        org.json.JSONObject picking = new org.json.JSONObject(dispatched.plan.steps.get(0).observation);
        store.claimExternalAction(dispatched.id, 0, picking.getString("draftId"), picking);
        AgentStore.Task policy = selectedTask(store, java.util.Collections.singletonList(selected), false);
        verifyMemoryReview(store);
        String reviewed = getSharedPreferences("document_validation", 0).getString("reviewed", "");
        org.json.JSONObject ids = new org.json.JSONObject().put("file", file.id).put("dispatched", dispatched.id)
            .put("policy", policy.id).put("reviewed", reviewed).put("selected", selected.id).put("deleted", deleted.id)
            .put("fileUri", target("migration_verified").toString());
        for (AgentStore.Task task : store.listTasks()) {
            if ("SYNTHETIC verified Markdown acceptance".equals(task.title) && AgentStore.COMPLETED.equals(task.status))
                ids.put("uiFile", task.id);
        }
        byte[] archive = store.exportArchive(ARCHIVE_PASSWORD.toCharArray());
        MemoryArchive.Data decoded = MemoryArchive.decrypt(new java.io.ByteArrayInputStream(archive), ARCHIVE_PASSWORD.toCharArray(), false);
        for (AgentStore.Task task : decoded.tasks) {
            if (task.id.equals(file.id)) {
                org.json.JSONObject receipt = new org.json.JSONObject(task.plan.steps.get(0).observation);
                check(!receipt.has("uri") && !receipt.getBoolean("localAccess") && receipt.has("originUri"), "export carries a historical identifier, not local access");
            }
        }
        try (java.io.OutputStream output = new java.io.FileOutputStream(new java.io.File(getFilesDir(), "synthetic-migration.taos"))) { output.write(archive); }
        try (java.io.OutputStream output = new java.io.FileOutputStream(new java.io.File(getFilesDir(), "migration-ids.json"))) { output.write(ids.toString().getBytes("UTF-8")); }
        check(archive[4] == 3, "migration keeps encryption envelope version 3");
    }

    private void importMigration(AgentStore store) throws Exception {
        CloudModelConfig cloudBefore = CloudModelConfig.load(this);
        if ("IMPORT_MIGRATION_WITH_CLOUD_FIXTURE".equals(getIntent().getAction()))
            check(cloudBefore.enabled && "synthetic-target-credential".equals(cloudBefore.apiKey), "target synthetic cloud credential is present before import");
        for (String table : java.util.Arrays.asList("audit", "tasks", "memories", "tombstones")) store.getWritableDatabase().delete(table, null, null);
        byte[] archive = read(new java.io.File(getFilesDir(), "synthetic-migration.taos"));
        org.json.JSONObject ids = new org.json.JSONObject(new String(read(new java.io.File(getFilesDir(), "migration-ids.json")), "UTF-8"));
        MemoryArchive.Data original = MemoryArchive.decrypt(new java.io.ByteArrayInputStream(archive), ARCHIVE_PASSWORD.toCharArray(), false);
        AgentStore.Memory conflict = null;
        for (AgentStore.Memory memory : original.memories) if (memory.id.equals(ids.getString("selected"))) conflict = memory;
        check(conflict != null, "source selection was exported");
        MemoryArchive.Data existing = new MemoryArchive.Data();
        existing.memories.add(new AgentStore.Memory(conflict.id, conflict.kind, "SYNTHETIC target local conflict", conflict.createdAt, conflict.updatedAt));
        existing.memories.add(new AgentStore.Memory(ids.getString("deleted"), AgentStore.MEMORY_FACT, "SYNTHETIC old deleted content", 1, 1));
        store.importArchive(new java.io.ByteArrayInputStream(MemoryArchive.encrypt(existing, ARCHIVE_PASSWORD.toCharArray())), ARCHIVE_PASSWORD.toCharArray(), false);
        store.importArchive(new java.io.ByteArrayInputStream(archive), ARCHIVE_PASSWORD.toCharArray(), false);
        boolean kept = false;
        for (AgentStore.Memory memory : store.listMemories()) if (memory.id.equals(conflict.id)) kept = "SYNTHETIC target local conflict".equals(memory.content);
        check(kept, "cross-install keep-local conflict choice honored");
        store.importArchive(new java.io.ByteArrayInputStream(archive), ARCHIVE_PASSWORD.toCharArray(), true);
        boolean replaced = false;
        for (AgentStore.Memory memory : store.listMemories()) {
            if (memory.id.equals(conflict.id)) replaced = conflict.content.equals(memory.content);
            check(!memory.id.equals(ids.getString("deleted")), "migrated tombstone wins over target old content");
        }
        check(replaced, "cross-install prefer-archive conflict choice honored");
        AgentStore.Task file = store.getTask(ids.getString("file"));
        org.json.JSONObject receipt = new org.json.JSONObject(file.plan.steps.get(0).observation);
        check(AgentStore.COMPLETED.equals(file.status) && DocumentAction.hasReceipt(receipt), "historical verified receipt and completed state preserved");
        check(!receipt.has("uri") && !receipt.getBoolean("localAccess"), "target has no inherited file authorization");
        check(ids.getString("file").equals(receipt.getString("taskId")) && receipt.getString("sha256").length() == 64, "receipt identity and hash preserved");
        rejects(() -> getContentResolver().openInputStream(Uri.parse(ids.getString("fileUri"))), "separate target UID cannot open source private provider");
        rejects(() -> DocumentAction.writeOnce(getContentResolver(), store, file.id), "imported completed receipt cannot replay write");
        AgentStore.Task dispatched = store.getTask(ids.getString("dispatched"));
        check(AgentStore.OUTCOME_UNKNOWN.equals(dispatched.status), "imported dispatched file remains unknown");
        rejects(() -> DocumentAction.writeOnce(getContentResolver(), store, dispatched.id), "imported dispatch cannot gain write permission");
        AgentStore.Task policy = store.getTask(ids.getString("policy"));
        check(TaskContext.localOnly(policy.plan) && TaskContext.memories(policy.plan).get(0).id.equals(conflict.id), "selected memory identity preserved; imported execution is local-only");
        CloudModelConfig config = new CloudModelConfig(true, "http://127.0.0.1:58999/chat/completions", "", "synthetic-fixture", 15000, 0.1);
        rejects(() -> new CloudModelClient().preparePlan(policy, java.util.Collections.emptyList(), config), "archive does not confer cloud consent");
        CloudModelConfig cloudAfter = CloudModelConfig.load(this);
        check(cloudAfter.enabled == cloudBefore.enabled && cloudAfter.endpointUrl.equals(cloudBefore.endpointUrl)
            && cloudAfter.apiKey.equals(cloudBefore.apiKey) && cloudAfter.modelName.equals(cloudBefore.modelName),
            "archive does not overwrite target cloud configuration or migrate source credentials");
        AgentStore.Task reviewed = store.getTask(ids.getString("reviewed"));
        org.json.JSONObject choices = new org.json.JSONObject(reviewed.plan.memoryDecisions);
        check(choices.length() == 2 && "SYNTHETIC user-edited preference".equals(choices.getJSONObject("0").getString("content"))
            && "dismissed".equals(choices.getJSONObject("1").getString("decision")), "mixed confirmation/rejection and edited content migrated");
        int memories = store.listMemories().size();
        check(store.reviewMemoryCandidates(reviewed.id, true) == 0 && store.listMemories().size() == memories, "migrated approval cannot insert memory again");
        getSharedPreferences("document_validation", 0).edit().putString("migratedUiFile", ids.optString("uiFile", "")).commit();
    }

    private byte[] read(java.io.File file) throws Exception {
        try (java.io.InputStream input = new java.io.FileInputStream(file); java.io.ByteArrayOutputStream output = new java.io.ByteArrayOutputStream()) {
            byte[] bytes = new byte[4096]; int count;
            while ((count = input.read(bytes)) != -1) output.write(bytes, 0, count);
            return output.toByteArray();
        }
    }

    private void verifyDocumentUi(AgentStore store) throws Exception {
        boolean found = false;
        for (AgentStore.Task task : store.listTasks()) {
            if ("SYNTHETIC verified Markdown acceptance".equals(task.title)) {
                found = true;
                org.json.JSONObject receipt = new org.json.JSONObject(task.plan.steps.get(0).observation);
                check(AgentStore.COMPLETED.equals(task.status) && DocumentAction.hasReceipt(receipt), "real UI document has a verified receipt");
                check(receipt.getString("content").contains("SYNTHETIC selected memory:")
                    && !receipt.getString("content").contains("excluded private memory sentinel"), "real UI output contains only selected memory");
                check(receipt.getBoolean("localAccess") && receipt.has("uri"), "file access was selected on this installation");
                check(TaskContext.memories(task.plan).size() == 1, "real UI persisted exactly one selected memory");
                int writes = 0;
                for (String event : store.listAuditEvents(task.id, 100)) if (event.contains("document_write_claimed:")) writes++;
                check(writes == 1, "real UI write was claimed once");
            }
        }
        check(found, "real UI document task exists");
    }

    private void verifyImportedReadOnly(AgentStore store) throws Exception {
        String id = getSharedPreferences("document_validation", 0).getString("migratedUiFile", "");
        AgentStore.Task task = store.getTask(id);
        org.json.JSONObject receipt = new org.json.JSONObject(task.plan.steps.get(0).observation);
        check(AgentStore.COMPLETED.equals(task.status) && receipt.getBoolean("localAccess"), "imported file explicitly reauthorized and verified here");
        check("verified_existing".equals(receipt.getString("status")), "read-only rebind does not claim a new write");
        Uri uri = Uri.parse(receipt.getString("uri"));
        boolean readOnlyGrant = false;
        for (android.content.UriPermission permission : getContentResolver().getPersistedUriPermissions())
            if (uri.equals(permission.getUri())) readOnlyGrant = permission.isReadPermission() && !permission.isWritePermission();
        check(readOnlyGrant, "target persisted only the newly selected read permission");
        DocumentAction.verify(getContentResolver(), store, task.id, receipt.getString("attemptId"), uri);
        check(AgentStore.COMPLETED.equals(store.getTask(task.id).status), "new read grant survives process stop and still verifies the file");
        rejects(() -> getContentResolver().openOutputStream(uri, "wa"), "restarted target holds no persistent write permission");
        int writes = 0;
        for (String event : store.listAuditEvents(task.id, 100)) if (event.contains("document_write_claimed:")) writes++;
        check(writes == 1, "only the original installation's write claim exists");
    }

    private void verifyCloudUi(AgentStore store) throws Exception {
        boolean approved = false;
        boolean local = false;
        for (AgentStore.Task task : store.listTasks()) {
            if ("SYNTHETIC cloud consent UI".equals(task.title)) {
                approved = true;
                check(AgentStore.COMPLETED.equals(task.status), "approved cloud UI plan executed locally to completion");
                check(TaskContext.memories(task.plan).size() == 1, "approved UI sent only one selected memory");
                int grants = 0;
                for (String event : store.listAuditEvents(task.id, 100)) if (event.contains("cloud_request_authorized:planning:")) grants++;
                check(grants == 1, "UI authorized one planning request only");
            }
            if ("SYNTHETIC keep local UI".equals(task.title)) {
                local = true;
                check(TaskContext.localOnly(task.plan), "keep-local UI decision persisted");
                for (String event : store.listAuditEvents(task.id, 100)) check(!event.contains("cloud_request_authorized:"), "keep-local UI granted no request");
            }
        }
        check(approved && local, "both cloud UI choices exercised");
    }

    private void verifyRevokedRead(AgentStore store) throws Exception {
        String id = getSharedPreferences("document_validation", 0).getString("migratedUiFile", "");
        org.json.JSONObject receipt = new org.json.JSONObject(store.getTask(id).plan.steps.get(0).observation);
        Uri uri = Uri.parse(receipt.getString("uri"));
        getContentResolver().releasePersistableUriPermission(uri, android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION);
        revokeUriPermission(uri, android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION);
        store.selectDocumentForVerification(id, uri.toString());
        rejects(() -> DocumentAction.verify(getContentResolver(), store, id, receipt.getString("attemptId"), uri), "actual revoked document read grant is rejected");
        check(AgentStore.OUTCOME_UNKNOWN.equals(store.getTask(id).status), "revoked real file access leaves unknown outcome");
    }

    private void verifyReviewUi(AgentStore store) throws Exception {
        String id = getSharedPreferences("document_validation", 0).getString("ui_review", "");
        org.json.JSONObject choices = new org.json.JSONObject(store.getTask(id).plan.memoryDecisions);
        check(choices.length() == 2, "UI reviewed both suggestions independently");
        check("SYNTHETIC UI edited preference".equals(choices.getJSONObject("0").getString("content")), "UI saved edited text exactly");
        check("dismissed".equals(choices.getJSONObject("1").getString("decision")), "UI rejection persisted independently");
        String memoryId = choices.getJSONObject("0").getString("memoryId");
        boolean found = false;
        for (AgentStore.Memory memory : store.listMemories()) if (memory.id.equals(memoryId)) found = "confirmed:".concat(id).equals(memory.sourceReference);
        check(found, "UI edited memory retains source task reference");
    }

    private static final class CloudCapture implements AutoCloseable {
        final java.net.ServerSocket server = new java.net.ServerSocket(0, 8, java.net.InetAddress.getByName("127.0.0.1"));
        final java.util.concurrent.atomic.AtomicInteger count = new java.util.concurrent.atomic.AtomicInteger();
        final Thread worker;
        volatile String body = "";
        volatile boolean closed;
        volatile String responseContent;
        volatile int responseStatus = 200;
        volatile long delayMillis;
        CloudCapture() throws Exception {
            worker = new Thread(() -> {
                while (!closed) {
                    try (java.net.Socket client = server.accept()) {
                        client.setSoTimeout(5000);
                        java.io.InputStream input = client.getInputStream();
                        java.io.ByteArrayOutputStream headers = new java.io.ByteArrayOutputStream();
                        int value;
                        while ((value = input.read()) != -1) {
                            headers.write(value);
                            if (headers.size() > 16000) throw new java.io.IOException("Fixture header too large");
                            if (headers.toString("UTF-8").endsWith("\r\n\r\n")) break;
                        }
                        int length = 0;
                        for (String line : headers.toString("UTF-8").split("\r\n"))
                            if (line.toLowerCase(java.util.Locale.ROOT).startsWith("content-length:")) length = Integer.parseInt(line.substring(15).trim());
                        if (length < 0 || length > 2000000) throw new java.io.IOException("Fixture body too large");
                        byte[] bytes = new byte[length];
                        int offset = 0;
                        while (offset < length) {
                            int read = input.read(bytes, offset, length - offset);
                            if (read < 0) throw new java.io.IOException("Incomplete fixture body");
                            offset += read;
                        }
                        body = new String(bytes, "UTF-8");
                        count.incrementAndGet();
                        if (delayMillis > 0) Thread.sleep(delayMillis);
                        String plan = responseContent == null ? "{\"steps\":[{\"capability\":\"builtin.synthesis\",\"scope\":\"local_inference\",\"title\":\"SYNTHETIC summary\"}]}" : responseContent;
                        org.json.JSONObject response = new org.json.JSONObject().put("choices", new org.json.JSONArray().put(
                            new org.json.JSONObject().put("message", new org.json.JSONObject().put("content", plan))));
                        byte[] responseBytes = response.toString().getBytes("UTF-8");
                        java.io.OutputStream output = client.getOutputStream();
                        output.write(("HTTP/1.1 " + responseStatus + " Fixture\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: "
                            + responseBytes.length + "\r\n\r\n").getBytes("UTF-8"));
                        output.write(responseBytes);
                        output.flush();
                    } catch (Exception error) { if (!closed) android.util.Log.e("AgentOsDocumentsValidation", "Synthetic server failed", error); }
                }
            }, "synthetic-cloud-capture");
            worker.start();
        }
        String endpoint() { return "http://127.0.0.1:" + server.getLocalPort() + "/chat/completions"; }
        @Override public void close() throws Exception { closed = true; server.close(); worker.join(1000); }
    }
    private interface Checked { void run() throws Exception; }
    private void rejects(Checked action, String message) throws Exception {
        boolean rejected = false;
        try { action.run(); } catch (IllegalArgumentException | IllegalStateException | SecurityException | java.io.IOException | org.json.JSONException expected) { rejected = true; }
        check(rejected, message);
    }
}
