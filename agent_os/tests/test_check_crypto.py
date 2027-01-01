# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later

"""The inventory check must notice new, removed, forbidden and changed cryptography."""
import contextlib
import io
import json
import pathlib
import re
import subprocess
import sys
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "security"))
import check_crypto  # noqa: E402

LOCK = '[[package]]\nname = "rustls"\nversion = "0.23.49"\n\n[[package]]\nname = "serde"\nversion = "1.0.0"\n'


class Repository:
    """A small git repository with a clean inventory."""

    def __init__(self, folder):
        self.root = pathlib.Path(folder)
        subprocess.run(["git", "init", "-q", folder], check=True)
        (self.root / "security").mkdir()
        (self.root / check_crypto.POLICY).write_text((ROOT / check_crypto.POLICY).read_text())
        self.write("agent_os/crypto/src/lib.rs", "use aws_lc::ML_DSA_65;\n")
        self.write("scripts/a.py", "import hashlib\nhashlib.sha256(b'')\n")
        self.write("Cargo.lock", LOCK)
        self.run("--update")
        self.classify()

    def write(self, name, text):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)

    def inventory(self):
        return json.loads((self.root / check_crypto.INVENTORY).read_text())

    def save(self, inventory):
        (self.root / check_crypto.INVENTORY).write_text(json.dumps(inventory))

    def classify(self, status="approved", **fields):
        """What a person does after --update."""
        inventory = self.inventory()
        for entry in inventory["uses"] + inventory["packages"]:
            if entry["status"] == "unclassified":
                entry.update({"role": "test", "status": status, "reason": "test", "owner": "test", **fields})
                entry["algorithm"] = entry["algorithm"] or "tls"
        self.save(inventory)

    def run(self, *arguments):
        errors = io.StringIO()
        with contextlib.redirect_stderr(errors), contextlib.redirect_stdout(io.StringIO()):
            code = check_crypto.main(["--root", str(self.root), *arguments])
        return code, errors.getvalue()


class CheckCryptoTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.repository = Repository(folder.name)
        self.assertEqual(self.repository.run(), (0, ""))

    def fails(self, *reasons):
        code, errors = self.repository.run()
        self.assertEqual(code, 1)
        for reason in reasons:
            self.assertIn(reason, errors)

    def test_an_unlisted_use_fails_and_update_does_not_approve_it(self):
        self.repository.write("tools/new.py", "import hmac\nhmac.new(b'', b'', 'x')\n")
        self.fails("tools/new.py:1 [hmac]: use is not in the inventory")
        code, errors = self.repository.run("--update")
        self.assertEqual(code, 1)
        self.assertIn("not classified yet", errors)
        self.fails("not classified yet")
        self.repository.classify()
        self.assertEqual(self.repository.run()[0], 0)

    def test_a_planted_forbidden_use_fails_even_when_someone_approves_it(self):
        for name, text, algorithm in [
                ("a/Weak.java", 'MessageDigest.getInstance("MD5");', "md5"),
                ("a/Old.java", 'MessageDigest.getInstance("SHA-1");', "sha-1"),
                ("a/Mode.java", 'Cipher.getInstance("AES/ECB/PKCS5Padding");', "unsafe-cipher-mode"),
                ("a/sign.rs", "use p256::ecdsa::SigningKey;", "ecdsa-p256"),
                ("a/kex.rs", "let g = X25519;", "x25519"),
                ("a/Kdf.java", 'getInstance("PBKDF2WithHmacSHA256")', "pbkdf2"),
                ("a/Key.java", 'KeyPairGenerator.getInstance("RSA")', "rsa")]:
            with self.subTest(algorithm=algorithm):
                self.repository.write(name, text)
                self.fails(f"{name}:1 [{algorithm}]: use is not in the inventory")
                self.repository.run("--update")
                self.repository.classify()
                self.fails(f"{name} [{algorithm}]: policy")
                (self.repository.root / name).unlink()
                self.repository.run("--update")
                self.assertEqual(self.repository.run()[0], 0)

    def test_a_status_of_forbidden_keeps_failing(self):
        self.repository.write("a/Weak.java", 'MessageDigest.getInstance("MD5");')
        self.repository.run("--update")
        self.repository.classify("forbidden")
        self.fails("forbidden use is still present")

    def test_a_classical_algorithm_needs_an_approved_suite(self):
        self.repository.write("a/Key.java", 'new KeyGenParameterSpec.Builder("secp256r1")')
        self.repository.run("--update")
        self.repository.classify(part_of="0x0001")
        self.fails("name the approved suite in part_of")
        inventory = self.repository.inventory()
        for entry in inventory["uses"]:
            entry["part_of"] = "0x0101"
        self.repository.save(inventory)
        self.assertEqual(self.repository.run()[0], 0)

    def test_certificate_checks_are_replaced_in_one_place_only(self):
        for name, text in [("node/net.rs", "config.dangerous().with_custom_certificate_verifier(v)"),
                           ("scripts/get.py", "ssl._create_unverified_context()"),
                           ("scripts/get.sh", "curl -k https://example.com"),
                           ("a/Net.java", "class Any implements X509TrustManager {}")]:
            with self.subTest(name=name):
                self.repository.write(name, text)
                self.repository.run("--update")
                self.repository.classify()
                self.fails(f"{name} [certificate-check-override]: certificate checks may be replaced only in")
                (self.repository.root / name).unlink()
                self.repository.run("--update")
        self.repository.write(check_crypto.OVERRIDE_PLACE, "config.dangerous().set()")
        self.repository.run("--update")
        self.repository.classify()
        self.assertEqual(self.repository.run()[0], 0)

    def test_no_status_switches_the_hard_rules_off(self):
        for status in ("external", "deprecated"):
            for name, text, reason in [
                    ("agent_os/node/src/x.rs", 'let h = "md5";', "[md5]: policy forbids this algorithm"),
                    ("a/Weak.java", 'MessageDigest.getInstance("MD5");', "[md5]: policy forbids this algorithm"),
                    ("scripts/x.py", "hashlib.sha1(b'')", "[sha-1]: policy forbids this algorithm"),
                    ("agent_os/node/src/y.rs", "use p256::ecdsa::SigningKey;", "[ecdsa-p256]: only agent_os/crypto/ names"),
                    ("a/Net.java", "class Any implements X509TrustManager {}", "certificate checks may be replaced only in")]:
                with self.subTest(status=status, name=name):
                    self.repository.write(name, text)
                    self.repository.run("--update")
                    self.repository.classify(status)
                    self.fails(reason)
                    (self.repository.root / name).unlink()
                    self.repository.run("--update")
        self.assertEqual(self.repository.run()[0], 0)

    def test_deprecated_is_only_for_the_readers_of_old_data(self):
        reader = "agent_os/android/src/com/inceptless/traceweave/LegacyArchiveReader.java"
        self.assertIn(reader, check_crypto.OLD_DATA)
        for name, code in [(reader, 0), ("a/Kdf.java", 1)]:
            with self.subTest(name=name):
                self.repository.write(name, 'getInstance("PBKDF2WithHmacSHA256")')
                self.repository.run("--update")
                self.repository.classify("deprecated")
                self.assertEqual(self.repository.run()[0], code)
                (self.repository.root / name).unlink()
                self.repository.run("--update")

    def test_tests_and_listed_exceptions_may_hold_what_is_refused(self):
        self.assertEqual(list(check_crypto.EXCEPTIONS), [("scripts/build_native_android.py", "sha-1")])
        for name in ("node/tests/peer.rs", "scripts/build_native_android.py"):
            self.repository.write(name, '"--build-id=sha1"')
        self.repository.run("--update")
        self.repository.classify("external")
        self.assertEqual(self.repository.run(), (0, ""))

    def test_only_a_test_may_play_a_careless_rust_client(self):
        for name, code in [("node/tests/peer.rs", 0), ("node/src/net.rs", 1)]:
            with self.subTest(name=name):
                self.repository.write(name, "ServerCertVerified::assertion()")
                self.repository.run("--update")
                self.repository.classify("external")
                self.assertEqual(self.repository.run()[0], code)
                (self.repository.root / name).unlink()
                self.repository.run("--update")

    def test_the_interface_for_keys_held_elsewhere_is_not_an_algorithm(self):
        scan = check_crypto.scan_text
        self.assertEqual(scan("impl EcdsaBackend for Agent {}", ".rs"), {})
        self.assertEqual(scan("use p256::ecdsa::Signature;", ".rs").get("ecdsa-p256"), 1)
        self.assertEqual(scan('Signature.getInstance("SHA256withECDSA")', ".java").get("ecdsa-p256"), 1)

    def test_rust_outside_the_capability_layer_may_not_name_algorithms(self):
        self.repository.write("node/src/main.rs", "use ml_dsa::MlDsa65;")
        self.repository.run("--update")
        self.repository.classify()
        self.fails("node/src/main.rs [ml-dsa]: only agent_os/crypto/ names algorithms in Rust")

    def test_an_entry_without_a_use_fails(self):
        self.repository.write("scripts/a.py", "print()\n")
        self.fails("scripts/a.py [sha-256]: entry without a use")
        self.repository.write("Cargo.lock", "")
        self.fails("package rustls: entry without a use")

    def test_version_drift_and_new_packages_fail_and_need_a_new_decision(self):
        self.repository.write("Cargo.lock", LOCK.replace("0.23.49", "0.23.50"))
        self.fails("package rustls: the inventory does not match")
        self.repository.run("--update")
        self.fails("package rustls: not classified yet")
        self.repository.write("Cargo.lock", LOCK + '\n[[package]]\nname = "ring"\nversion = "0.17.14"\n')
        self.fails("package ring 0.17.14: not in the inventory")

    def test_path_patterns_are_for_content_hashes_only(self):
        inventory = self.repository.inventory()
        for entry in inventory["uses"]:
            if entry["algorithm"] == "sha-256":
                entry["path"] = "scripts/*.py"
        self.repository.save(inventory)
        self.repository.write("scripts/b.py", "hashlib.sha256(b'')\n")
        self.assertEqual(self.repository.run()[0], 0)
        self.repository.write("scripts/b.py", "import hmac\n")
        inventory["uses"].append({"path": "scripts/*.py", "algorithm": "hmac", "role": "t", "status": "approved",
                                  "reason": "t", "owner": "t"})
        self.repository.save(inventory)
        self.fails("a path pattern is only allowed for content hashes")

    def test_incomplete_or_double_entries_fail(self):
        inventory = self.repository.inventory()
        inventory["uses"][0]["reason"] = " "
        inventory["uses"].append(inventory["uses"][-1])
        self.repository.save(inventory)
        self.fails("missing reason", "listed twice")

    def test_a_new_forbidden_suite_in_the_policy_must_be_taught(self):
        path = self.repository.root / check_crypto.POLICY
        policy = json.loads(path.read_text())
        policy["suites"][4]["status"] = "forbidden"
        path.write_text(json.dumps(policy))
        self.fails("check_crypto.py does not know what to look for")

    def test_ordinary_spellings_are_found(self):
        for suffix, algorithm, lines in [
                (".java", "sha-256", ['MessageDigest.getInstance("SHA-256")', "Sha-256", "sha256sum"]),
                (".py", "rsa", ["from cryptography.hazmat.primitives.asymmetric import rsa, padding",
                                "key = rsa.generate_private_key(65537, 3072)", "key.sign(d, padding.PKCS1v15(), hashes.SHA256())"]),
                (".py", "unsafe-cipher-mode", ["Fernet(Fernet.generate_key())", "modes.CFB8(iv)", "AES.new(k, AES.MODE_CBC)",
                                               "openssl('aes-256-cbc')"]),
                (".py", "ec-other", ["ec.generate_private_key(ec.SECP384R1())", "x448.X448PrivateKey.generate()", "ed448.Ed448PrivateKey"]),
                (".py", "finite-field-dh", ["dh.generate_parameters(2, 2048)"]),
                (".py", "dsa", ["dsa.generate_private_key(2048)"]),
                (".py", "tls", ["import urllib.request", "http.client.HTTPSConnection(host)", "requests.get(url)", "import httpx",
                                "aiohttp.ClientSession()", "urllib3.PoolManager()"]),
                (".py", "certificate-check-override", ['run(["curl", "-k", url])']),
                (".sh", "certificate-check-override", [
                    "curl -k https://x/", "curl -sk https://x/", "curl -fsSLk https://x/ -o y", "curl --insecure https://x/",
                    "curl --fail \\\n  -k https://x/", "wget --no-check-certificate https://x/", "git -c http.sslVerify=false clone x"]),
                (".java", "rsa", ['Signature.getInstance("NONEwithRSA")', 'Signature.getInstance("SHA256withRSA")',
                                  'Cipher.getInstance("RSA/ECB/OAEPPadding")']),
                (".java", "md5", ['Signature.getInstance("MD5withRSA")', 'Mac.getInstance("HmacMD5")']),
                (".java", "sha-1", ['MessageDigest.getInstance("SHA")', 'Mac.getInstance("HmacSHA1")', 'getInstance("SHA1withECDSA")']),
                (".java", "unsafe-cipher-mode", ['Cipher.getInstance("AES/CFB/NoPadding")', 'Cipher.getInstance("AES/OFB8/NoPadding")',
                                                 'Cipher.getInstance("AES")', 'Cipher.getInstance("Blowfish")']),
                (".java", "des-rc4", ['Cipher.getInstance("Blowfish")', 'Cipher.getInstance("RC2/CBC/PKCS5Padding")',
                                      'Cipher.getInstance("DES/CBC/PKCS5Padding")']),
                (".java", "ec-other", ['KeyPairGenerator.getInstance("X448")', 'new ECGenParameterSpec("secp521r1")']),
                (".java", "x25519", ['KeyAgreement.getInstance("XDH")']),
                (".java", "ed25519", ['KeyPairGenerator.getInstance("EdDSA")']),
                (".java", "dsa", ['Signature.getInstance("SHA256withDSA")']),
                (".java", "finite-field-dh", ['KeyPairGenerator.getInstance("DH")']),
                (".java", "tls", ["(HttpURLConnection) url", "url.openConnection()", "new OkHttpClient()"]),
                (".js", "rsa", ['{name: "RSASSA-PKCS1-v1_5"}', "{name: 'RSA-OAEP'}"]),
                (".js", "ec-other", ['{name: "ECDSA", namedCurve: "P-384"}'])]:
            for line in lines:
                with self.subTest(line=line):
                    self.assertIn(algorithm, check_crypto.scan_text(line, suffix))

    def test_neighbours_of_these_spellings_are_not_uses(self):
        for suffix, line in [
                (".sh", "curl --fail --silent --proto '=https' --output k https://x/"), (".sh", "curl https://x/ | grep -k y"),
                (".java", 'Signature.getInstance("ML" + kind);'), (".py", "universal = traversal"), (".py", "from urllib.parse import quote"),
                (".rs", "let requests = counter.requests.load();")]:
            with self.subTest(line=line):
                self.assertEqual(check_crypto.scan_text(line, suffix), {})

    def test_a_comment_sign_in_a_string_hides_nothing(self):
        weak = 'MessageDigest.getInstance("MD5");'
        for suffix, text in [
                (".java", 'String a = "see //"; ' + weak), (".java", 'String a = "see // x"; ' + weak),
                (".java", 'String a = "say \\" // "; ' + weak), (".java", 'String a = " /* "; ' + weak + ' String b = " */ ";'),
                (".java", "char q = '\"'; String a = \" // \"; " + weak), (".js", "a = ' // '; md5(x)"), (".js", "a = `\n // `; md5(x)"),
                (".rs", 'let a = " // "; md5(x)'), (".rs", 'let a = r#"say " // "#; md5(x)'), (".rs", "f::<'a>(b'\"', \" // \"); md5(x)"),
                (".rs", 'let a = "one\n // two md5";'), (".java", 'a("open); // " + b); ' + weak),
                (".c", 'puts(" // "); md5_init();'), (".py", 'code = """\n#include <openssl/md5.h>\n"""')]:
            with self.subTest(text=text):
                self.assertIn("md5", check_crypto.scan_text(text, suffix))

    def test_comments_are_not_uses(self):
        for suffix, text in [(".rs", "// MD5\n/* RC4\n SHA-1 */\nfn main() {} // DES"), (".py", "# md5\n"),
                             (".java", "/** SHA-1 */"),
                             (".rs", "fn f<'a>(x: &'a str) {} // MD5 isn't used"), (".js", "a('x'); // don't use md5"),
                             (".py", 'x = """a"""\n# md5 "quoted"\n'), (".java", 'a("x"); /* MD5 "x" */')]:
            self.assertEqual(check_crypto.scan_text(text, suffix), {})
        self.assertEqual(check_crypto.scan_text('a();\n"http://x"; md5(x); // y', ".js"), {"md5": 2})


