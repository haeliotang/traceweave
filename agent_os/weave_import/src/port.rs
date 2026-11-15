// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! The storage port.
//!
//! Same contract as `traceweave_portable::ports`: the adapter stores bytes and returns them; it
//! cannot reinterpret them. Paths are relative, `/`-separated names under the adapter's root.
//! The import protocol in [`crate::store`] relies on three adapter promises:
//! - [`WeavePort::write_file`] and [`WeavePort::write_atomic`] are durable when they return;
//! - [`WeavePort::write_atomic`] replaces a file atomically, through a temporary named
//!   `.<name>.partial` in the same directory;
//! - [`WeavePort::rename`] is atomic, durable, and refuses to replace an existing target.
//!
//! [`FsPort`] is the filesystem adapter (the node uses it under `<node>/weave/`; an Android host
//! can point it at app-private storage). [`MemoryPort`] is the test double.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use hyphaweave_verify::ContainerInput;

use crate::intake::Form;

/// A storage failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreError(pub String);

impl std::fmt::Display for StoreError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for StoreError {}

impl From<StoreError> for crate::ImportError {
    fn from(error: StoreError) -> Self {
        Self::Store(error.0)
    }
}

/// Byte storage under one root.
pub trait WeavePort {
    /// Reads a regular file with the bound `limit`; `None` when the path does not exist.
    ///
    /// # Errors
    /// A non-regular file, an I/O error or a file above `limit`.
    fn read(&self, path: &str, limit: u64) -> Result<Option<Vec<u8>>, StoreError>;
    /// Child names of a directory, sorted; empty when the directory does not exist.
    ///
    /// # Errors
    /// An I/O error.
    fn list(&self, dir: &str) -> Result<Vec<String>, StoreError>;
    /// True when the path exists (file or directory).
    ///
    /// # Errors
    /// An I/O error.
    fn exists(&self, path: &str) -> Result<bool, StoreError>;
    /// Creates a directory and its parents.
    ///
    /// # Errors
    /// An I/O error.
    fn create_dir_all(&mut self, path: &str) -> Result<(), StoreError>;
    /// Creates a new file (it must not exist; missing parents are created) and makes it
    /// durable.
    ///
    /// # Errors
    /// An existing file or an I/O error.
    fn write_file(&mut self, path: &str, bytes: &[u8]) -> Result<(), StoreError>;
    /// Atomically creates or replaces a file through `.<name>.partial` (missing parents are
    /// created).
    ///
    /// # Errors
    /// An I/O error.
    fn write_atomic(&mut self, path: &str, bytes: &[u8]) -> Result<(), StoreError>;
    /// Atomically renames a file or directory; the target must not exist. Missing parents of
    /// the target are created.
    ///
    /// # Errors
    /// An existing target or an I/O error.
    fn rename(&mut self, from: &str, to: &str) -> Result<(), StoreError>;
    /// Removes a file or a directory tree; a missing path is not an error.
    ///
    /// # Errors
    /// An I/O error.
    fn remove_all(&mut self, path: &str) -> Result<(), StoreError>;
    /// Makes every file and directory below `path` durable.
    ///
    /// # Errors
    /// An I/O error.
    fn sync_tree(&mut self, path: &str) -> Result<(), StoreError>;
    /// A container stored at `path` in `form`, as verifier input: a directory, or the bytes of
    /// the zip file.
    ///
    /// # Errors
    /// A missing container or an I/O error.
    fn container_input(&self, path: &str, form: Form) -> Result<ContainerInput, StoreError>;
}

fn check_relative(path: &str) -> Result<(), StoreError> {
    if path.is_empty()
        || path.starts_with('/')
        || path
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err(StoreError(format!("invalid storage path {path:?}")));
    }
    Ok(())
}

fn parent_of(path: &str) -> Option<&str> {
    path.rfind('/').map(|index| &path[..index])
}

fn name_of(path: &str) -> &str {
    path.rfind('/').map_or(path, |index| &path[index + 1..])
}

/// Filesystem adapter rooted at one directory.
#[derive(Clone, Debug)]
pub struct FsPort {
    root: PathBuf,
}

