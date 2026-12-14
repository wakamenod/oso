//! What an agent does in its pages (ADR 0206, "The agent", B6b, the author's Q1 (a)): a click, a
//! field filled and its form sent, a scroll, by a node its last tree named, and a picture of
//! the page. Every act is one of `oso_browser::scripts`' fixed acts, called in an isolated
//! world of the page's main frame on the node (`DOM.resolveNode`, `Runtime.callFunctionOn`),
//! synthetic: no user activation, so that nothing the page may do only after a person's click
//! or key, as writing the clipboard, opening a window or downloading, follows an agent's act.
//! oso never sends an agent's page input events of its own (`Input.*`), which Chromium takes as
//! a person's.
//!
//! Must not depend on: CEF's own types; the browser crate writes the requests.
//!
//! - A node is named by its reference in the page's last tree, kept while the page shows the
//!   same address and has not loaded since; else the agent reads the tree again.
//! - What an agent types goes to the page only as a JSON string argument of the fixed act.
//! - Answers are read in their expected shape only, carrying the word given the act; small
//!   ones on the UI thread, at most [`MOST_SMALL`] (the frame's and the world's as `world`
//!   reads them); the picture on `oso-agent-shot`, at most
//!   [`MOST_SHOT`], given back only if its base64 is at most [`MOST_IMAGE`].
//! - One act a page at a time. Once its fixed act returned, it waits for the page to settle, and
//!   follows a load that starts meanwhile to its end (`settling`, ADR 0276); a load before
//!   then ends it.
//! - On a page the person lent (B6c), no password or payment card field is filled, and the
//!   page is guarded from the act's start until [`GUARD`] after its end.

use std::sync::mpsc::Sender;
use std::time::Instant;

use oso_browser::PageId;
use oso_browser::devtools::Request;
use oso_browser::scripts::Call as Script;
use oso_core::buffer::BufferId;
use serde_json::{Value, json};

use super::super::world::{Answered, Calls, carries, nonce, value};
use super::filling::{Fill, REFUSALS};
use super::lending::GUARD;
use super::settling::{self, Settle};
use super::{NO_PAGE, WAIT, fence};
use crate::app::App;
use crate::channel::protocol::browser::Ask;
use crate::channel::{Connection, Reply};

/// The most bytes of an answer read on the UI thread.
const MOST_SMALL: usize = 64 << 10;
/// The most bytes of a picture's answer read.
const MOST_SHOT: usize = 4 << 20;
/// The most base64 bytes of a picture given back, within the channel's line of 1 MiB.
const MOST_IMAGE: usize = 900 << 10;
/// The widest picture, in its own pixels (the author's Q2 (a)).
const WIDEST: f64 = 1280.0;
/// The longest object id taken from an answer.
const MOST_OBJECT: usize = 256;

/// What an agent asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::app) enum Act {
    Click(i64),
    Type {
        node: i64,
        text: String,
        enter: bool,
    },
    ScrollTo(i64),
    ScrollPage {
        down: bool,
    },
    Shot,
    Fill(Box<Fill>),
}

impl Act {
    /// The nodes it is done on, in order.
    fn nodes(&self) -> &[i64] {
        match self {
            Self::Click(node) | Self::Type { node, .. } | Self::ScrollTo(node) => {
                std::slice::from_ref(node)
            }
            Self::Fill(fill) => &fill.nodes,
            Self::ScrollPage { .. } | Self::Shot => &[],
        }
    }
}

/// Which of the act's own answers it awaits, once its world is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    Resolve,
    Act,
    Submit,
    Viewport,
    Capture,
    /// The wait for the page to settle (ADR 0276).
    Settle,
}

/// The most bytes of the answer to `step` read.
fn most(step: Step) -> usize {
    if step == Step::Capture {
        MOST_SHOT
    } else {
        MOST_SMALL
    }
}

