//! What a tiled window's sign column shows, a row each: the bar of a server's diagnostic
//! (ADR 0138), and the dot of a breakpoint over it (ADR 0371).
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.

use oso_core::diagnostic::Severity;
use oso_core::editor::Gutter;
use oso_render::{Face, PaneContent};

/// The column's rows, both lists empty where a window has no column.
#[derive(Default)]
pub(super) struct SignColumn {
    bars: Vec<Option<Face>>,
    dots: Vec<Option<Face>>,
}

impl SignColumn {
    pub(super) fn fill(&mut self, gutter: &Gutter) {
        self.bars.clear();
        self.dots.clear();
        let bars = gutter.signs().iter();
        (self.bars).extend(bars.map(|sign| sign.and_then(severity_face)));
        let dots = gutter.breakpoints().iter();
        (self.dots).extend(dots.map(|there| there.then_some(Face::Breakpoint)));
    }

    /// Shows no breakpoint, in a frame an agent sees.
    pub(super) fn hide_breakpoints(&mut self) {
        self.dots.clear();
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
