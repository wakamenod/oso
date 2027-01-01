//! Link hints (ADR 0206, "Browsing", B4b): `f` labels the links and fields of the selected page
//! in view, `F` its links to web pages, and typing a label follows the one it names: a click at
//! its middle, a field focused, or, for `F`, its address opened in a new page in the other
//! window. The labels are drawn by `oso_browser::scripts`' script in an isolated world of the
//! page's main frame, which the page's scripts cannot reach; oso asks for the frame, makes the
//! world, then calls the script, over the DevTools protocol.
//!
//! Must not depend on: how a frame is drawn, or CEF's own types; the browser crate writes the
//! requests, and this reads their answers.
//!
//! - While hints are up, the dispatcher reads every key with their keymap and the page does not
//!   have the keyboard. One call of the script is awaited at a time; letters typed meanwhile
//!   wait for it.
//! - An answer is untrusted: at most [`MOST_ANSWER`] bytes are read, and only the expected
//!   shape, carrying the session's word, which only oso's world was given. A click's place is
//!   the script's, which reads the element's box again just before, and gives up if the page
//!   moved it since it was labelled; the labels go only after the click, which goes only to the
//!   document labelled. `F`'s address opens only if a page may open it.
//! - Hints end on an answer, a key they do not take, `C-g`, a load of the page that starts
//!   after them, the page leaving the selected window, or an answer not come in [`WAIT`], which
//!   the loop wakes for.

use std::time::{Duration, Instant};

use oso_browser::PageId;
use oso_browser::devtools::Request;
use oso_browser::scripts::Call;
use oso_core::buffer::BufferId;
use oso_core::editor::BrowserRequest;
use serde_json::Value;

use super::super::App;
use super::world::{Answered, Calls, MOST_UNAWAITED, carries, nonce, value};

/// The letters labels are made of, as Vimium's (the author's choice, 2026-12-01).
pub(super) const ALPHABET: &str = "sadfjklewcmpgh";
/// The longest an answer is waited for.
const WAIT: Duration = Duration::from_secs(3);
/// The most bytes of an answer read.
const MOST_ANSWER: usize = 64 << 10;
/// The most letters typed at the labels kept.
const MOST_TYPED: usize = 8;

/// Hints that are up, or on their way.
pub(super) struct Hinting {
    buffer: BufferId,
    new_page: bool,
    /// The calls to the page's world.
    calls: Calls<Step>,
    typed: String,
    /// What is typed changed since the script was last told.
    untold: bool,
    /// oso's word for this session, which every answer of the script must carry.
    nonce: String,
    /// The address the page showed when the hints started: a click goes only to it.
    address: String,
}

/// What a call of the script was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Show,
    Type,
}

/// What the script said of what was typed.
#[derive(Debug, PartialEq)]
enum Typed {
    More(u64),
    None,
    Moved,
    Focus,
    Click(f64, f64),
    Open(String),
}

impl App {
    /// What the hints' commands asked.
    pub(super) fn hint_request(&mut self, request: BrowserRequest) {
        match request {
            BrowserRequest::Hints { page, new_page } => self.start_hints(page, new_page),
            BrowserRequest::HintKey(key) => {
                if let Some(hinting) = &mut self.browser.hinting
                    && hinting.typed.len() < MOST_TYPED
                {
                    hinting.typed.push(key.to_ascii_lowercase());
                    hinting.untold = true;
                }
                self.tell_typed();
            }
            BrowserRequest::HintBack => {
                if let Some(hinting) = &mut self.browser.hinting {
                    hinting.untold |= hinting.typed.pop().is_some();
                }
                self.tell_typed();
            }
            BrowserRequest::HintCancel => self.end_hints(None),
            _ => {}
        }
    }

    /// Asks the page of `buffer` for its main frame, to label it in a world of oso's.
    fn start_hints(&mut self, buffer: BufferId, new_page: bool) {
        self.end_hints(None);
        let (window, _) = self.editor.current();
        let window = window.id();
        let page = {
            let engine = self.browser.engine.borrow();
            (engine.pages.iter())
                .find(|page| page.buffer == buffer && !page.gone && !page.closing)
                .filter(|page| page.covers(window))
                .and_then(|page| Some((page.id?, page.address().to_owned())))
        };
        let Some((page, address)) = page else {
            return self.editor.echo("The page is not open");
        };
        self.browser.hinting = Some(Hinting {
            buffer,
            new_page,
            calls: Calls::new(page, None, |_| MOST_ANSWER),
            typed: String::new(),
            untold: false,
            nonce: nonce(),
            address,
        });
        self.dispatcher.set_page_hints(true);
        self.editor.set_reads_letters(true);
        let engine = self.browser.engine.borrow();
        let sent = (self.browser.hinting.as_mut())
            .is_some_and(|hinting| hinting.calls.make_world(engine.cef.as_ref()));
        drop(engine);
        if !sent {
            self.end_hints(Some("The page could not be labelled"));
        }
    }

