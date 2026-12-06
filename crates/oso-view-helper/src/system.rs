//! HEIC, HEIF and TIFF through the system's ImageIO, on macOS (ADR 0231), whose bindings
//! live in `oso_platform::image_io`.
//!
//! Must not depend on: `serve`, `decode`, `raster` or `vector`.

use oso_platform::image_io;

use crate::picture::{Header, Problem, demultiply};

/// Loads ImageIO's decoders before the sandbox.
pub(crate) fn warm_up() {
    image_io::warm_up();
}

/// The picture's size, turned as its orientation says, from its header.
pub(crate) fn header(bytes: &[u8]) -> Result<Header, Problem> {
    let (width, height) = image_io::size(bytes).ok_or(Problem::Broken)?;
    Ok(Header {
        width,
        height,
        frames: 1,
        // ImageIO gives it turned already, as its orientation says.
        orientation: 1,
    })
}

/// Draws the picture at `width` × `height` into `out`, as straight RGBA.
pub(crate) fn decode(
    bytes: &[u8],
    (width, height): (u32, u32),
    out: &mut [u8],
) -> Result<(), Problem> {
    image_io::decode_into(bytes, width, height, out).ok_or(Problem::Broken)?;
    demultiply(out);
    Ok(())
}
