#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
# SPDX-License-Identifier: AGPL-3.0-or-later

"""Encrypted container for local archives. Never talks to a key store or to ADB.

    "TFEDGE02" | suite u16 | kdf profile u8 | purpose length u8 | purpose
               | salt 32 | check 32 | nonce 12 | ciphertext | tag 16

Everything before the ciphertext is authenticated with it. The suite numbers are those of
security/crypto-policy.json. The key of one archive is derived from the secret, a random salt and
the purpose, so a secret used for sensor data does not open a signing backup made with the same
secret. `check` commits the archive to one secret and tells a wrong secret from a damaged file.

TFEDGE01 (magic, nonce, no purpose) can still be read, but only where the caller asks for it with
legacy=True. Nothing writes it. `migrate` copies such an archive into the current format:

    python3 scripts/edge_encrypted_archive.py migrate --input OLD --output NEW --purpose signing-keys
"""
import argparse
import getpass
import hashlib
import hmac
import io
import os
import pathlib
from pathlib import PurePosixPath
import struct
import sys
import tarfile
from cryptography.exceptions import InvalidTag
from cryptography.hazmat.primitives import hashes
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes
from cryptography.hazmat.primitives.kdf.argon2 import Argon2id
from cryptography.hazmat.primitives.kdf.hkdf import HKDF

MAGIC = b'TFEDGE02'
LEGACY_MAGIC = b'TFEDGE01'
SUITE_PASSPHRASE = 0x0201
SUITE_KEY = 0x0202
# Profile 1 is the only passphrase profile: 64 MiB, 3 passes, 4 lanes. A file names the profile
# and never the costs, so a crafted file cannot ask for weak or unbounded work.
KDF_NONE = 0
KDF_INTERACTIVE = 1
SIGNING_KEYS = 'signing-keys'
DEVICE_DATA = 'device-data'
EDGE_DATA = 'edge-data'
PURPOSES = (SIGNING_KEYS, DEVICE_DATA, EDGE_DATA)
SALT_BYTES = 32
CHECK_BYTES = 32
NONCE_BYTES = 12
TAG_BYTES = 16
CHUNK = 1024 * 1024
MIN_PASSPHRASE_CHARS = 12
# AES-GCM allows a little under 64 GiB for one nonce.
MAX_PLAINTEXT = 60 * 1024**3


class WrongSecret(ValueError):
    """The secret is not the one this archive was made with."""


def _derive(secret, suite, profile, salt, purpose):
    """Return (content key, check value). `secret` is 32 random bytes or a passphrase string."""
    if suite == SUITE_KEY and profile == KDF_NONE:
        if not isinstance(secret, (bytes, bytearray)) or len(secret) != 32:
            raise ValueError('This archive needs a 256-bit key')
        strong = bytes(secret)
    elif suite == SUITE_PASSPHRASE and profile == KDF_INTERACTIVE:
        if not isinstance(secret, str):
            raise ValueError('This archive needs a passphrase')
        strong = Argon2id(salt=salt, length=32, iterations=3, lanes=4, memory_cost=64 * 1024).derive(secret.encode())
    else:
        raise ValueError('Unsupported suite or key derivation profile')

    def expand(label):
        info = struct.pack('>I', len(label)) + label.encode() + purpose.encode()
        return HKDF(algorithm=hashes.SHA384(), length=32, salt=salt, info=info).derive(strong)
    return expand('traceweave/archive/content/v2'), expand('traceweave/archive/check/v2')


def _require_purpose(purpose):
    if purpose not in PURPOSES:
        raise ValueError('Unknown archive purpose')


def encrypt_stream(source, destination, secret, purpose):
    _require_purpose(purpose)
    if isinstance(secret, str):
        if len(secret) < MIN_PASSPHRASE_CHARS:
            raise ValueError('Use a passphrase of at least 12 characters')
        suite, profile = SUITE_PASSPHRASE, KDF_INTERACTIVE
    else:
        suite, profile = SUITE_KEY, KDF_NONE
    salt, nonce = os.urandom(SALT_BYTES), os.urandom(NONCE_BYTES)
    key, check = _derive(secret, suite, profile, salt, purpose)
    label = purpose.encode()
    header = MAGIC + struct.pack('>HBB', suite, profile, len(label)) + label + salt + check + nonce
    encryptor = Cipher(algorithms.AES(key), modes.GCM(nonce)).encryptor()
    encryptor.authenticate_additional_data(header)
    destination.write(header)
    digest = hashlib.sha256()
    length = 0
    while chunk := source.read(CHUNK):
        length += len(chunk)
        if length > MAX_PLAINTEXT:
            raise ValueError('Archive content is too large')
        digest.update(chunk)
        destination.write(encryptor.update(chunk))
    destination.write(encryptor.finalize())
    destination.write(encryptor.tag)
    return length, digest.hexdigest()


