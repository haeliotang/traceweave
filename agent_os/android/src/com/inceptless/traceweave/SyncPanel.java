// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import android.app.AlertDialog;
import android.view.Gravity;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.TextView;

/** Sync and pairing screens. */
final class SyncPanel {
    private static final long DISCOVERY_MS = 6_000L;
    /** Covers the wait, the connection and the typing. */
    private static final long PAIR_MS = 180_000L;
    private static final long SERVE_MS = 120_000L;
    private static final long DIAL_MS = 60_000L;

    private final MainActivity host;
    private boolean autoSyncAttempted;

    SyncPanel(MainActivity host) {
        this.host = host;
    }

    LinearLayout settingsSection(boolean en) {
        LinearLayout syncRow = new LinearLayout(host);
        syncRow.setOrientation(LinearLayout.VERTICAL);
        TextView syncState = new TextView(host);
        Integer pairedNow = ScreenRead.orNull(() -> host.storeRef().pairingCount());
        syncState.setText((T.s("sync.sync", en)) + (!SyncTransport.available()
            ? (T.s("sync.runtime_unavailable_in_this_build", en))
            : pairedNow == null ? T.s("store.busy", en) : T.format("sync.paired_devices", en, pairedNow)));
        syncState.setTextSize(11);
        syncState.setTextColor(0xFF64748B);
        syncState.setPadding(0, host.dpRef(6), 0, host.dpRef(2));
        syncRow.addView(syncState);

        LinearLayout syncButtons = new LinearLayout(host);
        syncButtons.setOrientation(LinearLayout.HORIZONTAL);
        host.addActionButton(syncButtons, T.s("sync.wait_peer", en), view -> startSyncServe(en));
        host.addActionButton(syncButtons, T.s("sync.now", en), view -> startSyncDial(en));
        syncRow.addView(syncButtons);

        android.widget.CheckBox autoSync = new android.widget.CheckBox(host);
        Button intervalButton = compact(T.format("sync.interval_button", en, intervalLabel(host.storeRef().syncAutoIntervalMs())), view -> {
            long[] options = {15 * 60 * 1000L, 60 * 60 * 1000L, 6 * 60 * 60 * 1000L};
            long current = host.storeRef().syncAutoIntervalMs();
            int next = 0;
            for (int index = 0; index < options.length; index++) if (options[index] == current) next = (index + 1) % options.length;
            host.storeRef().setSyncAutoIntervalMs(options[next]);
            AutoSyncScheduler.apply(host, host.storeRef().syncAutoEnabled(), options[next]);
            ((Button) view).setText(T.format("sync.interval_button", en, intervalLabel(options[next])));
        });
        TextView lastAuto = new TextView(host);
        String lastEvent = ScreenRead.orNull(() -> host.storeRef().lastAutoSyncEvent());
        lastAuto.setText(lastEvent == null ? T.s("store.busy", en) : lastEvent.isEmpty()
            ? T.s("sync.auto_never", en)
            : T.format("sync.auto_last", en, lastEvent.substring(0, lastEvent.indexOf('\t')).replace("sync_auto_", "")));
        lastAuto.setTextSize(11);
        lastAuto.setTextColor(Ui.muted(host));
        lastAuto.setPadding(0, host.dpRef(4), 0, 0);
        syncRow.addView(lastAuto);

        autoSync.setText(T.s("sync.auto", en));
        autoSync.setTextSize(11);
        autoSync.setTextColor(0xFF64748B);
        autoSync.setChecked(host.storeRef().syncAutoEnabled());
        autoSync.setOnCheckedChangeListener((button, checked) -> {
            if (checked) {
                AlertDialog enableDialog = new AlertDialog.Builder(host)
                    .setView(Ui.dialogBody(host, T.s("sync.enable_title", en), T.s("sync.enable_message", en), 13))
                    .setNegativeButton(T.s("common.cancel", en), (dialog, which) -> button.setChecked(false))
                    .setPositiveButton(T.s("common.enable", en), (dialog, which) -> {
                        host.storeRef().setSyncAutoEnabled(true);
                        AutoSyncScheduler.apply(host, true, AutoSyncScheduler.DEFAULT_INTERVAL_MS);
                    })
                    .setOnCancelListener(dialog -> button.setChecked(false))
                    .create();
                enableDialog.show();
                Ui.themeDialog(enableDialog, host);
            } else {
                host.storeRef().setSyncAutoEnabled(false);
                AutoSyncScheduler.apply(host, false, AutoSyncScheduler.DEFAULT_INTERVAL_MS);
            }
        });
        syncRow.addView(autoSync);
        LinearLayout.LayoutParams intervalLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, host.dpRef(40));
        intervalLp.setMargins(host.dpRef(6), 0, 0, 0);
        syncRow.addView(intervalButton, intervalLp);
        return syncRow;
    }

    void showPairingDialog() {
        boolean en = host.english();
        if (!SyncTransport.available()) { host.toast(T.s("sync.no_runtime", en)); return; }
        LinearLayout holder = new LinearLayout(host);
        holder.setOrientation(LinearLayout.VERTICAL);
        holder.setPadding(host.dpRef(24), host.dpRef(8), host.dpRef(24), 0);
        TextView heading = Ui.title(host, T.s("pair.title", en));
        heading.setTextSize(14);
        holder.addView(heading);
        TextView note = new TextView(host);
        note.setText(T.s("pair.how", en));
        note.setTextSize(12);
        note.setTextColor(Ui.text(host));
        holder.addView(note);
        EditText address = new EditText(host);
        address.setHint(T.s("pair.address_hint", en));
        AlertDialog dialog = new AlertDialog.Builder(host)
            .setView(holder)
            .setNegativeButton(T.s("common.cancel", en), null)
            .create();
        holder.addView(compact(T.s("pair.wait", en), view -> { dialog.dismiss(); startPairServe(en); }));
        holder.addView(compact(T.s("pair.find", en), view -> { dialog.dismiss(); startPairDiscovery(en); }));
        holder.addView(address);
        holder.addView(compact(T.s("pair.connect", en), view -> {
            AddressParser.Address target = AddressParser.parse(address.getText().toString());
            if (target == null) { host.toast(T.s("sync.enter_host_port", en)); return; }
            dialog.dismiss();
            startPairDial(target, en);
        }));
        dialog.show();
        Ui.themeDialog(dialog, host);
    }

    void maybeAutoSync() {
        if (autoSyncAttempted || host.storeRef() == null) return;
        try {
            if (!host.storeRef().syncAutoEnabled() || !SyncTransport.available()) return;
            AgentStore.Pairing target = AutoSync.pick(host.storeRef());
            if (target == null) return;
            autoSyncAttempted = true;
            dial(target, host.storeRef().syncCursor(target.deviceId), host.english());
        } catch (RuntimeException error) {
            host.toast(ErrorText.describe(error, host.english()));
        }
    }

    private Button compact(String label, android.view.View.OnClickListener listener) {
        Button button = new Button(host);
        button.setText(label);
        button.setAllCaps(false);
        button.setTextSize(12);
        button.setOnClickListener(listener);
        LinearLayout.LayoutParams params = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, host.dpRef(40));
        params.setMargins(0, host.dpRef(4), 0, 0);
        button.setLayoutParams(params);
        return button;
    }

    private interface Session {
        /** Runs off the UI thread and returns the text to show. */
        String run() throws Exception;
    }

    /** One session at a time: they share a port, and a user can answer only one code prompt. */
    private static final java.util.concurrent.atomic.AtomicBoolean RUNNING =
        new java.util.concurrent.atomic.AtomicBoolean();

    private void start(boolean en, String notice, Session session) {
        if (!SyncTransport.available()) { host.toast(T.s("sync.no_runtime", en)); return; }
        if (!RUNNING.compareAndSet(false, true)) { host.toast(T.s("sync.busy", en)); return; }
        host.toast(notice);
        new Thread(() -> {
            String text;
            boolean damaged = false;
            try {
                text = session.run();
            } catch (Exception | LinkageError error) {
                damaged = error instanceof DeviceIdentity.DamagedException;
                text = ErrorText.session(error, en);
            } finally {
                RUNNING.set(false);
            }
            final String message = text;
            final boolean replace = damaged;
            host.uiRef().post(() -> {
                if (host.isDestroyedRef()) return;
                host.refreshAfterSync();
                if (replace) offerNewIdentity(en);
                else host.toast(message);
            });
        }, "sync-session").start();
    }

    private DeviceIdentity identity(boolean create) throws Exception {
        int pairings = host.storeRef().pairingCount();
        return create ? DeviceIdentity.openOrCreate(host, pairings) : DeviceIdentity.open(host, pairings);
    }

    /** Only the user can give up an identity; paired devices will not accept the new one. */
    private void offerNewIdentity(boolean en) {
        AlertDialog dialog = new AlertDialog.Builder(host)
            .setView(Ui.dialogBody(host, T.s("identity.damaged_title", en), T.s("identity.damaged_message", en), 13))
            .setNegativeButton(T.s("common.cancel", en), null)
            .setPositiveButton(T.s("identity.replace", en), (inner, which) ->
                start(en, T.s("identity.replacing", en), () -> {
                    host.storeRef().deleteAllPairings();
                    DeviceIdentity.replace(host);
                    return T.s("identity.replaced", en);
                }))
            .create();
        dialog.show();
        Ui.themeDialog(dialog, host);
    }

    private android.net.wifi.WifiManager.MulticastLock acquireMulticastLock() {
        try {
            android.net.wifi.WifiManager wifi = (android.net.wifi.WifiManager)
                host.getApplicationContext().getSystemService(android.content.Context.WIFI_SERVICE);
            if (wifi == null) return null;
            android.net.wifi.WifiManager.MulticastLock lock = wifi.createMulticastLock("traceweave-mdns");
            lock.setReferenceCounted(false);
            lock.acquire();
            return lock;
        } catch (RuntimeException error) {
            return null;
        }
    }

    private void startPairDiscovery(boolean en) {
        start(en, T.s("sync.searching", en), () -> {
            android.net.wifi.WifiManager.MulticastLock lock = acquireMulticastLock();
            final java.util.List<SyncActions.Found> found;
            try {
                found = SyncActions.found(SyncTransport.discover(DISCOVERY_MS));
            } finally {
                if (lock != null) lock.release();
            }
            if (found.isEmpty()) return T.s("sync.none_found", en);
            host.uiRef().post(() -> {
                if (host.isDestroyedRef()) return;
                String[] labels = new String[found.size()];
                for (int index = 0; index < labels.length; index++) labels[index] = found.get(index).label();
                new AlertDialog.Builder(host)
                    .setTitle(T.s("sync.pick_device", en))
                    .setItems(labels, (dialog, which) -> startPairDial(found.get(which).address, en))
                    .setNegativeButton(T.s("common.cancel", en), null)
                    .show();
            });
            return T.s("sync.pick_device", en);
        });
    }

    private void startPairDial(AddressParser.Address address, boolean en) {
        start(en, T.s("sync.pairing", en), () -> {
            SyncPairing.dial(host.storeRef(), identity(true), address, new CodePrompt(en), PAIR_MS);
            return T.s("pair.done", en);
        });
    }

    private void startPairServe(boolean en) {
        start(en, T.s("sync.waiting_other", en), () -> {
            android.net.wifi.WifiManager.MulticastLock lock = acquireMulticastLock();
            try {
                SyncPairing.serve(host.storeRef(), identity(true), SyncTransport.PAIR_PORT, new CodePrompt(en), PAIR_MS);
            } finally {
                if (lock != null) lock.release();
            }
            return T.s("pair.done", en);
        });
    }

    /**
     * Shows only the six digits of this device and asks for the other six. The two halves are
     * different, so the user cannot copy what is on this screen.
     */
    private final class CodePrompt implements SyncTransport.PairPrompt {
        private final boolean en;
        private final long deadline = android.os.SystemClock.elapsedRealtime() + PAIR_MS;
        private boolean asked;

        CodePrompt(boolean en) {
            this.en = en;
        }

        @Override public String ask(String shown, int attemptsLeft) {
            final boolean again = asked;
            asked = true;
            final java.util.concurrent.CountDownLatch answered = new java.util.concurrent.CountDownLatch(1);
            final java.util.concurrent.atomic.AtomicReference<String> typed =
                new java.util.concurrent.atomic.AtomicReference<>();
            final java.util.concurrent.atomic.AtomicReference<AlertDialog> open =
                new java.util.concurrent.atomic.AtomicReference<>();
            host.uiRef().post(() -> {
                if (host.isDestroyedRef()) { answered.countDown(); return; }
                open.set(showCode(shown, again, attemptsLeft, typed, answered));
            });
            try {
                while (!answered.await(500, java.util.concurrent.TimeUnit.MILLISECONDS)) {
                    if (host.isDestroyedRef() || android.os.SystemClock.elapsedRealtime() > deadline) {
                        host.uiRef().post(() -> { if (open.get() != null) open.get().dismiss(); });
                        return null;
                    }
                }
            } catch (InterruptedException error) {
                Thread.currentThread().interrupt();
                return null;
            }
            return typed.get();
        }

        private AlertDialog showCode(String shown, boolean again, int attemptsLeft,
                                     java.util.concurrent.atomic.AtomicReference<String> typed,
                                     java.util.concurrent.CountDownLatch answered) {
            LinearLayout body = new LinearLayout(host);
            body.setOrientation(LinearLayout.VERTICAL);
            body.setPadding(host.dpRef(16), host.dpRef(8), host.dpRef(16), 0);
            TextView heading = Ui.title(host, T.s("pair.compare", en));
            heading.setTextSize(14);
            body.addView(heading);
            TextView digits = new TextView(host);
            digits.setText(T.format("pair.this_code", en, shown));
            digits.setTextSize(16);
            digits.setTextColor(Ui.text(host));
            digits.setPadding(0, host.dpRef(4), 0, 0);
            body.addView(digits);
            TextView note = new TextView(host);
            note.setText(again ? T.format("pair.code_wrong", en, attemptsLeft) : T.s("pair.code_note", en));
            note.setTextSize(12);
            note.setTextColor(again ? 0xFFB91C1C : Ui.muted(host));
            body.addView(note);
            EditText input = Ui.input(host, T.s("pair.type_code", en));
            input.setInputType(android.text.InputType.TYPE_CLASS_NUMBER);
            input.setFilters(new android.text.InputFilter[]{new android.text.InputFilter.LengthFilter(6)});
            body.addView(input);
            AlertDialog dialog = new AlertDialog.Builder(host)
                .setView(body)
                .setNegativeButton(T.s("common.cancel", en), null)
                .setPositiveButton(T.s("pair.confirm", en), null)
                .setOnDismissListener(inner -> answered.countDown())
                .create();
            dialog.setCanceledOnTouchOutside(false);
            dialog.show();
            Ui.themeDialog(dialog, host);
            // An incomplete code must not use up an attempt, so the dialog stays open.
            dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener(view -> {
                String value = input.getText().toString().trim();
                if (!SyncPairing.validCode(value)) { host.toast(T.s("pair.code_six", en)); return; }
                typed.set(value);
                dialog.dismiss();
            });
            return dialog;
        }
    }

    private interface Chosen {
        void with(AgentStore.Pairing pairing);
    }

    private void choosePeer(boolean en, Chosen chosen) {
        final java.util.List<AgentStore.Pairing> usable = new java.util.ArrayList<>();
        for (AgentStore.Pairing pairing : host.storeRef().listPairings()) if (pairing.usable()) usable.add(pairing);
        if (usable.isEmpty()) { host.toast(T.s("sync.need_pair", en)); return; }
        if (usable.size() == 1) { chosen.with(usable.get(0)); return; }
        String[] labels = new String[usable.size()];
        for (int index = 0; index < labels.length; index++) labels[index] = usable.get(index).shortId() + "…";
        new AlertDialog.Builder(host)
            .setTitle(T.s("sync.pick_device", en))
            .setItems(labels, (dialog, which) -> chosen.with(usable.get(which)))
            .setNegativeButton(T.s("common.cancel", en), null)
            .show();
    }

    private void startSyncServe(boolean en) {
        choosePeer(en, target -> start(en, T.s("sync.waiting_peer", en), () -> {
            SyncRunner.serve(host.storeRef(), identity(false), target, SyncTransport.SYNC_PORT, SERVE_MS);
            return T.s("sync.peer_synced", en);
        }));
    }

    private void startSyncDial(boolean en) {
        choosePeer(en, target -> {
            AgentStore.SyncCursor cursor = host.storeRef().syncCursor(target.deviceId);
            if (cursor != null && !cursor.host.isEmpty()) dial(target, cursor, en);
            else askAddress(target, en);
        });
    }

    /** The device that waited while pairing does not know where the other one listens. */
    private void askAddress(AgentStore.Pairing target, boolean en) {
        EditText input = Ui.input(host, T.s("sync.address_hint", en));
        new AlertDialog.Builder(host)
            .setTitle(T.s("sync.address_title", en))
            .setView(input)
            .setNegativeButton(T.s("common.cancel", en), null)
            .setPositiveButton(T.s("sync.now", en), (dialog, which) -> {
                AddressParser.Address address = AddressParser.of(input.getText().toString().trim(), SyncTransport.SYNC_PORT);
                if (address == null) { host.toast(T.s("sync.address_invalid", en)); return; }
                host.storeRef().rememberSyncAddress(target.deviceId, address.host, address.port);
                dial(target, host.storeRef().syncCursor(target.deviceId), en);
            })
            .show();
    }

    private void dial(AgentStore.Pairing target, AgentStore.SyncCursor cursor, boolean en) {
        start(en, T.s("sync.connecting", en), () -> {
            int applied = SyncRunner.dial(host.storeRef(), identity(false), target, cursor.host, cursor.port, DIAL_MS);
            return T.format("sync.changes_applied", en, applied);
        });
    }

    private String intervalLabel(long intervalMs) {
        long minutes = Math.max(1, intervalMs / 60_000L);
        if (minutes < 60) return minutes + " min";
        return (minutes / 60) + " h";
    }
}
