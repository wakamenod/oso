//! Commands that go between buffers (ADR 0030, ADR 0088).
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the
//! host-owned state and does not know its keys.

use oso_core::command::{ArgSpec, Args, BufferPurpose, Command, CommandError, Ctx, Reach};
use oso_core::editor::{BrowserRequest, KillRefused};
use oso_core::minibuffer;
use oso_core::window::Window;

/// How many cells of a buffer's name a question shows, so that its own words always do.
const NAME_CELLS: usize = 40;

/// The commands that go between buffers.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "switch-to-buffer",
        doc: "Show a buffer, read with completion: those no window shows first, the most recently used first, then those other windows show, then this one.\n\nRecent files no buffer visits are listed after the buffers, and open as `C-x C-r` opens them. A name that matches neither makes an empty buffer with no file; `M-RET` makes it when another matches.\n\nIn the browser area it lists web pages only: this space's first, then the others', each named with its space. One chosen shows there, and is this space's too from then on.",
        args: ArgSpec::Buffer {
            prompt: "Switch to buffer:",
            history: "buffer",
            purpose: BufferPurpose::Switch,
        },
        reach: Reach::Look,
        run: switch_to_buffer,
        state: None,
    },
    Command {
        name: "kill-buffer",
        doc: "Kill a buffer, read with completion, the current one first.\n\nOne with unsaved text asks first. `*Messages*` and the other internal buffers are kept, and a buffer being saved is kept until that ends. A web page's windows in the browser area stay, and show the page they showed before, else this space's page used last; with none, they close.",
        args: ArgSpec::Buffer {
            prompt: "Kill buffer:",
            history: "buffer",
            purpose: BufferPurpose::Kill,
        },
        reach: Reach::Person,
        run: kill_buffer,
        state: None,
    },
    Command {
        name: "kill-buffer-anyway",
        doc: "Kill the buffer a question asked about, with its unsaved text.\n\nIt is what `y` runs; it asks again if a save of it has started since.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: kill_buffer_anyway,
        state: None,
    },
    Command {
        name: "previous-buffer",
        doc: "Show the buffer this window showed before this one, where it was there.\n\nRepeated, go further back, through every buffer but internal ones such as `*Messages*`. With a count, go that many; negative goes the other way.\n\nWhile the window keeps a place that a jump left, its key goes back there first, by `lsp-go-back`.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: previous_buffer,
        state: None,
    },
    Command {
        name: "next-buffer",
        doc: "Go the other way from `previous-buffer`, so this after it comes back.\n\nWith a count, go that many; negative goes the other way.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: next_buffer,
        state: None,
    },
    Command {
        name: "quit-window",
        doc: "Leave the buffer in this window, showing the one shown before it.\n\nA window split off to show the buffer, as dired's `o` splits one, is deleted, and a window that showed another buffer first shows it again; then the window selected before is selected again. The buffer stays, buried: `C-x b` lists it last of those no window shows. With a prefix argument, kill it instead, asking first if it has unsaved text. A directory listing binds it to `q`.",
        args: ArgSpec::Count,
        reach: Reach::Person,
        run: quit_window,
        state: None,
    },
];

fn switch_to_buffer(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    let name = ctx.answer().unwrap_or_default().to_owned();
    if ctx.editor.area_selected() && !ctx.editor.runs_for_agent() {
        return show_page(ctx, &name);
    }
    // A recent file listed after the buffers is opened (ADR 0148). The agent channel shows a
    // buffer by its name and never comes here (ADR 0094); were it to, it opens nothing.
    if !ctx.editor.runs_for_agent()
        && ctx.editor.buffer_named(&name).is_none()
        && let Some(path) = ctx.editor.recent_file_named(&name)
    {
        let path = path.to_path_buf();
        return super::files::visit_recent(ctx, path);
    }
    ctx.editor
        .switch_to_named(&name)
        .map_err(CommandError::new)?;
    ctx.request_redraw();
    Ok(())
}

