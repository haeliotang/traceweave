# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later

from contextlib import redirect_stdout
import io
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest import mock

from scripts import owner_approval_fixture as approvals
from scripts import verify_computation_restart_usb as probe

ROOT = Path(__file__).resolve().parents[1]
EDGE = ROOT / 'android/src/com/inceptless/traceweave/edge'
RECEIVER = ROOT / 'android/lifecycle_probe/src/org/traceform/edge/SyntheticComputationRestartReceiver.java'

# Only what the receiver touches. Each broadcast runs in its own process, as after a restart.
STUBS = {
    'android/app/ActivityManager.java': """package android.app;
public class ActivityManager {
    public static class MemoryInfo { public long availMem; public boolean lowMemory; }
    public void getMemoryInfo(MemoryInfo info) { }
}""",
    'android/content/Context.java': """package android.content;
import java.io.File;
public class Context {
    public static final String ACTIVITY_SERVICE = "activity";
    private final File root;
    public Context(File root) { this.root = root; }
    private File folder(String name) { File folder = new File(root, name); folder.mkdirs(); return folder; }
    public File getFilesDir() { return folder("files"); }
    public File getCacheDir() { return folder("cache"); }
    public Object getSystemService(String name) { return new android.app.ActivityManager(); }
}""",
    'android/content/Intent.java': """package android.content;
public class Intent {
    private final java.util.Map<String, String> extras = new java.util.HashMap<>();
    public Intent putExtra(String name, String value) { extras.put(name, value); return this; }
    public String getStringExtra(String name) { return extras.get(name); }
}""",
    'android/content/BroadcastReceiver.java': """package android.content;
public abstract class BroadcastReceiver { public abstract void onReceive(Context context, Intent intent); }""",
    'android/os/Process.java': """package android.os;
public class Process {
    public static int myPid() {
        return Integer.parseInt(java.lang.management.ManagementFactory.getRuntimeMXBean().getName().split("@")[0]);
    }
}""",
    'NativeVerificationJob.java': """package com.inceptless.traceweave.edge;
final class NativeVerificationJob {
    static void write(java.io.File file, org.json.JSONObject report) throws Exception {
        java.nio.file.Files.write(file.toPath(), report.toString().getBytes("UTF-8"));
    }
}""",
    'Broadcast.java': """package com.inceptless.traceweave.edge;
import android.content.*;
public final class Broadcast {
    public static void main(String[] args) {
        new SyntheticComputationRestartReceiver().onReceive(new Context(new java.io.File(args[0])),
            new Intent().putExtra("phase", args[1]).putExtra("nonce", args[2]));
    }
}""",
}

# Runs the app's shell commands in a folder, and the real receiver for a broadcast.
ADB = """#!{python}
import shlex, subprocess, sys
command = shlex.split(sys.argv[4])
if command[0] == 'run-as':
    sys.exit(subprocess.run(command[2:], cwd={app!r}).returncode)
if command[:2] == ['am', 'broadcast']:
    extras = dict(zip(command[5::3], command[6::3]))
    sys.exit(subprocess.run(['java', '-Djava.library.path={library}', '-cp', {classes!r},
        'com.inceptless.traceweave.edge.Broadcast', {app!r}, extras['phase'], extras['nonce']]).returncode)
assert command[:2] == ['am', 'force-stop'], command
"""


class TestComputationRestartProbe(unittest.TestCase):
    def test_host_request_is_reserved_once_and_refused_after_a_restart(self):
        with tempfile.TemporaryDirectory() as directory:
            base = Path(directory)
            classes, app = base / 'classes', base / 'app'
            classes.mkdir()
            app.mkdir()
            sources = []
            for name, text in STUBS.items():
                path = base / 'stubs' / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(text)
                sources.append(path)
            shim = ROOT / 'agent_os/tests/host_shim'
            names = ('AlignmentQueryLease', 'ComputationSessions', 'OwnerAuthentication', 'PrivateAlignmentOutput',
                     'PrivateParticipant', 'UniformPrivateAlignment')
            approvals.compile_java(classes, [*sources, *sorted((shim / 'org/json').glob('*.java')),
                                             shim / 'android/util/Log.java',
                                             *(EDGE / (name + '.java') for name in names), RECEIVER])
            adb, output = base / 'adb', base / 'report.json'
            adb.write_text(ADB.format(python=sys.executable, app=str(app), classes=str(classes),
                                      library=approvals.library_directory()))
            adb.chmod(0o755)

            def run():
                argv = ['probe', '--adb', str(adb), '--serial', 'synthetic', '--output', str(output)]
                with mock.patch.object(sys, 'argv', argv), redirect_stdout(io.StringIO()):
                    return probe.main(), json.loads(output.read_text())

            code, report = run()
            self.assertEqual((code, report['passed']), (0, True), report)
            self.assertTrue(report['replay']['replay_rejected'])
            self.assertTrue(report['app_restarted'])
            self.assertEqual({path.name for path in (app / probe.REQUEST).iterdir()}, set(probe.REQUEST_FILES))
            # A device with an old ledger proves nothing about this run.
            code, report = run()
            self.assertEqual((code, report['passed']), (1, False))
            self.assertIn('fresh isolated reservation required', report['reserve']['error'])
            self.assertNotIn('replay', report)


if __name__ == '__main__':
    unittest.main()
