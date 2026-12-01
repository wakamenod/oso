//! A page as text (ADR 0206, "Browsing", B4c): `t` reads what the selected page shows, as
//! `oso_browser::scripts`' text script reads it in an isolated world of its main frame, into
//! the page's text buffer, `*Page: HOST*`, shown in the other window and selected. Its links are
//! marked `[n]` after their text and listed at its end, and `RET` on a mark or a listed line
//! opens that link in a new page in the other window. A second `t` on the same page reads it
//! into the same buffer again.
//!
//! Must not depend on: how a frame is drawn, or CEF's own types; the browser crate writes the
//! requests, and this reads their answers.
//!
//! - What the page gives is a site's text (T3): the script's answer is read off the UI thread,
//!   at most [`MOST_ANSWER`] bytes, only in its expected shape, carrying the session's word and
//!   naming the document the reading began on; the frame's and the world's answers, read on
//!   the UI thread, at most [`MOST_SMALL`]. Control characters but line ends and tabs become
//!   spaces, and the text is cut at [`MOST_TEXT`] with a note. Bidi and invisible characters
//!   show as in any buffer. The buffer's name holds only the page's host, in ASCII, as a page
//!   buffer's does: agents list buffers' names.
//! - The thread builds the buffer's text and its highlights whole, which the UI thread puts in
//!   at O(1). Only the newest reading's text is put in, and a load of the page ends a reading.
//! - The marks a link opens from are the ones oso wrote, by their place in the text, and are
//!   drawn as links, which no text of the page's is: text the page wrote that looks like a mark
//!   opens nothing.

use std::ops::Range;
use std::time::{Duration, Instant};

use oso_browser::PageId;
use oso_browser::devtools::Request;
use oso_browser::scripts::Call;
use oso_core::buffer::BufferId;
use oso_core::editor::BrowserRequest;
use oso_core::load::{Reloaded, decode_all};
use oso_core::syntax::{Highlight, Highlights};
use serde_json::Value;

use super::super::{App, UserEvent, Waker};
use super::Told;
use super::names::{host_of, note_title, shown_text};
use super::world::{carries, main_frame, nonce, value};

/// The longest an answer is waited for.
const WAIT: Duration = Duration::from_secs(3);
/// The most bytes of the script's answer read: the text, escaped, and its links.
const MOST_ANSWER: usize = 16 << 20;
/// The most bytes of the frame's or the world's answer read, on the UI thread.
const MOST_SMALL: usize = 64 << 10;
/// The most bytes of the page's text kept.
pub(super) const MOST_TEXT: usize = 4 << 20;

/// A page's text on its way.
pub(super) struct Reading {
    page: PageId,
    awaited: Option<(u32, Step, Instant)>,
    source: Source,
}

/// What a reading thread needs of the page read: its buffer, the session's word, the page's
/// title and address then, and which reading it is.
struct Source {
    buffer: BufferId,
    nonce: String,
    title: String,
    address: String,
    generation: u64,
}

/// What an awaited message was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Frame,
    World,
    Text,
}

/// A page's text buffer and the links its marks open.
pub(super) struct Shown {
    /// The page buffer it is the text of.
    page: BufferId,
    text: BufferId,
    links: Vec<String>,
    /// Each mark's bytes in the text, and the index of its link.
    marks: Vec<(Range<usize>, usize)>,
}

/// What a reading thread made of a page's answer.
pub struct Built {
    page: BufferId,
    generation: u64,
    /// The buffer's name, after the page's host.
    name: String,
    text: Reloaded,
    highlights: Highlights,
    links: Vec<String>,
    marks: Vec<(Range<usize>, usize)>,
}

impl std::fmt::Debug for Built {
    /// Sizes only: the text is a site's.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Built")
            .field("links", &self.links.len())
            .field("marks", &self.marks.len())
            .finish_non_exhaustive()
    }
}

impl App {
    /// What the page text's commands asked.
    pub(super) fn text_request(&mut self, request: BrowserRequest) {
        match request {
            BrowserRequest::PageText(buffer) => self.read_page_text(buffer),
            BrowserRequest::FollowPageLink { buffer, at } => self.follow_page_link(buffer, at),
            _ => {}
        }
    }

