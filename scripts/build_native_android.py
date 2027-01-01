#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later

"""Build an ARM64 standalone APK using explicit Android toolchain paths."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import random
import re
import secrets
import subprocess
import sys
import tempfile
import zipfile


CRYPTO_JNI = 'agent_os/crypto_jni'
CRYPTO_LIBRARY = 'libtraceweave_crypto_jni.so'
RUST = '1.94.0'
TARGET = 'aarch64-linux-android'
PASSWORD_VARIABLE = 'TRACEWEAVE_KEYSTORE_PASSWORD'
APPLICATION_CLASS = r'com\.inceptless\.traceweave\.(?:edge|crypto)\.[\w$]+'


def crypto_sources(root):
    """Every file the approval verifier is built from."""
    crates = [root / CRYPTO_JNI, root / 'agent_os/crypto']
    return [root / CRYPTO_JNI / 'Cargo.lock', *(crate / 'Cargo.toml' for crate in crates),
            *sorted(path for crate in crates for path in (crate / 'src').rglob('*.rs'))]


def build_crypto_library(root, ndk_root, destination):
    """Build the approval verifier. The app refuses every approval without it, so it is not optional."""
    tools = ndk_root / 'toolchains/llvm/prebuilt/darwin-x86_64/bin'
    clang = tools / (TARGET + '26-clang')
    rustc = Path(subprocess.check_output(['rustup', 'which', '--toolchain', RUST, 'rustc'], text=True).strip())
    target = Path(os.environ.get('CARGO_TARGET_DIR') or root / CRYPTO_JNI / 'target').resolve()
    environment = dict(os.environ, CARGO_TARGET_DIR=str(target),
                       # A second rustc on PATH may lack the Android target.
                       PATH=str(rustc.parent) + os.pathsep + os.environ.get('PATH', ''),
                       CC_aarch64_linux_android=str(clang), CXX_aarch64_linux_android=str(clang) + '++',
                       AR_aarch64_linux_android=str(tools / 'llvm-ar'),
                       CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=str(clang),
                       CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS='-C link-arg=-Wl,-z,max-page-size=16384')
    subprocess.run([str(rustc.parent / 'cargo'), 'build', '--release', '--locked', '--lib', '--target', TARGET, '-j4',
                    '--manifest-path', str(root / CRYPTO_JNI / 'Cargo.toml')], check=True, env=environment)
    shutil.copyfile(target / TARGET / 'release' / CRYPTO_LIBRARY, destination)
    symbols = subprocess.check_output([str(tools / 'llvm-nm'), '-D', '--defined-only', str(destination)], text=True)
    for name in ('verifyApproval', 'distinctOwners'):
        if 'Java_com_inceptless_traceweave_crypto_NativeCrypto_' + name not in symbols:
            raise ValueError('approval verifier entry point missing: ' + name)


def build_sdk_jar(classes, destination, android_jar):
    exports = ('NativeCore', 'ModelEngine', 'CanonicalClient', 'ProofVerifier',
               'OwnerAuthentication', 'PrivateAlignmentOutput', 'UniformPrivateAlignment', 'AlignmentQueryLease',
               'PeriodicTransitionKernel', 'FittedPeriodicSpectrum')
    analysis = subprocess.run(['jdeps', '-verbose:class', '-filter:none', '--class-path',
                               str(android_jar), str(classes)], check=True, capture_output=True, text=True)
    dependencies = {}
    for source, target in re.findall(r'^\s*(' + APPLICATION_CLASS + r')\s+->\s+(' + APPLICATION_CLASS + ')',
                                     analysis.stdout, re.MULTILINE):
        dependencies.setdefault(source, set()).add(target)
    retained, pending = set(), ['com.inceptless.traceweave.edge.' + name for name in exports]
    while pending:
        name = pending.pop()
        if name in retained:
            continue
        retained.add(name)
        pending.extend(dependencies.get(name, ()))
    entries = [name.replace('.', '/') + '.class' for name in sorted(retained)]
    if any(not (classes / entry).is_file() for entry in entries):
        raise ValueError('SDK dependency class is missing from compiled output')
    arguments = ['jar', 'cf', str(destination)]
    for entry in entries:
        arguments.extend(['-C', str(classes), entry])
    subprocess.run(arguments, check=True)
    return sorted(retained)


def prepare_signing_key(build, supplied, variable=None):
    """Return the key store to sign with. `variable` names the environment variable with its password."""
    if supplied is not None:
        if not supplied.is_file():
            raise FileNotFoundError('Explicit signing key must already exist: ' + str(supplied))
        return supplied
    key = build / "development.keystore"
    if key.exists():
        # Stops here if the password is unknown, as for keys made by older versions of this script.
        signing_password(key, variable)
        return key
    if password_file(key).exists():
        # It may belong to a keystore that was moved, so it is not overwritten.
        raise SystemExit("There is a password but no keystore: move %s away, or put its keystore back" % password_file(key))
    password = signing_password(key, variable) if variable else secrets.token_urlsafe(32)
    # Made in a temporary folder: if keytool fails, nothing is left that blocks the next build.
    with tempfile.TemporaryDirectory(dir=build) as work:
        made = Path(work) / key.name
        subprocess.run(["keytool", "-genkeypair", "-keystore", str(made), "-storepass:env", PASSWORD_VARIABLE, "-alias", "traceform", "-dname", "CN=Traceweave Local Development", "-keyalg", "RSA", "-validity", "3650"], check=True, capture_output=True, env=dict(os.environ, **{PASSWORD_VARIABLE: password}))
        made.chmod(0o600)
        if not variable:
            with os.fdopen(os.open(password_file(key), os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600), "w") as output:
                output.write(password)
        made.rename(key)
    return key


def password_file(key):
    return key.with_suffix(".password")


def signing_password(key, variable):
    """From the named environment variable, or the random one stored beside a generated debug key."""
    if variable:
        password = os.environ.get(variable)
        if not password:
            raise SystemExit("The environment variable named by --password-env is empty")
        return password
    if not password_file(key).is_file():
        raise SystemExit("No password for this keystore: name its environment variable with --password-env")
    return password_file(key).read_text()


def sign_apk(build_tools, key, password, alias, source, destination):
    """The password goes through the environment: the process list is public."""
    subprocess.run([str(build_tools / "apksigner"), "sign", "--ks", str(key), "--ks-pass", "env:" + PASSWORD_VARIABLE,
                    "--ks-key-alias", alias, "--out", str(destination), str(source)],
                   check=True, env=dict(os.environ, **{PASSWORD_VARIABLE: password}))
    subprocess.run([str(build_tools / "apksigner"), "verify", "--verbose", str(destination)], check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ndk-root", type=Path, required=True)
    parser.add_argument("--build-tools", type=Path, required=True)
    parser.add_argument("--android-jar", type=Path, required=True)
    parser.add_argument("--output-dir", type=Path)
    parser.add_argument("--zk-verifier", type=Path, help="Optional ARM64 public-only proof verifier executable")
    parser.add_argument("--private-participant", type=Path, help="Optional ARM64 TLS private-computation participant executable")
    parser.add_argument("--keystore", type=Path, help="Existing local development signing key; required to preserve installed-app upgrade identity across output directories")
    parser.add_argument("--key-alias", default="traceform", help="Alias inside the supplied keystore")
    parser.add_argument("--password-env", help="Name of the environment variable holding the keystore password; required with --keystore unless the key was generated by this script")
    parser.add_argument("--manifest", type=Path, help="Optional manifest for an isolated validation build")
    args = parser.parse_args()
    root = Path(__file__).resolve().parent.parent
    manifest = (args.manifest or root / "android/AndroidManifest.xml").resolve()
    if not manifest.is_file():
        parser.error("The Android manifest must exist")
    sys.path.insert(0, str(root))
    from traceform.representation.manifold_lattice import DynamicalEnergyManifold
    from traceform.representation.normalizer import MultimodalNormalizer
    from traceform.representation.provenance import content_digest
    build = args.output_dir or root / "android/build"
    build.mkdir(parents=True, exist_ok=True)
    key = prepare_signing_key(build, args.keystore, args.password_env)
    password = signing_password(key, args.password_env)
    classes, dex, libraries, assets = [build / name for name in ("classes", "dex", "lib/arm64-v8a", "assets")]
    for directory in (classes, dex, libraries, assets): directory.mkdir(parents=True, exist_ok=True)
    compiler = args.ndk_root / "toolchains/llvm/prebuilt/darwin-x86_64/bin/aarch64-linux-android26-clang++"
    library = libraries / "libtraceweave.so"
    subprocess.run([str(compiler), "-std=c++17", "-O3", "-ffp-contract=off", "-shared", "-fPIC", "-static-libstdc++", "-Wl,-z,max-page-size=16384", "-Wl,--build-id=sha1", "-Wl,--gc-sections",
                    str(root / "native/traceform_core.cpp"), str(root / "native/traceform_jni.cpp"), str(root / "native/periodic_spectrum.cpp"), str(root / "native/periodic_spectrum_jni.cpp"), "-o", str(library)], check=True)
    crypto_library = libraries / CRYPTO_LIBRARY
    build_crypto_library(root, args.ndk_root, crypto_library)
    benchmark = build / "traceweave-core-benchmark"
    subprocess.run([str(compiler), "-std=c++17", "-O3", "-ffp-contract=off", "-static-libstdc++",
                    str(root / "native/traceform_core.cpp"), str(root / "native/traceform_benchmark.cpp"), "-o", str(benchmark)], check=True)
    java = [*sorted((root / "android/src").rglob("*.java")), *sorted((root / CRYPTO_JNI / "java").rglob("*.java"))]
    subprocess.run(["javac", "--release", "8", "-classpath", str(args.android_jar), "-d", str(classes), *(str(path) for path in java)], check=True)
    subprocess.run([str(args.build_tools / "d8"), "--min-api", "26", "--lib", str(args.android_jar), "--output", str(dex), *(str(path) for path in sorted(classes.rglob("*.class")))], check=True)
    shutil.copy2(root / "artifacts/manifold_dynamics_v1/manifold_lattice_model.json", assets / "manifold.json")
    shutil.copy2(root / "artifacts/representation_v1/normalizer_v1.json", assets / "normalizer.json")
    parameters = json.loads((assets / "normalizer.json").read_text())
    parameters = parameters.get("normalization_parameters", parameters)
    model = DynamicalEnergyManifold.from_dict(json.loads((assets / "manifold.json").read_text()))
    binding = {"model_sha256": content_digest(model.to_dict()),
               "normalizer_sha256": content_digest(MultimodalNormalizer.from_dict(parameters).to_dict())}
    binding["model_version"] = content_digest({"manifold": binding["model_sha256"], "normalizer": binding["normalizer_sha256"]})
    (assets / "model_binding.json").write_text(json.dumps(binding))
    rng = random.Random(42)
    cases = []
    for sample in range(8):
        names = parameters["feature_names"]
        raw = [parameters["medians"].get(name, 0) + rng.uniform(-12, 12) * parameters["iqrs"].get(name, 1) for name in names]
        vector = [round(max(-10, min(10, (value - parameters["medians"].get(name, 0)) / (parameters["iqrs"].get(name, 1) if parameters["iqrs"].get(name, 1) >= 1e-6 else 1))), 5) for name, value in zip(names, raw)]
        velocity = [0.0 if sample == 0 else rng.uniform(-1, 1) for _ in names]
        energies = [model.compute_energy_distance(vector, velocity, node) for node in model.nodes]
        index = min(range(len(energies)), key=energies.__getitem__)
        cases.append({"raw": raw, "velocity": velocity, "expected_vector": vector,
                      "expected_state": model.nodes[index].state_token, "expected_distance": energies[index],
                      "expected_grid_coord": list(model.nodes[index].grid_coord)})
    (assets / "parity.json").write_text(json.dumps({"cases": cases}))
    unsigned = build / "traceweave-unsigned.apk"
    subprocess.run([str(args.build_tools / "aapt2"), "link", "-I", str(args.android_jar), "--manifest", str(manifest), "-A", str(assets), "-o", str(unsigned)], check=True)
    with zipfile.ZipFile(unsigned, "a", compression=zipfile.ZIP_DEFLATED) as archive:
        archive.write(dex / "classes.dex", "classes.dex")
        archive.write(library, "lib/arm64-v8a/libtraceweave.so")
        archive.write(crypto_library, "lib/arm64-v8a/" + CRYPTO_LIBRARY)
        if args.zk_verifier:
            archive.write(args.zk_verifier, "lib/arm64-v8a/libtraceweave_zk_verify.so")
        if args.private_participant:
            archive.write(args.private_participant, "lib/arm64-v8a/libtraceweave_private_participant.so")
    aligned = build / "traceweave-aligned.apk"
    subprocess.run([str(args.build_tools / "zipalign"), "-f", "-p", "4", str(unsigned), str(aligned)], check=True)
    apk = build / "traceweave.apk"
    sign_apk(args.build_tools, key, password, args.key_alias, aligned, apk)
    sdk_classes = build_sdk_jar(classes, build / "traceweave-sdk.jar", args.android_jar)
    sources = [Path(__file__).resolve(), manifest, root / "native/traceform_core.h", root / "native/traceform_core.cpp", root / "native/traceform_jni.cpp", root / "native/traceform_benchmark.cpp", root / "native/periodic_spectrum.h", root / "native/periodic_spectrum.cpp", root / "native/periodic_spectrum_jni.cpp", *crypto_sources(root), *java]
    report = {"apk_sha256": hashlib.sha256(apk.read_bytes()).hexdigest(), "apk_bytes": apk.stat().st_size,
              "library_bytes": library.stat().st_size,
              "crypto_library_sha256": hashlib.sha256(crypto_library.read_bytes()).hexdigest(), "crypto_library_bytes": crypto_library.stat().st_size, "abi": "arm64-v8a", "signing": "local_development_only",
              "benchmark_sha256": hashlib.sha256(benchmark.read_bytes()).hexdigest(), "benchmark_bytes": benchmark.stat().st_size,
              "source_sha256": {str(path.relative_to(root)): hashlib.sha256(path.read_bytes()).hexdigest() for path in sources},
              "model_binding": binding, "sdk_classes": sdk_classes,
              "scope": "native_canonical_vector_sdk_and_partial_sensor_adapter_not_full_python_sensorium_parity"}
    if args.zk_verifier:
        report["proof_verifier_sha256"] = hashlib.sha256(args.zk_verifier.read_bytes()).hexdigest()
    if args.private_participant:
        report["private_participant_sha256"] = hashlib.sha256(args.private_participant.read_bytes()).hexdigest()
        report["private_participant_bytes"] = args.private_participant.stat().st_size
    (build / "build_report.json").write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps({"apk": str(apk.resolve()), "apk_bytes": report["apk_bytes"]}))


if __name__ == "__main__":
    main()
