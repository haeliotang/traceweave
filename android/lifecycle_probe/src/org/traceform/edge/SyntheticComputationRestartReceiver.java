// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave.edge;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import java.io.File;
import java.nio.file.Files;
import org.json.JSONObject;

/**
 * Synthetic interrupted reservation; no MPC child, score or private model. The host makes, signs and
 * uploads the request (scripts/verify_computation_restart_usb.py): the app cannot sign an approval.
 */
public final class SyntheticComputationRestartReceiver extends BroadcastReceiver {
    private static final String PIN = "ba00463c74f7899a069305ab7edf8041234dea76ae6fb5a430182191c924dca2";
    @Override public void onReceive(Context context, Intent intent) {
        JSONObject report = new JSONObject();
        try {
            String phase = intent.getStringExtra("phase");
            File request = new File(context.getFilesDir(), ("completed_replay".equals(phase) || "aborted_replay".equals(phase))
                ? "private_uniform16" : "restart_computation_request");
            File ledger = new File(context.getFilesDir(), "computation_sessions.bin");
            if ("reserve".equals(phase)) {
                if (ledger.exists()) throw new IllegalStateException("fresh isolated reservation required");
                try (AlignmentQueryLease lease = AlignmentQueryLease.acquire(context.getFilesDir())) {
                    byte[] bindings = OwnerAuthentication.verifyComputation(request, PIN, OwnerAuthentication.readOwners(request, "owner"));
                    byte[] session = java.util.Arrays.copyOfRange(bindings, 0, 32); session[31] = bindings[32];
                    ComputationSessions.reserve(context.getFilesDir(), session, lease);
                }
                report.put("reservation_bytes", ledger.length()).put("passed", ledger.length() == 32);
            } else if ("replay".equals(phase) || "completed_replay".equals(phase) || "aborted_replay".equals(phase)) {
                byte[] before = Files.readAllBytes(ledger.toPath());
                boolean rejected = false;
                try {
                    // Unusable input and command establish that replay rejection
                    // happens before admission, circuit access or child creation.
                    UniformPrivateAlignment.computeApproved(context, null, null, request, OwnerAuthentication.readOwners(request, "owner"), null);
                } catch (SecurityException error) {
                    rejected = "replayed computation session".equals(error.getMessage());
                }
                boolean unchanged = java.util.Arrays.equals(before, Files.readAllBytes(ledger.toPath()));
                boolean noSnapshot = true;
                for (File file : context.getCacheDir().listFiles()) if (file.getName().startsWith("private-circuit-")) noSnapshot = false;
                report.put("replay_rejected", rejected).put("ledger_unchanged", unchanged)
                    .put("no_circuit_snapshot", noSnapshot).put("passed", rejected && unchanged && noSnapshot);
            } else throw new IllegalArgumentException("reserve, replay, completed_replay or aborted_replay phase required");
            report.put("phase", phase).put("pid", android.os.Process.myPid());
        } catch (Exception error) {
            try { report.put("passed", false).put("error", error.toString()); } catch (Exception ignored) {}
        }
        try {
            report.put("nonce", intent.getStringExtra("nonce"))
                .put("scope", "aborted_replay".equals(intent.getStringExtra("phase"))
                    ? "synthetic_running_resource_abort_restart_replay_not_system_LMK"
                    : "completed_replay".equals(intent.getStringExtra("phase"))
                    ? "synthetic_completed_unknown_score_computation_restart_replay_not_private_proof"
                    : "synthetic_interrupted_unknown_score_reservation_not_completed_MPC_or_private_proof")
                .put("actuator_calls", 0).put("collection_started", false);
            NativeVerificationJob.write(new File(context.getFilesDir(), "computation_restart.json"), report);
        } catch (Exception error) { android.util.Log.e("TraceformProbe", "computation restart receipt failed", error); }
    }
}