    /// Asks the page of `buffer` for its main frame, to read its text in a world of oso's.
    fn read_page_text(&mut self, buffer: BufferId) {
        let page = {
            let engine = self.browser.engine.borrow();
            (engine.pages.iter())
                .find(|page| page.buffer == buffer && !page.gone && !page.closing)
                .and_then(|page| {
                    let (address, title) = page.carried();
                    Some((page.id?, address.to_owned(), title.to_owned()))
                })
        };
        let Some((page, address, title)) = page else {
            return self.editor.echo("The page is not open");
        };
        self.browser.text_generation += 1;
        self.browser.text_reading = Some(Reading {
            page,
            awaited: None,
            source: Source {
                buffer,
                nonce: nonce(),
                title,
                address,
                generation: self.browser.text_generation,
            },
        });
        self.editor.echo("Reading the page's text…");
        self.ask_text(Request::FrameTree, Step::Frame);
    }

    /// Sends `request` to the page being read, awaiting its answer as `step`.
    fn ask_text(&mut self, request: Request<'_>, step: Step) {
        let Some(page) = self
            .browser
            .text_reading
            .as_ref()
            .map(|reading| reading.page)
        else {
            return;
        };
        let sent = {
            let engine = self.browser.engine.borrow();
            engine
                .cef
                .as_ref()
                .and_then(|cef| cef.devtools(page, request))
        };
        match (sent, &mut self.browser.text_reading) {
            (Some(id), Some(reading)) => reading.awaited = Some((id, step, Instant::now())),
            _ => self.end_text(Some("The page's text could not be read")),
        }
    }

    /// The answer `id` of `page`, if the reading awaits it; else gives it back.
    pub(super) fn text_answered(
        &mut self,
        page: PageId,
        id: u32,
        answer: Result<Vec<u8>, String>,
    ) -> Result<(), Result<Vec<u8>, String>> {
        let awaited = self.browser.text_reading.as_ref().and_then(|reading| {
            let (asked, step, _) = reading.awaited?;
            (reading.page == page && asked == id).then_some(step)
        });
        let Some(step) = awaited else {
            return Err(answer);
        };
        if let Some(reading) = &mut self.browser.text_reading {
            reading.awaited = None;
        }
        let most = if step == Step::Text {
            MOST_ANSWER
        } else {
            MOST_SMALL
        };
        let Some(bytes) = answer.ok().filter(|bytes| bytes.len() <= most) else {
            self.end_text(Some("The page's text could not be read"));
            return Ok(());
        };
        if step == Step::Text {
            if let Some(reading) = self.browser.text_reading.take() {
                build_off_thread(&self.waker, reading.source, bytes);
            }
            return Ok(());
        }
        let answer = serde_json::from_slice::<Value>(&bytes).ok();
        let next = answer.and_then(|answer| match step {
            Step::Frame => main_frame(&answer).map(Err),
            _ => answer
                .get("executionContextId")
                .and_then(Value::as_i64)
                .map(Ok),
        });
        match next {
            Some(Err(frame)) => self.ask_text(Request::CreateWorld { frame: &frame }, Step::World),
            Some(Ok(context)) => {
                let nonce = (self.browser.text_reading.as_ref())
                    .map(|reading| reading.source.nonce.clone())
                    .unwrap_or_default();
                let call = Call::PageText { nonce: &nonce };
                self.ask_text(Request::Evaluate { context, call }, Step::Text);
            }
            None => self.end_text(Some("The page's text could not be read")),
        }
        Ok(())
    }

    /// Gives up reading, saying `why` if given.
    fn end_text(&mut self, why: Option<&str>) {
        if self.browser.text_reading.take().is_some() {
            self.editor.echo(why.unwrap_or(""));
            self.request_redraw();
        }
    }

    /// A load of `page` started: a reading of it ends, as its document goes.
    pub(super) fn text_page_loads(&mut self, page: PageId) {
        if (self.browser.text_reading.as_ref()).is_some_and(|reading| reading.page == page) {
            self.end_text(Some("The page loaded again while its text was read"));
        }
    }

    /// After each event: the links of text buffers that were killed are let go.
    pub(super) fn sync_page_texts(&mut self) {
        let editor = &self.editor;
        (self.browser.texts).retain(|shown| editor.buffer(shown.text).is_some());
    }

    /// A reading thread built the page's text, or could not: if it is the newest reading's and
    /// its page buffer is still there, it goes in the page's text buffer, made the first time,
    /// which shows in the window after the page's, selected.
    pub(super) fn page_text_built(&mut self, built: Result<Built, &'static str>) {
        let built = match built {
            Ok(built) => built,
            Err(why) => return self.editor.echo(why),
        };
        if built.generation != self.browser.text_generation
            || self.editor.buffer(built.page).is_none()
        {
            return self.freer.free(built.text);
        }
        self.sync_page_texts();
        let text = match self
            .browser
            .texts
            .iter()
            .find(|shown| shown.page == built.page)
        {
            Some(shown) => shown.text,
            None => self.editor.add_page_text_buffer(&built.name),
        };
        let left = self.editor.set_internal_reloaded(text, built.text);
        self.freer.free(left);
        let before = self.editor.set_internal_highlights(text, built.highlights);
        self.freer.free(before);
        self.browser.texts.retain(|shown| shown.text != text);
        self.browser.texts.push(Shown {
            page: built.page,
            text,
            links: built.links,
            marks: built.marks,
        });
        self.select_text_window(built.page, text);
        self.editor.echo("");
        self.request_redraw();
    }

