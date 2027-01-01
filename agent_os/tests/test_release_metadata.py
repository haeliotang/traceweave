# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later

import hashlib
import json
import os
from pathlib import Path
import sys
import unittest
import importlib.util
import tempfile
import zipfile


ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("release_verifier", ROOT / "agent_os/scripts/verify_release_android.py")
verifier = importlib.util.module_from_spec(spec)
spec.loader.exec_module(verifier)
prepare_spec = importlib.util.spec_from_file_location("release_preparer", ROOT / "agent_os/scripts/prepare_release_android.py")
preparer = importlib.util.module_from_spec(prepare_spec)
prepare_spec.loader.exec_module(preparer)
sys.path.insert(0, str(ROOT / "agent_os/scripts"))
import build_sync_library_android as sync_builder  # noqa: E402
import release_preflight_android as preflight  # noqa: E402

ONE, TWO, EVIL = "1" * 64, "2" * 64, "e" * 64
PLAIN = f"""Verified using v2 scheme (APK Signature Scheme v2): true
Signer #1 certificate SHA-256 digest: {ONE}
Signer #1 certificate SHA-1 digest: {"1" * 40}
Signer #1 key algorithm: RSA
Signer #1 key size (bits): 2048
Source Stamp Signer certificate SHA-256 digest: {"9" * 64}
"""
ROTATED = f"""Signer (minSdkVersion=33, maxSdkVersion=2147483647) certificate SHA-256 digest: {TWO}
Signer (minSdkVersion=33, maxSdkVersion=2147483647) key algorithm: EC
Signer (minSdkVersion=24, maxSdkVersion=32) certificate SHA-256 digest: {ONE}
"""


class SignerTests(unittest.TestCase):
    """Text as printed by apksigner 35.0.0."""

    def identity(self, text, version_code=2):
        signers = verifier.parse_signers(text)
        return {"signers": signers, "signer_sha256": signers[-1]["sha256"], "package": "p", "version_code": version_code}

    def test_signers_are_read_with_range_and_algorithm(self):
        self.assertEqual(verifier.parse_signers(PLAIN), [
            {"sha256": ONE, "min_sdk": 0, "max_sdk": None, "key_algorithm": "RSA", "key_bits": 2048}])
        self.assertEqual([(s["sha256"], s["min_sdk"]) for s in verifier.parse_signers(ROTATED)], [(ONE, 24), (TWO, 33)])

    def test_an_unknown_signer_line_is_an_error_and_not_ignored(self):
        for line in (f"V4 Signer: certificate SHA-256 digest: {EVIL}", f"Signer #2 certificate SHA-256 digest: {EVIL[1:]}",
                     f"Signer #1 certificate SHA-256 digest: {EVIL}"):
            with self.subTest(line=line), self.assertRaises(ValueError):
                verifier.parse_signers(PLAIN + line + "\n")

    def test_every_signer_must_be_expected(self):
        verifier.check_signers(self.identity(PLAIN), [ONE], [])
        verifier.check_signers(self.identity(ROTATED), [ONE, TWO], [ONE, TWO])
        for text, expected, lineage in [(PLAIN, [TWO], []), (ROTATED, [TWO], [ONE, TWO]), (ROTATED, [ONE, TWO], []),
                                        (PLAIN, [ONE], [EVIL, ONE]), (ROTATED, [ONE, TWO], [EVIL, ONE, TWO])]:
            with self.subTest(expected=expected, lineage=lineage), self.assertRaises(ValueError):
                verifier.check_signers(self.identity(text), expected, lineage)

    def test_an_upgrade_needs_the_same_signer_or_a_lineage(self):
        old, new = self.identity(PLAIN, 1), self.identity(ROTATED)
        self.assertFalse(verifier.check_upgrade(old, self.identity(PLAIN), []))
        self.assertTrue(verifier.check_upgrade(old, new, [ONE, TWO]))
        for before, after, lineage in [(old, new, []), (old, new, [EVIL, TWO]), (old, new, [ONE, EVIL]),
                                       (self.identity(PLAIN), self.identity(PLAIN), []),
                                       (self.identity(ROTATED, 1), self.identity(PLAIN), [])]:
            with self.assertRaises(ValueError):
                verifier.check_upgrade(before, after, lineage)