impl FsPort {
    /// An adapter rooted at `root`; the directory is created when missing.
    ///
    /// # Errors
    /// An I/O error, or a root that is a symbolic link or not a directory.
    pub fn open(root: &Path) -> Result<Self, StoreError> {
        match fs::symlink_metadata(root) {
            Ok(metadata) => {
                if !metadata.file_type().is_dir() {
                    return Err(StoreError(format!(
                        "{}: storage root is not a directory",
                        root.display()
                    )));
                }
            }
            Err(_) => {
                fs::create_dir_all(root)
                    .map_err(|error| StoreError(format!("{}: {error}", root.display())))?;
                if let Some(parent) = root.parent() {
                    sync_dir(parent)?;
                }
            }
        }
        Ok(Self {
            root: root.to_path_buf(),
        })
    }

    /// The root directory.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    fn full(&self, path: &str) -> Result<PathBuf, StoreError> {
        check_relative(path)?;
        Ok(self.root.join(path))
    }

    fn sync_parent(&self, path: &str) -> Result<(), StoreError> {
        match parent_of(path) {
            Some(parent) => sync_dir(&self.root.join(parent)),
            None => sync_dir(&self.root),
        }
    }
}

fn io(path: &Path, error: std::io::Error) -> StoreError {
    StoreError(format!("{}: {error}", path.display()))
}

