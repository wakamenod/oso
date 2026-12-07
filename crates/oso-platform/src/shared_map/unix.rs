//! Shared memory on Unix (ADR 0231): a POSIX shared memory object on macOS and a sealed
//! `memfd` on Linux, each reached only by descriptors, mapped with `mmap`.
//!
//! Must not depend on: `clipboard`, `control`, `process`, `text` or `window`.

use std::io;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd};
use std::ptr::NonNull;

use super::{Access, Mapping, SharedMap, SharedMapWriter, check_len};

/// What keeps the memory: a descriptor.
pub(super) type File = OwnedFd;

/// Memory of `len` bytes whose size nothing can change.
pub(super) fn make(len: usize) -> io::Result<OwnedFd> {
    fixed::make(len)
}

impl AsFd for SharedMap {
    /// The file's descriptor, to send to the helper.
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.file.as_fd()
    }
}

impl SharedMapWriter {
    /// Maps the first `len` bytes of the file `fd` names, which oso made with
    /// [`SharedMap::create`] and sent here.
    ///
    /// # Errors
    ///
    /// If `len` is 0 or past [`MAX_LEN`], if `fd` is not a regular file of at least `len`
    /// bytes, or it cannot be mapped.
    pub fn open(fd: OwnedFd, len: usize) -> io::Result<Self> {
        check_len(len)?;
        // By the descriptor alone, which works in Linux's sandbox (ADR 0251).
        let meta = crate::file_meta::stat_open(&fd)?;
        // A `memfd` is a regular file; macOS gives a shared memory object no file type.
        // `mode_t` is 16 bits on macOS and 32 on Linux: compared as 64.
        let kind = u64::from(meta.mode) & u64::from(libc::S_IFMT);
        if kind != u64::from(libc::S_IFREG) && kind != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "a shared mapping must be shared memory",
            ));
        }
        if meta.len < len as u64 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the shared file is shorter than the mapping",
            ));
        }
        Mapping::new(fd, len, Access::Write).map(Self)
    }
}

impl Mapping {
    pub(super) fn new(file: OwnedFd, len: usize, access: Access) -> io::Result<Self> {
        let protection = match access {
            Access::Read => libc::PROT_READ,
            Access::Write => libc::PROT_READ | libc::PROT_WRITE,
        };
        // SAFETY: a new mapping chosen by the system (no address given), of `len` bytes of the
        // file `file` keeps open, which is at least that long; it touches no existing memory.
        let start = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len,
                protection,
                libc::MAP_SHARED,
                file.as_raw_fd(),
                0,
            )
        };
        if start == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        let start = NonNull::new(start.cast::<u8>())
            .ok_or_else(|| io::Error::other("the system mapped the file at address 0"))?;
        Ok(Self { start, len, file })
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        // SAFETY: `start` and `len` are the mapping `new` made, unmapped only here, and no
        // borrow of it outlives `self`.
        unsafe {
            libc::munmap(self.start.as_ptr().cast(), self.len);
        }
    }
}

/// Memory whose size, once set, nothing can change.
#[cfg(target_os = "macos")]
mod fixed {
    use std::ffi::CString;
    use std::fs::File;
    use std::io;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

    /// A POSIX shared memory object of `len` bytes, unlinked: macOS refuses to resize one once
    /// its size is set.
    pub(super) fn make(len: usize) -> io::Result<OwnedFd> {
        let mut bytes = [0u8; 8];
        crate::random::fill(&mut bytes)?;
        let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
        // At most 31 bytes on macOS: this is 21.
        let name = CString::new(format!("/oso-{hex}")).map_err(io::Error::other)?;
        let mode: libc::c_uint = 0o600;
        // SAFETY: `name` is NUL-terminated and outlives the call; the mode goes as the one
        // variadic argument `O_CREAT` reads.
        let raw = unsafe {
            libc::shm_open(
                name.as_ptr(),
                libc::O_CREAT | libc::O_EXCL | libc::O_RDWR,
                mode,
            )
        };
        if raw < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `shm_open` just returned `raw`, open and owned by nothing else.
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };
        // Unlinked before anything else, so that no failure below leaves the name behind.
        // SAFETY: `name` is NUL-terminated and outlives the call.
        if unsafe { libc::shm_unlink(name.as_ptr()) } != 0 {
            return Err(io::Error::last_os_error());
        }
        // POSIX sets close-on-exec on what `shm_open` returns; this makes sure of it.
        // SAFETY: `F_SETFD` sets the flags of a descriptor `fd` keeps open.
        if unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) } != 0 {
            return Err(io::Error::last_os_error());
        }
        let file = File::from(fd);
        file.set_len(len as u64)?;
        Ok(file.into())
    }
}

