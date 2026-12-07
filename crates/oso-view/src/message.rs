//! The messages between oso and the view helper (ADR 0231), and their bytes.
//!
//! Must not depend on: `channel`; plain data.
//!
//! - A message is its length, 4 bytes, then a tag byte and fixed fields, all little-endian.
//!   The length counts the tag and the fields, and is at most [`MAX_MESSAGE`].
//! - One request is in flight at a time, and each brings exactly one descriptor: the shared
//!   mapping with [`Request::Hello`], the file with the others. A reply brings none.
//! - Reading takes any bytes: what is not a whole, known message is an error, never a panic.
//! - A pixels reply may claim no more than the mapping holds, by the limits.
//! - A PDF's outline and page labels come back in the mapping too, as a list whose bytes
//!   `lists` writes and reads, each entry within the limits (ADR 0231, step 5); so does a
//!   page's text, with each character's box, whose bytes `text` writes and reads (step 6).

use crate::limits;

mod lists;
mod text;

pub use lists::{OutlineEntry, read_labels, read_outline, write_labels, write_outline};
pub use text::{CharBox, PageText, read_text, write_text};

/// The most bytes of a message after its length.
pub const MAX_MESSAGE: usize = 64;

/// The version of these messages, which [`Request::Hello`] carries. Raise it with any change to
/// a message's bytes or meaning: an oso and a helper of different builds then fail plainly, as
/// after an install that replaced the helper beside a running oso.
pub const PROTOCOL_VERSION: u32 = 4;

/// What oso asks the helper. Each brings one descriptor with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    /// The first message: the protocol's `version` and the shared mapping, of `map_len` bytes.
    Hello { version: u32, map_len: u32 },
    /// Read the file's header only: its format, size and frames.
    Probe { id: u64 },
    /// Decode one frame of the file, scaled down to fit `max_width` × `max_height`, into the
    /// mapping as RGBA.
    Decode {
        id: u64,
        max_width: u32,
        max_height: u32,
        frame: u32,
    },
    /// A PDF's page `page`, from 0: the size it shows at and its turn.
    Page { id: u64, page: u32 },
    /// A PDF's outline, into the mapping.
    Outline { id: u64 },
    /// Each of a PDF's pages' labels, into the mapping.
    Labels { id: u64 },
    /// A PDF's page `page`'s text, from 0, with each character's box, into the mapping.
    Text { id: u64, page: u32 },
}

/// What a file holds, by its bytes, not its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Png,
    Jpeg,
    Gif,
    Webp,
    Bmp,
    Svg,
    Heic,
    Tiff,
    Pdf,
}

/// Why a picture was not decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// Not a format the helper reads, here.
    Unknown,
    /// Its header gives a size past the limits; the buffer says that size.
    TooLarge { width: u32, height: u32 },
    /// The file is longer than [`limits::MAX_IMAGE_FILE`], or a PDF than
    /// [`limits::MAX_PDF_FILE`].
    FileTooLarge,
    /// No such frame, or no such page of a PDF.
    NoFrame,
    /// Decoding it would take more memory than the helper may.
    Memory,
    /// A PDF of more pages than [`limits::MAX_PAGES`].
    TooManyPages,
    /// A PDF encrypted with a password needed to read it.
    Locked,
}

/// What the helper answers a request with, naming its id. [`Request::Hello`] gets
/// [`Reply::Ready`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reply {
    Ready,
    /// The picture's format, its size as stored, its frames, and the EXIF orientation it says
    /// it is shown in, 1 to 8: 1 for none, as for every format but JPEG and for one whose
    /// decoder turns it itself (ADR 0231).
    Info {
        id: u64,
        format: Format,
        width: u32,
        height: u32,
        frames: u32,
        orientation: u8,
    },
    /// The frame's pixels are at the start of the mapping, `width` × `height` RGBA, straight
    /// alpha, rows top to bottom with no gap. `delay_ms` is how long an animation's frame shows.
    Pixels {
        id: u64,
        width: u32,
        height: u32,
        frame: u32,
        delay_ms: u32,
    },
    Refused {
        id: u64,
        refusal: Refusal,
    },
    /// The file could not be read: damaged, cut short, or the decoder failed.
    Failed {
        id: u64,
    },
    /// A PDF's page `page`: `width` × `height` points as it shows, after its own turn, which is
    /// `turns` quarter turns clockwise, 0 to 3.
    Page {
        id: u64,
        page: u32,
        width: u32,
        height: u32,
        turns: u8,
    },
    /// A list of `count` entries is at the start of the mapping, `len` bytes: the outline, the
    /// labels or the page's characters asked for, read with [`read_outline`], [`read_labels`]
    /// or [`read_text`].
    Listed {
        id: u64,
        len: u32,
        count: u32,
    },
}

