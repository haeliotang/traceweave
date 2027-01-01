// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.Intent;
import android.os.Bundle;
import android.view.View;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.TextView;

/** Shown while an old database is upgraded; then the screen that was asked for opens. */
public final class StoreUpgradeActivity extends Activity {
    private static final String EXTRA_NEXT = "next";
    private boolean en;
    private ProgressBar progress;
    private TextView message;
    private Button retry;
    private Button accept;

    /** For the first line of a screen that uses the store. True if that screen must stop now. */
    static boolean redirect(Activity screen) {
        if (!StoreGate.needed(screen)) return false;
        // Without the flags of the original: the screen opens on top of this task.
        Intent next = new Intent(screen.getIntent()).setClass(screen, screen.getClass()).setFlags(0);
        screen.startActivity(new Intent(screen, StoreUpgradeActivity.class).putExtra(EXTRA_NEXT, next));
        screen.finish();
        return true;
    }

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        en = "en".equals(getSharedPreferences("agent_os_prefs", 0).getString("app_lang", "zh"));
        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackgroundColor(Ui.background(this));
        Ui.edgeToEdge(this);
        int side = Ui.dp(this, 16);
        root.setPadding(side, side, side, side);
        Ui.padForInsets(root, side, side, side, side);
        setContentView(root);
        root.addView(Ui.title(this, T.s("upgrade.title", en)));
        message = new TextView(this);
        message.setTextColor(Ui.text(this));
        message.setPadding(0, Ui.dp(this, 8), 0, Ui.dp(this, 16));
        root.addView(message);
        progress = new ProgressBar(this);
        root.addView(progress);
        retry = button(T.s("upgrade.retry", en), view -> start());
        root.addView(retry);
        accept = button(T.s("upgrade.accept_loss", en), null);
        root.addView(accept);
        start();
    }

    private Button button(String label, View.OnClickListener listener) {
        Button button = new Button(this);
        button.setText(label);
        button.setAllCaps(false);
        button.setOnClickListener(listener);
        return button;
    }

    private void start() {
        message.setText(T.s("upgrade.running", en));
        progress.setVisibility(View.VISIBLE);
        retry.setVisibility(View.GONE);
        accept.setVisibility(View.GONE);
        // If this screen is made again meanwhile, its thread waits in StoreGate for the same upgrade.
        new Thread(() -> {
            RuntimeException failure = null;
            try {
                StoreGate.prepare(getApplicationContext());
            } catch (RuntimeException error) {
                failure = error;
            }
            RuntimeException result = failure;
            runOnUiThread(() -> done(result));
        }, "store-upgrade").start();
    }

    private void done(RuntimeException failure) {
        if (isFinishing() || isDestroyed()) return;
        if (failure == null) {
            Intent next = getIntent().getParcelableExtra(EXTRA_NEXT);
            if (next != null) startActivity(next);
            finish();
            return;
        }
        progress.setVisibility(View.GONE);
        retry.setVisibility(View.VISIBLE);
        if (!(failure instanceof StorageKeyMissingException)) {
            message.setText(T.s("upgrade.failed", en));
            return;
        }
        long rows = ((StorageKeyMissingException) failure).rows;
        message.setText(T.format("upgrade.key_missing", en, rows));
        accept.setVisibility(View.VISIBLE);
        accept.setOnClickListener(view -> confirmLoss(rows));
    }

    private void confirmLoss(long rows) {
        AlertDialog dialog = new AlertDialog.Builder(this)
            .setView(Ui.dialogBody(this, T.s("upgrade.accept_loss", en),
                T.format("upgrade.accept_loss_confirm", en, rows), 13))
            .setNegativeButton(T.s("common.cancel", en), null)
            .setPositiveButton(T.s("upgrade.accept_loss", en), (inner, which) -> {
                try {
                    StoreUpgrade.acceptLostStorageKey(this);
                    start();
                } catch (IllegalStateException error) {
                    message.setText(T.s("upgrade.failed", en));
                }
            })
            .create();
        dialog.show();
        Ui.themeDialog(dialog, this);
    }
}