/// An act on its way.
pub(in crate::app) struct Acting {
    /// The calls to the page's world.
    pub(super) calls: Calls<Step>,
    pub(super) buffer: BufferId,
    pub(super) act: Act,
    pub(super) word: String,
    /// The object of each node it is done on, in its world, once resolved.
    objects: Vec<String>,
    /// The last of its own steps sent, `None` while its world is made.
    pub(super) step: Option<Step>,
    pub(super) reply: Sender<Reply>,
    /// The clip a picture is taken at: width, height and scale.
    clip: (f64, f64, f64),
    /// The page is one the person lent (B6c).
    pub(super) lent: bool,
    /// When it was asked, the page's address then, and the number of the page's next refusal.
    pub(super) since: Instant,
    pub(super) before: String,
    pub(super) refused_from: u64,
    /// Its wait, once its fixed act has returned or a load it began has started.
    pub(super) settle: Option<Settle>,
    /// The time origin of the document its fixed act was done in, as it answered.
    pub(super) origin: Option<f64>,
    /// The read its reply carries, if its call asked one (ADR 0276, step 2).
    pub(super) read: Option<Ask>,
}

impl App {
    /// An act of `connection`'s on its page `page`, by the node `reference` its reads named,
    /// its reply carrying the read `read`.
    pub(in crate::app) fn agent_act(
        &mut self,
        connection: Connection,
        page: u64,
        (act, reference, read): (Act, Option<usize>, Option<Ask>),
        reply: Sender<Reply>,
    ) {
        match self.agent_act_start(connection, page, act, reference) {
            Ok((id, buffer, act, context)) => {
                // An act but a screenshot changes the page (ADR 0313, L4).
                if !matches!(act, Act::Shot) {
                    self.touch_page(buffer);
                }
                let lent = self.lent_buffer(id).is_some();
                let first = context.map(|_| after_world(&act));
                let before = self.agent_page_address(buffer);
                let refused_from = self.agent_refusals_noted();
                self.browser.agent.acting.push(Acting {
                    calls: Calls::new(id, context, most),
                    buffer,
                    act,
                    word: nonce(),
                    step: None,
                    reply,
                    objects: Vec::new(),
                    clip: (0.0, 0.0, 1.0),
                    lent,
                    since: Instant::now(),
                    before,
                    refused_from,
                    settle: None,
                    origin: None,
                    read,
                });
                let at = self.browser.agent.acting.len() - 1;
                match first {
                    Some(first) => self.act_send(at, first),
                    None => {
                        let engine = self.browser.engine.borrow();
                        let calls = &mut self.browser.agent.acting[at].calls;
                        let sent = calls.make_world(engine.cef.as_ref());
                        drop(engine);
                        self.act_sent(at, sent);
                    }
                }
            }
            Err(why) => {
                let _ = reply.send(Err(why.into()));
            }
        }
    }

