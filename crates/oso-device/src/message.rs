//! What oso and the device helper say to each other (ADR 0357, step 2), and its bytes.
//!
//! Must not depend on: `channel` or `client`; plain data.
//!
//! - A message is its length, 4 bytes, then a tag byte and its fields, all little-endian. The
//!   length counts the tag and the fields, and is at most [`MAX_MESSAGE`].
//! - The helper speaks first: [`Told::Hello`], then [`Told::Size`]. oso answers each size with
//!   [`Asked::Memory`], which alone brings a descriptor. All its places are the helper's then.
//! - The helper writes a frame into a place it has and says so with [`Told::Frame`]; the place is
//!   oso's until [`Asked::Free`] gives it back. With none left the helper waits, and the frames
//!   meanwhile are not sent.
//! - When a device turns, its frames have another size, and the helper says it. From then on it
//!   writes nothing, and a [`Asked::Free`] that still comes is of the old memory, until the new
//!   memory comes. It says no other size before that.
//! - Reading takes any bytes: what is not a whole, known message is an error, never a panic.

use crate::limits::{Layout, MAX_WORDS};

/// The most bytes of a message after its length.
pub const MAX_MESSAGE: usize = 256;

/// The version of these messages, which [`Told::Hello`] carries. Raise it with any change to a
/// message's bytes or meaning: an oso and a helper of different builds then part plainly, as
/// after an install that replaced the helper beside a running oso.
pub const PROTOCOL_VERSION: u32 = 1;

/// What the helper tells oso.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Told {
    /// The first message: the protocol's version.
    Hello { version: u32 },
    /// The size of the frames to come: after the hello, and when the device turns.
    Size(Layout),
    /// A whole frame is in this place, which is oso's now.
    Frame { place: u8 },
    /// The device is off.
    Off,
    /// There is no such device any more.
    Gone,
    /// What this Xcode has no more, by its name, such as a class.
    Missing(Words),
    /// Why there is no picture.
    Failed(Words),
}

/// What oso asks of the helper.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    /// The memory for the frames of the size just told, of `len` bytes. It brings the one
    /// descriptor.
    Memory { len: u32 },
    /// The frame in this place is copied: the place is the helper's again.
    Free { place: u8 },
}

/// Words of the helper's: at most [`MAX_WORDS`] bytes, with no control character.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Words(String);

impl Words {
    /// `text` without its control characters, cut at a character's edge.
    pub fn new(text: &str) -> Self {
        let mut words = String::new();
        for c in text.chars().filter(|c| !c.is_control()) {
            if words.len() + c.len_utf8() > MAX_WORDS {
                break;
            }
            words.push(c);
        }
        Self(words)
    }

    /// The words.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Why bytes are not a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// Shorter than its length says, or than its tag needs.
    Short,
    /// Longer than its tag needs, or than [`MAX_MESSAGE`].
    Long,
    /// A tag that no message has.
    Unknown,
    /// A size or a place past the limits.
    Bounds,
    /// Words that are not UTF-8.
    Text,
}

impl Told {
    /// Its bytes, with their length first.
    pub fn encode(&self) -> Vec<u8> {
        let (tag, fields) = match self {
            Self::Hello { version } => (1, version.to_le_bytes().to_vec()),
            Self::Size(layout) => {
                let sides = [layout.width(), layout.height(), layout.stride()];
                (2, sides.into_iter().flat_map(u32::to_le_bytes).collect())
            }
            Self::Frame { place } => (3, vec![*place]),
            Self::Off => (4, Vec::new()),
            Self::Gone => (5, Vec::new()),
            Self::Missing(words) => (6, words.0.clone().into_bytes()),
            Self::Failed(words) => (7, words.0.clone().into_bytes()),
        };
        framed(tag, &fields)
    }

    /// The message in `body`, the bytes after the length.
    ///
    /// # Errors
    ///
    /// If it is no whole message, or its size or place is past the limits.
    pub fn decode(body: &[u8]) -> Result<Self, Error> {
        let (tag, mut read) = Reader::new(body)?;
        let told = match tag {
            1 => Self::Hello {
                version: read.u32()?,
            },
            2 => {
                let (width, height, stride) = (read.u32()?, read.u32()?, read.u32()?);
                Self::Size(Layout::new(width, height, stride).ok_or(Error::Bounds)?)
            }
            3 => Self::Frame {
                place: read.place()?,
            },
            4 => Self::Off,
            5 => Self::Gone,
            6 => Self::Missing(read.words()?),
            7 => Self::Failed(read.words()?),
            _ => return Err(Error::Unknown),
        };
        read.end()?;
        Ok(told)
    }
}

impl Asked {
    /// Its bytes, with their length first.
    pub fn encode(self) -> Vec<u8> {
        match self {
            Self::Memory { len } => framed(1, &len.to_le_bytes()),
            Self::Free { place } => framed(2, &[place]),
        }
    }

    /// The message in `body`, the bytes after the length.
    ///
    /// # Errors
    ///
    /// If it is no whole message, or its place is past the limits.
    pub fn decode(body: &[u8]) -> Result<Self, Error> {
        let (tag, mut read) = Reader::new(body)?;
        let asked = match tag {
            1 => Self::Memory { len: read.u32()? },
            2 => Self::Free {
                place: read.place()?,
            },
            _ => return Err(Error::Unknown),
        };
        read.end()?;
        Ok(asked)
    }
}

/// The length of the message whose first 4 bytes are `head`, if it may be read.
///
/// # Errors
///
/// If the length is 0 or past [`MAX_MESSAGE`].
pub fn body_len(head: [u8; 4]) -> Result<usize, Error> {
    match usize::try_from(u32::from_le_bytes(head)) {
        Ok(0) => Err(Error::Short),
        Ok(len) if len <= MAX_MESSAGE => Ok(len),
        _ => Err(Error::Long),
    }
}

/// A message's bytes: its length, its tag and its fields, which are at most [`MAX_WORDS`].
fn framed(tag: u8, fields: &[u8]) -> Vec<u8> {
    let len = u32::try_from(1 + fields.len()).unwrap_or(u32::MAX);
    let mut out = Vec::with_capacity(5 + fields.len());
    out.extend_from_slice(&len.to_le_bytes());
    out.push(tag);
    out.extend_from_slice(fields);
    out
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    /// `body`'s tag, and a reader of what follows it.
    fn new(body: &'a [u8]) -> Result<(u8, Self), Error> {
        if body.len() > MAX_MESSAGE {
            return Err(Error::Long);
        }
        let (&tag, fields) = body.split_first().ok_or(Error::Short)?;
        Ok((tag, Self(fields)))
    }

    fn take<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        let (head, rest) = self.0.split_first_chunk::<N>().ok_or(Error::Short)?;
        self.0 = rest;
        Ok(*head)
    }

    fn u32(&mut self) -> Result<u32, Error> {
        self.take().map(u32::from_le_bytes)
    }

    fn place(&mut self) -> Result<u8, Error> {
        let [place] = self.take()?;
        if place < crate::limits::PLACES {
            Ok(place)
        } else {
            Err(Error::Bounds)
        }
    }

    /// All that is left, as words.
    fn words(&mut self) -> Result<Words, Error> {
        let text = std::str::from_utf8(std::mem::take(&mut self.0)).map_err(|_| Error::Text)?;
        Ok(Words::new(text))
    }

    fn end(&self) -> Result<(), Error> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(Error::Long)
        }
    }
}

#[cfg(test)]
mod tests;
