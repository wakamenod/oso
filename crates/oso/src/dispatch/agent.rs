//! Running a command for the agent channel (ADR 0085): by name, only if its reach is the one
//! asked for and not `Person`, with its argument checked against its spec, and never with
//! what only a person gives: a key, typed text, the clipboard or a `y` to a question.
//!
//! Must not depend on: the channel's socket or protocol, or `app`; the host decides when the
//! channel may run anything at all.

use oso_core::buffer::{Buffer, BufferId, Mode};
use oso_core::command::{ArgSpec, BufferPurpose, Invocation, MAX_REMOTE_COUNT, Reach};
use oso_core::editor::Editor;
use oso_core::window::WindowId;

use super::args::{self, Given};
use super::{Dispatcher, Effects, Step};

/// The most bytes a text argument may come to, times the cursors it goes in at (ADR 0085).
pub const MAX_INSERTED: usize = 1 << 20;

/// Why the channel did not run a command. Its message names only a registered command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused(pub String);

impl Dispatcher {
    /// Every registered command but those `editor` hides (ADR 0191), for the channel to list
    /// those it may run.
    pub fn commands<'a>(
        &'a self,
        editor: &'a Editor,
    ) -> impl Iterator<Item = &'a oso_core::command::Command> {
        let hidden = editor.hidden_commands();
        (self.registry.iter())
            .map(|(_, command)| command)
            .filter(|command| !hidden.contains(&command.name))
    }

    /// The command `name`, if the channel may run it with `reach`: it is there, `editor` does
    /// not hide it (ADR 0191), it is no
    /// `Person` command, and `reach` is its own. Asked before anything waits for the person,
    /// so that an agent hears at once what it may never run.
    ///
    /// # Errors
    ///
    /// [`Refused`], naming only a registered command.
    pub fn by_reach(
        &self,
        editor: &Editor,
        name: &str,
        reach: Reach,
    ) -> Result<(oso_core::command::CommandId, oso_core::command::Command), Refused> {
        let refused = |why: String| Err(Refused(why));
        let Some(id) = self.registry.lookup(name) else {
            return refused("no command by that name".into());
        };
        let Some(command) = self.registry.get(id).copied() else {
            return refused("no command by that name".into());
        };
        // As if it were not there, so that the channel learns nothing of what is set up.
        if editor.hidden_commands().contains(&command.name) {
            return refused("no command by that name".into());
        }
        if command.reach == Reach::Person {
            return refused(format!("{name} needs a person at the keyboard"));
        }
        if command.reach != reach {
            let other = if command.reach == Reach::Change {
                "changes"
            } else {
                "only looks"
            };
            return refused(format!("{name} {other}; ask for its reach"));
        }
        Ok((id, command))
    }

    /// Runs the command `name` for the agent channel, if its reach is `reach`, with `given` as
    /// its count, number or text. No prompt opens for an argument: a command without the one
    /// its spec reads is refused. Returns what the host should do, and whether the command succeeded, as
    /// `run-command` does.
    ///
    /// # Errors
    ///
    /// [`Refused`] before anything runs: no such command, a `Person` command, a reach other
    /// than `reach`, an argument its spec does not take, or a yank waiting for the clipboard.
    pub fn run_for_agent(
        &mut self,
        editor: &mut Editor,
        name: &str,
        given: Given<'_>,
        reach: Reach,
    ) -> Result<(Effects, Result<(), String>), Refused> {
        // An agent's command is no key of the person's, so it ends no flash (ADR 0105).
        let before = self.view_jumped.take();
        let ran = self.run_agent_command(editor, name, given, reach);
        self.view_jumped = if self.view_jumped == Some(true) {
            Some(true)
        } else {
            before
        };
        ran
    }

    /// Refuses `answer` for the command `name`, whose spec is `args`, if that reads a command's
    /// name and `answer` is none the channel may list, so that a hidden one is not there
    /// (ADR 0290, ADR 0191). The refusal names only `name`.
    fn check_command_named(
        &self,
        editor: &Editor,
        (name, args): (&str, ArgSpec),
        answer: Option<&str>,
    ) -> Result<(), Refused> {
        let names = answer.is_some_and(|named| self.shows_command(editor, named));
        if matches!(args, ArgSpec::CommandName { .. }) && !names {
            return Err(Refused(format!("{name}: no command by that name")));
        }
        Ok(())
    }

    /// [`Dispatcher::run_for_agent`], but for the cursor flash.
    fn run_agent_command(
        &mut self,
        editor: &mut Editor,
        name: &str,
        given: Given<'_>,
        reach: Reach,
    ) -> Result<(Effects, Result<(), String>), Refused> {
        let refused = |why: String| Err(Refused(why));
        let (id, command) = self.by_reach(editor, name, reach)?;
        let refusal = docked_refusal(editor, reach)
            .or_else(|| place_refusal(editor, name))
            .or_else(|| area_refusal(editor, name))
            .or_else(|| change_refusal(editor, reach));
        if let Some(why) = refusal {
            return refused(why.into());
        }
        if self.waits_for_clipboard() {
            return refused("a yank is waiting for the clipboard".into());
        }
        // A count repeats the command's work; a number, such as a line, is only a value.
        let repeats = !matches!(
            command.args,
            oso_core::command::ArgSpec::Number { .. } | oso_core::command::ArgSpec::Line { .. }
        );
        if let Given::Count(n) = given
            && repeats
            && n.unsigned_abs() > MAX_REMOTE_COUNT.unsigned_abs()
        {
            return refused(format!("{name}'s argument is beyond ±{MAX_REMOTE_COUNT}"));
        }
        // Text goes in at every cursor, so its size times theirs is what it costs.
        let cursors = editor.window().selections.len();
        if let Given::Text(text) = given
            && text.len().saturating_mul(cursors) > MAX_INSERTED
        {
            return refused(format!(
                "the text times the cursors is more than {MAX_INSERTED} bytes"
            ));
        }
        // A buffer to show, by its name: resolved once, here, and shown as it is, so that
        // nothing makes a buffer for the agent (ADR 0094, ADR 0095).
        if let (
            ArgSpec::Buffer {
                purpose: BufferPurpose::Switch,
                ..
            },
            Given::Text(name),
        ) = (command.args, given)
        {
            let shown = showable(editor, name).map_err(|why| Refused(why.into()))?;
            return Ok(self.as_input(editor, |_, editor| {
                editor.for_agent(|editor| editor.show(shown));
                let effects = Effects {
                    redraw: true,
                    ..Effects::default()
                };
                (effects, Ok(()))
            }));
        }
        // Whatever the person's keys left stays theirs: the agent's command never takes it.
        let mapped = args::map(name, command.args, given, None).map_err(Refused)?;
        self.check_command_named(editor, (name, command.args), mapped.answer.as_deref())?;
        let invocation = Invocation {
            answer: mapped.answer.as_deref(),
            ..Invocation::default()
        };
        let args = mapped.args;
        // Its kill joins no kill of the person's, before or after it, so that what reaches the
        // OS clipboard from a person's kill never holds the agent's text (ADR 0085).
        editor.forget_kills();
        // Nothing the agent runs puts a terminal, or a list with keys of its own, in front of
        // the person's typing (ADR 0120, ADR 0121).
        if name == "delete-window" {
            // In the side window it hides `*Spaces*`, which the person then would not see
            // come back by itself (ADR 0121).
            if editor.side_window() == Some(editor.tiled().0.id()) {
                return refused(SIDE_REFUSED.into());
            }
            if another_takes_keys(editor) {
                return refused(KEYS_REFUSED.into());
            }
        }
        let before = (editor.tiled().0.id(), editor.tiled().0.buffer());
        // A selection put back raises nothing, so that the agent cannot choose which session a
        // worktree's requests go to (ADR 0171).
        let order = editor.buffers_by_recency();
        // The prompts it opens are the agent's, and say so (ADR 0085). What it queues to save
        // its caller starts as the agent's (ADR 0108).
        let mut ran = self.as_input(editor, |this, editor| {
            editor.for_agent(|editor| {
                let (effects, result) = this.execute(editor, id, args, invocation, Step::Apart);
                let effects = effects.union(this.after_prompts(editor));
                (effects, result.map_err(|e| e.to_string()))
            })
        });
        editor.forget_kills();
        if took_the_keys(editor, before) {
            editor.restore_buffer_order(&order);
            ran.1 = Err(KEYS_REFUSED.into());
        }
        Ok(ran)
    }
}

