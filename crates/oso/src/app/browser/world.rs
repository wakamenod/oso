//! oso's calls to an isolated world of a page's main frame, where its scripts run (ADR 0206,
//! B4b, B4c, B6, "Find in a page"), which link hints, a page's text, an agent's reads and acts,
//! a find and jejeje's submit share (the submit's fill, in the page's own world, is awaited the
//! same way, ADR 0227): [`Calls`] asks for the main frame, makes the world on it and awaits one
//! answer at a time; when the person's features' calls are given up, which the event loop asks;
//! and what oso reads of the answers: the main frame's id, the value a script gave back, and
//! the word oso gives each session, which every answer must carry, so that an answer from a
//! world whose script a page wrote is not taken.
//!
//! Must not depend on: the window; it sends through `Cef::devtools`, and what each feature
//! calls and makes of its answers stays the feature's.

use std::time::{Duration, Instant};

use oso_browser::devtools::Request;
use oso_browser::{Cef, PageId};
use serde_json::Value;

use super::super::App;

/// The most bytes of the frame's or the world's answer read, on the UI thread.
const MOST_WORLD: usize = 64 << 10;

/// The most bytes copied of the answer to a message whose answer no feature awaits: a script's
/// last call, a click or a wheel's turn, which Chromium answers with `{}` or a few words, and
/// which is dropped once it comes.
pub(super) const MOST_UNAWAITED: usize = 4 << 10;

/// What a message awaited was: one of the two that make the world, or one of the feature's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step<S> {
    Frame,
    World,
    Own(S),
}

/// One feature's calls to one page, one awaited at a time: the world they run in, once made,
/// and the message awaited, what it was, and since when.
#[derive(Debug)]
pub(super) struct Calls<S> {
    page: PageId,
    context: Option<i64>,
    awaited: Option<(u32, Step<S>, Instant)>,
    /// The most bytes of the answer to each of the feature's own steps: given to CEF with the
    /// message, which refuses a longer answer before any of it is copied.
    most: fn(S) -> usize,
}

/// What an answer was to [`Calls::answered`].
#[derive(Debug)]
pub(super) enum Answered<S> {
    /// Not awaited by these calls: given back.
    Not(Result<Vec<u8>, String>),
    /// The main frame came, and the world is asked for.
    Making,
    /// The world was made, in this context: the feature's first call goes now.
    Made(i64),
    /// The answer to the feature's own step, at most as long as [`Calls::new`] was told.
    Own(S, Vec<u8>),
    /// No answer that could be read, or not of its shape, or the world could not be asked for.
    Failed,
}

impl<S: Copy> Calls<S> {
    /// Calls to `page`, in the world `context` if one was made before, whose answer to a step
    /// `S` is read only if at most `most` of it.
    pub(super) fn new(page: PageId, context: Option<i64>, most: fn(S) -> usize) -> Self {
        Self {
            page,
            context,
            awaited: None,
            most,
        }
    }

    pub(super) fn page(&self) -> PageId {
        self.page
    }

    /// The world's context, once made.
    pub(super) fn context(&self) -> Option<i64> {
        self.context
    }

    /// The id of the answer awaited, and what it is to.
    pub(super) fn awaited(&self) -> Option<(u32, Step<S>)> {
        self.awaited.map(|(id, step, _)| (id, step))
    }

    /// Whether an answer is awaited.
    pub(super) fn awaiting(&self) -> bool {
        self.awaited.is_some()
    }

    /// Whether the answer `id` of `page` is the one awaited.
    pub(super) fn awaits(&self, page: PageId, id: u32) -> bool {
        self.page == page && self.awaited.is_some_and(|(asked, _, _)| asked == id)
    }

    /// Asks for the main frame, to make the world anew; `false` if it could not be sent.
    pub(super) fn make_world(&mut self, cef: Option<&Cef>) -> bool {
        self.context = None;
        self.ask(cef, Request::FrameTree, Step::Frame)
    }

    /// Makes the world anew in the frame `frame`, a child frame, with no need of the main frame
    /// (ADR 0313, "Find in frames"): through `session`, the frame's own, for a frame of another
    /// process, else through the page; `false` if it could not be sent.
    pub(super) fn make_world_in(
        &mut self,
        cef: Option<&Cef>,
        frame: &str,
        session: Option<&str>,
    ) -> bool {
        self.context = None;
        self.ask_via(cef, session, Request::CreateWorld { frame }, Step::World)
    }

    /// Sends the feature's `request`, awaiting its answer as `step`; `false` if it could not
    /// be sent.
    pub(super) fn call(&mut self, cef: Option<&Cef>, request: Request<'_>, step: S) -> bool {
        self.ask(cef, request, Step::Own(step))
    }

