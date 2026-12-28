//! The agent channel's `text` (ADR 0085): whole rows of a buffer, or the selected window's
//! region, checked on the UI thread and copied off it from an O(1) snapshot, as the dev
//! socket's `get-text` is (ADR 0044). Never of a buffer that may hold secrets, or of one
//! withheld from agents (ADR 0121). A terminal's rows come from what the UI keeps of its
//! screen, only where the person let agents read it and never while its program reads a
//! password (ADR 0120, Q16, Q17).
//!
//! Must not depend on: sockets or `app`; the caller hands the job a reply channel.

use std::ops::Range;
use std::sync::mpsc;
use std::thread;

use oso_core::buffer::{Buffer, BufferId, Verdict, WhyWithheld};
use oso_core::editor::Editor;
use oso_core::rope::Rope;
use oso_core::sum_tree::Bias;
use serde_json::json;

use super::protocol::TextOf;
use super::server::Reply;
use super::state::slice;

/// The most text of rows one `text` gives, in bytes: an agent program may cut a longer answer,
/// or put it in a file.
pub const MAX_ROWS_TEXT: usize = 40 * 1024;

/// The most text of a region one `text` gives, in bytes.
pub const MAX_REGION: usize = 64 * 1024;

/// Why text is refused for a buffer the channel is still opening.
const OPENING: &str = "the buffer is still opening; try again";

/// Why the channel gives nothing of a buffer whose file is not judged yet.
pub(super) const LOADING: &str = "the buffer is still loading; try again";

/// Why text is refused for a buffer that may hold secrets.
const WITHHELD: &str = "the buffer may hold secrets, so its text stays in the editor";

/// Why text is refused for a buffer withheld from agents (ADR 0121).
const PERSONS: &str = "only the person reads that buffer, so its text stays in the editor";

/// Why rows are refused for a terminal the person has not let agents read (ADR 0120, Q16).
const TERMINAL: &str = "the person has not let agents read that terminal \
                        (terminal-allow-agent-read), so its rows stay in the editor";

/// Why rows are refused for a terminal whose program reads a password (ADR 0120, Q17).
const ECHO_OFF: &str = "echo off: the terminal's program reads a password, so its rows stay \
                        in the editor";

/// What `text` asks of a terminal's screen: rows from `start_row`, at most `rows` of them, and
/// at most `budget` bytes of their text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreenAsk {
    pub start_row: usize,
    pub rows: usize,
    pub budget: usize,
}

/// Rows of a terminal's screen as the host keeps it, for `text` where the person let agents
/// read it and its program reads no password (ADR 0120, Q16, Q17). The host copies only the
/// rows asked, within the budget.
pub struct TerminalScreen {
    /// Rows the screen has.
    pub row_count: usize,
    /// The first row given, and each given row's text with its trailing blanks dropped.
    pub start_row: usize,
    pub rows: Vec<String>,
    /// Whether each given row goes on in the next, soft-wrapped.
    pub wraps: Vec<bool>,
    /// The next row would have taken the text past the budget.
    pub truncated: bool,
    pub history: usize,
    pub scrolled: usize,
}

/// How `text` gets the rows it asks of a terminal's screen from the host, by its buffer.
pub type ScreenOf<'a> = &'a dyn Fn(BufferId, ScreenAsk) -> Option<TerminalScreen>;

/// A `text` request, with a snapshot of a buffer that may hold no secrets.
pub struct TextJob {
    buffer: u64,
    text: Rope,
    what: What,
}

impl std::fmt::Debug for TextJob {
    /// Never the text.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextJob")
            .field("buffer", &self.buffer)
            .finish_non_exhaustive()
    }
}

enum What {
    Rows {
        start_row: usize,
        rows: usize,
    },
    Region(Range<usize>),
    /// A terminal's rows the host copied, within the budget; the reply is made off the UI
    /// thread.
    Terminal(TerminalScreen),
}

