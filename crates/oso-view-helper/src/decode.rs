//! A request's answer: read the file, know its format by its bytes, check its size from its
//! header against the limits, and only then decode it, at the size that fits, into the
//! mapping (ADR 0231).
//!
//! Must not depend on: `serve`; it answers one request and knows nothing of the channel.

use std::os::fd::OwnedFd;

use oso_view::limits::{self, MAX_IMAGE_FILE};
use oso_view::message::{Format, Refusal, Reply};

use crate::file::{self, Unread};
use crate::picture::{Header, Problem};
use crate::{raster, sniff, vector};

/// Loads what the decoders read from files, before the sandbox shuts them out.
pub(crate) fn warm_up() {
    #[cfg(target_os = "macos")]
    crate::system::warm_up();
}

/// The answer to `Probe`: the file's format, size and frames.
pub(crate) fn probe(id: u64, fd: OwnedFd) -> Reply {
    let (bytes, format) = match read(fd) {
        Ok(read) => read,
        Err(refusal) => return refused(id, refusal),
    };
    match header(&bytes, format) {
        Ok(header) if !limits::allowed(header.width, header.height) => too_large(id, header),
        Ok(header) => Reply::Info {
            id,
            format,
            width: header.width,
            height: header.height,
            frames: header.frames,
            orientation: header.orientation,
        },
        Err(problem) => failed(id, problem),
    }
}

/// The answer to `Decode`: frame `frame` of the file, scaled down to fit `max_width` ×
/// `max_height`, written at the start of `out` as straight RGBA.
pub(crate) fn decode(
    id: u64,
    fd: OwnedFd,
    (max_width, max_height, frame): (u32, u32, u32),
    out: &mut [u8],
) -> Reply {
    let (bytes, format) = match read(fd) {
        Ok(read) => read,
        Err(refusal) => return refused(id, refusal),
    };
    let header = match header(&bytes, format) {
        Ok(header) => header,
        Err(problem) => return failed(id, problem),
    };
    if !limits::allowed(header.width, header.height) {
        return too_large(id, header);
    }
    if frame >= header.frames {
        return refused(id, Refusal::NoFrame);
    }
    let (width, height) = limits::fit(header.width, header.height, max_width, max_height);
    let Some(len) = limits::rgba_len(width, height) else {
        return failed(id, Problem::Memory);
    };
    let Some(out) = out.get_mut(..len) else {
        return failed(id, Problem::Memory);
    };
    let drawn = match format {
        Format::Png | Format::Jpeg | Format::Gif | Format::Webp | Format::Bmp => {
            raster::decode(&bytes, format, frame, (width, height), out)
        }
        Format::Svg => vector::decode(&bytes, (width, height), out).map(|()| 0),
        Format::Heic | Format::Tiff => system_decode(&bytes, (width, height), out).map(|()| 0),
    };
    match drawn {
        Ok(delay_ms) => Reply::Pixels {
            id,
            width,
            height,
            frame,
            delay_ms,
        },
        Err(problem) => failed(id, problem),
    }
}

/// The file's bytes and its format, or why it is refused.
fn read(fd: OwnedFd) -> Result<(Vec<u8>, Format), Refusal> {
    let bytes = match file::read(fd) {
        Ok(bytes) => bytes,
        Err(Unread::TooLarge) => return Err(Refusal::FileTooLarge),
        // A descriptor that cannot be read is no picture the helper knows.
        Err(Unread::Failed) => return Err(Refusal::Unknown),
    };
    debug_assert!(bytes.len() as u64 <= MAX_IMAGE_FILE);
    let format = sniff::format(&bytes).ok_or(Refusal::Unknown)?;
    Ok((bytes, format))
}

/// The header of `bytes`, which hold `format`.
fn header(bytes: &[u8], format: Format) -> Result<Header, Problem> {
    match format {
        Format::Png | Format::Jpeg | Format::Gif | Format::Webp | Format::Bmp => {
            raster::header(bytes, format)
        }
        Format::Svg => vector::header(bytes),
        Format::Heic | Format::Tiff => system_header(bytes),
    }
}

#[cfg(target_os = "macos")]
fn system_header(bytes: &[u8]) -> Result<Header, Problem> {
    crate::system::header(bytes)
}

#[cfg(not(target_os = "macos"))]
fn system_header(_bytes: &[u8]) -> Result<Header, Problem> {
    Err(Problem::Unknown)
}

#[cfg(target_os = "macos")]
fn system_decode(bytes: &[u8], size: (u32, u32), out: &mut [u8]) -> Result<(), Problem> {
    crate::system::decode(bytes, size, out)
}

#[cfg(not(target_os = "macos"))]
fn system_decode(_bytes: &[u8], _size: (u32, u32), _out: &mut [u8]) -> Result<(), Problem> {
    Err(Problem::Unknown)
}

fn too_large(id: u64, header: Header) -> Reply {
    refused(
        id,
        Refusal::TooLarge {
            width: header.width,
            height: header.height,
        },
    )
}

fn refused(id: u64, refusal: Refusal) -> Reply {
    Reply::Refused { id, refusal }
}

fn failed(id: u64, problem: Problem) -> Reply {
    match problem {
        Problem::Unknown => refused(id, Refusal::Unknown),
        Problem::Memory => refused(id, Refusal::Memory),
        Problem::NoFrame => refused(id, Refusal::NoFrame),
        Problem::Broken => Reply::Failed { id },
    }
}

#[cfg(test)]
mod orientation_tests;
#[cfg(test)]
mod tests;