    /// Calls the script with `call`, awaiting its answer as `step`; ends the hints if it cannot
    /// be sent.
    fn ask_hints(&mut self, call: Call<'_>, step: Step) {
        let engine = self.browser.engine.borrow();
        let sent = (self.browser.hinting.as_mut()).is_some_and(|hinting| {
            hinting.calls.context().is_some_and(|context| {
                let request = Request::Evaluate { context, call };
                hinting.calls.call(engine.cef.as_ref(), request, step)
            })
        });
        drop(engine);
        if !sent {
            self.end_hints(Some("The page could not be labelled"));
        }
    }

    /// Tells the script what is typed, unless it has been told or an answer is awaited.
    fn tell_typed(&mut self) {
        let Some(hinting) = &mut self.browser.hinting else {
            return;
        };
        let ready = hinting.calls.context().is_some() && !hinting.calls.awaiting();
        if !ready || !hinting.untold {
            return;
        }
        hinting.untold = false;
        let typed = hinting.typed.clone();
        // What is typed, so a toast shows it in the keys tell (ADR 0323, Q4).
        self.editor
            .echo_as_tell(format!("Hint: {}", typed.to_ascii_uppercase()));
        self.ask_hints(Call::HintsType(&typed), Step::Type);
    }

    /// The answer `id` of `page`, if the hints await it; else gives it back.
    pub(super) fn hint_answered(
        &mut self,
        page: PageId,
        id: u32,
        answer: Result<Vec<u8>, String>,
    ) -> Result<(), Result<Vec<u8>, String>> {
        let Some(hinting) = &mut self.browser.hinting else {
            return Err(answer);
        };
        let engine = self.browser.engine.borrow();
        let answered = (hinting.calls).answered(engine.cef.as_ref(), (page, id), answer);
        drop(engine);
        let own = |bytes: &[u8]| serde_json::from_slice::<Value>(bytes).ok();
        match answered {
            Answered::Not(answer) => return Err(answer),
            Answered::Making => {}
            Answered::Made(_) => self.world_made(),
            Answered::Own(Step::Show, bytes) if let Some(answer) = own(&bytes) => {
                self.hints_shown(&answer);
            }
            Answered::Own(Step::Type, bytes) if let Some(answer) = own(&bytes) => {
                self.hints_typed(&answer);
            }
            Answered::Own(..) | Answered::Failed => {
                self.end_hints(Some("The page could not be labelled"));
            }
        }
        Ok(())
    }

    /// The world is made: the script labels the page in it.
    fn world_made(&mut self) {
        let Some(hinting) = &self.browser.hinting else {
            return;
        };
        let links_only = hinting.new_page;
        let nonce = hinting.nonce.clone();
        let call = Call::HintsShow {
            alphabet: ALPHABET,
            links_only,
            nonce: &nonce,
        };
        self.ask_hints(call, Step::Show);
    }

