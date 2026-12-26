# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later

"""The inventory check must notice new, removed, forbidden and changed cryptography."""
import contextlib
import io
import json
import pathlib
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

    def test_comments_are_not_uses(self):
        for suffix, text in [(".rs", "// MD5\n/* RC4\n SHA-1 */\nfn main() {} // DES"), (".py", "# md5\n"),
                             (".java", "/** SHA-1 */")]:
            self.assertEqual(check_crypto.scan_text(text, suffix), {})
        self.assertEqual(check_crypto.scan_text('a();\n"http://x"; md5(x); // y', ".js"), {"md5": 2})


class RepositoryInventoryTests(unittest.TestCase):
    def test_the_inventory_of_this_repository_is_complete(self):
        errors = io.StringIO()
        with contextlib.redirect_stderr(errors), contextlib.redirect_stdout(io.StringIO()):
            code = check_crypto.main([])
        self.assertEqual(code, 0, errors.getvalue())


if __name__ == "__main__":
    unittest.main()
