#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later

"""Verify a local Android release candidate; never installs, uninstalls or publishes."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys
import zipfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import release_signature  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
PACKAGE = "com.inceptless.traceweave"
MODEL_PROBES = ("LocalModelProbe", "LocalModelQualityProbe", "LocalModelDocumentProbe")


def run(*args):
    return subprocess.check_output([str(a) for a in args], text=True, stderr=subprocess.STDOUT)


def parse_signers(text):
    """Every signer in `apksigner verify --print-certs` output, oldest platform range first.

    A rotated APK prints one block per range: "Signer (minSdkVersion=33, maxSdkVersion=...)".
    """
    signers = {}
    prefix = r"(Signer (?:#\d+|\(minSdkVersion=(\d+), maxSdkVersion=(\d+)\)))"
    for line in text.splitlines():
        # An unknown spelling must not hide a signer from the check below.
        if "certificate SHA-256 digest" in line and not line.startswith("Source Stamp Signer"):
            match = re.fullmatch(prefix + r" certificate SHA-256 digest: ([0-9a-fA-F]{64})", line.strip())
            if match is None or match[1] in signers:
                raise ValueError("Unrecognised signer line in the apksigner output")
            signers[match[1]] = {"sha256": match[4].lower(), "min_sdk": int(match[2] or 0),
                                 "max_sdk": int(match[3]) if match[3] else None}
    for name, field in (("key algorithm", "key_algorithm"), ("key size (bits)", "key_bits")):
        for match in re.finditer("(?m)^" + prefix + " " + re.escape(name) + r": (\S+)$", text):
            if match[1] in signers:
                signers[match[1]][field] = int(match[4]) if field == "key_bits" else match[4]
    return sorted(signers.values(), key=lambda signer: signer["min_sdk"])


def lineage_digests(apk, tools, schemes):
    """Certificates of the APK's own proof-of-rotation, oldest first; empty if it has none.
    apksigner validates it."""
    if not any(scheme.startswith("v3") for scheme in schemes):
        return []
    try:
        text = run(tools / "apksigner", "lineage", "--in", apk, "--print-certs")
    except subprocess.CalledProcessError as error:
        if "does not contain a valid lineage" in (error.output or ""):
            return []
        raise
    return [digest.lower() for digest in
            re.findall(r"(?m)^Signer #\d+ in lineage certificate SHA-256 digest: ([0-9a-fA-F]{64})$", text)]


def check_signers(identity, expected, lineage):
    """Every signer, and every ancestor in the lineage, must be on the list of the caller."""
    allowed = {digest.lower() for digest in expected}
    if not identity["signers"] or any(signer["sha256"] not in allowed for signer in identity["signers"]):
        raise ValueError("APK signer differs from the expected update identity")
    if any(digest not in allowed for digest in lineage):
        raise ValueError("The rotation lineage names a certificate that is not expected")
    if len({signer["sha256"] for signer in identity["signers"]}) > 1 and not lineage:
        raise ValueError("Several signers without a rotation lineage")


def check_upgrade(old, new, lineage):
    """Android accepts an update from the same signer, or from one that proves the rotation."""
    before = {signer["sha256"] for signer in old["signers"]}
    after = {signer["sha256"] for signer in new["signers"]}
    rotated = before != after
    if rotated and not (before <= set(lineage) and lineage[-1] == new["signer_sha256"]):
        raise ValueError("The signer changed without a rotation lineage from the previous APK")
    if old["package"] != new["package"] or old["version_code"] >= new["version_code"]:
        raise ValueError("Previous APK must be the same package and a lower version")
    return rotated


def apk_identity(apk, tools, allow_rotation=False):
    """Package, version and signer. More than one signer is refused unless the caller checks all
    of `signers`; `signer_sha256` is the one for the newest platforms."""
    badging = run(tools / "aapt2", "dump", "badging", apk)
    match = re.search(r"package: name='([^']+)' versionCode='(\d+)' versionName='([^']+)'", badging)
    if match is None:
        raise ValueError("APK identity could not be read")
    certificates = run(tools / "apksigner", "verify", "--verbose", "--print-certs", apk)
    signers = parse_signers(certificates)
    if not signers or (len(signers) != 1 and not allow_rotation):
        raise ValueError("Expected one verified APK signer")
    schemes = re.findall(r"(?m)^Verified using (v[\d.]+) scheme \(.*\): true$", certificates)
    return {"package": match[1], "version_code": int(match[2]), "version": match[3],
            "debuggable": "application-debuggable" in badging, "signer_sha256": signers[-1]["sha256"],
            "signers": signers, "signature_schemes": schemes}


def tree_nodes(text):
    nodes, stack = [], []
    for line in text.splitlines():
        element = re.match(r"(\s*)E: (\S+)", line)
        if element:
            indent = len(element[1])
            while stack and stack[-1][0] >= indent:
                stack.pop()
            node = {"name": element[2], "attributes": {}, "children": [], "text": []}
            if stack:
                stack[-1][1]["children"].append(node)
            nodes.append(node); stack.append((indent, node))
        elif stack and "A: " in line:
            key, value = line.split("A: ", 1)[1].split("=", 1)
            key = re.sub(r"\(0x[0-9a-f]+\)$", "", key.rsplit(":", 1)[-1])
            stack[-1][1]["attributes"][key] = value.split(" (Raw:", 1)[0].strip('"')
        elif stack and "T: " in line:
            stack[-1][1]["text"].append(line.split("T: ", 1)[1].strip("'"))
    return nodes


def check_manifest(nodes):
    app = next(n for n in nodes if n["name"] == "application")
    if app["attributes"].get("allowBackup") != "false" or app["attributes"].get("usesCleartextTraffic") != "false":
        raise ValueError("Backup and default cleartext must be disabled")
    for node in nodes:
        name = node["attributes"].get("name", "")
        if "Validation" in name or "Fixture" in name or "BackgroundProbe" in name or "ControlledProbe" in name or any(probe in name for probe in MODEL_PROBES) or node["name"] == "provider":
            raise ValueError("Test components must not be packaged in production")
        if node["name"] == "activity" and node["attributes"].get("exported") == "true" and name not in (".MainActivity", PACKAGE + ".MainActivity"):
            raise ValueError("Only the launcher activity may be exported")


def network_policy_path(nodes, resources):
    app = next(n for n in nodes if n["name"] == "application")
    reference = app["attributes"].get("networkSecurityConfig", "")
    if not re.fullmatch(r"@0x[0-9a-fA-F]+", reference):
        raise ValueError("Manifest must reference a packaged network policy")
    marker = "resource " + reference[1:] + " "
    if marker not in resources:
        raise ValueError("Referenced network policy resource is missing")
    block = re.split(r"\n\s*resource\s+", resources.split(marker, 1)[1], maxsplit=1)[0]
    files = re.findall(r"\(file\) (\S+) type=XML", block)
    if len(files) != 1:
        raise ValueError("Expected one auditable network policy variant")
    return files[0]


def check_model_runtime(archive, inputs):
    path = "lib/arm64-v8a/libtraceweave_local_model.so"
    names = archive.namelist()
    if path not in names:
        return False
    if names.count(path) != 1 or "res/raw/llama_cpp_license.txt" not in names:
        raise ValueError("Model runtime or its license is missing or ambiguous")
    labels = [label for label in inputs if label.endswith("/libtraceweave_local_model.so")]
    digest = hashlib.sha256(archive.read(path)).hexdigest()
    if len(labels) != 1 or inputs[labels[0]] != digest:
        raise ValueError("Packaged model runtime does not match the build input")
    return True


def check_sync_runtime(archive, inputs):
    path = "lib/arm64-v8a/libtraceweave_sync.so"
    names = archive.namelist()
    if path not in names:
        return False
    if names.count(path) != 1:
        raise ValueError("Sync runtime is ambiguous")
    labels = [label for label in inputs if label.endswith("/libtraceweave_sync.so")]
    digest = hashlib.sha256(archive.read(path)).hexdigest()
    if len(labels) != 1 or inputs[labels[0]] != digest:
        raise ValueError("Packaged sync runtime does not match the build input")
    return True


def verify(apk, report, tools, expected_signer, previous=None, require_model_runtime=False,
           require_sync_runtime=False):
    identity = apk_identity(apk, tools, allow_rotation=True)
    if identity["package"] != PACKAGE or identity["debuggable"]:
        raise ValueError("Expected a non-debuggable production APK")
    lineage = lineage_digests(apk, tools, identity["signature_schemes"])
    check_signers(identity, [expected_signer] if isinstance(expected_signer, str) else expected_signer, lineage)
    if report["apk_sha256"] != hashlib.sha256(apk.read_bytes()).hexdigest():
        raise ValueError("APK digest differs from build report")
    if any(identity[key] != report[key] for key in ("package", "version", "version_code")):
        raise ValueError("APK identity differs from build report")
    inputs = report["source_sha256"]
    for label, digest in inputs.items():
        path = (ROOT / label).resolve()
        if not path.is_relative_to(ROOT) or "/tests/android/" in label or not path.is_file():
            raise ValueError("Unexpected or unavailable production input: " + label)
        if hashlib.sha256(path.read_bytes()).hexdigest() != digest:
            raise ValueError("Input changed after build: " + label)
    for path in (ROOT / "agent_os/android/res").rglob("*"):
        if path.is_file() and str(path.relative_to(ROOT)) not in inputs:
            raise ValueError("Build report omitted a packaged resource")
    manifest = tree_nodes(run(tools / "aapt2", "dump", "xmltree", "--file", "AndroidManifest.xml", apk))
    check_manifest(manifest)
    policy_path = network_policy_path(manifest, run(tools / "aapt2", "dump", "resources", apk))
    security = tree_nodes(run(tools / "aapt2", "dump", "xmltree", "--file", policy_path, apk))
    bases = [n for n in security if n["name"] == "base-config"]
    if len(bases) != 1 or bases[0]["attributes"].get("cleartextTrafficPermitted") != "false":
        raise ValueError("Network security must forbid default cleartext")
    for node in security:
        if node["name"] == "domain-config" and node["attributes"].get("cleartextTrafficPermitted") == "true":
            domains = [c for c in node["children"] if c["name"] == "domain"]
            if not domains or any(c["attributes"].get("includeSubdomains") == "true" or c["text"] not in (["localhost"], ["127.0.0.1"]) for c in domains):
                raise ValueError("Cleartext exception must be limited to explicit loopback hosts")
    with zipfile.ZipFile(apk) as archive:
        dex = b"".join(archive.read(n) for n in archive.namelist() if re.fullmatch(r"classes\d*\.dex", n))
        if any(name in dex for name in (b"BackgroundProbeActivity", b"ControlledProbeService", b"DocumentFlowValidationActivity", b"WorkflowValidationActivity", b"DocumentFixtureProvider", *(probe.encode() for probe in MODEL_PROBES))):
            raise ValueError("Test code was included in production DEX")
        model_runtime_included = check_model_runtime(archive, inputs)
        if require_model_runtime and not model_runtime_included:
            raise ValueError("Required local model runtime is missing")
        sync_runtime_included = check_sync_runtime(archive, inputs)
        if require_sync_runtime and not sync_runtime_included:
            raise ValueError("Required sync runtime is missing")
    rotated = False
    if previous:
        rotated = check_upgrade(apk_identity(previous, tools, allow_rotation=True), identity, lineage)
    return {**identity, "apk_sha256": report["apk_sha256"], "input_count": len(inputs),
            "packaged_manifest_checked": True, "packaged_network_policy_checked": True,
            "test_components_excluded": True, "model_runtime_included": model_runtime_included,
            "sync_runtime_included": sync_runtime_included,
            "previous_same_signer_upgrade_checked": previous is not None and not rotated,
            "previous_rotated_signer_upgrade_checked": previous is not None and rotated,
            "signer_lineage": lineage,

            "verifier_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
            "scope": "local_candidate_only_not_store_release_or_os_ota"}


def check_release(args, result):
    copies = [path for path in args.release_dir.glob("*.apk")]
    if len(copies) != 1 or hashlib.sha256(copies[0].read_bytes()).hexdigest() != result["apk_sha256"]:
        raise ValueError("The release directory must contain exactly this APK")
    commit = json.loads(args.report.read_text())["git_commit"]
    signature = release_signature.check(args.release_dir, result["version"], commit, args.public_key,
                                        args.release_sign_tool)
    if not release_signature.accepted(signature, args.allow_unsigned):
        raise ValueError(f"release manifest {signature['status']}: {signature['detail']}")
    return signature


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--apk", type=Path, required=True)
    parser.add_argument("--report", type=Path, required=True)
    parser.add_argument("--build-tools", type=Path, required=True)
    parser.add_argument("--expected-signer", action="append", required=True,
                        help="certificate SHA-256; repeat it for every certificate of a rotated APK")
    parser.add_argument("--previous-apk", type=Path)
    parser.add_argument("--require-model-runtime", action="store_true")
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--require-sync-runtime", action="store_true")
    parser.add_argument("--release-dir", type=Path,
                        help="packaged release that contains this APK; its signed manifest is verified too")
    release_signature.add_arguments(parser)
    args = parser.parse_args()
    try:
        result = verify(args.apk, json.loads(args.report.read_text()), args.build_tools, args.expected_signer, args.previous_apk, args.require_model_runtime, args.require_sync_runtime)
        result["release_signature"] = check_release(args, result) if args.release_dir else {
            "status": "not_checked", "detail": "local candidate; the release manifest is signed when it is packaged"}
    except (ValueError, KeyError, OSError, subprocess.CalledProcessError, zipfile.BadZipFile) as error:
        raise SystemExit("Release verification failed: " + str(error))
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(result, indent=2) + "\n")
    print("Local release candidate verified: " + result["version"])
    print("Release manifest signature: " + result["release_signature"]["status"])


if __name__ == "__main__":
    main()
