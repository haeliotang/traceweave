// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import static com.inceptless.traceweave.Checks.fails;
import static com.inceptless.traceweave.Checks.same;
import static com.inceptless.traceweave.Checks.that;

import android.content.Context;

import com.inceptless.traceweave.crypto.NativeCrypto;

import java.io.ByteArrayInputStream;
import java.io.File;
import java.io.IOException;
import java.net.ServerSocket;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.Arrays;
import java.util.HashMap;
import java.util.concurrent.Callable;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;
import java.util.concurrent.TimeUnit;

/** Identity, archives, pairing and sync through the real native library. */
public final class SessionHostTest {
    private static final long LONG_MS = 20_000;
    private static final char[] PASSPHRASE = "correct horse battery".toCharArray();
    private static final ExecutorService THREADS = Executors.newCachedThreadPool(task -> {
        Thread thread = new Thread(task);
        thread.setDaemon(true);
        return thread;
    });
    private static File folder;
    private static byte[] oldArchive;
    private static int apps;

    public static void main(String[] args) throws Exception {
        folder = new File(args[0]);
        oldArchive = Files.readAllBytes(new File(args[1]).toPath());
        that(SyncTransport.available(), "the library loads");
        Checks.runAll(SessionHostTest.class);
    }

    private static Context app() {
        KeystoreKeys.ENTRIES.clear();
        KeystoreKeys.broken = false;
        return more();
    }

    /** One more app; it shares the key store of the test process. */
    private static Context more() {
        return new Context(new File(folder, "app-" + apps++));
    }

    private static boolean recorded(AgentStore store, String start) {
        for (AgentStore.AuditEvent item : store.listRecentAuditEvents(50)) if (item.event.startsWith(start)) return true;
        return false;
    }

    private static int freePort() throws IOException {
        try (ServerSocket socket = new ServerSocket(0)) {
            return socket.getLocalPort();
        }
    }

    private static Throwable cause(Future<?> future) throws Exception {
        try {
            future.get(60, TimeUnit.SECONDS);
            throw new AssertionError("the other side succeeded");
        } catch (java.util.concurrent.ExecutionException error) {
            return error.getCause();
        }
    }

    // Identity

    static void testIdentity() throws Exception {
        Context context = app();
        fails(DeviceIdentity.MissingException.class, () -> DeviceIdentity.open(context, 0), "opening never creates");
        that(KeystoreKeys.ENTRIES.isEmpty(), "no key was made");
        context.getSharedPreferences("agent_os_prefs", 0).edit().putString("sync_seed_wrapped", "old").commit();
        KeystoreKeys.createAes("com.inceptless.traceweave.syncseed.v1");
        DeviceIdentity identity = DeviceIdentity.openOrCreate(context, 0);
        same(96, identity.keyId().length(), "id");
        same(identity.keyId(), KeyedMac.hex(NativeCrypto.deviceKeyId(identity.publicKey())), "id of the key");
        same(identity.keyId(), DeviceIdentity.open(context, 1).keyId(), "the same after a restart");
        same(null, context.getSharedPreferences("agent_os_prefs", 0).getString("sync_seed_wrapped", null), "the old seed is removed");
        that(!KeystoreKeys.ENTRIES.containsKey("com.inceptless.traceweave.syncseed.v1"), "and its key");
        File record = new File(context.getNoBackupFilesDir(), "device_identity.v2");
        byte[] stored = Files.readAllBytes(record.toPath());
        String seed = KeyedMac.hex(identity.seed());
        that(!KeyedMac.hex(stored).contains(seed), "the seed is sealed");

        for (String alias : new String[]{DeviceIdentity.SIGNER_ALIAS, DeviceIdentity.SEED_ALIAS}) {
            Object key = KeystoreKeys.ENTRIES.remove(alias);
            fails(DeviceIdentity.DamagedException.class, () -> DeviceIdentity.openOrCreate(context, 0), "half lost: " + alias);
            that(!KeystoreKeys.ENTRIES.containsKey(alias), "and not replaced");
            KeystoreKeys.ENTRIES.put(alias, key);
        }
        Files.delete(record.toPath());
        fails(DeviceIdentity.DamagedException.class, () -> DeviceIdentity.openOrCreate(context, 1), "record lost while paired");
        for (int index = 0; index < stored.length; index += 7) {
            byte[] changed = stored.clone();
            changed[index] ^= 1;
            Files.write(record.toPath(), changed);
            // The id is only compared where it is used, so ask for every part.
            fails(Exception.class, () -> {
                DeviceIdentity open = DeviceIdentity.open(context, 1);
                open.seed();
                if (!open.keyId().equals(KeyedMac.hex(NativeCrypto.deviceKeyId(open.publicKey())))) throw new IOException("id");
            }, "changed record byte " + index);
        }
        Files.write(record.toPath(), stored);
        KeystoreKeys.broken = true;
        fails(java.security.KeyStoreException.class, () -> DeviceIdentity.openOrCreate(context, 0), "a busy key store makes no new identity");
        KeystoreKeys.broken = false;
        String before = DeviceIdentity.open(context, 1).keyId();
        same(identity.keyId(), before, "unchanged");
        that(!before.equals(DeviceIdentity.replace(context).keyId()), "replaced only on request");
    }