    /// Sends the feature's `request` through the frame session `session` if there is one, else
    /// as [`Calls::call`] does.
    pub(super) fn call_via(
        &mut self,
        cef: Option<&Cef>,
        session: Option<&str>,
        request: Request<'_>,
        step: S,
    ) -> bool {
        self.ask_via(cef, session, request, Step::Own(step))
    }

    fn ask_via(
        &mut self,
        cef: Option<&Cef>,
        session: Option<&str>,
        request: Request<'_>,
        step: Step<S>,
    ) -> bool {
        match session {
            Some(session) => {
                let request = &request;
                self.ask(cef, Request::InSession { session, request }, step)
            }
            None => self.ask(cef, request, step),
        }
    }

    fn ask(&mut self, cef: Option<&Cef>, request: Request<'_>, step: Step<S>) -> bool {
        let most = bound(step, self.most);
        match cef.and_then(|cef| cef.devtools(self.page, request, most)) {
            Some(id) => {
                self.awaited = Some((id, step, Instant::now()));
                true
            }
            None => {
                self.awaited = None;
                false
            }
        }
    }

    /// The answer `id` of `page`: given back if not awaited; the world's steps taken here, at
    /// most [`MOST_WORLD`] bytes of each read; the feature's own given it, if at most what
    /// [`Calls::new`] was told of its step.
    pub(super) fn answered(
        &mut self,
        cef: Option<&Cef>,
        (page, id): (PageId, u32),
        answer: Result<Vec<u8>, String>,
    ) -> Answered<S> {
        if !self.awaits(page, id) {
            return Answered::Not(answer);
        }
        let Some((_, step, _)) = self.awaited.take() else {
            return Answered::Not(answer);
        };
        match judge(step, answer, self.most) {
            Judged::Frame(frame)
                if self.ask(cef, Request::CreateWorld { frame: &frame }, Step::World) =>
            {
                Answered::Making
            }
            Judged::Made(context) => {
                self.context = Some(context);
                Answered::Made(context)
            }
            Judged::Own(own, bytes) => Answered::Own(own, bytes),
            Judged::Frame(_) | Judged::Failed => Answered::Failed,
        }
    }

    /// When the answer awaited is given up, after `wait`.
    pub(super) fn deadline(&self, wait: Duration) -> Option<Instant> {
        let (_, _, since) = self.awaited?;
        Some(since + wait)
    }

    /// Gives up the answer awaited, if `wait` has passed by `now`: what it was to.
    pub(super) fn give_up(&mut self, now: Instant, wait: Duration) -> Option<Step<S>> {
        let late = self.deadline(wait).is_some_and(|at| at <= now);
        let (_, step, _) = self.awaited.take_if(|_| late)?;
        Some(step)
    }

    /// A load of the page started: the world goes with its document, so that it is not called
    /// again (the id of its context may name another's by then), and its answer is not awaited.
    pub(super) fn forget(&mut self) {
        self.context = None;
        self.awaited = None;
    }
}

impl App {
    /// Gives up the calls of hints, a page's text, a find, a field's leaving and a submit whose
    /// answer is late, a submit whose page has not loaded, and a late check of a chooser's file. An agent's reads and acts give
    /// theirs up with the agent's own due work.
    pub(in crate::app) fn page_calls_due(&mut self) {
        self.hints_due();
        self.find_due();
        self.page_text_due();
        self.leave_due();
        self.submission_due();
        self.page_files_due();
    }

    /// When [`App::page_calls_due`] has something to do.
    pub(in crate::app) fn page_calls_deadline(&self) -> Option<Instant> {
        let deadlines = [
            self.hints_deadline(),
            self.find_deadline(),
            self.page_text_deadline(),
            self.leave_deadline(),
            self.submission_deadline(),
            self.page_files_deadline(),
        ];
        deadlines.into_iter().flatten().min()
    }
}

/// What an answer to `step` says, read as [`Calls::answered`] reads it.
#[derive(Debug, PartialEq, Eq)]
enum Judged<S> {
    /// The main frame's id, to make the world on.
    Frame(String),
    Made(i64),
    Own(S, Vec<u8>),
    Failed,
}

/// The most bytes of the answer to `step`: [`MOST_WORLD`] of the frame's or the world's, and
/// of the feature's own what `most` says of it.
fn bound<S: Copy>(step: Step<S>, most: fn(S) -> usize) -> usize {
    match step {
        Step::Frame | Step::World => MOST_WORLD,
        Step::Own(own) => most(own),
    }
}

