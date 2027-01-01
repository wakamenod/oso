//! What an agent may see of oso's screen (ADR 0294): the one rule that `screenshot` (ADR 0259),
//! `screen` and `state` follow, so that none shows what another withholds.
//!
//! Must not depend on: sockets, threads or `app`; these are plain functions of the editor.
//!
//! - [`buffers`]: the buffers that are there for an agent, listed by `state` and read by `text`.
//! - [`window`]: whether a window's rows may be shown, and, if not, its kind alone. A window
//!   the agent may read is one whose buffer `text` gives; a web page's and a native session's
//!   transcript never are, and a docked window of a withheld buffer is left out altogether, as
//!   its size says how much the person wrote (ADR 0170).
//! - [`hold`]: what the person is in the middle of that windows would show and the state never
//!   gives: a buffer that may hold secrets shown, a prompt, a composition, the kills listed. A
//!   device that has the person's keys holds nothing by itself: its window is withheld as at any other
//!   time, as the person's only, which does not tell who has them (ADR 0357, step 4).
//! - [`modeline`]: the modeline's segments that may be shown, named one by one; any other,
//!   and any segment added later, is left out (default deny).
//! - [`prompt`] and [`echo`]: what of a prompt and of the echo area may be told, as `state`
//!   tells them.

use oso_core::buffer::{Buffer, BufferId, Mode, Verdict, WhyWithheld};
use oso_core::editor::{Editor, ServerFace, Status};
use oso_core::minibuffer::Prompt;
use oso_core::window::Window;

use super::text;

/// The buffers `state` lists and `text` finds by id: the person's, and of the internal ones the logs
/// of Flutter runs alone (ADR 0343, Q9), named here so that no other is added by itself. Whether
/// the text may be read is [`text`]'s to say.
pub fn buffers(editor: &Editor) -> impl Iterator<Item = (BufferId, &Buffer)> {
    editor.buffers().chain(editor.flutter_logs())
}

/// What an agent may see of a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seen {
    /// Its rows, its cursors and its modeline's allowed segments.
    Read,
    /// Only that it is there, its place and its kind; `why` is `text`'s reason for its buffer.
    Withheld { kind: Kind, why: &'static str },
    /// Not even that: a docked window of a buffer withheld (ADR 0170).
    LeftOut,
}

/// What a withheld window is, which is all that is said of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A web page's: the person's, an agent's or one lent (ADR 0206). Its own tools read an
    /// agent's pages.
    Page,
    /// A native session's transcript, withheld from every agent, its own included (ADR 0165).
    Transcript,
    /// A terminal the person has not let agents read, or whose program reads a password
    /// (ADR 0120, Q16, Q17). Which of the two is not said.
    Terminal,
    /// A draft the person writes to a session (ADR 0248).
    Draft,
    /// A buffer that may hold secrets.
    Secret,
    /// Any other buffer only the person reads (ADR 0121).
    Persons,
    /// A file the channel is still opening (ADR 0094), or one not judged yet.
    Opening,
}

impl Kind {
    /// The words that say it.
    pub const fn words(self) -> &'static str {
        match self {
            Self::Page => "web page",
            Self::Transcript => "session transcript",
            Self::Terminal => "terminal",
            Self::Draft => "draft",
            Self::Secret => "may hold secrets",
            Self::Persons => "the person's only",
            Self::Opening => "opening",
        }
    }
}

/// Why `text` refuses a page's or a transcript's buffer, which never are read here even if a
/// mark on the buffer were lost.
const PERSONS: &str = "only the person reads that buffer, so its text stays in the editor";

/// What an agent may see of `window`, which shows `buffer`.
pub fn window(window: &Window, buffer: &Buffer) -> Seen {
    // A docked window of a buffer withheld is left out, as the state leaves it out: its size
    // says how much the person wrote (ADR 0170).
    if window.docked().is_some() && unreadable(buffer) {
        return Seen::LeftOut;
    }
    buffer_seen(buffer)
}

/// What an agent may see of a window that shows `buffer`, wherever it is.
pub fn buffer_seen(buffer: &Buffer) -> Seen {
    let withheld = |kind, why| Seen::Withheld { kind, why };
    if buffer.is_page() {
        return withheld(Kind::Page, text::refusal(buffer).unwrap_or(PERSONS));
    }
    if buffer.is_native_session() {
        return withheld(Kind::Transcript, text::refusal(buffer).unwrap_or(PERSONS));
    }
    let Some(why) = text::refusal(buffer) else {
        return Seen::Read;
    };
    let kind = if buffer.is_terminal() {
        Kind::Terminal
    } else if buffer.why_withheld() == Some(WhyWithheld::Secret)
        && buffer.verdict() != Verdict::DeviceKeys
    {
        Kind::Secret
    } else if buffer.mode() == Mode::Composer {
        Kind::Draft
    } else if buffer.withheld_from_agents() {
        Kind::Persons
    } else {
        Kind::Opening
    };
    withheld(kind, why)
}

/// Whether the channel may not read `buffer`'s text or where its cursors are: it may hold
/// secrets, or it is withheld from agents (ADR 0121).
pub fn unreadable(buffer: &Buffer) -> bool {
    buffer.is_secret() || buffer.withheld_from_agents()
}