    /// Selects a window that shows `text`, or shows it in the window after the one that shows
    /// `page`, or after the selected one, and selects that.
    fn select_text_window(&mut self, page: BufferId, text: BufferId) {
        let shown = |buffer| (self.editor.windows()).find(|window| window.buffer() == buffer);
        if let Some(window) = shown(text).map(oso_core::window::Window::id) {
            return self.editor.select_window(window);
        }
        if let Some(window) = shown(page).map(oso_core::window::Window::id) {
            self.editor.select_window(window);
        }
        if let Some(other) = self.other_window() {
            self.editor.select_window(other);
            self.editor.show(text);
        }
    }

    /// Opens the link whose mark in the page text `buffer` holds the byte `at`, in a new page
    /// shown in the other window; the text stays selected.
    fn follow_page_link(&mut self, buffer: BufferId, at: usize) {
        let link = (self.browser.texts.iter())
            .find(|shown| shown.text == buffer)
            .and_then(|shown| {
                let (_, index) = (shown.marks.iter()).find(|(mark, _)| mark.contains(&at))?;
                shown.links.get(*index).cloned()
            });
        match link {
            Some(address) => {
                self.open_page_in_other_window(address);
            }
            None => self.editor.echo("No link here"),
        }
    }

    /// Gives up a reading whose answer has not come in [`WAIT`].
    pub(in crate::app) fn page_text_due(&mut self) {
        if self
            .page_text_deadline()
            .is_some_and(|at| at <= Instant::now())
        {
            self.end_text(Some("The page did not answer"));
        }
    }

    /// When [`App::page_text_due`] has something to do.
    pub(in crate::app) fn page_text_deadline(&self) -> Option<Instant> {
        let (_, _, at) = self.browser.text_reading.as_ref()?.awaited?;
        Some(at + WAIT)
    }
}

/// Reads `bytes`, the text script's answer, and builds the page's text on a thread of its own,
/// which tells the UI thread.
fn build_off_thread(waker: &Waker, source: Source, bytes: Vec<u8>) {
    let sender = waker.clone();
    let spawned = std::thread::Builder::new()
        .name("oso-page-text".into())
        .spawn(move || {
            let built = build(&bytes, &source).map(Box::new);
            sender.send(UserEvent::Browser(Told::PageText(built)));
        });
    if let Err(error) = spawned {
        log::warn!("no thread to read a page's text: {error}");
        let failed = Err("The page's text could not be read");
        waker.send(UserEvent::Browser(Told::PageText(failed)));
    }
}

/// The page's text [`compose`] makes of `bytes`, ready to go in at O(1), with its marks drawn
/// as links.
fn build(bytes: &[u8], source: &Source) -> Result<Built, &'static str> {
    let Composed {
        name,
        text,
        links,
        marks,
    } = compose(bytes, source)?;
    Ok(Built {
        page: source.buffer,
        generation: source.generation,
        name,
        highlights: links_drawn(text.len(), &marks),
        text: decode_all(text.as_bytes(), Default::default()).compared_with(&Default::default()),
        links,
        marks,
    })
}

/// A page's text as it is composed, before it is made ready for its buffer.
struct Composed {
    name: String,
    text: String,
    links: Vec<String>,
    marks: Vec<(Range<usize>, usize)>,
}

/// The page's text the answer `bytes` holds, if it is one of the script's with the reading's
/// word, from the document the reading began on: the title and the address, the text with its
/// marks, and the list of links.
fn compose(bytes: &[u8], source: &Source) -> Result<Composed, &'static str> {
    let read = Read {
        nonce: &source.nonce,
        title: &source.title,
        address: &source.address,
    };
    compose_read(bytes, &read)
}

/// What a reading of a page's text is checked against: the word given its script, and the
/// page's title and address when it began.
pub(super) struct Read<'a> {
    pub(super) nonce: &'a str,
    pub(super) title: &'a str,
    pub(super) address: &'a str,
}