/// Why bytes are not a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// Shorter than its length says, or than its tag needs.
    Short,
    /// Longer than its tag needs, or than [`MAX_MESSAGE`].
    Long,
    /// A tag or a field's value that no message has.
    Unknown,
    /// Pixels that would not fit in the mapping, or a zero size.
    Bounds,
}

impl Request {
    /// Its bytes, with their length first.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Writer::default();
        match *self {
            Self::Hello { version, map_len } => out.u8(1).u32(version).u32(map_len),
            Self::Probe { id } => out.u8(2).u64(id),
            Self::Decode {
                id,
                max_width,
                max_height,
                frame,
            } => out.u8(3).u64(id).u32(max_width).u32(max_height).u32(frame),
            Self::Page { id, page } => out.u8(4).u64(id).u32(page),
            Self::Outline { id } => out.u8(5).u64(id),
            Self::Labels { id } => out.u8(6).u64(id),
            Self::Text { id, page } => out.u8(7).u64(id).u32(page),
        };
        out.finish()
    }

    /// The request in `body`, the bytes after the length.
    pub fn decode(body: &[u8]) -> Result<Self, Error> {
        let mut read = Reader::new(body)?;
        let request = match read.u8()? {
            1 => Self::Hello {
                version: read.u32()?,
                map_len: read.u32()?,
            },
            2 => Self::Probe { id: read.u64()? },
            3 => Self::Decode {
                id: read.u64()?,
                max_width: read.u32()?,
                max_height: read.u32()?,
                frame: read.u32()?,
            },
            4 => Self::Page {
                id: read.u64()?,
                page: read.u32()?,
            },
            5 => Self::Outline { id: read.u64()? },
            6 => Self::Labels { id: read.u64()? },
            7 => Self::Text {
                id: read.u64()?,
                page: read.u32()?,
            },
            _ => return Err(Error::Unknown),
        };
        read.end()?;
        Ok(request)
    }

    /// The id a reply to it names; none for [`Request::Hello`].
    pub fn id(&self) -> Option<u64> {
        match *self {
            Self::Hello { .. } => None,
            Self::Probe { id }
            | Self::Decode { id, .. }
            | Self::Page { id, .. }
            | Self::Outline { id }
            | Self::Labels { id }
            | Self::Text { id, .. } => Some(id),
        }
    }
}

impl Format {
    fn code(self) -> u8 {
        match self {
            Self::Png => 1,
            Self::Jpeg => 2,
            Self::Gif => 3,
            Self::Webp => 4,
            Self::Bmp => 5,
            Self::Svg => 6,
            Self::Heic => 7,
            Self::Tiff => 8,
            Self::Pdf => 9,
        }
    }

    fn from_code(code: u8) -> Result<Self, Error> {
        Ok(match code {
            1 => Self::Png,
            2 => Self::Jpeg,
            3 => Self::Gif,
            4 => Self::Webp,
            5 => Self::Bmp,
            6 => Self::Svg,
            7 => Self::Heic,
            8 => Self::Tiff,
            9 => Self::Pdf,
            _ => return Err(Error::Unknown),
        })
    }
}

