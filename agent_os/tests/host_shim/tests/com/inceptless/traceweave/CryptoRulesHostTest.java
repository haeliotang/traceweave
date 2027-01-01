// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import static com.inceptless.traceweave.Checks.broken;
import static com.inceptless.traceweave.Checks.fails;
import static com.inceptless.traceweave.Checks.same;
import static com.inceptless.traceweave.Checks.that;

import java.io.File;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.security.KeyPairGenerator;
import java.security.interfaces.ECPublicKey;
import java.security.spec.ECGenParameterSpec;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

import javax.crypto.SecretKey;
import javax.crypto.spec.SecretKeySpec;

/** The storage and identity rules without a database. */
public final class CryptoRulesHostTest {
    private static final SecretKey KEY = key(1, "HmacSHA256");
    private static final SecretKey OTHER = key(2, "HmacSHA256");
    private static File folder;
    private static int files;

    public static void main(String[] args) throws Exception {
        folder = new File(args[0]);
        Checks.runAll(CryptoRulesHostTest.class);
    }

    private static SecretKey key(int fill, String algorithm) {
        byte[] bytes = new byte[32];
        Arrays.fill(bytes, (byte) fill);
        return new SecretKeySpec(bytes, algorithm);
    }

    private static byte[] text(String value) {
        return value.getBytes(StandardCharsets.UTF_8);
    }

    static void testKeyedMac() {
        String mac = KeyedMac.compute(KEY, "label", "a", "b");
        same(64, mac.length(), "size");
        same(mac, KeyedMac.compute(KEY, "label", "a", "b"), "repeatable");
        that(!mac.equals(KeyedMac.compute(OTHER, "label", "a", "b")), "another key");
        that(!mac.equals(KeyedMac.compute(KEY, "other", "a", "b")), "another use");
        that(!mac.equals(KeyedMac.compute(KEY, "label", "ab", "")), "field borders are covered");
        that(KeyedMac.matches(mac, mac) && !KeyedMac.matches(mac, null) && !KeyedMac.matches(null, null), "comparison");
        fails(SecurityException.class, () -> KeyedMac.compute(null, "label"), "no key");
        fails(IllegalArgumentException.class, () -> KeyedMac.content(KEY, "text"), "content needs a hash");
        that(!KeyedMac.content(KEY, repeat("ab", 32)).equals(repeat("ab", 32)), "the hash itself is not stored");
        String audit = KeyedMac.audit(KEY, "use", repeat("ab", 32));
        same(KeyedMac.compute(KEY, "traceweave/phone/audit-content/v1", "use", repeat("ab", 32)), audit, "its own label");
        that(!audit.equals(KeyedMac.content(KEY, repeat("ab", 32))), "not the value in the memory table");
        that(!audit.equals(KeyedMac.audit(KEY, "other", repeat("ab", 32))), "nor that of another event");
        fails(IllegalArgumentException.class, () -> KeyedMac.audit(KEY, "use", "text"), "needs a hash");
    }

    /** A key store that says "no" to containsAlias, like Android's on an internal error. */
    private static final class QuietStore extends java.security.KeyStoreSpi {
        String present = "";
        java.security.Key key;
        boolean fails;

        @Override public boolean engineContainsAlias(String alias) { return present.equals(alias); }
        @Override public java.security.Key engineGetKey(String alias, char[] password) throws java.security.UnrecoverableKeyException {
            if (fails) throw new java.security.UnrecoverableKeyException("busy");
            return key;
        }
        @Override public java.util.Enumeration<String> engineAliases() {
            return java.util.Collections.enumeration(listed);
        }
        final List<String> listed = new ArrayList<>();
        @Override public java.security.cert.Certificate[] engineGetCertificateChain(String alias) { return null; }
        @Override public java.security.cert.Certificate engineGetCertificate(String alias) { return null; }
        @Override public java.util.Date engineGetCreationDate(String alias) { return null; }
        @Override public void engineSetKeyEntry(String alias, java.security.Key key, char[] password, java.security.cert.Certificate[] chain) {}
        @Override public void engineSetKeyEntry(String alias, byte[] key, java.security.cert.Certificate[] chain) {}
        @Override public void engineSetCertificateEntry(String alias, java.security.cert.Certificate certificate) {}
        @Override public void engineDeleteEntry(String alias) {}
        @Override public int engineSize() { return 0; }
        @Override public boolean engineIsKeyEntry(String alias) { return false; }
        @Override public boolean engineIsCertificateEntry(String alias) { return false; }
        @Override public String engineGetCertificateAlias(java.security.cert.Certificate certificate) { return null; }
        @Override public void engineStore(java.io.OutputStream stream, char[] password) {}
        @Override public void engineLoad(java.io.InputStream stream, char[] password) {}