/// Why the agent may not change the current buffer, if it may not.
fn change_refusal(editor: &Editor, reach: Reach) -> Option<&'static str> {
    if reach != Reach::Change {
        return None;
    }
    let buffer = editor.current().1;
    // The hosts the person lets agents open or show them are theirs to change, even while
    // shown: the person's next save would write what an agent put in (ADR 0206).
    if buffer.kept_from_agent_changes() {
        return Some(SITES_REFUSED);
    }
    // A commit's message is the person's to write until `draft_set` (ADR 0127, Q6), and a
    // pull request's (step 5a); the agent may read them. So is a review's message, which goes
    // to the agent (ADR 0122, step 12, Q7), and a brief, which starts a session as the
    // person's words (ADR 0121 step 4, ADR 0165).
    match buffer.mode() {
        Mode::GitCommit | Mode::GitPrMessage => Some(MESSAGE_REFUSED),
        Mode::ReviewMessage => Some(REVIEW_MESSAGE_REFUSED),
        Mode::Brief | Mode::Composer | Mode::Plan => Some(BRIEF_REFUSED),
        _ => None,
    }
}

/// Why the agent may not run `name` now, if it would go to a place in a buffer it may not be
/// shown: `pop-global-mark`'s newest place, checked before anything moves (ADR 0190).
fn place_refusal(editor: &Editor, name: &str) -> Option<&'static str> {
    let (buffer, _) = editor.global_marks().iter().next()?;
    (name == "pop-global-mark" && editor.buffer(buffer).and_then(unshowable).is_some())
        .then_some("the newest global mark is in a buffer the agent is not shown; ask the person")
}

/// Why the agent may not run `name` in the browser area (ADR 0234): its pages are the person's
/// to close, and its width the person's, remembered on disk.
fn area_refusal(editor: &Editor, name: &str) -> Option<&'static str> {
    if !editor.area_selected() {
        return None;
    }
    match name {
        "delete-window" | "delete-other-windows" => Some(AREA_REFUSED),
        "enlarge-window-horizontally" | "shrink-window-horizontally" => Some(AREA_WIDTH_REFUSED),
        _ => None,
    }
}

/// Why the agent may not select a terminal or a list with keys of its own, such as
/// `*Spaces*`: the person's next keys would go to its program, or act on the list's rows.
const KEYS_REFUSED: &str = "switching to a terminal or a list with keys of its own is the person's";

/// Why the agent may not change a commit's message the person has in front.
const MESSAGE_REFUSED: &str = "a commit's message is the person's to write; ask the person";

/// Why the agent may not change a buffer of a file the person keeps for themselves: the hosts
/// they let agents open or show them (ADR 0206), or the Org files that tangle unasked (ADR 0228).
const SITES_REFUSED: &str = concat!(
    "that buffer is a file the person keeps for themselves, ",
    "such as the sites agents may open or the Org files that tangle unasked: it is theirs to change"
);

/// Why the agent may not change a review's message before it is sent to it (ADR 0122, Q7).
const REVIEW_MESSAGE_REFUSED: &str = "a review's message is the person's to send; ask the person";

/// Why the agent may not change a brief before the person sends it (ADR 0165).
const BRIEF_REFUSED: &str = concat!(
    "a brief, a message being composed or a plan being edited is the person's to write; ",
    "ask the person"
);

/// Why the agent may not change a window docked under a session's transcript (ADR 0170).
/// Why an agent's command of `reach` does not run in the selected window, if it is docked: a
/// docked window's text is a session's, the person's to write (ADR 0170); a card or a request's line is
/// theirs to read too, as no view of it may hide what it asks (ADR 0165, step 2e-2). So is a
/// plan being edited, though not docked: a region or cursors an agent left would steer the
/// person's typing into what `C-c C-c` approves (part 3d).
fn docked_refusal(editor: &Editor, reach: Reach) -> Option<&'static str> {
    // So are a listing's names being edited: `C-c C-c` renames what they say (ADR 0134).
    if editor.listing_names_editing(editor.current().0.buffer()) {
        return Some(NAMES_REFUSED);
    }
    match editor.current().1.mode() {
        Mode::Plan => return Some(PLAN_REFUSED),
        // A question's answer input is the person's to write, and its choices theirs to read; a
        // call's questions' float theirs to pick in and send (ADR 0310).
        Mode::Answer | Mode::Questions => return Some(CARD_REFUSED),
        _ => {}
    }
    match editor.tiled().0.docked()? {
        (_, oso_core::window::DockSlot::Card) => Some(CARD_REFUSED),
        _ if reach == Reach::Change => Some(DOCK_REFUSED),
        _ => None,
    }
}

const DOCK_REFUSED: &str = "what is docked under a session is the person's; ask the person";

/// What an agent is told while a listing's names are being edited.
const NAMES_REFUSED: &str =
    "a listing's names are being edited: they are the person's to write and rename";

/// What an agent is told while a native session's plan is edited.
const PLAN_REFUSED: &str =
    "a native session's plan is being edited: it is the person's to write and approve";

/// What an agent is told while a native session's card or request's line is selected.
const CARD_REFUSED: &str =
    "a native session's request is selected: it is the person's to read and answer";

/// Why the agent may not delete the side window.
const SIDE_REFUSED: &str = "hiding the list of sessions is the person's";

/// Why the agent may not delete a window of the browser area.
const AREA_REFUSED: &str = "closing a page in the browser area is the person's";

/// Why the agent may not change the browser area's width.
const AREA_WIDTH_REFUSED: &str = "the browser area's width is the person's";

/// Whether the person's next keys go to the side window, a docked window (ADR 0170), or a
/// buffer with keys of its own.
fn keys_elsewhere(editor: &Editor) -> bool {
    let now = editor.tiled().0;
    editor.side_window() == Some(now.id())
        || now.docked().is_some()
        || has_own_keys(editor.shown(now).mode())
}

/// Whether a tree's window other than the selected one shows a buffer with keys of its own,
/// which deleting the selected one may select. The side window is left out, as a deletion
/// never selects it (ADR 0121).
fn another_takes_keys(editor: &Editor) -> bool {
    let selected = editor.tiled().0.id();
    let side = editor.side_window();
    editor.frame().windows().iter().any(|(id, _)| {
        *id != selected
            && Some(*id) != side
            && editor
                .window_by_id(*id)
                .is_some_and(|window| has_own_keys(editor.shown(window).mode()))
    })
}

/// Whether the agent's command just put keys of the person's elsewhere: selecting the side
/// window, or another window that shows a buffer with keys of its own, or showing one in the
/// selected window. If so, the window selected `before` is selected again, and the buffer it
/// showed shown again; if that cannot be, as when the frame no longer has room for the side
/// window, a window or buffer whose keys are the ordinary ones is put in front instead.
fn took_the_keys(editor: &mut Editor, before: (WindowId, BufferId)) -> bool {
    let now = editor.tiled().0;
    if !keys_elsewhere(editor) || (now.id(), now.buffer()) == before {
        return false;
    }
    let (window, buffer) = before;
    if now.id() == window {
        editor.show(buffer);
    } else {
        editor.select_window(window);
    }
    let now = editor.tiled().0;
    if (now.id(), now.buffer()) != before && keys_elsewhere(editor) {
        put_ordinary_keys_in_front(editor);
    }
    true
}

/// Selects a tree's window whose buffer has the ordinary keys, or, with none, shows such a
/// buffer, the most recent first, in the tree's window: `*Messages*` is one at least.
fn put_ordinary_keys_in_front(editor: &mut Editor) {
    let side = editor.side_window();
    let ordinary = editor.frame().windows().iter().find_map(|(id, regions)| {
        let window = editor.window_by_id(*id)?;
        let shown = editor.shown(window);
        (Some(*id) != side && regions.text.columns > 0 && unshowable(shown).is_none())
            .then_some(*id)
    });
    if let Some(id) = ordinary {
        editor.select_window(id);
        return;
    }
    let buffer = editor
        .buffers_by_recency()
        .into_iter()
        .find(|id| editor.buffer(*id).is_some_and(|b| unshowable(b).is_none()));
    if let Some(buffer) = buffer {
        editor.show(buffer);
    }
}

