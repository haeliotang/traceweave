// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import android.app.AlertDialog;
import android.text.InputType;
import android.view.Gravity;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.EditText;
import android.widget.ScrollView;
import android.widget.TextView;

/** Settings sheet and service toggles, extracted from MainActivity. */
final class SettingsPanel {
    private final MainActivity host;
    private TextView activityStatus;
    private TextView traceweaveStatus;
    private Button traceweaveToggleButton;
    private TextView cloudModelStatus;
    private Button cloudModelConfigButton;

    SettingsPanel(MainActivity host) {
        this.host = host;
    }

    void setRecoveryMessage(String message) {
        if (activityStatus != null) activityStatus.setText(message);
    }

    void show() {
        boolean en = host.english();
        AlertDialog.Builder builder = new AlertDialog.Builder(host);
        ScrollView scroll = new ScrollView(host);
        LinearLayout root = new LinearLayout(host);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setPadding(host.dpRef(16), host.dpRef(10), host.dpRef(16), host.dpRef(8));
        root.setBackgroundColor(Ui.background(host));
        AutoSyncScheduler.apply(host, host.storeRef().syncAutoEnabled(), AutoSyncScheduler.DEFAULT_INTERVAL_MS);

        LinearLayout titleRow = IconFactory.createHeaderWithIcon(host, IconFactory.IconType.SHIELD,
                T.s("settingspanel.1", en), 0xFF334155, 16);
        root.addView(titleRow);
        java.util.List<AgentStore.AgentLink> agents = ScreenRead.orNull(() -> host.storeRef().listAgentLinks());
        if (agents == null) root.addView(Ui.meta(host, T.s("store.busy", en)));
        if (agents != null && !agents.isEmpty()) {
            root.addView(Ui.section(host, T.s("settings.section_agents", en)));
            for (AgentStore.AgentLink link : agents) {
                LinearLayout row = new LinearLayout(host);
                row.setOrientation(LinearLayout.HORIZONTAL);
                TextView label = new TextView(host);
                String shortSigner = link.signer == null ? "" : link.signer.substring(0, Math.min(12, link.signer.length()));
                label.setText(link.packageName + "\n" + shortSigner);
                label.setTextSize(11);
                label.setTextColor(Ui.muted(host));
                row.addView(label, new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1));
                Button revoke = new Button(host);
                revoke.setText(T.s("settings.revoke_agent", en));
                revoke.setAllCaps(false);
                revoke.setTextSize(11);
                revoke.setOnClickListener(view -> {
                    SubstrateService.revokeAgent(link.identity);
                    host.storeRef().forgetAgentLink(link.identity);
                    host.toast(T.s("settings.agent_revoked", en));
                    host.refreshAfterSync();
                });
                row.addView(revoke, new LinearLayout.LayoutParams(host.dpRef(120), host.dpRef(40)));
                root.addView(row);
            }
        }
        root.addView(Ui.section(host, T.s("settings.section_data", en)));