        java.security.KeyStore open() throws Exception {
            java.security.KeyStore store = new java.security.KeyStore(this, null, "quiet") {};
            store.load(null);
            return store;
        }
    }

    static void testAKeyStoreErrorIsNotAMissingKey() throws Exception {
        QuietStore quiet = new QuietStore();
        java.security.KeyStore store = quiet.open();
        that(!KeyPresence.contains(store, "a"), "no such key");
        quiet.present = "a";
        that(KeyPresence.contains(store, "a"), "a key");
        quiet.present = "";
        quiet.fails = true;
        fails(java.security.UnrecoverableKeyException.class, () -> KeyPresence.contains(store, "a"), "reading fails");
        quiet.fails = false;
        quiet.key = KEY;
        fails(java.security.KeyStoreException.class, () -> KeyPresence.contains(store, "a"), "the key is there after all");
        quiet.key = null;
        quiet.listed.add("a");
        fails(java.security.KeyStoreException.class, () -> KeyPresence.contains(store, "a"), "or at least its name");
    }

    private static String repeat(String part, int count) {
        StringBuilder text = new StringBuilder();
        for (int index = 0; index < count; index++) text.append(part);
        return text.toString();
    }

    static void testSealedBlob() throws Exception {
        SecretKey first = key(3, "AES"), second = key(4, "AES");
        SealedBlob.Keys keys = number -> number == 2 ? first : null;
        byte[] sealed = SealedBlob.seal(keys, 2, text("memory"), "memories", "sealed_payload", "row");
        same("memory", new String(SealedBlob.open(keys, sealed, "memories", "sealed_payload", "row"),
            StandardCharsets.UTF_8), "round trip");
        that(!Arrays.equals(sealed, SealedBlob.seal(keys, 2, text("memory"), "memories", "sealed_payload", "row")),
            "a new nonce every time");
        for (String[] place : new String[][]{{"tasks", "sealed_payload", "row"}, {"memories", "other", "row"},
                {"memories", "sealed_payload", "row2"}, {"memories", "sealed_payloadrow", ""}, {"memories", "sealed_payload"}})
            fails(javax.crypto.AEADBadTagException.class, () -> SealedBlob.open(keys, sealed, place), "moved value");
        fails(javax.crypto.AEADBadTagException.class,
            () -> SealedBlob.open(number -> second, sealed, "memories", "sealed_payload", "row"), "wrong key");
        fails(SecurityException.class,
            () -> SealedBlob.open(number -> null, sealed, "memories", "sealed_payload", "row"), "missing key");
        for (int index = 0; index < sealed.length; index++) {
            byte[] changed = sealed.clone();
            changed[index] ^= 1;
            fails(Exception.class, () -> SealedBlob.open(number -> first, changed, "memories", "sealed_payload", "row"),
                "changed byte " + index);
            byte[] shorter = Arrays.copyOf(sealed, index);
            fails(Exception.class, () -> SealedBlob.open(keys, shorter, "memories", "sealed_payload", "row"),
                "cut at " + index);
        }
        fails(Exception.class, () -> SealedBlob.open(keys, Arrays.copyOf(sealed, sealed.length + 1), "memories",
            "sealed_payload", "row"), "longer value");
        byte[] old = sealed.clone();
        old[0] = 1;
        fails(SealedBlob.DamagedException.class, () -> SealedBlob.open(keys, old, "x"), "old version");
        fails(IllegalArgumentException.class, () -> SealedBlob.seal(keys, 0, new byte[1], "x"), "key number 0");
        fails(IllegalArgumentException.class, () -> SealedBlob.seal(keys, 2, new byte[1]), "no place");
    }

