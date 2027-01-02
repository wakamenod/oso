//! A tiled window's modeline, as the spans it is drawn in (ADR 0112): its warnings, the agent's
//! and the sessions' marks, the buffer's name and project, the language server's state and its
//! counts in their severities' faces (ADR 0138), and the rest; and each tiled window's status,
//! which its modeline and the echo area say.
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.

use oso_core::editor::{Editor, ServerFace, SignKind, Status, WaitSign};
use oso_core::window::WindowId;
use oso_render::{Face, MarkedLines, PaneContent, Span};

use super::header::update::{UpdateShown, in_modeline, is_mark};

/// The face of the frame's agent mark: `Agent`, bright while one is connected.
pub(in crate::app::draw) fn agent_face(status: &Status) -> Face {
    match () {
        () if status.agent_connected => Face::Warning,
        () => Face::Prompt,
    }
}

/// The face of the sign in a modeline, which has no ground: what waits in the alert's amber, what was told in a
/// done session's blue, or a failed one's red (ADR 0393).
fn sign_face(sign: &WaitSign) -> Face {
    match sign.kind() {
        SignKind::Waits => Face::SessionAlert,
        SignKind::Told { failed: false } => Face::SessionDone,
        SignKind::Told { failed: true } => Face::SessionFailed,
    }
}

/// A modeline's spans: the sign of what waits for the person first (ADR 0121, ADR 0315, as amended), then
/// warnings, so that nothing can push them off the row, after `Agent` while the agent channel is on, dim, and bright while an agent is connected
/// (ADR 0085), then `● REC` in [`Face::Dictation`] while a dictation records and a dim `…`
/// while it waits for its text (ADR 0175), which only the selected window's says, as it does
/// the space in front's name
/// after the project (ADR 0159), then the mark of the sessions that are done,
/// `● N` in its state's face, as `*Spaces*` draws it (ADR 0121, ADR 0131), and the
/// server's counts in their severities' faces (ADR 0138), a native session's usage in its
/// severity's face (ADR 0165, part 3a, amended), and a web page's site bright and its path
/// and title dim (ADR 0206, B2c). How far an update of oso's is ends the selected window's
/// (ADR 0212). A name and the rest are shaped apart,
/// so that neither changes how the other reads. A window that is not selected has its modeline
/// in [`Face::ModelineInactive`] (ADR 0112).
pub(super) fn modeline_spans<'a>(
    status: &'a Status,
    update: Option<&'a UpdateShown>,
) -> [Span<'a>; MODELINE_SPANS] {
    let span = |text, face| Span { text, face };
    let agent = agent_face(status);
    let face = modeline_face(status);
    let [errors, warnings, information] = status
        .count_parts()
        .map(|(text, severity)| (text, super::severity_face(severity).unwrap_or(face)));
    // A native session's usage in its severity's face (ADR 0165, part 3a, amended).
    let [before, usage, after] = status.state_parts().map(|(text, severity)| {
        span(
            text,
            severity.and_then(super::severity_face).unwrap_or(face),
        )
    });
    // A page's site bright, its path and title dim (ADR 0206, B2c).
    let [words, site, path, title, loading] = status
        .page_parts()
        .map(|(text, dim)| span(text, if dim { Face::Prompt } else { face }));
    let update = update.filter(|_| status.selected);
    let [gap, build, percent] = in_modeline(update, face);
    let dictation = if status.dictation.starts_with('●') {
        Face::Dictation
    } else {
        Face::Prompt
    };
    [
        span(status.sign.mark_drawn(), sign_face(&status.sign)),
        span(status.sign.text(), sign_face(&status.sign)),
        span(status.agent, agent),
        span(status.dictation, dictation),
        span(&status.sessions[..], Face::SessionDone),
        span(&status.warnings[..], Face::Warning),
        span(
            &status.name[..],
            // As a header's pill is orange then (ADR 0357).
            if status.device_keys {
                Face::Escape
            } else {
                face
            },
        ),
        span(&status.project[..], face),
        // Dim, as `Agent` is: what the trust record says, never a name (ADR 0114).
        span(status.restricted, Face::Prompt),
        // Dim too: what the space in front is called, in the selected window's (ADR 0159).
        span(&status.space[..], Face::Prompt),
        // The language server's state (ADR 0138), then its counts in their severities' faces.
        span(
            &status.lsp[..],
            match status.lsp_face {
                ServerFace::Dim => Face::Prompt,
                ServerFace::Plain => face,
                ServerFace::Warning => Face::Warning,
            },
        ),
        span(errors.0, errors.1),
        span(warnings.0, warnings.1),
        span(information.0, information.1),
        // How the project's Flutter app does (ADR 0343).
        span(&status.flutter[..], flutter_face(status)),
        // That a save runs its tests, and how the run of its build or tests does (ADR 0361).
        span(status.on_save, Face::Prompt),
        span(&status.run[..], run_in_modeline(status)),
        // And the program under the debugger (ADR 0371).
        span(&status.debug[..], debug_in_modeline(status)),
        // Dim too: what an agent's open or save left for the person (ADR 0118).
        span(&status.waits[..], Face::Prompt),
        before,
        usage,
        after,
        // The region's size while one shows, after the state, so that a narrow row cuts it
        // before the position (ADR 0300, Q5).
        span(&status.region[..], face),
        words,
        site,
        path,
        title,
        loading,
        gap,
        build,
        percent,
    ]
}

/// The face of how a project's Flutter app does: dim, and a warning once a reload failed
/// (ADR 0343).
pub(super) fn flutter_face(status: &Status) -> Face {
    if status.flutter_failed {
        Face::Warning
    } else {
        Face::Prompt
    }
}