fn sync_dir(path: &Path) -> Result<(), StoreError> {
    #[cfg(unix)]
    {
        let dir = fs::File::open(path).map_err(|error| io(path, error))?;
        dir.sync_all().map_err(|error| io(path, error))?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

fn sync_tree_path(path: &Path) -> Result<(), StoreError> {
    let metadata = fs::symlink_metadata(path).map_err(|error| io(path, error))?;
    if metadata.file_type().is_dir() {
        let mut children: Vec<PathBuf> = fs::read_dir(path)
            .map_err(|error| io(path, error))?
            .map(|entry| entry.map(|entry| entry.path()))
            .collect::<Result<_, _>>()
            .map_err(|error| io(path, error))?;
        children.sort();
        for child in children {
            sync_tree_path(&child)?;
        }
        sync_dir(path)
    } else if metadata.file_type().is_file() {
        let file = fs::File::open(path).map_err(|error| io(path, error))?;
        file.sync_all().map_err(|error| io(path, error))
    } else {
        Err(StoreError(format!(
            "{}: unexpected file type in storage",
            path.display()
        )))
    }
}

impl WeavePort for FsPort {
    fn read(&self, path: &str, limit: u64) -> Result<Option<Vec<u8>>, StoreError> {
        let full = self.full(path)?;
        let metadata = match fs::symlink_metadata(&full) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(io(&full, error)),
        };
        if !metadata.file_type().is_file() {
            return Err(StoreError(format!(
                "{}: not a regular file",
                full.display()
            )));
        }
        let file = fs::File::open(&full).map_err(|error| io(&full, error))?;
        let mut bytes = Vec::new();
        file.take(limit.saturating_add(1))
            .read_to_end(&mut bytes)
            .map_err(|error| io(&full, error))?;
        if bytes.len() as u64 > limit {
            return Err(StoreError(format!(
                "{}: larger than {limit} bytes",
                full.display()
            )));
        }
        Ok(Some(bytes))
    }

    fn list(&self, dir: &str) -> Result<Vec<String>, StoreError> {
        let full = if dir.is_empty() {
            self.root.clone()
        } else {
            self.full(dir)?
        };
        let reader = match fs::read_dir(&full) {
            Ok(reader) => reader,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(io(&full, error)),
        };
        let mut names = Vec::new();
        for entry in reader {
            let entry = entry.map_err(|error| io(&full, error))?;
            let name = entry.file_name().into_string().map_err(|raw| {
                StoreError(format!(
                    "{}: non-UTF-8 name in storage ({})",
                    full.display(),
                    raw.to_string_lossy()
                ))
            })?;
            names.push(name);
        }
        names.sort();
        Ok(names)
    }

    fn exists(&self, path: &str) -> Result<bool, StoreError> {
        let full = self.full(path)?;
        match fs::symlink_metadata(&full) {
            Ok(_) => Ok(true),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(io(&full, error)),
        }
    }

    fn create_dir_all(&mut self, path: &str) -> Result<(), StoreError> {
        let full = self.full(path)?;
        fs::create_dir_all(&full).map_err(|error| io(&full, error))?;
        self.sync_parent(path)
    }

    fn write_file(&mut self, path: &str, bytes: &[u8]) -> Result<(), StoreError> {
        let full = self.full(path)?;
        if let Some(parent) = parent_of(path) {
            self.create_dir_all(parent)?;
        }
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&full)
            .map_err(|error| io(&full, error))?;
        file.write_all(bytes).map_err(|error| io(&full, error))?;
        file.sync_all().map_err(|error| io(&full, error))?;
        drop(file);
        self.sync_parent(path)
    }

    fn write_atomic(&mut self, path: &str, bytes: &[u8]) -> Result<(), StoreError> {
        let full = self.full(path)?;
        if let Some(parent) = parent_of(path) {
            self.create_dir_all(parent)?;
        }
        let temporary_name = format!(".{}.partial", name_of(path));
        let temporary = match parent_of(path) {
            Some(parent) => self.root.join(parent).join(&temporary_name),
            None => self.root.join(&temporary_name),
        };
        let mut file = fs::File::create(&temporary).map_err(|error| io(&temporary, error))?;
        file.write_all(bytes)
            .map_err(|error| io(&temporary, error))?;
        file.sync_all().map_err(|error| io(&temporary, error))?;
        drop(file);
        fs::rename(&temporary, &full).map_err(|error| io(&full, error))?;
        self.sync_parent(path)
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), StoreError> {
        let source = self.full(from)?;
        let target = self.full(to)?;
        if fs::symlink_metadata(&target).is_ok() {
            return Err(StoreError(format!(
                "{}: rename target already exists",
                target.display()
            )));
        }
        if let Some(parent) = parent_of(to) {
            self.create_dir_all(parent)?;
        }
        fs::rename(&source, &target).map_err(|error| io(&target, error))?;
        self.sync_parent(from)?;
        self.sync_parent(to)
    }

    fn remove_all(&mut self, path: &str) -> Result<(), StoreError> {
        let full = self.full(path)?;
        let metadata = match fs::symlink_metadata(&full) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(io(&full, error)),
        };
        if metadata.file_type().is_dir() {
            fs::remove_dir_all(&full).map_err(|error| io(&full, error))?;
        } else {
            fs::remove_file(&full).map_err(|error| io(&full, error))?;
        }
        self.sync_parent(path)
    }

    fn sync_tree(&mut self, path: &str) -> Result<(), StoreError> {
        let full = self.full(path)?;
        sync_tree_path(&full)?;
        self.sync_parent(path)
    }

    fn container_input(&self, path: &str, form: Form) -> Result<ContainerInput, StoreError> {
        let full = self.full(path)?;
        match form {
            Form::Directory => {
                let metadata = fs::symlink_metadata(&full).map_err(|error| io(&full, error))?;
                if !metadata.file_type().is_dir() {
                    return Err(StoreError(format!(
                        "{}: stored container is not a directory",
                        full.display()
                    )));
                }
                Ok(ContainerInput::Directory(full))
            }
            Form::Zip => self
                .read(path, crate::DEVICE_MAX_CONTAINER_BYTES)?
                .map(ContainerInput::Zip)
                .ok_or_else(|| StoreError(format!("{}: stored zip missing", full.display()))),
        }
    }
}

/// In-memory test double. Directories are explicit so empty directories survive.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MemoryPort {
    /// Files by relative path.
    pub files: BTreeMap<String, Vec<u8>>,
    /// Directories by relative path.
    pub dirs: BTreeSet<String>,
}

impl MemoryPort {
    /// An empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn add_parents(&mut self, path: &str) {
        let mut current = path;
        while let Some(parent) = parent_of(current) {
            self.dirs.insert(parent.to_string());
            current = parent;
        }
    }

    fn under(path: &str, candidate: &str) -> bool {
        candidate == path
            || (candidate.len() > path.len()
                && candidate.starts_with(path)
                && candidate.as_bytes()[path.len()] == b'/')
    }
}

impl WeavePort for MemoryPort {
    fn read(&self, path: &str, limit: u64) -> Result<Option<Vec<u8>>, StoreError> {
        check_relative(path)?;
        match self.files.get(path) {
            Some(bytes) if bytes.len() as u64 > limit => {
                Err(StoreError(format!("{path}: larger than {limit} bytes")))
            }
            Some(bytes) => Ok(Some(bytes.clone())),
            None if self.dirs.contains(path) => Err(StoreError(format!("{path}: not a file"))),
            None => Ok(None),
        }
    }

