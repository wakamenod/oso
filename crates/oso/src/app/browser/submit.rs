//! jejeje's submit in the browser (ADR 0227): an AtCoder task's submit page opened, or taken if
//! a page of the person's shows it already, its languages read once it has loaded, one picked
//! in a prompt, and the form filled with it and the solution's text. The person checks the form
//! and presses its submit button: oso never clicks, sends a form or signs in.
//!
//! Must not depend on: how a frame is drawn, or CEF's own types; the browser crate writes the
//! requests, and this reads their answers.
//!
//! - **Where:** only a page at the submit page's origin and path, as oso knows its address, and
//!   as the script reads it again from the document's location before it reads or writes
//!   anything. A page the judge sent to its sign-in page is left as it is, and the echo area
//!   asks the person to sign in there. An agent's page, one lent to an agent (B6c) and one
//!   opened from withheld text are never taken or filled.
//! - **The languages** are read by `oso_browser::scripts`' judge script in an isolated world of
//!   the page's main frame, as link hints are (B4b): at most 500, each label and value at most
//!   200 characters, read at most [`MOST_LANGUAGES`] bytes, made printable, never logged. They
//!   are a site's text, shown only in the prompt.
//! - **The fill** runs in the page's main world, the page's own, as its editor is only there:
//!   the document is asked for as an object of that world, and the judge script's `fill` called
//!   on it with the task, the language's value and the code as arguments, JSON values, never in
//!   the script's text, and with no user activation. The page can see and change all of it, as
//!   it sees what the person types; the answer is one of a few words, at most
//!   [`MOST_ANSWER`] bytes, and only says what the echo area says.
//! - **Waits:** a page's load for [`LOAD_WAIT`] (the first page starts the browser), and each
//!   answer for [`WAIT`]. A load while the languages are read or the form filled ends the
//!   submit; while the prompt is open, the fill checks the page's address again. One submit at
//!   a time: a new one ends the one before.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use oso_browser::PageId;
use oso_browser::devtools::Request;
use oso_browser::scripts::{Call, JudgeFill};
use oso_core::buffer::BufferId;
use oso_core::complete::Candidate;
use oso_core::minibuffer::PromptId;
use serde_json::Value;

use super::super::App;
use super::super::jejeje::Submitting;
use super::super::jejeje::submit::{self, SubmitPage};
use super::world::{Answered, Calls, carries, nonce, value};
use crate::commands::jejeje::{LANGUAGE_COMMAND, LANGUAGES_LIST};
use crate::git::printable;

/// The longest a page's load is waited for: the first page starts the browser.
const LOAD_WAIT: Duration = Duration::from_secs(60);
/// The longest an answer is waited for.
const WAIT: Duration = Duration::from_secs(3);
/// The most bytes of the languages' answer read: 500 of 400 characters, escaped.
const MOST_LANGUAGES: usize = 1 << 20;
/// The most bytes of the document's or the fill's answer read.
const MOST_ANSWER: usize = 4 << 10;
/// The most languages taken, and the most characters of a label or a value, as the script
/// gives them.
const MAX_LANGUAGES: usize = 500;
const MAX_LABEL: usize = 200;
/// The longest object id taken.
const MAX_OBJECT: usize = 256;

/// A submit under way.
pub(super) struct Submission {
    /// The solution's text, its buffer and its file's extension.
    wanted: Submitting,
    /// The submit page.
    page: SubmitPage,
    /// The page buffer that shows it.
    buffer: BufferId,
    stage: Stage,
    /// The calls to the page, while one is under way.
    calls: Option<Calls<Step>>,
    /// The word every answer of the script's must carry.
    nonce: String,
    /// The languages the page offers: their values and labels, in its order.
    languages: Vec<(String, String)>,
}

impl std::fmt::Debug for Submission {
    /// What the submit is at: never the code, nor the page's languages.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Submission")
            .field("wanted", &self.wanted)
            .field("stage", &self.stage)
            .field("languages", &self.languages.len())
            .finish_non_exhaustive()
    }
}

/// Where a submit is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// The page loads, since then; `started` once a load of it has.
    Load { since: Instant, started: bool },
    /// The languages are read.
    Languages,
    /// The language prompt is open.
    Prompt(PromptId),
    /// The form is filled.
    Fill,
}

/// What a call was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Languages,
    Document,
    Fill,
}

/// The most bytes of the answer to `step` read.
fn most(step: Step) -> usize {
    match step {
        Step::Languages => MOST_LANGUAGES,
        Step::Document | Step::Fill => MOST_ANSWER,
    }
}