        int unreadable = host.storeRef().countUnreadableRows();
        if (unreadable > 0) {
            TextView warning = new TextView(host);
            warning.setText(T.format("settings.unreadable_rows", en, unreadable));
            warning.setTextSize(12);
            warning.setTextColor(0xFFB91C1C);
            warning.setPadding(0, host.dpRef(4), 0, host.dpRef(4));
            root.addView(warning);
            Button reset = new Button(host);
            reset.setText(T.s("settings.reset_database", en));
            reset.setAllCaps(false);
            reset.setTextSize(12);
            reset.setBackgroundColor(Ui.secondaryBg(host));
            reset.setTextColor(Ui.secondaryFg(host));
            reset.setOnClickListener(view -> new AlertDialog.Builder(host)
                .setMessage(T.s("settings.reset_database_confirm", en))
                .setNegativeButton(T.s("common.cancel", en), null)
                .setPositiveButton(T.s("settings.reset_database", en), (dialog, which) -> {
                    try {
                        host.storeRef().resetLocalDatabase();
                    } catch (IllegalStateException error) {
                        host.failWith(error);
                        return;
                    }
                    host.restartForReset();
                })
                .show());
            root.addView(reset, new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, host.dpRef(48)));
        }

        LinearLayout archiveActions = new LinearLayout(host);
        archiveActions.setOrientation(LinearLayout.HORIZONTAL);
        archiveActions.setPadding(0, host.dpRef(10), 0, host.dpRef(6));
        TextView migration = new TextView(host);
        migration.setText(T.s("settings.migration_note", en));
        migration.setTextSize(11);
        migration.setTextColor(Ui.muted(host));
        migration.setPadding(0, host.dpRef(2), 0, host.dpRef(6));
        root.addView(migration);
        host.addActionButton(archiveActions, T.s("settingspanel.2", en), view -> host.confirmExportScope());
        host.addActionButton(archiveActions, T.s("settingspanel.3", en), view -> host.chooseArchiveToImport());
        root.addView(archiveActions);

        LinearLayout notificationRow = new LinearLayout(host);
        notificationRow.setOrientation(LinearLayout.HORIZONTAL);
        boolean notificationGranted = host.notificationsGranted();
        TextView notificationState = new TextView(host);
        notificationState.setText(T.s(notificationGranted ? "settings.notify_on" : "settings.notify_off", en));
        notificationState.setTextSize(11);
        notificationState.setTextColor(Ui.muted(host));
        notificationState.setPadding(0, host.dpRef(6), host.dpRef(8), host.dpRef(6));
        notificationRow.addView(notificationState);
        if (!notificationGranted) {
            host.addActionButton(notificationRow, T.s("settingspanel.4", en),
                view -> host.maybeRequestNotificationPermission(true));
        }
        root.addView(notificationRow);
        activityStatus = new TextView(host);
        activityStatus.setText(T.s("settings.note_export", en));
        activityStatus.setTextSize(10);
        activityStatus.setTextColor(Ui.muted(host));
        activityStatus.setPadding(0, host.dpRef(2), 0, 0);
        root.addView(activityStatus);

        root.addView(Ui.section(host, T.s("settings.section_sync", en)));


        LinearLayout pairingRow = new LinearLayout(host);
        pairingRow.setOrientation(LinearLayout.HORIZONTAL);
        TextView pairingState = new TextView(host);
        Integer paired = ScreenRead.orNull(() -> host.storeRef().pairingCount());
        pairingState.setText(paired == null ? T.s("store.busy", en) : T.format("settings.paired_count", en, paired));
        pairingState.setTextSize(11);
        pairingState.setTextColor(Ui.muted(host));
        pairingState.setPadding(0, host.dpRef(6), host.dpRef(8), host.dpRef(6));
        pairingRow.addView(pairingState);
        host.addActionButton(pairingRow, T.s("settingspanel.5", en), view -> host.showPairingDialog());
        host.addActionButton(pairingRow, T.s("settingspanel.6", en), view -> host.showPairingList());
        root.addView(pairingRow);

        Integer removed = ScreenRead.orNull(() -> host.storeRef().droppedPairings());
        if (removed != null && removed > 0) {
            TextView dropped = new TextView(host);
            dropped.setText(T.format("pair.dropped_message", en, removed));
            dropped.setTextSize(12);
            dropped.setTextColor(0xFFB45309);
            root.addView(dropped);
        }

        root.addView(host.syncPanelRef().settingsSection(en));

        root.addView(Ui.section(host, T.s("settings.section_services", en)));

        traceweaveStatus = new TextView(host);
        traceweaveStatus.setTextSize(12);
        root.addView(traceweaveStatus);

        traceweaveToggleButton = host.createCompactActionButton(T.s("settingspanel.7", en), 0xFFF1F5F9, 0xFF334155, view -> toggleTraceweaveProvider());
        host.persistentButtons.add(traceweaveToggleButton);
        LinearLayout.LayoutParams tfLp = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, host.dpRef(34));
        tfLp.setMargins(0, host.dpRef(4), 0, host.dpRef(10));
        root.addView(traceweaveToggleButton, tfLp);
        refreshTraceweave();

        cloudModelStatus = new TextView(host);
        cloudModelStatus.setTextSize(12);
        root.addView(cloudModelStatus);

        cloudModelConfigButton = host.createCompactActionButton(T.s("settingspanel.8", en), 0xFFF1F5F9, 0xFF334155, view -> promptCloudModelConfig());
        host.persistentButtons.add(cloudModelConfigButton);
        LinearLayout.LayoutParams cmLp = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, host.dpRef(34));
        cmLp.setMargins(0, host.dpRef(4), 0, host.dpRef(4));
        root.addView(cloudModelConfigButton, cmLp);
        refreshCloud();

        root.addView(Ui.section(host, T.s("settings.section_about", en)));
        TextView sourceLine = new TextView(host);
        sourceLine.setText(T.format("settings.source_line", en, sourceLabel(en)));
        sourceLine.setTextSize(11);
        sourceLine.setTextColor(Ui.muted(host));
        sourceLine.setPadding(0, host.dpRef(2), 0, host.dpRef(6));
        root.addView(sourceLine);
        Button sourceButton = host.createCompactActionButton(T.s("settings.source_button", en),
            0xFFF1F5F9, 0xFF334155, view -> openSource());
        root.addView(sourceButton, new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, host.dpRef(34)));

        scroll.addView(root);
        builder.setView(scroll);
        builder.setPositiveButton(T.s("settingspanel.9", en), null);
        AlertDialog dialog = builder.create();
        dialog.show();
        // Settings carry several sections; a full-height surface keeps them readable
        // instead of squeezing them into a small floating card.
        if (dialog.getWindow() != null) {
            dialog.getWindow().setLayout(android.view.ViewGroup.LayoutParams.MATCH_PARENT,
                android.view.ViewGroup.LayoutParams.MATCH_PARENT);
        }
        if (Ui.dark(host) && dialog.getWindow() != null) {
            dialog.getWindow().setBackgroundDrawable(new android.graphics.drawable.ColorDrawable(Ui.background(host)));
            if (dialog.getButton(AlertDialog.BUTTON_POSITIVE) != null)
                dialog.getButton(AlertDialog.BUTTON_POSITIVE).setTextColor(0xFF7DD3FC);
        }
    }

    void toggleTraceweaveProvider() {
        boolean en = host.english();
        if (host.capabilityBrokerRef().isTraceweaveEnabled()) {
            new AlertDialog.Builder(host)
                .setTitle(T.s("settingspanel.10", en))
                .setMessage(T.s("settingspanel.11", en))
                .setNegativeButton(T.s("settingspanel.12", en), null)
                .setPositiveButton(T.s("settingspanel.13", en), (dialog, which) -> {
                    try {
                        host.capabilityBrokerRef().setTraceweaveEnabled(false);
                        refreshTraceweave();
                        host.refreshAfterSync();
                    } catch (Exception error) {
                        host.failWith(error);
                    }
                })
                .show();
            return;
        }
        if (!host.capabilityBrokerRef().canEnableTraceweave()) {
            host.toast(T.s("settingspanel.14", en));
            return;
        }
        new AlertDialog.Builder(host)
            .setTitle(T.s("settingspanel.15", en))
            .setMessage(T.s("settingspanel.16", en))
            .setNegativeButton(T.s("settingspanel.17", en), null)
            .setPositiveButton(T.s("settingspanel.18", en), (dialog, which) -> {
                try {
                    host.capabilityBrokerRef().setTraceweaveEnabled(true);
                    refreshTraceweave();
                    host.refreshAfterSync();
                } catch (Exception error) {
                    host.failWith(error);
                }
            })
            .show();
    }

    void refreshTraceweave() {
        if (traceweaveStatus == null || traceweaveToggleButton == null || host.capabilityBrokerRef() == null) return;
        boolean en = host.english();
        boolean enabled = host.capabilityBrokerRef().isTraceweaveEnabled();
        boolean trustedService = host.capabilityBrokerRef().canEnableTraceweave();
        traceweaveToggleButton.setText(enabled ? (T.s("settingspanel.19", en)) : (T.s("settingspanel.20", en)));
        traceweaveStatus.setText(enabled
            ? trustedService ? (T.s("settingspanel.21", en))
                : (T.s("settingspanel.22", en))
            : (T.s("settingspanel.23", en)));
    }

    void refreshCloud() {
        if (cloudModelStatus == null || cloudModelConfigButton == null) return;
        boolean en = host.english();
        CloudModelConfig config = CloudModelConfig.load(host);
        cloudModelConfigButton.setText(config.enabled
            ? (T.s("settingspanel.24", en))
            : (T.s("settingspanel.25", en)));
        cloudModelStatus.setText(config.enabled
            ? T.format("settings.cloud_configured", en, config.modelName)
            : (T.s("settings.cloud_planning_is_disabled_task_planni", en)));
        if (CloudModelConfig.needsApiKeyAgain(host))
            cloudModelStatus.append("\n" + T.s("settings.api_key_again", en));
    }

    void promptCloudModelConfig() {
        boolean en = host.english();
        CloudModelConfig current = CloudModelConfig.load(host);
        LinearLayout fields = new LinearLayout(host);
        fields.setOrientation(LinearLayout.VERTICAL);
        fields.setPadding(host.dpRef(24), host.dpRef(8), host.dpRef(24), 0);

        final android.widget.CheckBox enabledCheck = new android.widget.CheckBox(host);
        enabledCheck.setText(T.s("settingspanel.26", en));
        enabledCheck.setChecked(current.enabled);
        fields.addView(enabledCheck);

        final EditText urlInput = Ui.input(host, T.s("settingspanel.27", en));
        urlInput.setText(current.endpointUrl);
        fields.addView(urlInput);

        final EditText keyInput = Ui.input(host, T.s("settingspanel.28", en));
        keyInput.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_PASSWORD);
        // The stored key is never put back on screen.
        final boolean keyStored = !current.apiKey.isEmpty();
        if (keyStored) keyInput.setHint(T.s("settings.api_key_kept", en));
        fields.addView(keyInput);
        final android.widget.CheckBox removeKey = new android.widget.CheckBox(host);
        removeKey.setText(T.s("settings.api_key_remove", en));
        if (keyStored) fields.addView(removeKey);

        final boolean[] keyVisible = {false};
        final Button toggleKeyVisBtn = new Button(host);
        toggleKeyVisBtn.setText(T.s("settingspanel.29", en));
        toggleKeyVisBtn.setTextSize(11);
        toggleKeyVisBtn.setTextColor(0xFF0284C7);
        toggleKeyVisBtn.setBackgroundColor(0x00000000);
        toggleKeyVisBtn.setGravity(Gravity.START | Gravity.CENTER_VERTICAL);
        toggleKeyVisBtn.setPadding(0, host.dpRef(2), 0, host.dpRef(4));
        toggleKeyVisBtn.setOnClickListener(v -> {
            keyVisible[0] = !keyVisible[0];
            if (keyVisible[0]) {
                keyInput.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD);
                toggleKeyVisBtn.setText(T.s("settingspanel.30", en));
            } else {
                keyInput.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_PASSWORD);
                toggleKeyVisBtn.setText(T.s("settingspanel.31", en));
            }
            keyInput.setSelection(keyInput.getText().length());
        });
        fields.addView(toggleKeyVisBtn);

        final EditText modelInput = Ui.input(host, T.s("settingspanel.32", en));
        modelInput.setText(current.modelName);
        fields.addView(modelInput);

        AlertDialog cloudDialog = new AlertDialog.Builder(host)
            .setTitle(T.s("settingspanel.33", en))
            .setMessage(T.s("settings.saving_this_configuration_sends_no_tas", en))
            .setView(fields)
            .setNegativeButton(T.s("settingspanel.34", en), null)
            .setPositiveButton(T.s("settingspanel.35", en), (dialog, which) -> {
                String endpointUrl = urlInput.getText().toString();
                if (enabledCheck.isChecked() && !CloudModelClient.isAllowedEndpointUrl(endpointUrl)) {
                    host.toast(T.s("settings.use_https_for_cloud_endpoints_http_is", en));
                    return;
                }
                String apiKey = keyInput.getText().toString().trim();
                keyInput.setText("");
                boolean keyDropped = false;
                if (apiKey.isEmpty() && keyStored && !removeKey.isChecked()) {
                    if (EndpointName.same(CloudModelClient.normalizeEndpointUrl(endpointUrl),
                            CloudModelClient.normalizeEndpointUrl(current.endpointUrl))) apiKey = current.apiKey;
                    else keyDropped = true;
                }
                CloudModelConfig updated = new CloudModelConfig(
                    enabledCheck.isChecked(),
                    endpointUrl,
                    apiKey,
                    modelInput.getText().toString(),
                    CloudModelConfig.DEFAULT_TIMEOUT_MILLIS,
                    CloudModelConfig.DEFAULT_TEMPERATURE
                );
                if (!updated.save(host)) {
                    host.toast(T.s("settings.could_not_protect_the_api_key_with_and", en));
                    return;
                }
                refreshCloud();
                host.toast(T.s(keyDropped ? "settings.api_key_not_moved" : "settingspanel.36", en));
            })
            .create();
        cloudDialog.show();
        Ui.themeDialog(cloudDialog, host);
    }


    /** Build-configuration values first, then a runtime preference, then the default. */
    private String sourceRepository() {
        String configured = host.getSharedPreferences("agent_os_prefs", 0).getString("source_repository", "");
        if (configured != null && !configured.isEmpty()) return configured;
        try {
            return host.getResources().getString(
                host.getResources().getIdentifier("source_repository", "string", host.getPackageName()));
        } catch (Exception ignored) {
            return SourceInfo.DEFAULT_REPOSITORY;
        }
    }

    private String sourceCommit() {
        String configured = host.getSharedPreferences("agent_os_prefs", 0).getString("source_commit", "");
        if (configured != null && !configured.isEmpty()) return configured;
        try {
            return host.getResources().getString(
                host.getResources().getIdentifier("source_commit", "string", host.getPackageName()));
        } catch (Exception ignored) {
            return "";
        }
    }

    private String sourceVersion() {
        try {
            return host.getPackageManager().getPackageInfo(host.getPackageName(), 0).versionName;
        } catch (Exception ignored) {
            return "";
        }
    }

    /** Version, licence and the AGPL section 13 link to the running build's source. */
    private String sourceLabel(boolean en) {
        String version = sourceVersion();
        return (version == null || version.isEmpty() ? "" : version + " · ") + SourceInfo.LICENSE + " · "
            + SourceInfo.url(sourceRepository(), version, sourceCommit());
    }

    private void openSource() {
        try {
            String url = SourceInfo.url(sourceRepository(), sourceVersion(), sourceCommit());
            host.startActivity(new android.content.Intent(android.content.Intent.ACTION_VIEW,
                android.net.Uri.parse(url)));
        } catch (Exception error) {
            host.toast(T.s("settings.source_unavailable", host.english()));
        }
    }
}