    static void testInterruptedCreationLeavesNoIdentity() throws Exception {
        Context context = app();
        that(new File(context.getNoBackupFilesDir(), "device_identity.v2.new").mkdir(), "the record cannot be written");
        fails(IOException.class, () -> DeviceIdentity.openOrCreate(context, 0), "creation fails");
        that(KeystoreKeys.ENTRIES.isEmpty(), "no half is left");
        fails(DeviceIdentity.MissingException.class, () -> DeviceIdentity.open(context, 0), "no identity");
    }

    // Archives

    private static AgentStore.ImportResult importInto(AgentStore store, byte[] archive, boolean legacy) throws Exception {
        AgentStore.ArchiveReview review = store.reviewArchive(new ByteArrayInputStream(archive), PASSPHRASE, legacy);
        return store.importReviewedArchive(review, new HashMap<>());
    }

    static void testArchive() throws Exception {
        AgentStore source = new AgentStore(app());
        source.createTask("Task one");
        source.createMemory("fact", "Memory one");
        byte[] archive = source.exportArchive(PASSPHRASE);
        same(4, ArchiveContainer.version(archive), "current format");
        source.close();
        AgentStore target = new AgentStore(app());
        same(1, importInto(target, archive, false).memoriesImported, "imported");
        same("Memory one", target.listMemories().get(0).content, "content");
        that(recorded(target, "archive_imported:taos4"), "recorded");
        that((Boolean) target.auditIntegrity().get("ok"), "audit trail");

        fails(SecurityException.class, () -> target.reviewArchive(new ByteArrayInputStream(archive),
            "wrong horse battery".toCharArray(), false), "wrong passphrase");
        fails(SecurityException.class, () -> target.reviewArchive(new ByteArrayInputStream(archive),
            "wrong horse battery".toCharArray(), true), "the old reader is not a way around");
        for (int position : new int[]{0, 1, 5, 9, archive.length / 2, archive.length - 1}) {
            byte[] changed = archive.clone();
            changed[position] ^= 1;
            fails(Exception.class, () -> ArchiveContainer.open(changed, PASSPHRASE, true), "changed byte " + position);
        }
        for (int length : new int[]{0, 1, 4, 20, archive.length - 1})
            fails(Exception.class, () -> ArchiveContainer.open(Arrays.copyOf(archive, length), PASSPHRASE, true), "cut at " + length);
        fails(Exception.class, () -> ArchiveContainer.open(Arrays.copyOf(archive, archive.length + 1), PASSPHRASE, true), "longer");
        fails(IOException.class, () -> ArchiveContainer.read(new java.io.InputStream() {
            @Override public int read() { return 1; }
        }), "endless input");
        fails(IllegalArgumentException.class, () -> ArchiveContainer.seal(new byte[1], "short".toCharArray()), "short passphrase");
        byte[] foreign = NativeCrypto.sealArchive(new String(PASSPHRASE).getBytes(StandardCharsets.UTF_8),
            "other".getBytes(StandardCharsets.UTF_8), new byte[]{1});
        fails(SecurityException.class, () -> ArchiveContainer.open(foreign, PASSPHRASE, false), "sealed for another purpose");
        target.close();
    }

    static void testComposedAndDecomposedPassphrase() throws Exception {
        byte[] archive = ArchiveContainer.seal(new byte[]{7}, "caf\u00e9 caf\u00e9 caf\u00e9".toCharArray());
        same(7, (int) ArchiveContainer.open(archive, "cafe\u0301 cafe\u0301 cafe\u0301".toCharArray(), false)[0], "same text, same key");
    }

