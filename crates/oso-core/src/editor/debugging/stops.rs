//! What stops a program under the debugger besides breakpoints (ADR 0371): panics of Rust and Go, exceptions of
//! Python that nothing catches, and those of other languages where they are thrown.
//!
//! Must not depend on: `command` or `keymap`, or a debugger; the host tells one what is chosen.
//!
//! - What ends a program is on from the start. Where exceptions are thrown is not: many programs throw and catch as
//!   they work.
//! - The choice is the person's for every project, and in memory alone.

use super::super::Editor;

/// A kind of failure that stops a program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DebugStop {
    RustPanics,
    /// Those that end the program, and the runtime's own fatal errors.
    GoPanics,
    /// Those that nothing catches.
    PythonExceptions,
    CppExceptions,
    ObjectiveCExceptions,
    SwiftErrors,
}

impl DebugStop {
    pub const ALL: [Self; 6] = [
        Self::RustPanics,
        Self::GoPanics,
        Self::PythonExceptions,
        Self::CppExceptions,
        Self::ObjectiveCExceptions,
        Self::SwiftErrors,
    ];

    /// Its name for the person.
    pub const fn name(self) -> &'static str {
        match self {
            Self::RustPanics => "Rust panics",
            Self::GoPanics => "Go panics",
            Self::PythonExceptions => "Python exceptions",
            Self::CppExceptions => "C++ exceptions",
            Self::ObjectiveCExceptions => "Objective-C exceptions",
            Self::SwiftErrors => "Swift errors",
        }
    }
}

/// Which of them stop a program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DebugStops([bool; DebugStop::ALL.len()]);

impl Default for DebugStops {
    fn default() -> Self {
        Self(DebugStop::ALL.map(|kind| {
            matches!(
                kind,
                DebugStop::RustPanics | DebugStop::GoPanics | DebugStop::PythonExceptions
            )
        }))
    }
}

impl DebugStops {
    pub fn has(self, kind: DebugStop) -> bool {
        self.0[kind as usize]
    }

    /// Their names, `None` if none stops a program.
    pub(in crate::editor) fn words(self) -> Option<String> {
        let names: Vec<_> = (DebugStop::ALL.into_iter())
            .filter(|kind| self.has(*kind))
            .map(DebugStop::name)
            .collect();
        (!names.is_empty()).then(|| names.join(", "))
    }
}

impl Editor {
    /// What stops a program besides breakpoints.
    pub fn debug_stops(&self) -> DebugStops {
        self.tools.debugging.stops
    }

    /// Has `kind` stop programs, or no more. Whether it does now.
    pub fn turn_debug_stop(&mut self, kind: DebugStop) -> bool {
        let now = &mut self.tools.debugging.stops.0[kind as usize];
        *now = !*now;
        let now = *now;
        self.note_breakpoints_changed();
        now
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Buffer;

    #[test]
    fn panics_are_on_from_the_start_and_each_kind_turns_alone() {
        let mut editor = Editor::with_buffer(Buffer::from_text("a", ""));
        let on = |editor: &Editor| editor.debug_stops().words();
        assert_eq!(
            on(&editor).as_deref(),
            Some("Rust panics, Go panics, Python exceptions")
        );
        let changed = editor.breakpoints_changed();
        assert!(editor.turn_debug_stop(DebugStop::SwiftErrors));
        assert_eq!(
            on(&editor).as_deref(),
            Some("Rust panics, Go panics, Python exceptions, Swift errors")
        );
        assert!(!editor.turn_debug_stop(DebugStop::RustPanics));
        assert!(!editor.turn_debug_stop(DebugStop::GoPanics));
        assert!(!editor.turn_debug_stop(DebugStop::PythonExceptions));
        assert!(!editor.turn_debug_stop(DebugStop::SwiftErrors));
        assert_eq!(on(&editor), None);
        assert!(editor.breakpoints_changed() > changed, "the host is told");
    }
}
