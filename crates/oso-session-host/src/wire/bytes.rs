//! The plain values a frame is made of, little-endian, and the checks reading them makes: a
//! count past its limit or the bytes left, text that is not UTF-8, or bytes left over, is an
//! error.
//!
//! Must not depend on: its parent's frames.

use std::io;

use super::{Claude, End, StateDir};

/// What a frame is not, as an error.
pub(super) fn malformed(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("not a frame: {what}"))
}

/// A frame being written, its length's four bytes first, filled in at the end.
pub(super) struct Writer(Vec<u8>);

impl Writer {
    pub(super) fn frame() -> Self {
        Self(vec![0; 4])
    }

    pub(super) fn u8(&mut self, value: u8) {
        self.0.push(value);
    }

    pub(super) fn u32(&mut self, value: u32) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    pub(super) fn u64(&mut self, value: u64) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    pub(super) fn tagged_u64(&mut self, tag: u8, value: u64) {
        self.u8(tag);
        self.u64(value);
    }

    /// A count, as four bytes. Counts are within the limits, which fit.
    pub(super) fn count(&mut self, count: usize) {
        self.u32(u32::try_from(count).unwrap_or(u32::MAX));
    }

    pub(super) fn bytes(&mut self, bytes: &[u8]) {
        self.count(bytes.len());
        self.0.extend_from_slice(bytes);
    }

    pub(super) fn state_dir(&mut self, dir: StateDir) {
        self.u64(dir.device);
        self.u64(dir.inode);
    }

    pub(super) fn end(&mut self, end: End) {
        match end {
            End::Code(code) => {
                self.u8(0);
                self.u32(code.cast_unsigned());
            }
            End::Signal(signal) => {
                self.u8(1);
                self.u32(signal.cast_unsigned());
            }
            End::Unknown => {
                self.u8(2);
                self.u32(0);
            }
        }
    }

    pub(super) fn claude(&mut self, claude: Claude) {
        match claude {
            Claude::Running { pid, started_ns } => {
                self.u8(0);
                self.u32(pid);
                self.u64(started_ns);
            }
            Claude::Ended(end) => {
                self.u8(1);
                self.end(end);
            }
        }
    }

    /// The frame's bytes, with its length.
    pub(super) fn finish(mut self) -> Vec<u8> {
        let length = u32::try_from(self.0.len() - 4).unwrap_or(u32::MAX);
        self.0[..4].copy_from_slice(&length.to_le_bytes());
        self.0
    }
}

/// A frame's body being read.
pub(super) struct Reader<'a> {
    rest: &'a [u8],
}

impl<'a> Reader<'a> {
    pub(super) fn new(body: &'a [u8]) -> Self {
        Self { rest: body }
    }

    fn take(&mut self, n: usize) -> io::Result<&'a [u8]> {
        if n > self.rest.len() {
            return Err(malformed("cut short"));
        }
        let (taken, rest) = self.rest.split_at(n);
        self.rest = rest;
        Ok(taken)
    }

    pub(super) fn u8(&mut self) -> io::Result<u8> {
        Ok(self.take(1)?[0])
    }

    pub(super) fn u32(&mut self) -> io::Result<u32> {
        let bytes = self.take(4)?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    pub(super) fn u64(&mut self) -> io::Result<u64> {
        let mut value = [0; 8];
        value.copy_from_slice(self.take(8)?);
        Ok(u64::from_le_bytes(value))
    }

    pub(super) fn flag(&mut self) -> io::Result<bool> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(malformed("a flag that is neither 0 nor 1")),
        }
    }

    /// A count of at most `most`, and at most what is left, as each item takes a byte at least.
    fn count(&mut self, most: usize) -> io::Result<usize> {
        let count = usize::try_from(self.u32()?).map_err(|_| malformed("a count too big"))?;
        if count > most || count > self.rest.len() {
            return Err(malformed("a count past its limit"));
        }
        Ok(count)
    }

    pub(super) fn bytes(&mut self, most: usize) -> io::Result<Vec<u8>> {
        let length = usize::try_from(self.u32()?).map_err(|_| malformed("a length too big"))?;
        if length > most {
            return Err(malformed("bytes past their limit"));
        }
        Ok(self.take(length)?.to_vec())
    }

    pub(super) fn text(&mut self, most: usize) -> io::Result<String> {
        String::from_utf8(self.bytes(most)?).map_err(|_| malformed("text that is not UTF-8"))
    }

    /// A list of at most `most` items, each read by `item`.
    pub(super) fn list<T>(
        &mut self,
        most: usize,
        mut item: impl FnMut(&mut Self) -> io::Result<T>,
    ) -> io::Result<Vec<T>> {
        let count = self.count(most)?;
        (0..count).map(|_| item(self)).collect()
    }

    pub(super) fn state_dir(&mut self) -> io::Result<StateDir> {
        Ok(StateDir {
            device: self.u64()?,
            inode: self.u64()?,
        })
    }

    pub(super) fn end(&mut self) -> io::Result<End> {
        let kind = self.u8()?;
        let value = self.u32()?.cast_signed();
        match kind {
            0 => Ok(End::Code(value)),
            1 => Ok(End::Signal(value)),
            2 => Ok(End::Unknown),
            _ => Err(malformed("an unknown end")),
        }
    }

    pub(super) fn claude(&mut self) -> io::Result<Claude> {
        match self.u8()? {
            0 => Ok(Claude::Running {
                pid: self.u32()?,
                started_ns: self.u64()?,
            }),
            1 => Ok(Claude::Ended(self.end()?)),
            _ => Err(malformed("an unknown state of claude")),
        }
    }

    /// Fails if bytes are left.
    pub(super) fn end_of_body(&self) -> io::Result<()> {
        if self.rest.is_empty() {
            Ok(())
        } else {
            Err(malformed("bytes left over"))
        }
    }
}