/// The submit under way, and the language picked last for each file extension in this run.
#[derive(Default)]
pub(super) struct Submits {
    under_way: Option<Submission>,
    picked: HashMap<String, String>,
}

/// The labels picked are the page's text, which is never logged: only how many there are.
impl std::fmt::Debug for Submits {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Submits")
            .field("under_way", &self.under_way)
            .field("picked", &self.picked.len())
            .finish()
    }
}

impl App {
    /// Opens `page`, or takes the person's page that shows it, to fill its form with `wanted`'s
    /// text once it has loaded. A submit under way ends.
    pub(in crate::app) fn start_submission(&mut self, wanted: Submitting, page: SubmitPage) {
        self.end_submission(None);
        let shown = {
            let engine = self.browser.engine.borrow();
            (engine.pages.iter())
                .find(|open| {
                    fillable(open)
                        && open.id.is_some()
                        && open.loading.is_none()
                        && open.window().is_some()
                        && page.is_at(open.address())
                })
                .map(|open| open.buffer)
        };
        let (buffer, stage) = match shown {
            Some(buffer) => (buffer, Stage::Languages),
            None => {
                let Some(buffer) = self.open_submit_page(page.address()) else {
                    return;
                };
                let stage = Stage::Load {
                    since: Instant::now(),
                    started: false,
                };
                (buffer, stage)
            }
        };
        self.browser.submits.under_way = Some(Submission {
            wanted,
            page,
            buffer,
            stage,
            calls: None,
            nonce: nonce(),
            languages: Vec::new(),
        });
        if stage == Stage::Languages {
            self.read_languages();
        }
    }

    /// A new submit was asked for: the one under way ends, whether or not the new one finds
    /// its page.
    pub(in crate::app) fn end_submission_for_another(&mut self) {
        self.end_submission(None);
    }

    /// Ends the submit, saying `why` if given.
    fn end_submission(&mut self, why: Option<&str>) {
        if self.browser.submits.under_way.take().is_some()
            && let Some(why) = why
        {
            self.editor.message(why);
            self.request_redraw();
        }
    }

    /// The page buffer's page, if it may still be filled: its id, and the address it shows.
    fn submission_page(&self, buffer: BufferId) -> Option<(PageId, String)> {
        let engine = self.browser.engine.borrow();
        (engine.pages.iter())
            .find(|open| open.buffer == buffer && fillable(open))
            .and_then(|open| Some((open.id?, open.address().to_owned())))
    }

    /// The page has loaded: if it is the submit page, its languages are read in a world of
    /// oso's; if the judge asks the person to sign in, or it is another page, the echo area
    /// says so and nothing is done.
    fn read_languages(&mut self) {
        let Some(judging) = &self.browser.submits.under_way else {
            return;
        };
        let Some((id, address)) = self.submission_page(judging.buffer) else {
            return self.end_submission(Some("The submit page is gone: nothing was filled"));
        };
        if judging.page.is_sign_in(&address) {
            return self.end_submission(Some(
                "Sign in to AtCoder on the page, then run jejeje-submit (C-c j s) again",
            ));
        }
        if !judging.page.is_at(&address) {
            return self.end_submission(Some(
                "The page is not the task's submit page: nothing was filled",
            ));
        }
        let engine = self.browser.engine.borrow();
        let mut calls = Calls::new(id, None, most);
        let sent = calls.make_world(engine.cef.as_ref());
        drop(engine);
        if !sent {
            return self.end_submission(Some("The submit page could not be read"));
        }
        if let Some(judging) = &mut self.browser.submits.under_way {
            judging.stage = Stage::Languages;
            judging.calls = Some(calls);
        }
        self.editor.message("Reading the page's languages…");
    }

    /// The answer `id` of `page`, if the submit awaits it; else gives it back.
    pub(super) fn submit_answered(
        &mut self,
        page: PageId,
        id: u32,
        answer: Result<Vec<u8>, String>,
    ) -> Result<(), Result<Vec<u8>, String>> {
        let Some(judging) = &mut self.browser.submits.under_way else {
            return Err(answer);
        };
        let Some(calls) = &mut judging.calls else {
            return Err(answer);
        };
        let engine = self.browser.engine.borrow();
        let answered = calls.answered(engine.cef.as_ref(), (page, id), answer);
        let sent = match &answered {
            Answered::Made(context) => {
                let call = Call::JudgeLanguages {
                    origin: &judging.page.origin,
                    path: &judging.page.path,
                    nonce: &judging.nonce,
                };
                let request = Request::Evaluate {
                    context: *context,
                    call,
                };
                calls.call(engine.cef.as_ref(), request, Step::Languages)
            }
            _ => true,
        };
        drop(engine);
        match answered {
            Answered::Not(answer) => return Err(answer),
            Answered::Making | Answered::Made(_) if sent => {}
            Answered::Own(Step::Languages, bytes) => self.languages_read(&bytes),
            Answered::Own(Step::Document, bytes) => self.document_found(&bytes),
            Answered::Own(Step::Fill, bytes) => self.filled(&bytes),
            Answered::Making | Answered::Made(_) | Answered::Failed => {
                self.end_submission(Some("The submit page could not be read"));
            }
        }
        Ok(())
    }

