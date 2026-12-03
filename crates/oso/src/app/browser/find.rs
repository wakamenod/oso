//! A find in a page (ADR 0206, "Find in a page"): `/`, `C-s` or `C-r` on a page reads a string
//! in a prompt, and as it is typed, `oso_browser::scripts`' find script, in an isolated world of
//! the page's main frame that the page's scripts cannot reach, marks what matches it and
//! scrolls to the current match; the prompt says which it is of how many. `C-s` and `C-r` in the
//! prompt go to the next match and the one before, `RET` ends the find there, the match
//! selected, and `C-g` ends it as the page was.
//!
//! Must not depend on: how a frame is drawn, or CEF's own types; the browser crate writes the
//! requests, and this reads their answers.
//!
//! - What the string looks for is the editor's ([`oso_core::editor::Editor::page_find`]): the
//!   string, or with migemo, every string its pattern matches, with smart case.
//! - One call of the script is awaited at a time; a string typed or a step asked meanwhile waits
//!   for it, and only the newest string is sent.
//! - An answer is untrusted: at most [`MOST_ANSWER`] bytes are read, and only the expected
//!   shape, carrying the find's word, which only oso's world was given.
//! - Nothing here logs the string or what the page holds.
//! - A load of the page once the find reached it stops the find there: nothing of it goes to
//!   the new document, which may be another site's. The find ends with its prompt, when its
//!   page closes or leaves the window beneath the prompt, and on an agent's page it never
//!   begins.
//! - A page that does not answer is not asked again until the prompt's text changes.

use std::time::{Duration, Instant};

use oso_browser::PageId;
use oso_browser::devtools::Request;
use oso_browser::scripts::{Call, FindStrings};
use oso_core::buffer::BufferId;
use oso_core::editor::BrowserRequest;
use oso_core::minibuffer::{Kind, PromptId};
use serde_json::Value;

use super::super::App;
use super::world::{carries, main_frame, nonce, value};
use crate::commands::browser::find::{FIND_ANSWER, FIND_HISTORY};

/// The longest an answer is waited for.
const WAIT: Duration = Duration::from_secs(3);
/// The most bytes of an answer read.
const MOST_ANSWER: usize = 4 << 10;
/// The most steps asked while an answer is awaited that are kept.
const MOST_STEPS: usize = 16;
/// The most bytes of a string found: a longer one is not sent to the page.
const MOST_TYPED: usize = 4096;

/// A find under way.
pub(super) struct Finding {
    buffer: BufferId,
    page: PageId,
    /// The prompt that reads the string.
    prompt: PromptId,
    /// The way the find began, which the script searches from.
    backward: bool,
    /// The message awaited, what it was, and since when.
    awaited: Option<(u32, Step, Instant)>,
    /// The isolated world's context, once made.
    context: Option<i64>,
    /// The world is to be made: at the start, and after a load.
    world_wanted: bool,
    /// The string the script was last given, `None` before any.
    told: Option<String>,
    /// The revision of the prompt's text when it was last read, so that an event that changed
    /// nothing copies nothing.
    read_at: Option<u64>,
    /// The steps asked and not sent yet, `true` for backward.
    steps: Vec<bool>,
    /// `RET` gave this string: the find ends once the script has it.
    done: Option<String>,
    /// The page loaded another document after the find reached it: nothing more is sent.
    left: bool,
    /// The page did not answer, while the prompt's text was at this revision: nothing is asked
    /// again until it changes.
    stalled: Option<Option<u64>>,
    /// oso's word for this find, which every answer of the script must carry.
    nonce: String,
}

/// What an awaited message was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Frame,
    World,
    Found,
}

/// What the script said of the matches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Found {
    count: u64,
    current: u64,
    more: bool,
    /// The view shows other marks, or is scrolled elsewhere, than after the last call.
    changed: bool,
}

impl Found {
    /// What the prompt says: which match is current, of how many, `+` when there may be more.
    fn said(self) -> String {
        let more = if self.more { "+" } else { "" };
        if self.count == 0 {
            format!("No match{more}")
        } else {
            format!("{}/{}{more}", self.current, self.count)
        }
    }
}

/// What the script's `value` says of the matches, if it has the expected shape.
fn found(value: &Value) -> Option<Found> {
    let count = value.get("count")?.as_u64()?;
    let current = value.get("current")?.as_u64()?;
    let more = value.get("more")?.as_bool()?;
    let changed = value.get("changed")?.as_bool()?;
    (current <= count).then_some(Found {
        count,
        current,
        more,
        changed,
    })
}