    static void testOldArchive() throws Exception {
        char[] passphrase = "traceweave-migration-2026".toCharArray();
        AgentStore store = new AgentStore(app());
        ArchiveContainer.LegacyException refused = (ArchiveContainer.LegacyException) fails(
            ArchiveContainer.LegacyException.class,
            () -> store.reviewArchive(new ByteArrayInputStream(oldArchive), passphrase, false), "needs a confirmation");
        that(refused.version >= 1 && refused.version <= 3, "names the format");
        fails(ArchiveContainer.LegacyException.class,
            () -> store.importArchive(new ByteArrayInputStream(oldArchive), passphrase, false), "no way around it");
        AgentStore.ArchiveReview review = store.reviewArchive(new ByteArrayInputStream(oldArchive), passphrase, true);
        that(review.legacy(), "marked");
        store.importReviewedArchive(review, new HashMap<>());
        that(recorded(store, "archive_imported_legacy:taos" + refused.version), "recorded as legacy");
        that(store.listMemories().size() > 0, "content");
        for (int version : new int[]{0, 4, 5, 255}) {
            byte[] changed = oldArchive.clone();
            changed[4] = (byte) version;
            fails(IOException.class, () -> ArchiveContainer.open(changed, passphrase, true), "unknown version " + version);
        }
        byte[] relabelled = oldArchive.clone();
        relabelled[4] = (byte) (oldArchive[4] == 1 ? 2 : 1);
        fails(SecurityException.class, () -> ArchiveContainer.open(relabelled, passphrase, true), "another old version");
        byte[] cheap = oldArchive.clone();
        cheap[8] ^= 1;
        fails(IOException.class, () -> ArchiveContainer.open(cheap, passphrase, true), "another iteration count");
        fails(SecurityException.class, () -> ArchiveContainer.open(oldArchive, "traceweave-migration-2027".toCharArray(), true), "wrong passphrase");
        store.close();
    }

    // Pairing and sync

    static void testPairingAndSync() throws Exception {
        Context phone = app();
        AgentStore store = new AgentStore(phone), other = new AgentStore(more());
        DeviceIdentity key = DeviceIdentity.openOrCreate(phone, 0);
        SyncProbe.SoftwareKey otherKey = new SyncProbe.SoftwareKey();
        int pairPort = freePort();
        int users = freePort();
        Future<AgentStore.Pairing> server = THREADS.submit(
            () -> SyncPairing.serve(other, otherKey, pairPort, SyncProbe.user(users, true), LONG_MS));
        AgentStore.Pairing peer = SyncPairingRetry.dial(store, key, pairPort, SyncProbe.user(users, false));
        AgentStore.Pairing back = server.get(30, TimeUnit.SECONDS);
        that(Arrays.equals(otherKey.publicKey(), peer.publicKey()), "the full key of the other device");
        same(key.keyId(), back.deviceId, "and ours over there");
        same(1, store.pairingCount(), "stored");
        that(recorded(store, "sync_session_accepted:pair_dial") && recorded(other, "sync_session_accepted:pair_serve"), "recorded");
        that(recorded(store, "pair_created:" + peer.shortId()), "pairing recorded");

        store.createMemory("fact", "From the phone");
        other.createMemory("fact", "From the other device");
        int port = freePort();
        Future<Integer> serving = THREADS.submit(() -> SyncRunner.serve(other, otherKey, back, port, LONG_MS));
        int applied = SyncRunnerRetry.dial(store, key, peer, port);
        // The answer repeats our own record, which counts as well.
        same(2, applied, "applied here");
        same(1, serving.get(30, TimeUnit.SECONDS), "requests answered");
        same(2, store.listMemories().size(), "both memories here");
        same(2, other.listMemories().size(), "both memories there");
        that(recorded(store, "sync_session_accepted:dial:" + peer.shortId()), "recorded here");
        that(recorded(other, "sync_session_accepted:serve:" + back.shortId()), "recorded there");
        same("ok:2", store.syncCursor(peer.deviceId).lastResult, "result");
        that((Boolean) store.auditIntegrity().get("ok") && (Boolean) other.auditIntegrity().get("ok"), "audit trails");

        // Revoked: the other device does not know us any more, so our session is refused.
        SyncPairing.revoke(other, back.deviceId);
        same(0, other.pairingCount(), "revoked");
        same(null, other.pairing(back.deviceId), "gone");
        that(recorded(other, "pair_revoked:" + back.shortId()), "recorded");
        SyncProbe.SoftwareKey third = new SyncProbe.SoftwareKey();
        AgentStore.Pairing thirdPairing = other.savePairing(third.publicKey(), "sync_session_accepted:test");
        int nextPort = freePort();
        Future<Integer> refusing = THREADS.submit(() -> SyncRunner.serve(other, otherKey, thirdPairing, nextPort, 4_000));
        Throwable refused = fails(Exception.class, () -> SyncRunnerRetry.dial(store, key, peer, nextPort), "a revoked device");
        that(!"internal".equals(SyncFailure.reason(refused)), "named: " + refused);
        that(cause(refusing) instanceof IOException, "the listener waited for its own peer");
        that(recorded(other, "sync_session_refused:serve:"), "the refusal is recorded");
        that(recorded(other, "sync_session_failed:serve:timeout"), "and the end of the wait");
        that(recorded(store, "sync_session_rejected:dial:") || recorded(store, "sync_session_failed:dial:"), "and here");
        that(store.syncCursor(peer.deviceId).lastResult.startsWith("failed:"), "shown to the user");
        store.close();
        other.close();
    }