class SyncRuntimeTests(unittest.TestCase):
    """A native library is packaged only with a report that matches the current sources."""

    def tree(self, folder):
        root = Path(folder)
        for crate, manifest in [("sync", '[dependencies]\ntraceweave-crypto = { path = "../crypto" }\n'), ("crypto", "")]:
            (root / "agent_os" / crate / "src").mkdir(parents=True)
            (root / "agent_os" / crate / "Cargo.toml").write_text(manifest)
            (root / "agent_os" / crate / "src/lib.rs").write_text("// " + crate)
        (root / "agent_os/sync/Cargo.lock").write_text("lock")
        runtime = root / sync_builder.LIBRARY
        runtime.write_bytes(b"synthetic library")
        report = {"format": 1, "target": sync_builder.TARGET, "android_api": sync_builder.API, "ndk": sync_builder.NDK,
                  "profile": "release", "locked": True, "rustc": f"rustc {sync_builder.RUST} (x)",
                  "runtime_sha256": hashlib.sha256(b"synthetic library").hexdigest(),
                  "source_sha256": sync_builder.source_digests(root)}
        (root / sync_builder.REPORT).write_text(json.dumps(report))
        return root, runtime, report

    def test_a_matching_report_is_accepted_and_every_change_is_refused(self):
        with tempfile.TemporaryDirectory() as folder:
            root, runtime, report = self.tree(folder)
            sync_builder.validate_sync_runtime(runtime, root)
            self.assertIn("agent_os/crypto/src/lib.rs", report["source_sha256"])
            for change in ({"rustc": "rustc 1.94.00"}, {"ndk": "27"}, {"locked": False}, {"profile": "debug"},
                           {"target": "x86_64-linux-android"}, {"runtime_sha256": "0" * 64}, {"format": 2}):
                (root / sync_builder.REPORT).write_text(json.dumps({**report, **change}))
                with self.subTest(change=change), self.assertRaises(ValueError):
                    sync_builder.validate_sync_runtime(runtime, root)
            (root / sync_builder.REPORT).write_text(json.dumps(report))
            for path in ("agent_os/crypto/src/lib.rs", "agent_os/sync/Cargo.lock", sync_builder.LIBRARY):
                before = (root / path).read_bytes()
                (root / path).write_bytes(before + b"x")
                with self.subTest(path=path), self.assertRaises(ValueError):
                    sync_builder.validate_sync_runtime(runtime, root)
                (root / path).write_bytes(before)
            (root / "agent_os/crypto/src/new.rs").write_text("")
            with self.assertRaises(ValueError):
                sync_builder.validate_sync_runtime(runtime, root)

    def test_the_documented_preflight_enforces_both_reports(self):
        with tempfile.TemporaryDirectory() as folder:
            root, runtime, _ = self.tree(folder)
            self.assertTrue(preflight.check_native(None, None, root)["ok"])
            self.assertTrue(preflight.check_native(None, runtime, root)["ok"])
            (root / sync_builder.REPORT).unlink()
            self.assertFalse(preflight.check_native(None, runtime, root)["ok"])
            self.assertFalse(preflight.check_native(root / "libtraceweave_local_model.so", None, root)["ok"])


