# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later

from contextlib import redirect_stdout
import io
import json
from pathlib import Path
import re
import shutil
import sys
import tempfile
import unittest
from unittest import mock
import zipfile

from scripts import build_native_lifecycle_probe as build

ROOT = Path(__file__).resolve().parents[1]


class TestLifecycleProbeBuild(unittest.TestCase):
    def test_every_program_the_probe_starts_has_a_build_script(self):
        started = {name for path in (ROOT / 'android/lifecycle_probe/src').rglob('*.java')
                   for name in re.findall(r'"(lib\w+\.so)"', path.read_text())}
        self.assertIn(build.PRESSURE_LIBRARY, started)
        scripts = ''.join(path.read_text() for path in (ROOT / 'scripts').glob('build_*.py'))
        self.assertEqual([name for name in sorted(started) if name not in scripts], [])

    def test_the_package_holds_the_pressure_program(self):
        """The packaging steps with stand-ins for the Android tools; the program is not compiled here."""
        commands = []

        def tool(command, **_):
            commands.append(command)
            name, option = Path(command[0]).name, dict(zip(command, command[1:]))
            if name == 'd8':
                Path(option['--output'], 'classes.dex').write_bytes(b'dex')
            elif name == 'aapt2':
                zipfile.ZipFile(option['-o'], 'w').close()
            elif name == 'zipalign':
                shutil.copyfile(command[-2], command[-1])
            elif name.endswith('-clang'):
                Path(option['-o']).write_bytes(b'pressure program')

        with tempfile.TemporaryDirectory() as directory:
            base = Path(directory)
            (base / 'production').mkdir()
            with zipfile.ZipFile(base / 'production/traceweave.apk', 'w') as archive:
                archive.writestr('lib/arm64-v8a/libtraceweave.so', b'core')
            argv = ['build', '--ndk-root', 'ndk', '--build-tools', 'tools', '--android-jar', 'android.jar',
                    '--production-build', str(base / 'production'), '--keystore', 'key', '--output-dir', str(base / 'out')]
            with mock.patch.object(sys, 'argv', argv), mock.patch.object(build.subprocess, 'run', tool), \
                    mock.patch.object(build, 'signing_password', return_value='synthetic'), \
                    mock.patch.object(build, 'sign_apk', lambda *args: shutil.copyfile(args[4], args[5])), \
                    redirect_stdout(io.StringIO()):
                build.main()
            with zipfile.ZipFile(base / 'out/probe.apk') as archive:
                self.assertEqual(archive.read('lib/arm64-v8a/' + build.PRESSURE_LIBRARY), b'pressure program')
                self.assertEqual(archive.read('lib/arm64-v8a/libtraceweave.so'), b'core')
            report = json.loads((base / 'out/build_report.json').read_text())
            self.assertIn(build.PRESSURE_SOURCE, report['source_sha256'])
        compiled = [command for command in commands if str(ROOT / build.PRESSURE_SOURCE) in command]
        self.assertEqual(len(compiled), 1)


if __name__ == '__main__':
    unittest.main()