    /// The script read the page's languages, or said why not: the prompt opens over them.
    fn languages_read(&mut self, bytes: &[u8]) {
        let Some(judging) = &mut self.browser.submits.under_way else {
            return;
        };
        judging.calls = None;
        let read = serde_json::from_slice::<Value>(bytes).ok();
        let Some(said) = read
            .as_ref()
            .and_then(value)
            .filter(|v| carries(v, &judging.nonce))
        else {
            return self.end_submission(Some("The submit page could not be read"));
        };
        if said.get("wrongPage").is_some() {
            return self.end_submission(Some(
                "The page is not the task's submit page: nothing was filled",
            ));
        }
        let languages = languages_of(said);
        if languages.is_empty() {
            return self.end_submission(Some(
                "The page has no submit form: is the contest open to you?",
            ));
        }
        let labels: Vec<&str> = languages.iter().map(|(_, label)| label.as_str()).collect();
        let extension = judging.wanted.extension.as_deref().unwrap_or_default();
        let last = self
            .browser
            .submits
            .picked
            .get(extension)
            .map(String::as_str);
        let order = submit::order(&labels, last, submit::suggested(extension));
        let rows: std::sync::Arc<[Candidate]> = (order.iter())
            .map(|&i| Candidate::new(labels[i], "", ""))
            .collect();
        judging.languages = languages;
        if self.editor.prompt().is_some() {
            return self.end_submission(Some(
                "The page's languages are read, but a prompt is open: run jejeje-submit again",
            ));
        }
        self.editor.set_listed(LANGUAGES_LIST, rows);
        match self.open_host_prompt(LANGUAGE_COMMAND) {
            Some(prompt) => {
                if let Some(judging) = &mut self.browser.submits.under_way {
                    judging.stage = Stage::Prompt(prompt);
                }
                self.editor.message("");
            }
            None => self.end_submission(Some("The language prompt could not open")),
        }
    }

    /// The language prompt gave `label`: the page's document is asked for in its main world, to
    /// fill the form, if the page is still the submit page.
    pub(in crate::app) fn fill_with_language(&mut self, label: &str) {
        let Some(judging) = &self.browser.submits.under_way else {
            return self.editor.message("No submit page waits for a language");
        };
        if !matches!(judging.stage, Stage::Prompt(_)) {
            return self.editor.message("No submit page waits for a language");
        }
        if !judging.languages.iter().any(|(_, known)| known == label) {
            return self
                .end_submission(Some("The page offers no such language: nothing was filled"));
        }
        let picked = language_value(judging, label);
        let Some(id) = self.still_at_submit_page() else {
            return;
        };
        let engine = self.browser.engine.borrow();
        let mut calls = Calls::new(id, None, most);
        let sent = calls.call(engine.cef.as_ref(), Request::MainDocument, Step::Document);
        drop(engine);
        if !sent {
            return self.end_submission(Some("The submit page could not be filled"));
        }
        if let Some(judging) = &mut self.browser.submits.under_way {
            judging.stage = Stage::Fill;
            judging.calls = Some(calls);
            judging.languages.retain(|(value, _)| *value == picked);
        }
    }

    /// The submit page's id, if it may still be filled, has not started another load and is
    /// still at the task's submit page; else the submit ends, saying why.
    fn still_at_submit_page(&mut self) -> Option<PageId> {
        let judging = self.browser.submits.under_way.as_ref()?;
        let Some((id, address)) = self.submission_page(judging.buffer) else {
            self.end_submission(Some("The submit page is gone: nothing was filled"));
            return None;
        };
        let loading = {
            let engine = self.browser.engine.borrow();
            (engine.pages.iter()).any(|open| open.id == Some(id) && open.loading.is_some())
        };
        if loading || !judging.page.is_at(&address) {
            self.end_submission(Some(
                "The page moved from the task's submit page: nothing was filled",
            ));
            return None;
        }
        Some(id)
    }

