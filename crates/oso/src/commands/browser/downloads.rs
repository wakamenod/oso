//! This run's downloads (ADR 0313, section 11): `browser-downloads` (`C-c w d`, and `J` on a
//! page) shows `*Downloads*` in a float with the list of pages' keys, and
//! `browser-download-cancel` cancels one. The commands only ask: the host keeps the downloads
//! and tells CEF.
//!
//! Must not depend on: CEF, files or `bindings`; a command asks the host through the editor.
//!
//! Each is `Person`: the list names the files downloaded, which the echo area withholds from
//! agents too, and a cancel ends what the person started.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::BrowserRequest;

/// The downloads' commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "browser-downloads",
        doc: "Show this run's downloads in a float, the newest first, a row each: the file's name, its state (running, done, cancelled or failed), its size and percent as far as they are known, and the host it came from.\n\nk cancels the chosen download while it runs. RET on a finished one lists its directory in Dired, with point on the file; oso opens nothing it downloaded. g writes the list again, n and p choose, and q closes the float. C-c w d, and J on a page.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: list,
        state: None,
    },
    Command {
        name: "browser-download-cancel",
        doc: "Cancel the download chosen in the list of downloads while it shows, else the newest that is running. Chromium deletes its partial file; oso deletes nothing.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: cancel,
        state: None,
    },
];

fn list(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::super::not_in_prompt(ctx)?;
    ctx.editor.request_browser(BrowserRequest::ListDownloads);
    ctx.request_redraw();
    Ok(())
}

fn cancel(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor.request_browser(BrowserRequest::CancelDownload);
    ctx.request_redraw();
    Ok(())
}

#[cfg(test)]
mod tests {
    use oso_core::command::Args;
    use oso_core::editor::BrowserRequest;

    use crate::commands::tests::{editor, run};

    #[test]
    fn each_asks_the_host() {
        for (name, asked) in [
            ("browser-downloads", BrowserRequest::ListDownloads),
            ("browser-download-cancel", BrowserRequest::CancelDownload),
        ] {
            let mut editor = editor("text");
            assert!(run(&mut editor, name, Args::NONE).0.is_ok(), "{name}");
            assert_eq!(editor.take_browser_requests(), vec![asked], "{name}");
        }
    }
}
