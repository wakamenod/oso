//! The bytes of the few calls that the helper makes to an Android emulator's interface, which are
//! gRPC's frames around protobuf's messages (ADR 0380, step 3), written and read by hand.
//!
//! Must not depend on: how they get there, or which emulator is spoken to.
//!
//! - What is read may be anything. A length is checked before there is room for it, and a picture
//!   counts only if its pixels are as many as its size says.
//! - A field that this does not know is passed over, as protobuf has it.

use std::io::{self, Read};
use std::ops::Range;

use oso_device::limits::{BYTES_PER_PIXEL, MAX_FRAME, MAX_SIDE};

/// Bytes a pixel as they come: red, green, blue.
pub(super) const PIXEL: usize = 3;

/// The most bytes of a message with a picture: the pixels of the largest frame oso takes, and what
/// is said beside them.
pub(super) const MAX_PICTURE: usize = MAX_FRAME / BYTES_PER_PIXEL as usize * PIXEL + 1024;

/// The most bytes of a message with one picture to save, as a PNG.
pub(super) const MAX_PNG: usize = 64 << 20;

/// The most bytes of any other message.
pub(super) const MAX_ANSWER: usize = 64 << 10;

/// `message` as gRPC sends it: not compressed, with its length.
pub(super) fn framed(message: &[u8]) -> Vec<u8> {
    let len = u32::try_from(message.len()).unwrap_or(u32::MAX);
    [&[0][..], &len.to_be_bytes(), message].concat()
}

/// Reads the next message from `from` into `into`, over what is there. False at the end.
///
/// # Errors
///
/// If it is compressed, longer than `most` or cut short, or cannot be read.
pub(super) fn next(from: &mut impl Read, into: &mut Vec<u8>, most: usize) -> io::Result<bool> {
    into.clear();
    let mut head = Vec::with_capacity(5);
    from.by_ref().take(5).read_to_end(&mut head)?;
    let len = match head[..] {
        [] => return Ok(false),
        [0, a, b, c, d] => u32::from_be_bytes([a, b, c, d]) as usize,
        _ => return Err(io::ErrorKind::InvalidData.into()),
    };
    if len > most {
        return Err(io::ErrorKind::InvalidData.into());
    }
    into.reserve_exact(len);
    if from.by_ref().take(len as u64).read_to_end(into)? < len {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(true)
}

/// Asks for pictures that fit in `width` × `height`, red, green and blue.
pub(super) fn pictures((width, height): (u32, u32)) -> Vec<u8> {
    [number(1, 2), number(3, width), number(4, height)].concat()
}

/// The PNG in `message`, the answer to a call for one picture at the screen's own size, which asks for
/// nothing in particular. `None` if there is none.
pub(super) fn png(message: &[u8]) -> Option<&[u8]> {
    let mut png = None;
    let mut fields = Fields(message);
    while let Some((field, value)) = fields.next()? {
        if let (4, Value::Bytes(bytes)) = (field, value) {
            png = Some(bytes);
        }
    }
    png.filter(|png| png.starts_with(b"\x89PNG\r\n\x1a\n"))
}

/// Asks the emulator to shut down, as closing its window does.
pub(super) fn shut_down() -> Vec<u8> {
    number(1, 5)
}

/// Whether `status`, what the emulator says of itself, says that its device has started; `None` if
/// it is no such message.
pub(super) fn has_started(status: &[u8]) -> Option<bool> {
    let mut started = false;
    let mut fields = Fields(status);
    while let Some((field, value)) = fields.next()? {
        if let (3, Value::Number(is)) = (field, value) {
            started = is != 0;
        }
    }
    Some(started)
}

/// A picture's size, and where its pixels are in its message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Picture {
    pub(super) width: usize,
    pub(super) height: usize,
    pub(super) pixels: Range<usize>,
}

/// The picture in `message`, if there is a whole one.
pub(super) fn picture(message: &[u8]) -> Option<Picture> {
    let (mut size, mut pixels) = ((0, 0), 0..0);
    let mut fields = Fields(message);
    while let Some((field, value)) = fields.next()? {
        match (field, value) {
            (1, Value::Bytes(format)) => size = size_of(format)?,
            (4, Value::Bytes(bytes)) => {
                let end = message.len() - fields.0.len();
                pixels = end - bytes.len()..end;
            }
            _ => {}
        }
    }
    let side = |side: u64| {
        let side = u32::try_from(side).ok();
        side.filter(|side| (1..=MAX_SIDE).contains(side))
            .map(|side| side as usize)
    };
    let (width, height) = (side(size.0)?, side(size.1)?);
    (pixels.len() == width * height * PIXEL).then_some(Picture {
        width,
        height,
        pixels,
    })
}

/// The width and height that a picture's format names.
fn size_of(format: &[u8]) -> Option<(u64, u64)> {
    let mut size = (0, 0);
    let mut fields = Fields(format);
    while let Some((field, value)) = fields.next()? {
        match (field, value) {
            (3, Value::Number(width)) => size.0 = width,
            (4, Value::Number(height)) => size.1 = height,
            _ => {}
        }
    }
    Some(size)
}

/// The field `field` with this number, or nothing for 0, which goes without saying.
fn number(field: u8, value: u32) -> Vec<u8> {
    if value == 0 {
        return Vec::new();
    }
    let mut bytes = vec![field << 3];
    let mut left = value;
    while left > 0x7f {
        bytes.push(left.to_le_bytes()[0] | 0x80);
        left >>= 7;
    }
    bytes.push(left.to_le_bytes()[0]);
    bytes
}

enum Value<'a> {
    Number(u64),
    Bytes(&'a [u8]),
    /// Of a kind that nothing here is of.
    Other,
}

/// A message's fields, one after another.
struct Fields<'a>(&'a [u8]);

impl<'a> Fields<'a> {
    /// The next one: `Some(None)` at the end, `None` if the bytes are no message.
    #[expect(clippy::option_option, reason = "`?` passes on what is no message")]
    fn next(&mut self) -> Option<Option<(u64, Value<'a>)>> {
        if self.0.is_empty() {
            return Some(None);
        }
        let tag = self.varint()?;
        let value = match tag & 7 {
            0 => Value::Number(self.varint()?),
            1 => self.take(8).map(|_| Value::Other)?,
            2 => {
                let len = usize::try_from(self.varint()?).ok()?;
                Value::Bytes(self.take(len)?)
            }
            5 => self.take(4).map(|_| Value::Other)?,
            _ => return None,
        };
        Some(Some((tag >> 3, value)))
    }

    fn take(&mut self, len: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(len)?;
        self.0 = rest;
        Some(taken)
    }

    fn varint(&mut self) -> Option<u64> {
        let mut number = 0;
        for shift in (0..64).step_by(7) {
            let byte = *self.take(1)?.first()?;
            number |= u64::from(byte & 0x7f) << shift;
            if byte < 0x80 {
                return Some(number);
            }
        }
        None
    }
}

#[cfg(test)]
pub(super) mod tests;