/// Starts `text`, on the UI thread: an error if the buffer is not there or may hold
/// secrets, or the region is too long. Everything else happens in [`TextJob::spawn`].
///
/// # Errors
///
/// What is wrong, to send back.
pub fn start(editor: &Editor, screen_of: ScreenOf<'_>, of: TextOf) -> Result<TextJob, String> {
    let (id, what) = match of {
        TextOf::Rows {
            buffer,
            start_row,
            rows,
        } => {
            let id = super::sight::buffers(editor)
                .map(|(id, _)| id)
                .find(|id| id.get() == buffer)
                .ok_or("no buffer with that id")?;
            if editor
                .buffer(id)
                .is_some_and(oso_core::buffer::Buffer::is_terminal)
            {
                return terminal_rows(editor, screen_of, id, start_row, rows);
            }
            picture(editor, id)?;
            (id, What::Rows { start_row, rows })
        }
        TextOf::Region => {
            let (window, shown) = editor.tiled();
            // Nothing of the region of a buffer that may hold secrets, not even whether
            // there is one.
            if let Some(why) = withheld(shown) {
                return Err(why.into());
            }
            if shown.withheld_from_agents() {
                return Err(PERSONS.into());
            }
            let primary = window.selections.primary();
            let mark = primary
                .mark
                .filter(|_| window.selections.mark_active().is_active())
                .ok_or("no region is active")?;
            picture(editor, window.buffer())?;
            let range = mark.min(primary.cursor)..mark.max(primary.cursor);
            if range.len() > MAX_REGION {
                return Err(format!("the region is more than {MAX_REGION} bytes"));
            }
            (window.buffer(), What::Region(range))
        }
    };
    snapshot(editor, id, what)
}

/// Refuses the text of a buffer that shows a picture or a PDF's page (ADR 0231) with one line
/// that says so: its text is its file's bytes, and `state` says what it shows.
fn picture(editor: &Editor, id: BufferId) -> Result<(), String> {
    match editor.buffer(id).filter(|buffer| buffer.is_viewed()) {
        Some(buffer) if buffer.is_pdf() => Err(
            "the buffer shows a PDF (PDFView): its text is the file's bytes; state gives its \
             pages and the page shown"
                .into(),
        ),
        Some(buffer) => Err(format!(
            "the buffer shows a picture ({}): its text is the file's bytes; state gives its \
             format and size",
            buffer.mode().name()
        )),
        None => Ok(()),
    }
}

/// The rows `start_row` to `start_row + rows` of the terminal `id`'s screen as its windows
/// show it, if the person let agents read it and its program reads no password. Each row
/// has its trailing blanks dropped; `wraps` says which go on in the next, soft-wrapped.
fn terminal_rows(
    editor: &Editor,
    screen_of: ScreenOf<'_>,
    id: BufferId,
    start_row: usize,
    rows: usize,
) -> Result<TextJob, String> {
    let buffer = editor.buffer(id).ok_or("no buffer with that id")?;
    if let Some(why) = terminal_refusal(buffer) {
        return Err(why.into());
    }
    let ask = ScreenAsk {
        start_row,
        rows,
        budget: MAX_ROWS_TEXT,
    };
    let screen = screen_of(id, ask).ok_or("the terminal is starting")?;
    Ok(TextJob {
        buffer: id.get(),
        text: Rope::new(),
        what: What::Terminal(screen),
    })
}

/// Why `text` refuses `buffer`'s rows, if it does: a terminal's by its own rules, any other's
/// by a file's. A picture of the window draws a buffer's window only where this is `None`
/// (ADR 0259); `text` refuses a picture's or a PDF's text besides, which a picture draws.
pub fn refusal(buffer: &Buffer) -> Option<&'static str> {
    if buffer.is_terminal() {
        terminal_refusal(buffer)
    } else {
        file_refusal(buffer)
    }
}

/// Why a terminal's rows are refused: only where the person let agents read it, and never
/// while its program reads a password (ADR 0120, Q16, Q17).
fn terminal_refusal(buffer: &Buffer) -> Option<&'static str> {
    if !buffer.agent_reads() {
        return Some(TERMINAL);
    }
    // The buffer's verdict is the one record of a password prompt, set from the snapshot
    // the rows came with.
    buffer.is_secret().then_some(ECHO_OFF)
}