/// Shows the web page `name` in the browser area's selected window, as its `C-x b` lists pages
/// alone (ADR 0234, amended 2026-12-28); another space's becomes this one's too (ADR 0253).
fn show_page(ctx: &mut Ctx<'_>, name: &str) -> Result<(), CommandError> {
    let page = (ctx.editor.buffer_named(name))
        .filter(|id| (ctx.editor.buffer(*id)).is_some_and(oso_core::buffer::Buffer::is_page));
    // Gone or renamed for another site since the list was made.
    let page = page.ok_or_else(|| CommandError::new("No such page"))?;
    let elsewhere = (ctx.editor.area_pages().iter())
        .any(|told| told.buffer == page && told.elsewhere.is_some());
    if elsewhere {
        ctx.editor.request_browser(BrowserRequest::OwnPage(page));
    }
    ctx.editor.show(page);
    ctx.request_redraw();
    Ok(())
}

fn kill_buffer(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    let name = ctx.answer().unwrap_or_default();
    // The current buffer, which `C-x k` lists first though no buffer list may hold it: a
    // review's, whose kill closes the review (ADR 0122), or one `kill` keeps and says so.
    let current = ctx.editor.window().buffer();
    let named = (ctx.editor.buffer(current))
        .is_some_and(|buffer| buffer.name() == name)
        .then_some(current);
    let id = named
        .or_else(|| ctx.editor.buffer_named(name))
        .ok_or_else(|| CommandError::new("No such buffer"))?;
    kill(ctx, id, false)
}

fn kill_buffer_anyway(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let id = ctx
        .editor
        .kill_asked()
        .ok_or_else(|| CommandError::new("No buffer was asked about"))?;
    kill(ctx, id, ctx.confirmed())
}

/// Kills `id` by a person's rules, and asks about unsaved text unless `anyway`.
fn kill(
    ctx: &mut Ctx<'_>,
    id: oso_core::buffer::BufferId,
    anyway: bool,
) -> Result<(), CommandError> {
    let name = ctx
        .editor
        .buffer(id)
        .map(|buffer| buffer.name().to_owned())
        .unwrap_or_default();
    let (cut, more) = minibuffer::cut_to(&name, NAME_CELLS);
    // A docked window's buffer, as a session's composer, is its host's (ADR 0170): kept.
    let docked =
        (ctx.editor.windows()).any(|window| window.docked().is_some() && window.buffer() == id);
    if docked {
        return Err(CommandError::new("A session's composer is kept"));
    }
    match ctx.editor.kill_by_person(id, anyway) {
        Ok(()) => {
            ctx.request_redraw();
            Ok(())
        }
        Err(KillRefused::Modified) => {
            let question = format!("{cut}{more} is modified; kill it anyway?");
            super::session::ask(ctx, question, "kill-buffer-anyway", ["kill", "keep"])
        }
        Err(KillRefused::Waited) => super::waited::ask_at_kill(ctx, id, &name),
        Err(KillRefused::Running) => {
            let question = format!("{cut}{more} runs a program; kill it anyway?");
            super::session::ask(ctx, question, "kill-buffer-anyway", ["kill", "keep"])
        }
        // A review closes with its workers, asking about the comments it would lose (ADR 0122).
        Err(KillRefused::Internal) => match ctx.editor.review_of(id) {
            Some(review) => super::review::kill(ctx, review),
            None => Err(CommandError::new(format!("{cut}{more} is kept"))),
        },
        Err(KillRefused::Saving) => Err(CommandError::new(format!(
            "{cut}{more} is being saved; kill it when that ends"
        ))),
        Err(KillRefused::Gone) => Err(CommandError::new("No such buffer")),
    }
}

fn previous_buffer(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    walk(ctx, args.count())
}

fn next_buffer(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    walk(ctx, args.count().saturating_neg())
}

fn walk(ctx: &mut Ctx<'_>, count: isize) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    ctx.editor.walk_buffers(count).map_err(CommandError::new)?;
    ctx.request_redraw();
    Ok(())
}

