//! Reading the file oso passed, by its descriptor: the helper never opens a path (ADR 0231).
//!
//! Must not depend on: `decode`, `serve` or a decoder; it only reads bytes.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::os::unix::fs::MetadataExt;

use oso_view::limits::MAX_IMAGE_FILE;

/// Why a file was not read.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Unread {
    /// Longer than [`MAX_IMAGE_FILE`].
    TooLarge,
    /// The descriptor could not be read from its start.
    Failed,
}

/// What a file is on disk: its device and inode, its length and when it was last modified, so
/// that a file changed since is not taken for the one read before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Identity {
    device: u64,
    inode: u64,
    len: u64,
    modified: (i64, i64),
}

/// What `file` is on disk, if it can be looked at.
pub(crate) fn identity(file: &File) -> Option<Identity> {
    let meta = file.metadata().ok()?;
    Some(Identity {
        device: meta.dev(),
        inode: meta.ino(),
        len: meta.len(),
        modified: (meta.mtime(), meta.mtime_nsec()),
    })
}

/// The whole of `file`, from its start, if it is at most [`MAX_IMAGE_FILE`] bytes. A file that
/// grows while it is read is cut at one byte past the bound, and refused.
pub(crate) fn read(mut file: File) -> Result<Vec<u8>, Unread> {
    let len = file.metadata().map_err(|_| Unread::Failed)?.len();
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

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::{Unread, read};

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
}
