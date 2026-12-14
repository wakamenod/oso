//! A page's zoom (ADR 0313, "Zoom"): `C-+` (and `C-=`) and `C--` zoom the selected page a
//! step in and out along Chromium's steps, and `C-0` back to 100%, in a field or not. The host
//! keeps the zoom per site. Each is `Person`: it acts on a page, which agents never get.
//!
//! Must not depend on: CEF or the host's pages; a command asks the host through the editor.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::{BrowserRequest, PageZoom};

use super::page::ask;

/// A page's zoom's commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "browser-zoom-in",
        doc: "Zoom the selected web page in a step, as a browser's Command-+ does.\n\nThe steps are Chromium's, from 25% to 500%. The zoom is kept for the page's site, so its other pages and its next visit show the same. Not on an agent's page, which is always at 100%.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: zoom_in,
        state: None,
    },
    Command {
        name: "browser-zoom-out",
        doc: "Zoom the selected web page out a step, as a browser's Command-- does.\n\nThe zoom is kept for the page's site, as for browser-zoom-in.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: zoom_out,
        state: None,
    },
    Command {
        name: "browser-zoom-reset",
        doc: "Show the selected web page at 100% again, as a browser's Command-0 does.\n\nIts site's zoom is forgotten.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: zoom_reset,
        state: None,
    },
];

fn zoom(ctx: &mut Ctx<'_>, by: PageZoom) -> Result<(), CommandError> {
    ask(ctx, |page| BrowserRequest::Zoom { page, by })
}

fn zoom_in(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    zoom(ctx, PageZoom::In)
}

fn zoom_out(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    zoom(ctx, PageZoom::Out)
}

fn zoom_reset(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    zoom(ctx, PageZoom::Reset)
}

#[cfg(test)]
mod tests;