    static void testDurableFile() throws Exception {
        File file = new File(folder, "durable");
        DurableFile durable = new DurableFile(file);
        that(durable.read() == null, "missing file");
        durable.write(text("one"));
        durable.write(text("two"));
        same("two", new String(durable.read(), StandardCharsets.UTF_8), "replaced");
        same(false, new File(file.getPath() + ".new").exists(), "no rest");
        fails(java.io.IOException.class, () -> durable.write(new byte[65 * 1024]), "too large to write");
        Files.write(file.toPath(), new byte[65 * 1024]);
        fails(java.io.IOException.class, durable::read, "too large to read");
        durable.delete();
        durable.delete();
        that(durable.read() == null, "deleted");
        that(file.mkdir(), "a folder in its place");
        fails(java.io.IOException.class, durable::read, "unreadable is not missing");
    }

    // The audit anchor

    /** An audit table reduced to its hashes, with the commit steps of AgentStore. */
    private static final class Trail {
        final File file = new File(folder, "witness-" + files++);
        SecretKey key = KEY;
        AuditAnchorSession session = open();
        List<String> rows = new ArrayList<>();
        AuditAnchor.State anchor;

        AuditAnchorSession open() {
            return new AuditAnchorSession(new DurableFile(file), () -> key);
        }

        static Trail started() {
            Trail trail = new Trail();
            trail.anchor = trail.session.start(0, "");
            trail.commit();
            return trail;
        }

        String last() {
            return rows.isEmpty() ? "" : rows.get(rows.size() - 1);
        }

        void append(String hash) {
            anchor = session.append(anchor, rows.size(), last(), hash);
            rows.add(hash);
        }

        void commit() {
            session.committing();
            session.committed();
        }

        void add(String hash) {
            append(hash);
            commit();
        }

        String problem() {
            return session.problem(anchor, rows.size(), last());
        }

        /** The process is gone; only the file and the database remain. */
        void restart() {
            session = open();
            session.settle(anchor, rows.size(), last());
        }
    }

    static void testAnchorAppend() {
        Trail trail = Trail.started();
        same(null, trail.problem(), "a new trail");
        trail.add("a");
        trail.append("b");
        trail.append("c");
        trail.commit();
        same(null, trail.problem(), "two rows in one transaction");
        same(3L, trail.anchor.length, "length");
        same(4L, trail.anchor.counter, "counter");
        trail.restart();
        same(null, trail.problem(), "after a restart");
    }

    static void testAnchorDetectsChanges() {
        Trail trail = Trail.started();
        trail.add("a");
        AuditAnchor.State older = trail.anchor;
        trail.add("b");
        AuditAnchor.State current = trail.anchor;

        trail.rows = new ArrayList<>(Arrays.asList("a"));
        same("chain_truncated", trail.problem(), "newest row removed");
        broken("chain_truncated", () -> trail.append("c"), "the next row does not hide the removal");
        trail.anchor = older;
        same("anchor_rolled_back", trail.problem(), "older rows with their older anchor");
        broken("anchor_rolled_back", () -> trail.append("c"), "nothing is added to a rolled back trail");
        trail.anchor = current;
        trail.rows = new ArrayList<>(Arrays.asList("a", "x"));
        same("head_mismatch", trail.problem(), "newest row changed");
        trail.rows = new ArrayList<>(Arrays.asList("a", "b", "c"));
        same("chain_extended", trail.problem(), "a row without an anchor");
        trail.anchor = new AuditAnchor.State(3, "c", 9, current.mac);
        same("anchor_invalid", trail.problem(), "forged anchor");
        trail.anchor = null;
        same("anchor_missing", trail.problem(), "deleted anchor");
    }

    static void testWitnessMustFit() throws Exception {
        Trail trail = Trail.started();
        trail.add("a");
        byte[] olderFile = Files.readAllBytes(trail.file.toPath());
        trail.add("b");
        byte[] current = Files.readAllBytes(trail.file.toPath());
        Files.write(trail.file.toPath(), olderFile);
        same("anchor_witness_older", trail.problem(), "witness put back");
        Files.delete(trail.file.toPath());
        same("anchor_witness_missing", trail.problem(), "witness deleted");
        broken("anchor_witness_missing", () -> trail.append("c"), "no witness, no rows");
        for (int index = 0; index < current.length; index++) {
            byte[] changed = current.clone();
            changed[index] ^= 1;
            Files.write(trail.file.toPath(), changed);
            same("anchor_witness_invalid", trail.problem(), "changed witness byte " + index);
        }
        Files.write(trail.file.toPath(), Arrays.copyOf(current, current.length - 1));
        same("anchor_witness_invalid", trail.problem(), "truncated witness");
        Files.write(trail.file.toPath(), current);
        trail.key = OTHER;
        same("anchor_witness_invalid", trail.problem(), "another key");
        trail.key = null;
        same("anchor_key_unavailable", trail.problem(), "no key");
        broken("anchor_key_unavailable", () -> trail.append("c"), "no key, no rows");
        trail.key = KEY;
        same(null, trail.problem(), "all back");
    }

