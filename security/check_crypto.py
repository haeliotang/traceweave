#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later

"""Compare the cryptography in this repository with security/CRYPTO-INVENTORY.json.

    python3 security/check_crypto.py             fail on any difference or policy violation
    python3 security/check_crypto.py --update    add new uses as "unclassified", for a person to decide

The check fails on a use, crypto package or version that is not listed, on an entry whose use is
gone, on an entry that is "unclassified" or "forbidden", and on an entry that contradicts policy.
Nothing is ever approved by this program.

It finds names of algorithms and interfaces in source text, outside comments. It is a guard against
accidents and drift, not against an author who hides a use on purpose.
"""
import argparse
import fnmatch
import json
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
INVENTORY = "security/CRYPTO-INVENTORY.json"
POLICY = "security/crypto-policy.json"
SUFFIXES = {".rs", ".java", ".c", ".cc", ".cpp", ".h", ".hpp", ".aidl", ".py", ".ts", ".js", ".mjs", ".kt", ".sh", ".yml", ".yaml"}
# The scanner and its test contain every pattern. Nothing else is exempt.
SELF = {"security/check_crypto.py", "agent_os/tests/test_check_crypto.py"}
# Signed or frozen evidence, never built or run.
FROZEN = ("artifacts/", "docs/")

I = re.IGNORECASE
PATTERNS = {
    # Broken or retired.
    "md5": re.compile(r"\b(?:hmac)?md-?5(?:\b|(?=with|sum\b))|\bmd5_|_md5\b", I),
    # In Java, "SHA" alone is SHA-1.
    "sha-1": re.compile(r"\b(?:hmac)?sha-?1(?:\b|(?=with|sum\b|_))|getInstance\(\s*\"SHA\"", I),
    "des-rc4": re.compile(r"\b(?:3des|desede|tripledes|des-(?:cbc|ecb|ede3)|a?rc[24]|arcfour|blowfish|cast5)\b|\"DES[\"/]", I),
    # A Java cipher named without a mode uses ECB. Fernet is AES-CBC with HMAC.
    "unsafe-cipher-mode": re.compile(
        r"/(?:ECB|CBC|CTR|CFB\d*|OFB\d*)/|modes\.(?:ECB|CBC|CTR|CFB8?|OFB)\b|\bMODE_(?:ECB|CBC|CTR|CFB|OFB)\b"
        r"|\baes[-_]?(?:128|192|256)[-_]?(?:ecb|cbc|ctr|cfb\d*|ofb)\b|\bcipher\.getInstance\(\s*\"\w+\"|\bfernet\b", I),
    # Hashes and codes.
    "sha-256": re.compile(r"(?i:\bsha-?256(?:sum)?\b)|sha256(?=[_A-Z(])|Sha256|SHA256", 0),
    "sha-384": re.compile(r"sha-?384", I),
    "sha-512": re.compile(r"sha-?512", I),
    "sha-3": re.compile(r"\bsha-?3(?:[_-](?:256|384|512))?\b|\bshake(?:128|256)|\bkeccak", I),
    "blake": re.compile(r"\bblake[23]", I),
    "hmac": re.compile(r"\bhmac|HmacSHA", I),
    # Key derivation.
    "hkdf": re.compile(r"\bhkdf", I),
    "pbkdf2": re.compile(r"pbkdf2", I),
    "argon2": re.compile(r"argon2", I),
    "scrypt-bcrypt": re.compile(r"\b[sb]crypt\b", I),
    # Encryption.
    "aes-gcm": re.compile(r"AES/GCM|aes[_-]?(?:128|256)?[_-]?gcm|modes\.GCM|\bGCMParameterSpec\b|algorithms\.AES\b|KEY_ALGORITHM_AES|\"AES\"", I),
    "chacha20-poly1305": re.compile(r"chacha20|xchacha", I),
    # Public key.
    "rsa": re.compile(r"\brsa(?:\b|_)|withRSA|\bRSASSA|\bRSAES|KEY_ALGORITHM_RSA|\bPKCS1v15\b", I),
    "dsa": re.compile(r"withDSA\b|\"DSA\"|\bdsa\.(?:generate|DSA)"),
    # EcdsaBackend and EcdsaSigner are the capability layer's own interface for a key held elsewhere.
    "ecdsa-p256": re.compile(r"ecdsa(?!Backend|Signer\b)|secp256r1|prime256v1|\bp256\b|\bP-?256\b|KEY_ALGORITHM_EC\b|KeyFactory\.getInstance\(\"EC\"|KeyPairGenerator\.getInstance\(\"EC\"|SecKeyCreateSignature", I),
    "ecdh": re.compile(r"\bECDH\b|\becdh::|KeyAgreement\b"),
    "finite-field-dh": re.compile(r"\bdiffie[-_ ]?hellman|\"DH\"|\bdh\.(?:generate|DH)|\bffdhe\d+", I),
    "ec-other": re.compile(r"secp(?:384|521)r1|\bP-?(?:384|521)\b|brainpool|\b(?:x|ed|curve)-?448", I),
    "secp256k1": re.compile(r"secp256k1", I),
    "ed25519": re.compile(r"ed25519|\beddsa\b", I),
    "x25519": re.compile(r"x25519(?![_-]?ml-?kem)(?!mlkem)|curve25519|\"XDH\"", I),
    "ml-dsa": re.compile(r"ml[_-]?dsa|dilithium", I),
    "ml-kem": re.compile(r"ml[_-]?kem|kyber", I),
    "slh-dsa": re.compile(r"slh[_-]?dsa|sphincs", I),
    # Channels.
    # Clients count whatever address they are used with: the scan cannot see the address.
    "tls": re.compile(
        r"\brustls\b|\bSSLContext\b|\bSSLSocket|\bssl\.|https\.(?:request|get|Agent)|native_tls|tokio_rustls|\breqwest\b|\bureq\b"
        r"|\bHttps?URLConnection\b|\bopenConnection\(|\bOkHttpClient\b"
        r"|\burllib\.request\b|\burllib3\b|\bhttp\.client\b|\bHTTPSConnection\b|\brequests\.(?:get|post|put|patch|delete|head|request|Session)\b"
        r"|\bimport requests\b|\bhttpx\b|\baiohttp\b"),
    "noise": re.compile(r"\bnoise::|libp2p_noise|\bNoise_|\blibp2p\b|\bsnow::"),
    "certificate-check-override": re.compile(
        r"\.dangerous\(\)|danger_accept|(?:Server|Client)CertVerified::assertion|HandshakeSignatureValid::assertion"
        r"|X509TrustManager|HostnameVerifier|ALLOW_ALL_HOSTNAME|CERT_NONE|_create_unverified_context"
        r"|check_hostname\s*=\s*False|verify\s*=\s*False\b|rejectUnauthorized[\"']?\s*:\s*false|NODE_TLS_REJECT_UNAUTHORIZED"
        r"|SSL_VERIFY_NONE|\bcurl\b(?:\\\n|[^\n|;])*[\s\"'](?:-[A-Za-z]*k[A-Za-z]*\b|--insecure\b)"
        r"|\bwget\b(?:\\\n|[^\n|;])*--no-check-certificate|sslVerify\s*=\s*false|GIT_SSL_NO_VERIFY"),
    # Zero-knowledge proofs and pairing curves.
    "groth16-bls12-381": re.compile(r"groth16|bls12_?381|\bark_(?:ec|ff|snark|crypto_primitives)", I),
    "poseidon": re.compile(r"poseidon", I),
    # A library behind the back of the capability layer.
    "crypto-library": re.compile(r"\b(?:ring|aws_lc_rs|aes_gcm|rcgen|x509_parser|openssl|rsa|p256|hkdf|snow)::|\bBouncyCastle"),
    # Key stores, tools and random sources.
    "platform-keystore": re.compile(r"AndroidKeyStore|KeyGenParameterSpec|find-generic-password|SecItem(?:Add|CopyMatching)|secret-tool|SecKeyCreate"),
    "signing-tool": re.compile(r"\bapksigner\b|\bkeytool\b|\bjarsigner\b|\bopenssl\b|\bcodesign\b|\bminisign\b|\bcosign\b|\bgpg\b"),
    "random-source": re.compile(r"\bSecureRandom\b|\bos\.urandom\b|\bsecrets\.(?:token|choice|randbelow|SystemRandom)|\bgetrandom\b|/dev/u?random\b|\bOsRng\b|\bSystemRandom\b|randomUUID\b"),
}

