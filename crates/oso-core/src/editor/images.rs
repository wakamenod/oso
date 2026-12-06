//! What image-mode's keys ask of the host (ADR 0231, step 4b): to change how a window shows the
//! picture of its image-mode buffer, its size, its turn and flip, or where it is scrolled.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads, files or helper; the host
//! keeps each window's view of a picture and decodes off the UI thread.

use super::Editor;
use crate::buffer::BufferId;
use crate::window::WindowId;

/// What an image-mode command asks of the host: `change` to the view `window` has of `buffer`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImageRequest {
    pub window: WindowId,
    pub buffer: BufferId,
    pub change: ImageChange,
}

/// A change to how a window shows a picture, as Emacs's image-mode makes it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ImageChange {
    /// Its size as shown times this, which is more than 0 (`i +`, `i -`, `C-<wheel>`).
    Zoom(f64),
    /// Fit it to the window as this says (`s w`, `s h`, `s i`, `s b`).
    Fit(ImageFit),
    /// This many times its own size, more than 0 (`s s`, `s p`, `s o`).
    Scale(f64),
    /// As it first showed: fitted down only, upright and not flipped (`s 0`).
    Initial,
    /// Turn it this many quarters clockwise, or back when below 0 (`i r`).
    Turn(i8),
    /// Turned this many quarters clockwise from upright, 0 to 3 (`s r`).
    Turned(u8),
    /// Flip it left to right (`i h`).
    Flip,
    /// Flip it top to bottom: half a turn and a flip, as Emacs does (`i v`).
    FlipVertically,
    /// Scroll it.
    Scroll(ImageScroll),
}

/// How a picture larger than its window fits it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageFit {
    /// As large as fits both ways, up or down (`s w`, `fit-window`).
    Window,
    /// As wide as the window, scrolled down and up (`s i`, `fit-width`).
    Width,
    /// As tall as the window, scrolled across (`s h`, `fit-height`).
    Height,
    /// Down only to fit both ways (`s b`, `image-auto-resize` `t`), as it first shows.
    Both,
}

/// Where a picture larger than its window is scrolled to, always within it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageScroll {
    /// Down by this many lines of text, up when below 0 (`C-n`, `C-p`; `SPC` with a number).
    Lines(i64),
    /// Right by this many columns of text, left when below 0 (`C-f`, `C-b`).
    Columns(i64),
    /// Down by this many windows less two lines, up when below 0 (`SPC`, `S-SPC`, `DEL`).
    Screens(i64),
    /// To its left edge (`C-a`).
    Left,
    /// To its right edge (`C-e`).
    Right,
    /// To its top left (`M-<`).
    Top,
    /// To its bottom right (`M->`).
    Bottom,
}

impl Editor {
    /// Asks the host for `request`.
    pub fn request_image(&mut self, request: ImageRequest) {
        self.image_requests.push(request);
    }

    /// What image-mode commands asked of the host, oldest first.
    pub fn take_image_requests(&mut self) -> Vec<ImageRequest> {
        std::mem::take(&mut self.image_requests)
    }
}

#[cfg(test)]
mod tests {
    use super::{ImageChange, ImageRequest, ImageScroll};
    use crate::editor::Editor;

    #[test]
    fn requests_are_taken_in_order_once() {
        let mut editor = Editor::default();
        let (window, buffer) = (editor.window().id(), editor.window().buffer());
        let request = |change| ImageRequest {
            window,
            buffer,
            change,
        };
        editor.request_image(request(ImageChange::Turn(1)));
        editor.request_image(request(ImageChange::Scroll(ImageScroll::Top)));
        assert_eq!(
            editor.take_image_requests(),
            [
                request(ImageChange::Turn(1)),
                request(ImageChange::Scroll(ImageScroll::Top))
            ]
        );
        assert!(editor.take_image_requests().is_empty());
    }
}