    fn list(&self, dir: &str) -> Result<Vec<String>, StoreError> {
        let prefix = if dir.is_empty() {
            String::new()
        } else {
            check_relative(dir)?;
            format!("{dir}/")
        };
        let mut names = BTreeSet::new();
        for path in self.files.keys().chain(self.dirs.iter()) {
            if let Some(rest) = path.strip_prefix(&prefix) {
                if !rest.is_empty() {
                    names.insert(rest.split('/').next().unwrap_or(rest).to_string());
                }
            }
        }
        Ok(names.into_iter().collect())
    }

    fn exists(&self, path: &str) -> Result<bool, StoreError> {
        check_relative(path)?;
        Ok(self.files.contains_key(path) || self.dirs.contains(path))
    }

    fn create_dir_all(&mut self, path: &str) -> Result<(), StoreError> {
        check_relative(path)?;
        if self.files.contains_key(path) {
            return Err(StoreError(format!("{path}: is a file")));
        }
        self.add_parents(path);
        self.dirs.insert(path.to_string());
        Ok(())
    }

    fn write_file(&mut self, path: &str, bytes: &[u8]) -> Result<(), StoreError> {
        check_relative(path)?;
        if self.files.contains_key(path) || self.dirs.contains(path) {
            return Err(StoreError(format!("{path}: already exists")));
        }
        self.add_parents(path);
        self.files.insert(path.to_string(), bytes.to_vec());
        Ok(())
    }

    fn write_atomic(&mut self, path: &str, bytes: &[u8]) -> Result<(), StoreError> {
        check_relative(path)?;
        self.add_parents(path);
        self.files.insert(path.to_string(), bytes.to_vec());
        Ok(())
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), StoreError> {
        check_relative(from)?;
        check_relative(to)?;
        if self.exists(to)? {
            return Err(StoreError(format!("{to}: rename target already exists")));
        }
        if !self.exists(from)? {
            return Err(StoreError(format!("{from}: rename source missing")));
        }
        let moved_files: Vec<(String, Vec<u8>)> = self
            .files
            .iter()
            .filter(|(path, _)| Self::under(from, path))
            .map(|(path, bytes)| (path.clone(), bytes.clone()))
            .collect();
        let moved_dirs: Vec<String> = self
            .dirs
            .iter()
            .filter(|path| Self::under(from, path))
            .cloned()
            .collect();
        for (path, _) in &moved_files {
            self.files.remove(path);
        }
        for path in &moved_dirs {
            self.dirs.remove(path);
        }
        self.add_parents(to);
        for (path, bytes) in moved_files {
            self.files
                .insert(format!("{to}{}", &path[from.len()..]), bytes);
        }
        for path in moved_dirs {
            self.dirs.insert(format!("{to}{}", &path[from.len()..]));
        }
        Ok(())
    }

    fn remove_all(&mut self, path: &str) -> Result<(), StoreError> {
        check_relative(path)?;
        self.files
            .retain(|candidate, _| !Self::under(path, candidate));
        self.dirs.retain(|candidate| !Self::under(path, candidate));
        Ok(())
    }

    fn sync_tree(&mut self, path: &str) -> Result<(), StoreError> {
        check_relative(path)
    }

    fn container_input(&self, path: &str, form: Form) -> Result<ContainerInput, StoreError> {
        check_relative(path)?;
        match form {
            Form::Zip => self
                .files
                .get(path)
                .cloned()
                .map(ContainerInput::Zip)
                .ok_or_else(|| StoreError(format!("{path}: stored zip missing"))),
            Form::Directory => {
                if !self.dirs.contains(path) {
                    return Err(StoreError(format!("{path}: stored container missing")));
                }
                let prefix = format!("{path}/");
                // `ContainerInput::Files` has no notion of empty directories; the double is
                // only used where that does not matter (see tests/forms.rs).
                Ok(ContainerInput::Files(
                    self.files
                        .iter()
                        .filter_map(|(candidate, bytes)| {
                            candidate
                                .strip_prefix(&prefix)
                                .map(|relative| (relative.to_string(), bytes.clone()))
                        })
                        .collect(),
                ))
            }
        }
    }
}