# Plain hashes that identify content. Only for these may one entry cover a path pattern.
INTEGRITY = {"sha-256"}
# Not a choice of algorithm for protection: interfaces, and the proof system of the private
# computation, which has its own review. SHA-384 is reached through the capability layer's `hash`.
RUST_ALLOWED = INTEGRITY | {"sha-384", "random-source", "tls", "platform-keystore", "signing-tool", "groth16-bls12-381", "poseidon"}
NEVER = {"md5", "sha-1", "des-rc4", "unsafe-cipher-mode", "secp256k1"}
# The only uses outside tests that the rules about NEVER do not stop, each with its reason.
EXCEPTIONS = {
    ("scripts/build_native_android.py", "sha-1"): "the linker's build id; it names a build and protects nothing",
}
# Nothing else outside tests may be "deprecated": that status is for reading old data once.
OLD_DATA = {
    "agent_os/crypto/src/legacy.rs", "agent_os/crypto/src/policy.rs",
    "agent_os/android/src/com/inceptless/traceweave/LegacyArchiveReader.java",
    "agent_os/android/src/com/inceptless/traceweave/LegacyAuditAnchor.java",
    "agent_os/android/src/com/inceptless/traceweave/StoreUpgrade.java",
}
# What a classical suite of the policy means for the scan. A suite missing here fails the check, so
# a policy change cannot be forgotten in this file.
POLICY_ALGORITHMS = {
    "ecdsa-p256-sha256": "ecdsa-p256",
    "x25519": "x25519",
    "pbkdf2-hmac-sha256-aes256gcm": "pbkdf2",
    # Only its cost settings are retired; the envelope suite 0x0201 uses the same function.
    "argon2id-19mib-aes256gcm": None,
}
# Without a post-quantum partner, and in no suite of the policy.
CLASSICAL = {"rsa", "dsa", "ecdh", "finite-field-dh", "ec-other", "ed25519", "noise"}
OVERRIDE = "certificate-check-override"
OVERRIDE_PLACE = "agent_os/crypto/src/tls.rs"
CAPABILITY_LAYER = "agent_os/crypto/"
# Its bridge to Java, which receives the half of a key that the Android Keystore holds.
LAYER = (CAPABILITY_LAYER, "agent_os/crypto_jni/")
STATUSES = {"approved", "deprecated", "external", "forbidden", "unclassified"}
FIELDS = {"algorithm", "role", "status", "reason", "owner"}

