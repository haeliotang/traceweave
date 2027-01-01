// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

import com.inceptless.traceweave.SyncTransport;
import com.inceptless.traceweave.crypto.NativeCrypto;
import java.io.IOException;
import java.net.ServerSocket;
import java.security.KeyPair;
import java.security.KeyPairGenerator;
import java.security.SecureRandom;
import java.security.Signature;
import java.security.spec.ECGenParameterSpec;
import java.util.Arrays;
import java.util.concurrent.ArrayBlockingQueue;
import java.util.concurrent.BlockingQueue;
import java.util.concurrent.Callable;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicInteger;

/** Real sync and pairing through the library. Software P-256 keys stand in for the Keystore. */
public final class SyncTransportTest {
    static final String HOST = "127.0.0.1";
    static final ExecutorService POOL = Executors.newCachedThreadPool();

    static final class Device {
        final byte[] seed = new byte[32];
        final byte[] point;
        final NativeCrypto.EcdsaSigner signer;
        final byte[] key;

        Device() throws Exception {
            KeyPairGenerator generator = KeyPairGenerator.getInstance("EC");
            generator.initialize(new ECGenParameterSpec("secp256r1"));
            KeyPair pair = generator.generateKeyPair();
            byte[] spki = pair.getPublic().getEncoded();
            point = Arrays.copyOfRange(spki, spki.length - 65, spki.length);
            new SecureRandom().nextBytes(seed);
            signer = message -> {
                Signature signature = Signature.getInstance("SHA256withECDSA");
                signature.initSign(pair.getPrivate());
                signature.update(message);
                return signature.sign();
            };
            key = NativeCrypto.devicePublicKey(seed, point, signer);
        }

        /** Works {@code times} times, then fails as a locked Keystore does. */
        NativeCrypto.EcdsaSigner failingAfter(int times) {
            AtomicInteger left = new AtomicInteger(times);
            return message -> {
                if (left.getAndDecrement() <= 0) throw new IllegalStateException("secret alias");
                return signer.sign(message);
            };
        }
    }

    static void check(boolean condition, String what) {
        if (!condition) throw new AssertionError(what);
    }

    /** The call must throw {@code type} with a message of class {@code name}. */
    static void fails(Class<? extends Exception> type, String name, Callable<?> body) throws Exception {
        Throwable thrown = null;
        try {
            body.call();
        } catch (ExecutionException error) {
            thrown = error.getCause();
        } catch (Exception error) {
            thrown = error;
        }
        check(thrown != null, name + ": nothing was thrown");
        check(type == thrown.getClass() && thrown.getMessage().startsWith(name + ": "), name + " expected, got " + thrown);
        check(!thrown.getMessage().contains("secret"), "the message repeats a private text");
    }

    static int port() throws IOException {
        try (ServerSocket socket = new ServerSocket(0)) {
            return socket.getLocalPort();
        }
    }

    /** Retry while the other thread is not listening yet. */
    static <T> T dial(Callable<T> body) throws Exception {
        for (int attempt = 0; ; attempt++) {
            try {
                return body.call();
            } catch (IOException error) {
                if (attempt == 200 || !error.getMessage().startsWith("network: ")) throw error;
                Thread.sleep(25);
            }
        }
    }

    static Future<String> serve(Device self, NativeCrypto.EcdsaSigner signer, int port, byte[] peer,
                                SyncTransport.Handler handler, long timeout) {
        return POOL.submit(() -> {
            int count = SyncTransport.nativeServe(self.seed, self.point, signer, port, peer, handler, timeout);
            String refused = SyncTransport.nativeRejections();
            check("{}".equals(SyncTransport.nativeRejections()), "refusals are taken once");
            return count + refused;
        });
    }

    static byte[] send(Device self, int port, byte[] peer, byte[] request) throws Exception {
        return dial(() -> SyncTransport.nativeDial(self.seed, self.point, self.signer, HOST, port, peer, request, 10_000));
    }

