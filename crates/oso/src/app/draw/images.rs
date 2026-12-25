//! A picture's window in a frame (ADR 0231, steps 4a and 4b): where a tiled window shows an
//! image-mode buffer, or the picture viewer's float does (ADR 0325), its text pane shows the
//! picture as its view shows it, from the top left, with the matches a PDF's search marks on it
//! (step 6b), or the one line that says why there is none.
//!
//! Must not depend on: the view helper or its client; a frame only reads what the host gives
//! it.

use oso_core::editor::Recolour;
use oso_core::window::WindowId;
use oso_render::{
    Face, ImageMark, ImageView, Pane, PaneContent, PaneImage, Placement, Shown, Span,
};

use super::tiled::{Part, pane_id};

/// A window that shows an image-mode buffer, and what it shows.
pub(in crate::app) struct ImageDrawn {
    pub(in crate::app) window: WindowId,
    pub(in crate::app) shows: ImageShows,
    /// The window is the buffer float's.
    pub(in crate::app) float: bool,
}

/// What an image-mode window shows in place of its buffer's text.
pub(in crate::app) enum ImageShows {
    /// The picture, decoded for the window, how it shows there, the matches marked on it, and
    /// how a PDF's page is coloured again (ADR 0231, step 5e-2).
    #[cfg_attr(
        not(any(unix, windows)),
        expect(
            dead_code,
            reason = "no picture is decoded where the helper has no client"
        )
    )]
    Picture(PaneImage, Shown, Vec<ImageMark>, Option<Recolour>),
    /// Why there is no picture yet, or none at all; empty while the file loads.
    Line(String),
    /// A device in its frame (ADR 0357).
    #[cfg(target_os = "macos")]
    Device(super::devices::DeviceDrawn),
}

/// One span for each of `images`' lines, in their order.
pub(super) fn spans(images: &[ImageDrawn]) -> Vec<[Span<'_>; 1]> {
    images
        .iter()
        .filter_map(|image| match &image.shows {
            ImageShows::Line(text) => Some([Span {
                text,
                face: Face::SyntaxComment,
            }]),
            ImageShows::Picture(..) => None,
            #[cfg(target_os = "macos")]
            ImageShows::Device(_) => None,
        })
        .collect()
}

/// Each of [`spans`]' as a line.
pub(super) fn lines<'a>(spans: &'a [[Span<'a>; 1]]) -> Vec<&'a [Span<'a>]> {
    spans.iter().map(|spans| &spans[..]).collect()
}

/// Puts each of `images` in place of its window's text, its lines from `lines`, in order.
pub(super) fn show<'a>(
    images: &'a [ImageDrawn],
    lines: &'a [&'a [Span<'a>]],
    list: &mut [Pane<'a>],
) {
    let mut next_line = 0;
    for image in images {
        let content = match &image.shows {
            ImageShows::Picture(picture, shown, marks, recolour) => PaneContent::Image(ImageView {
                image: picture,
                dim: false,
                placement: Placement::Shown(*shown),
                marks,
                recolour: *recolour,
            }),
            ImageShows::Line(_) => {
                let at = next_line;
                next_line += 1;
                PaneContent::Lines(lines.get(at..=at).unwrap_or_default())
            }
            // `devices` shows it, with its rows of words.
            #[cfg(target_os = "macos")]
            ImageShows::Device(_) => continue,
        };
        let id = match image.float {
            true => super::float::CONTENT,
            false => pane_id(image.window, Part::Text),
        };
        if let Some(pane) = list.iter_mut().find(|pane| pane.id == id) {
            pane.content = content;
        }
    }
}