PACKAGE = re.compile(
    r"crypt|cipher|(?:^|-)(?:tls|ssl|kem|mac|aead|noise|snow|ring|rsa|dsa|des|aes|gcm|ghash|polyval|signature|subtle|zeroize|rcgen)(?:$|-)"
    r"|rustls|openssl|aws-lc|25519|448|ecdsa|elliptic|p256|p384|p521|k256|primeorder|ml-dsa|ml-kem|slh-dsa|sphincs"
    r"|sha1|sha2|sha3|keccak|blake|^md-?5|digest|hmac|hkdf|pbkdf2|argon2|scrypt|chacha|poly1305|salsa|^ctr$|^cbc$|^ctutils$|^cmov$"
    r"|^rand(?:_.*)?$|getrandom|webpki|x509|pkcs|^der$|^spki$|^pem|^sec1$|^ark-|module-lattice|^libp2p-(?:tls|noise|identity|quic)$|^quinn|constant_time")


def tracked(root):
    """Committed and new files, without ignored ones. A file deleted in the working tree is gone."""
    output = subprocess.check_output(["git", "-C", str(root), "ls-files", "-z", "--cached", "--others", "--exclude-standard"])
    names = sorted(set(output.decode().split("\0")) - {""})
    return [name for name in names if (root / name).is_file() and not name.startswith(FROZEN)]