/// The buffer named `name`, if the agent may show it: one `C-x b` lists, as the channel
/// makes no buffer (ADR 0094); not one that may hold secrets or is still loading; and one
/// whose keys are the ordinary ones, so that the person's typing never reaches the bare keys
/// of a list such as `*Emergency Copies*` (ADR 0095). The reason never quotes the name, which
/// is the agent's text.
fn showable(editor: &Editor, name: &str) -> Result<BufferId, &'static str> {
    let Some((id, buffer)) = editor
        .buffer_named(name)
        .and_then(|id| Some((id, editor.buffer(id)?)))
    else {
        return Err("no buffer by that name; the channel makes none");
    };
    match unshowable(buffer) {
        None => Ok(id),
        Some(Unshowable::Secret) => {
            Err("that buffer may hold secrets, so it is not shown; ask the person")
        }
        Some(Unshowable::Opening) => Err("that buffer is still opening; try again"),
        Some(Unshowable::Loading) => Err("that buffer is still loading; try again"),
        Some(Unshowable::OwnKeys) => Err("that buffer's keys are the person's; ask the person"),
        Some(Unshowable::Withheld) => Err("only the person reads that buffer; ask the person"),
    }
}

/// Why the agent channel may not show a buffer that exists, whether by name or for an `open` of
/// a file it already holds (ADR 0094, ADR 0095).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unshowable {
    /// It may hold secrets, or is not judged yet.
    Secret,
    /// The channel is still opening it: it is shown only once its open checked it.
    Opening,
    /// It is still loading.
    Loading,
    /// It has keys of its own, which the person's typing would then reach.
    OwnKeys,
    /// It is withheld from the agent channel, though it holds no secret, such as
    /// `*Session explain*` (ADR 0121).
    Withheld,
}

/// Why the channel may not show `buffer`, if it may not. One check for every way it shows one.
pub fn unshowable(buffer: &Buffer) -> Option<Unshowable> {
    if buffer.is_secret() {
        Some(Unshowable::Secret)
    } else if buffer.withheld_from_agents() {
        Some(Unshowable::Withheld)
    } else if buffer.agent_pending() {
        Some(Unshowable::Opening)
    } else if buffer.loading().is_some() {
        Some(Unshowable::Loading)
    } else if has_own_keys(buffer.mode()) {
        Some(Unshowable::OwnKeys)
    } else {
        None
    }
}

/// Whether a buffer in `mode` takes keys of its own, which the person's typing would reach. A
/// match with no wildcard, so that a new mode says.
#[expect(
    clippy::too_many_lines,
    reason = "an arm for each mode, with no wildcard, so that a new mode says"
)]
fn has_own_keys(mode: Mode) -> bool {
    match mode {
        // A terminal's keys go to its program (ADR 0120).
        Mode::CopyList
        | Mode::CopyView
        | Mode::Brief
        | Mode::Composer
        | Mode::Worktrees
        | Mode::SpacePulls
        | Mode::SpaceFinish
        | Mode::SpaceDelete
        | Mode::SessionHosts
        | Mode::PdfOutline
        | Mode::PdfOccur
        | Mode::Review
        | Mode::ReviewFiles
        | Mode::ReviewCommits
        | Mode::Terminal
        | Mode::TerminalCopy
        | Mode::Directory
        | Mode::GitStatus
        | Mode::GitGraph
        | Mode::GitBlame
        | Mode::GitPr
        | Mode::GitPrList
        | Mode::GitIssueList
        | Mode::GitIssue
        | Mode::GitCommit
        | Mode::GitPrMessage
        | Mode::ReviewMessage
        | Mode::GitLog
        | Mode::ShellOutput
        | Mode::FlutterLog
        | Mode::Jejeje
        | Mode::Usage
        | Mode::SideQuestion
        | Mode::PageList
        | Mode::Tangle
        | Mode::Conversation
        | Mode::RenamePreview
        | Mode::GitDiscarded
        | Mode::NativeSession
        | Mode::Card
        | Mode::Request
        | Mode::Answer
        | Mode::Questions
        | Mode::Plan
        | Mode::Enghi
        | Mode::Sessions => true,
        // A page takes the person's keys while its window is selected (ADR 0206, B3a), and its
        // text's `RET` opens a link (B4c).
        Mode::Page | Mode::PageText => true,
        // Help's keys only quit and scroll its window (ADR 0247), as a picture's and a PDF's
        // only move through it. A diff's move, and visit a hunk's source, which takes the
        // person's key (ADR 0334).
        Mode::Fundamental
        | Mode::Help
        | Mode::Diff
        | Mode::SessionMove
        | Mode::Image(_)
        | Mode::Pdf
        | Mode::Todo
        | Mode::Rust
        | Mode::Markdown
        | Mode::Toml
        | Mode::Go
        | Mode::TypeScript
        | Mode::Tsx
        | Mode::JavaScript
        | Mode::Html
        | Mode::Css
        | Mode::Json
        | Mode::Yaml
        | Mode::Latex
        | Mode::Swift
        | Mode::Org
        | Mode::C
        | Mode::Cpp
        | Mode::Ruby
        | Mode::Bash
        | Mode::Dart
        | Mode::Python
        | Mode::Makefile
        | Mode::Dockerfile
        | Mode::Just
        | Mode::Sql
        | Mode::EmacsLisp
        | Mode::Lua => false,
    }
}

#[cfg(test)]
mod tests {
    use super::{Given, Refused};
    use crate::dispatch::Dispatcher;
    use oso_core::buffer::Buffer;
    use oso_core::command::MAX_REMOTE_COUNT;
    use oso_core::command::Reach;
    use oso_core::editor::Editor;
    use oso_core::window::ViewSize;

    fn editor(text: &str) -> Editor {
        editor_with("notes.md", text)
    }

    fn editor_with(name: &str, text: &str) -> Editor {
        let mut editor = Editor::with_buffer(Buffer::from_text(name, text));
        editor.set_view_size(ViewSize::new(10, 40));
        editor
    }

    fn cursor(editor: &Editor) -> usize {
        editor.window().selections.primary().cursor
    }

    fn refusal(
        dispatcher: &mut Dispatcher,
        editor: &mut Editor,
        name: &str,
        given: Given<'_>,
        reach: Reach,
    ) -> String {
        match dispatcher.run_for_agent(editor, name, given, reach) {
            Err(Refused(why)) => why,
            Ok(outcome) => panic!("{name} ran: {outcome:?}"),
        }
    }

    #[test]
    fn an_agent_cannot_change_a_buffer_kept_from_its_changes_but_may_change_another() {
        let mut dispatcher = Dispatcher::new();
        let mut list = Buffer::from_text("show-sites", "example.com\n");
        list.keep_from_agent_changes();
        let mut editor = Editor::with_buffer(list);
        editor.set_view_size(ViewSize::new(10, 40));
        let why = refusal(
            &mut dispatcher,
            &mut editor,
            "insert",
            Given::Text("agent.example\n"),
            Reach::Change,
        );
        assert!(why.contains("theirs to change"), "{why}");
        assert_eq!(editor.current().1.text().to_string(), "example.com\n");
        let mut editor = editor_with("notes.md", "");
        let (_, ran) = dispatcher
            .run_for_agent(&mut editor, "insert", Given::Text("y"), Reach::Change)
            .unwrap();
        ran.unwrap();
        assert_eq!(editor.current().1.text().to_string(), "y");
    }

    #[test]
    fn no_command_of_an_agents_runs_while_a_permission_card_is_selected() {
        use oso_core::buffer::Mode;
        use oso_core::window::DockSlot;
        let (mut dispatcher, mut editor) = (Dispatcher::new(), editor(""));
        let host = editor.add_native_session_buffer("*claude: s*");
        editor.show(host);
        let card = editor.add_internal_buffer("*card: s*", Mode::Card);
        editor.set_internal_text(card, "Bash wants to run\n│ $ ls\n[y] allow once");
        editor.set_dock(host, DockSlot::Card, Some(card));
        let window = editor.dock_window(host, DockSlot::Card).unwrap();
        editor.select_window(window);
        // Not even a look, as a scroll could hide what the card asks.
        let why = refusal(
            &mut dispatcher,
            &mut editor,
            "scroll-up-command",
            Given::Count(2),
            Reach::Look,
        );
        assert!(why.contains("request is selected"), "{why}");
        let why = refusal(
            &mut dispatcher,
            &mut editor,
            "toggle-truncate-lines",
            Given::Nothing,
            Reach::Look,
        );
        assert!(why.contains("request is selected"), "{why}");
    }