impl App {
    /// What the find's commands asked.
    pub(super) fn find_request(&mut self, request: BrowserRequest) {
        match request {
            BrowserRequest::Find { page, backward } => self.start_find(page, backward),
            BrowserRequest::FindStep { backward } => {
                if let Some(finding) = &mut self.browser.finding
                    && finding.steps.len() < MOST_STEPS
                {
                    finding.steps.push(backward);
                }
            }
            BrowserRequest::FindDone(typed) => {
                if let Some(finding) = &mut self.browser.finding {
                    finding.done = Some(typed);
                }
            }
            _ => {}
        }
    }

    /// Opens the find's prompt over the page of `buffer`, and asks for its main frame.
    fn start_find(&mut self, buffer: BufferId, backward: bool) {
        self.end_find(false);
        let (window, _) = self.editor.tiled();
        let window = window.id();
        let page = {
            let engine = self.browser.engine.borrow();
            (engine.pages.iter())
                .find(|page| page.buffer == buffer && !page.gone && !page.closing)
                .filter(|page| page.covers(window))
                .and_then(|page| Some((page.id?, page.agent.is_some())))
        };
        let Some((page, agent)) = page else {
            return self.editor.echo("The page is not open");
        };
        if agent {
            return self
                .editor
                .echo("Find works only on your own pages, not on an agent's");
        }
        let label = if backward {
            "Find backward in page: "
        } else {
            "Find in page: "
        };
        let kind = Kind::Text {
            history: Some(FIND_HISTORY),
        };
        let opened = self
            .dispatcher
            .read_for_host(&mut self.editor, FIND_ANSWER, |editor| {
                editor.open_prompt(label, kind)
            });
        let Some(prompt) = opened else {
            return;
        };
        self.browser.finding = Some(Finding {
            buffer,
            page,
            prompt,
            backward,
            awaited: None,
            context: None,
            world_wanted: true,
            told: None,
            read_at: None,
            steps: Vec::new(),
            done: None,
            left: false,
            stalled: None,
            nonce: nonce(),
        });
        self.dispatcher.set_page_find(Some(prompt));
        self.request_redraw();
    }

    /// Sends `request` to the page found in, awaiting its answer as `step`. Says so in the
    /// prompt if it cannot be sent.
    fn ask_find(&mut self, request: Request<'_>, step: Step) {
        let Some(page) = self.browser.finding.as_ref().map(|finding| finding.page) else {
            return;
        };
        let sent = {
            let engine = self.browser.engine.borrow();
            (engine.cef.as_ref()).and_then(|cef| cef.devtools(page, request))
        };
        match (sent, &mut self.browser.finding) {
            (Some(id), Some(finding)) => finding.awaited = Some((id, step, Instant::now())),
            _ => self.say_in_find("The page could not be searched"),
        }
    }

    /// Says `text` in the find's prompt, if it is the one open.
    fn say_in_find(&mut self, text: &str) {
        let ours = self.browser.finding.as_ref().map(|finding| finding.prompt);
        if ours.is_some() && self.editor.prompt().map(|prompt| prompt.id()) == ours {
            self.editor.prompt_says(text);
            self.request_redraw();
        }
    }

    /// The answer `id` of `page`, if the find awaits it; else gives it back.
    pub(super) fn find_answered(
        &mut self,
        page: PageId,
        id: u32,
        answer: Result<Vec<u8>, String>,
    ) -> Result<(), Result<Vec<u8>, String>> {
        let awaited = self.browser.finding.as_ref().and_then(|finding| {
            let (asked, step, _) = finding.awaited?;
            (finding.page == page && asked == id).then_some(step)
        });
        let Some(step) = awaited else {
            return Err(answer);
        };
        if let Some(finding) = &mut self.browser.finding {
            finding.awaited = None;
        }
        let answer = answer.ok().filter(|bytes| bytes.len() <= MOST_ANSWER);
        let answer = answer.and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
        match (step, answer) {
            (Step::Frame, Some(answer)) if let Some(frame) = main_frame(&answer) => {
                self.ask_find(Request::CreateWorld { frame: &frame }, Step::World);
            }
            (Step::World, Some(answer))
                if let Some(context) = answer.get("executionContextId").and_then(Value::as_i64) =>
            {
                if let Some(finding) = &mut self.browser.finding {
                    finding.context = Some(context);
                }
            }
            (Step::Found, Some(answer)) => {
                let nonce = self.browser.finding.as_ref().map(|f| f.nonce.clone());
                let said = value(&answer)
                    .filter(|value| nonce.is_some_and(|nonce| carries(value, &nonce)))
                    .and_then(found);
                let empty = (self.browser.finding.as_ref())
                    .is_some_and(|finding| finding.told.as_deref() == Some(""));
                // The marks and the scroll show under the prompt in a snapshot taken again,
                // when they changed.
                if said.is_some_and(|found| found.changed) {
                    self.retake_page_shot(page);
                }
                match said {
                    // Nothing typed says nothing.
                    Some(_) if empty => self.say_in_find(""),
                    Some(found) => self.say_in_find(&found.said()),
                    None => self.say_in_find("The page could not be searched"),
                }
            }
            _ => self.say_in_find("The page could not be searched"),
        }
        self.sync_find();
        Ok(())
    }