/// The face of how a run does in a header: what goes on in the colour of what runs, a failure
/// in an error's (ADR 0361).
pub(super) fn run_face(status: &Status) -> Face {
    if status.run_failed {
        Face::EchoError
    } else {
        Face::SessionWorking
    }
}

/// The face of how a program under the debugger does in a header: a stop as a warning, else the colour of
/// what runs (ADR 0371).
pub(super) fn debug_face(status: &Status) -> Face {
    if status.debug_stopped {
        Face::Warning
    } else {
        Face::SessionWorking
    }
}

/// The same in a modeline.
fn debug_in_modeline(status: &Status) -> Face {
    if status.debug_stopped {
        Face::Warning
    } else {
        Face::Prompt
    }
}

/// The same in a modeline, whose ground the green is not for (ADR 0326).
fn run_in_modeline(status: &Status) -> Face {
    if status.run_failed {
        Face::DiagnosticError
    } else {
        Face::Prompt
    }
}

/// How many spans a modeline is drawn in.
pub(super) const MODELINE_SPANS: usize = 31;

/// The spans of [`modeline_spans`] that begin with a sessions' mark, `⚠` or `●`, or a blank
/// while the marks blink off, then an update's mark: each its row and its index.
const MARKS: &[(usize, usize)] = &[(0, 0), (0, 4), (0, AT_UPDATE)];
/// Where an update's mark is in [`modeline_spans`], or its build's name.
const AT_UPDATE: usize = MODELINE_SPANS - 2;

/// What a modeline's pane shows: its `lines`, with the sessions' marks and an update's drawn as images as
/// `*Spaces*` draws them, unless `marks_as_text` (ADR 0231).
pub(super) fn modeline_content<'a>(
    lines: &'a [&'a [Span<'a>]],
    marks_as_text: bool,
) -> PaneContent<'a> {
    let turns = (lines.first()).is_some_and(|spans| spans.get(AT_UPDATE).is_some_and(is_mark));
    let marks = match () {
        () if marks_as_text => &[][..],
        () if turns => MARKS,
        () => &MARKS[..2],
    };
    PaneContent::MarkedLines(MarkedLines { lines, marks })
}

/// The face of a modeline and its text: the selected window's, or that of one not selected
/// (ADR 0112).
pub(super) fn modeline_face(status: &Status) -> Face {
    if status.selected {
        Face::Modeline
    } else {
        Face::ModelineInactive
    }
}

/// Every tiled window's status, in the tree's order, into `out`, reusing its strings.
pub(in crate::app) fn statuses_into(editor: &Editor, out: &mut Vec<(WindowId, Status)>) {
    let windows = editor.frame().windows();
    out.resize_with(windows.len(), || (windows[0].0, Status::default()));
    for ((id, status), (window, _)) in out.iter_mut().zip(windows) {
        *id = *window;
        // What it draws: while `C-x b` previews behind it, the selected buffer's (ADR 0232).
        editor.drawn_status_into(*window, status);
    }
}

/// The status of the window `id`, the `index`th in the tree, among `statuses`, by its id so
/// that a window never takes another's modeline: `empty` if it has none.
pub(super) fn status_of<'a>(
    statuses: &'a [(WindowId, Status)],
    (index, id): (usize, WindowId),
    empty: &'a Status,
) -> &'a Status {
    let found = statuses
        .get(index)
        .filter(|(other, _)| *other == id)
        .or_else(|| statuses.iter().find(|(other, _)| *other == id));
    found.map_or(empty, |(_, status)| status)
}

/// The status of the selected tiled window, or the one beneath the prompts, among
/// `statuses`, which says the echo area too.
pub(in crate::app) fn tiled_status<'a>(
    editor: &Editor,
    statuses: &'a [(WindowId, Status)],
) -> Option<&'a Status> {
    let tiled = editor.tiled().0.id();
    statuses
        .iter()
        .find_map(|(id, status)| (*id == tiled).then_some(status))
}

#[cfg(test)]
mod tests {
    use oso_core::diagnostic::Severity;
    use oso_core::editor::{Editor, Status};
    use oso_core::frame::FrameSize;
    use oso_render::Face;

    use super::modeline_spans;

    /// A native session's usage is drawn in its severity's face, and the rest of its note in the
    /// modeline's (ADR 0165, part 3a, amended).
    #[test]
    fn a_native_sessions_toned_usage_is_drawn_in_its_severitys_face() {
        let mut editor = Editor::default();
        editor.set_frame_size(FrameSize {
            rows: 10,
            columns: 160,
        });
        let id = editor.add_native_session_buffer("*claude: s*");
        editor.show(id);
        editor.set_mode_note(id, "ctx 3% · 7d 93% · resets 16:30".to_owned());
        let faces = |editor: &Editor| {
            let mut status = Status::default();
            editor.status_into(editor.window().id(), &mut status);
            let spans = modeline_spans(&status, None);
            (spans.iter())
                .filter(|span| ["7d 93%", " · resets 16:30"].contains(&span.text))
                .map(|span| (span.text.to_owned(), span.face))
                .collect::<Vec<_>>()
        };
        assert_eq!(faces(&editor), [], "all of it in one span, untoned");
        let back = " · resets 16:30".len().."7d 93% · resets 16:30".len();
        editor.set_mode_note_tone(id, Some((back, Severity::Error)));
        assert_eq!(
            faces(&editor),
            [
                ("7d 93%".to_owned(), Face::DiagnosticError),
                (" · resets 16:30".to_owned(), Face::Modeline),
            ]
        );
    }
}