/// What decides whether windows may be shown now.
#[derive(Debug, Clone, Copy, Default)]
pub struct Now {
    /// A window shows a buffer that may hold secrets, or a key or a preedit is withheld around
    /// one. Not a device that has the person's keys, whose window alone is painted over.
    pub secret: bool,
    /// A prompt is open: its typed text shows in previews and matches in the windows.
    pub prompt: bool,
    /// A composition is open: its preedit is drawn in the window.
    pub composing: bool,
    /// The kills or past prompts are listed (ADR 0091).
    pub kills: bool,
}

impl Now {
    /// The editor's now.
    pub fn of(editor: &Editor) -> Self {
        Self {
            secret: editor.shows_secret_but_a_devices() || editor.around_secret(),
            prompt: !editor.prompts().is_empty(),
            composing: editor.preedit().is_some(),
            kills: editor.kill_list_open(),
        }
    }
}

/// Why no window may be shown now, if none may: a picture is refused, and `screen` gives no
/// window's rows, cursors or modeline (ADR 0259, ADR 0294). Typing, keys in progress, a menu, a
/// search or a macro hold nothing: what they show is in the echo area or a float.
pub fn hold(editor: &Editor) -> Option<&'static str> {
    held(Now::of(editor))
}

/// [`hold`] of `now`.
pub fn held(now: Now) -> Option<&'static str> {
    if now.secret {
        return Some("a buffer that may hold secrets is shown; ask the person");
    }
    if now.prompt {
        return Some("the person is answering a prompt");
    }
    if now.composing {
        return Some("the person is composing text");
    }
    if now.kills {
        return Some("the person is choosing from kills or past prompts");
    }
    None
}

/// The modeline of a window the agent may read, `buffer`'s, of the segments named here alone:
/// its warnings, its buffer's name, its project, whether that is trusted, its language server
/// and its counts, what waits for the person, and its position, mode and encoding. Never the
/// channel's mark, a dictation, the sessions that need the person, the space's name or a web
/// page's words, nor what a CSV file calls a column, which is the file's text (ADR 0384); and no segment added later until it is named here. A terminal's says its mode
/// alone, not its program's title, which the state never gives (ADR 0120, Q16).
pub fn modeline(status: &Status, buffer: &Buffer) -> String {
    let [state, after] = if buffer.is_terminal() {
        [buffer.mode().name(), ""]
    } else {
        status.state_in_own_words()
    };
    // A person sees it by its look alone (ADR 0354).
    let starts = if status.lsp_face == ServerFace::Dim && !status.lsp.is_empty() {
        " starting"
    } else {
        ""
    };
    let segments = [
        &status.warnings[..],
        &status.name[..],
        &status.project[..],
        status.restricted,
        &status.lsp[..],
        starts,
        &status.lsp_counts[..],
        &status.waits[..],
        state,
        after,
    ];
    segments.concat().trim_end().to_owned()
}

/// Who opened a prompt, and its label where it may be told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PromptSeen<'a> {
    pub kind: &'static str,
    /// The agent caused it (a question of its), not the person.
    pub by_agent: bool,
    pub label: Label<'a>,
}

/// What of a prompt's label may be told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Label<'a> {
    /// A question the agent caused: its words.
    Told(&'a str),
    /// One whose label quotes what no agent may read, such as the person's draft (ADR 0248).
    Withheld,
    /// A person's prompt, which may be about what they type: nothing.
    Untold,
}

/// What of `prompt` may be told: only the questions the agent caused say what they ask, and
/// never what is typed in any prompt.
pub fn prompt(prompt: &Prompt) -> PromptSeen<'_> {
    let label = if !prompt.from_agent() || prompt.around_secret() {
        Label::Untold
    } else if prompt.label_withheld_from_agents() {
        Label::Withheld
    } else {
        Label::Told(prompt.label())
    };
    PromptSeen {
        kind: super::state::kind(prompt.kind()),
        by_agent: prompt.from_agent(),
        label,
    }
}

/// The echo area's line, if it may be told: never while a buffer that may hold secrets is
/// shown, keys are withheld or in progress, or a search began around one; not while a search or a
/// jump goes on in a buffer withheld from agents, whose words its string may hold (ADR 0193); and
/// not while an input method composes in isearch (ADR 0085, ADR 0158).
pub fn echo(editor: &Editor) -> Option<String> {
    if editor.shows_secret()
        || editor.echo_withheld()
        || editor.keys_withheld()
        || editor.shows_keys_in_progress()
        || super::state::searches_around_secret(editor)
        || searches_withheld(editor)
    {
        return None;
    }
    let mut status = Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    status
        .composed
        .is_none_or(|range| range.is_empty())
        .then_some(status.echo)
}

/// Whether isearch, a jump or query-replace is on in a buffer withheld from agents.
fn searches_withheld(editor: &Editor) -> bool {
    let searches =
        editor.isearch().is_some() || editor.jump().is_some() || editor.replace().is_some();
    searches && editor.current().1.withheld_from_agents()
}

#[cfg(test)]
mod tests;
