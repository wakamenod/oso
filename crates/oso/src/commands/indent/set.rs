//! `set-indentation` (ADR 0392): how the current buffer is indented while it is open, over every
//! other source, and what its prompt shows: what is in force, and what `auto` would give.
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the host-owned state.

use std::sync::Arc;

use oso_core::buffer::Mode;
use oso_core::command::{Args, CommandError, Ctx};
use oso_core::complete::Candidate;
use oso_core::editor::{Editor, IndentByHand, IndentNotSet};
use oso_core::indent::{Origin, Origins, Settings, Style};

/// The command's name, by which its prompt is known.
const NAME: &str = "set-indentation";

/// The answer that goes back to what the other sources say.
const AUTO: &str = "auto";

/// The answers the prompt lists beside what is in force and [`AUTO`].
const USUAL: [&str; 4] = ["2", "4", "8", "tab"];

/// Those of [`USUAL`] that a buffer in `mode` may be set to: no tab in YAML, and none in dune files,
/// which have one width. The editor refuses them, and a test holds the two together.
fn usual(mode: Mode) -> &'static [&'static str] {
    match mode {
        Mode::Dune => &[],
        Mode::Yaml => &["2", "4", "8"],
        _ => &USUAL,
    }
}

/// What `answer` sets, or none for an empty one, which leaves it as it is.
fn given(answer: &str) -> Result<Option<IndentByHand>, IndentNotSet> {
    Ok(Some(match answer.trim() {
        "" => return Ok(None),
        AUTO => IndentByHand::Unset,
        "tab" | "tabs" | "TAB" => IndentByHand::Tabs,
        size => IndentByHand::Spaces(size.parse().map_err(|_| IndentNotSet::Size)?),
    }))
}

/// Sets the buffer's indentation from the answer, and says what it is then and what moves the
/// lines to it.
pub(super) fn set_indentation(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let id = ctx.editor.window().buffer();
    let failed = |error: IndentNotSet| CommandError::new(error.to_string());
    if let Some(given) = given(ctx.answer().unwrap_or_default()).map_err(failed)? {
        (ctx.editor.set_indent_by_hand(id, given)).map_err(failed)?;
    }
    let buffer = ctx.editor.current().1;
    let now = said(
        ctx.editor,
        buffer.indent_settings(),
        buffer.indent_origins(),
    );
    ctx.editor.message(format!(
        "Indented by {now}. C-x h C-M-\\ moves the lines to it"
    ));
    Ok(())
}

/// A level of `settings`, and where its size came from.
fn said(editor: &Editor, settings: Settings, origins: Origins) -> String {
    let level = match (settings.style(), settings.indent_size()) {
        (Style::Tabs, _) => "a tab".to_owned(),
        (Style::Spaces, 1) => "1 space".to_owned(),
        (Style::Spaces, size) => format!("{size} spaces"),
    };
    let from = super::describe::size_from(editor, editor.tiled().1, origins.indent_size);
    format!("{level}, {from}")
}

/// What the prompt offers: what is in force, so that an empty answer changes nothing.
pub(crate) fn prompt_default(editor: &Editor, name: &str) -> Option<String> {
    if name != NAME {
        return None;
    }
    let buffer = editor.tiled().1;
    let settings = buffer.indent_settings();
    Some(
        match (buffer.indent_origins().indent_size, settings.style()) {
            (Origin::Hand, Style::Tabs) => "tab".to_owned(),
            (Origin::Hand, Style::Spaces) => settings.indent_size().to_string(),
            _ => AUTO.to_owned(),
        },
    )
}

/// The rows of the prompt: what is in force first, which the list selects in the default's place,
/// then [`AUTO`] with what it would give, and the usual ones, none that would be refused.
pub(crate) fn prompt_rows(editor: &Editor, name: &str) -> Option<Arc<[Candidate]>> {
    let now = prompt_default(editor, name)?;
    let (settings, origins) = editor.indent_not_by_hand(editor.tiled().0.buffer())?;
    let usual = usual(editor.tiled().1.mode()).iter().copied();
    let others = std::iter::once(AUTO).chain(usual).filter(|row| *row != now);
    let rows = std::iter::once(now.as_str()).chain(others).map(|row| {
        let note = match (row == AUTO, row == now) {
            (true, true) => format!("now: {}", said(editor, settings, origins)),
            (true, false) => said(editor, settings, origins),
            (false, true) => "now: set by hand".to_owned(),
            (false, false) => String::new(),
        };
        Candidate::new(row, "", note)
    });
    Some(rows.collect())
}
