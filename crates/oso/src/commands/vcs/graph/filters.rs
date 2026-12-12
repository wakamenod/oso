//! Source control's commands for a graph's filters (ADR 0127, step 4c): each one read in a
//! prompt, which opens holding its value, an empty answer clearing it; the switches; clearing
//! them all; and what the filter menu (`f`) says beside each head.
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sets the filters in the graph's
//! record and asks the host to read the graph again, which runs git: so each is `Person` (ADR
//! 0085).
//!
//! - The values are checked here, and again before git sees them, by the graph's own checks.

use oso_core::buffer::BufferId;
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::{Editor, GitRequest, GraphAct, GraphFilters};
use oso_core::menu::{Note, Notes, Open};

use crate::vcs::graph::filter::{check_date, check_text};

/// Why an answer a secret was yanked into is refused.
const SECRET: &str = "A filter holding what may be secret is not given to git";

/// The most characters of a value the filter menu shows beside its head.
const MAX_NOTE: usize = 24;

/// The filter menu's labels of the heads that read a value, which its notes find them by.
pub const MESSAGE_LABEL: &str = "message matches";
pub const AUTHOR_LABEL: &str = "author matches";
pub const PICKAXE_LABEL: &str = "adds or removes string (-S)";
pub const DIFF_LABEL: &str = "changes a line matching (-G)";
pub const SINCE_LABEL: &str = "since";
pub const UNTIL_LABEL: &str = "until";

/// A filter read in a prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Message,
    Author,
    Pickaxe,
    Diff,
    Since,
    Until,
}

impl Field {
    const ALL: [(Field, &'static str, &'static str); 6] = [
        (Field::Message, "git-graph-filter-message", MESSAGE_LABEL),
        (Field::Author, "git-graph-filter-author", AUTHOR_LABEL),
        (Field::Pickaxe, "git-graph-filter-pickaxe", PICKAXE_LABEL),
        (Field::Diff, "git-graph-filter-diff", DIFF_LABEL),
        (Field::Since, "git-graph-filter-since", SINCE_LABEL),
        (Field::Until, "git-graph-filter-until", UNTIL_LABEL),
    ];

    fn slot(self, filters: &mut GraphFilters) -> &mut Option<String> {
        match self {
            Self::Message => &mut filters.message,
            Self::Author => &mut filters.author,
            Self::Pickaxe => &mut filters.pickaxe,
            Self::Diff => &mut filters.diff,
            Self::Since => &mut filters.since,
            Self::Until => &mut filters.until,
        }
    }

    fn value(self, filters: &GraphFilters) -> Option<&str> {
        match self {
            Self::Message => filters.message.as_deref(),
            Self::Author => filters.author.as_deref(),
            Self::Pickaxe => filters.pickaxe.as_deref(),
            Self::Diff => filters.diff.as_deref(),
            Self::Since => filters.since.as_deref(),
            Self::Until => filters.until.as_deref(),
        }
    }
}

/// A command that reads a filter in a prompt.
macro_rules! read {
    ($name:literal, $doc:literal, $prompt:literal, $run:ident) => {
        Command {
            name: $name,
            doc: $doc,
            args: ArgSpec::Text {
                prompt: $prompt,
                history: $name,
            },
            reach: Reach::Person,
            run: $run,
            state: None,
        }
    };
}

/// A switch, whose head shows whether it is on.
macro_rules! switch {
    ($name:literal, $doc:literal, $run:ident, $state:ident) => {
        Command {
            name: $name,
            doc: $doc,
            args: ArgSpec::None,
            reach: Reach::Person,
            run: $run,
            state: Some($state),
        }
    };
}

/// The commands of a graph's filters.
pub const COMMANDS: &[Command] = &[
    read!(
        "git-graph-filter-message",
        "In a graph, show only the commits whose message matches an extended regular expression read in a prompt (`/`, the filter menu's `m`); an empty answer clears it.\n\nThe prompt opens holding the pattern set. What it matches in a subject is marked. `f i` shows the commits whose message does not match instead.",
        "Commits whose message matches: ",
        message
    ),
    read!(
        "git-graph-filter-author",
        "In a graph, show only the commits whose author matches an extended regular expression read in a prompt (the filter menu's `a`); an empty answer clears it.",
        "Commits whose author matches: ",
        author
    ),
    read!(
        "git-graph-filter-pickaxe",
        "In a graph, show only the commits that change how many times a string read in a prompt occurs, git's `-S` (the filter menu's `s`); an empty answer clears it.\n\nIt searches each commit's changes, which takes long on a large history: a page may take a minute, and a newer read stops it.",
        "Commits that add or remove: ",
        pickaxe
    ),
    read!(
        "git-graph-filter-diff",
        "In a graph, show only the commits that add or remove a line matching an extended regular expression read in a prompt, git's `-G` (the filter menu's `g`); an empty answer clears it.\n\nIt searches each commit's changes, which takes long on a large history: a page may take a minute, and a newer read stops it.",
        "Commits that change a line matching: ",
        diff
    ),
    read!(
        "git-graph-filter-since",
        "In a graph, show only the commits no older than a date read in a prompt, `YYYY-MM-DD` from the day's start or `N days|weeks|months|years ago` (the filter menu's `d`); an empty answer clears it.",
        "Commits since (YYYY-MM-DD or N days ago): ",
        since
    ),
    read!(
        "git-graph-filter-until",
        "In a graph, show only the commits no newer than a date read in a prompt, `YYYY-MM-DD` to the day's end or `N days|weeks|months|years ago` (the filter menu's `u`); an empty answer clears it.",
        "Commits until (YYYY-MM-DD or N days ago): ",
        until
    ),
    switch!(
        "git-graph-filter-invert",
        "In a graph, show the commits whose message does not match the message filter, or those that do again (the filter menu's `i`).",
        invert,
        inverted
    ),
    switch!(
        "git-graph-filter-no-merges",
        "In a graph, leave out the merge commits, or show them again (the filter menu's `n`).",
        no_merges,
        merges_left_out
    ),
    switch!(
        "git-graph-filter-ignore-case",
        "In a graph, match the filters' patterns and string whatever the letters' case, or with it again (the filter menu's `c`).",
        ignore_case,
        case_ignored
    ),
    Command {
        name: "git-graph-filter-clear",
        doc: "In a graph, clear every filter and read it again (the filter menu's `x`).",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: clear,
        state: None,
    },
];

