//! Reading the file oso passed, by its descriptor or handle: the helper never opens a path
//! (ADR 0231). Its size and times come from [`stat_open`]: `fstat`, as Linux's sandbox refuses
//! the standard library's `statx`, and on Windows the handle's own information (ADR 0251).
//!
//! Must not depend on: `decode`, `serve` or a decoder; it only reads bytes.

use std::fs::File;
use std::hash::{DefaultHasher, Hasher};
use std::io::{Read, Seek, SeekFrom};

use oso_platform::file_meta::stat_open;
use oso_view::limits::MAX_IMAGE_FILE;

/// Why a file was not read.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Unread {
    /// Longer than [`MAX_IMAGE_FILE`].
    TooLarge,
    /// The descriptor could not be read from its start.
    Failed,
}

/// What a file is on disk: its device and inode, its length, when it was last modified and a
/// hash of its first bytes, so that a file changed since is not taken for the one read before.
/// The bytes tell apart two files a system made one after the other in the same tick, the
/// second taking the first's inode back once it was gone, as Linux does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Identity {
    device: u64,
    inode: u64,
    len: u64,
    modified: (i64, i64),
    head: u64,
}

/// How much of a file's start [`Identity`] hashes.
const HEAD: usize = 64 * 1024;

/// What `file` is on disk, if it can be looked at and read from its start.
pub(crate) fn identity(file: &File) -> Option<Identity> {
    let meta = stat_open(file).ok()?;
    Some(Identity {
        device: meta.device,
        inode: meta.inode,
        len: meta.len,
        modified: meta.modified,
        head: head(file)?,
    })
}

/// A hash of the first [`HEAD`] bytes of `file`, read at their offsets. On Unix the
/// descriptor's own offset does not move; on Windows it does, and [`read`] seeks to the start.
fn head(file: &File) -> Option<u64> {
    let mut bytes = vec![0u8; HEAD];
    let mut filled = 0;
    while filled < HEAD {
        match read_at(file, &mut bytes[filled..], filled as u64) {
            Ok(0) => break,
            Ok(read) => filled += read,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
    let mut hasher = DefaultHasher::new();
    hasher.write(&bytes[..filled]);
    Some(hasher.finish())
}

/// Reads from `file` at `offset` into `buf`.
#[cfg(unix)]
fn read_at(file: &File, buf: &mut [u8], offset: u64) -> std::io::Result<usize> {
    std::os::unix::fs::FileExt::read_at(file, buf, offset)
}

/// Reads from `file` at `offset` into `buf`.
#[cfg(windows)]
fn read_at(file: &File, buf: &mut [u8], offset: u64) -> std::io::Result<usize> {
    std::os::windows::fs::FileExt::seek_read(file, buf, offset)
}

/// The whole of `file`, from its start, if it is at most [`MAX_IMAGE_FILE`] bytes. A file that
/// grows while it is read is cut at one byte past the bound, and refused.
pub(crate) fn read(mut file: File) -> Result<Vec<u8>, Unread> {
    let len = stat_open(&file).map_err(|_| Unread::Failed)?.len;
    if len > MAX_IMAGE_FILE {
        return Err(Unread::TooLarge);
    }
    file.seek(SeekFrom::Start(0)).map_err(|_| Unread::Failed)?;
    let mut bytes = Vec::with_capacity(usize::try_from(len).map_err(|_| Unread::TooLarge)?);
    (&mut file)
        .take(MAX_IMAGE_FILE + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Unread::Failed)?;
    if bytes.len() as u64 > MAX_IMAGE_FILE {
        return Err(Unread::TooLarge);
    }
    Ok(bytes)
}

#[cfg(all(test, unix))]
mod tests {
    use std::io::Write;

    use super::{Unread, identity, read};

    #[test]
    fn a_file_is_read_whole_from_its_start_and_a_pipe_is_not() {
        let path = std::env::temp_dir().join(format!("oso-view-file-{}", std::process::id()));
        std::fs::write(&path, b"picture").unwrap();
        let mut file = std::fs::File::open(&path).unwrap();
        // A descriptor whose offset moved still reads from the start.
        std::io::Read::read_exact(&mut file, &mut [0u8; 3]).unwrap();
        assert_eq!(read(file).unwrap(), b"picture");
        std::fs::remove_file(&path).unwrap();
        let (reader, mut writer) = std::io::pipe().unwrap();
        writer.write_all(b"x").unwrap();
        assert_eq!(
            read(std::fs::File::from(std::os::fd::OwnedFd::from(reader))),
            Err(Unread::Failed)
        );
    }

    #[test]
    fn a_file_rewritten_in_place_with_its_time_put_back_is_another_file() {
        let path = std::env::temp_dir().join(format!("oso-view-identity-{}", std::process::id()));
        std::fs::write(&path, b"first picture").unwrap();
        let file = std::fs::File::open(&path).unwrap();
        let before = identity(&file).unwrap();
        assert_eq!(identity(&file), Some(before), "the same file, read again");
        let modified = file.metadata().unwrap().modified().unwrap();
        // The same inode and length, and the time it had: only the bytes differ.
        let mut writer = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
        writer.write_all(b"other picture").unwrap();
        writer.set_modified(modified).unwrap();
        drop(writer);
        let after = identity(&file).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(
            (after.device, after.inode, after.len, after.modified),
            (before.device, before.inode, before.len, before.modified),
        );
        assert_ne!(after, before);
    }
}
