// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Reading what the operator hands over, before anything is verified.
//!
//! Two input forms exist (§11.1, §11.9): a directory container and its zip. Both are read once,
//! with bounded reads, into memory; the storage layer then writes exactly these bytes into its
//! staging area and the verifier runs on the staged copy, so the bytes that are verified are
//! the bytes that are kept.
//!
//! Directory rules: only ordinary files and directories are taken. A symbolic link anywhere
//! (including the root), a FIFO, socket or device, or a name that is not UTF-8 is a usage error
//! naming the path. Every file is opened with `O_NONBLOCK | O_NOFOLLOW` and checked with
//! `fstat` (a regular file, the same device and inode that `lstat` saw) before it is read, so a
//! FIFO, including one swapped in after the `lstat`, can never block the import.
//!
//! `readable` at the container root (F8): when it is a directory, its content is not read or
//! kept, but an empty `readable/` is created in the staged copy, so that H1 notes it
//! (`N_READABLE_PRESENT`) and the stored report is the report on what was received. When it is
//! not a directory it is an ordinary entry like any other: a regular file is taken (H1 then
//! reports `E_CONTAINER_ENTRY` and the container is rejected); a symbolic link, FIFO or other
//! special file is a usage error. The zip form is kept whole, `readable/` included, and is
//! never extracted.

use std::fs;
use std::io::Read;
use std::path::Path;

use crate::ImportError;

/// The form a container was received in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// A directory container.
    Directory,
    /// A zip-form container.
    Zip,
}

impl Form {
    /// Stable spelling used in metadata.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Directory => "directory",
            Self::Zip => "zip",
        }
    }

    /// Parses [`Self::as_str`].
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "directory" => Some(Self::Directory),
            "zip" => Some(Self::Zip),
            _ => None,
        }
    }
}

/// A directory container read into memory.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DirectoryIntake {
    /// Relative directory paths (`/`-separated), sorted, the root excluded. Empty directories
    /// are kept: an empty `blobs/` changes the verdict (§11.7). A root `readable/` directory is
    /// listed here (kept empty, F8).
    pub dirs: Vec<String>,
    /// Relative file paths with their bytes, sorted by path.
    pub files: Vec<(String, Vec<u8>)>,
    /// True when the root held a `readable/` directory, whose content was not read (F8).
    pub readable_present: bool,
    /// Summed file bytes.
    pub total_bytes: u64,
}

/// What was received.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Received {
    /// Zip bytes, kept whole.
    Zip(Vec<u8>),
    /// A directory container.
    Directory(DirectoryIntake),
}

impl Received {
    /// The form.
    #[must_use]
    pub fn form(&self) -> Form {
        match self {
            Self::Zip(_) => Form::Zip,
            Self::Directory(_) => Form::Directory,
        }
    }
}

fn usage(message: String) -> ImportError {
    ImportError::Usage(message)
}

/// Opens an operator path: a directory is read as a directory container, a regular file as a
/// zip. A symbolic link, a special file or a missing path is a usage error.
///
/// # Errors
/// [`ImportError::Usage`] naming the offending path.
pub fn open(path: &Path, max_bytes: u64, max_entries: usize) -> Result<Received, ImportError> {
    open_as(path, max_bytes, max_entries, true)
}

/// Like [`open`], but a root `readable/` directory is read like any other. `weave-record/2` allows
/// no unsigned content, so its verifier has to see everything that was received.
///
/// # Errors
/// [`ImportError::Usage`] naming the offending path.
pub fn open_whole(
    path: &Path,
    max_bytes: u64,
    max_entries: usize,
) -> Result<Received, ImportError> {
    open_as(path, max_bytes, max_entries, false)
}

fn open_as(
    path: &Path,
    max_bytes: u64,
    max_entries: usize,
    skip_readable: bool,
) -> Result<Received, ImportError> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| usage(format!("{}: {error}", path.display())))?;
    let kind = metadata.file_type();
    if kind.is_symlink() {
        Err(usage(format!(
            "{}: symbolic link (give the container itself)",
            path.display()
        )))
    } else if kind.is_dir() {
        walk(path, max_bytes, max_entries, skip_readable).map(Received::Directory)
    } else if kind.is_file() {
        read_zip(path, max_bytes).map(Received::Zip)
    } else {
        Err(usage(format!(
            "{}: not a directory or regular file",
            path.display()
        )))
    }
}