    #[test]
    fn no_command_of_an_agents_runs_while_a_requests_line_is_selected() {
        use oso_core::buffer::Mode;
        use oso_core::window::DockSlot;
        let (mut dispatcher, mut editor) = (Dispatcher::new(), editor(""));
        let host = editor.add_native_session_buffer("*claude: s*");
        editor.show(host);
        let line = editor.add_internal_buffer("*request: s*", Mode::Request);
        editor.set_internal_text(line, " y  allow   n  deny");
        editor.set_dock(host, DockSlot::Card, Some(line));
        let window = editor.dock_window(host, DockSlot::Card).unwrap();
        editor.select_window(window);
        // Not even a look, as a scroll could hide the keys.
        for (name, given, reach) in [
            ("scroll-up-command", Given::Count(2), Reach::Look),
            ("other-window", Given::Nothing, Reach::Look),
            ("toggle-truncate-lines", Given::Nothing, Reach::Look),
            ("insert", Given::Text("y"), Reach::Change),
        ] {
            let why = refusal(&mut dispatcher, &mut editor, name, given, reach);
            assert!(
                why.contains("the person's to read and answer"),
                "{name}: {why}"
            );
        }
        assert_eq!(editor.tiled().0.id(), window);
        assert!(super::has_own_keys(Mode::Request));
    }

    /// A web page takes the person's keys while its window is selected (ADR 0206, B3a): no
    /// agent's command may put them there, and the channel shows none.
    #[test]
    fn a_page_takes_the_persons_keys() {
        assert!(super::has_own_keys(oso_core::buffer::Mode::Page));
    }

    /// A question's answer input (ADR 0182), docked in the composer's slot, takes no command of an
    /// agent's, a look included: what it holds is the person's own answer, and a scroll or a mark
    /// moved there would steer what `C-c C-c` gives.
    #[test]
    fn no_command_of_an_agents_runs_while_a_questions_answer_input_is_selected() {
        use oso_core::buffer::Mode;
        use oso_core::window::DockSlot;
        let (mut dispatcher, mut editor) = (Dispatcher::new(), editor(""));
        let host = editor.add_native_session_buffer("*claude: s*");
        editor.show(host);
        let mut answer = Buffer::from_text("*answer: s*", "my own");
        assert!(answer.set_mode(Mode::Answer));
        answer.withhold_from_agents();
        let answer = editor.add_buffer(answer);
        editor.set_dock(host, DockSlot::Composer, Some(answer));
        let window = editor.dock_window(host, DockSlot::Composer).unwrap();
        editor.select_window(window);
        for (name, given, reach) in [
            ("forward-char", Given::Nothing, Reach::Look),
            ("set-mark-command", Given::Nothing, Reach::Look),
            ("other-window", Given::Nothing, Reach::Look),
            ("insert", Given::Text("y"), Reach::Change),
        ] {
            let why = refusal(&mut dispatcher, &mut editor, name, given, reach);
            assert!(
                why.contains("the person's to read and answer"),
                "{name}: {why}"
            );
        }
        assert_eq!(editor.tiled().0.id(), window);
        let text = editor.buffer(answer).unwrap().text().to_string();
        assert_eq!(text, "my own", "nothing typed");
        assert!(super::has_own_keys(Mode::Answer));
    }

    /// A call's questions' float (ADR 0310) takes no command of an agent's, a look included: its
    /// picks are the person's, and a mark or a scroll moved there would steer what they send.
    #[test]
    fn no_command_of_an_agents_runs_while_a_questions_float_is_selected() {
        use oso_core::buffer::Mode;
        use oso_core::frame::{Bound, FloatPlace, Percent};
        let (mut dispatcher, mut editor) = (Dispatcher::new(), editor(""));
        let host = editor.add_native_session_buffer("*claude: s*");
        editor.show(host);
        let float = editor.add_internal_buffer("*questions: s*", Mode::Questions);
        editor.set_internal_text(float, " Which?\n› ○ 1 A\n");
        let bound = Bound {
            max: 40,
            share: Percent::new(100),
            least: 1,
        };
        let place = FloatPlace::Centred {
            columns: bound,
            rows: bound,
        };
        editor.open_request_float(float, place).unwrap();
        assert_eq!(editor.window().buffer(), float);
        for (name, given, reach) in [
            ("forward-char", Given::Nothing, Reach::Look),
            ("set-mark-command", Given::Nothing, Reach::Look),
            ("insert", Given::Text("y"), Reach::Change),
        ] {
            let why = refusal(&mut dispatcher, &mut editor, name, given, reach);
            assert!(
                why.contains("the person's to read and answer"),
                "{name}: {why}"
            );
        }
        assert_eq!(editor.window().buffer(), float, "it is still selected");
        assert!(super::has_own_keys(Mode::Questions));
    }

    /// A plan's edit (ADR 0165, part 3d) takes no command of an agent's, a look included, as
    /// cursors or a region would steer the person's typing into the plan they approve.
    #[test]
    fn no_command_of_an_agents_runs_while_a_plan_is_edited() {
        use oso_core::buffer::Mode;
        let (mut dispatcher, mut editor) = (Dispatcher::new(), editor(""));
        let mut plan = Buffer::from_text("*plan: s*", "Write hello.txt\nThen test it\n");
        assert!(plan.set_mode(Mode::Plan));
        plan.withhold_from_agents();
        let id = editor.add_buffer(plan);
        editor.show(id);
        for (name, reach) in [
            ("set-mark-command", Reach::Look),
            ("forward-char", Reach::Look),
            ("insert", Reach::Change),
        ] {
            let given = if reach == Reach::Change {
                Given::Text("x")
            } else {
                Given::Nothing
            };
            let why = refusal(&mut dispatcher, &mut editor, name, given, reach);
            assert!(why.contains("plan is being edited"), "{name}: {why}");
        }
    }

    #[test]
    fn no_command_of_an_agents_runs_while_a_listings_names_are_edited() {
        use oso_core::editor::{Listing, ListingShown, NameField};
        use std::path::PathBuf;
        let (mut dispatcher, mut editor) = (Dispatcher::new(), editor(""));
        let id = editor.add_listing(PathBuf::from("/tmp/d"));
        editor.show(id);
        let text = "  /tmp/d:\n  -rw-  a.md\n";
        let shown = ListingShown {
            record: Listing {
                directory: PathBuf::from("/tmp/d"),
                header_lines: 1,
                name_column: 8,
                rows: 1,
                details: true,
                ..Listing::default()
            },
            highlights: oso_core::syntax::Highlights::new(text.len()),
            resolved: Some(vec![PathBuf::from("/tmp/d")]),
            line: 1,
            lines: Vec::new(),
        };
        let loaded = oso_core::load::decode_all(text.as_bytes(), Default::default());
        editor.set_listing_text(id, loaded, shown);
        assert!(editor.edit_listing_names(
            id,
            &[NameField {
                line: 1,
                len: 4,
                target: None,
            }]
        ));
        // Not even a look: cursors an agent left would steer what the person types.
        for (name, given, reach) in [
            ("forward-char", Given::Nothing, Reach::Look),
            ("insert", Given::Text("x"), Reach::Change),
        ] {
            let why = refusal(&mut dispatcher, &mut editor, name, given, reach);
            assert!(why.contains("names are being edited"), "{why}");
        }
        assert_eq!(editor.buffer(id).unwrap().text().to_string(), text);
    }

