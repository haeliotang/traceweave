// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package com.inceptless.traceweave;

public final class SyncResultDescribeHostTest {
    public static void main(String[] args) {
        expect("", "尚未同步", "Never synced");
        expect("ok:3", "已同步 · 3 条变更", "Synced · 3 changes");
        expect("ok", "已同步", "Synced");
        expect("failed:network", "对端不在线", "Peer offline");
        expect("failed:timeout", "对端不在线", "Peer offline");
        expect("failed:closed_late", "被对方设备结束，可能超出同步上限", "Ended by the other device, maybe over the sync limit");
        expect("failed:closed", "失败", "Failed");
        expect("failed:untrusted", "失败", "Failed");
        System.out.println("SYNC_DESCRIBE_OK");
    }

    private static void expect(String raw, String zh, String en) {
        String chinese = SyncResultText.describe(raw, false);
        String english = SyncResultText.describe(raw, true);
        if (!zh.equals(chinese)) throw new AssertionError("zh for '" + raw + "' was '" + chinese + "'");
        if (!en.equals(english)) throw new AssertionError("en for '" + raw + "' was '" + english + "'");
    }
}
