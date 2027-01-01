// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

package android.content;

import java.io.File;
import java.util.HashMap;
import java.util.Map;

/** One installed app: a directory and its preferences. Preferences live as long as the test. */
public class Context {
    public static final int MODE_PRIVATE = 0;
    private final File root;
    private final Map<String, MemoryPreferences> preferences = new HashMap<>();

    public Context(File root) {
        this.root = root;
        getFilesDir();
        getNoBackupFilesDir();
    }

    private File folder(String name) {
        File folder = new File(root, name);
        folder.mkdirs();
        return folder;
    }

    public Context getApplicationContext() { return this; }
    public File getFilesDir() { return folder("files"); }
    public File getNoBackupFilesDir() { return folder("no_backup"); }
    public File getDatabasePath(String name) { return new File(folder("databases"), name); }

    public boolean deleteDatabase(String name) {
        boolean deleted = getDatabasePath(name).delete();
        for (String suffix : new String[]{"-journal", "-wal", "-shm"}) new File(getDatabasePath(name) + suffix).delete();
        return deleted;
    }

    public synchronized SharedPreferences getSharedPreferences(String name, int mode) {
        return preferences.computeIfAbsent(name, ignored -> new MemoryPreferences());
    }
}