COMMENT = r"(?<![^\s])/\*(?s:.*?)\*/|(?<![^\s])//[^\n]*"
LINE_STRING = r'"(?:\\.|[^"\\\n])*"'
# What to keep, before what to blank: a comment sign inside a string starts no comment. A string that
# does not end is not a string here, so that a stray quote cannot hide the code after it.
TOKENS = {
    "rust": re.compile(COMMENT + r"""|(?s:r(\#*)".*?"\1)|"(?s:\\.|[^"\\])*"|'(?:\\[^\n]|[^'\\\n])'"""),
    "script": re.compile(COMMENT + "|" + LINE_STRING + r"""|'(?:\\.|[^'\\\n])*'|(?s:`(?:\\.|[^`\\])*`)"""),
    "python": re.compile(r"""(?m:^[ \t]*\#[^\n]*)|(?s:\"\"\"(?:\\.|[^\\])*?\"\"\"|\'\'\'(?:\\.|[^\\])*?\'\'\')"""),
    "c": re.compile(COMMENT + r'|"""(?s:.*?)"""|' + LINE_STRING + r"""|'(?:\\[^\n]|[^'\\\n])'"""),
}
LANGUAGE = {".rs": "rust", ".ts": "script", ".js": "script", ".mjs": "script", ".py": "python"}


def without_comments(text, suffix):
    """Blank whole-line and trailing comments, but nothing inside a string; keep line numbers."""
    if suffix in {".sh", ".yml", ".yaml"}:
        return re.sub(r"(?m)^[ \t]*#.*$", "", text)

    def blank(match):
        is_comment = match[0].startswith(("//", "/*")) or (suffix == ".py" and match[0].lstrip().startswith("#"))
        return "\n" * match[0].count("\n") if is_comment else match[0]
    return TOKENS[LANGUAGE.get(suffix, "c")].sub(blank, text)


def scan_text(text, suffix):
    """{algorithm: first line number}"""
    text = without_comments(text, suffix)
    found = {}
    for algorithm, pattern in PATTERNS.items():
        match = pattern.search(text)
        if match:
            found[algorithm] = text.count("\n", 0, match.start()) + 1
    return found


def scan_sources(root, names):
    uses = {}
    for name in names:
        suffix = Path(name).suffix
        if suffix in SUFFIXES and name not in SELF:
            for algorithm, line in scan_text((root / name).read_text(encoding="utf-8", errors="replace"), suffix).items():
                uses[(name, algorithm)] = line
    return uses


def scan_locks(root, names):
    """{package: {version: [lock file]}} for packages that do or carry cryptography."""
    packages = {}

    def add(package, version, name):
        if PACKAGE.search(package):
            packages.setdefault(package, {}).setdefault(version, set()).add(name)
    for name in names:
        file = Path(name).name
        text = (root / name).read_text(encoding="utf-8", errors="replace") if (
            file in {"Cargo.lock", "package-lock.json"} or re.fullmatch(r"requirements.*\.txt", file)) else None
        if text is None:
            continue
        if file == "Cargo.lock":
            for match in re.finditer(r'\[\[package\]\]\nname = "([^"]+)"\nversion = "([^"]+)"', text):
                add(match[1], match[2], name)
        elif file == "package-lock.json":
            for path, entry in json.loads(text).get("packages", {}).items():
                if "node_modules/" in path:
                    add(path.rsplit("node_modules/", 1)[1], entry.get("version", "?"), name)
        else:
            for match in re.finditer(r"(?m)^([A-Za-z0-9._-]+)(?:\[[^\]]*\])?==([^\s;\\]+)", text):
                add(match[1].lower(), match[2], name)
    return {package: {version: sorted(files) for version, files in sorted(versions.items())}
            for package, versions in sorted(packages.items())}


