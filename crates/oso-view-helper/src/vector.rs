//! SVG through `resvg` (ADR 0231): parsed with no text, no fonts, and no image it names, so
//! it reads no file and no other format, then drawn at the size that fits.
//!
//! Must not depend on: `serve`, `decode`, `raster` or `system`.

use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{ImageHrefResolver, Options, Tree};

use crate::picture::{Header, Problem, demultiply};

/// The size of the SVG in `bytes`, in pixels, rounded up.
pub(crate) fn header(bytes: &[u8]) -> Result<Header, Problem> {
    let tree = parse(bytes)?;
    let size = tree.size();
    Ok(Header {
        // Saturating: a size past `u32` is refused by the limits.
        width: size.width().ceil() as u32,
        height: size.height().ceil() as u32,
        frames: 1,
        orientation: 1,
    })
}

/// Draws the SVG in `bytes` at `width` × `height` into `out`, as straight RGBA.
pub(crate) fn decode(
    bytes: &[u8],
    (width, height): (u32, u32),
    out: &mut [u8],
) -> Result<(), Problem> {
    let tree = parse(bytes)?;
    let size = tree.size();
    let mut pixmap = Pixmap::new(width, height).ok_or(Problem::Memory)?;
    let transform =
        Transform::from_scale(width as f32 / size.width(), height as f32 / size.height());
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    let drawn = pixmap.data();
    if drawn.len() != out.len() {
        return Err(Problem::Memory);
    }
    out.copy_from_slice(drawn);
    demultiply(out);
    Ok(())
}

fn parse(bytes: &[u8]) -> Result<Tree, Problem> {
    Tree::from_data(bytes, &options()).map_err(|_| Problem::Broken)
}

/// Parsing options that resolve no image: neither a file it names nor data it holds, which
/// could be another format or another SVG.
fn options() -> Options<'static> {
    Options {
        resources_dir: None,
        image_href_resolver: ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..Options::default()
    }
}
