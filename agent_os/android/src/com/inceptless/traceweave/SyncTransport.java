// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import com.inceptless.traceweave.crypto.NativeCrypto;

import java.io.IOException;
import java.util.Arrays;
import java.util.Map;
import java.util.TreeMap;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * The sync channel. The native side runs the whole session: handshake, device proofs, pairing
 * code, framing and limits. Nothing here can be turned off, and without the library sync is off.
 */
final class SyncTransport {
    static final int SYNC_PORT = 47960;
    static final int PAIR_PORT = 47961;

    /** The two halves of the device key. */
    interface DeviceKey extends NativeCrypto.EcdsaSigner {
        /** The P-256 point, 65 bytes. */
        byte[] p256();
        /** A fresh copy of the ML-DSA seed; the caller wipes it. */
        byte[] seed() throws Exception;
    }

    /** Answers one request of the paired device. An exception ends the session. */
    interface Handler {
        byte[] handle(byte[] request);
    }

    /** Runs on the thread that called; may block until the user has typed. */
    interface PairPrompt {
        /** Shows this device's digits and returns the other device's digits; null cancels. */
        String ask(String shown, int attemptsLeft);
    }

    private SyncTransport() {}

    static boolean available() {
        return NativeLibrary.available();
    }

    /** Devices that wait to be paired on this network, as JSON. Nothing in it is trusted. */
    static String discover(long timeoutMs) throws IOException {
        NativeLibrary.require();
        return nativeDiscover(timeoutMs);
    }

    /** Answers one session of one paired device; returns the number of answered requests. */
    static int serve(DeviceKey key, int port, byte[] peer, Handler handler, long timeoutMs) throws Exception {
        NativeLibrary.require();
        byte[] seed = key.seed();
        try {
            return nativeServe(seed, key.p256(), key, port, peer, handler, timeoutMs);
        } finally {
            Arrays.fill(seed, (byte) 0);
        }
    }

    static byte[] dial(DeviceKey key, String host, int port, byte[] peer, byte[] request, long timeoutMs)
            throws Exception {
        NativeLibrary.require();
        byte[] seed = key.seed();
        try {
            return nativeDial(seed, key.p256(), key, host, port, peer, request, timeoutMs);
        } finally {
            Arrays.fill(seed, (byte) 0);
        }
    }

    /** Returns the full public key of the other device once both users typed the right digits. */
    static byte[] pairServe(DeviceKey key, int port, PairPrompt prompt, long timeoutMs) throws Exception {
        NativeLibrary.require();
        byte[] seed = key.seed();
        try {
            return nativePairServe(seed, key.p256(), key, port, prompt, timeoutMs);
        } finally {
            Arrays.fill(seed, (byte) 0);
        }
    }

    static byte[] pairDial(DeviceKey key, String host, int port, PairPrompt prompt, long timeoutMs)
            throws Exception {
        NativeLibrary.require();
        byte[] seed = key.seed();
        try {
            return nativePairDial(seed, key.p256(), key, host, port, prompt, timeoutMs);
        } finally {
            Arrays.fill(seed, (byte) 0);
        }
    }

    /** What the last listening call on this thread turned away: reason and count. */
    static Map<String, Integer> refusals() {
        return parseRefusals(nativeRejections());
    }

    private static final Pattern REFUSAL = Pattern.compile("\"([a-z]{1,32})\":(\\d{1,9})");

    static Map<String, Integer> parseRefusals(String json) {
        TreeMap<String, Integer> result = new TreeMap<>();
        Matcher matcher = REFUSAL.matcher(json == null ? "" : json);
        while (matcher.find()) result.put(matcher.group(1), Integer.parseInt(matcher.group(2)));
        return result;
    }

    private static native String nativeDiscover(long timeoutMs);

    private static native int nativeServe(byte[] seed, byte[] p256, NativeCrypto.EcdsaSigner signer, int port,
                                          byte[] peerPublicKey, Handler handler, long timeoutMs);

    private static native byte[] nativeDial(byte[] seed, byte[] p256, NativeCrypto.EcdsaSigner signer, String host,
                                            int port, byte[] peerPublicKey, byte[] request, long timeoutMs);

    private static native byte[] nativePairServe(byte[] seed, byte[] p256, NativeCrypto.EcdsaSigner signer, int port,
                                                 PairPrompt prompt, long timeoutMs);

    private static native byte[] nativePairDial(byte[] seed, byte[] p256, NativeCrypto.EcdsaSigner signer, String host,
                                                int port, PairPrompt prompt, long timeoutMs);

    private static native String nativeRejections();
}