    /// After each event, and each answer: the find ends with its prompt or its page, and
    /// otherwise the script is told what it has not been, one call at a time: the world to
    /// make, the newest string, a step, or the end `RET` asked.
    pub(super) fn sync_find(&mut self) {
        let Some(finding) = &self.browser.finding else {
            self.dispatcher.set_page_find(None);
            return;
        };
        let prompt_open = (self.editor.prompts().iter()).any(|p| p.id() == finding.prompt);
        let Some(loading) = self.find_page_loading(finding) else {
            return self.end_find(false);
        };
        if !prompt_open && finding.done.is_none() {
            // `C-g`, or anything else that closed the prompt but `RET`.
            return self.end_find(false);
        }
        if finding.awaited.is_some() {
            return;
        }
        // `RET` before the script has the page, or once it has left it, ends the find at once.
        if finding.done.is_some() && (finding.left || finding.context.is_none()) {
            return self.end_find(true);
        }
        if finding.left {
            return;
        }
        let revision = self.find_revision(finding.prompt);
        if finding.stalled.is_some_and(|at| at == revision) {
            return;
        }
        if let Some(finding) = &mut self.browser.finding {
            finding.stalled = None;
        }
        let Some(finding) = &self.browser.finding else {
            return;
        };
        if finding.world_wanted {
            if loading {
                return;
            }
            if let Some(finding) = &mut self.browser.finding {
                finding.world_wanted = false;
            }
            return self.ask_find(Request::FrameTree, Step::Frame);
        }
        let Some(context) = finding.context else {
            return;
        };
        let unchanged = finding.done.is_none() && revision.is_some() && revision == finding.read_at;
        if !unchanged {
            let typed = match &finding.done {
                Some(done) => done.clone(),
                None => self.find_typed(finding.prompt),
            };
            if finding.told.as_deref() != Some(typed.as_str()) {
                if let Some(finding) = &mut self.browser.finding {
                    finding.read_at = revision;
                }
                return self.tell_find(context, typed);
            }
            if let Some(finding) = &mut self.browser.finding {
                finding.read_at = revision;
            }
        }
        let Some(finding) = &self.browser.finding else {
            return;
        };
        if finding.done.is_some() {
            return self.end_find(true);
        }
        if let Some(finding) = &mut self.browser.finding
            && !finding.steps.is_empty()
        {
            let backward = finding.steps.remove(0);
            let nonce = finding.nonce.clone();
            let call = Call::FindStep {
                backward,
                nonce: &nonce,
            };
            self.ask_find(Request::Evaluate { context, call }, Step::Found);
        }
    }

    /// Whether the page `finding` searches is loading, `None` if it closed or left the window
    /// beneath the prompt.
    fn find_page_loading(&self, finding: &Finding) -> Option<bool> {
        let (window, _) = self.editor.tiled();
        let window = window.id();
        let engine = self.browser.engine.borrow();
        let page = (engine.pages.iter()).find(|page| {
            page.buffer == finding.buffer
                && page.id == Some(finding.page)
                && !page.closing
                && page.covers(window)
        })?;
        Some(page.loading.is_some())
    }

    /// Takes `page`'s snapshot again, which a float over it shows in place of its view.
    fn retake_page_shot(&mut self, page: PageId) {
        let mut engine = self.browser.engine.borrow_mut();
        if let Some(shown) = (engine.pages.iter_mut()).find(|shown| shown.id == Some(page)) {
            shown.shot.retake();
        }
        drop(engine);
        self.request_redraw();
    }

    /// The revision of the text of the find's prompt `prompt`.
    fn find_revision(&self, prompt: PromptId) -> Option<u64> {
        (self.editor.prompts().iter())
            .find(|p| p.id() == prompt)
            .and_then(|p| self.editor.buffer(p.buffer()))
            .map(oso_core::buffer::Buffer::revision)
    }