    /// The script's value in `answer`, if it carries this session's word.
    fn hint_value<'a>(&self, answer: &'a Value) -> Option<&'a Value> {
        let nonce = &self.browser.hinting.as_ref()?.nonce;
        value(answer).filter(|value| carries(value, nonce))
    }

    /// The script labelled the page.
    fn hints_shown(&mut self, answer: &Value) {
        let count = self
            .hint_value(answer)
            .and_then(|value| value.get("count")?.as_u64());
        match count {
            None => self.end_hints(Some("The page could not be labelled")),
            Some(0) => {
                let links_only = self.browser.hinting.as_ref().is_some_and(|h| h.new_page);
                self.end_hints(Some(if links_only {
                    "No links to web pages in view"
                } else {
                    "No links in view"
                }));
            }
            Some(_) => {
                self.editor.echo_as_tell("Hint: type a label (C-g quits)");
                self.tell_typed();
            }
        }
    }

    /// The script said what is left of what was typed.
    fn hints_typed(&mut self, answer: &Value) {
        let typed = self
            .browser
            .hinting
            .as_ref()
            .map(|h| h.typed.to_ascii_uppercase());
        match self.hint_value(answer).and_then(typed_answer) {
            Some(Typed::More(_)) => self.tell_typed(),
            Some(Typed::None) => {
                let typed = typed.unwrap_or_default();
                self.end_hints(Some(&format!("No hint starts with {typed}")));
            }
            Some(Typed::Moved) => self.end_hints(Some("The page moved the link")),
            Some(Typed::Focus) => self.end_hints(None),
            Some(Typed::Click(x, y)) => {
                // Only to the document that was labelled: not while it loads, nor once it shows
                // another address. The labels go only after the click.
                let still = self.browser.hinting.as_ref().and_then(|hinting| {
                    let engine = self.browser.engine.borrow();
                    let id = hinting.calls.page();
                    let page = (engine.pages.iter()).find(|page| page.id == Some(id))?;
                    let same = page.loading.is_none() && page.address() == hinting.address;
                    same.then_some(id)
                });
                match still {
                    Some(page) => {
                        let engine = self.browser.engine.borrow();
                        if let Some(cef) = &engine.cef {
                            cef.devtools(page, Request::Click { x, y }, MOST_UNAWAITED);
                        }
                    }
                    None => self.editor.echo("The page changed: nothing was clicked"),
                }
                self.end_hints(None);
            }
            Some(Typed::Open(address)) => {
                self.end_hints(None);
                self.open_page_in_other_window(address);
            }
            None => self.end_hints(Some("The page could not be labelled")),
        }
    }

    /// Takes the labels away, if hints are up, saying `why` if given.
    pub(super) fn end_hints(&mut self, why: Option<&str>) {
        let Some(hinting) = self.browser.hinting.take() else {
            return;
        };
        self.dispatcher.set_page_hints(false);
        self.editor.set_reads_letters(false);
        if let Some(context) = hinting.calls.context() {
            let engine = self.browser.engine.borrow();
            if let Some(cef) = &engine.cef {
                let call = Call::HintsCancel;
                cef.devtools(
                    hinting.calls.page(),
                    Request::Evaluate { context, call },
                    MOST_UNAWAITED,
                );
            }
        }
        match why {
            Some(why) => self.editor.echo(why),
            None => self.editor.echo(""),
        }
        self.request_redraw();
    }

    /// After each event: hints end if their page closes or leaves the selected window. The
    /// dispatcher reads keys with their keymap only while they are up.
    pub(super) fn sync_hints(&mut self) {
        let Some(hinting) = &self.browser.hinting else {
            // Whatever ended them, the dispatcher's keys follow.
            self.dispatcher.set_page_hints(false);
            return;
        };
        let (window, _) = self.editor.current();
        let window = window.id();
        let kept = {
            let engine = self.browser.engine.borrow();
            (engine.pages.iter()).any(|page| {
                page.buffer == hinting.buffer
                    && page.id == Some(hinting.calls.page())
                    && !page.closing
                    && page.covers(window)
            })
        };
        if kept {
            // A device's hints may have ended since.
            self.editor.set_reads_letters(true);
        } else {
            self.end_hints(None);
        }
    }

    /// A load of `page` started: hints on it end, as its document goes. Its world goes with it,
    /// so the script is not called again: the id of its context may name another's by then.
    pub(super) fn hints_page_loads(&mut self, page: PageId) {
        if let Some(hinting) = &mut self.browser.hinting
            && hinting.calls.page() == page
        {
            hinting.calls.forget();
            self.end_hints(None);
        }
    }

    /// Ends the hints whose answer has not come in [`WAIT`].
    pub(super) fn hints_due(&mut self) {
        if self.hints_deadline().is_some_and(|at| at <= Instant::now()) {
            self.end_hints(Some("The page did not answer"));
        }
    }

    /// When [`App::hints_due`] has something to do.
    pub(super) fn hints_deadline(&self) -> Option<Instant> {
        self.browser.hinting.as_ref()?.calls.deadline(WAIT)
    }
}

/// What the script's `type` said, if it is one of its shapes.
fn typed_answer(value: &Value) -> Option<Typed> {
    let flag = |name: &str| value.get(name).and_then(Value::as_bool) == Some(true);
    if let Some(more) = value.get("more").and_then(Value::as_u64) {
        return Some(Typed::More(more));
    }
    if flag("none") {
        return Some(Typed::None);
    }
    if flag("moved") {
        return Some(Typed::Moved);
    }
    if flag("focus") {
        return Some(Typed::Focus);
    }
    if flag("click") {
        let x = value.get("x")?.as_f64()?;
        let y = value.get("y")?.as_f64()?;
        return (x.is_finite() && y.is_finite()).then_some(Typed::Click(x, y));
    }
    value
        .get("open")?
        .as_str()
        .map(|open| Typed::Open(open.to_owned()))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{Typed, typed_answer};
    use crate::app::browser::world::value;

    #[test]
    fn only_the_expected_shapes_are_read() {
        let answered = |inner| json!({"result": {"type": "object", "value": inner}});
        let read = |inner| value(&answered(inner)).and_then(typed_answer);
        assert_eq!(read(json!({"more": 3})), Some(Typed::More(3)));
        assert_eq!(read(json!({"none": true})), Some(Typed::None));
        assert_eq!(read(json!({"moved": true})), Some(Typed::Moved));
        assert_eq!(read(json!({"focus": true})), Some(Typed::Focus));
        assert_eq!(
            read(json!({"click": true, "x": 1.5, "y": 2})),
            Some(Typed::Click(1.5, 2.0))
        );
        assert_eq!(
            read(json!({"open": "https://example.com/"})),
            Some(Typed::Open("https://example.com/".into()))
        );
        assert_eq!(read(json!({"click": true, "x": "1", "y": 2})), None);
        assert_eq!(read(json!({"other": 1})), None);
    }
}
