// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package android.content;

/** Enough for building the request of an external action; it is never sent. */
public final class Intent {
    public Intent(String action) { }
    public Intent setDataAndType(android.net.Uri data, String type) { return this; }
    public Intent addCategory(String category) { return this; }
    public Intent setType(String type) { return this; }
    public Intent putExtra(String name, String value) { return this; }
    public Intent putExtra(String name, long value) { return this; }
}
