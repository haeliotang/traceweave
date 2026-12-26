# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later

"""The app's storage, identity, archive, pairing and sync code, run on the host.

The Android key store is replaced by software keys and a crash is a killed SQLite process; see
android_host.py. What a real phone does is covered by the device checks only.
"""
import re
import unittest

import android_host


class AndroidCryptoTests(unittest.TestCase):
    def check(self, output, name):
        self.assertRegex(output, r"(?m)^PASS %s checks=\d+$" % name)

    def test_rules(self):
        self.check(android_host.run_main("CryptoRulesHostTest"), "CryptoRulesHostTest")

    def test_store(self):
        self.check(android_host.run_main("StoreHostTest"), "StoreHostTest")

    def test_sessions_with_the_native_library(self):
        archive = android_host.ROOT / "agent_os/tests/data/legacy-0.6.14-memory.taos"
        self.check(android_host.run_main("SessionHostTest", str(archive), native=True), "SessionHostTest")

    def test_the_device_checks_still_compile(self):
        android_host.compile_device_checks()


class SourceRuleTests(unittest.TestCase):
    """Rules of security/CRYPTO-ARCHITECTURE.md that can be read off the sources."""

    def setUp(self):
        self.sources = {path.name: path.read_text(encoding="utf-8") for path in android_host.SRC.glob("*.java")}

    def users(self, pattern):
        return {name for name, text in self.sources.items() if re.search(pattern, text)}

    def test_only_one_class_talks_to_the_key_store(self):
        self.assertEqual(self.users(r"AndroidKeyStore|KeyGenParameterSpec"), {"KeystoreKeys.java"})
        # Its "no" can hide an error; KeyPresence asks twice.
        self.assertEqual(self.users(r"\.containsAlias\("), {"KeyPresence.java"})

    def test_the_old_archive_format_has_no_writer(self):
        self.assertEqual(self.users(r"PBKDF2|PBEKeySpec"), {"LegacyArchiveReader.java"})
        self.assertNotIn("ENCRYPT_MODE", self.sources["LegacyArchiveReader.java"])

    def test_ciphers_are_used_in_the_storage_layer_only(self):
        self.assertEqual(self.users(r"Cipher\.getInstance"),
                         {"SealedBlob.java", "LegacyArchiveReader.java", "StoreUpgrade.java"})
        self.assertNotIn("ENCRYPT_MODE", self.sources["StoreUpgrade.java"])

    def test_storage_keys_have_an_explicit_size(self):
        self.assertIn("setKeySize(AES_BITS)", self.sources["KeystoreKeys.java"])
        self.assertIn("AES_BITS = 256", self.sources["KeystoreKeys.java"])

    def test_an_upgrade_never_runs_on_the_main_thread(self):
        """Every screen asks the gate before it makes a store; every service waits in it on a worker."""
        opens = self.users(r"new AgentStore\(") - {"StoreGate.java"}
        waits = {"AgentJobService.java", "AutoSync.java", "SubstrateService.java"}
        for name in sorted(opens):
            text = self.sources[name]
            if name in waits:
                self.assertIn("StoreGate.prepare(", text, name)
                continue
            before = text[:text.index("new AgentStore(")]
            self.assertRegex(before, r"super\.onCreate\(state\);\s+if \(StoreUpgradeActivity\.redirect\(this\)\) return;\s[^{}]*store = $", name)
        self.assertGreaterEqual(len(opens - waits), 10)
        self.assertRegex(self.sources["StoreUpgradeActivity.java"], r"new Thread\(\(\) -> \{[^}]*\{\s+StoreGate\.prepare\(")
        self.assertIn('".StoreUpgradeActivity" android:exported="false"',
                      (android_host.ROOT / "agent_os/android/AndroidManifest.xml").read_text(encoding="utf-8"))

    def test_the_clean_up_has_one_caller(self):
        """It rewrites the whole file. Only the gate runs it, on a worker and once per process."""
        self.assertEqual(self.users(r"finishUpgrade\("), {"AgentStore.java", "StoreGate.java"})
        self.assertEqual(len(re.findall(r"finishUpgrade\(", self.sources["AgentStore.java"])), 1)
        self.assertEqual(self.users(r'"VACUUM"'), {"AgentStore.java"})

    def test_the_screens_show_what_an_archive_lacks(self):
        screen = self.sources["MainActivity.java"]
        for text in ("ArchiveText.exportScope(scope", "ArchiveText.exported(saved", "ArchiveText.importConfirm(review",
                     'if (memory == null) return T.s("archive.local_damaged"'):
            self.assertIn(text, screen)

    def test_screens_survive_a_busy_database(self):
        """These reads run while a screen is built, on the main thread."""
        for name in ("MainActivity.java", "SettingsPanel.java", "SyncPanel.java"):
            for line in self.sources[name].splitlines():
                if re.search(r"\b(?:lastAutoSyncEvent|droppedPairings|listAgentLinks)\(\)", line):
                    self.assertIn("ScreenRead.orNull(", line, name)
        for name in ("SettingsPanel.java", "SyncPanel.java"):
            self.assertRegex(self.sources[name], r"ScreenRead\.orNull\(\(\) -> host\.storeRef\(\)\.pairingCount\(\)\)")
        self.assertIn("again = AgentExecutor.mustRunAgain(store, run.taskId, error);", self.sources["AgentJobService.java"])

    def test_audit_events_carry_no_plain_hash(self):
        self.assertEqual(self.users(r'"[a-z_:]*sha256_"'), set())

    def test_the_diagnostics_know_every_event(self):
        """An event that is missing in the list would be reported as "other"."""
        known = set(re.findall(r'"([a-z_0-9]+)"', self.sources["DiagnosticEvents.java"]))
        used = set()
        for name, text in self.sources.items():
            for call in re.findall(r"(?:append\w*Audit|appendTaskEvent|auditEvent)\(([^;]*);", text):
                used.update(re.findall(r'"([a-z]+(?:_[a-z]+)+)(?=[:"])', call))
        used -= {"cloud_request"}
        self.assertGreater(len(used), 30)
        self.assertEqual({name for name in used if not name.endswith("_")} - known, set())

    def test_every_native_method_exists_in_the_library(self):
        library = "".join(path.read_text(encoding="utf-8") for path in (
            android_host.ROOT / "agent_os/sync/src/jni_bridge.rs", android_host.ROOT / "agent_os/crypto_jni/src/lib.rs"))
        sources = dict(self.sources)
        sources["NativeCrypto.java"] = (
            android_host.CRYPTO / "com/inceptless/traceweave/crypto/NativeCrypto.java").read_text(encoding="utf-8")
        declared = set()
        for name, text in sources.items():
            package = "_crypto" if name == "NativeCrypto.java" else ""
            for method in re.findall(r"\bnative\s+[\w\[\].]+\s+(\w+)\s*\(", text):
                declared.add("Java_com_inceptless_traceweave%s_%s_%s" % (package, name[:-5], method))
        exported = set(re.findall(r"\bJava_com_inceptless_traceweave_\w+", library))
        allowed = {name for name in declared if "_LocalModelRuntime_" in name}
        self.assertEqual(declared - allowed, exported)


if __name__ == "__main__":
    unittest.main()
