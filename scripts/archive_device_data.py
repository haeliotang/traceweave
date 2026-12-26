#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later

"""Fetch a Termux device archive over an authorized USB ADB connection.

The archive is encrypted while it arrives, with a passphrase that is used for device data only;
the plaintext never reaches the disk. To read an archive again:

    python3 scripts/archive_device_data.py --decrypt ARCHIVE.edgea --output ARCHIVE.tar.gz
"""

from __future__ import annotations

import argparse
import datetime
import getpass
import hashlib
import hmac
import io
import json
import os
from pathlib import Path, PurePosixPath
import re
import shutil
import socket
import subprocess
import sys
import tarfile
import urllib.error
import urllib.request
import uuid

from cryptography.exceptions import InvalidTag

sys.path.insert(0, str(Path(__file__).resolve().parent))
import edge_encrypted_archive as container
from export_device_archive import DEVICE_PORT, MAC_HEADER, archive_mac, request_path

PROJECT_ROOT = Path(__file__).resolve().parent.parent
ARCHIVE_ROOT = PROJECT_ROOT / "local_device_archives"
MAX_ARCHIVE_BYTES = 30 * 1024**3
MAX_UNPACKED_BYTES = 50 * 1024**3
MAX_FILE_BYTES = 25 * 1024**3
MAX_FILES = 100_000
MAX_MANIFEST_BYTES = 16 * 1024**2
CHUNK_SIZE = 1024 * 1024


def adb_devices(adb_path: str) -> list[tuple[str, str, bool]]:
    result = subprocess.run(
        [adb_path, "devices", "-l"], capture_output=True, text=True, check=True, timeout=15
    )
    devices = []
    for line in result.stdout.splitlines()[1:]:
        fields = line.split()
        if len(fields) >= 2:
            devices.append((fields[0], fields[1], any(field.startswith("usb:") for field in fields[2:])))
    return devices


def select_usb_device(adb_path: str, requested_serial: str | None) -> str:
    devices = adb_devices(adb_path)
    usb_devices = [serial for serial, state, is_usb in devices if state == "device" and is_usb]
    if requested_serial:
        selected = next((item for item in devices if item[0] == requested_serial), None)
        if selected is None or selected[1] != "device":
            raise RuntimeError(f"ADB device is not ready: {requested_serial}")
        if not selected[2]:
            raise RuntimeError("Only USB-connected devices are supported for local data archiving.")
        return requested_serial
    if len(usb_devices) == 1:
        return usb_devices[0]
    if not usb_devices:
        raise RuntimeError("No authorized USB ADB device found. Connect the phone by USB and authorize this computer.")
    raise RuntimeError("More than one USB ADB device is connected; select one with --serial.")


def free_local_port() -> int:
    with socket.socket() as server:
        server.bind(("127.0.0.1", 0))
        return server.getsockname()[1]


class AuthenticatedReader:
    """Reads the transfer, counts it against the limit, and computes its authentication code."""

    def __init__(self, source, token: str):
        self.source = source
        self.code = archive_mac(token)
        self.total = 0

    def read(self, size: int) -> bytes:
        chunk = self.source.read(size)
        self.total += len(chunk)
        if self.total > MAX_ARCHIVE_BYTES:
            raise RuntimeError("Device archive exceeds the 30 GiB transfer limit.")
        self.code.update(chunk)
        return chunk


def receive_archive(url: str, transfer_token: str, passphrase: str, output) -> None:
    """Encrypt the transfer into `output`. Raises if it is not what the phone authenticated."""
    request = urllib.request.Request(url + request_path(transfer_token), headers={"Accept": "application/gzip"})
    # A proxy from the environment must not see this request.
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    with opener.open(request, timeout=300) as response:
        content_length = response.headers.get("Content-Length")
        if content_length and int(content_length) > MAX_ARCHIVE_BYTES:
            raise RuntimeError("Device archive exceeds the 30 GiB transfer limit.")
        expected = response.headers.get(MAC_HEADER) or ""
        reader = AuthenticatedReader(response, transfer_token)
        container.encrypt_stream(reader, output, passphrase, container.DEVICE_DATA)
    if not hmac.compare_digest(reader.code.hexdigest().encode(), expected.encode()):
        raise ValueError("The archive was not authenticated by the phone; update the exporter or try again.")
    output.flush()
    os.fsync(output.fileno())