/// Why a buffer's text is refused: one that may hold secrets, one withheld from agents, and one
/// the channel is still opening.
fn file_refusal(buffer: &Buffer) -> Option<&'static str> {
    if let Some(why) = withheld(buffer) {
        return Some(why);
    }
    if buffer.withheld_from_agents() {
        return Some(PERSONS);
    }
    // Nothing of a file the channel is still opening: its open may yet refuse it (ADR 0094).
    buffer.agent_pending().then_some(OPENING)
}

/// Why the text of a buffer that may hold secrets, or is not judged yet, is refused.
fn withheld(buffer: &Buffer) -> Option<&'static str> {
    // As at any other time, so that it does not tell who has the keys (ADR 0357).
    if buffer.verdict() == Verdict::DeviceKeys {
        return Some(PERSONS);
    }
    buffer.why_withheld().map(|why| match why {
        WhyWithheld::Loading => LOADING,
        WhyWithheld::Secret => WITHHELD,
    })
}

fn snapshot(editor: &Editor, id: BufferId, what: What) -> Result<TextJob, String> {
    let buffer = editor.buffer(id).ok_or("no buffer with that id")?;
    if let Some(why) = file_refusal(buffer) {
        return Err(why.into());
    }
    Ok(TextJob {
        buffer: id.get(),
        text: buffer.text().clone(),
        what,
    })
}

/// The lines `start_row` to `start_row + rows` of `text` that are there: none past the last.
/// They are the buffer's lines, folded or not (ADR 0229, 6).
pub fn row_range(text: &Rope, start_row: usize, rows: usize) -> Range<usize> {
    let end = start_row.saturating_add(rows).min(text.line_count());
    start_row.min(end)..end
}

/// The text of each line of `range`, without its line break, and whether it stopped short, as
/// the next line would take the text past `budget` bytes. The dev socket's `get-text` and the
/// channel's `text` both read lines so (ADR 0044, ADR 0085): the buffer's, what folds hide
/// included (ADR 0229, 6).
pub fn row_texts(text: &Rope, range: Range<usize>, mut budget: usize) -> (Vec<String>, bool) {
    let mut out = Vec::new();
    for row in range {
        let bytes = text.line_start(row)..text.line_end(row);
        if bytes.len() > budget {
            return (out, true);
        }
        budget -= bytes.len();
        out.push(slice(text, bytes));
    }
    (out, false)
}

impl TextJob {
    /// Copies the text on a thread of its own, which replies. If the thread cannot start,
    /// the reply sender is dropped, which the client sees as an error.
    pub fn spawn(self, reply: mpsc::Sender<Reply>) {
        let spawned = thread::Builder::new()
            .name("oso-agent-text".into())
            .spawn(move || {
                let _ = reply.send(self.run());
            });
        if let Err(e) = spawned {
            log::warn!("agent channel: cannot start the text thread: {e}");
        }
    }

