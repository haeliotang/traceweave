// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import android.app.Activity;
import android.os.Bundle;
import android.util.Log;

import com.inceptless.traceweave.crypto.NativeCrypto;

import java.security.KeyStore;
import java.security.PublicKey;
import java.security.Signature;
import java.security.interfaces.ECPublicKey;
import java.util.Arrays;

/** Synthetic-only checks in an isolated app UID. Run twice: the second run checks a restart. */
public final class DeviceIdentityValidationActivity extends Activity {
    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        new Thread(() -> {
            try {
                String previous = getSharedPreferences("identity_validation", 0).getString("key_id", "");
                if (previous.isEmpty()) {
                    try {
                        DeviceIdentity.open(this, 0);
                        throw new IllegalStateException("identity created without request");
                    } catch (DeviceIdentity.MissingException expected) {
                        // Only a pairing makes one.
                    }
                }
                DeviceIdentity identity = DeviceIdentity.openOrCreate(this, 0);
                byte[] publicKey = identity.publicKey();
                require(identity.keyId().equals(KeyedMac.hex(NativeCrypto.deviceKeyId(publicKey))), "key id");
                require(Arrays.equals(publicKey, DeviceIdentity.open(this, 1).publicKey()), "identity changed");
                require(previous.isEmpty() || previous.equals(identity.keyId()), "identity changed after restart");

                KeyStore keys = KeyStore.getInstance("AndroidKeyStore");
                keys.load(null);
                for (String alias : new String[]{DeviceIdentity.SIGNER_ALIAS, DeviceIdentity.SEED_ALIAS})
                    require(keys.getKey(alias, null).getEncoded() == null, "a key can be exported");
                PublicKey half = keys.getCertificate(DeviceIdentity.SIGNER_ALIAS).getPublicKey();
                require(Arrays.equals(identity.p256(), DeviceKeyRecord.point((ECPublicKey) half)), "the P-256 point differs");
                byte[] message = new byte[32];
                Arrays.fill(message, (byte) 42);
                byte[] signature = identity.sign(message);
                require(verifies(half, message, signature), "signature failed");
                message[0] ^= 1;
                require(!verifies(half, message, signature), "a changed message was accepted");

                getSharedPreferences("identity_validation", 0).edit().putString("key_id", identity.keyId()).commit();
                Log.i("AgentOsDeviceIdentity", "PASS synthetic_identity_sign_verify_restart signer="
                    + KeystoreKeys.protection(DeviceIdentity.SIGNER_ALIAS));
            } catch (Throwable error) {
                Log.e("AgentOsDeviceIdentity", "FAIL " + error.getClass().getSimpleName() + ": " + error.getMessage());
            } finally {
                finish();
            }
        }, "synthetic-device-identity").start();
    }

    private static boolean verifies(PublicKey key, byte[] message, byte[] signature) throws Exception {
        Signature verifier = Signature.getInstance("SHA256withECDSA");
        verifier.initVerify(key);
        verifier.update(message);
        return verifier.verify(signature);
    }

    private static void require(boolean condition, String message) {
        if (!condition) throw new IllegalStateException(message);
    }
}