    static void sync(Device alice, Device bob, Device eve) throws Exception {
        int port = port();
        SyncTransport.Handler reverse = request -> {
            byte[] out = new byte[request.length];
            for (int i = 0; i < out.length; i++) out[i] = request[out.length - 1 - i];
            return out;
        };
        Future<String> server = serve(bob, bob.signer, port, alice.key, reverse, 20_000);
        try {
            send(eve, port, bob.key, new byte[1]);
            throw new AssertionError("a stranger was served");
        } catch (IOException | SecurityException expected) {
            check(expected.getMessage().matches("(handshake|closed): .*"), expected.toString());
        }
        fails(SecurityException.class, "untrusted", () -> send(alice, port, eve.key, new byte[1]));
        byte[] big = new byte[1 << 20];
        new SecureRandom().nextBytes(big);
        check(Arrays.equals(reverse.handle(big), send(alice, port, bob.key, big)), "round trip");
        String result = server.get(20, TimeUnit.SECONDS);
        check(result.startsWith("1{") && result.contains("\"untrusted\":1"), result);

        for (SyncTransport.Handler bad : new SyncTransport.Handler[] {
                request -> null, request -> new byte[(1 << 20) + 1],
                request -> { throw new IllegalStateException("secret memory"); }}) {
            Future<String> failing = serve(bob, bob.signer, port, alice.key, bad, 20_000);
            fails(IOException.class, "closed", () -> send(alice, port, bob.key, new byte[1]));
            fails(IOException.class, "handler", () -> failing.get(20, TimeUnit.SECONDS));
        }

        // The key store works for the certificate and fails for the proof, on a native thread.
        Future<String> locked = serve(bob, bob.failingAfter(1), port, alice.key, reverse, 20_000);
        fails(IOException.class, "closed", () -> send(alice, port, bob.key, new byte[1]));
        fails(SecurityException.class, "key", () -> locked.get(20, TimeUnit.SECONDS));
        fails(IOException.class, "timeout", () -> serve(bob, bob.signer, port, alice.key, reverse, 300).get());
        fails(IOException.class, "network", () -> SyncTransport.nativeDial(alice.seed, alice.point, alice.signer, HOST, port, bob.key, big, 5_000));
    }

    static void arguments(Device alice, Device bob) throws Exception {
        SyncTransport.Handler handler = request -> request;
        SyncTransport.PairPrompt prompt = (shown, left) -> null;
        for (long timeout : new long[] {0, -1, 3_600_001, Long.MAX_VALUE}) {
            fails(SecurityException.class, "argument", () -> SyncTransport.nativeDiscover(timeout));
            fails(SecurityException.class, "argument", () -> SyncTransport.nativeServe(bob.seed, bob.point, bob.signer, 47000, alice.key, handler, timeout));
        }
        for (int port : new int[] {0, -1, 65_536}) {
            fails(SecurityException.class, "argument", () -> SyncTransport.nativeServe(bob.seed, bob.point, bob.signer, port, alice.key, handler, 500));
            fails(SecurityException.class, "argument", () -> SyncTransport.nativePairServe(bob.seed, bob.point, bob.signer, port, prompt, 500));
            fails(SecurityException.class, "argument", () -> SyncTransport.nativePairDial(bob.seed, bob.point, bob.signer, HOST, port, prompt, 500));
        }
        for (String host : new String[] {null, "", "localhost", "example.com", "/ip4/127.0.0.1/tcp/1"})
            fails(SecurityException.class, "argument", () -> SyncTransport.nativeDial(bob.seed, bob.point, bob.signer, host, 47000, alice.key, new byte[1], 500));
        for (byte[] key : new byte[][] {null, new byte[0], alice.point, Arrays.copyOf(alice.key, alice.key.length - 1), Arrays.copyOf(alice.key, alice.key.length + 1), new byte[5_000]})
            fails(SecurityException.class, "argument", () -> SyncTransport.nativeDial(bob.seed, bob.point, bob.signer, HOST, 47000, key, new byte[1], 500));
        fails(SecurityException.class, "argument", () -> SyncTransport.nativeServe(bob.seed, bob.point, bob.signer, 47000, alice.key, null, 500));
        fails(SecurityException.class, "argument", () -> SyncTransport.nativePairServe(bob.seed, bob.point, bob.signer, 47000, null, 500));
        fails(SecurityException.class, "argument", () -> SyncTransport.nativePairDial(bob.seed, bob.point, bob.signer, HOST, 47000, null, 500));
        fails(SecurityException.class, "limit", () -> SyncTransport.nativeDial(bob.seed, bob.point, bob.signer, HOST, 47000, alice.key, new byte[(1 << 20) + 1], 500));
        fails(SecurityException.class, "key", () -> SyncTransport.nativeDial(new byte[31], bob.point, bob.signer, HOST, 47000, alice.key, new byte[1], 500));
        fails(SecurityException.class, "key", () -> SyncTransport.nativeDial(bob.seed, bob.point, null, HOST, 47000, alice.key, new byte[1], 500));
        fails(SecurityException.class, "key", () -> SyncTransport.nativeDial(bob.seed, bob.point, alice.signer, HOST, 47000, alice.key, new byte[1], 500));
    }