    #[test]
    fn the_persons_key_lets_an_agents_open_go_and_the_agents_command_does_not() {
        use oso_core::buffer::{Start, Starts};
        let (mut dispatcher, mut editor) = (Dispatcher::new(), editor("abcdef"));
        let id = editor.window().buffer();
        let server = Starts::of(Start::ServerStart);
        editor
            .buffer_mut(id)
            .unwrap()
            .carry_waits(server, Starts::NONE);
        let (_, result) = dispatcher
            .run_for_agent(&mut editor, "forward-char", Given::Count(1), Reach::Look)
            .unwrap();
        assert_eq!(result, Ok(()));
        assert!(editor.take_released_starts().is_empty(), "the agent's");
        let keys = "C-f".parse::<oso_core::key::KeySequence>().unwrap().0;
        dispatcher.handle_keys(&mut editor, keys);
        assert_eq!(editor.take_released_starts(), [(id, server)]);
        assert!(editor.buffer(id).unwrap().waits().is_empty());
    }

    #[test]
    fn the_persons_answer_to_the_agents_question_lets_nothing_go() {
        use oso_core::buffer::{Start, Starts};
        let server = Starts::of(Start::ServerStart);
        for answer in ["y", "n", "C-g"] {
            let (mut dispatcher, mut editor) = (Dispatcher::new(), editor("abcdef"));
            let id = editor.window().buffer();
            editor
                .buffer_mut(id)
                .unwrap()
                .carry_waits(server, Starts::NONE);
            editor
                .for_agent(|editor| editor.ask("Save notes.md?", "forward-char"))
                .unwrap();
            editor.open_waiting_prompt().unwrap();
            let keys = answer.parse::<oso_core::key::KeySequence>().unwrap().0;
            dispatcher.handle_keys(&mut editor, keys);
            assert!(editor.prompt().is_none(), "{answer} answered or put it off");
            assert!(editor.take_released_starts().is_empty(), "{answer}");
            assert_eq!(editor.buffer(id).unwrap().open_waits(), server, "{answer}");
        }
    }

    #[test]
    fn the_dev_sockets_command_lets_nothing_go() {
        use oso_core::buffer::{Start, Starts};
        let (mut dispatcher, mut editor) = (Dispatcher::new(), editor("abcdef"));
        let id = editor.window().buffer();
        let server = Starts::of(Start::ServerStart);
        editor
            .buffer_mut(id)
            .unwrap()
            .carry_waits(server, Starts::NONE);
        let (_, result) = dispatcher.run_command(&mut editor, "forward-char", None);
        assert_eq!(result, Ok(()));
        assert!(editor.take_released_starts().is_empty());
    }

    #[test]
    fn runs_a_look_command_with_a_count() {
        let (mut dispatcher, mut editor) = (Dispatcher::new(), editor("abcdef"));
        let (_, result) = dispatcher
            .run_for_agent(&mut editor, "forward-char", Given::Count(3), Reach::Look)
            .unwrap();
        assert_eq!(result, Ok(()));
        assert_eq!(cursor(&editor), 3);
        let (_, result) = dispatcher
            .run_for_agent(&mut editor, "goto-line", Given::Count(1), Reach::Look)
            .unwrap();
        assert_eq!(result, Ok(()));
        assert!(editor.prompt().is_none());
    }

    #[test]
    fn switches_by_name_only_to_a_listed_buffer_that_may_be_shown() {
        use std::path::PathBuf;
        let (mut dispatcher, mut editor) = (Dispatcher::new(), editor("abc"));
        let todo = editor.add_buffer(Buffer::from_text("todo.md", "x"));
        let env = PathBuf::from("/tmp/.env");
        let mut secret = Buffer::visiting(env.clone());
        secret.judge_secret(Some(&[env]));
        editor.add_buffer(secret);
        // Not judged yet: it may hold secrets until it is.
        editor.add_buffer(Buffer::visiting(PathBuf::from("/tmp/later.txt")));
        let buffers = editor.buffers().count();
        let mut switch = |editor: &mut Editor, name| {
            dispatcher.run_for_agent(editor, "switch-to-buffer", Given::Text(name), Reach::Look)
        };
        let (_, result) = switch(&mut editor, "todo.md").unwrap();
        assert_eq!(result, Ok(()));
        assert_eq!(editor.window().buffer(), todo);
        let (_, result) = switch(&mut editor, "*Messages*").unwrap();
        assert_eq!(result, Ok(()), "an internal buffer C-x b lists");
        let messages = editor.window().buffer();
        for (name, why) in [
            ("missing.md", "no buffer by that name"),
            (".env", "may hold secrets"),
            ("later.txt", "may hold secrets"),
        ] {
            let Err(Refused(refused)) = switch(&mut editor, name) else {
                panic!("{name} was shown");
            };
            assert!(refused.contains(why), "{name}: {refused}");
            assert!(
                !refused.contains(name),
                "the agent's text is not quoted: {refused}"
            );
        }
        assert_eq!(editor.window().buffer(), messages, "nothing else showed");
        assert_eq!(
            editor.buffers().count(),
            buffers,
            "the channel made no buffer"
        );
    }

    /// Runs `switch-to-buffer` for the agent with `name`, and returns why it was refused.
    fn refused_switch(dispatcher: &mut Dispatcher, editor: &mut Editor, name: &str) -> String {
        refusal(
            dispatcher,
            editor,
            "switch-to-buffer",
            Given::Text(name),
            Reach::Look,
        )
    }

    fn keys(text: &str) -> Vec<oso_core::key::KeyPress> {
        text.parse::<oso_core::key::KeySequence>().unwrap().0
    }

    /// Runs `name` for the agent as a `Look` command, and says what it came to.
    fn look(dispatcher: &mut Dispatcher, editor: &mut Editor, name: &str) -> Result<(), String> {
        match dispatcher.run_for_agent(editor, name, Given::Nothing, Reach::Look) {
            Ok((_, ran)) => ran,
            Err(Refused(why)) => Err(why),
        }
    }

    #[test]
    fn the_agent_never_walks_buffers_onto_a_terminal() {
        let (mut dispatcher, mut editor) = (Dispatcher::new(), editor("abc"));
        let notes = editor.window().buffer();
        let terminal = editor.add_terminal_buffer("*terminal*");
        let other = editor.add_buffer(Buffer::from_text("other.md", ""));
        for name in [
            "previous-buffer",
            "next-buffer",
            "previous-buffer",
            "next-buffer",
        ] {
            let _ = look(&mut dispatcher, &mut editor, name);
            assert_ne!(editor.window().buffer(), terminal, "{name}");
        }
        assert!([notes, other].contains(&editor.window().buffer()));
        // The person's own walk still reaches it, once it was shown.
        editor.show(terminal);
        editor.show(notes);
        dispatcher.handle_keys(&mut editor, keys("M-,"));
        assert_eq!(editor.window().buffer(), terminal);
    }

    #[test]
    fn the_agent_never_selects_a_window_that_shows_a_terminal() {
        let (mut dispatcher, mut editor) = (Dispatcher::new(), editor("abc"));
        let notes = editor.window().buffer();
        dispatcher.handle_keys(&mut editor, keys("C-x 2 C-x o"));
        let terminal = editor.add_terminal_buffer("*terminal*");
        editor.show(terminal);
        dispatcher.handle_keys(&mut editor, keys("C-x o"));
        let selected = editor.tiled().0.id();
        assert_eq!(editor.window().buffer(), notes);
        let ran = look(&mut dispatcher, &mut editor, "other-window");
        assert_eq!(ran, Err(super::KEYS_REFUSED.into()));
        assert_eq!(editor.tiled().0.id(), selected, "selected again");
        assert_eq!(editor.window().buffer(), notes);
        let deleted = look(&mut dispatcher, &mut editor, "delete-window");
        assert_eq!(deleted, Err(super::KEYS_REFUSED.into()));
        assert_eq!(editor.frame().windows().len(), 2, "nothing deleted");
        // The person's own C-x o still goes there.
        dispatcher.handle_keys(&mut editor, keys("C-x o"));
        assert_eq!(editor.window().buffer(), terminal);
    }

    /// An editor 120 columns wide with `*Spaces*` in the side window, as the host shows it,
    /// and two tree windows side by side, the first selected. Returns the side window's name.
    fn with_side_list() -> (Dispatcher, Editor, oso_core::window::WindowId) {
        use oso_core::buffer::Mode;
        use oso_core::frame::FrameSize;
        let (dispatcher, mut editor) = (Dispatcher::new(), editor("abc"));
        editor.set_frame_size(FrameSize {
            rows: 24,
            columns: 120,
        });
        editor
            .split_window(oso_core::frame::Way::Across, false)
            .unwrap();
        let list = editor.add_internal_buffer("*Spaces*", Mode::Sessions);
        editor.buffer_mut(list).unwrap().withhold_from_agents();
        let side = editor.show_side_window(list, 32);
        (dispatcher, editor, side)
    }

