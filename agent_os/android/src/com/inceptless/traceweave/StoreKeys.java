// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import java.util.HashMap;
import java.util.Map;

import javax.crypto.SecretKey;

/** The keys of the local database. They are created with the database and never replaced silently. */
final class StoreKeys implements SealedBlob.Keys, AuditAnchorSession.Keys {
    /** Number of the storage key for new values; a value names the key that sealed it. */
    static final int CURRENT = 2;
    static final String STORAGE = "com.inceptless.traceweave.local.v2";
    static final String CONTENT = "com.inceptless.traceweave.content.v1";
    static final String ANCHOR = "traceweave-audit-anchor-v2";
    /** Read only, during the upgrade of an old database. */
    static final String LEGACY_STORAGE = "com.inceptless.traceweave.local.v1";
    static final String LEGACY_ANCHOR = "traceweave-audit-anchor-v1";

    private final Map<String, SecretKey> known = new HashMap<>();

    @Override public SecretKey key(int number) throws Exception {
        if (number != CURRENT) throw new SealedBlob.DamagedException("Unknown storage key number");
        return existing(STORAGE);
    }

    /** The anchor key. */
    @Override public SecretKey key() throws Exception {
        return existing(ANCHOR);
    }

    SecretKey content() throws Exception {
        return existing(CONTENT);
    }

    private synchronized SecretKey existing(String alias) throws Exception {
        SecretKey key = known.get(alias);
        if (key != null) return key;
        key = KeystoreKeys.secret(alias);
        if (key == null) throw new SecurityException("The storage key of this database is missing");
        known.put(alias, key);
        return key;
    }

    /** Only while the database is created or upgraded. */
    synchronized void createStorage() throws Exception {
        if (!KeystoreKeys.exists(STORAGE)) KeystoreKeys.createAes(STORAGE);
        if (!KeystoreKeys.exists(CONTENT)) KeystoreKeys.createMac(CONTENT);
    }

    /** Only while the database is created or upgraded, or when the user accepted a break. */
    synchronized void createAnchor() throws Exception {
        if (!KeystoreKeys.exists(ANCHOR)) KeystoreKeys.createMac(ANCHOR);
    }

    /** The database is gone; so is everything these keys protected. */
    synchronized void deleteAll() throws Exception {
        known.clear();
        for (String alias : new String[]{STORAGE, CONTENT, ANCHOR, LEGACY_STORAGE, LEGACY_ANCHOR})
            KeystoreKeys.delete(alias);
    }
}