    static void testCrashAroundCommit() {
        Trail trail = Trail.started();
        trail.add("a");
        AuditAnchor.State before = trail.anchor;
        trail.append("b");
        trail.session.committing();
        AuditAnchor.State after = trail.anchor;

        // The database did not commit.
        trail.anchor = before;
        trail.rows.remove(1);
        trail.restart();
        same(null, trail.problem(), "the old state is accepted");
        trail.append("c");
        that(trail.anchor.counter > after.counter, "the counter of the lost commit is not used again");
        trail.commit();
        same(null, trail.problem(), "and the trail goes on");
        AuditAnchor.State lost = after;
        trail.anchor = lost;
        trail.rows = new ArrayList<>(Arrays.asList("a", "b"));
        same("anchor_rolled_back", trail.problem(), "the lost state is refused from then on");

        // The database did commit, the confirmation is missing.
        Trail second = Trail.started();
        second.append("a");
        second.session.committing();
        second.restart();
        same(null, second.problem(), "the new state is accepted");
        second.anchor = AuditAnchor.sign(KEY, 0, "", 1);
        second.rows.clear();
        same("anchor_rolled_back", second.problem(), "once settled, the state before the crash is refused");
    }

    static void testWitnessWriteFailureStopsTheCommit() throws Exception {
        Trail trail = Trail.started();
        trail.append("a");
        // Replacing the file fails if the temporary name is taken by a folder.
        that(new File(trail.file.getPath() + ".new").mkdir(), "block the file");
        broken("anchor_witness_not_written", () -> trail.session.committing(), "no witness, no commit");
    }

    static void testAcceptedBreakContinuesTheCounter() {
        Trail trail = Trail.started();
        trail.add("a");
        trail.add("b");
        long counter = trail.anchor.counter;
        trail.rows.remove(1);
        trail.session.forget();
        trail.anchor = trail.session.start(1, "a");
        trail.commit();
        that(trail.anchor.counter > counter, "no counter value is used twice");
        same(null, trail.problem(), "accepted");
    }

    static void testLegacyAnchor() throws Exception {
        List<String> chain = Arrays.asList("a", "b", "c");
        List<LegacyAuditAnchor.Entry> anchors = new ArrayList<>();
        for (int index = 0; index < 3; index++) anchors.add(legacy(KEY, index, chain.get(index), 1000 + index));
        LegacyAuditAnchor.Entry state = anchors.get(2);
        same(null, LegacyAuditAnchor.problem(KEY, chain, anchors, state), "complete");
        same(null, LegacyAuditAnchor.problem(KEY, new ArrayList<>(), new ArrayList<>(), null), "empty");
        same("anchor_state_missing", LegacyAuditAnchor.problem(KEY, chain, anchors, null), "no state");
        same("anchor_state_invalid", LegacyAuditAnchor.problem(OTHER, chain, anchors, state), "another key");
        same("anchor_key_unavailable", LegacyAuditAnchor.problem(null, chain, anchors, state), "no key");
        same("chain_truncated", LegacyAuditAnchor.problem(KEY, chain.subList(0, 2), anchors.subList(0, 2), state), "truncated");
        same("chain_extended", LegacyAuditAnchor.problem(KEY, chain, anchors, anchors.get(1)), "older state");
        same("head_mismatch", LegacyAuditAnchor.problem(KEY, Arrays.asList("a", "b", "x"), anchors, state), "changed head");
        same("anchor_missing", LegacyAuditAnchor.problem(KEY, chain, Arrays.asList(anchors.get(0), state), state), "gap");
        same("anchor_hash_mismatch", LegacyAuditAnchor.problem(KEY, chain,
            Arrays.asList(anchors.get(0), legacy(KEY, 1, "zzz", 1001), state), state), "anchor of another row");
        same("anchor_out_of_range", LegacyAuditAnchor.problem(KEY, chain,
            Arrays.asList(anchors.get(0), anchors.get(1), state, legacy(KEY, 7, "d", 1007)), state), "anchor past the end");
        same("anchor_invalid", LegacyAuditAnchor.problem(KEY, chain,
            Arrays.asList(anchors.get(0), legacy(OTHER, 1, "b", 1001), state), state), "forged anchor");
    }