impl Reply {
    /// Its bytes, with their length first.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Writer::default();
        match *self {
            Self::Ready => out.u8(1),
            Self::Info {
                id,
                format,
                width,
                height,
                frames,
                orientation,
            } => (out.u8(2).u64(id).u8(format.code()))
                .u32(width)
                .u32(height)
                .u32(frames)
                .u8(orientation),
            Self::Pixels {
                id,
                width,
                height,
                frame,
                delay_ms,
            } => (out.u8(3).u64(id).u32(width).u32(height))
                .u32(frame)
                .u32(delay_ms),
            Self::Refused { id, refusal } => {
                let out = out.u8(4).u64(id);
                match refusal {
                    Refusal::Unknown => out.u8(1),
                    Refusal::TooLarge { width, height } => out.u8(2).u32(width).u32(height),
                    Refusal::FileTooLarge => out.u8(3),
                    Refusal::NoFrame => out.u8(4),
                    Refusal::Memory => out.u8(5),
                    Refusal::TooManyPages => out.u8(6),
                    Refusal::Locked => out.u8(7),
                }
            }
            Self::Failed { id } => out.u8(5).u64(id),
            Self::Page {
                id,
                page,
                width,
                height,
                turns,
            } => (out.u8(6).u64(id).u32(page).u32(width))
                .u32(height)
                .u8(turns),
            Self::Listed { id, len, count } => out.u8(7).u64(id).u32(len).u32(count),
        };
        out.finish()
    }

    /// The reply in `body`, the bytes after the length. Pixels that would not fit in the
    /// mapping, or of no size, are an error: oso never reads past what a reply may claim.
    pub fn decode(body: &[u8]) -> Result<Self, Error> {
        let mut read = Reader::new(body)?;
        let reply = match read.u8()? {
            1 => Self::Ready,
            2 => Self::Info {
                id: read.u64()?,
                format: Format::from_code(read.u8()?)?,
                width: read.u32()?,
                height: read.u32()?,
                frames: read.u32()?,
                orientation: match read.u8()? {
                    code @ 1..=8 => code,
                    _ => return Err(Error::Unknown),
                },
            },
            3 => {
                let (id, width, height) = (read.u64()?, read.u32()?, read.u32()?);
                if width == 0 || height == 0 || limits::rgba_len(width, height).is_none() {
                    return Err(Error::Bounds);
                }
                Self::Pixels {
                    id,
                    width,
                    height,
                    frame: read.u32()?,
                    delay_ms: read.u32()?,
                }
            }
            4 => {
                let id = read.u64()?;
                let refusal = match read.u8()? {
                    1 => Refusal::Unknown,
                    2 => Refusal::TooLarge {
                        width: read.u32()?,
                        height: read.u32()?,
                    },
                    3 => Refusal::FileTooLarge,
                    4 => Refusal::NoFrame,
                    5 => Refusal::Memory,
                    6 => Refusal::TooManyPages,
                    7 => Refusal::Locked,
                    _ => return Err(Error::Unknown),
                };
                Self::Refused { id, refusal }
            }
            5 => Self::Failed { id: read.u64()? },
            6 => {
                let (id, page, width, height) =
                    (read.u64()?, read.u32()?, read.u32()?, read.u32()?);
                if width == 0 || height == 0 {
                    return Err(Error::Bounds);
                }
                let turns = match read.u8()? {
                    turns @ 0..=3 => turns,
                    _ => return Err(Error::Unknown),
                };
                Self::Page {
                    id,
                    page,
                    width,
                    height,
                    turns,
                }
            }
            7 => {
                let (id, len, count) = (read.u64()?, read.u32()?, read.u32()?);
                if usize::try_from(len).map_or(true, |len| len > limits::MAP_LEN) {
                    return Err(Error::Bounds);
                }
                Self::Listed { id, len, count }
            }
            _ => return Err(Error::Unknown),
        };
        read.end()?;
        Ok(reply)
    }

    /// The id of the request it answers; none for [`Reply::Ready`].
    pub fn id(&self) -> Option<u64> {
        match *self {
            Self::Ready => None,
            Self::Info { id, .. }
            | Self::Pixels { id, .. }
            | Self::Refused { id, .. }
            | Self::Failed { id }
            | Self::Page { id, .. }
            | Self::Listed { id, .. } => Some(id),
        }
    }
}

/// The length of the message whose first 4 bytes are `head`, if it may be read.
pub fn body_len(head: [u8; 4]) -> Result<usize, Error> {
    let len = usize::try_from(u32::from_le_bytes(head)).map_err(|_| Error::Long)?;
    match len {
        0 => Err(Error::Short),
        len if len > MAX_MESSAGE => Err(Error::Long),
        len => Ok(len),
    }
}

#[derive(Default)]
struct Writer(Vec<u8>);

impl Writer {
    fn u8(&mut self, value: u8) -> &mut Self {
        self.0.push(value);
        self
    }

    fn u32(&mut self, value: u32) -> &mut Self {
        self.0.extend_from_slice(&value.to_le_bytes());
        self
    }

    fn u64(&mut self, value: u64) -> &mut Self {
        self.0.extend_from_slice(&value.to_le_bytes());
        self
    }

    fn finish(self) -> Vec<u8> {
        // Every message is a few dozen bytes: its length fits.
        let len = u32::try_from(self.0.len()).unwrap_or(u32::MAX);
        let mut out = Vec::with_capacity(4 + self.0.len());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&self.0);
        out
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn new(body: &'a [u8]) -> Result<Self, Error> {
        if body.len() > MAX_MESSAGE {
            return Err(Error::Long);
        }
        Ok(Self(body))
    }

    fn take<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        let (head, rest) = self.0.split_first_chunk::<N>().ok_or(Error::Short)?;
        self.0 = rest;
        Ok(*head)
    }

    fn u8(&mut self) -> Result<u8, Error> {
        self.take::<1>().map(|[byte]| byte)
    }

    fn u32(&mut self) -> Result<u32, Error> {
        self.take().map(u32::from_le_bytes)
    }

    fn u64(&mut self) -> Result<u64, Error> {
        self.take().map(u64::from_le_bytes)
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