    /// The act's start, or why it cannot be done: the page is not the connection's, not open,
    /// loading, already acted on, or the reference names no node of its last tree.
    fn agent_act_start(
        &mut self,
        connection: Connection,
        page: u64,
        act: Act,
        reference: Option<usize>,
    ) -> Result<(PageId, BufferId, Act, Option<i64>), &'static str> {
        let buffer = match self.agent_page_of(connection, page) {
            Some(buffer) => buffer,
            // A picture of a page of the person's agents may read (ADR 0293); no other act.
            None if act == Act::Shot => {
                let buffer = (self.agent_readable_of(connection, page)).ok_or(NO_PAGE)?;
                self.agent_read_unlent(connection, buffer, "browser_screenshot");
                buffer
            }
            None => return Err(self.agent_unheld(connection, page)),
        };
        let (id, address, loading) = {
            let engine = self.browser.engine.borrow();
            let page = (engine.pages.iter()).find(|page| page.buffer == buffer);
            let page = page.ok_or(NO_PAGE)?;
            let id = page
                .id
                .ok_or("the page has not opened yet: try again once it has")?;
            (id, page.address().to_owned(), page.loading.is_some())
        };
        if loading && act != Act::Shot {
            return Err("the page is loading: try again once it has loaded");
        }
        if (self.browser.agent.acting.iter()).any(|acting| acting.buffer == buffer) {
            return Err("the page is being acted on already: try again in a moment");
        }
        let act = match (act, reference) {
            (Act::Fill(mut fill), None) => {
                let named: Vec<usize> = fill.named().collect();
                for reference in named {
                    fill.nodes
                        .push(self.agent_tree_node(buffer, &address, reference)?);
                }
                Act::Fill(fill)
            }
            (act, None) => act,
            (act, Some(reference)) => {
                let node = self.agent_tree_node(buffer, &address, reference)?;
                match act {
                    Act::Click(_) => Act::Click(node),
                    Act::Type { text, enter, .. } => Act::Type { node, text, enter },
                    _ => Act::ScrollTo(node),
                }
            }
        };
        let context = (self.browser.agent.worlds.iter())
            .find(|(world, _)| *world == buffer)
            .map(|(_, context)| *context);
        Ok((id, buffer, act, context))
    }

    /// Sends the request of `step` for the act at `at`, awaiting its answer.
    pub(super) fn act_send(&mut self, at: usize, step: Step) {
        let acting = &self.browser.agent.acting[at];
        let (page, word, objects) = (
            acting.calls.page(),
            acting.word.clone(),
            acting.objects.clone(),
        );
        let (object, others) = objects
            .split_first()
            .unwrap_or((const { &String::new() }, &[]));
        let context = acting.calls.context().unwrap_or(0);
        let (act, clip) = (acting.act.clone(), acting.clip);
        let guarded = acting.lent;
        // A lent page is guarded from before the act until its end, and [`GUARD`] after.
        if guarded && matches!(step, Step::Act | Step::Submit) && act != Act::Shot {
            self.guard_lent(page, Instant::now() + WAIT + GUARD);
        }
        let call_on = |call| Request::CallOn { object, call };
        let request = match (step, &act) {
            (Step::Settle, _) => Request::Evaluate {
                context,
                call: Script::AgentSettle {
                    quiet: settling::QUIET_MS,
                    first: settling::FIRST_MS,
                    most: settling::MOST_SETTLE_MS,
                    nonce: &word,
                },
            },
            (Step::Resolve, act) => Request::ResolveNode {
                node: act.nodes().get(objects.len()).copied().unwrap_or(0),
                context,
            },
            (Step::Act, Act::Fill(fill)) => call_on(Script::AgentFillAll {
                texts: &fill.texts,
                others,
                guarded,
                click: fill.click.is_some(),
                enter: fill.enter,
                nonce: &word,
            }),
            (Step::Act, Act::Click(_)) => call_on(Script::AgentClick { nonce: &word }),
            (Step::Act, Act::Type { text, .. }) => call_on(Script::AgentFill {
                text,
                guarded,
                nonce: &word,
            }),
            (Step::Act, Act::ScrollTo(_)) => call_on(Script::AgentScroll { nonce: &word }),
            (Step::Submit, _) => call_on(Script::AgentSubmit { nonce: &word }),
            (Step::Act, Act::ScrollPage { down }) => Request::Evaluate {
                context,
                call: Script::AgentScrollPage {
                    down: *down,
                    nonce: &word,
                },
            },
            (_, Act::Shot) if step != Step::Capture => Request::Evaluate {
                context,
                call: Script::AgentViewport { nonce: &word },
            },
            (_, _) => Request::CaptureClip {
                width: clip.0,
                height: clip.1,
                scale: clip.2,
            },
        };
        let engine = self.browser.engine.borrow();
        let acting = &mut self.browser.agent.acting[at];
        acting.step = Some(step);
        let sent = acting.calls.call(engine.cef.as_ref(), request, step);
        drop(engine);
        self.act_sent(at, sent);
    }

    /// The act at `at` waits for the answer it asked, or, if it could not ask, ends; one that
    /// waits for its page to settle answers with what it knows.
    fn act_sent(&mut self, at: usize, sent: bool) {
        if sent {
            self.wake_after(WAIT);
        } else {
            self.act_unanswered(at, "the page could not be acted on");
        }
    }

    /// The act at `at` got no answer it could read: it fails, or, waiting for its page to
    /// settle, answers with what it knows.
    fn act_unanswered(&mut self, at: usize, why: &str) {
        if self.browser.agent.acting[at].settle.is_some() {
            self.settle_failed(at);
        } else {
            self.act_failed(at, why);
        }
    }

    /// The answer `id` of `page`, if an act awaits it; else gives it back.
    pub(super) fn agent_act_answered(
        &mut self,
        page: PageId,
        id: u32,
        answer: Result<Vec<u8>, String>,
    ) -> Result<(), Result<Vec<u8>, String>> {
        let found =
            (self.browser.agent.acting.iter()).position(|acting| acting.calls.awaits(page, id));
        let Some(at) = found else {
            return Err(answer);
        };
        let engine = self.browser.engine.borrow();
        let calls = &mut self.browser.agent.acting[at].calls;
        let answered = calls.answered(engine.cef.as_ref(), (page, id), answer);
        drop(engine);
        match answered {
            Answered::Not(answer) => return Err(answer),
            Answered::Making => self.wake_after(WAIT),
            Answered::Made(context) => {
                // The page's world is kept for its next act, until it loads.
                let acting = &self.browser.agent.acting[at];
                let next = match acting.settle {
                    Some(_) => Step::Settle,
                    None => after_world(&acting.act),
                };
                let buffer = acting.buffer;
                let worlds = &mut self.browser.agent.worlds;
                worlds.retain(|(world, _)| *world != buffer);
                worlds.push((buffer, context));
                self.act_send(at, next);
            }
            Answered::Own(Step::Capture, bytes) => {
                let acting = self.browser.agent.acting.remove(at);
                let fields = self.agent_act_fields(acting.buffer, "pictured");
                self.agent_logged(acting.buffer, "browser_screenshot", "");
                shot_off_thread(acting.reply, fields, bytes);
            }
            Answered::Own(step, bytes) => match serde_json::from_slice::<Value>(&bytes) {
                Ok(answer) => self.act_answered(at, step, &answer),
                Err(_) => self.act_unanswered(at, "the page could not be acted on"),
            },
            Answered::Failed => self.act_unanswered(at, "the page could not be acted on"),
        }
        Ok(())
    }

    /// The act at `at` got `answer` to `step`: its next step, or its end.
    fn act_answered(&mut self, at: usize, step: Step, answer: &Value) {
        let acting = &mut self.browser.agent.acting[at];
        let next = match step {
            Step::Resolve => answer
                .get("object")
                .and_then(|object| object.get("objectId"))
                .and_then(Value::as_str)
                .filter(|object| !object.is_empty() && object.len() <= MOST_OBJECT)
                .map(|object| {
                    acting.objects.push(object.to_owned());
                    if acting.objects.len() < acting.act.nodes().len() {
                        Step::Resolve
                    } else {
                        Step::Act
                    }
                }),
            Step::Act | Step::Submit | Step::Viewport => {
                return self.act_done(at, step, answer);
            }
            Step::Settle => return self.settle_answered(at, answer),
            Step::Capture => None,
        };
        match next {
            Some(next) => self.act_send(at, next),
            // A node the world no longer knows: the page moved on since its tree was read.
            None if step == Step::Resolve => {
                let buffer = self.browser.agent.acting[at].buffer;
                (self.browser.agent.worlds).retain(|(world, _)| *world != buffer);
                self.act_failed(at, "the node is gone: read the page's tree again");
            }
            None => self.act_failed(at, "the page could not be acted on"),
        }
    }

    /// What the fixed act at `at` answered at `step`: the act's end, a form to send, or the
    /// picture's clip.
    fn act_done(&mut self, at: usize, step: Step, answer: &Value) {
        let word = self.browser.agent.acting[at].word.clone();
        let Some(said) = value(answer).filter(|said| carries(said, &word)) else {
            return self.act_failed(at, "the page could not be acted on");
        };
        let flag = |name: &str| said.get(name).and_then(Value::as_bool) == Some(true);
        if step == Step::Viewport {
            return match clip_of(said) {
                Some(clip) => {
                    self.browser.agent.acting[at].clip = clip;
                    self.act_send(at, Step::Capture);
                }
                None => self.act_failed(at, "the page could not be pictured"),
            };
        }
        if let Some((_, why)) = REFUSALS.iter().find(|(name, _)| flag(name)) {
            return self.act_failed(at, why);
        }
        let act = self.browser.agent.acting[at].act.clone();
        if let Act::Fill(fill) = &act {
            return self.fill_done(at, fill, said);
        }
        // Never sent after a load: the world it would go to is the document's before.
        let loaded = (self.browser.agent.acting[at].settle).is_some_and(|settle| settle.loaded);
        if step == Step::Act
            && matches!(act, Act::Type { enter: true, .. })
            && flag("filled")
            && !loaded
        {
            return self.act_send(at, Step::Submit);
        }
        let done = done_of(step, &act);
        let logged = match &act {
            Act::Type { text, .. } => {
                format!("browser_type {done} ({} characters)", text.chars().count())
            }
            Act::Click(_) => "browser_click".to_owned(),
            _ => "browser_scroll".to_owned(),
        };
        let acting = &mut self.browser.agent.acting[at];
        acting.origin = settling::origin_of(said);
        let buffer = acting.buffer;
        self.agent_logged(buffer, &logged, "");
        self.act_settle(at, done);
    }

    /// What an act's answer says of the page of `buffer`, and what was `done`.
    pub(super) fn agent_act_fields(&self, buffer: BufferId, done: &str) -> Reply {
        let mut fields = self.agent_fields_of(buffer)?;
        fields["done"] = json!(done);
        Ok(fields)
    }

    /// The act at `at` ends, and its agent is told `why`.
    pub(super) fn act_failed(&mut self, at: usize, why: &str) {
        let acting = self.browser.agent.acting.remove(at);
        self.act_ended(&acting);
        let _ = acting.reply.send(Err(why.into()));
    }

    /// `acting` ended: a lent page it was done on stays guarded for [`GUARD`] more.
    pub(super) fn act_ended(&mut self, acting: &Acting) {
        let began = matches!(acting.step, Some(Step::Act | Step::Submit));
        if acting.lent && began && acting.act != Act::Shot {
            self.guard_lent(acting.calls.page(), Instant::now() + GUARD);
        }
    }

    /// Ends the acts whose answer has not come in [`WAIT`], and answers those whose wait for
    /// their page is past its time.
    pub(super) fn agent_acting_due(&mut self, now: Instant) {
        while let Some(at) = (self.browser.agent.acting.iter())
            .position(|acting| acting.calls.deadline(WAIT).is_some_and(|at| at <= now))
        {
            self.act_unanswered(at, "the page did not answer");
        }
        self.agent_settling_due(now);
    }

    /// Ends the acts of agents' pages not in `live`, and lets their worlds go. An act on a page
    /// still open was on a page whose loan ended, which it is told: a click that left the lent
    /// site waits for no more of it.
    pub(super) fn agent_acts_gone(&mut self, live: &[BufferId]) {
        (self.browser.agent.worlds).retain(|(world, _)| live.contains(world));
        while let Some(at) =
            (self.browser.agent.acting.iter()).position(|acting| !live.contains(&acting.buffer))
        {
            let buffer = self.browser.agent.acting[at].buffer;
            let open = {
                let engine = self.browser.engine.borrow();
                (engine.pages.iter()).any(|page| page.buffer == buffer && !page.gone)
            };
            let why = if open {
                "the loan of the page ended: it left the site the person lent, or they ended it"
            } else {
                "the page closed"
            };
            self.act_failed(at, why);
        }
    }
}