def is_test(path):
    return "/tests/" in "/" + path or Path(path).name.startswith("test_") or "/examples/" in path


def policy_problems(policy):
    """Suites this program does not know. It must be taught before the policy changes."""
    return [f"{POLICY}: suite {suite['name']} is {suite['status']}, but check_crypto.py does not know what to look for"
            for suite in policy["suites"] if suite["status"] != "approved" and suite["name"] not in POLICY_ALGORITHMS]


def restricted(policy):
    """Algorithms with a retired or forbidden suite of their own: {algorithm: suite status}."""
    return {POLICY_ALGORITHMS[suite["name"]]: suite["status"] for suite in policy["suites"]
            if suite["status"] != "approved" and POLICY_ALGORITHMS.get(suite["name"])}


def entry_problems(entry, policy, name):
    """What is wrong with one classified entry, whatever the source says."""
    problems = []
    missing = sorted(field for field in FIELDS if not isinstance(entry.get(field), str) or not entry[field].strip())
    if missing:
        problems.append(f"{name}: missing {', '.join(missing)}")
    status, algorithm, path = entry.get("status"), entry.get("algorithm"), entry.get("path", "")
    if status not in STATUSES:
        problems.append(f"{name}: unknown status {status!r}")
    if status == "unclassified":
        problems.append(f"{name}: not classified yet; a person has to decide role, status, reason and owner")
    if status == "forbidden":
        problems.append(f"{name}: forbidden use is still present")
    if "path" not in entry:
        return problems
    if any(character in path for character in "*?[") and algorithm not in INTEGRITY:
        problems.append(f"{name}: a path pattern is only allowed for content hashes")
    # No status switches these off. Tests may hold what must be refused.
    if not is_test(path):
        if algorithm == OVERRIDE and path != OVERRIDE_PLACE:
            problems.append(f"{name}: certificate checks may be replaced only in {OVERRIDE_PLACE}")
        # Rule 1 of the contract.
        if path.endswith(".rs") and not path.startswith(LAYER) and algorithm not in RUST_ALLOWED:
            problems.append(f"{name}: only {CAPABILITY_LAYER} names algorithms in Rust")
        if status == "deprecated" and path not in OLD_DATA:
            problems.append(f"{name}: only the readers of old data may be deprecated")
    if algorithm in NEVER and (status == "approved" or not is_test(path)) and (path, algorithm) not in EXCEPTIONS:
        problems.append(f"{name}: policy forbids this algorithm")
    if status != "approved":
        return problems
    approved_suites = {suite["id"] for suite in policy["suites"] if suite["status"] == "approved"}
    if algorithm in restricted(policy) or algorithm in CLASSICAL:
        # A classical algorithm is approved only as a named part of an approved suite.
        if entry.get("part_of") not in approved_suites:
            problems.append(f"{name}: policy does not allow this algorithm on its own; name the approved suite in part_of")
    return problems


