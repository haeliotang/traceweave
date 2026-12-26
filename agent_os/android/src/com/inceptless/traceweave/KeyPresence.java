// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

import java.security.KeyStore;
import java.security.KeyStoreException;
import java.util.Collections;

/** Whether a key store has an entry. */
final class KeyPresence {
    private KeyPresence() {}

    /**
     * Android's key store may answer "no" to {@code containsAlias} when it failed, and only log the
     * error. Reading the key reports the same failure as an exception, and the list of names must
     * agree, so "no" is believed only after all three. Throws if there is no clear answer.
     */
    static boolean contains(KeyStore store, String alias) throws Exception {
        if (store.containsAlias(alias)) return true;
        if (store.getKey(alias, null) != null || Collections.list(store.aliases()).contains(alias))
            throw new KeyStoreException("The key store gives no clear answer");
        return false;
    }
}