def is_legacy(source):
    source.seek(0)
    return source.read(len(LEGACY_MAGIC)) == LEGACY_MAGIC


def _read(source, count):
    data = source.read(count)
    if len(data) != count:
        raise ValueError('Archive is incomplete')
    return data


def _open(source, secret, purpose, legacy):
    """Check the header and return (decryptor, ciphertext length), with source at the ciphertext."""
    _require_purpose(purpose)
    source.seek(0, os.SEEK_END)
    size = source.tell()
    source.seek(0)
    magic = _read(source, len(MAGIC))
    if magic == LEGACY_MAGIC:
        if not legacy:
            raise ValueError('This is an old TFEDGE01 archive; ask for the legacy container explicitly, or migrate it')
        if not isinstance(secret, (bytes, bytearray)) or len(secret) != 32:
            raise ValueError('Expected a 256-bit archive key')
        nonce = _read(source, NONCE_BYTES)
        key, header = bytes(secret), magic + nonce
    elif magic == MAGIC:
        if legacy:
            raise ValueError('This is not a legacy archive')
        fixed = _read(source, 4)
        suite, profile, length = struct.unpack('>HBB', fixed)
        label = _read(source, length)
        if label != purpose.encode():
            raise ValueError('This archive was made for another purpose')
        salt, check, nonce = _read(source, SALT_BYTES), _read(source, CHECK_BYTES), _read(source, NONCE_BYTES)
        key, expected = _derive(secret, suite, profile, salt, purpose)
        if not hmac.compare_digest(check, expected):
            raise WrongSecret('Wrong archive key or passphrase')
        header = magic + fixed + label + salt + check + nonce
    else:
        raise ValueError('Unsupported archive format')
    remaining = size - len(header) - TAG_BYTES
    if remaining < 0:
        raise ValueError('Archive is incomplete')
    source.seek(-TAG_BYTES, os.SEEK_END)
    tag = _read(source, TAG_BYTES)
    source.seek(len(header))
    decryptor = Cipher(algorithms.AES(key), modes.GCM(nonce, tag)).decryptor()
    decryptor.authenticate_additional_data(header)
    return decryptor, remaining


def verify_archive(source, secret, purpose, legacy=False):
    """Authenticate and hash plaintext in memory; never output plaintext or write it to disk."""
    decryptor, remaining = _open(source, secret, purpose, legacy)
    digest = hashlib.sha256()
    length = 0
    while remaining:
        chunk = source.read(min(CHUNK, remaining))
        if not chunk:
            raise ValueError('Archive is incomplete')
        remaining -= len(chunk)
        plaintext = decryptor.update(chunk)
        length += len(plaintext)
        digest.update(plaintext)
    plaintext = decryptor.finalize()
    length += len(plaintext)
    digest.update(plaintext)
    return length, digest.hexdigest()


class VerifiedPlaintext(io.RawIOBase):
    """Authenticate once before yielding bytes; authenticate again when fully consumed."""
    def __init__(self, source, secret, purpose, legacy=False):
        super().__init__()
        self.expected = verify_archive(source, secret, purpose, legacy)
        self.decryptor, self.remaining = _open(source, secret, purpose, legacy)
        self.source = source
        self.digest = hashlib.sha256()
        self.count = 0
        self.finished = False

    def readable(self):
        return True

    def readinto(self, buffer):
        if not buffer:
            return 0
        if not self.remaining:
            if not self.finished:
                tail = self.decryptor.finalize()
                if tail or (self.count, self.digest.hexdigest()) != self.expected:
                    raise ValueError('Archive changed during recovery')
                self.finished = True
            return 0
        chunk = self.source.read(min(len(buffer), self.remaining))
        if not chunk:
            raise ValueError('Archive is incomplete')
        self.remaining -= len(chunk)
        plain = self.decryptor.update(chunk)
        buffer[:len(plain)] = plain
        self.digest.update(plain)
        self.count += len(plain)
        return len(plain)