/// Opens a regular file that `lstat` already classified, and checks that the opened file is
/// the same regular file (no swap between the `lstat` and the `open`).
///
/// The open itself must not block: a FIFO swapped in after the `lstat` would otherwise block
/// `open(2)` until a writer appears, holding the node lock. So the file is opened with
/// `O_NONBLOCK | O_NOFOLLOW` (a FIFO opens at once for reading, a symbolic link fails), `fstat`
/// must show a regular file with the device and inode `lstat` saw, and only then is
/// `O_NONBLOCK` cleared for the read.
fn open_checked(path: &Path, expected: &fs::Metadata) -> Result<fs::File, ImportError> {
    let changed = || usage(format!("{}: changed while being read", path.display()));
    // Test builds only: hold here so a test can swap the file between the lstat and the open.
    crate::fault::point_path(crate::fault::INTAKE_OPEN, path);
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
    }
    let file = options.open(path).map_err(|error| {
        #[cfg(unix)]
        if error.raw_os_error() == Some(libc::ELOOP) {
            // O_NOFOLLOW met a symbolic link: it was swapped in after the lstat.
            return changed();
        }
        usage(format!("{}: {error}", path.display()))
    })?;
    let opened = file
        .metadata()
        .map_err(|error| usage(format!("{}: {error}", path.display())))?;
    if !opened.is_file() {
        return Err(changed());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if opened.dev() != expected.dev() || opened.ino() != expected.ino() {
            return Err(changed());
        }
        // A verified regular file: back to ordinary (blocking) reads.
        nix::fcntl::fcntl(
            &file,
            nix::fcntl::FcntlArg::F_SETFL(nix::fcntl::OFlag::empty()),
        )
        .map_err(|error| usage(format!("{}: {error}", path.display())))?;
    }
    #[cfg(not(unix))]
    let _ = expected;
    Ok(file)
}

/// Reads at most `limit + 1` bytes; more than `limit` is `None`.
fn read_bounded(file: fs::File, path: &Path, limit: u64) -> Result<Option<Vec<u8>>, ImportError> {
    let mut bytes = Vec::new();
    file.take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| usage(format!("{}: {error}", path.display())))?;
    if bytes.len() as u64 > limit {
        Ok(None)
    } else {
        Ok(Some(bytes))
    }
}

/// Reads a regular file (a zip-form container, or a declaration) with a bound.
///
/// # Errors
/// [`ImportError::Usage`] for a non-regular, unreadable or oversize file.
pub fn read_zip(path: &Path, max_bytes: u64) -> Result<Vec<u8>, ImportError> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| usage(format!("{}: {error}", path.display())))?;
    if !metadata.file_type().is_file() {
        return Err(usage(format!("{}: not a regular file", path.display())));
    }
    let file = open_checked(path, &metadata)?;
    read_bounded(file, path, max_bytes)?.ok_or_else(|| {
        usage(format!(
            "{}: larger than the import limit of {max_bytes} bytes",
            path.display()
        ))
    })
}

/// Reads a directory container: ordinary files and directories only, bounded, sorted.
///
/// # Errors
/// [`ImportError::Usage`] naming the first offending path.
pub fn read_directory(
    root: &Path,
    max_bytes: u64,
    max_entries: usize,
) -> Result<DirectoryIntake, ImportError> {
    walk(root, max_bytes, max_entries, true)
}

