# Local device data archives

Traceweave collects raw sensor observations and derived device telemetry. Keep
these files on the computer; do not commit or push them. The archive workflow
uses a temporary HTTP endpoint bound to loopback on the phone and ADB port
forwarding over USB. It does not use Git, Wi-Fi, or a cloud service, and it
does not remove or modify the source files on the phone.

## Archive from a phone

1. Connect the phone to the computer by USB, enable USB debugging, and accept
   the computer authorization prompt.
2. In Termux on the phone, from the Traceweave checkout, run:

   ```sh
   cd ~/traceweave
   python3 scripts/export_device_archive.py
   ```

   Leave this command running. It creates a temporary archive and waits for one
   transfer. Copy the displayed one-time token for the next step. The archive
   includes the physical ledger, daily snapshots, runtime data, and local field
   telemetry. Live SQLite databases are copied through
   SQLite's backup API. Device fingerprint salts, lock files, process IDs, logs,
   temporary files, and symlinks are excluded.

3. On the computer, run the command and paste the token when prompted. The script then asks for a
   **passphrase** of at least 12 characters, twice. Use one for device data only, not the one of a
   signing backup:

   ```sh
   cd Documents/traceweave
   python3 scripts/archive_device_data.py
   ```

   If multiple USB devices are connected, select the intended phone with
   `--serial <adb-serial>`; `adb devices -l` shows the available serials.

The archive is encrypted while it arrives; the plaintext never reaches the disk of the computer.
The computer verifies every archived file against its SHA-256 digest before
keeping the encrypted archive at:

```text
local_device_archives/<device-id>/<timestamp>-<archive-id>.edgea
```

**Without the passphrase the archive cannot be read, by anyone.** There is no recovery key. Write
the passphrase down before you delete anything on the phone, and keep it apart from the archive.
The container is `TFEDGE02` with purpose `device-data` (Argon2id, AES-256-GCM); its layout is in
`scripts/edge_encrypted_archive.py`.

## Read an archive again

```sh
python3 scripts/archive_device_data.py --decrypt <archive>.edgea --output <new-file>.tar.gz
```

The script asks for the passphrase and authenticates the whole archive before it writes anything.
The output must not exist yet. It is **not encrypted**; remove it when you are done. Do this once
right after the first archive, to be sure that the passphrase you wrote down is the right one.

## Older archives

Archives made before this change are plain `.tar.gz` files, and they stay unencrypted: nothing
converts them. Find them with:

```sh
find local_device_archives -name '*.tar.gz'
```

If the source data is still on the phone, make a new archive, read it again as above, and then
delete the old file. Otherwise keep the old file on an encrypted disk (FileVault). Copies in
backups or cloud folders stay readable and need the same decision.

## Identity and retention

The device ID is a random UUID stored in the Termux home directory; the archive
does not include the phone's hardware serial. Each fresh device installation
gets a separate ID and archive directory. If copying a Termux home backup to a
new phone, remove `~/.traceweave_archive_device_id` on that new phone before its
first export so the new device starts a separate archive history. Archives are
excluded from Git along with raw sensor ledgers and per-device telemetry.

The phone keeps its source files. Its temporary compressed copy is removed
after transfer or when the 15-minute wait expires. The archive on the computer
is retained for local analysis and backup.