    /** A device that answers at the right address with another key must not get our records. */
    static void testWrongPeer() throws Exception {
        Context phone = app();
        AgentStore store = new AgentStore(phone);
        store.createMemory("fact", "Private");
        DeviceIdentity key = DeviceIdentity.openOrCreate(phone, 0);
        AgentStore.Pairing expected = store.savePairing(new SyncProbe.SoftwareKey().publicKey(), "sync_session_accepted:test");
        SyncProbe.SoftwareKey impostor = new SyncProbe.SoftwareKey();
        byte[] phoneKey = key.publicKey();
        int port = freePort();
        boolean[] asked = new boolean[1];
        Future<Integer> serving = THREADS.submit(() -> SyncTransport.serve(impostor, port, phoneKey, request -> {
            asked[0] = true;
            return request;
        }, 4_000));
        Throwable error = fails(SecurityException.class, () -> SyncRunnerRetry.dial(store, key, expected, port), "impostor");
        that(SyncFailure.rejected(SyncFailure.reason(error)), "rejected: " + error);
        that(recorded(store, "sync_session_rejected:dial:"), "recorded");
        cause(serving);
        that(!asked[0], "no request was sent");
        store.close();
    }

    static void testWrongPairingCode() throws Exception {
        Context phone = app();
        AgentStore store = new AgentStore(phone);
        DeviceIdentity key = DeviceIdentity.openOrCreate(phone, 0);
        SyncProbe.SoftwareKey otherKey = new SyncProbe.SoftwareKey();
        // The user types what is on the same screen.
        for (boolean own : new boolean[]{true, false}) {
            int port = freePort();
            int[] asked = new int[1];
            SyncTransport.PairPrompt wrong = (shown, left) -> {
                asked[0]++;
                return own ? shown : null;
            };
            Future<byte[]> server = THREADS.submit(() -> SyncTransport.pairServe(otherKey, port, (shown, left) -> shown, 15_000));
            Throwable error = fails(Exception.class, () -> SyncPairingRetry.dial(store, key, port, wrong),
                own ? "own digits" : "cancelled");
            that(asked[0] >= 1, "the user was asked");
            that(!"internal".equals(SyncFailure.reason(error)), "named: " + error);
            cause(server);
            same(0, store.pairingCount(), "nothing is trusted");
        }
        that(recorded(store, "sync_session_rejected:pair_dial:") || recorded(store, "sync_session_failed:pair_dial:"), "recorded");
        that(!recorded(store, "pair_created:"), "no pairing");
        store.close();
    }

    /** The audit trail is broken: no session starts, on either side. */
    static void testNoSessionWithoutAuditTrail() throws Exception {
        Context phone = app();
        AgentStore store = new AgentStore(phone);
        DeviceIdentity key = DeviceIdentity.openOrCreate(phone, 0);
        AgentStore.Pairing peer = store.savePairing(new SyncProbe.SoftwareKey().publicKey(), "sync_session_accepted:test");
        that(new File(phone.getNoBackupFilesDir(), "audit_witness.v2").delete(), "remove the witness");
        int port = freePort();
        Checks.broken("anchor_witness_missing", () -> wrap(() -> SyncRunner.dial(store, key, peer, "127.0.0.1", port, 1_000)), "dial");
        Checks.broken("anchor_witness_missing", () -> wrap(() -> SyncRunner.serve(store, key, peer, port, 1_000)), "serve");
        Checks.broken("anchor_witness_missing", () -> wrap(() -> SyncPairing.serve(store, key, port, (shown, left) -> null, 1_000)), "pair");
        store.close();
    }