/// The filters of the graph the tiled window shows, under a menu or a prompt.
fn shown(editor: &Editor) -> Option<&GraphFilters> {
    editor.git_graph_filters(editor.tiled().0.buffer())
}

/// Sets the filters of the graph the selected window shows as `change` makes them, and asks
/// the host to read it again.
fn set(ctx: &mut Ctx<'_>, change: impl FnOnce(&mut GraphFilters)) -> Result<(), CommandError> {
    let buffer: BufferId = super::graph(ctx)?;
    let mut filters = (ctx.editor.git_graph_filters(buffer).cloned()).unwrap_or_default();
    change(&mut filters);
    ctx.editor.set_git_graph_filters(buffer, filters);
    let line = super::super::point_line(ctx);
    let act = GraphAct::Refresh;
    ctx.editor
        .request_git(GitRequest::GraphAct { buffer, act, line });
    ctx.request_redraw();
    Ok(())
}

/// Sets `field` to the prompt's answer, checked; an empty one clears it.
fn answered(ctx: &mut Ctx<'_>, field: Field) -> Result<(), CommandError> {
    super::super::super::refuse_secret_answer(ctx, SECRET)?;
    let answer = ctx.answer().unwrap_or_default();
    let value = match field {
        Field::Since | Field::Until => check_date(answer),
        _ => check_text(answer),
    };
    let value = value.map_err(CommandError::new)?;
    set(ctx, |filters| *field.slot(filters) = value)
}

fn message(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    answered(ctx, Field::Message)
}

fn author(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    answered(ctx, Field::Author)
}

fn pickaxe(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    answered(ctx, Field::Pickaxe)
}

fn diff(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    answered(ctx, Field::Diff)
}

fn since(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    answered(ctx, Field::Since)
}

fn until(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    answered(ctx, Field::Until)
}

fn invert(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set(ctx, |filters| filters.invert = !filters.invert)
}

fn no_merges(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set(ctx, |filters| filters.no_merges = !filters.no_merges)
}

fn ignore_case(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set(ctx, |filters| filters.ignore_case = !filters.ignore_case)
}

fn clear(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    set(ctx, |filters| *filters = GraphFilters::default())
}

fn inverted(editor: &Editor) -> bool {
    shown(editor).is_some_and(|filters| filters.invert)
}

fn merges_left_out(editor: &Editor) -> bool {
    shown(editor).is_some_and(|filters| filters.no_merges)
}

fn case_ignored(editor: &Editor) -> bool {
    shown(editor).is_some_and(|filters| filters.ignore_case)
}

/// The text the prompt of the command `name` opens holding: the value of its filter, if set.
pub(crate) fn prompt_text(editor: &Editor, name: &str) -> Option<String> {
    let (field, _, _) = Field::ALL.into_iter().find(|(_, of, _)| *of == name)?;
    field.value(shown(editor)?).map(str::to_owned)
}

/// What the filter menu says beside each head that reads a value: the value set, cut.
pub fn describe(editor: &Editor, open: &Open) -> Notes {
    let Some(filters) = shown(editor) else {
        return Notes::default();
    };
    let heads = open.definition().heads();
    let notes = Field::ALL.into_iter().filter_map(|(field, _, label)| {
        let value = field.value(filters)?;
        let head = heads.iter().position(|head| head.label == label)?;
        let mut text: String = value.chars().take(MAX_NOTE).collect();
        if value.chars().nth(MAX_NOTE).is_some() {
            text.push('…');
        }
        Some((
            head,
            Note {
                text,
                ..Note::default()
            },
        ))
    });
    Notes {
        heads: notes.collect(),
        ..Notes::default()
    }
}

#[cfg(test)]
mod tests;