    fn run(&self) -> Reply {
        match &self.what {
            What::Terminal(screen) => Ok(json!({
                "buffer": self.buffer,
                "start_row": screen.start_row,
                "row_count": screen.row_count,
                "rows": screen.rows,
                "wraps": screen.wraps,
                "truncated": screen.truncated,
                "history": screen.history,
                "scrolled": screen.scrolled,
            })),
            What::Region(range) => Ok(json!({
                "buffer": self.buffer,
                "region": slice(&self.text, range.clone()),
            })),
            What::Rows { start_row, rows } => {
                let range = row_range(&self.text, *start_row, *rows);
                let start = range.start;
                // Cut short where the next row would take the text past its limit.
                let (out, truncated) = row_texts(&self.text, range, MAX_ROWS_TEXT);
                let mut reply = json!({
                    "buffer": self.buffer,
                    "start_row": start,
                    "row_count": self.text.line_count(),
                    "rows": out,
                    "truncated": truncated,
                });
                // A first row past the limit would give nothing, however often it is asked for:
                // its start is given, with the length of all of it.
                if truncated && out.is_empty() {
                    let row = self.text.line_start(start)..self.text.line_end(start);
                    let end = (self.text).clip_offset(row.start + MAX_ROWS_TEXT, Bias::Left);
                    reply["rows"] = json!([slice(&self.text, row.start..end)]);
                    reply["cut_row_bytes"] = json!(row.len());
                }
                Ok(reply)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_file_not_judged_yet_is_refused_as_one_still_loading() {
        let buffer = super::Buffer::visiting("/w/a.md".into());
        assert_eq!(super::file_refusal(&buffer), Some(super::LOADING));
    }

    use super::{
        ECHO_OFF, MAX_REGION, MAX_ROWS_TEXT, PERSONS, TERMINAL, row_range, row_texts, start,
    };
    use super::{ScreenAsk, TerminalScreen};
    use crate::channel::protocol::TextOf;
    use oso_core::buffer::{Buffer, BufferId, Mode};
    use oso_core::editor::Editor;
    use oso_core::selection::{MarkActive, Selection, SelectionSet};
    use oso_core::window::ViewSize;
    use std::path::PathBuf;

    fn editor(text: &str) -> Editor {
        let mut editor = Editor::with_buffer(Buffer::from_text("notes.md", text));
        editor.set_view_size(ViewSize::new(10, 40));
        editor
    }

    #[test]
    fn rows_stop_at_the_last_and_at_the_budget() {
        let editor = editor("one\ntwo\nthree");
        let buffer = editor.current().1;
        let text = buffer.text();
        assert_eq!(row_range(text, 1, 10), 1..3, "none past the last");
        assert_eq!(row_range(text, 9, 2), 3..3);
        let all = row_range(text, 0, 3);
        assert_eq!(
            row_texts(text, all.clone(), usize::MAX),
            (vec!["one".into(), "two".into(), "three".into()], false)
        );
        // "one" and "two" take 6 bytes; "three" would take the text past 8.
        assert_eq!(
            row_texts(text, all, 8),
            (vec!["one".into(), "two".into()], true)
        );
    }

    /// A row longer than one reply comes alone, cut at a character and with its whole length, so
    /// that the agent can go on after it.
    #[test]
    fn a_row_past_the_limit_is_cut_and_says_its_length() {
        let long = format!("a{}", "é".repeat(MAX_ROWS_TEXT));
        let editor = editor(&format!("one\n{long}\ntwo"));
        let read = |start_row| {
            let rows = TextOf::Rows {
                buffer: id(&editor),
                start_row,
                rows: 9,
            };
            let job = start(&editor, &|_, _| None, rows).unwrap();
            job.run().unwrap()
        };
        let before = read(0);
        assert_eq!(before["rows"], serde_json::json!(["one"]));
        assert_eq!(before["truncated"], true);
        assert!(before.get("cut_row_bytes").is_none());
        let cut = read(1);
        assert_eq!(cut["rows"].as_array().unwrap().len(), 1);
        let row = cut["rows"][0].as_str().unwrap();
        assert_eq!(row.len(), MAX_ROWS_TEXT - 1, "at a character");
        assert!(long.starts_with(row));
        assert_eq!(cut["cut_row_bytes"], long.len());
        assert_eq!(cut["truncated"], true);
        assert_eq!(read(2)["rows"], serde_json::json!(["two"]));
    }

    /// An agent reads a Flutter run's log until it is withheld, and no other internal buffer (ADR
    /// 0343, Q9).
    #[test]
    fn a_flutter_log_is_read_until_it_is_withheld() {
        let mut editor = editor("text");
        let log = editor.add_flutter_log("*flutter: app*");
        editor.append_flutter_log(log, "hello\n", &[]);
        let other = editor.add_internal_buffer("*other*", Mode::Help);
        let read = |editor: &Editor, id: BufferId| {
            let rows = TextOf::Rows {
                buffer: id.get(),
                start_row: 0,
                rows: 9,
            };
            start(editor, &|_, _| None, rows).and_then(|job| job.run())
        };
        assert_eq!(read(&editor, log).unwrap()["rows"][0], "hello");
        let refused = read(&editor, other).unwrap_err();
        assert_eq!(refused, "no buffer with that id");
        editor.withhold_flutter_log(log);
        assert_eq!(read(&editor, log).unwrap_err(), PERSONS);
    }

    /// An active region from `mark` to `cursor`.
    fn select(editor: &mut Editor, mark: usize, cursor: usize) {
        let selection = Selection {
            mark: Some(mark),
            ..Selection::at(cursor)
        };
        let selections = &mut editor.current_mut().0.selections;
        *selections = SelectionSet::from_parts(vec![selection], 0).unwrap();
        selections.set_mark_active(MarkActive::Active);
    }

    fn id(editor: &Editor) -> u64 {
        editor.window().buffer().get()
    }

    #[test]
    fn nothing_of_a_file_the_channel_is_still_opening() {
        let mut editor = editor("one");
        let mut opening = Buffer::from_text("plain.txt", "a secret, by another name");
        opening.set_agent_pending(true);
        let id = editor.add_buffer(opening).get();
        let why = start(
            &editor,
            &|_, _| None,
            TextOf::Rows {
                buffer: id,
                start_row: 0,
                rows: 5,
            },
        )
        .err()
        .unwrap();
        assert!(why.contains("still opening"), "{why}");
    }

    #[test]
    fn gives_whole_rows_of_a_buffer() {
        let editor = editor("one\ntwo\nthree");
        let job = start(
            &editor,
            &|_, _| None,
            TextOf::Rows {
                buffer: id(&editor),
                start_row: 1,
                rows: 5,
            },
        )
        .unwrap();
        let text = job.run().unwrap();
        assert_eq!(text["rows"], serde_json::json!(["two", "three"]));
        assert_eq!(text["row_count"], 3);
        assert!(
            start(
                &editor,
                &|_, _| None,
                TextOf::Rows {
                    buffer: 999,
                    start_row: 0,
                    rows: 1
                }
            )
            .is_err()
        );
    }

    /// The rows are the buffer's lines, what a fold hides included (ADR 0229, 6).
    #[test]
    fn gives_the_lines_a_fold_hides() {
        let mut editor = editor("* A\nbody1\nbody2\n* B");
        let buffer = editor.window().buffer();
        assert!(editor.fold(buffer, 3..15, " ▼"));
        let job = start(
            &editor,
            &|_, _| None,
            TextOf::Rows {
                buffer: id(&editor),
                start_row: 1,
                rows: 5,
            },
        )
        .unwrap();
        let text = job.run().unwrap();
        assert_eq!(text["rows"], serde_json::json!(["body1", "body2", "* B"]));
        assert_eq!(text["row_count"], 4);
    }

    #[test]
    fn gives_the_region_only_while_it_is_active_and_short() {
        let mut editor = editor("abcdef");
        assert!(
            start(&editor, &|_, _| None, TextOf::Region)
                .unwrap_err()
                .contains("no region")
        );
        select(&mut editor, 1, 4);
        let text = start(&editor, &|_, _| None, TextOf::Region)
            .unwrap()
            .run()
            .unwrap();
        assert_eq!(text["region"], "bcd");
        let mut long = self::editor(&"a".repeat(MAX_REGION + 1));
        select(&mut long, 0, MAX_REGION + 1);
        assert!(
            start(&long, &|_, _| None, TextOf::Region)
                .unwrap_err()
                .contains("more than")
        );
    }

    #[test]
    fn a_prompt_buffer_is_no_buffer_to_read() {
        let mut editor = editor("");
        editor.ask("Exit?", "save-buffers-kill-terminal").unwrap();
        let prompt = editor.prompt().unwrap().buffer().get();
        let refused = start(
            &editor,
            &|_, _| None,
            TextOf::Rows {
                buffer: prompt,
                start_row: 0,
                rows: 1,
            },
        );
        assert!(refused.unwrap_err().contains("no buffer"));
    }

    /// A file its name says may hold secrets, judged.
    fn secret() -> Buffer {
        let env = PathBuf::from("/tmp/.env");
        let mut buffer = Buffer::visiting(env.clone());
        buffer.judge_secret(Some(&[env]));
        buffer
    }

    #[test]
    fn refuses_a_buffer_that_may_hold_secrets() {
        let mut editor = Editor::with_buffer(secret());
        editor.set_view_size(ViewSize::new(10, 40));
        let buffer = id(&editor);
        let refused = start(
            &editor,
            &|_, _| None,
            TextOf::Rows {
                buffer,
                start_row: 0,
                rows: 1,
            },
        );
        assert!(refused.unwrap_err().contains("may hold secrets"));
        // The region gets the same answer, whether there is one or not.
        let region = start(&editor, &|_, _| None, TextOf::Region).unwrap_err();
        assert!(region.contains("may hold secrets"), "{region}");
    }

    /// A terminal showing `hello` above `x`, the first going on in the second.
    fn terminal() -> (Editor, oso_core::buffer::BufferId) {
        let mut editor = Editor::default();
        let id = editor.add_terminal_buffer("*terminal*");
        (editor, id)
    }

    /// The screen a host gives for `ask`: `hello` above `x`, the first going on in the
    /// second.
    fn screen(ask: ScreenAsk) -> Option<TerminalScreen> {
        let all = [("hello", true), ("x", false)];
        let end = ask.start_row.saturating_add(ask.rows).min(all.len());
        let given = &all[ask.start_row.min(end)..end];
        Some(TerminalScreen {
            row_count: all.len(),
            start_row: ask.start_row,
            rows: given.iter().map(|(text, _)| (*text).to_owned()).collect(),
            wraps: given.iter().map(|(_, wraps)| *wraps).collect(),
            truncated: false,
            history: 3,
            scrolled: 0,
        })
    }

    fn rows_of(id: oso_core::buffer::BufferId) -> TextOf {
        TextOf::Rows {
            buffer: id.get(),
            start_row: 0,
            rows: 10,
        }
    }

    #[test]
    fn a_terminal_gives_its_rows_only_once_the_person_allows_it() {
        let (mut editor, id) = terminal();
        let shown = |_, ask| screen(ask);
        let refused = start(&editor, &shown, rows_of(id)).unwrap_err();
        assert_eq!(refused, TERMINAL);
        editor.set_agent_reads(id, true);
        let text = start(&editor, &shown, rows_of(id)).unwrap().run().unwrap();
        assert_eq!(text["rows"], serde_json::json!(["hello", "x"]));
        assert_eq!(text["wraps"], serde_json::json!([true, false]));
        assert_eq!(text["row_count"], 2);
        assert_eq!(text["history"], 3);
        editor.set_agent_reads(id, false);
        assert!(start(&editor, &shown, rows_of(id)).is_err());
    }

    #[test]
    fn a_terminal_reading_a_password_gives_no_rows_even_when_allowed() {
        let (mut editor, id) = terminal();
        editor.set_agent_reads(id, true);
        editor.set_echo_off(id, true);
        let shown = |_, ask| screen(ask);
        assert_eq!(start(&editor, &shown, rows_of(id)).unwrap_err(), ECHO_OFF);
    }

    #[test]
    fn a_terminals_region_is_never_read() {
        let (mut editor, id) = terminal();
        editor.set_agent_reads(id, true);
        editor.show(id);
        let shown = |_, ask| screen(ask);
        assert!(start(&editor, &shown, TextOf::Region).is_err());
    }

    /// A terminal's copy is read as its mark says, which the host sets from its terminal after
    /// each event (ADR 0203): its region is refused while withheld, read once the person lets
    /// agents read the terminal, and refused again once they take it back.
    #[test]
    fn a_terminals_copy_is_read_only_while_not_withheld() {
        let mut editor = Editor::default();
        editor.set_view_size(ViewSize::new(10, 40));
        let copy = editor.add_internal_buffer("*terminal* (copy)", Mode::TerminalCopy);
        editor.set_internal_text(copy, "line one\nline two");
        let window = editor.window().id();
        editor.show_in(window, copy);
        select(&mut editor, 0, 8);
        let withhold = |editor: &mut Editor, withheld: bool| {
            let buffer = editor.buffer_mut(copy).unwrap();
            buffer.set_withheld_from_agents(withheld);
        };
        withhold(&mut editor, true);
        let refused = start(&editor, &|_, _| None, TextOf::Region).unwrap_err();
        assert_eq!(refused, PERSONS);
        withhold(&mut editor, false);
        let text = start(&editor, &|_, _| None, TextOf::Region)
            .unwrap()
            .run()
            .unwrap();
        assert_eq!(text["region"], "line one");
        withhold(&mut editor, true);
        assert!(start(&editor, &|_, _| None, TextOf::Region).is_err());
    }
}
