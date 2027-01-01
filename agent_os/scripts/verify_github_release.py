#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later

"""Compare a GitHub release with a locally packaged release directory, and verify its signature.

Every local file, including SHA256SUMS and the signed manifest, must be on the release page with
the same digest. The signed manifest must be for this tag and for the commit the tag points to.
"""
import argparse
import hashlib
import json
import pathlib
import subprocess
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import release_signature  # noqa: E402


def parse_sums(path):
    sums = {}
    for line in pathlib.Path(path).read_text().splitlines():
        parts = line.split()
        if len(parts) == 2:
            sums[parts[1]] = parts[0]
    return sums


# Files that cannot be listed in SHA256SUMS: itself, and what is written after it.
NOT_IN_SUMS = {"SHA256SUMS", release_signature.MANIFEST, release_signature.SIGNATURE}


def local_digests(directory):
    """Digest of every local file, read from the files. SHA256SUMS must agree with them."""
    directory = pathlib.Path(directory)
    digests = {path.name: hashlib.sha256(path.read_bytes()).hexdigest() for path in directory.iterdir()}
    listed = {name: digest for name, digest in digests.items() if name not in NOT_IN_SUMS}
    if parse_sums(directory / "SHA256SUMS") != listed:
        raise ValueError("the local SHA256SUMS does not match the local files")
    return digests


def tag_commit(tag):
    result = subprocess.run(["git", "rev-parse", "--verify", "--end-of-options", tag + "^{commit}"],
                            cwd=release_signature.ROOT, capture_output=True, text=True, check=False)
    if result.returncode != 0:
        raise ValueError("the tag %s is not in this repository; fetch it first" % tag)
    return result.stdout.strip()


def check_signature(report, signature, allow_unsigned):
    report["signature"] = signature
    if not release_signature.accepted(signature, allow_unsigned):
        report["ok"] = False
    return report


def compare(local_sums, remote_assets):
    """remote_assets: list of {"name": str, "digest": "sha256:..."}."""
    remote = {}
    for asset in remote_assets:
        digest = asset.get("digest") or ""
        remote[asset["name"]] = digest.split(":", 1)[1] if digest.startswith("sha256:") else None
    missing = sorted(name for name in local_sums if name not in remote)
    mismatched = sorted(name for name, digest in local_sums.items()
                        if remote.get(name) is not None and remote[name] != digest)
    unknown_digest = sorted(name for name in local_sums if remote.get(name) is None)
    extra = sorted(name for name in remote
                   if name not in local_sums)
    return {"missing": missing, "mismatched": mismatched,
            "unknown_digest": unknown_digest, "extra": extra,
            # An extra asset is a failure: someone can add a second APK to a release and the
            # old check would still call it verified.
            "ok": not missing and not mismatched and not unknown_digest and not extra}


def check_identity(report, tag, payload, notes_path):
    """The tag must match and the release body must start with the packaged notes."""
    problems = []
    if payload.get("tagName") != tag:
        problems.append("tag mismatch: %s" % payload.get("tagName"))
    if payload.get("isDraft"):
        problems.append("release is still a draft")
    if notes_path and pathlib.Path(notes_path).is_file():
        notes = pathlib.Path(notes_path).read_text().strip()
        body = (payload.get("body") or "").strip()
        if "（未填写）" in notes:
            # The v0.1.0 asset shipped with a placeholder; its body was corrected afterwards,
            # so an exact comparison is impossible and is recorded instead of failed.
            report["legacy_placeholder_notes"] = True
        # Published releases may append the development-key side-load notice after the
        # packaged notes; the body must still start with the packaged text verbatim.
        elif not body.startswith(notes.rstrip()):
            problems.append("release body differs from RELEASE_NOTES.md")
    report["identity_problems"] = problems
    if problems:
        report["ok"] = False
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tag", required=True)
    parser.add_argument("--release-dir", required=True)
    parser.add_argument("--gh", default="gh")
    parser.add_argument("--output")
    release_signature.add_arguments(parser)
    args = parser.parse_args()

    try:
        digests = local_digests(args.release_dir)
        commit = tag_commit(args.tag)
        build = json.loads((pathlib.Path(args.release_dir) / "build_report.json").read_text())
        if build.get("git_commit") != commit:
            raise ValueError("the tag does not point to the commit the APK was built from")
    except (OSError, ValueError) as error:
        print(error, file=sys.stderr)
        sys.exit(2)
    result = subprocess.run([args.gh, "release", "view", args.tag,
                            "--json", "assets,isDraft,tagName,body"],
                            capture_output=True, text=True, check=False)
    if result.returncode != 0:
        print(result.stderr.strip(), file=sys.stderr)
        sys.exit(2)
    payload = json.loads(result.stdout)
    report = compare(digests, payload["assets"])
    report["tag"] = payload.get("tagName")
    report["draft"] = payload.get("isDraft")
    notes = pathlib.Path(args.release_dir) / "RELEASE_NOTES.md"
    check_identity(report, args.tag, payload, notes if notes.is_file() else None)
    check_signature(report, release_signature.check(args.release_dir, args.tag.removeprefix("v"), commit,
                                                    args.public_key, args.release_sign_tool), args.allow_unsigned)
    if args.output:
        pathlib.Path(args.output).write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps({k: report[k] for k in ("ok", "missing", "mismatched", "extra", "draft",
        "identity_problems", "signature")}, ensure_ascii=False))
    sys.exit(0 if report["ok"] else 1)


if __name__ == "__main__":
    main()