    static SyncTransport.PairPrompt user(BlockingQueue<String> say, BlockingQueue<String> hear) {
        return (shown, left) -> {
            try {
                check(shown.matches("[0-9]{6}") && left >= 1 && left <= 3, shown);
                say.add(shown);
                return hear.poll(10, TimeUnit.SECONDS);
            } catch (InterruptedException error) {
                throw new IllegalStateException(error);
            }
        };
    }

    static void pairing(Device alice, Device bob) throws Exception {
        int port = port();
        BlockingQueue<String> one = new ArrayBlockingQueue<>(9), two = new ArrayBlockingQueue<>(9);
        Future<byte[]> server = POOL.submit(() -> SyncTransport.nativePairServe(bob.seed, bob.point, bob.signer, port, user(one, two), 20_000));
        byte[] peer = dial(() -> SyncTransport.nativePairDial(alice.seed, alice.point, alice.signer, HOST, port, user(two, one), 20_000));
        check(Arrays.equals(peer, bob.key), "the dialer learns the listener's key");
        check(Arrays.equals(server.get(20, TimeUnit.SECONDS), alice.key), "the listener learns the dialer's key");

        // Cancelled by null, by an exception, and by copying the digits of the own screen.
        SyncTransport.PairPrompt[] bad = {(shown, left) -> null, (shown, left) -> { throw new IllegalStateException("secret"); }, (shown, left) -> shown};
        for (int i = 0; i < bad.length; i++) {
            SyncTransport.PairPrompt prompt = bad[i];
            BlockingQueue<String> digits = new ArrayBlockingQueue<>(9);
            Future<byte[]> waiting = POOL.submit(() -> SyncTransport.nativePairServe(bob.seed, bob.point, bob.signer, port,
                (shown, left) -> { digits.add(shown); return "x"; }, 20_000));
            Callable<byte[]> dial = () -> dial(() -> SyncTransport.nativePairDial(alice.seed, alice.point, alice.signer, HOST, port, prompt, 20_000));
            if (i < 2) fails(IOException.class, "cancelled", dial); else fails(SecurityException.class, "code", dial);
            fails(SecurityException.class, "code", () -> waiting.get(20, TimeUnit.SECONDS));
            check(digits.size() == 3, "three entries");
        }
    }

    public static void main(String[] args) throws Exception {
        System.load(args[0]);
        Device alice = new Device(), bob = new Device(), eve = new Device();
        check(NativeCrypto.deviceKeyId(alice.key).length == 48, "the shared entry points are in this library");
        arguments(alice, bob);
        sync(alice, bob, eve);
        pairing(alice, bob);
        String found = SyncTransport.nativeDiscover(300);
        check(found.startsWith("[") && found.endsWith("]"), found);
        POOL.shutdown();
        check(POOL.awaitTermination(10, TimeUnit.SECONDS), "threads left");
        System.out.println("ok");
    }
}