/// Memory whose size, once set, nothing can change.
#[cfg(target_os = "linux")]
mod fixed {
    use std::fs::File;
    use std::io;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

    /// A `memfd` of `len` bytes, sealed against growing and shrinking and against new seals.
    pub(super) fn make(len: usize) -> io::Result<OwnedFd> {
        // SAFETY: the name is NUL-terminated and static; the flags are plain integers.
        let raw = unsafe {
            libc::memfd_create(
                c"oso-view".as_ptr(),
                libc::MFD_CLOEXEC | libc::MFD_ALLOW_SEALING,
            )
        };
        if raw < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `memfd_create` just returned `raw`, open and owned by nothing else.
        let file = File::from(unsafe { OwnedFd::from_raw_fd(raw) });
        file.set_len(len as u64)?;
        let seals = libc::F_SEAL_SHRINK | libc::F_SEAL_GROW | libc::F_SEAL_SEAL;
        // SAFETY: `F_ADD_SEALS` sets seals on a descriptor `file` keeps open, and touches no
        // memory.
        if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_ADD_SEALS, seals) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(file.into())
    }
}

/// No memory of a fixed size here yet.
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
mod fixed {
    use std::io;
    use std::os::fd::OwnedFd;

    pub(super) fn make(_len: usize) -> io::Result<OwnedFd> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "no shared memory of a fixed size on this system yet",
        ))
    }
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::os::fd::AsFd;

    use super::super::{MAX_LEN, SharedMap, SharedMapWriter};

    /// A whole number of pages on every system oso runs on, as macOS sizes shared memory in
    /// pages.
    const LEN: usize = 1 << 16;

    #[test]
    fn what_the_helper_writes_oso_copies_out() {
        let ours = SharedMap::create(LEN).unwrap();
        let fd = ours.as_fd().try_clone_to_owned().unwrap();
        let mut theirs = SharedMapWriter::open(fd, LEN).unwrap();
        theirs.bytes_mut()[100..104].copy_from_slice(b"oso!");
        let mut out = vec![9; 3];
        ours.copy_out(100, 4, &mut out).unwrap();
        assert_eq!(out, b"oso!");
        assert_eq!((ours.len(), theirs.len()), (LEN, LEN));
    }

    /// A helper that could shrink the memory would end oso with `SIGBUS` at its next copy.
    #[test]
    fn the_helper_cannot_resize_it_and_oso_still_reads_all_of_it() {
        let ours = SharedMap::create(LEN).unwrap();
        let theirs = File::from(ours.as_fd().try_clone_to_owned().unwrap());
        assert!(theirs.set_len(0).is_err(), "shrunk to nothing");
        assert!(theirs.set_len(LEN as u64 / 2).is_err(), "shrunk");
        assert!(theirs.set_len(LEN as u64 * 2).is_err(), "grown");
        assert_eq!(theirs.metadata().unwrap().len(), LEN as u64);
        let mut out = Vec::new();
        ours.copy_out(0, LEN, &mut out).unwrap();
        assert_eq!(out.len(), LEN);
    }

    #[test]
    fn a_copy_past_the_end_copies_nothing() {
        let map = SharedMap::create(LEN).unwrap();
        let mut out = vec![1, 2];
        assert!(map.copy_out(LEN - 4, 5, &mut out).is_none());
        assert!(out.is_empty());
        assert!(map.copy_out(usize::MAX, 2, &mut out).is_none());
        assert!(map.copy_out(0, LEN, &mut out).is_some());
        assert_eq!(out.len(), LEN);
    }

    #[test]
    fn no_empty_or_huge_mapping_and_no_short_or_other_descriptor() {
        assert!(SharedMap::create(0).is_err());
        assert!(SharedMap::create(MAX_LEN + 1).is_err());
        let map = SharedMap::create(LEN).unwrap();
        let fd = || map.as_fd().try_clone_to_owned().unwrap();
        assert!(
            SharedMapWriter::open(fd(), LEN + 1).is_err(),
            "longer than the memory"
        );
        assert!(SharedMapWriter::open(fd(), LEN).is_ok());
        let (reader, _writer) = std::io::pipe().unwrap();
        assert!(SharedMapWriter::open(reader.into(), 64).is_err(), "a pipe");
    }
}
