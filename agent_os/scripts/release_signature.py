# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later

"""Run traceweave-release-sign for the release scripts.

A release is "verified", "not_signed" or "refused". Only the first is a success. "not_signed" can
be accepted with an explicit --allow-unsigned, and is still reported as not signed; "refused"
never can.
"""
import os
from pathlib import Path
import re
import shutil
import subprocess

ROOT = Path(__file__).resolve().parents[2]
PUBLIC_KEY = ROOT / "security/release-key.pub"
MANIFEST = "RELEASE-MANIFEST.txt"
SIGNATURE = "RELEASE-MANIFEST.sig"
TOOL = "traceweave-release-sign"
TOOL_ENV = "TRACEWEAVE_RELEASE_SIGN"


def add_arguments(parser):
    parser.add_argument("--release-sign-tool", type=Path,
                        help=f"path of {TOOL}; default: ${TOOL_ENV}, then PATH")
    parser.add_argument("--public-key", type=Path, default=PUBLIC_KEY, help="pinned release public key")
    parser.add_argument("--allow-unsigned", action="store_true",
                        help="accept a release without a signature; it is still reported as not signed")


def find_tool(path=None):
    chosen = str(path) if path else os.environ.get(TOOL_ENV) or shutil.which(TOOL)
    if not chosen or not Path(chosen).is_file():
        raise ValueError(f"{TOOL} was not found; build it with 'cargo build --release --locked --bin {TOOL}' "
                         f"in agent_os/crypto and pass --release-sign-tool")
    return chosen


def result(status, detail, key_id=None):
    return {"status": status, "detail": detail, "key_id": key_id}


def check(directory, version, commit, public_key=PUBLIC_KEY, tool=None):
    """Verify the signed manifest of a release directory against the pinned key."""
    directory, public_key = Path(directory), Path(public_key)
    if not public_key.exists():
        return result("not_signed", "no release public key is pinned")
    if not (directory / MANIFEST).exists() and not (directory / SIGNATURE).exists():
        return result("not_signed", "the release has no signed manifest")
    try:
        run = subprocess.run([find_tool(tool), "verify", "--public", str(public_key), "--dir", str(directory),
                              "--version", version, "--commit", commit],
                             stdin=subprocess.DEVNULL, capture_output=True, text=True, check=False)
    except (OSError, ValueError) as error:
        return result("refused", str(error))
    detail = (run.stdout or run.stderr).strip()
    if run.returncode == 0:
        key_id = re.search(r"key ([0-9a-f]{96})$", detail)
        if key_id is None:
            return result("refused", "unexpected output of the verifier")
        return result("verified", detail, key_id[1])
    return result("not_signed" if run.returncode == 3 else "refused", detail)


def accepted(signature, allow_unsigned):
    return signature["status"] == "verified" or (signature["status"] == "not_signed" and allow_unsigned)


def sign(directory, version, commit, key, tool=None):
    """Sign a directory. The tool reads the passphrase itself, from the terminal or standard input."""
    subprocess.run([find_tool(tool), "sign", "--key", str(key), "--dir", str(directory),
                    "--version", version, "--commit", commit], check=True)
