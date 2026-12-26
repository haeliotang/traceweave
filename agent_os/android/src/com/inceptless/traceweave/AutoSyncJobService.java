// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import android.app.job.JobParameters;
import android.app.job.JobService;
import android.os.Handler;
import android.os.Looper;

/** One background sync attempt per scheduled window; never runs the model. */
public final class AutoSyncJobService extends JobService {
    private final Handler handler = new Handler(Looper.getMainLooper());
    private volatile boolean stopped;

    @Override public boolean onStartJob(JobParameters params) {
        stopped = false;
        new Thread(() -> {
            try {
                AutoSync.runOnce(this);
            } finally {
                handler.post(() -> {
                    if (!stopped) jobFinished(params, false);
                });
            }
        }, "auto-sync").start();
        return true;
    }

    @Override public boolean onStopJob(JobParameters params) {
        stopped = true;
        return true;
    }
}