    /// The page's document came, as an object of its main world: the form is filled there, if
    /// the page is still the submit page, which oso checks again, not trusting the order of its
    /// events alone.
    fn document_found(&mut self, bytes: &[u8]) {
        let Some(id) = self.still_at_submit_page() else {
            return;
        };
        let Some(judging) = &mut self.browser.submits.under_way else {
            return;
        };
        if judging.calls.as_ref().map(Calls::page) != Some(id) {
            return self.end_submission(Some("The submit page could not be filled"));
        }
        let read = serde_json::from_slice::<Value>(bytes).ok();
        let object = (read.as_ref())
            .filter(|answer| answer.get("exceptionDetails").is_none())
            .and_then(|answer| answer.get("result")?.get("objectId")?.as_str())
            .filter(|object| !object.is_empty() && object.len() <= MAX_OBJECT);
        let Some(object) = object else {
            return self.end_submission(Some("The submit page could not be filled"));
        };
        let language = (judging.languages.first())
            .map(|(value, _)| value.as_str())
            .unwrap_or_default();
        let fill = JudgeFill {
            origin: &judging.page.origin,
            path: &judging.page.path,
            task: &judging.page.task,
            language,
            code: &judging.wanted.code,
            nonce: &judging.nonce,
        };
        let engine = self.browser.engine.borrow();
        let sent = (judging.calls.as_mut()).is_some_and(|calls| {
            calls.call(
                engine.cef.as_ref(),
                Request::FillOn {
                    document: object,
                    fill,
                },
                Step::Fill,
            )
        });
        drop(engine);
        if !sent {
            self.end_submission(Some("The submit page could not be filled"));
        }
    }

    /// The script filled the form, or said why not: the echo area says which.
    fn filled(&mut self, bytes: &[u8]) {
        let Some(judging) = self.browser.submits.under_way.take() else {
            return;
        };
        let read = serde_json::from_slice::<Value>(bytes).ok();
        let said = read
            .as_ref()
            .and_then(value)
            .filter(|v| carries(v, &judging.nonce));
        let flag =
            |name: &str| said.and_then(|v| v.get(name)).and_then(Value::as_bool) == Some(true);
        let label = (judging.languages.first())
            .map(|(_, label)| label.clone())
            .unwrap_or_default();
        if flag("filled") {
            log::info!(
                "jejeje: filled the submit form with {} bytes of code",
                judging.wanted.code.len()
            );
        }
        let message = if flag("filled") {
            if flag("language") {
                let extension = judging.wanted.extension.clone().unwrap_or_default();
                self.browser.submits.picked.insert(extension, label.clone());
                format!(
                    "Filled the form in {label}: check it, then press its submit button yourself"
                )
            } else {
                "Filled the code, but the page did not take the language: pick it on the page"
                    .to_owned()
            }
        } else if flag("wrongPage") {
            "The page moved from the task's submit page: nothing was filled".to_owned()
        } else if flag("tooLong") {
            "The code is too long for the page: nothing was filled".to_owned()
        } else if flag("noEditor") {
            "The page has no code editor oso knows: nothing was filled".to_owned()
        } else if flag("noForm") {
            "The page has no submit form: nothing was filled".to_owned()
        } else {
            "The submit page could not be filled".to_owned()
        };
        // The echo area only, withheld from agents: the label is the page's text.
        self.editor.echo_withheld_text(message);
        self.request_redraw();
    }

    /// A load of `page` started or ended: the submit page's first load's end has its languages
    /// read; a load while they are read or the form is filled ends the submit, as the document
    /// goes.
    pub(super) fn submit_page_loads(&mut self, page: PageId, loading: bool) {
        let Some(judging) = &mut self.browser.submits.under_way else {
            return;
        };
        let ours = {
            let engine = self.browser.engine.borrow();
            (engine.pages.iter()).any(|open| open.id == Some(page) && open.buffer == judging.buffer)
        };
        if !ours {
            return;
        }
        match (judging.stage, loading) {
            (Stage::Load { since, .. }, true) => {
                judging.stage = Stage::Load {
                    since,
                    started: true,
                };
            }
            (Stage::Load { started: true, .. }, false) => self.read_languages(),
            (Stage::Languages | Stage::Fill, true) => {
                self.end_submission(Some(
                    "The submit page loaded again before it was filled: run jejeje-submit again",
                ));
            }
            _ => {}
        }
    }

