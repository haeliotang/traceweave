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
//! naming the path; a FIFO is never opened, so it cannot block the import. `readable/` at the
//! container root is not read at all (F8): its presence is recorded, its content is not kept.
//! The zip form is kept whole, `readable/` included, and is never extracted.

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
    /// are kept: an empty `blobs/` changes the verdict (§11.7).
    pub dirs: Vec<String>,
    /// Relative file paths with their bytes, sorted by path.
    pub files: Vec<(String, Vec<u8>)>,
    /// True when the root held a `readable` entry, which was not read (F8).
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
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| usage(format!("{}: {error}", path.display())))?;
    let kind = metadata.file_type();
    if kind.is_symlink() {
        Err(usage(format!(
            "{}: symbolic link (give the container itself)",
            path.display()
        )))
    } else if kind.is_dir() {
        read_directory(path, max_bytes, max_entries).map(Received::Directory)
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
fn open_checked(path: &Path, expected: &fs::Metadata) -> Result<fs::File, ImportError> {
    let file =
        fs::File::open(path).map_err(|error| usage(format!("{}: {error}", path.display())))?;
    let opened = file
        .metadata()
        .map_err(|error| usage(format!("{}: {error}", path.display())))?;
    if !opened.is_file() {
        return Err(usage(format!(
            "{}: changed while being read",
            path.display()
        )));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if opened.dev() != expected.dev() || opened.ino() != expected.ino() {
            return Err(usage(format!(
                "{}: changed while being read",
                path.display()
            )));
        }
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
            if relative.is_empty() && name == "readable" {
                // F8: never stat-ed or read; only its presence is recorded.
                intake.readable_present = true;
                continue;
            }
            entries += 1;
            if entries > max_entries {
                return Err(usage(format!(
                    "{}: more than {max_entries} entries (device import limit)",
                    root.display()
                )));
            }
            let path = root.join(&child_relative);
            let child = fs::symlink_metadata(&path)
                .map_err(|error| usage(format!("{}: {error}", path.display())))?;
            let kind = child.file_type();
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