def download_archive(adb_path: str, serial: str, transfer_token: str, passphrase: str, output) -> None:
    local_port = free_local_port()
    subprocess.run(
        [adb_path, "-s", serial, "forward", f"tcp:{local_port}", f"tcp:{DEVICE_PORT}"],
        capture_output=True,
        text=True,
        check=True,
        timeout=15,
    )
    try:
        receive_archive(f"http://127.0.0.1:{local_port}", transfer_token, passphrase, output)
    finally:
        subprocess.run(
            [adb_path, "-s", serial, "forward", "--remove", f"tcp:{local_port}"],
            capture_output=True,
            text=True,
            check=False,
            timeout=15,
        )


def checked_archive_path(name: str) -> PurePosixPath:
    if not isinstance(name, str):
        raise ValueError("Archive paths must be strings.")
    path = PurePosixPath(name)
    if (
        not name
        or "\\" in name
        or path.is_absolute()
        or path.as_posix() != name
        or any(part in {"", ".", ".."} for part in path.parts)
    ):
        raise ValueError(f"Unsafe archive path: {name!r}")
    return path


def parse_uuid(value, field: str) -> str:
    try:
        return str(uuid.UUID(value))
    except (ValueError, TypeError, AttributeError) as error:
        raise ValueError(f"Invalid {field} in archive manifest.") from error


def validate_archive(source) -> dict:
    """Check a tar.gz stream against its own manifest, in one pass and without writing anything."""
    with tarfile.open(fileobj=source, mode="r|gz") as archive:
        actual = {}
        manifest_bytes = None
        expanded_size = 0
        for member in archive:
            checked_archive_path(member.name)
            if member.name in actual or (member.name == "manifest.json" and manifest_bytes is not None):
                raise ValueError(f"Duplicate archive entry: {member.name}")
            if len(actual) >= MAX_FILES + 1:
                raise ValueError("Archive contains too many files.")
            if not member.isfile() or member.size < 0 or member.size > MAX_FILE_BYTES:
                raise ValueError(f"Unsupported archive entry: {member.name}")
            expanded_size += member.size
            if expanded_size > MAX_UNPACKED_BYTES:
                raise ValueError("Unpacked archive exceeds the 50 GiB verification limit.")
            member_file = archive.extractfile(member)
            if member.name == "manifest.json":
                if member.size > MAX_MANIFEST_BYTES:
                    raise ValueError("Archive manifest is too large.")
                manifest_bytes = member_file.read()
                continue
            digest = hashlib.sha256()
            size = 0
            while chunk := member_file.read(CHUNK_SIZE):
                size += len(chunk)
                digest.update(chunk)
            actual[member.name] = (size, digest.hexdigest())
        if manifest_bytes is None:
            raise ValueError("Archive manifest is missing.")
        manifest = json.loads(manifest_bytes.decode("utf-8"))
        if not isinstance(manifest, dict):
            raise ValueError("Archive manifest must be a JSON object.")

        if manifest.get("format_version") != 1:
            raise ValueError("Unsupported device archive format.")
        device_id = parse_uuid(manifest.get("device_id"), "device_id")
        archive_id = parse_uuid(manifest.get("archive_id"), "archive_id")
        declared_files = manifest.get("files")
        if not isinstance(declared_files, list) or len(declared_files) > MAX_FILES:
            raise ValueError("Invalid archive file list.")
        declared_by_name = {}
        declared_total = 0
        for item in declared_files:
            if not isinstance(item, dict):
                raise ValueError("Invalid file record in archive manifest.")
            name = item.get("path")
            checked_archive_path(name)
            size = item.get("size")
            digest = item.get("sha256")
            if isinstance(size, bool) or not isinstance(size, int) or size < 0 or size > MAX_FILE_BYTES:
                raise ValueError(f"Invalid file size in manifest: {name}")
            if not isinstance(digest, str) or not re.fullmatch(r"[0-9a-f]{64}", digest):
                raise ValueError(f"Invalid SHA-256 in manifest: {name}")
            if name in declared_by_name or name == "manifest.json":
                raise ValueError(f"Duplicate or reserved manifest path: {name}")
            declared_by_name[name] = (size, digest)
            declared_total += size

        if set(actual) != set(declared_by_name):
            raise ValueError("Archive entries do not match the manifest.")
        if manifest.get("file_count") != len(declared_files) or manifest.get("total_bytes") != declared_total:
            raise ValueError("Archive totals do not match the manifest.")

        for name, declared in declared_by_name.items():
            if actual[name] != declared:
                raise ValueError(f"Archive file verification failed: {name}")

        timestamp = manifest.get("created_at_utc")
        if not isinstance(timestamp, str):
            raise ValueError("Archive timestamp is missing.")
        parsed_time = datetime.datetime.fromisoformat(timestamp.replace("Z", "+00:00"))
        safe_timestamp = parsed_time.astimezone(datetime.timezone.utc).strftime("%Y%m%dT%H%M%SZ")
        model = manifest.get("device_model")
        if not isinstance(model, str) or len(model) > 128:
            raise ValueError("Invalid device model in manifest.")

    return {"device_id": device_id, "archive_id": archive_id, "timestamp": safe_timestamp, "manifest": manifest}