class BuildReportTests(unittest.TestCase):
    def report(self):
        report_path = Path(os.environ.get("AGENT_OS_BUILD_REPORT", ROOT / "agent_os/build/workflow-validation/build_report.json"))
        if not report_path.exists():
            self.skipTest("Build an APK first or set AGENT_OS_BUILD_REPORT")
        return json.loads(report_path.read_text())

    def test_build_report_covers_packaged_resources(self):
        report_path = Path(os.environ.get("AGENT_OS_BUILD_REPORT", ROOT / "agent_os/build/workflow-validation/build_report.json"))
        if not report_path.exists():
            self.skipTest("Build an APK first or set AGENT_OS_BUILD_REPORT")
        report = json.loads(report_path.read_text())
        resources = [p for p in (ROOT / "agent_os/android/res").rglob("*") if p.is_file()]
        missing = [str(p.relative_to(ROOT)) for p in resources if str(p.relative_to(ROOT)) not in report["source_sha256"]]
        self.assertEqual(missing, [], "Packaged resources must be part of build provenance")
        for resource in resources:
            self.assertEqual(report["source_sha256"][str(resource.relative_to(ROOT))], hashlib.sha256(resource.read_bytes()).hexdigest())

    def test_backup_enabled_or_extra_exported_activity_is_rejected(self):
        text = '''E: manifest
    E: application
      A: allowBackup=false
      A: usesCleartextTraffic=false
        E: activity
          A: name=".MainActivity"
          A: exported=true
'''
        verifier.check_manifest(verifier.tree_nodes(text))
        with self.assertRaises(ValueError):
            verifier.check_manifest(verifier.tree_nodes(text.replace("allowBackup=false", "allowBackup=true")))
        with self.assertRaises(ValueError):
            verifier.check_manifest(verifier.tree_nodes(text.replace(".MainActivity", ".TaskReviewActivity")))

    def test_hidden_test_component_is_rejected_even_when_not_exported(self):
        text = '''E: application
  A: allowBackup=false
  A: usesCleartextTraffic=false
    E: activity
      A: name="com.inceptless.traceweave.BackgroundProbeActivity"
      A: exported=false
'''
        with self.assertRaises(ValueError):
            verifier.check_manifest(verifier.tree_nodes(text))

    def test_hidden_local_model_probes_are_rejected(self):
        for name in ("LocalModelProbe", "LocalModelQualityProbe", "LocalModelDocumentProbe"):
            text = f'''E: application
  A: allowBackup=false
  A: usesCleartextTraffic=false
    E: activity
      A: name="com.inceptless.traceweave.{name}"
      A: exported=false
'''
            with self.subTest(name=name), self.assertRaises(ValueError):
                verifier.check_manifest(verifier.tree_nodes(text))

    def test_network_audit_follows_the_manifest_resource_reference(self):
        manifest = verifier.tree_nodes('E: application\n  A: networkSecurityConfig=@0x7f010002\n')
        resources = 'resource 0x7f010002 xml/other_policy\n  () (file) res/xml/other_policy.xml type=XML\n'
        self.assertEqual(verifier.network_policy_path(manifest, resources), 'res/xml/other_policy.xml')
        with self.assertRaises(ValueError):
            verifier.network_policy_path(manifest, '')

    def test_native_model_runtime_requires_matching_build_input_and_license(self):
        runtime = b"synthetic runtime"
        digest = hashlib.sha256(runtime).hexdigest()
        with tempfile.TemporaryDirectory() as folder:
            apk = Path(folder) / "synthetic.apk"
            with zipfile.ZipFile(apk, "w") as archive:
                archive.writestr("lib/arm64-v8a/libtraceweave_local_model.so", runtime)
                archive.writestr("res/raw/llama_cpp_license.txt", "synthetic license")
            with zipfile.ZipFile(apk) as archive:
                self.assertTrue(verifier.check_model_runtime(archive, {"build/libtraceweave_local_model.so": digest}))
                with self.assertRaises(ValueError):
                    verifier.check_model_runtime(archive, {"build/libtraceweave_local_model.so": "0" * 64})
            with zipfile.ZipFile(apk, "w") as archive:
                archive.writestr("lib/arm64-v8a/libtraceweave_local_model.so", runtime)
            with zipfile.ZipFile(apk) as archive:
                with self.assertRaises(ValueError):
                    verifier.check_model_runtime(archive, {"build/libtraceweave_local_model.so": digest})

    def test_model_runtime_provenance_rejects_changed_binary_or_source(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            source = root / "agent_os/android/native/experimental_local_model.cpp"
            source.parent.mkdir(parents=True)
            source.write_bytes(b"synthetic source")
            runtime = root / "libtraceweave_local_model.so"
            runtime.write_bytes(b"synthetic runtime")
            report = {"llama_cpp_commit": "d78f40d9d34d7a72ecdcd2e854f75ff86afc8ca3", "android_abi": "arm64-v8a",
                      "android_api": 29, "native_source_sha256": hashlib.sha256(source.read_bytes()).hexdigest(),
                      "runtime_sha256": hashlib.sha256(runtime.read_bytes()).hexdigest()}
            (root / "experimental_model_build.json").write_text(json.dumps(report))
            preparer.validate_model_runtime(runtime, root)
            runtime.write_bytes(b"modified runtime")
            with self.assertRaises(ValueError):
                preparer.validate_model_runtime(runtime, root)
            runtime.write_bytes(b"synthetic runtime")
            source.write_bytes(b"modified source")
            with self.assertRaises(ValueError):
                preparer.validate_model_runtime(runtime, root)

    def test_build_report_records_provenance(self):
        """A released APK must be traceable to the commit that produced it."""
        report = self.report()
        self.assertIn("git_commit", report)
        self.assertRegex(report["git_commit"], r"^[0-9a-f]{40}$")
        self.assertIn("git_dirty", report)


if __name__ == "__main__":
    unittest.main()