    static LegacyAuditAnchor.Entry legacy(SecretKey key, int index, String hash, long at) throws Exception {
        return new LegacyAuditAnchor.Entry(index, hash, at, OldDatabase.anchorMac(key, index, hash, at));
    }

    static void testRowMigration() throws Exception {
        String[] stored = {"one", null, "three"};
        String[] result = new String[3];
        RowMigration.Rows rows = new RowMigration.Rows() {
            @Override public int count() { return 3; }
            @Override public byte[] readOld(int row) { return stored[row] == null ? null : text(stored[row]); }
            @Override public void writeNew(int row, byte[] plaintext) { result[row] = new String(plaintext, StandardCharsets.UTF_8); }
            @Override public byte[] readNew(int row) { return text(result[row].equals("bad") ? "other" : result[row]); }
        };
        same(1, RowMigration.run(rows), "one unreadable row is counted");
        same("[one, null, three]", Arrays.toString(result), "and left alone");
        stored[1] = "bad";
        fails(java.security.GeneralSecurityException.class, () -> RowMigration.run(rows), "a value that reads back differently");
        that(RowMigration.isDamaged(new RuntimeException(new javax.crypto.AEADBadTagException())), "wrong tag is damage");
        that(!RowMigration.isDamaged(new java.security.KeyStoreException("busy")), "a failing key store is not damage");
    }

    // The device key

    static void testDeviceKeyRecord() throws Exception {
        KeyPairGenerator generator = KeyPairGenerator.getInstance("EC");
        generator.initialize(new ECGenParameterSpec("secp256r1"));
        for (int round = 0; round < 50; round++) {
            byte[] point = DeviceKeyRecord.point((ECPublicKey) generator.generateKeyPair().getPublic());
            that(point.length == 65 && point[0] == 4, "point");
        }
        byte[] point = DeviceKeyRecord.point((ECPublicKey) generator.generateKeyPair().getPublic());
        byte[] other = DeviceKeyRecord.point((ECPublicKey) generator.generateKeyPair().getPublic());
        DeviceKeyRecord record = new DeviceKeyRecord(point, new byte[48], new byte[]{1, 2, 3});
        byte[] encoded = record.encode();
        DeviceKeyRecord decoded = DeviceKeyRecord.decode(encoded);
        that(Arrays.equals(point, decoded.point) && Arrays.equals(record.sealedSeed, decoded.sealedSeed), "round trip");
        for (int length = 0; length < encoded.length; length++) {
            byte[] cut = Arrays.copyOf(encoded, length);
            fails(java.io.IOException.class, () -> DeviceKeyRecord.decode(cut), "cut at " + length);
        }
        fails(java.io.IOException.class, () -> DeviceKeyRecord.decode(Arrays.copyOf(encoded, encoded.length + 1)), "longer");
        byte[] version = encoded.clone();
        version[4]++;
        fails(java.io.IOException.class, () -> DeviceKeyRecord.decode(version), "unknown version");

        same(DeviceKeyRecord.Action.OPEN, DeviceKeyRecord.decide(record, point, true, 1), "complete");
        same(DeviceKeyRecord.Action.DAMAGED, DeviceKeyRecord.decide(record, null, true, 0), "signing key lost");
        same(DeviceKeyRecord.Action.DAMAGED, DeviceKeyRecord.decide(record, other, true, 0), "signing key replaced");
        same(DeviceKeyRecord.Action.DAMAGED, DeviceKeyRecord.decide(record, point, false, 0), "seed key lost");
        same(DeviceKeyRecord.Action.DAMAGED, DeviceKeyRecord.decide(null, point, true, 1), "record lost, but paired");
        same(DeviceKeyRecord.Action.DAMAGED, DeviceKeyRecord.decide(null, null, false, 1), "all lost, but paired");
        same(DeviceKeyRecord.Action.CREATE, DeviceKeyRecord.decide(null, null, false, 0), "a fresh device");
        same(DeviceKeyRecord.Action.CREATE, DeviceKeyRecord.decide(null, point, true, 0), "an interrupted first attempt");
    }

