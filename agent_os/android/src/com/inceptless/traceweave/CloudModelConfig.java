// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import android.content.Context;
import android.content.SharedPreferences;
import android.util.Base64;

import java.nio.charset.StandardCharsets;

/**
 * The optional cloud model. The API key is sealed for one endpoint: if the stored address is
 * changed, the key does not open and is not sent to the new one.
 */
final class CloudModelConfig {
    private static final String PREFS_NAME = "agent_os_cloud_model_prefs";
    private static final String KEY_ENABLED = "cloud_model_enabled";
    private static final String KEY_ENDPOINT_URL = "cloud_endpoint_url";
    private static final String KEY_API_KEY = "cloud_api_key";
    private static final String KEY_MODEL_NAME = "cloud_model_name";
    private static final String KEY_TIMEOUT_MILLIS = "cloud_timeout_millis";
    private static final String KEY_TEMPERATURE = "cloud_temperature";
    private static final String KEY_REENTER = "cloud_api_key_reenter";
    private static final String KEY_ALIAS = "traceweave.agentos.cloud-api-key.v2";
    private static final String OLD_KEY_ALIAS = "traceweave.agentos.cloud-api-key.v1";
    private static final String API_KEY_PREFIX = "android-keystore:v2:";
    private static final int KEY_NUMBER = 1;

    static final int DEFAULT_TIMEOUT_MILLIS = 15000;
    static final double DEFAULT_TEMPERATURE = 0.1;
    static final String DEFAULT_MODEL = "deepseek-flash";

    final boolean enabled;
    final String endpointUrl;
    final String apiKey;
    final String modelName;
    final int timeoutMillis;
    final double temperature;

    CloudModelConfig(boolean enabled, String endpointUrl, String apiKey, String modelName,
                     int timeoutMillis, double temperature) {
        this.enabled = enabled;
        this.endpointUrl = endpointUrl == null ? "" : endpointUrl.trim();
        this.apiKey = apiKey == null ? "" : apiKey.trim();
        this.modelName = modelName == null || modelName.trim().isEmpty() ? DEFAULT_MODEL : modelName.trim();
        this.timeoutMillis = timeoutMillis >= 10000 ? timeoutMillis : DEFAULT_TIMEOUT_MILLIS;
        this.temperature = temperature >= 0.0 && temperature <= 1.0 ? temperature : DEFAULT_TEMPERATURE;
    }

    boolean isConfigured() {
        return enabled && !endpointUrl.isEmpty();
    }

    static CloudModelConfig load(Context context) {
        SharedPreferences prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE);
        String stored = prefs.getString(KEY_API_KEY, "");
        if (!stored.isEmpty() && !stored.startsWith(API_KEY_PREFIX)) {
            dropOldKey(prefs);
            stored = "";
        }
        String apiKey = "";
        if (!stored.isEmpty()) {
            try {
                apiKey = open(stored.substring(API_KEY_PREFIX.length()), prefs.getString(KEY_ENDPOINT_URL, ""));
            } catch (Exception error) {
                // Not usable for this endpoint. The settings page asks for it again.
                apiKey = "";
            }
        }
        return new CloudModelConfig(
            prefs.getBoolean(KEY_ENABLED, false),
            prefs.getString(KEY_ENDPOINT_URL, ""),
            apiKey,
            prefs.getString(KEY_MODEL_NAME, DEFAULT_MODEL),
            prefs.getInt(KEY_TIMEOUT_MILLIS, DEFAULT_TIMEOUT_MILLIS),
            Double.longBitsToDouble(prefs.getLong(KEY_TEMPERATURE, Double.doubleToLongBits(DEFAULT_TEMPERATURE)))
        );
    }

    /** Values of older versions are plain or not bound to an endpoint, so they are not taken over. */
    private static void dropOldKey(SharedPreferences prefs) {
        prefs.edit().remove(KEY_API_KEY).putBoolean(KEY_REENTER, true).commit();
        try {
            KeystoreKeys.delete(OLD_KEY_ALIAS);
        } catch (Exception ignored) {
            // The value it protected is gone.
        }
    }

    /** True if an API key was stored but cannot be used; the user has to enter it again. */
    static boolean needsApiKeyAgain(Context context) {
        CloudModelConfig config = load(context);
        SharedPreferences prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE);
        return prefs.getBoolean(KEY_REENTER, false)
            || (config.apiKey.isEmpty() && !prefs.getString(KEY_API_KEY, "").isEmpty());
    }

    boolean save(Context context) {
        String encryptedApiKey;
        try {
            encryptedApiKey = apiKey.isEmpty() ? "" : API_KEY_PREFIX + seal(apiKey, endpointUrl);
        } catch (Exception error) {
            return false;
        }
        SharedPreferences.Editor editor = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE).edit();
        editor.putBoolean(KEY_ENABLED, enabled);
        editor.putString(KEY_ENDPOINT_URL, endpointUrl);
        editor.putString(KEY_API_KEY, encryptedApiKey);
        editor.putString(KEY_MODEL_NAME, modelName);
        editor.putInt(KEY_TIMEOUT_MILLIS, timeoutMillis);
        editor.putLong(KEY_TEMPERATURE, Double.doubleToLongBits(temperature));
        editor.remove(KEY_REENTER);
        return editor.commit();
    }

    private static String[] place(String endpointUrl) {
        return new String[]{"cloud_model", "api_key", KEY_ALIAS,
            EndpointName.of(CloudModelClient.normalizeEndpointUrl(endpointUrl))};
    }

    private static String seal(String apiKey, String endpointUrl) throws Exception {
        if (!KeystoreKeys.exists(KEY_ALIAS)) KeystoreKeys.createAes(KEY_ALIAS);
        return Base64.encodeToString(SealedBlob.seal(number -> KeystoreKeys.secret(KEY_ALIAS), KEY_NUMBER,
            apiKey.getBytes(StandardCharsets.UTF_8), place(endpointUrl)), Base64.NO_WRAP);
    }

    private static String open(String encoded, String endpointUrl) throws Exception {
        byte[] plain = SealedBlob.open(number -> number == KEY_NUMBER ? KeystoreKeys.secret(KEY_ALIAS) : null,
            Base64.decode(encoded, Base64.NO_WRAP), place(endpointUrl));
        return new String(plain, StandardCharsets.UTF_8);
    }
}