class RepositoryInventoryTests(unittest.TestCase):
    def test_the_inventory_of_this_repository_is_complete(self):
        errors = io.StringIO()
        with contextlib.redirect_stderr(errors), contextlib.redirect_stdout(io.StringIO()):
            code = check_crypto.main([])
        self.assertEqual(code, 0, errors.getvalue())


    def test_reasons_name_documents_that_exist(self):
        inventory = json.loads((ROOT / check_crypto.INVENTORY).read_text())
        named = {name for entry in inventory["uses"] + inventory["packages"]
                 for name in re.findall(r"\b[Ss]ee ([^\s,]+)", entry["reason"])}
        self.assertTrue(named)
        self.assertEqual([name for name in sorted(named) if not (ROOT / name).is_file()], [])


class WorkflowTests(unittest.TestCase):
    """A job must not call for something that is not there: nobody sees that before the push."""

    def setUp(self):
        text = (ROOT / ".github/workflows/agent-os-android.yml").read_text().split("\njobs:\n", 1)[1]
        parts = re.split(r"(?m)^  ([a-z0-9-]+):\n", text)
        self.jobs = dict(zip(parts[1::2], parts[2::2]))

    def test_every_job_that_needs_rust_installs_it_first(self):
        # The last three reach cargo through a Python script.
        needs = re.compile(r"rustup run |RUSTUP_TOOLCHAIN=|build_sync_library_android\.py|ci_android\.py|-m pytest")
        checked = 0
        for name, text in self.jobs.items():
            use = needs.search(text)
            if use:
                checked += 1
                with self.subTest(job=name):
                    self.assertIn("rustup toolchain install 1.94.0 ", text[:use.start()])
        self.assertGreater(checked, 9)

    def test_the_required_sdk_test_gets_its_platform(self):
        for name, text in self.jobs.items():
            if "test_native_sdk_dependencies.py::" in text or "ci_android.py" in text:
                with self.subTest(job=name):
                    self.assertIn('"platforms;android-35"', text.split("test_native_sdk_dependencies.py::")[0])

    def test_files_test_targets_features_and_binaries_exist(self):
        for name, text in self.jobs.items():
            default = re.search(r"(?m)^    defaults:\n      run:\n        working-directory: (\S+)$", text)
            for step in re.split(r"(?m)^      - ", text)[1:]:
                step = "\n".join(line for line in step.splitlines() if not line.lstrip().startswith("#"))
                own = re.search(r"(?m)^        working-directory: (\S+)$", step)
                folder = own or default
                folder = ROOT / (folder[1] if folder else ".")
                moved = re.search(r"\(cd (\S+) &&", step)
                crate = ROOT / moved[1] if moved else folder
                with self.subTest(job=name, step=step.splitlines()[0]):
                    self.assertTrue(folder.is_dir())
                    for path in re.findall(r"(?<![\w$./\"-])(?:[\w-]+/)*[\w.-]+\.(?:py|sh|toml|txt)\b", step):
                        self.assertTrue((folder / path).is_file(), path)
                    cargo = (crate / "Cargo.toml").read_text() if (crate / "Cargo.toml").is_file() else ""
                    for target in re.findall(r"cargo test[^\n]*", step):
                        for test in re.findall(r"--test (\w+)", target):
                            self.assertTrue((crate / "tests" / (test + ".rs")).is_file(), test)
                    for features in re.findall(r"--features (\S+)", step):
                        for feature in features.split(","):
                            self.assertRegex(cargo, rf"(?m)^{re.escape(feature)} = \[")
                    for binary in re.findall(r"--bin (\S+?)\)?$", step, re.M):
                        self.assertIn(f'name = "{binary}"', cargo)