/// What an act did, as its reply says: its form `"submitted"` at `step`, else by its kind.
pub(super) fn done_of(step: Step, act: &Act) -> &'static str {
    match (step, act) {
        (Step::Submit, _) => "submitted",
        (_, Act::Click(_)) => "clicked",
        (_, Act::Type { .. }) => "filled",
        _ => "scrolled",
    }
}

/// The step after an act's world is known.
fn after_world(act: &Act) -> Step {
    match act {
        Act::Click(_) | Act::Type { .. } | Act::ScrollTo(_) | Act::Fill(_) => Step::Resolve,
        Act::ScrollPage { .. } => Step::Act,
        Act::Shot => Step::Viewport,
    }
}

/// The clip of a picture of the view `said` describes: its width and height in CSS pixels, and
/// the scale that makes it at most [`WIDEST`] of its own pixels wide.
fn clip_of(said: &Value) -> Option<(f64, f64, f64)> {
    let number = |name: &str| {
        said.get(name)
            .and_then(Value::as_f64)
            .filter(|n| n.is_finite() && *n > 0.0 && *n <= 100_000.0)
    };
    let (width, height, ratio) = (number("width")?, number("height")?, number("ratio")?);
    let scale = (WIDEST / (width * ratio)).min(1.0);
    Some((width, height, scale))
}