    private static void wrap(Callable<?> body) throws Exception {
        body.call();
    }

    static void testBadArguments() throws Exception {
        SyncProbe.SoftwareKey key = new SyncProbe.SoftwareKey();
        byte[] peer = new SyncProbe.SoftwareKey().publicKey();
        fails(SecurityException.class, () -> SyncTransport.dial(key, "example.com", 1, peer, new byte[1], 1_000), "a host name");
        fails(SecurityException.class, () -> SyncTransport.dial(key, "127.0.0.1", 0, peer, new byte[1], 1_000), "port 0");
        fails(SecurityException.class, () -> SyncTransport.dial(key, "127.0.0.1", 1, new byte[65], new byte[1], 1_000), "not a device key");
        fails(SecurityException.class, () -> SyncTransport.dial(key, "127.0.0.1", 1, peer, new byte[(1 << 20) + 1], 1_000), "a large request");
        AgentStore store = new AgentStore(app());
        byte[] changed = peer.clone();
        changed[0] ^= 1;
        fails(SecurityException.class, () -> store.savePairing(changed, "x"), "an unknown kind of key is not stored");
        fails(SecurityException.class, () -> store.savePairing(Arrays.copyOf(peer, peer.length - 1), "x"), "a cut key");
        same(0, store.pairingCount(), "nothing stored");
        AgentStore.Pairing pairing = store.savePairing(peer, "sync_session_accepted:test");
        store.getWritableDatabase().execSQL("UPDATE pairings SET sealed_public_key=zeroblob(100)");
        AgentStore.Pairing damaged = store.pairing(pairing.deviceId);
        that(!damaged.usable(), "a damaged key is not used");
        fails(SecurityException.class, damaged::publicKey, "nor returned");
        store.close();
    }

    static void testBackgroundSync() throws Exception {
        Context phone = app();
        AgentStore store = new AgentStore(phone);
        same("skipped: no paired device", AutoSync.runOnce(phone), "nothing to do");
        AgentStore.Pairing first = store.savePairing(new SyncProbe.SoftwareKey().publicKey(), "sync_session_accepted:test");
        AgentStore.Pairing second = store.savePairing(new SyncProbe.SoftwareKey().publicKey(), "sync_session_accepted:test");
        same("skipped: no known address", AutoSync.runOnce(phone), "no address");
        int port = freePort();
        store.rememberSyncAddress(first.deviceId, "127.0.0.1", port);
        store.rememberSyncAddress(second.deviceId, "127.0.0.1", port);
        same("failed: identity_damaged", AutoSync.runOnce(phone), "paired without an identity: none is made");
        that(!KeystoreKeys.ENTRIES.containsKey(DeviceIdentity.SIGNER_ALIAS), "no key was made");
        DeviceIdentity.replace(phone);
        AgentStore.Pairing target = AutoSync.pick(store);
        same("failed: network", AutoSync.runOnce(phone), "nobody listens");
        same("failed:network", store.syncCursor(target.deviceId).lastResult, "and the list of devices shows it");
        that(recorded(store, "sync_auto_failed: network") && recorded(store, "sync_session_failed:dial:network"), "recorded");
        store.close();
    }

    /** Small helpers that retry until the listener of the other thread is there. */
    private static final class SyncPairingRetry {
        static AgentStore.Pairing dial(AgentStore store, SyncTransport.DeviceKey key, int port, SyncTransport.PairPrompt prompt) throws Exception {
            return SyncProbe.dialing(() -> SyncPairing.dial(store, key, new AddressParser.Address("127.0.0.1", port), prompt, LONG_MS));
        }
    }

    private static final class SyncRunnerRetry {
        static int dial(AgentStore store, SyncTransport.DeviceKey key, AgentStore.Pairing peer, int port) throws Exception {
            return SyncProbe.dialing(() -> SyncRunner.dial(store, key, peer, "127.0.0.1", port, LONG_MS));
        }
    }
}
