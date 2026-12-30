//! The commands for a theme's font (ADR 0377): asking whether to download the font of the theme
//! in use, and stopping its download. They only ask the host, whose updater's thread reads the
//! keychain, starts curl and tar and writes the person's fonts folder: so each is `Person`.
//!
//! Must not depend on: processes, files or `bindings`; a command asks the host through the
//! editor.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::{BrowserRequest, ThemeFontRequest};

/// The command `y` to the question runs.
pub(crate) const CONFIRMED: &str = "theme-font-install-confirmed";

/// The commands for a theme's font.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "theme-font-install",
        doc: "Ask whether to download the font of the theme in use and install it.\n\nThe question names the font, its size, the repository it comes from and the folder it goes to, ~/Library/Fonts. oso also asks by itself, once a run for each font, when you pick a theme whose font is missing and after a start in one. It needs the token of the private repository of dists in the keychain. No file of yours is overwritten. theme-font-cancel stops the download.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: |ctx, _| ask(ctx, ThemeFontRequest::Ask),
        state: None,
    },
    Command {
        name: CONFIRMED,
        doc: "Download the font of the theme in use and install it, as `y` to theme-font-install's question does.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: confirmed,
        state: None,
    },
    Command {
        name: "theme-font-cancel",
        doc: "Stop the download of a theme's font.\n\nNothing of it stays in ~/Library/Fonts. theme-font-install asks again.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: |ctx, _| ask(ctx, ThemeFontRequest::Cancel),
        state: None,
    },
];

fn ask(ctx: &mut Ctx<'_>, request: ThemeFontRequest) -> Result<(), CommandError> {
    ctx.editor
        .request_browser(BrowserRequest::ThemeFont(request));
    ctx.request_redraw();
    Ok(())
}

fn confirmed(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    if !ctx.confirmed() {
        return Err(CommandError::new(
            "Nothing was downloaded: theme-font-install asks first",
        ));
    }
    ask(ctx, ThemeFontRequest::Fetch)
}

#[cfg(test)]
mod tests {
    use crate::commands::tests::{editor, run};
    use oso_core::command::Args;
    use oso_core::editor::{BrowserRequest, ThemeFontRequest};

    #[test]
    fn the_commands_only_ask_and_a_download_only_when_confirmed() {
        let mut editor = editor("text");
        for (name, asked) in [
            ("theme-font-install", ThemeFontRequest::Ask),
            ("theme-font-cancel", ThemeFontRequest::Cancel),
        ] {
            assert_eq!(run(&mut editor, name, Args::NONE).0, Ok(()));
            let requests = editor.take_browser_requests();
            assert_eq!(requests, [BrowserRequest::ThemeFont(asked)], "{name}");
        }
        let (result, _) = run(&mut editor, super::CONFIRMED, Args::NONE);
        assert!(
            result
                .unwrap_err()
                .contains("theme-font-install asks first")
        );
        assert!(editor.take_browser_requests().is_empty());
    }

    #[test]
    fn picking_a_theme_tells_the_host_and_a_wrong_name_does_not() {
        use oso_core::command::{Ctx, Invocation};
        let mut editor = editor("text");
        editor.set_themes(vec![("dark", "dark"), ("light", "light")], 0);
        let picked = [BrowserRequest::ThemeFont(ThemeFontRequest::Picked)];
        assert_eq!(run(&mut editor, "toggle-theme", Args::NONE).0, Ok(()));
        assert_eq!(editor.take_browser_requests(), picked);
        let registry = crate::commands::registry();
        let id = registry.lookup("load-theme").unwrap();
        for (answer, asked) in [("dark", &picked[..]), ("sepia", &[])] {
            let invocation = Invocation {
                answer: Some(answer),
                ..Invocation::default()
            };
            let mut ctx = Ctx::invoked(&mut editor, invocation);
            let _ = registry.execute(id, &mut ctx, Args::NONE);
            assert_eq!(editor.take_browser_requests(), asked, "{answer}");
        }
    }
}
