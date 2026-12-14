//! The pointer's shapes (ADR 0298): the view gives AppKit a cursor rect for each area the app
//! asked for, and AppKit shows its shape as the pointer enters one, so that no move of the
//! pointer reaches oso for it. The areas are in the drawable's pixels from its top left, as the
//! view is flipped.
//!
//! Must not depend on: the run loop's hooks or the delegates; it reads the state's areas.

use objc2::DefinedClass;
use objc2::rc::Retained;
use objc2_app_kit::NSCursor;
use objc2_foundation::{NSPoint, NSRect, NSSize};

use super::view::OsoView;
use crate::window::PointerShape;

impl OsoView {
    /// `resetCursorRects`: a cursor rect for each of the app's areas, in points.
    pub(super) fn add_pointer_areas(&self) {
        let areas = self.ivars().state.pointer_areas.borrow();
        if areas.is_empty() {
            return;
        }
        let scale = self.scale();
        let [across, down] = cursors();
        for area in areas.iter() {
            let point = |px: f32| f64::from(px) / scale;
            let rect = NSRect::new(
                NSPoint::new(point(area.x), point(area.y)),
                NSSize::new(point(area.width), point(area.height)),
            );
            let cursor = match area.shape {
                PointerShape::ResizeAcross => &across,
                PointerShape::ResizeDown => &down,
            };
            self.addCursorRect_cursor(rect, cursor);
        }
    }
}

/// The cursors for moving an edge across and down: a divider's column and row cursors from
/// macOS 15, and the older pair, which they replace, before it.
fn cursors() -> [Retained<NSCursor>; 2] {
    if objc2::available!(macos = 15.0) {
        [NSCursor::columnResizeCursor(), NSCursor::rowResizeCursor()]
    } else {
        #[expect(
            deprecated,
            reason = "the column and row cursors that replace them came with macOS 15"
        )]
        [
            NSCursor::resizeLeftRightCursor(),
            NSCursor::resizeUpDownCursor(),
        ]
    }
}