    static void testSyncFailure() {
        same("proof", SyncFailure.reason(new SecurityException("proof: secret text")), "word of a refusal");
        same("internal", SyncFailure.reason(new SecurityException("secret text")), "unknown text is not passed on");
        same("internal", SyncFailure.reason(new IllegalStateException("proof: x")), "only errors of the channel");
        same("internal", SyncFailure.reason(new SecurityException()), "no text");
        same("identity_damaged", SyncFailure.reason(new DeviceIdentity.DamagedException()), "identity");
        same("sync_session_rejected:serve:untrusted", SyncFailure.event("serve", new SecurityException("untrusted: a")), "rejected");
        same("sync_session_failed:dial:timeout", SyncFailure.event("dial", new java.io.IOException("timeout: a")), "failed");
        same("{proof=1, untrusted=2}", SyncTransport.parseRefusals("{\"untrusted\":2,\"proof\":1}").toString(), "counts");
        same("{}", SyncTransport.parseRefusals("{\"a b\":2}").toString(), "strange reasons are dropped");
        same("sync_session_refused:serve:proof=1,untrusted=2", SyncFailure.refusedEvent("serve",
            SyncTransport.parseRefusals("{\"untrusted\":2,\"proof\":1,\"announce\":1}")), "event");
        same(null, SyncFailure.refusedEvent("serve", SyncTransport.parseRefusals("{\"announce\":1}")), "nothing refused");
        that(SyncPairing.validCode("012345"), "six digits");
        for (String typed : new String[]{null, "", "12345", "1234567", "12345a", "\u0661\u0662\u0663\u0664\u0665\u0666", " 12345"})
            that(!SyncPairing.validCode(typed), "not a code: " + typed);
    }

    static void testEndpointName() {
        same("https://api.example.com:443/v1", EndpointName.of("HTTPS://API.example.com/v1"), "one spelling");
        that(EndpointName.same("https://a.example", "https://a.example:443/"), "default port and path");
        for (String other : new String[]{"http://a.example", "https://b.example", "https://a.example:444",
                "https://a.example/x", "https://a.example/?q=1", "ftp://a.example", "https://user@a.example", "nonsense", ""})
            that(!EndpointName.same("https://a.example", other), "different: " + other);
    }

    static void testCrashFilesKeepNoText() throws Exception {
        android.content.Context context = new android.content.Context(new File(folder, "crash"));
        File last = new File(context.getFilesDir(), "last_crash.txt");
        File history = new File(context.getFilesDir(), "crash_history.txt");
        Files.write(last.toPath(), text("1000\njava.lang.IllegalStateException: my secret note\nsecond line of it\n"
            + "\tat a.b.C(C.java:1)\nCaused by: java.io.IOException: /data/secret name\n\t... 3 more\n"));
        Files.write(history.toPath(), text("1000\tjava.lang.IllegalStateException\tmy secret note\n"));
        Thread.UncaughtExceptionHandler previous = Thread.getDefaultUncaughtExceptionHandler();
        CrashLog.install(context);
        Thread.setDefaultUncaughtExceptionHandler(previous);
        for (File file : new File[]{last, history}) {
            String content = new String(Files.readAllBytes(file.toPath()), StandardCharsets.UTF_8);
            that(!content.contains("secret") && !content.contains("second line"), "old text is removed from " + file.getName());
            that(content.contains("IllegalStateException"), "the type stays in " + file.getName());
        }
        CrashLog.record(context, new IllegalArgumentException("my secret note", new RuntimeException("api key")));
        String recorded = CrashLog.read(context);
        that(recorded.contains("IllegalArgumentException") && recorded.contains("RuntimeException"), "types are recorded");
        that(!recorded.contains("secret") && !recorded.contains("api key"), "messages are not");
        same(2, CrashLog.history(context).size(), "history");
    }
}