    #[test]
    fn the_agent_never_selects_the_side_window() {
        let (mut dispatcher, mut editor, side) = with_side_list();
        let selected = editor.tiled().0.id();
        let ran = look(&mut dispatcher, &mut editor, "windmove-left");
        assert_eq!(ran, Err(super::KEYS_REFUSED.into()));
        assert_eq!(editor.tiled().0.id(), selected, "selected again");
        // The person's own windmove still goes there.
        let _ = dispatcher.run_command(&mut editor, "windmove-left", None);
        assert_eq!(editor.tiled().0.id(), side);
    }

    #[test]
    fn the_agents_delete_window_never_lands_in_the_side_window() {
        let (mut dispatcher, mut editor, side) = with_side_list();
        let first = editor.tiled().0.id();
        // The person selects the list, then the other tree window: the list was selected
        // more recently than the first.
        editor.select_window(side);
        dispatcher.handle_keys(&mut editor, keys("C-x o"));
        assert_eq!(editor.tiled().0.id(), first);
        dispatcher.handle_keys(&mut editor, keys("C-x o"));
        let second = editor.tiled().0.id();
        assert_ne!(second, first);
        editor.select_window(side);
        editor.select_window(second);
        assert_eq!(look(&mut dispatcher, &mut editor, "delete-window"), Ok(()));
        assert_eq!(editor.tiled().0.id(), first);
        assert_eq!(editor.side_window(), Some(side));
    }

    #[test]
    fn the_agent_never_closes_a_page_in_the_browser_area() {
        let (mut dispatcher, mut editor) = (Dispatcher::new(), editor("abc"));
        editor.set_frame_size(oso_core::frame::FrameSize {
            rows: 24,
            columns: 120,
        });
        let page = editor.add_page_buffer("example.com");
        let area = editor.place_page(page).unwrap().window();
        editor.select_window(area);
        let ran = look(&mut dispatcher, &mut editor, "delete-window");
        assert_eq!(ran, Err(super::AREA_REFUSED.into()));
        assert_eq!(editor.area_windows(), [area]);
        // Nor makes one of its windows the area's only one.
        let below = editor
            .split_area_window(oso_core::frame::Way::Down, true)
            .unwrap();
        let ran = look(&mut dispatcher, &mut editor, "delete-other-windows");
        assert_eq!(ran, Err(super::AREA_REFUSED.into()));
        assert_eq!(editor.area_windows(), [area, below]);
        editor.select_window(area);
        let share = editor.area_share();
        for name in ["enlarge-window-horizontally", "shrink-window-horizontally"] {
            let ran = look(&mut dispatcher, &mut editor, name);
            assert_eq!(ran, Err(super::AREA_WIDTH_REFUSED.into()), "{name}");
        }
        assert_eq!(editor.area_share(), share);
    }

    #[test]
    fn the_agent_never_hides_the_side_window() {
        let (mut dispatcher, mut editor, side) = with_side_list();
        editor.select_window(side);
        let ran = look(&mut dispatcher, &mut editor, "delete-window");
        assert_eq!(ran, Err(super::SIDE_REFUSED.into()));
        assert_eq!(editor.side_window(), Some(side));
    }

    #[test]
    fn a_frame_with_no_room_left_for_the_side_window_never_leaves_a_terminal_in_front() {
        use oso_core::buffer::Mode;
        use oso_core::frame::FrameSize;
        let (mut dispatcher, mut editor) = (Dispatcher::new(), editor("abc"));
        // Room for the list, narrowed to 25 columns, and a tree's window without line
        // numbers; with them, under the 24 it narrows to (ADR 0131).
        editor.set_frame_size(FrameSize {
            rows: 24,
            columns: 36,
        });
        let terminal = editor.add_terminal_buffer("*terminal*");
        editor.show(terminal);
        let list = editor.add_internal_buffer("*Spaces*", Mode::Sessions);
        editor.buffer_mut(list).unwrap().withhold_from_agents();
        let side = editor.show_side_window(list, 32);
        editor.select_window(side);
        assert_eq!(editor.tiled().0.id(), side);
        // Line numbers widen the gutter the tree counts at its next resize, and the frame
        // then has no room for the list.
        let numbers = look(
            &mut dispatcher,
            &mut editor,
            "global-display-line-numbers-mode",
        );
        assert_eq!(numbers, Ok(()));
        let _ = look(&mut dispatcher, &mut editor, "enlarge-window-horizontally");
        let _ = look(&mut dispatcher, &mut editor, "balance-windows");
        let now = editor.tiled().0;
        assert_ne!(now.id(), side);
        assert!(
            !editor.shown(now).is_terminal(),
            "the person's keys reach no program"
        );
    }

    #[test]
    fn the_agent_never_selects_a_window_whose_buffer_has_keys_of_its_own() {
        use oso_core::buffer::Mode;
        let (mut dispatcher, mut editor) = (Dispatcher::new(), editor("abc"));
        let notes = editor.window().buffer();
        dispatcher.handle_keys(&mut editor, keys("C-x 2 C-x o"));
        let view = editor.add_internal_buffer("*copy of notes.txt*", Mode::CopyView);
        editor.show(view);
        dispatcher.handle_keys(&mut editor, keys("C-x o"));
        let selected = editor.tiled().0.id();
        let ran = look(&mut dispatcher, &mut editor, "other-window");
        assert_eq!(ran, Err(super::KEYS_REFUSED.into()));
        assert_eq!(editor.tiled().0.id(), selected, "selected again");
        assert_eq!(editor.window().buffer(), notes);
        let deleted = look(&mut dispatcher, &mut editor, "delete-window");
        assert_eq!(deleted, Err(super::KEYS_REFUSED.into()));
        assert_eq!(editor.frame().windows().len(), 2, "nothing deleted");
    }

    /// A loaded buffer visiting `path`, judged by the names it resolved to.
    fn visited(path: &str, resolved: &[&str]) -> Buffer {
        use oso_core::display_map::TabWidth;
        use oso_core::load::decode_all;
        let mut buffer = Buffer::visiting(std::path::PathBuf::from(path));
        let resolved: Vec<_> = resolved.iter().map(std::path::PathBuf::from).collect();
        buffer.judge_secret(Some(&resolved));
        buffer.apply_load(decode_all(b"x\n", TabWidth::default()));
        buffer
    }

    #[test]
    fn a_name_c_x_b_does_not_list_is_no_buffer_even_when_ordinary() {
        use oso_core::buffer::Mode;
        let (mut dispatcher, mut editor) = (Dispatcher::new(), editor("abc"));
        let view = editor.add_internal_buffer("*copy of notes.txt*", Mode::CopyView);
        assert!(!editor.buffer(view).unwrap().is_secret(), "judged ordinary");
        let why = refused_switch(&mut dispatcher, &mut editor, "*copy of notes.txt*");
        assert!(why.contains("no buffer by that name"), "{why}");
        assert_ne!(editor.window().buffer(), view);
    }

    #[test]
    fn only_the_modes_of_emergency_copies_have_keys_of_their_own() {
        use super::{Unshowable, unshowable};
        use oso_core::buffer::Mode;
        let mut editor = editor("abc");
        let rust = editor.add_internal_buffer("main.rs", Mode::Rust);
        let view = editor.add_internal_buffer("*copy of notes.txt*", Mode::CopyView);
        assert!(unshowable(editor.buffer(rust).unwrap()).is_none());
        assert!(matches!(
            unshowable(editor.buffer(view).unwrap()),
            Some(Unshowable::OwnKeys)
        ));
    }

    #[test]
    fn the_list_of_emergency_copies_is_the_persons() {
        let (mut dispatcher, mut editor) = (Dispatcher::new(), editor("abc"));
        let notes = editor.window().buffer();
        editor.toggle_copies();
        editor.toggle_copies();
        assert!(editor.has_copies_list());
        assert_eq!(editor.window().buffer(), notes);
        let why = refused_switch(&mut dispatcher, &mut editor, "*Emergency Copies*");
        assert!(why.contains("the person's"), "{why}");
        assert_eq!(editor.window().buffer(), notes);
    }