def validate_encrypted(encrypted, passphrase: str) -> dict:
    plaintext = io.BufferedReader(container.VerifiedPlaintext(encrypted, passphrase, container.DEVICE_DATA))
    verified = validate_archive(plaintext)
    while plaintext.read(CHUNK_SIZE):
        pass
    if not plaintext.raw.finished:
        raise ValueError("The encrypted archive was not read to its end.")
    return verified


def decrypt_archive(archive_path: Path, output_path: Path, passphrase: str) -> None:
    """Write the plaintext to a new private file. The archive is authenticated before the first byte."""
    with archive_path.open("rb") as encrypted:
        plaintext = container.VerifiedPlaintext(encrypted, passphrase, container.DEVICE_DATA)
        output = container.create_private(output_path)
        try:
            with output:
                shutil.copyfileobj(io.BufferedReader(plaintext), output, CHUNK_SIZE)
            if not plaintext.finished:
                raise ValueError("The encrypted archive was not read to its end.")
        except BaseException:
            output_path.unlink()
            raise


def new_passphrase() -> str:
    passphrase = getpass.getpass("Passphrase for device data archives (not the one of a signing backup): ")
    if len(passphrase) < container.MIN_PASSPHRASE_CHARS:
        raise ValueError("Use a passphrase of at least 12 characters.")
    if getpass.getpass("Repeat the passphrase: ") != passphrase:
        raise ValueError("The passphrases differ.")
    return passphrase


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--serial", help="ADB serial when multiple USB devices are connected")
    parser.add_argument("--decrypt", type=Path, metavar="ARCHIVE", help="read an encrypted archive again")
    parser.add_argument("--output", type=Path, help="new file for --decrypt")
    args = parser.parse_args()
    if bool(args.decrypt) != bool(args.output):
        parser.error("--decrypt and --output go together")

    temporary_path = None
    try:
        if args.decrypt:
            decrypt_archive(args.decrypt, args.output, getpass.getpass("Passphrase of the archive: "))
            print(f"Decrypted to {args.output}. This file is not encrypted; remove it when you are done.")
            return 0
        adb_path = shutil.which("adb")
        if not adb_path:
            raise RuntimeError("Android platform-tools (adb) are required on this computer.")
        serial = select_usb_device(adb_path, args.serial)
        transfer_token = getpass.getpass("One-time token shown in Termux: ").strip()
        if not transfer_token:
            raise RuntimeError("A one-time token is required.")
        passphrase = new_passphrase()
        ARCHIVE_ROOT.mkdir(mode=0o700, parents=True, exist_ok=True)
        os.chmod(ARCHIVE_ROOT, 0o700)
        incoming = ARCHIVE_ROOT / f".incoming-{uuid.uuid4()}.edgea"
        with container.create_private(incoming) as temporary:
            temporary_path = incoming
            print("Receiving the one-time archive over USB ADB; the phone's source files will remain in place.")
            download_archive(adb_path, serial, transfer_token, passphrase, temporary)
            verified = validate_encrypted(temporary, passphrase)
        device_dir = ARCHIVE_ROOT / verified["device_id"]
        device_dir.mkdir(mode=0o700, parents=True, exist_ok=True)
        os.chmod(device_dir, 0o700)
        filename = f"{verified['timestamp']}-{verified['archive_id']}.edgea"
        destination = device_dir / filename
        if destination.exists():
            raise RuntimeError(f"This archive is already present: {destination}")
        temporary_path.replace(destination)
        temporary_path = None
        print(f"Verified {verified['manifest']['file_count']} files from {verified['manifest']['device_model']}.")
        print(f"Encrypted local archive: {destination}")
        print("Without the passphrase it cannot be read again. It remains local and is excluded from Git.")
        return 0
    except InvalidTag:
        print("Device archive failed: the encrypted file does not authenticate")
        return 1
    except (OSError, RuntimeError, subprocess.SubprocessError, urllib.error.URLError,
            tarfile.TarError, ValueError, json.JSONDecodeError) as error:
        print(f"Device archive failed: {error}")
        return 1
    finally:
        if temporary_path is not None:
            temporary_path.unlink(missing_ok=True)


if __name__ == "__main__":
    raise SystemExit(main())
