//! `org-toggle-link-display` and `org-toggle-emphasis-markers` (ADR 0244): show the selected
//! Org buffer's links, or emphasis's markers, as typed, or hide them again, as Org's
//! `org-toggle-link-display` toggles `org-link-descriptive`. They change no text, so they are
//! `Look`.
//!
//! Must not depend on: `bindings`, threads or files.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};

/// The two toggles.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "org-toggle-link-display",
        doc: "Toggle the literal or descriptive display of links in the current Org buffer.\n\nA link in brackets shows its description, or its target if it has none, unless shown as typed. A line that holds a cursor always shows as typed. An Org buffer opens with descriptions shown unless [org] link-descriptive in the configuration is false.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: toggle_link_display,
        state: None,
    },
    Command {
        name: "org-toggle-emphasis-markers",
        doc: "Toggle hiding the markers of emphasis in the current Org buffer.\n\nWhile hidden, *bold* shows as bold, =verbatim= as verbatim, and so on, as Org's org-hide-emphasis-markers. A line that holds a cursor always shows as typed. An Org buffer opens with them shown unless [org] hide-emphasis-markers in the configuration is true.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: toggle_emphasis_markers,
        state: None,
    },
];

fn toggle_link_display(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let descriptive = ctx
        .editor
        .org_toggle_link_display()
        .map_err(CommandError::new)?;
    ctx.editor.message(if descriptive {
        "Descriptive links display"
    } else {
        "Literal links display"
    });
    ctx.request_redraw();
    Ok(())
}

fn toggle_emphasis_markers(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let hidden = ctx
        .editor
        .org_toggle_emphasis_markers()
        .map_err(CommandError::new)?;
    ctx.editor.message(if hidden {
        "Emphasis markers hidden"
    } else {
        "Emphasis markers shown"
    });
    ctx.request_redraw();
    Ok(())
}