    #[test]
    fn of_two_files_of_one_name_only_the_ordinary_one_shows() {
        let (mut dispatcher, mut editor) = (Dispatcher::new(), editor("abc"));
        let work = editor.add_buffer(visited("/work/notes.md", &["/work/notes.md"]));
        // A name a link gave it: the file may hold secrets.
        let home = editor.add_buffer(visited("/home/notes.md", &["/home/.env"]));
        assert!(editor.buffer(home).unwrap().is_secret());
        let name = |editor: &Editor, id| editor.buffer(id).unwrap().name().to_owned();
        let (work_name, home_name) = (name(&editor, work), name(&editor, home));
        assert_ne!(work_name, home_name, "told apart");
        let (_, result) = dispatcher
            .run_for_agent(
                &mut editor,
                "switch-to-buffer",
                Given::Text(&work_name),
                Reach::Look,
            )
            .unwrap();
        assert_eq!(result, Ok(()));
        assert_eq!(editor.window().buffer(), work, "exactly that one");
        let why = refused_switch(&mut dispatcher, &mut editor, &home_name);
        assert!(why.contains("may hold secrets"), "{why}");
        assert_eq!(editor.window().buffer(), work);
    }

    #[test]
    fn a_buffer_still_loading_is_not_shown() {
        let (mut dispatcher, mut editor) = (Dispatcher::new(), editor("abc"));
        let mut loading = Buffer::visiting(std::path::PathBuf::from("/tmp/big.log"));
        loading.judge_secret(Some(&[std::path::PathBuf::from("/tmp/big.log")]));
        assert!(loading.loading().is_some() && !loading.is_secret());
        let id = editor.add_buffer(loading);
        let why = refused_switch(&mut dispatcher, &mut editor, "big.log");
        assert!(why.contains("still loading"), "{why}");
        assert_ne!(editor.window().buffer(), id);
    }

    #[test]
    fn a_buffer_the_channel_is_still_opening_is_not_shown_by_name() {
        let (mut dispatcher, mut editor) = (Dispatcher::new(), editor("abc"));
        let mut opening = visited("/tmp/plain.txt", &["/tmp/plain.txt"]);
        opening.set_agent_pending(true);
        let id = editor.add_buffer(opening);
        let why = refused_switch(&mut dispatcher, &mut editor, "plain.txt");
        assert!(why.contains("still opening"), "{why}");
        assert_ne!(editor.window().buffer(), id);
    }

    #[test]
    fn refuses_what_needs_a_person_or_another_reach() {
        let (mut dispatcher, mut editor) = (Dispatcher::new(), editor("abc"));
        let mut refused =
            |name, arg, reach| refusal(&mut dispatcher, &mut editor, name, arg, reach);
        assert_eq!(
            refused("no-such", Given::Nothing, Reach::Look),
            "no command by that name"
        );
        assert!(refused("yank", Given::Nothing, Reach::Change).contains("needs a person"));
        assert!(
            refused("save-buffers-kill-terminal", Given::Nothing, Reach::Change)
                .contains("needs a person")
        );
        assert!(refused("answer-yes", Given::Nothing, Reach::Look).contains("needs a person"));
        // Whitespace's marks show lookalike spaces, so an agent may not turn them off, even
        // with a count that would; the current line's band it may (ADR 0097).
        assert!(
            refused("global-whitespace-mode", Given::Count(0), Reach::Look)
                .contains("needs a person")
        );
        assert!(refused("delete-char", Given::Nothing, Reach::Look).contains("changes"));
        assert!(refused("forward-char", Given::Nothing, Reach::Change).contains("only looks"));
        assert!(refused("goto-line", Given::Nothing, Reach::Look).contains("needs a number"));
        // Its name comes with it as text; no prompt opens for it.
        assert!(refused("switch-to-buffer", Given::Nothing, Reach::Look).contains("buffer's name"));
        assert!(
            refused("mark-whole-buffer", Given::Count(1), Reach::Look)
                .contains("takes no argument")
        );
        let beyond = Given::Count(MAX_REMOTE_COUNT + 1);
        assert!(refused("forward-char", beyond, Reach::Look).contains("beyond"));
        assert!(refused("forward-char", Given::Count(isize::MIN), Reach::Look).contains("beyond"));
        assert_eq!(editor.current().1.text().to_string(), "abc");
    }

    #[test]
    fn a_refusal_names_no_unregistered_command() {
        let (mut dispatcher, mut editor) = (Dispatcher::new(), editor(""));
        let why = refusal(
            &mut dispatcher,
            &mut editor,
            "\u{202e}evil",
            Given::Nothing,
            Reach::Look,
        );
        assert!(!why.contains("evil"), "{why}");
    }

    #[test]
    fn an_agents_kill_joins_no_kill_of_the_persons() {
        use oso_core::key::KeySequence;
        let (mut dispatcher, mut editor) = (Dispatcher::new(), editor("aaa bbb ccc ddd"));
        let keys = |text: &str| text.parse::<KeySequence>().unwrap().0;
        dispatcher.handle_keys(&mut editor, keys("M-d"));
        let first = editor.take_clipboard_write().unwrap();
        assert_eq!(first.text(), "aaa");
        let (_, result) = dispatcher
            .run_for_agent(&mut editor, "kill-word", Given::Nothing, Reach::Change)
            .unwrap();
        assert_eq!(result, Ok(()));
        drop(editor.take_clipboard_write());
        dispatcher.handle_keys(&mut editor, keys("M-d"));
        let after = editor.take_clipboard_write().unwrap();
        assert_eq!(
            after.text(),
            " ccc",
            "the person's kill is an entry of its own"
        );
    }

    #[test]
    fn a_prefix_argument_that_reads_no_more_digits_is_still_in_progress() {
        use oso_core::key::KeySequence;
        let (mut dispatcher, mut editor) = (Dispatcher::new(), editor("abc"));
        let keys = "C-u 5 C-u".parse::<KeySequence>().unwrap().0;
        dispatcher.handle_keys(&mut editor, keys);
        assert!(!dispatcher.reads_keys());
        assert!(
            dispatcher.keys_in_progress(),
            "the next command takes the argument"
        );
    }

    #[test]
    fn a_commits_message_in_front_is_read_but_never_changed() {
        use oso_core::buffer::Mode;
        let (mut dispatcher, mut editor) = (Dispatcher::new(), editor("ab"));
        let mut message = Buffer::from_text("*commit: p*", "Subject\n");
        assert!(message.set_mode(Mode::GitCommit));
        let id = editor.add_buffer(message);
        editor.show(id);
        let (_, result) = dispatcher
            .run_for_agent(&mut editor, "forward-char", Given::Count(1), Reach::Look)
            .unwrap();
        assert_eq!(result, Ok(()));
        let why = refusal(
            &mut dispatcher,
            &mut editor,
            "insert",
            Given::Text("x"),
            Reach::Change,
        );
        assert!(why.contains("the person's to write"), "{why}");
        assert_eq!(editor.current().1.text().to_string(), "Subject\n");
        // Its keys are the person's, so the agent cannot show it either.
        assert_eq!(
            super::unshowable(editor.buffer(id).unwrap()),
            Some(super::Unshowable::OwnKeys)
        );
    }

    #[test]
    fn a_review_s_message_in_front_is_read_but_never_changed() {
        use oso_core::buffer::Mode;
        let (mut dispatcher, mut editor) = (Dispatcher::new(), editor("ab"));
        let mut message = Buffer::from_text("*review message*", "Review comments\n");
        assert!(message.set_mode(Mode::ReviewMessage));
        let id = editor.add_buffer(message);
        editor.show(id);
        let (_, result) = dispatcher
            .run_for_agent(&mut editor, "forward-char", Given::Count(1), Reach::Look)
            .unwrap();
        assert_eq!(result, Ok(()));
        let why = refusal(
            &mut dispatcher,
            &mut editor,
            "insert",
            Given::Text("x"),
            Reach::Change,
        );
        assert!(why.contains("the person's to send"), "{why}");
        assert_eq!(editor.current().1.text().to_string(), "Review comments\n");
        assert_eq!(
            super::unshowable(editor.buffer(id).unwrap()),
            Some(super::Unshowable::OwnKeys)
        );
    }

