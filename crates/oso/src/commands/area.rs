//! Commands that hide and show the browser area and change its width (ADR 0234). Each is the
//! person's: what the area shows is in front of them, and its width is remembered on disk.
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the
//! host-owned state and does not know its keys.

use oso_core::buffer::Buffer;
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::Editor;

use super::not_in_prompt;

/// The columns `C-S-h` and `C-S-l` move the area's border by, as the author's own window hydra
/// steps.
const STEP: isize = 3;

/// The browser area's commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "window-toggle-side-windows",
        doc: "Hide the browser area, or show it again as it was.\n\nHidden, the area keeps its windows, their pages and rows, and the pages stay in the buffer list. With no window to show again, it shows the page buffer shown last. A link or an agent's page shows it again too. Each space, and spaces off, keeps its own area (ADR 0253). C-c w q.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: toggle_area,
        state: Some(area_shown),
    },
    Command {
        name: "browser-area-wider",
        doc: "Make the browser area 3 columns wider, N times, from a page in it.\n\nThe width is remembered as a share of the frame, for the space in front, or spaces off, and the next start; a space that never set one takes the width set last.",
        args: ArgSpec::Count,
        reach: Reach::Person,
        run: wider,
        state: None,
    },
    Command {
        name: "browser-area-narrower",
        doc: "Make the browser area 3 columns narrower, N times, from a page in it.\n\nThe width is remembered as a share of the frame, for the space in front, or spaces off, and the next start; a space that never set one takes the width set last.",
        args: ArgSpec::Count,
        reach: Reach::Person,
        run: narrower,
        state: None,
    },
];

fn area_shown(editor: &Editor) -> bool {
    editor.area_shown()
}

fn toggle_area(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    not_in_prompt(ctx)?;
    let editor = &mut *ctx.editor;
    if editor.area_shown() {
        editor.set_area_shown(false);
    } else if !editor.set_area_shown(true) {
        // Nothing kept: the page buffer shown last, if one is live.
        let page = (editor.buffers_by_recency().into_iter())
            .find(|&id| editor.buffer(id).is_some_and(Buffer::is_page));
        if page.and_then(|page| editor.place_page(page)).is_none() {
            return Err(CommandError::new("No page to show"));
        }
    }
    ctx.request_redraw();
    Ok(())
}

fn resize(ctx: &mut Ctx<'_>, columns: isize) -> Result<(), CommandError> {
    not_in_prompt(ctx)?;
    if !ctx.editor.area_selected() {
        return Err(CommandError::new("Not in the browser area"));
    }
    ctx.editor
        .resize_area(columns)
        .map_err(|error| CommandError::new(error.to_string()))?;
    ctx.request_redraw();
    Ok(())
}

fn wider(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    resize(ctx, args.count().saturating_mul(STEP))
}

fn narrower(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    resize(ctx, args.count().saturating_mul(STEP).saturating_neg())
}

#[cfg(test)]
mod tests {
    use crate::commands::tests::{editor, run};
    use oso_core::command::Args;
    use oso_core::editor::Editor;
    use oso_core::frame::FrameSize;

    /// An editor 100 columns wide with a page in the browser area, the tree's window selected.
    fn with_page() -> (Editor, oso_core::window::WindowId) {
        let mut editor = editor("abc");
        editor.set_frame_size(FrameSize {
            rows: 24,
            columns: 100,
        });
        let page = editor.add_page_buffer("*web: example.com*");
        let area = editor.place_page(page).unwrap().window();
        (editor, area)
    }

    /// The area window's modeline's columns, which move with its width.
    fn columns(editor: &Editor, id: oso_core::window::WindowId) -> usize {
        editor.frame().regions(id).unwrap().modeline.columns
    }

    #[test]
    fn the_toggle_hides_the_area_and_shows_it_again_as_it_was() {
        let (mut editor, area) = with_page();
        let tree = editor.tiled().0.id();
        editor.select_window(area);
        assert!(
            run(&mut editor, "window-toggle-side-windows", Args::NONE)
                .0
                .is_ok()
        );
        assert!(!editor.area_shown());
        assert_eq!(
            editor.tiled().0.id(),
            tree,
            "hiding selects the tree's window"
        );
        assert_eq!(editor.frame().windows().len(), 1);
        assert!(
            run(&mut editor, "window-toggle-side-windows", Args::NONE)
                .0
                .is_ok()
        );
        assert_eq!(editor.area_windows(), [area]);
        assert_eq!(editor.tiled().0.id(), tree, "showing keeps the selection");
    }

    #[test]
    fn with_nothing_kept_the_toggle_shows_the_page_shown_last_or_says_there_is_none() {
        let mut editor = editor("abc");
        editor.set_frame_size(FrameSize {
            rows: 24,
            columns: 100,
        });
        let (result, _) = run(&mut editor, "window-toggle-side-windows", Args::NONE);
        assert_eq!(result.unwrap_err().to_string(), "No page to show");
        let page = editor.add_page_buffer("*web: example.com*");
        editor.show(page);
        let notes = editor.add_internal_buffer("notes", oso_core::buffer::Mode::Fundamental);
        editor.show(notes);
        assert!(
            run(&mut editor, "window-toggle-side-windows", Args::NONE)
                .0
                .is_ok()
        );
        let shown = editor.area_windows();
        assert_eq!(shown.len(), 1);
        assert_eq!(editor.window_by_id(shown[0]).unwrap().buffer(), page);
    }

    #[test]
    fn the_area_widens_and_narrows_by_three_columns_from_a_page_in_it() {
        let (mut editor, area) = with_page();
        let (result, _) = run(&mut editor, "browser-area-wider", Args::NONE);
        assert_eq!(result.unwrap_err().to_string(), "Not in the browser area");
        editor.select_window(area);
        let before = columns(&editor, area);
        assert!(run(&mut editor, "browser-area-wider", Args::NONE).0.is_ok());
        assert_eq!(columns(&editor, area), before + 3);
        assert!(
            run(&mut editor, "browser-area-narrower", Args::numeric(2))
                .0
                .is_ok()
        );
        assert_eq!(columns(&editor, area), before - 3);
        assert_eq!(editor.area_share().get(), 3_700);
    }
}