def compare(inventory, uses, packages, policy):
    problems = policy_problems(policy)
    if inventory.get("format") != 1:
        return ["unknown inventory format"]
    exact, patterns = {}, []
    for entry in inventory["uses"]:
        name = f"{entry.get('path')} [{entry.get('algorithm')}]"
        problems += entry_problems(entry, policy, name)
        key = (entry.get("path"), entry.get("algorithm"))
        if key in exact:
            problems.append(f"{name}: listed twice")
        exact[key] = entry
        if any(character in (entry.get("path") or "") for character in "*?["):
            patterns.append(key)
    used = set()
    for (path, algorithm), line in sorted(uses.items()):
        covering = [key for key in patterns if key[1] == algorithm and fnmatch.fnmatchcase(path, key[0])]
        if (path, algorithm) in exact:
            used.add((path, algorithm))
        elif covering:
            used.add(covering[0])
        else:
            problems.append(f"{path}:{line} [{algorithm}]: use is not in the inventory")
    problems += [f"{path} [{algorithm}]: entry without a use; remove it" for path, algorithm in exact if (path, algorithm) not in used]

    listed = {}
    for entry in inventory["packages"]:
        package = entry.get("package")
        problems += entry_problems(entry, policy, f"package {package}")
        if package in listed:
            problems.append(f"package {package}: listed twice")
        listed[package] = entry
    for package, versions in packages.items():
        if package not in listed:
            problems.append(f"package {package} {', '.join(versions)}: not in the inventory")
        elif listed[package].get("versions") != versions:
            problems.append(f"package {package}: the inventory does not match the lock files, which have {json.dumps(versions)}")
    problems += [f"package {package}: entry without a use; remove it" for package in listed if package not in packages]
    return problems


def update(inventory, uses, packages):
    """New uses become stubs, changed packages lose their status, and dead entries go away."""
    stub = {"role": "", "status": "unclassified", "reason": "", "owner": ""}
    added, removed = [], []
    entries = {(entry["path"], entry["algorithm"]): entry for entry in inventory["uses"]}
    patterns = [key for key in entries if any(character in key[0] for character in "*?[")]
    used = set()
    for path, algorithm in sorted(uses):
        covering = [key for key in patterns if key[1] == algorithm and fnmatch.fnmatchcase(path, key[0])]
        if (path, algorithm) not in entries and covering:
            used.add(covering[0])
            continue
        if (path, algorithm) not in entries:
            entries[(path, algorithm)] = {"path": path, "algorithm": algorithm, **stub}
            added.append(f"{path} [{algorithm}]")
        used.add((path, algorithm))
    removed += [f"{path} [{algorithm}]" for path, algorithm in entries if (path, algorithm) not in used]
    known = {entry["package"]: entry for entry in inventory["packages"]}
    listed = []
    for package, versions in packages.items():
        entry = known.get(package)
        if entry is None:
            entry = {"package": package, "versions": versions, "algorithm": "", **stub}
            added.append(f"package {package}")
        elif list(entry["versions"]) != list(versions):
            # Another version is another decision.
            entry = {**entry, "versions": versions, "status": "unclassified"}
            added.append(f"package {package} {', '.join(versions)}")
        else:
            entry = {**entry, "versions": versions}
        listed.append(entry)
    removed += [f"package {package}" for package in known if package not in packages]
    result = {"format": 1, "comment": inventory.get("comment", ""),
              "uses": [entries[key] for key in sorted(used)], "packages": listed}
    return result, added, removed


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--root", type=Path, default=ROOT)
    parser.add_argument("--update", action="store_true", help="write new uses as unclassified stubs; the check still fails")
    args = parser.parse_args(argv)
    root = args.root.resolve()
    names = tracked(root)
    uses, packages = scan_sources(root, names), scan_locks(root, names)
    policy = json.loads((root / POLICY).read_text())
    file = root / INVENTORY
    if args.update:
        inventory = json.loads(file.read_text()) if file.exists() else {"uses": [], "packages": []}
        inventory, added, removed = update(inventory, uses, packages)
        file.write_text(json.dumps(inventory, indent=2, ensure_ascii=False) + "\n")
        print("".join(f"to classify: {item}\n" for item in added) + "".join(f"removed: {item}\n" for item in removed), end="")
    problems = compare(json.loads(file.read_text()), uses, packages, policy)
    for problem in problems:
        print(problem, file=sys.stderr)
    print(f"{len(uses)} uses, {len(packages)} crypto packages, {len(problems)} problems")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