/// Reads a picture's answer, `bytes`, on a thread of its own, and replies to the agent with it
/// in `fields`, or why not.
fn shot_off_thread(reply: Sender<Reply>, fields: Reply, bytes: Vec<u8>) {
    let spawned = std::thread::Builder::new()
        .name("oso-agent-shot".into())
        .spawn(move || {
            let image = image_of(&bytes);
            let _ = reply.send(fields.and_then(|mut fields| {
                fields["image"] = json!(image?);
                fields["untrusted"] = json!(fence::UNTRUSTED);
                Ok(fields)
            }));
        });
    if let Err(error) = spawned {
        log::warn!("no thread to read an agent's picture: {error}");
    }
}

/// The base64 JPEG a `Page.captureScreenshot` answer holds, if it is that and small enough.
fn image_of(bytes: &[u8]) -> Result<String, String> {
    let unread = || "the page could not be pictured".to_owned();
    let answer: Value = serde_json::from_slice(bytes).map_err(|_| unread())?;
    let data = answer
        .get("data")
        .and_then(Value::as_str)
        .ok_or_else(unread)?;
    let base64 = |b: u8| b.is_ascii_alphanumeric() || b == b'+' || b == b'/' || b == b'=';
    if data.is_empty() || !data.bytes().all(base64) {
        return Err(unread());
    }
    if data.len() > MOST_IMAGE {
        return Err("the picture is too large to give".to_owned());
    }
    Ok(data.to_owned())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{MOST_IMAGE, clip_of, image_of};

    #[test]
    fn a_picture_is_at_most_1280_pixels_wide() {
        let clip = clip_of(&json!({"width": 1600, "height": 900, "ratio": 2})).unwrap();
        assert_eq!(clip, (1600.0, 900.0, 0.4));
        let small = clip_of(&json!({"width": 800, "height": 600, "ratio": 1})).unwrap();
        assert_eq!(small.2, 1.0);
        for crafted in [
            json!({"width": 0, "height": 600, "ratio": 1}),
            json!({"width": 800, "height": -1, "ratio": 1}),
            json!({"width": 1e9, "height": 600, "ratio": 1}),
            json!({"width": "800", "height": 600, "ratio": 1}),
        ] {
            assert_eq!(clip_of(&crafted), None, "{crafted}");
        }
    }

    #[test]
    fn only_a_small_base64_picture_is_given() {
        assert_eq!(
            image_of(br#"{"data":"/9j/AA=="}"#).as_deref(),
            Ok("/9j/AA==")
        );
        assert!(image_of(br#"{"data":"<script>"}"#).is_err());
        assert!(image_of(br#"{"data":""}"#).is_err());
        assert!(image_of(br#"{"other":"AAAA"}"#).is_err());
        let large = format!(r#"{{"data":"{}"}}"#, "A".repeat(MOST_IMAGE + 4));
        assert!(image_of(large.as_bytes()).is_err());
    }
}
