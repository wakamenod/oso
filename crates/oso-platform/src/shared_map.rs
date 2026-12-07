//! Memory shared with a child, for the pixels the view helper decodes (ADR 0231): memory that
//! no name reaches and whose size cannot change, mapped by both processes.
//!
//! Must not depend on: `clipboard`, `control`, `process`, `text` or `window`; what the bytes
//! mean is the caller's.
//!
//! - Each side has its own type, so the reading side cannot borrow the mapping as a slice.
//! - [`SharedMap`] is oso's, the side that reads, mapped read-only. [`SharedMap::create`] makes
//!   the memory: on macOS a POSIX shared memory object under a random name, unlinked at once and
//!   sized once, after which macOS refuses to resize it; on Linux a `memfd`, sealed against
//!   growing and shrinking (`unix`); on Windows a section backed by the page file, which no
//!   name reaches and whose size never changes (`windows`, ADR 0251). Then only descriptors or
//!   handles reach it, and nothing the helper does can shrink it under oso's reads, which would
//!   end oso with `SIGBUS`, as a regular file would let it. The helper, which may be hostile, can write into it at any time, so no Rust
//!   reference into it is ever made here: [`SharedMap::copy_out`] copies bytes through raw
//!   pointers, and a torn copy is only wrong pixels.
//! - [`SharedMapWriter`] is the helper's, the side that alone writes. [`SharedMapWriter::open`]
//!   maps the descriptor or handle oso sent, and [`SharedMapWriter::bytes_mut`] lends it as a slice,
//!   which is sound because oso never writes into it.
//!
//! On Windows the section goes to the helper by duplication: [`SharedMap::send_to`] gives it
//! mapping rights alone. On Unix other than macOS and Linux, [`SharedMap::create`] fails.

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

use std::io;
use std::ptr::NonNull;

#[cfg(unix)]
use unix as imp;
#[cfg(windows)]
use windows as imp;

/// The most a mapping may hold: 1 GiB, far past what any caller asks for, so that a length
/// read from elsewhere cannot ask for the whole address space.
pub const MAX_LEN: usize = 1 << 30;

/// The reading side of a mapping of a file that only descriptors reach: oso's. It never
/// writes into the mapping and never borrows it, as the other side may write at any time.
#[derive(Debug)]
pub struct SharedMap(Mapping);

/// The writing side of a mapping that [`SharedMap::create`] made in another process: the view
/// helper's. Only this side writes into it.
#[derive(Debug)]
pub struct SharedMapWriter(Mapping);

/// A mapping of `len` bytes at `start` of `file`, unmapped when dropped.
#[derive(Debug)]
struct Mapping {
    start: NonNull<u8>,
    len: usize,
    file: imp::File,
}

// SAFETY: the mapping is plain memory owned by this value: moving it to another thread moves
// the pointer and the descriptor or handle, and nothing about either is tied to a thread.
unsafe impl Send for Mapping {}

impl SharedMap {
    /// Makes shared memory of `len` bytes, whose size cannot change, and maps it read-only.
    /// On Unix its descriptor is close-on-exec, sent to the helper with `AsFd`; on Windows its
    /// handle is not inheritable, sent with `send_to`.
    ///
    /// # Errors
    ///
    /// If `len` is 0 or past [`MAX_LEN`], if the system is not macOS, Linux or Windows, or the
    /// memory cannot be made, sized or mapped.
    pub fn create(len: usize) -> io::Result<Self> {
        check_len(len)?;
        let file = imp::make(len)?;
        Mapping::new(file, len, Access::Read).map(Self)
    }

    /// How many bytes the mapping holds.
    pub fn len(&self) -> usize {
        self.0.len
    }

    /// Always false: a mapping holds at least one byte.
    pub fn is_empty(&self) -> bool {
        false
    }

    /// Copies `len` bytes at `offset` into `out`, which it clears first. None, with `out`
    /// left empty, if they do not all lie inside the mapping. The other process may be writing
    /// meanwhile, which can tear what is copied but reaches nothing past the mapping.
    pub fn copy_out(&self, offset: usize, len: usize, out: &mut Vec<u8>) -> Option<()> {
        out.clear();
        let end = offset.checked_add(len)?;
        if end > self.0.len {
            return None;
        }
        out.reserve_exact(len);
        // SAFETY: `offset..end` lies inside the mapping, which stays mapped while `self` is
        // borrowed, and `out` has room for `len` bytes after `reserve_exact`, in an allocation
        // of its own; bytes are copied through raw pointers, so no reference to memory the
        // other process may change is made.
        unsafe {
            std::ptr::copy_nonoverlapping(self.0.start.as_ptr().add(offset), out.as_mut_ptr(), len);
            out.set_len(len);
        }
        Some(())
    }
}

impl SharedMapWriter {
    /// How many bytes the mapping holds.
    pub fn len(&self) -> usize {
        self.0.len
    }

    /// Always false: a mapping holds at least one byte.
    pub fn is_empty(&self) -> bool {
        false
    }

    /// The whole mapping, to write a reply's pixels into. Sound because this side alone writes:
    /// oso only copies out of it ([`SharedMap::copy_out`]) and never borrows it.
    pub fn bytes_mut(&mut self) -> &mut [u8] {
        // SAFETY: the mapping holds `len` bytes, readable and writable, for as long as `self`
        // lives; `&mut self` keeps any other borrow of it in this process away, and the one
        // other process that maps it, oso, never writes into it.
        unsafe { std::slice::from_raw_parts_mut(self.0.start.as_ptr(), self.0.len) }
    }
}

/// What a side may do with the mapping: oso's only reads it, so not even a mistake of its own
/// writes into it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Access {
    Read,
    Write,
}

fn check_len(len: usize) -> io::Result<()> {
    if len == 0 || len > MAX_LEN {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a shared mapping holds 1 byte to 1 GiB",
        ));
    }
    Ok(())
}
