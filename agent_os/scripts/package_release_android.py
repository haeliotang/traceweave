#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later

"""Assemble a GitHub Release directory from a preflight output, and sign it.

The APK must be the one the preflight built and verified. Without --sign-key the release is not
signed, and packaging fails unless --allow-unsigned says that this is intended.
"""
import argparse
import hashlib
import json
import pathlib
import shutil
import subprocess
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import release_signature  # noqa: E402


PLACEHOLDER = "- （未填写）"  # written by release_notes_android.py


def sha256(path):
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def check_binding(source, version):
    """Tie the APK to the preflight that tested it. Returns the commit it was built from."""
    preflight = json.loads((source / "preflight.json").read_text())
    if not preflight.get("ok"):
        raise ValueError("preflight did not pass; refusing to package")
    if any(str(item).startswith("host_tests") for item in preflight.get("skipped", [])):
        raise ValueError("the preflight skipped the host tests; refusing to package")
    build = json.loads((source / "build_report.json").read_text())
    verification = json.loads((source / "release_verification.json").read_text())
    # A release built from a dirty tree cannot be reproduced from the tag it will point at.
    if build.get("git_dirty") is not False:
        raise ValueError("the APK was built from a dirty working tree; commit first, then rebuild")
    if not build.get("git_commit") or preflight.get("git_commit") != build["git_commit"]:
        raise ValueError("the build report and the preflight do not name the same git commit")
    actual = sha256(source / "agent-os.apk")
    for name, record in (("preflight", preflight), ("build report", build), ("release verification", verification)):
        if record.get("apk_sha256") != actual:
            raise ValueError(f"the APK is not the one recorded in the {name}; run the preflight again")
    for name, record in (("build report", build), ("release verification", verification)):
        if record.get("version") != version:
            raise ValueError(f"--version is {version}, but the {name} says {record.get('version')}")
    return build["git_commit"]


def release_notes(source, commit, changes_from, limit):
    """The notes of the preflight, with the change list filled in. No placeholder may remain."""
    text = (source / "release_notes.md").read_text(encoding="utf-8")
    if changes_from:
        log = subprocess.run(["git", "log", "--format=%s", f"--max-count={limit}", "--end-of-options",
                              f"{changes_from}..{commit}"], cwd=release_signature.ROOT,
                             capture_output=True, text=True, check=False)
        if log.returncode != 0:
            raise ValueError(f"--changes-from {changes_from}: {log.stderr.strip()}")
        text = text.replace(PLACEHOLDER, "\n".join(f"- {line}" for line in log.stdout.splitlines()) or PLACEHOLDER)
    if PLACEHOLDER in text:
        raise ValueError("release notes still contain the placeholder; pass --changes-from an earlier ref, or edit them")
    return text


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--preflight-dir", required=True, help="Directory produced by release_preflight_android.py")
    parser.add_argument("--output-dir", required=True)
    parser.add_argument("--version", required=True, help="Release version, e.g. 0.6.14")
    parser.add_argument("--changes-from", help="Git ref; commits after it become the change list")
    parser.add_argument("--changes-limit", type=int, default=40)
    parser.add_argument("--sign-key", type=pathlib.Path, help="sealed release key made by traceweave-release-sign")
    release_signature.add_arguments(parser)
    args = parser.parse_args()

    source = pathlib.Path(args.preflight_dir)
    target = pathlib.Path(args.output_dir)
    try:
        commit = check_binding(source, args.version)
        if args.sign_key:
            release_signature.find_tool(args.release_sign_tool)
            if not args.public_key.is_file():
                raise ValueError("no release public key is pinned, so nobody could verify the signature")
        elif not args.allow_unsigned:
            raise ValueError("NOT SIGNED: pass --sign-key, or --allow-unsigned to publish without a signature")
        # Every file in the directory is signed, so nothing may be left over from another run.
        if target.exists() and any(target.iterdir()):
            raise ValueError("the output directory is not empty")
        notes = release_notes(source, commit, args.changes_from, args.changes_limit)
    except (ValueError, OSError) as error:
        print(error, file=sys.stderr)
        sys.exit(2)
    target.mkdir(parents=True, exist_ok=True)

    shutil.copy2(source / "agent-os.apk", target / f"traceweave-{args.version}.apk")
    for name in ("build_report.json", "release_verification.json"):
        shutil.copy2(source / name, target / name)
    (target / "RELEASE_NOTES.md").write_text(notes, encoding="utf-8")

    entries = [f"{sha256(path)}  {path.name}" for path in sorted(target.iterdir())]
    (target / "SHA256SUMS").write_text("\n".join(entries) + "\n")

    # The signed manifest covers every file, including SHA256SUMS.
    if args.sign_key:
        try:
            release_signature.sign(target, args.version, commit, args.sign_key, args.release_sign_tool)
        except (subprocess.CalledProcessError, OSError, ValueError):
            print("signing failed; this directory is not a release", file=sys.stderr)
            sys.exit(2)
    signature = release_signature.check(target, args.version, commit, args.public_key, args.release_sign_tool)
    # A key was given, so "not signed" is a failure here whatever --allow-unsigned says.
    ok = release_signature.accepted(signature, args.allow_unsigned and not args.sign_key)
    print(json.dumps({"release_dir": str(target), "ok": ok, "signature": signature,
                      "files": sorted(path.name for path in target.iterdir())}))
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