/// The page's text as an agent reads it (B6a): the same text as the page's text buffer's, its
/// links' marks and list included, from the answer `bytes`.
pub(super) fn agent_text(bytes: &[u8], read: &Read<'_>) -> Result<String, &'static str> {
    compose_read(bytes, read).map(|composed| composed.text)
}

/// [`compose`], over what `read` says of the reading.
fn compose_read(bytes: &[u8], source: &Read<'_>) -> Result<Composed, &'static str> {
    let unread = "The page's text could not be read";
    let answer: Value = serde_json::from_slice(bytes).map_err(|_| unread)?;
    let answer = (value(&answer).filter(|value| carries(value, source.nonce))).ok_or(unread)?;
    if answer.get("address").and_then(Value::as_str) != Some(source.address) {
        return Err("The page moved on while its text was read");
    }
    let parts = (answer.get("parts").and_then(Value::as_array)).ok_or(unread)?;
    let links: Vec<String> = (answer.get("links").and_then(Value::as_array))
        .ok_or(unread)?
        .iter()
        .map(|link| link.as_str().unwrap_or_default().to_owned())
        .collect();
    let cut = answer.get("cut").and_then(Value::as_bool) == Some(true);
    let mut text = Text::default();
    text.push(&note_title(source.title));
    text.push("\n");
    text.push(source.address);
    text.push("\n\n");
    let mut marks = Vec::new();
    for part in parts {
        if text.cut {
            break;
        }
        if let Some(words) = part.as_str() {
            text.push(words);
        } else if let Some(n) = part.as_u64().and_then(|n| usize::try_from(n).ok())
            && (1..=links.len()).contains(&n)
        {
            let start = text.out.len();
            text.push(&format!("[{n}]"));
            marks.push((start..text.out.len(), n - 1));
        }
    }
    let mut out = text.finish();
    if cut || text.cut {
        out.push_str("\n[Cut at 4 MiB: the page has more text.]\n");
    }
    if !links.is_empty() {
        out.push_str("\nLinks:\n");
        for (index, link) in links.iter().enumerate() {
            let start = out.len();
            let shown = match shown_text(link) {
                shown if shown.is_empty() => "(address too long)".to_owned(),
                shown => shown,
            };
            out.push_str(&format!("[{}] {shown}", index + 1));
            marks.push((start..out.len(), index));
            out.push('\n');
        }
    }
    let host = host_of(source.address).unwrap_or_else(|| "page".into());
    Ok(Composed {
        name: format!("*Page: {host}*"),
        text: out,
        links,
        marks,
    })
}

/// Highlights of `len` bytes that draw each of `marks` as a link and nothing else.
fn links_drawn(len: usize, marks: &[(Range<usize>, usize)]) -> Highlights {
    let mut sorted: Vec<&Range<usize>> = marks.iter().map(|(range, _)| range).collect();
    sorted.sort_by_key(|range| range.start);
    let mut runs = Vec::with_capacity(sorted.len() * 2);
    let mut at = 0;
    for range in sorted {
        runs.push((range.start - at, None));
        runs.push((range.len(), Some(Highlight::Link)));
        at = range.end;
    }
    let mut highlights = Highlights::new(len);
    highlights.replace(0..len, runs);
    highlights
}

/// A page's text as it is built: control characters but line ends and tabs as spaces, no space
/// at a line's start, no more than one empty line in a row, at most [`MOST_TEXT`] bytes.
#[derive(Default)]
struct Text {
    out: String,
    /// Line ends in a row at its end.
    ends: usize,
    /// It is past [`MOST_TEXT`], and the rest was left out.
    cut: bool,
}

impl Text {
    fn push(&mut self, part: &str) {
        for c in part.chars() {
            if self.out.len() + c.len_utf8() > MOST_TEXT {
                self.cut = true;
                return;
            }
            let at_start = self.out.is_empty() || self.out.ends_with('\n');
            match c {
                '\n' if self.ends < 2 => {
                    // No space left at a line's end.
                    while self.out.ends_with(' ') {
                        self.out.pop();
                    }
                    self.out.push('\n');
                    self.ends += 1;
                }
                '\n' => {}
                c if c == '\t' || !c.is_control() => {
                    if !(at_start && c == ' ') {
                        self.out.push(c);
                        self.ends = 0;
                    }
                }
                _ if !at_start => {
                    self.out.push(' ');
                    self.ends = 0;
                }
                _ => {}
            }
        }
    }

    fn finish(&mut self) -> String {
        let mut out = std::mem::take(&mut self.out);
        out.truncate(out.trim_end().len());
        out.push('\n');
        out
    }
}

#[cfg(test)]
#[path = "text_tests.rs"]
mod tests;
