//! A directory as a path where opening relative to one is decided later, which today means
//! Windows: each name below it is looked at without following a link at its last name.
//!
//! Must not depend on: `control`, `privacy`, `process` or `text`.

use std::ffi::OsStr;
use std::fs::{File, FileType, Metadata};
use std::io;
use std::path::{Path, PathBuf};

use super::{Entry, EntryKind, EntryMeta, MAX_LINK_BYTES, is_one_name, not_one_name};

#[path = "ops_other.rs"]
mod ops;

pub(super) use ops::{
    copy_file_to, copy_link_to, identity, make_directory, make_link, remove, rename_to,
};

/// An open directory: its path.
pub(super) type Inner = PathBuf;

/// The kind a file type says.
fn kind_of_type(kind: FileType) -> EntryKind {
    if kind.is_symlink() {
        EntryKind::Link
    } else if kind.is_dir() {
        EntryKind::Directory
    } else if kind.is_file() {
        EntryKind::File
    } else {
        EntryKind::Other
    }
}

/// The path of `name` in `inner`, if it is one entry's name.
fn joined(inner: &Inner, name: &OsStr) -> io::Result<PathBuf> {
    if !is_one_name(name) {
        return Err(not_one_name());
    }
    Ok(inner.join(name))
}

pub(super) fn open(path: &Path) -> io::Result<Inner> {
    if !std::fs::metadata(path)?.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotADirectory,
            "not a directory",
        ));
    }
    Ok(path.to_path_buf())
}

pub(super) fn open_directory(inner: &Inner, name: &OsStr) -> io::Result<Option<Inner>> {
    let path = joined(inner, name)?;
    let kind = std::fs::symlink_metadata(&path)?.file_type();
    Ok((kind.is_dir() && !kind.is_symlink()).then_some(path))
}

pub(super) fn create_directory(inner: &Inner, name: &OsStr) -> io::Result<Option<Inner>> {
    match std::fs::create_dir(joined(inner, name)?) {
        Ok(()) => {}
        // Something is there already: it is taken below if it is a directory, not a link.
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    open_directory(inner, name)
}

pub(super) fn create_file(inner: &Inner, name: &OsStr, _mode: u32) -> io::Result<File> {
    // `create_new` refuses anything there, a dangling link too.
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(joined(inner, name)?)
}

pub(super) fn kind_of(inner: &Inner, name: &OsStr) -> io::Result<EntryKind> {
    let path = joined(inner, name)?;
    Ok(kind_of_type(std::fs::symlink_metadata(path)?.file_type()))
}

pub(super) fn open_file(inner: &Inner, name: &OsStr) -> io::Result<Option<(File, Metadata)>> {
    super::super::open_regular_here(&joined(inner, name)?)
}

pub(super) fn read_link(inner: &Inner, name: &OsStr) -> io::Result<PathBuf> {
    let target = std::fs::read_link(joined(inner, name)?)?;
    if target.as_os_str().len() > MAX_LINK_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "a link's target is too long",
        ));
    }
    Ok(target)
}

pub(super) fn metadata(inner: &Inner) -> io::Result<Metadata> {
    std::fs::symlink_metadata(inner)
}

pub(super) fn list_with_metadata(
    inner: &Inner,
    each: &mut dyn FnMut(io::Result<EntryMeta>) -> bool,
) -> io::Result<()> {
    for entry in std::fs::read_dir(inner)? {
        let entry = entry?;
        // On Windows the listing carries each entry's metadata, so this asks nothing more.
        let looked = entry.metadata().map(|metadata| EntryMeta {
            name: entry.file_name(),
            kind: kind_of_type(metadata.file_type()),
            mode: 0,
            len: metadata.len(),
            modified: metadata.modified().ok(),
            owner: None,
            others: false,
            attributes: attributes(&metadata),
        });
        if !each(looked) {
            break;
        }
    }
    Ok(())
}

#[cfg(windows)]
fn attributes(metadata: &Metadata) -> u32 {
    std::os::windows::fs::MetadataExt::file_attributes(metadata)
}

#[cfg(not(windows))]
fn attributes(_: &Metadata) -> u32 {
    0
}

pub(super) fn dots(inner: &Inner) -> [io::Result<EntryMeta>; 2] {
    [(".", inner.clone()), ("..", inner.join(".."))].map(|(name, path)| {
        std::fs::metadata(path).map(|metadata| EntryMeta {
            name: name.into(),
            kind: kind_of_type(metadata.file_type()),
            mode: 0,
            len: metadata.len(),
            modified: metadata.modified().ok(),
            owner: None,
            others: false,
            attributes: attributes(&metadata),
        })
    })
}

pub(super) fn target_kind(inner: &Inner, name: &OsStr) -> io::Result<EntryKind> {
    Ok(kind_of_type(
        std::fs::metadata(joined(inner, name)?)?.file_type(),
    ))
}

pub(super) fn entries(inner: &Inner) -> io::Result<Entries> {
    std::fs::read_dir(inner).map(Entries)
}

/// The entries of a directory, as [`Directory::entries`](super::Directory::entries) gives them.
#[derive(Debug)]
pub struct Entries(std::fs::ReadDir);

impl Iterator for Entries {
    type Item = io::Result<Entry>;

    fn next(&mut self) -> Option<Self::Item> {
        let entry = self.0.next()?;
        Some(entry.and_then(|entry| {
            let kind = kind_of_type(entry.file_type()?);
            Ok(Entry {
                name: entry.file_name(),
                kind,
            })
        }))
    }
}
