//! A picture's window in a frame (ADR 0231, step 4a): where a tiled window shows an image-mode
//! buffer, its text pane shows the picture at one of its pixels to one of the screen's, from the
//! top left, or the one line that says why there is none.
//!
//! Must not depend on: the view helper or its client; a frame only reads what the host gives
//! it.

use oso_core::window::WindowId;
use oso_render::{Face, ImageView, Pane, PaneContent, PaneImage, Placement, Span};

use super::tiled::{Part, pane_id};

/// A window that shows an image-mode buffer, and what it shows.
pub(in crate::app) struct ImageDrawn {
    pub(in crate::app) window: WindowId,
    pub(in crate::app) shows: ImageShows,
}

/// What an image-mode window shows in place of its buffer's text.
pub(in crate::app) enum ImageShows {
    /// The picture, decoded to fit the window.
    #[cfg_attr(
        not(unix),
        expect(
            dead_code,
            reason = "no picture is decoded where the helper has no client"
        )
    )]
    Picture(PaneImage),
    /// Why there is no picture yet, or none at all; empty while the file loads.
    Line(String),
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
            ImageShows::Picture(_) => None,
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
            ImageShows::Picture(picture) => PaneContent::Image(ImageView {
                image: picture,
                dim: false,
                placement: Placement::Pixels,
            }),
            ImageShows::Line(_) => {
                let at = next_line;
                next_line += 1;
                PaneContent::Lines(lines.get(at..=at).unwrap_or_default())
            }
        };
        let id = pane_id(image.window, Part::Text);
        if let Some(pane) = list.iter_mut().find(|pane| pane.id == id) {
            pane.content = content;
        }
    }
}