def inspect_recovery_archive(source, secret, purpose=EDGE_DATA, legacy=False):
    """Return an in-memory file manifest after authenticated, bounded structural inspection."""
    plaintext = io.BufferedReader(VerifiedPlaintext(source, secret, purpose, legacy))
    seen, files, directories, manifest = set(), set(), set(), {}
    total = 0
    with tarfile.open(fileobj=plaintext, mode='r|') as archive:
        for member in archive:
            name = member.name.removeprefix('./').rstrip('/')
            path = PurePosixPath(name)
            if (not name or not path.parts or name.startswith('/') or '\\' in name or str(path) != name
                    or any(part in ('', '.', '..') for part in path.parts)
                    or path.parts[0] not in ('databases', 'files', 'shared_prefs')
                    or any(ord(char) < 32 for char in name)):
                raise ValueError('Unsafe archive path')
            if name in seen or len(seen) >= 100_000:
                raise ValueError('Duplicate or excessive archive entries')
            seen.add(name)
            parents = [str(parent) for parent in path.parents if str(parent) != '.']
            if any(parent in files for parent in parents):
                raise ValueError('A file is an ancestor of another entry')
            directories.update(parents)
            if member.isdir():
                if name in files:
                    raise ValueError('Archive entry has conflicting types')
                directories.add(name)
                continue
            if not member.isfile() or name in directories or member.size < 0 or member.size > 25 * 1024**3:
                raise ValueError('Unsupported archive entry')
            total += member.size
            if total > 50 * 1024**3:
                raise ValueError('Archive exceeds the expanded size limit')
            files.add(name)
            digest = hashlib.sha256()
            count = 0
            data = archive.extractfile(member)
            while chunk := data.read(CHUNK):
                digest.update(chunk)
                count += len(chunk)
            if count != member.size:
                raise ValueError('Archive entry is incomplete')
            manifest[name] = {'size': count, 'sha256': digest.hexdigest()}
    while plaintext.read(CHUNK):
        pass
    if not plaintext.raw.finished or 'databases/edge.sqlite' not in files:
        raise ValueError('Archive authentication or required database is missing')
    return manifest


def create_private(path):
    """Open a new file that only its owner can read. An existing file is never replaced."""
    return os.fdopen(os.open(path, os.O_RDWR | os.O_CREAT | os.O_EXCL, 0o600), 'w+b')


def migrate(old, new_path, old_key, new_secret, purpose):
    """Copy a TFEDGE01 archive into the current format. The old file is only read."""
    if isinstance(new_secret, (bytes, bytearray)) and hmac.compare_digest(bytes(new_secret), bytes(old_key)):
        raise ValueError('Use a new key: the old one may also open archives of another purpose')
    plaintext = VerifiedPlaintext(old, old_key, purpose, legacy=True)
    output = create_private(new_path)
    try:
        with output:
            written = encrypt_stream(io.BufferedReader(plaintext), output, new_secret, purpose)
            output.flush()
            os.fsync(output.fileno())
            if not plaintext.finished or verify_archive(output, new_secret, purpose) != plaintext.expected:
                raise ValueError('The new archive does not match the old one')
    except BaseException:
        os.unlink(new_path)
        raise
    return written


def read_secret(prompt):
    """From the terminal without echo, or one line of standard input. Never an argument."""
    text = getpass.getpass(prompt + ': ') if sys.stdin.isatty() else sys.stdin.readline().rstrip('\n')
    if not text:
        raise ValueError('No secret was given')
    return text


def parse_key(text):
    try:
        key = bytes.fromhex(text)
    except ValueError:
        key = b''
    if len(key) != 32:
        raise ValueError('An archive key is 64 hex characters')
    return key


def main():
    parser = argparse.ArgumentParser(description='Copy an old TFEDGE01 archive into the current format.')
    commands = parser.add_subparsers(dest='command', required=True)
    command = commands.add_parser('migrate', help='reads the old key, then the new key (64 hex characters each)')
    command.add_argument('--input', type=pathlib.Path, required=True)
    command.add_argument('--output', type=pathlib.Path, required=True)
    command.add_argument('--purpose', choices=PURPOSES, required=True)
    args = parser.parse_args()
    try:
        old_key = parse_key(read_secret('Key of the old archive'))
        new_key = parse_key(read_secret('New key, for this purpose only'))
        with args.input.open('rb') as old:
            length, digest = migrate(old, args.output, old_key, new_key, args.purpose)
    except InvalidTag:
        raise SystemExit('Migration failed: the old archive does not authenticate with this key')
    except (OSError, ValueError) as error:
        raise SystemExit('Migration failed: ' + str(error))
    print('%d bytes copied and verified, content sha256 %s; the old archive was not changed' % (length, digest))


if __name__ == '__main__':
    main()