    /// What is typed in the find's prompt `prompt`.
    fn find_typed(&self, prompt: PromptId) -> String {
        (self.editor.prompts().iter())
            .find(|p| p.id() == prompt)
            .and_then(|p| self.editor.buffer(p.buffer()))
            .map(|buffer| buffer.text().to_string())
            .unwrap_or_default()
    }

    /// Gives the script `typed` to find, in the world `context`.
    fn tell_find(&mut self, context: i64, typed: String) {
        if typed.len() > MOST_TYPED {
            if let Some(finding) = &mut self.browser.finding {
                finding.told = Some(typed);
            }
            return self.say_in_find("Too long to find");
        }
        let sought = self.editor.page_find(&typed);
        let Some(finding) = &mut self.browser.finding else {
            return;
        };
        // A step asked for an older string goes with it.
        finding.steps.clear();
        let (backward, nonce) = (finding.backward, finding.nonce.clone());
        finding.told = Some(typed);
        let (strings, ignore_case) = match &sought {
            Some(sought) => (&sought.strings[..], sought.ignore_case),
            None => (&[][..], false),
        };
        let call = Call::FindSet {
            strings: FindStrings(strings),
            ignore_case,
            backward,
            nonce: &nonce,
        };
        self.ask_find(Request::Evaluate { context, call }, Step::Found);
        if sought.is_none() {
            self.say_in_find("");
        }
    }

    /// Ends the find under way, if any: the marks go, and with `keep` the current match is
    /// selected where the page is, else the page scrolls back to where it was.
    pub(super) fn end_find(&mut self, keep: bool) {
        let Some(finding) = self.browser.finding.take() else {
            return;
        };
        self.dispatcher.set_page_find(None);
        if let Some(context) = finding.context {
            let engine = self.browser.engine.borrow();
            if let Some(cef) = &engine.cef {
                let call = Call::FindEnd { keep };
                cef.devtools(finding.page, Request::Evaluate { context, call });
            }
        }
        self.request_redraw();
    }

    /// A load of `page` started. Before the find reached the page, it waits for the load to
    /// end; after, it stops there, and nothing of it goes to the new document, which may be
    /// another site's: the prompt says so. The old world's answer is not awaited.
    pub(super) fn find_page_loads(&mut self, page: PageId) {
        let Some(finding) = &mut self.browser.finding else {
            return;
        };
        if finding.page != page {
            return;
        }
        let reached = !finding.world_wanted;
        finding.context = None;
        finding.awaited = None;
        finding.steps.clear();
        if reached {
            finding.left = true;
            self.say_in_find("The page loaded again: the find stopped");
        }
    }

    /// Gives up on an answer that has not come in [`WAIT`]. Nothing is asked again until the
    /// prompt's text changes.
    pub(in crate::app) fn find_due(&mut self) {
        if self.find_deadline().is_some_and(|at| at <= Instant::now()) {
            let revision = (self.browser.finding.as_ref())
                .and_then(|finding| self.find_revision(finding.prompt));
            if let Some(finding) = &mut self.browser.finding {
                let step = finding.awaited.take().map(|(_, step, _)| step);
                if step != Some(Step::Found) {
                    finding.world_wanted = true;
                }
                // The string is sent again once the text changes, even back to this.
                finding.told = None;
                finding.read_at = revision;
                finding.stalled = Some(revision);
            }
            self.say_in_find("The page did not answer");
        }
    }

    /// When [`App::find_due`] has something to do.
    pub(in crate::app) fn find_deadline(&self) -> Option<Instant> {
        let (_, _, at) = self.browser.finding.as_ref()?.awaited?;
        Some(at + WAIT)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{Found, found};

    #[test]
    fn the_prompt_says_which_match_of_how_many_and_only_the_expected_shape_is_read() {
        let said = |value| found(&value).map(Found::said);
        assert_eq!(
            said(json!({"count": 17, "current": 3, "more": false, "changed": true})).as_deref(),
            Some("3/17")
        );
        assert_eq!(
            said(json!({"count": 10000, "current": 1, "more": true, "changed": false})).as_deref(),
            Some("1/10000+")
        );
        assert_eq!(
            said(json!({"count": 0, "current": 0, "more": false, "changed": true})).as_deref(),
            Some("No match")
        );
        assert_eq!(
            said(json!({"count": 2, "current": 3, "more": false, "changed": true})),
            None
        );
        assert_eq!(
            said(json!({"count": "2", "current": 1, "more": false, "changed": true})),
            None
        );
        assert_eq!(said(json!({"count": 2, "current": 1, "more": false})), None);
    }
}