/// Reads `answer` to `step`: the frame's or the world's here, and the feature's own left
/// unread for it; past [`bound`], which CEF was given with the message, none.
fn judge<S: Copy>(
    step: Step<S>,
    answer: Result<Vec<u8>, String>,
    most: fn(S) -> usize,
) -> Judged<S> {
    let most = bound(step, most);
    let Some(bytes) = answer.ok().filter(|bytes| bytes.len() <= most) else {
        return Judged::Failed;
    };
    if let Step::Own(own) = step {
        return Judged::Own(own, bytes);
    }
    let read = serde_json::from_slice::<Value>(&bytes).ok();
    let judged = match step {
        Step::Frame => read.as_ref().and_then(main_frame).map(Judged::Frame),
        _ => read.as_ref().and_then(context_of).map(Judged::Made),
    };
    judged.unwrap_or(Judged::Failed)
}

/// The context of the world a `Page.createIsolatedWorld` answer made.
fn context_of(answer: &Value) -> Option<i64> {
    answer.get("executionContextId").and_then(Value::as_i64)
}

/// A word for one session of hints, of a page's text, of an agent's read or act, of a find or
/// of a submit that a page cannot guess: the standard library's hasher, whose keys are random for each
/// process, over the time now.
pub(super) fn nonce() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    hasher.write_u128(now.map_or(0, |since| since.as_nanos()));
    format!("{:016x}", hasher.finish())
}

/// The main frame's id in a `Page.getFrameTree` answer.
fn main_frame(answer: &Value) -> Option<String> {
    let id = answer.get("frameTree")?.get("frame")?.get("id")?.as_str()?;
    (!id.is_empty() && id.len() <= 128).then(|| id.to_owned())
}

/// The value a `Runtime.evaluate` answer gives back, unless the script threw.
pub(super) fn value(answer: &Value) -> Option<&Value> {
    if answer.get("exceptionDetails").is_some() {
        return None;
    }
    answer.get("result")?.get("value")
}

/// Whether the script's `value` carries this session's word, `nonce`.
pub(super) fn carries(value: &Value, nonce: &str) -> bool {
    value.get("nonce").and_then(Value::as_str) == Some(nonce)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{Judged, MOST_WORLD, Step, bound, carries, judge, main_frame, nonce, value};

    #[test]
    fn the_world_s_answers_are_read_here_and_the_feature_s_left_whole_within_its_bound() {
        let bytes = |value: serde_json::Value| Ok(value.to_string().into_bytes());
        let frame = json!({"frameTree": {"frame": {"id": "A1B2"}}});
        let read = |step, answer| judge::<u8>(step, answer, |own| usize::from(own) * 10);
        // The bound CEF is given with each message, which it judges before copying.
        assert_eq!(bound::<u8>(Step::Frame, |_| 0), MOST_WORLD);
        assert_eq!(bound::<u8>(Step::World, |_| 0), MOST_WORLD);
        assert_eq!(bound::<u8>(Step::Own(2), |own| usize::from(own) * 10), 20);
        assert_eq!(
            read(Step::Frame, bytes(frame)),
            Judged::Frame("A1B2".into())
        );
        let made = json!({"executionContextId": 7});
        assert_eq!(read(Step::World, bytes(made)), Judged::Made(7));
        // The other's shape, or none, is no answer.
        let frame = json!({"frameTree": {"frame": {"id": "A1B2"}}});
        assert_eq!(read(Step::World, bytes(frame)), Judged::Failed);
        assert_eq!(read(Step::Frame, Ok(b"{".to_vec())), Judged::Failed);
        assert_eq!(read(Step::Frame, Err("closed".into())), Judged::Failed);
        // At most 64 KiB of the world's, which a page's many frames may take.
        let long = format!(
            r#"{{"executionContextId": 7, "pad": "{}"}}"#,
            "x".repeat(64 << 10)
        );
        assert_eq!(read(Step::World, Ok(long.into_bytes())), Judged::Failed);
        // The feature's own, as long as it says, unread.
        assert_eq!(
            read(Step::Own(2), Ok(vec![b'x'; 20])),
            Judged::Own(2, vec![b'x'; 20])
        );
        assert_eq!(read(Step::Own(2), Ok(vec![b'x'; 21])), Judged::Failed);
    }

    #[test]
    fn only_the_expected_shapes_are_read() {
        let frame = json!({"frameTree": {"frame": {"id": "A1B2"}, "childFrames": []}});
        assert_eq!(main_frame(&frame).as_deref(), Some("A1B2"));
        assert_eq!(
            main_frame(&json!({"frameTree": {"frame": {"id": 3}}})),
            None
        );
        let threw = json!({"result": {"value": {"count": 1}}, "exceptionDetails": {}});
        assert_eq!(value(&threw), None);
        // Only an answer with the session's word is the session's.
        let word = nonce();
        assert_eq!(word.len(), 16);
        assert_ne!(word, nonce());
        assert!(carries(&json!({"nonce": word, "count": 1}), &word));
        assert!(!carries(
            &json!({"nonce": "0000000000000000", "count": 1}),
            &word
        ));
        assert!(!carries(&json!({"count": 1}), &word));
    }
}
