// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import com.inceptless.traceweave.crypto.NativeCrypto.EcdsaSigner;

/** The native methods of the app's class, exactly as in section 6.2 of the contract. */
public final class SyncTransport {
    public interface Handler { byte[] handle(byte[] request); }

    public interface PairPrompt { String ask(String shown, int attemptsLeft); }

    private SyncTransport() {}

    public static native String nativeDiscover(long timeoutMs);

    public static native String nativeRejections();

    public static native int nativeServe(byte[] seed, byte[] p256, EcdsaSigner signer, int port,
                                         byte[] peerPublicKey, Handler handler, long timeoutMs);

    public static native byte[] nativeDial(byte[] seed, byte[] p256, EcdsaSigner signer, String host,
                                           int port, byte[] peerPublicKey, byte[] request, long timeoutMs);

    public static native byte[] nativePairServe(byte[] seed, byte[] p256, EcdsaSigner signer, int port,
                                                PairPrompt prompt, long timeoutMs);

    public static native byte[] nativePairDial(byte[] seed, byte[] p256, EcdsaSigner signer, String host,
                                               int port, PairPrompt prompt, long timeoutMs);
}
