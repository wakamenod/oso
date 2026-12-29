//! What a tiled window's sign column shows, a row each: the bar of a server's diagnostic
//! (ADR 0138), and the debugger's mark over it (ADR 0371), and the
//! band of the line where a program stands.
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.

use oso_core::diagnostic::Severity;
use oso_core::editor::{Gutter, LineMark};
use oso_core::frame::CellRect;
use oso_render::{DebugMark, Face, PaneContent};

/// The column's rows, both lists empty where a window has no column.
#[derive(Default)]
pub(super) struct SignColumn {
    bars: Vec<Option<Face>>,
    dots: Vec<Option<DebugMark>>,
    /// The band of the line where a program under the debugger stands, over the text (ADR 0371).
    pub(super) stopped: Vec<CellRect>,
    /// The band of the line of the caller that the person went up to.
    pub(super) caller: Vec<CellRect>,
}

impl SignColumn {
    pub(super) fn fill(
        &mut self,
        gutter: &Gutter,
        stopped: Option<CellRect>,
        caller: Option<CellRect>,
    ) {
        self.bars.clear();
        self.dots.clear();
        self.stopped.clear();
        self.stopped.extend(stopped);
        self.caller.clear();
        self.caller.extend(caller);
        let bars = gutter.signs().iter();
        (self.bars).extend(bars.map(|sign| sign.and_then(severity_face)));
        let marks = gutter.marks().iter();
        (self.dots).extend(marks.map(|mark| mark.map(debug_mark)));
    }

    /// Shows no mark of the debugger's, in a frame an agent sees.
    pub(super) fn hide_debugger(&mut self) {
        self.dots.clear();
        self.stopped.clear();
        self.caller.clear();
    }

    /// Whether the window has no such column.
    pub(super) fn is_empty(&self) -> bool {
        self.bars.is_empty()
    }

    pub(super) fn content(&self) -> PaneContent<'_> {
        let bars = &self.bars;
        if self.dots.iter().any(Option::is_some) {
            PaneContent::Dots {
                bars,
                dots: &self.dots,
            }
        } else {
            PaneContent::Signs(bars)
        }
    }
}

fn debug_mark(mark: LineMark) -> DebugMark {
    match mark {
        LineMark::Breakpoint => DebugMark::Dot,
        LineMark::NotPlaced => DebugMark::Hollow,
        LineMark::Stopped => DebugMark::Arrow,
        LineMark::StoppedAtBreakpoint => DebugMark::ArrowBreak,
    }
}

/// The face a diagnostic of `severity` is drawn in, its line, its sign and its count: none for
/// a hint (ADR 0138, Q16).
pub(super) fn severity_face(severity: Severity) -> Option<Face> {
    match severity {
        Severity::Error => Some(Face::DiagnosticError),
        Severity::Warning => Some(Face::DiagnosticWarning),
        Severity::Information => Some(Face::DiagnosticInfo),
        Severity::Hint => None,
    }
}
