// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

/**
 * An old database has sealed rows and its key was not found. The upgrade stops before it changes
 * anything: the key store may answer at the next start. Only the user may give the rows up.
 */
final class StorageKeyMissingException extends IllegalStateException {
    final long rows;

    StorageKeyMissingException(long rows) {
        super("The key of the old database was not found; the old database was kept");
        this.rows = rows;
    }
}