class DocumentTests(unittest.TestCase):
    OLD = re.compile(r"\bnoise\s*(?:xx|/|握手|会话|handshake)|libp2p|ed25519|\bTWX\d|\bTWPN\d|\bTWPH[123]|\bTRPT/1|pbkdf2", re.I)
    # Records of a day. They say what was true then and are not changed.
    DATED = re.compile(r"^proof_|^tcv-|_acceptance\.md$|audit|^release_notes_|^agent_os_(?:milestones|next_stage|development_plan)"
                       r"|^(?:pc3_task_continuity|conflict_model|optimization_round)_")

    # They describe replaced keys and signatures without one of the names above.
    ALSO = {"device_key_rotation_plan_2026-11-14.md", "pin_file_signing_plan_2026-11-14.md", "proof1_cross_device_plan.md"}
    # Written for the current design; they name the old one only to say what became of it.
    CURRENT = {"adr_crypto_agility_2026-12-26.md", "remaining_work_runbook.md"}

    def test_a_design_with_old_cryptography_points_to_the_current_one(self):
        folder, checked = ROOT / "docs", 0
        for path in [*folder.glob("*.md"), *folder.glob("aosp/*.md"), *folder.glob("protocol/*.md")]:
            text = path.read_text(errors="replace")
            old = path.name in self.ALSO or not self.DATED.search(path.name) and self.OLD.search(text)
            if old and path.name not in self.CURRENT:
                checked += 1
                with self.subTest(path=path.name):
                    start = text[:text.find("\n## ")] if "\n## " in text else text
                    self.assertIn("security/CRYPTO-ARCHITECTURE.md", start)
        self.assertGreater(checked, 20)

    def test_the_auditor_gets_the_current_documents(self):
        text = (ROOT / "docs/remaining_work_runbook.md").read_text().split("## E3 ", 1)[1].split("\n## ", 1)[0]
        current, history = text.split("- 仅作历史参考", 1)
        for name in ("THREAT-MODEL.md", "CRYPTO-ARCHITECTURE.md", "CRYPTO-POLICY.md", "KEY-LIFECYCLE.md"):
            self.assertIn("../security/" + name, current)
        for name in ("security_threat_model.md", "sync_protocol_design.md"):
            self.assertNotIn(name, current)
            self.assertIn(name, history)

    def test_the_archive_format_in_the_readme_is_the_one_in_the_code(self):
        text = (ROOT / "agent_os/README.md").read_text()
        source = ROOT / "agent_os/android/src/com/inceptless/traceweave"

        def constant(name, file):
            return re.search(rf"\b{name} = (\d+);", (source / file).read_text())[1]
        current, old = text.split("### Older archives", 1)
        schema = constant("SCHEMA_VERSION", "MemoryArchive.java")
        self.assertIn(f"## Archive: envelope `TAOS{constant('CURRENT', 'ArchiveContainer.java')}`, data schema {schema}\n", current)
        self.assertIn(f"`schemaVersion: {schema}`", current)
        self.assertIn(f"schema **{constant('DATABASE_VERSION', 'AgentStore.java')}**", current)
        self.assertNotIn("PBKDF2", current)
        self.assertIn("PBKDF2", old)


if __name__ == "__main__":
    unittest.main()
