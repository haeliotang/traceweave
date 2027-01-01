// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! File writes that are private and all-or-nothing, and the lock that makes updates one at a time.

use super::NodeResult;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use traceweave_crypto::encoding::hex;

/// Create a file that did not exist, readable by the owner alone.
fn create_private(path: &Path) -> io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

fn parent(path: &Path) -> &Path {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    }
}

fn sync_dir(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    fs::File::open(path)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

/// A complete, synced temporary file next to its destination. Dropping it removes it.
pub struct Staged {
    temp: PathBuf,
    path: PathBuf,
}

impl Staged {
    pub fn new(path: &Path, bytes: &[u8]) -> io::Result<Self> {
        let name = path.file_name().ok_or_else(|| io::Error::other("not a file name"))?.to_string_lossy();
        let tag = traceweave_crypto::random::bytes::<8>().map_err(io::Error::other)?;
        let staged = Self {
            temp: parent(path).join(format!("{}{}", temp_prefix(&name), hex(&tag))),
            path: path.to_path_buf(),
        };
        let mut file = create_private(&staged.temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(staged)
    }

    /// Replace the destination.
    pub fn commit(self) -> io::Result<()> {
        fs::rename(&self.temp, &self.path)?;
        sync_dir(parent(&self.path))
    }

    /// Put the file in place only if nothing is there yet.
    pub fn commit_new(self) -> io::Result<()> {
        fs::hard_link(&self.temp, &self.path)?;
        sync_dir(parent(&self.path))
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.temp);
    }
}

fn temp_prefix(name: &str) -> String {
    format!(".{name}.tmp.")
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    Staged::new(path, bytes)?.commit()
}

/// Remove what a killed writer left behind: for one file name, or for all. Only call this while
/// holding the lock.
pub fn remove_stale(dir: &Path, name: Option<&str>) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let found = entry.file_name().to_string_lossy().to_string();
        let stale = match name {
            Some(name) => found.starts_with(&temp_prefix(name)),
            None => found.starts_with('.') && found.contains(".tmp."),
        };
        if stale {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Read a file that holds a secret. A file others can read is not one.
pub fn read_private(path: &Path, what: &str) -> io::Result<Vec<u8>> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if fs::metadata(path)?.permissions().mode() & 0o077 != 0 {
            return Err(io::Error::other(format!("{what} must not be readable by group or others")));
        }
    }
    let _ = what;
    fs::read(path)
}

#[cfg(unix)]
fn try_lock(file: &fs::File) -> io::Result<()> {
    use std::os::fd::AsRawFd;
    extern "C" {
        fn flock(fd: i32, operation: i32) -> i32;
    }
    const EXCLUSIVE_NONBLOCKING: i32 = 2 | 4;
    // SAFETY: the descriptor is open for the whole call.
    match unsafe { flock(file.as_raw_fd(), EXCLUSIVE_NONBLOCKING) } {
        0 => Ok(()),
        _ => Err(io::Error::last_os_error()),
    }
}

#[cfg(not(unix))]
fn try_lock(_: &fs::File) -> io::Result<()> {
    Err(io::Error::other("directory locks are not supported on this platform"))
}

/// One writer per node directory. Held until the returned file is dropped; the kernel releases it
/// when the process dies.
pub fn lock_directory(dir: &Path) -> NodeResult<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.create(true).truncate(false).read(true).write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let file = options
        .open(dir.join(".node.lock"))
        .map_err(|error| format!("open node lock: {error}"))?;
    try_lock(&file).map_err(|error| format!("another process is serving this node ({error})"))?;
    Ok(file)
}