fn walk(
    root: &Path,
    max_bytes: u64,
    max_entries: usize,
    skip_readable: bool,
) -> Result<DirectoryIntake, ImportError> {
    let metadata = fs::symlink_metadata(root)
        .map_err(|error| usage(format!("{}: {error}", root.display())))?;
    if !metadata.file_type().is_dir() {
        return Err(usage(format!("{}: not a directory", root.display())));
    }
    let mut intake = DirectoryIntake::default();
    let mut entries: usize = 0;
    // Depth-first walk with an explicit stack; each directory's children are sorted by name.
    let mut stack: Vec<String> = vec![String::new()];
    while let Some(relative) = stack.pop() {
        let directory = if relative.is_empty() {
            root.to_path_buf()
        } else {
            root.join(&relative)
        };
        let reader = fs::read_dir(&directory)
            .map_err(|error| usage(format!("{}: {error}", directory.display())))?;
        let mut names: Vec<String> = Vec::new();
        for entry in reader {
            let entry =
                entry.map_err(|error| usage(format!("{}: {error}", directory.display())))?;
            let name = entry.file_name().into_string().map_err(|raw| {
                usage(format!(
                    "{}: file name is not UTF-8 ({})",
                    directory.display(),
                    raw.to_string_lossy()
                ))
            })?;
            names.push(name);
        }
        names.sort();
        let mut subdirectories: Vec<String> = Vec::new();
        for name in names {
            let child_relative = if relative.is_empty() {
                name.clone()
            } else {
                format!("{relative}/{name}")
            };
            let path = root.join(&child_relative);
            let child = fs::symlink_metadata(&path)
                .map_err(|error| usage(format!("{}: {error}", path.display())))?;
            let kind = child.file_type();
            if skip_readable && relative.is_empty() && name == "readable" && kind.is_dir() {
                // F8: the content of `readable/` is never read or kept. The directory itself is
                // staged empty so that H1 sees what was received (`N_READABLE_PRESENT`). A
                // `readable` that is not a directory falls through as an ordinary entry.
                intake.readable_present = true;
                intake.dirs.push(child_relative);
                continue;
            }
            entries += 1;
            if entries > max_entries {
                return Err(usage(format!(
                    "{}: more than {max_entries} entries (device import limit)",
                    root.display()
                )));
            }
            if kind.is_symlink() {
                return Err(usage(format!(
                    "{}: symbolic link inside the container",
                    path.display()
                )));
            } else if kind.is_dir() {
                intake.dirs.push(child_relative.clone());
                subdirectories.push(child_relative);
            } else if kind.is_file() {
                let file = open_checked(&path, &child)?;
                let remaining = max_bytes.saturating_sub(intake.total_bytes);
                let bytes = read_bounded(file, &path, remaining)?.ok_or_else(|| {
                    usage(format!(
                        "{}: container larger than the device import limit of {max_bytes} bytes",
                        root.display()
                    ))
                })?;
                intake.total_bytes += bytes.len() as u64;
                intake.files.push((child_relative, bytes));
            } else {
                return Err(usage(format!(
                    "{}: not a regular file or directory (FIFO, socket or device)",
                    path.display()
                )));
            }
        }
        // Push in reverse so that the walk visits children in sorted order.
        for child in subdirectories.into_iter().rev() {
            stack.push(child);
        }
    }
    intake.dirs.sort();
    intake.files.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(intake)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    /// K3, deterministic: `lstat` saw a regular file, then a FIFO took its name before the
    /// `open`. The open must return at once (the swap is reported), not wait for a writer.
    /// Fifty rounds, each with a timeout; a blocked round is unblocked by opening the FIFO for
    /// writing, then counted as a failure.
    #[test]
    fn fifo_swapped_in_after_lstat_is_refused_without_blocking() {
        let dir = std::env::temp_dir().join(format!(
            "traceweave-intake-fifo-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("record.json");
        let mut blocked = 0;
        let rounds = 50;
        for _ in 0..rounds {
            let _ = fs::remove_file(&path);
            fs::write(&path, b"{}").unwrap();
            let seen = fs::symlink_metadata(&path).unwrap();
            fs::remove_file(&path).unwrap();
            let made = std::process::Command::new("mkfifo")
                .arg(&path)
                .status()
                .unwrap();
            assert!(made.success());
            let (sender, receiver) = mpsc::channel();
            let opener = {
                let path = path.clone();
                std::thread::spawn(move || {
                    let result = open_checked(&path, &seen).map(|_| ());
                    let _ = sender.send(result);
                })
            };
            match receiver.recv_timeout(Duration::from_secs(5)) {
                Ok(result) => {
                    let error = result.expect_err("a FIFO must not be opened as a file");
                    assert!(
                        error.to_string().contains("changed while being read"),
                        "{error}"
                    );
                }
                Err(_) => {
                    blocked += 1;
                    // Unblock the reader so the thread can finish.
                    let _ = fs::OpenOptions::new().write(true).open(&path);
                }
            }
            opener.join().unwrap();
        }
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(blocked, 0, "{blocked} of {rounds} opens blocked on a FIFO");
    }
}
