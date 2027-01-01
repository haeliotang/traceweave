# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later

import importlib.util
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import unittest
import zipfile


def android_platform():
    """android.jar from the usual SDK variables, or None."""
    roots = [os.environ.get('ANDROID_HOME'), os.environ.get('ANDROID_SDK_ROOT'), '/opt/homebrew/share/android-commandlinetools',
             Path.home() / 'Library/Android/sdk']
    for path in [Path('/private/tmp/traceform-android-tools/platform/android-35/android.jar'),
                 *(Path(root, 'platforms/android-35/android.jar') for root in roots if root)]:
        if path.is_file():
            return path
    return None


class TestNativeSdkDependencies(unittest.TestCase):
    def test_unknown_score_entry_is_usable_from_built_sdk(self):
        root = Path(__file__).resolve().parents[1]
        android_jar = android_platform()
        if android_jar is None or any(not shutil.which(tool) for tool in ('javac', 'jdeps', 'jar')):
            self.skipTest('Android platform or JDK tools unavailable')
        spec = importlib.util.spec_from_file_location('native_android_build', root / 'scripts/build_native_android.py')
        build = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(build)
        with tempfile.TemporaryDirectory() as directory:
            base = Path(directory)
            classes = base / 'classes'
            classes.mkdir()
            subprocess.run(['javac', '--release', '8', '-classpath', str(android_jar), '-d', str(classes),
                            *map(str, [*(root / 'agent_os/crypto_jni/java').rglob('*.java'), *sorted((root / 'android/src').rglob('*.java'))])], check=True, capture_output=True)
            sdk = base / 'traceweave-sdk.jar'
            build.build_sdk_jar(classes, sdk, android_jar)
            client = base / 'UnknownScoreClient.java'
            client.write_text('''import com.inceptless.traceweave.edge.UniformPrivateAlignment;
public final class UnknownScoreClient {
    public static String compute(android.content.Context context, String[] command,
        java.io.File circuit, java.io.File request, byte[][] owners,
        String ownBits) throws Exception {
        return UniformPrivateAlignment.computeApproved(context, command, circuit, request, owners, ownBits);
    }
}''')
            result = subprocess.run(['javac', '--release', '8', '-classpath', str(sdk) + ':' + str(android_jar),
                                     '-d', str(base), str(client)], capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            analysis = subprocess.run(['jdeps', '-verbose:class', '-filter:none', str(sdk)],
                                      check=True, capture_output=True, text=True)
            with zipfile.ZipFile(sdk) as archive:
                entries = set(archive.namelist())
            referenced = set(re.findall(r'->\s+(com\.inceptless\.traceweave\.[\w$.]+)', analysis.stdout))
            # The verifier's Java face must travel with the SDK, or every approval would be refused.
            self.assertIn('com.inceptless.traceweave.crypto.NativeCrypto', referenced)
            self.assertEqual(sorted(name for name in referenced if name.replace('.', '/') + '.class' not in entries), [])

    def test_built_sdk_contains_every_referenced_traceweave_class(self):
        root = Path(__file__).resolve().parents[1]
        sdk = root / 'android/build/traceweave-sdk.jar'
        if not sdk.exists() or not shutil.which('jdeps'):
            self.skipTest('built Android SDK or JDK dependency analyzer unavailable')
        result = subprocess.run(['jdeps', '-verbose:class', '-filter:none', str(sdk)], check=True, capture_output=True, text=True)
        with zipfile.ZipFile(sdk) as archive:
            entries = set(archive.namelist())
        referenced = set(re.findall(r'->\s+(com\.inceptless\.traceweave\.[\w$.]+)', result.stdout))
        self.assertTrue(referenced, 'SDK dependency analysis produced no Traceweave references')
        missing = sorted(name for name in referenced if name.replace('.', '/') + '.class' not in entries)
        self.assertEqual(missing, [], 'SDK references classes absent from its archive')