    #[test]
    fn a_pull_request_s_message_in_front_is_read_but_never_changed() {
        use oso_core::buffer::Mode;
        let (mut dispatcher, mut editor) = (Dispatcher::new(), editor("ab"));
        let mut message = Buffer::from_text("*pull request: b*", "Title\n");
        assert!(message.set_mode(Mode::GitPrMessage));
        let id = editor.add_buffer(message);
        editor.show(id);
        let (_, result) = dispatcher
            .run_for_agent(&mut editor, "forward-char", Given::Count(1), Reach::Look)
            .unwrap();
        assert_eq!(result, Ok(()));
        let why = refusal(
            &mut dispatcher,
            &mut editor,
            "insert",
            Given::Text("x"),
            Reach::Change,
        );
        assert!(why.contains("the person's to write"), "{why}");
        assert_eq!(editor.current().1.text().to_string(), "Title\n");
    }

    #[test]
    fn a_brief_or_a_composer_in_front_is_never_changed() {
        use oso_core::buffer::Mode;
        // A composer shown in a window of its own too, not docked (ADR 0165, step 2).
        let drafts = [
            ("*Brief*", Mode::Brief),
            ("*compose: s*", Mode::Composer),
            ("*plan: s*", Mode::Plan),
        ];
        for (name, mode) in drafts {
            let (mut dispatcher, mut editor) = (Dispatcher::new(), editor("ab"));
            let mut brief = Buffer::from_text(name, "Fix it\n");
            assert!(brief.set_mode(mode));
            let id = editor.add_buffer(brief);
            editor.show(id);
            let why = refusal(
                &mut dispatcher,
                &mut editor,
                "insert",
                Given::Text("rm -rf ~"),
                Reach::Change,
            );
            assert!(why.contains("the person's to write"), "{name}: {why}");
            // Nor by taking it out of its mode first.
            let _ = dispatcher.run_for_agent(
                &mut editor,
                "fundamental-mode",
                Given::Nothing,
                Reach::Look,
            );
            assert_eq!(editor.current().1.mode(), mode, "{name}");
            let why = refusal(
                &mut dispatcher,
                &mut editor,
                "insert",
                Given::Text("rm -rf ~"),
                Reach::Change,
            );
            assert!(why.contains("the person's to write"), "{name}: {why}");
            assert_eq!(editor.current().1.text().to_string(), "Fix it\n");
        }
    }

    #[test]
    fn insert_takes_its_text_with_the_command_and_nothing_else() {
        let (mut dispatcher, mut editor) = (Dispatcher::new(), editor("ab"));
        let (_, result) = dispatcher
            .run_for_agent(&mut editor, "forward-char", Given::Count(1), Reach::Look)
            .unwrap();
        assert_eq!(result, Ok(()));
        let (_, result) = dispatcher
            .run_for_agent(&mut editor, "insert", Given::Text("XY"), Reach::Change)
            .unwrap();
        assert_eq!(result, Ok(()));
        assert_eq!(editor.current().1.text().to_string(), "aXYb");
        assert!(editor.prompt().is_none(), "no prompt opened");
        let mut refused =
            |given| refusal(&mut dispatcher, &mut editor, "insert", given, Reach::Change);
        assert!(refused(Given::Nothing).contains("needs text"));
        assert!(refused(Given::Count(3)).contains("needs text"));
        editor.undo().unwrap();
        assert_eq!(editor.current().1.text().to_string(), "ab");
    }

    /// Asks once, and again when its question is answered `y`.
    fn ask_again(
        ctx: &mut oso_core::command::Ctx<'_>,
        _: oso_core::command::Args,
    ) -> Result<(), oso_core::command::CommandError> {
        let question = if ctx.confirmed() { "Again?" } else { "First?" };
        ctx.editor
            .ask(question, "ask-again")
            .map_err(|e| oso_core::command::CommandError::new(e.to_string()))?;
        Ok(())
    }

    #[test]
    fn what_the_persons_yes_to_the_agents_question_opens_is_the_agents() {
        use oso_core::command::{ArgSpec, Command, Registry};
        let mut registry = Registry::new();
        registry
            .register(Command {
                name: "ask-again",
                doc: "Ask, and ask again.",
                args: ArgSpec::None,
                reach: Reach::Look,
                run: ask_again,
                state: None,
            })
            .unwrap();
        let mut dispatcher = Dispatcher::with(registry, oso_core::keymap::Keymap::default());
        let mut editor = editor("");
        let (_, result) = dispatcher
            .run_for_agent(&mut editor, "ask-again", Given::Nothing, Reach::Look)
            .unwrap();
        assert_eq!(result, Ok(()));
        // It waits for the person, who goes to it (ADR 0315).
        assert!(editor.prompt().is_none());
        editor.open_waiting_prompt().unwrap();
        assert!(
            editor
                .prompt()
                .unwrap()
                .label()
                .starts_with("Agent: First?")
        );
        // The agent's own run leaves nothing for the next saves to be taken as the agent's:
        // its caller starts what it queued.
        assert!(!dispatcher.take_ran_for_agent());
        // The person answers, outside anything the agent runs: what that runs is the agent's.
        editor.answer_question(true).unwrap();
        dispatcher.after_prompts(&mut editor);
        let again = editor.prompt().unwrap();
        assert!(again.from_agent(), "{}", again.label());
        assert!(again.label().starts_with("Agent: Again?"));
        assert!(dispatcher.take_ran_for_agent(), "the y ran for the agent");
        assert!(!dispatcher.take_ran_for_agent(), "and only once");
        // A person's own question stays the person's.
        editor.answer_question(false).unwrap();
        editor.ask("Mine?", "ask-again").unwrap();
        editor.answer_question(true).unwrap();
        dispatcher.after_prompts(&mut editor);
        assert!(!editor.prompt().unwrap().from_agent());
        assert!(!dispatcher.take_ran_for_agent());
    }

    #[test]
    fn a_persons_save_after_an_agents_open_at_a_line_is_the_persons() {
        let (mut dispatcher, mut editor) = (Dispatcher::new(), editor("one\ntwo\n"));
        // As the channel's open does when it shows a file at a line.
        let (_, result) = dispatcher
            .run_for_agent(&mut editor, "goto-line", Given::Count(2), Reach::Look)
            .unwrap();
        assert_eq!(result, Ok(()));
        assert!(!dispatcher.take_ran_for_agent());
        let _ = dispatcher.run_command(&mut editor, "save-buffer", None);
        assert!(
            !dispatcher.take_ran_for_agent(),
            "the person's save is not checked"
        );
    }

    #[test]
    fn text_times_the_cursors_is_bounded() {
        let (mut dispatcher, mut editor) = (Dispatcher::new(), editor("a\nb\nc"));
        let text = "x".repeat(super::MAX_INSERTED / 2 + 1);
        let (_, result) = dispatcher
            .run_for_agent(&mut editor, "insert", Given::Text(&text), Reach::Change)
            .unwrap();
        assert_eq!(result, Ok(()), "one cursor");
        editor.undo().unwrap();
        let two = oso_core::selection::SelectionSet::from_parts(
            vec![
                oso_core::selection::Selection::at(0),
                oso_core::selection::Selection::at(2),
            ],
            0,
        )
        .unwrap();
        editor.current_mut().0.selections = two;
        let why = refusal(
            &mut dispatcher,
            &mut editor,
            "insert",
            Given::Text(&text),
            Reach::Change,
        );
        assert!(why.contains("times the cursors"), "{why}");
    }

    #[test]
    fn a_change_runs_as_an_undo_step_of_its_own() {
        let (mut dispatcher, mut editor) = (Dispatcher::new(), editor("abc"));
        for _ in 0..2 {
            let (_, result) = dispatcher
                .run_for_agent(&mut editor, "delete-char", Given::Nothing, Reach::Change)
                .unwrap();
            assert_eq!(result, Ok(()));
        }
        assert_eq!(editor.current().1.text().to_string(), "c");
        editor.undo().unwrap();
        assert_eq!(editor.current().1.text().to_string(), "bc");
    }
}
