//! Shared memory on Windows (ADR 0251): a section backed by the page file, made with its size
//! and never resized, as a section cannot shrink; so `SIGBUS` has no counterpart here. No name
//! reaches it: oso's handle is not inheritable, and the helper gets a duplicate with mapping
//! rights alone, which `helper_pipe` makes.
//!
//! Must not depend on: `clipboard`, `control`, `process`, `text` or `window`.

use std::io;
use std::os::windows::io::{AsHandle, AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
use std::ptr::NonNull;

use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_READ, FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile,
    PAGE_READWRITE, UnmapViewOfFile,
};

use super::{Access, Mapping, SharedMap, SharedMapWriter, check_len};

/// What keeps the memory: a section's handle.
pub(super) type File = OwnedHandle;

/// A section of `len` bytes backed by the page file, with no name.
pub(super) fn make(len: usize) -> io::Result<OwnedHandle> {
    let size = len as u64;
    // SAFETY: no file (the page file backs it), default security, so the handle is not
    // inheritable, and no name; the call returns a new handle or null.
    let raw = unsafe {
        CreateFileMappingW(
            INVALID_HANDLE_VALUE,
            std::ptr::null(),
            PAGE_READWRITE,
            (size >> 32) as u32,
            size as u32,
            std::ptr::null(),
        )
    };
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `CreateFileMappingW` just made `raw` for this caller, owned by nothing else.
    Ok(unsafe { OwnedHandle::from_raw_handle(raw) })
}

impl SharedMap {
    /// Duplicates the section into the helper `process`, with the rights to map it to read and
    /// write and nothing more, and gives the value of the handle there, for its first message.
    ///
    /// # Errors
    ///
    /// If the system refused, as when the helper has ended.
    pub fn send_to(&self, process: BorrowedHandle<'_>) -> io::Result<u64> {
        crate::helper_pipe::duplicate(
            process,
            self.0.file.as_handle(),
            FILE_MAP_READ | FILE_MAP_WRITE,
        )
    }
}

impl SharedMapWriter {
    /// Maps the first `len` bytes of the section `section` names, which oso made with
    /// [`SharedMap::create`] and sent here.
    ///
    /// # Errors
    ///
    /// If `len` is 0 or past [`super::MAX_LEN`], or `section` is not a section of at least
    /// `len` bytes that may be mapped to write.
    pub fn open(section: OwnedHandle, len: usize) -> io::Result<Self> {
        check_len(len)?;
        Mapping::new(section, len, Access::Write).map(Self)
    }
}

impl Mapping {
    pub(super) fn new(file: OwnedHandle, len: usize, access: Access) -> io::Result<Self> {
        let desired = match access {
            Access::Read => FILE_MAP_READ,
            // A view to read and write.
            Access::Write => FILE_MAP_WRITE,
        };
        // SAFETY: a new view chosen by the system, of `len` bytes of the section `file` keeps
        // open; the call fails if the section is shorter or not a section.
        let view = unsafe { MapViewOfFile(file.as_raw_handle(), desired, 0, 0, len) };
        let start = NonNull::new(view.Value.cast::<u8>()).ok_or_else(io::Error::last_os_error)?;
        Ok(Self { start, len, file })
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        let view = MEMORY_MAPPED_VIEW_ADDRESS {
            Value: self.start.as_ptr().cast(),
        };
        // SAFETY: `start` is the view `new` made, unmapped only here, and no borrow of it
        // outlives `self`.
        unsafe { UnmapViewOfFile(view) };
    }
}

#[cfg(test)]
mod tests {
    use std::os::windows::io::{BorrowedHandle, FromRawHandle, OwnedHandle};

    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    use super::super::{MAX_LEN, SharedMap, SharedMapWriter};

    const LEN: usize = 1 << 16;

    /// The section duplicated into this process, as `send_to` does into the helper.
    fn sent(map: &SharedMap) -> OwnedHandle {
        // SAFETY: the current process's pseudo handle is always valid and is not closed.
        let this = unsafe { BorrowedHandle::borrow_raw(GetCurrentProcess()) };
        let value = map.send_to(this).unwrap();
        // SAFETY: `value` was just duplicated into this process for this test alone.
        unsafe { OwnedHandle::from_raw_handle(value as usize as _) }
    }

    #[test]
    fn what_the_helper_writes_oso_copies_out() {
        let ours = SharedMap::create(LEN).unwrap();
        let mut theirs = SharedMapWriter::open(sent(&ours), LEN).unwrap();
        theirs.bytes_mut()[100..104].copy_from_slice(b"oso!");
        let mut out = vec![9; 3];
        ours.copy_out(100, 4, &mut out).unwrap();
        assert_eq!(out, b"oso!");
        assert_eq!((ours.len(), theirs.len()), (LEN, LEN));
    }

    #[test]
    fn no_empty_huge_or_longer_mapping_and_no_other_handle() {
        assert!(SharedMap::create(0).is_err());
        assert!(SharedMap::create(MAX_LEN + 1).is_err());
        let map = SharedMap::create(LEN).unwrap();
        assert!(
            SharedMapWriter::open(sent(&map), LEN + (1 << 16)).is_err(),
            "longer than the section"
        );
        assert!(SharedMapWriter::open(sent(&map), LEN).is_ok());
        let (reader, _writer) = std::io::pipe().unwrap();
        assert!(SharedMapWriter::open(reader.into(), 64).is_err(), "a pipe");
    }
}