    /// After each event: a submit whose prompt closed with no answer, or whose page buffer was
    /// killed, ends. It runs after `sync_jejeje` (`events.rs`), which has already taken a
    /// prompt's answer into [`Stage::Fill`]; run before it, every pick would be dropped.
    pub(super) fn sync_submission(&mut self) {
        let Some(judging) = &self.browser.submits.under_way else {
            return;
        };
        let editor = &self.editor;
        let closed = match judging.stage {
            Stage::Prompt(id) => !editor.prompts().iter().any(|prompt| prompt.id() == id),
            _ => false,
        };
        if closed {
            self.browser.submits.under_way = None;
        } else if editor.buffer(judging.buffer).is_none() {
            self.end_submission(Some("The submit page was closed: nothing was filled"));
        }
    }

    /// Ends the submit whose page has not loaded in [`LOAD_WAIT`], or whose answer has not come
    /// in [`WAIT`].
    pub(super) fn submission_due(&mut self) {
        if self
            .submission_deadline()
            .is_some_and(|at| at <= Instant::now())
        {
            let loading = (self.browser.submits.under_way.as_ref())
                .is_some_and(|judging| matches!(judging.stage, Stage::Load { .. }));
            self.end_submission(Some(if loading {
                "The submit page did not load: nothing was filled"
            } else {
                "The submit page did not answer: nothing was filled"
            }));
        }
    }

    /// When [`App::submission_due`] has something to do.
    pub(super) fn submission_deadline(&self) -> Option<Instant> {
        let judging = self.browser.submits.under_way.as_ref()?;
        match judging.stage {
            Stage::Load { since, .. } => Some(since + LOAD_WAIT),
            _ => judging.calls.as_ref()?.deadline(WAIT),
        }
    }
}

/// Whether `open` is a page a submit may fill: the person's own, not an agent's, not lent to
/// one, not opened from withheld text, and not closing.
fn fillable(open: &super::pages::Page) -> bool {
    !open.gone && !open.closing && open.agent.is_none() && open.loan.is_none() && !open.withheld
}

/// The value of the language labelled `label` among those `judging` read.
fn language_value(judging: &Submission, label: &str) -> String {
    (judging.languages.iter())
        .find(|(_, known)| known == label)
        .map(|(value, _)| value.clone())
        .unwrap_or_default()
}

/// The languages a `languages` answer gives, as `[value, label]` pairs: at most
/// [`MAX_LANGUAGES`], each value and label at most [`MAX_LABEL`] characters and printable, the
/// first of each label only; any other shape is left out.
fn languages_of(said: &Value) -> Vec<(String, String)> {
    let Some(listed) = said.get("languages").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut seen = std::collections::HashSet::new();
    (listed.iter())
        .filter_map(|pair| {
            let [value, label] = pair.as_array()?.as_slice() else {
                return None;
            };
            let (value, label) = (value.as_str()?, label.as_str()?);
            let label = label.trim();
            let fits = |text: &str| !text.is_empty() && text.chars().count() <= MAX_LABEL;
            (fits(value) && fits(label))
                .then(|| (value.to_owned(), printable(label, 2 * MAX_LABEL)))
        })
        .filter(|(_, label)| seen.insert(label.clone()))
        .take(MAX_LANGUAGES)
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::languages_of;

    #[test]
    fn only_the_languages_shape_is_read_each_label_once_and_printable() {
        let said = json!({
            "nonce": "n",
            "languages": [
                ["5001", "C++ 20 (gcc 12.2)"],
                ["5055", "Rust (rustc 1.70.0)"],
                ["5056", "Rust (rustc 1.70.0)"],
                ["x", "Bad\u{1b}[31m label\n"],
                ["", "No value"],
                ["7", ""],
                [8, "Not a string"],
                ["9"],
                {"value": "10", "label": "An object"},
                ["11", "x".repeat(201)],
            ],
        });
        let read = languages_of(&said);
        let labels: Vec<&str> = read.iter().map(|(_, label)| label.as_str()).collect();
        assert_eq!(read[0], ("5001".to_owned(), "C++ 20 (gcc 12.2)".to_owned()));
        assert_eq!(read[1].0, "5055");
        assert_eq!(read.len(), 3, "{labels:?}");
        assert!(
            !labels[2].contains('\u{1b}') && !labels[2].contains('\n'),
            "{labels:?}"
        );
        assert!(languages_of(&json!({"nonce": "n", "noForm": true})).is_empty());
        let many: Vec<_> = (0..600)
            .map(|i| json!([i.to_string(), format!("L{i}")]))
            .collect();
        assert_eq!(languages_of(&json!({"languages": many})).len(), 500);
    }
}
