// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import com.inceptless.traceweave.crypto.NativeCrypto;

import java.io.IOException;
import java.io.InputStream;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.ServerSocket;
import java.net.Socket;
import java.nio.charset.StandardCharsets;
import java.security.KeyPair;
import java.security.KeyPairGenerator;
import java.security.SecureRandom;
import java.security.Signature;
import java.security.interfaces.ECPublicKey;
import java.security.spec.ECGenParameterSpec;
import java.util.concurrent.Callable;

/** A second device for the sync checks. Test only; used on the host and on a device. */
final class SyncProbe {
    private static final int WAIT_MS = 20_000;

    private SyncProbe() {}

    /** A new device key held in memory, for the side that is not under test. */
    static final class SoftwareKey implements SyncTransport.DeviceKey {
        private final KeyPair pair;
        private final byte[] seed = new byte[32];

        SoftwareKey() throws Exception {
            KeyPairGenerator generator = KeyPairGenerator.getInstance("EC");
            generator.initialize(new ECGenParameterSpec("secp256r1"));
            pair = generator.generateKeyPair();
            new SecureRandom().nextBytes(seed);
        }

        @Override public byte[] p256() {
            return DeviceKeyRecord.point((ECPublicKey) pair.getPublic());
        }

        @Override public byte[] seed() {
            return seed.clone();
        }

        @Override public byte[] sign(byte[] message) throws Exception {
            Signature signature = Signature.getInstance("SHA256withECDSA");
            signature.initSign(pair.getPrivate());
            signature.update(message);
            return signature.sign();
        }

        byte[] publicKey() {
            return NativeCrypto.devicePublicKey(seed, p256(), this);
        }
    }

    /**
     * Plays the user who reads the digits of this device to the other one, over a loopback port.
     * One side listens, the other one connects; both may be different apps.
     */
    static SyncTransport.PairPrompt user(int port, boolean listens) {
        return (shown, attemptsLeft) -> {
            try (Socket socket = listens ? accept(port) : connect(port)) {
                socket.setSoTimeout(WAIT_MS);
                socket.getOutputStream().write(shown.getBytes(StandardCharsets.US_ASCII));
                byte[] other = new byte[6];
                InputStream input = socket.getInputStream();
                for (int index = 0; index < other.length; index++) {
                    int value = input.read();
                    if (value < 0) return null;
                    other[index] = (byte) value;
                }
                return new String(other, StandardCharsets.US_ASCII);
            } catch (IOException error) {
                return null;
            }
        };
    }

    private static Socket accept(int port) throws IOException {
        try (ServerSocket server = new ServerSocket(port, 1, InetAddress.getByName("127.0.0.1"))) {
            server.setSoTimeout(WAIT_MS);
            return server.accept();
        }
    }

    private static Socket connect(int port) throws IOException {
        return retry(() -> {
            Socket socket = new Socket();
            try {
                socket.connect(new InetSocketAddress("127.0.0.1", port), 1_000);
                return socket;
            } catch (IOException error) {
                socket.close();
                throw error;
            }
        });
    }

    /** Repeats a connection until the other side listens. Other failures are passed on at once. */
    static <T> T dialing(Callable<T> dial) throws Exception {
        long end = System.nanoTime() + WAIT_MS * 1_000_000L;
        while (true) {
            try {
                return dial.call();
            } catch (IOException error) {
                if (!"network".equals(SyncFailure.reason(error)) || System.nanoTime() > end) throw error;
                Thread.sleep(50);
            }
        }
    }

    private interface Attempt<T> {
        T run() throws IOException;
    }

    private static <T> T retry(Attempt<T> attempt) throws IOException {
        long end = System.nanoTime() + WAIT_MS * 1_000_000L;
        while (true) {
            try {
                return attempt.run();
            } catch (IOException error) {
                if (System.nanoTime() > end) throw error;
            }
            try {
                Thread.sleep(50);
            } catch (InterruptedException error) {
                Thread.currentThread().interrupt();
                throw new IOException("interrupted");
            }
        }
    }
}