/// `q`: deletes or puts back the window as a display's record says, or shows the buffer
/// before, burying the one left; with `C-u`, kills it by `C-x k`'s rules (ADR 0245).
fn quit_window(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    // The tree's window, which `q` acts on from the side window too (ADR 0121).
    let tree = ctx.editor.tree_window();
    let here = (ctx.editor.window_by_id(tree)).map_or(ctx.editor.window().buffer(), Window::buffer);
    let left = ctx.editor.quit_window().unwrap_or(here);
    ctx.request_redraw();
    if args.prefix().is_some() {
        return kill(ctx, left, false);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::commands::tests::{editor, run};
    use oso_core::buffer::Buffer;
    use oso_core::buffer::Replacement;
    use oso_core::command::{Args, Prefix};

    #[test]
    fn it_walks_back_and_forward_and_says_when_there_is_nothing_else() {
        let mut editor = editor("abc");
        let (result, _) = run(&mut editor, "previous-buffer", Args::NONE);
        assert_eq!(
            result.map_err(|e| e.to_string()),
            Err("No other buffer".to_owned())
        );
        let other = editor.add_buffer(Buffer::from_text("other", "x"));
        editor.show(other);
        let (result, effects) = run(&mut editor, "previous-buffer", Args::NONE);
        assert_eq!(result, Ok(()));
        assert!(effects.redraw);
        assert_eq!(editor.current().1.name(), "test");
        run(&mut editor, "next-buffer", Args::NONE).0.unwrap();
        assert_eq!(editor.current().1.name(), "other");
    }

    fn universal() -> Args {
        Args::with_prefix(Some(Prefix::Universal(4)))
    }

    #[test]
    fn quit_window_with_a_prefix_kills_the_buffer_it_leaves() {
        let mut editor = editor("abc");
        let other = editor.add_buffer(Buffer::from_text("other", "x"));
        editor.show(other);
        run(&mut editor, "quit-window", universal()).0.unwrap();
        assert_eq!(editor.current().1.name(), "test");
        assert!(editor.buffer(other).is_none(), "killed");
        // Without one, the buffer stays, buried.
        let other = editor.add_buffer(Buffer::from_text("other", "x"));
        editor.show(other);
        run(&mut editor, "quit-window", Args::NONE).0.unwrap();
        assert!(editor.buffer(other).is_some());
    }

    #[test]
    fn quit_window_with_a_prefix_asks_before_it_kills_unsaved_text() {
        let mut editor = editor("abc");
        let other = editor.add_buffer(Buffer::from_text("other", "x"));
        editor.show(other);
        let edit = Replacement {
            range: 0..0,
            text: "y",
        };
        editor.apply_edits(other, &[edit]).unwrap();
        run(&mut editor, "quit-window", universal()).0.unwrap();
        let tree = editor.window_by_id(editor.tree_window()).unwrap();
        assert_ne!(tree.buffer(), other, "the window is quit first");
        assert!(editor.buffer(other).is_some(), "kept until the answer");
        assert_eq!(editor.kill_asked(), Some(other));
        assert!(editor.prompt().is_some(), "asked");
    }

    #[test]
    fn quit_window_with_a_prefix_keeps_an_internal_buffer() {
        let mut editor = editor("abc");
        let messages = editor.buffer_named("*Messages*").unwrap();
        editor.show(messages);
        let (result, _) = run(&mut editor, "quit-window", universal());
        assert_eq!(result, Err("*Messages* is kept".to_owned()));
        assert!(editor.buffer(messages).is_some());
        assert_eq!(editor.current().1.name(), "test", "quit all the same");
    }

    #[test]
    fn quit_window_with_a_prefix_kills_a_lone_buffer_too() {
        let mut editor = editor("abc");
        let only = editor.window().buffer();
        let scratch = editor.buffer_named("*scratch*");
        if let Some(scratch) = scratch {
            editor.kill_buffer(scratch);
        }
        run(&mut editor, "quit-window", universal()).0.unwrap();
        assert!(
            editor.buffer(only).is_none(),
            "killed, as Emacs's `C-u q` kills it"
        );
    }
}
