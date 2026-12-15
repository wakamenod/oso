//! A find in a page's child frames (ADR 0313, "Find in frames"): the frames in the page's own
//! process, as the main frame's `Page.getFrameTree` lists them, each searched by the same
//! script in an isolated world of its own, which draws its own marks. Each frame's element in
//! its parent is found (`DOM.getFrameOwner`) and tagged there, so that the parent's text keeps a
//! slot where the frame's matches go ([`super::order`]).
//!
//! Must not depend on: how a frame is drawn, or CEF's own types; the browser crate writes the
//! requests, and this reads their answers.
//!
//! - At most [`MOST_FRAMES`] frames, the main one counted, and [`MOST_DEPTH`] deep; a frame
//!   that fails or does not answer is left out of the find, not retried.
//! - A frame in a process of its own (a site's other than the page's) is not in the tree: it is
//!   found among the browser's frame targets by its parent's id, and reached through a session
//!   of its own ([`super::targets`]). Its world and the find's calls go through that session;
//!   its element is found, resolved and tagged through its parent's way.
//! - An answer is untrusted, as the main frame's: bounded, of the expected shape, and carrying
//!   the find's word.

use oso_browser::devtools::Request;
use oso_browser::scripts::Call;
use oso_browser::{Cef, PageId};
use serde_json::Value;

use super::super::world::{Answered, Calls, carries, value};
use super::order::{At, Counted};
use super::{MOST_ANSWER, Step};

/// The most frames searched, the main frame counted.
pub(super) const MOST_FRAMES: usize = 16;
/// How deep child frames are searched below the main frame.
pub(super) const MOST_DEPTH: usize = 3;
/// The most bytes of a frame's id kept.
const MOST_ID: usize = 128;
/// The most bytes of an element's object id kept.
const MOST_OBJECT: usize = 256;
/// The most bytes of the main frame's tree read.
pub(super) const MOST_TREE: usize = 64 << 10;

/// How a frame's calls reach it: through the page's own target, as every frame of its
/// process, or through a session of its own, for a frame of another process.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Via {
    Page,
    Session(String),
}

impl Via {
    /// The frame's session, if it has one.
    pub(super) fn session(&self) -> Option<&str> {
        match self {
            Via::Page => None,
            Via::Session(session) => Some(session),
        }
    }
}

/// Where a child frame is in being made ready for the find.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Setup {
    /// A frame of another process: a session in it is asked for.
    Attaching,
    /// Its world is being made.
    Making,
    /// Its world is made; its element is asked for.
    Owner,
    /// Its element's node, to be resolved in its parent's world once that is made.
    Node(i64),
    /// Its element is being resolved, then tagged.
    Tagging,
    /// Tagged: it is searched.
    Searched,
    /// Left out of the find.
    Failed,
}

/// One child frame searched.
pub(super) struct Frame {
    pub(super) id: String,
    /// Its parent, by its index in the find's frames, 0 being the main frame.
    pub(super) parent: usize,
    pub(super) via: Via,
    pub(super) calls: Calls<Step>,
    pub(super) setup: Setup,
}

/// One move of a find over its frames, done in order, one at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Move {
    /// Make the match `index` (from 1, 0 for none) of frame `frame` current.
    At { frame: usize, index: u64 },
    /// Step within frame `frame`, as one frame's find does.
    Step { frame: usize, backward: bool },
    /// Scroll frame `frame` so that the current match of its child frame `child` shows.
    Show { frame: usize, child: usize },
}

/// A find's child frames: the tree once read, each frame's state, what each last said, the
/// current match over them all, and the moves to it still to be made.
#[derive(Default)]
pub(super) struct Frames {
    /// The main frame's tree was asked for.
    pub(super) asked: bool,
    /// The main frame's tree was read.
    pub(super) read: bool,
    /// The main frame's id, once its tree was read.
    pub(super) main: Option<String>,
    /// The calls that list the frames of other processes, once the tree was read.
    pub(super) targets: Option<Calls<Step>>,
    /// Those frames were listed, or could not be: with the tree, the frames below are all
    /// there are.
    pub(super) listed: bool,
    pub(super) frames: Vec<Frame>,
    /// What each frame's script last said, the main frame's first, and whether each may have
    /// more matches than it counted.
    pub(super) counted: Vec<Counted>,
    pub(super) more: Vec<bool>,
    /// The current match, by where it is in [`super::order::row`], once one was made current.
    pub(super) current: Option<usize>,
    /// The match to make current once each frame has answered the string told.
    pub(super) pick: bool,
    pub(super) moves: Vec<Move>,
    /// Where the current match's top is in the view of the frame that last answered a move.
    pub(super) top: Option<i32>,
    /// What the prompt was last told over the frames.
    pub(super) shown: Option<String>,
}

impl Frames {
    /// Whether the find goes over child frames: a frame was tagged.
    pub(super) fn many(&self) -> bool {
        self.frames
            .iter()
            .any(|frame| frame.setup == Setup::Searched)
    }

    /// Whether every child frame is ready or left out, once the tree was read and the frames of
    /// other processes listed.
    pub(super) fn settled(&self) -> bool {
        self.read
            && self.listed
            && self
                .frames
                .iter()
                .all(|f| matches!(f.setup, Setup::Searched | Setup::Failed))
    }

    /// Whether a child frame's answer is awaited.
    pub(super) fn awaiting(&self) -> bool {
        self.targets.as_ref().is_some_and(Calls::awaiting)
            || self.frames.iter().any(|frame| frame.calls.awaiting())
    }

    /// The session of the frame whose index in the find's frames is `frame`, if it has one:
    /// the way to its world, and to its child frames' elements.
    pub(super) fn session_of(&self, frame: usize) -> Option<String> {
        let child = frame.checked_sub(1).and_then(|at| self.frames.get(at))?;
        child.via.session().map(str::to_owned)
    }

    /// The child frames' contexts, each with its index in the find's frames.
    pub(super) fn contexts(&self) -> impl Iterator<Item = (usize, i64)> + '_ {
        (self.frames.iter().enumerate())
            .filter(|(_, frame)| frame.setup == Setup::Searched)
            .filter_map(|(at, frame)| Some((at + 1, frame.calls.context()?)))
    }

    /// The counts each frame said, the main frame's first, a frame left out with none.
    pub(super) fn counted(&self) -> Vec<Counted> {
        let mut counted = self.counted.clone();
        counted.resize_with(self.frames.len() + 1, Counted::default);
        for (at, frame) in self.frames.iter().enumerate() {
            counted[at + 1].parent = Some(frame.parent);
            if frame.setup != Setup::Searched {
                counted[at + 1].count = 0;
                counted[at + 1].slots.clear();
            }
        }
        counted
    }

    /// What the prompt says over all the frames: which match is current, of how many, `+` when
    /// a frame may have more.
    pub(super) fn said(&self, more: bool) -> String {
        let counted = self.counted();
        let count: u64 = counted.iter().map(|c| c.count).sum();
        let more = if more { "+" } else { "" };
        match self.current {
            _ if count == 0 => format!("No match{more}"),
            Some(current) => format!("{}/{count}{more}", current + 1),
            None => format!("0/{count}{more}"),
        }
    }

    /// The frame whose index in the find's frames is `frame`, if a child one.
    fn child(&mut self, frame: usize) -> Option<&mut Frame> {
        frame.checked_sub(1).and_then(|at| self.frames.get_mut(at))
    }

    /// Sends `frame`'s `call`, in its world, awaited as `step`; `false` if it could not be sent.
    pub(super) fn call(&mut self, cef: Option<&Cef>, frame: usize, call: Call<'_>) -> bool {
        let Some(child) = self.child(frame) else {
            return false;
        };
        let Some(context) = child.calls.context() else {
            return false;
        };
        let request = Request::Evaluate { context, call };
        let session = child.via.session();
        let sent = child.calls.call_via(cef, session, request, Step::Found);
        if !sent {
            child.setup = Setup::Failed;
        }
        sent
    }
}

/// The child frames in the main frame's `Page.getFrameTree` answer, in its order, each with its
/// parent's index (0 the main frame, then each frame listed from 1): at most [`MOST_FRAMES`]
/// frames in all and [`MOST_DEPTH`] deep, each id at most [`MOST_ID`] bytes.
pub(super) fn child_frames(answer: &Value) -> Vec<(String, usize)> {
    let mut out = Vec::new();
    let Some(tree) = answer.get("frameTree") else {
        return out;
    };
    // An explicit stack: a tree, its parent's index, its depth.
    let mut stack: Vec<(&Value, usize, usize)> = children(tree).rev().map(|c| (c, 0, 1)).collect();
    while let Some((tree, parent, depth)) = stack.pop() {
        if out.len() + 1 >= MOST_FRAMES {
            break;
        }
        let id = tree
            .get("frame")
            .and_then(|f| f.get("id"))
            .and_then(Value::as_str);
        let Some(id) = id.filter(|id| !id.is_empty() && id.len() <= MOST_ID) else {
            continue;
        };
        out.push((id.to_owned(), parent));
        let index = out.len();
        if depth < MOST_DEPTH {
            stack.extend(children(tree).rev().map(|c| (c, index, depth + 1)));
        }
    }
    out
}

fn children(tree: &Value) -> impl DoubleEndedIterator<Item = &Value> {
    tree.get("childFrames")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

/// What a frame's script said, if it has the expected shape and carries `nonce`: for the order,
/// its count, its slots by the frames' indexes and the match it chose; the current match's top
/// in its view; whether it may have more; and whether its view changed.
pub(super) fn counted_of(
    answer: &Value,
    nonce: &str,
    frames: usize,
) -> Option<(Counted, Option<i32>, bool, bool)> {
    let said = value(answer).filter(|value| carries(value, nonce))?;
    let count = said.get("count")?.as_u64()?;
    let chosen = said.get("chosen")?.as_u64()?.min(count);
    let slots = said
        .get("slots")?
        .as_array()?
        .iter()
        .filter_map(|slot| {
            let slot = slot.as_array()?;
            let key = usize::try_from(slot.first()?.as_u64()?).ok()?;
            let before = slot.get(1)?.as_u64()?;
            let after = slot.get(2)?.as_bool()?;
            (key >= 1 && key <= frames).then_some((key, before, after))
        })
        .take(MOST_FRAMES)
        .collect();
    let more = said.get("more")?.as_bool()?;
    let changed = said.get("changed")?.as_bool()?;
    let top = said
        .get("top")
        .and_then(Value::as_f64)
        .filter(|top| top.is_finite());
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a finite number held in i32's bounds"
    )]
    let top = top.map(|top| top.clamp(-1e7, 1e7).round() as i32);
    Some((
        Counted {
            parent: None,
            count,
            slots,
            chosen,
        },
        top,
        more,
        changed,
    ))
}

/// The element's object id in a `DOM.resolveNode` answer.
pub(super) fn object_of(answer: &Value) -> Option<String> {
    let object = answer.get("object")?.get("objectId")?.as_str()?;
    (!object.is_empty() && object.len() <= MOST_OBJECT).then(|| object.to_owned())
}

/// The element's backend node id in a `DOM.getFrameOwner` answer.
pub(super) fn node_of(answer: &Value) -> Option<i64> {
    answer
        .get("backendNodeId")?
        .as_i64()
        .filter(|node| *node > 0)
}

/// The moves that make `to` current over the frames, from `from`: within one frame, a step
/// when it is the next or the one before there; else the match made current in its frame,
/// after none is in the frame before; then each frame above it scrolled so that it shows.
pub(super) fn moves(
    counted: &[Counted],
    from: Option<At>,
    to: At,
    backward: Option<bool>,
) -> Vec<Move> {
    let (frame, at) = to;
    let mut out = Vec::new();
    let count = counted.get(frame).map_or(0, |c| c.count);
    let stepped = match (from, backward) {
        (Some((was, before)), Some(backward)) if was == frame && count > 0 => {
            let next = if backward {
                (before + count - 1) % count
            } else {
                (before + 1) % count
            };
            (next == at).then_some(backward)
        }
        _ => None,
    };
    match stepped {
        Some(backward) => out.push(Move::Step { frame, backward }),
        None => {
            if let Some((was, _)) = from.filter(|(was, _)| *was != frame) {
                out.push(Move::At {
                    frame: was,
                    index: 0,
                });
            }
            out.push(Move::At {
                frame,
                index: at + 1,
            });
        }
    }
    let mut child = frame;
    for _ in 0..=MOST_DEPTH {
        let Some(parent) = counted.get(child).and_then(|c| c.parent) else {
            break;
        };
        out.push(Move::Show {
            frame: parent,
            child,
        });
        child = parent;
    }
    out
}

/// What [`frame_answered`] gives: a frame's script's answer, with the frame's index, when it
/// was one; else nothing more; or the answer back, if no frame awaited it.
pub(super) type FrameAnswer = Result<Option<(usize, Vec<u8>)>, Result<Vec<u8>, String>>;

/// What a child frame's answer was to, as [`Calls::answered`] said it, taken to its next step:
/// whether the find should look at what is due.
pub(super) fn frame_answered(
    frames: &mut Frames,
    cef: Option<&Cef>,
    (page, id): (PageId, u32),
    answer: Result<Vec<u8>, String>,
    nonce: &str,
) -> FrameAnswer {
    if (frames.targets.as_ref()).is_some_and(|calls| calls.awaits(page, id)) {
        super::targets::listed(frames, cef, (page, id), answer);
        return Ok(None);
    }
    let Some(at) = (frames.frames.iter()).position(|frame| frame.calls.awaits(page, id)) else {
        return Err(answer);
    };
    // The frame's element is in its parent's document, reached the parent's way.
    let parent = frames.session_of(frames.frames[at].parent);
    let parent = parent.as_deref();
    let frame = &mut frames.frames[at];
    let answered = frame.calls.answered(cef, (page, id), answer);
    let own = |bytes: &[u8]| serde_json::from_slice::<Value>(bytes).ok();
    match answered {
        Answered::Not(answer) => return Err(answer),
        Answered::Making => {}
        Answered::Made(_) => {
            let id = frame.id.clone();
            let request = Request::FrameOwner { frame: &id };
            frame.setup = if frame.calls.call_via(cef, parent, request, Step::Owner) {
                Setup::Owner
            } else {
                Setup::Failed
            };
        }
        Answered::Own(Step::Owner, bytes) => {
            frame.setup = own(&bytes)
                .as_ref()
                .and_then(node_of)
                .map_or(Setup::Failed, Setup::Node);
        }
        Answered::Own(Step::Resolve, bytes) => {
            let object = own(&bytes).as_ref().and_then(object_of);
            let key = u32::try_from(at + 1).unwrap_or(u32::MAX);
            let sent = object.is_some_and(|object| {
                let call = Call::FindTag { key, nonce };
                let request = Request::CallOn {
                    object: &object,
                    call,
                };
                frame.calls.call_via(cef, parent, request, Step::Tag)
            });
            frame.setup = if sent { Setup::Tagging } else { Setup::Failed };
        }
        Answered::Own(Step::Tag, bytes) => {
            let tagged = own(&bytes).is_some_and(|answer| {
                value(&answer).is_some_and(|value| {
                    carries(value, nonce) && value.get("tagged") == Some(&Value::Bool(true))
                })
            });
            frame.setup = if tagged {
                Setup::Searched
            } else {
                Setup::Failed
            };
        }
        Answered::Own(Step::Attach, bytes) => {
            let session = own(&bytes).as_ref().and_then(super::targets::session_of);
            let id = frame.id.clone();
            frame.setup = match session {
                Some(session) => {
                    let made = frame.calls.make_world_in(cef, &id, Some(&session));
                    // Kept even if its world cannot be asked for, so that it is ended.
                    frame.via = Via::Session(session);
                    if made { Setup::Making } else { Setup::Failed }
                }
                None => Setup::Failed,
            };
        }
        Answered::Own(Step::Found, bytes) => return Ok(Some((at + 1, bytes))),
        Answered::Own(Step::Tree | Step::Targets, _) | Answered::Failed => {
            frame.setup = Setup::Failed;
        }
    }
    Ok(None)
}

/// Resolves each child frame's element whose node came, in its parent's world once that is
/// made: the main frame's is `main`. A frame whose parent was left out is left out too.
pub(super) fn resolve_waiting(frames: &mut Frames, cef: Option<&Cef>, main: Option<i64>) {
    // Each frame's world: `None` if it was left out, else its context once made.
    let worlds: Vec<Option<Option<i64>>> = std::iter::once(Some(main))
        .chain(
            (frames.frames.iter())
                .map(|frame| (frame.setup != Setup::Failed).then(|| frame.calls.context())),
        )
        .collect();
    // Each frame's session, the way to its child frames' elements.
    let sessions: Vec<Option<String>> = (0..=frames.frames.len())
        .map(|at| frames.session_of(at))
        .collect();
    for frame in &mut frames.frames {
        let Setup::Node(node) = frame.setup else {
            continue;
        };
        let parent = sessions.get(frame.parent).cloned().flatten();
        match worlds.get(frame.parent).copied().flatten() {
            None => frame.setup = Setup::Failed,
            Some(None) => {}
            Some(Some(context)) => {
                let request = Request::ResolveNode { node, context };
                let sent = (frame.calls).call_via(cef, parent.as_deref(), request, Step::Resolve);
                frame.setup = if sent { Setup::Tagging } else { Setup::Failed };
            }
        }
    }
}

/// How many bytes of the answer to `step` are read.
pub(super) fn most(step: Step) -> usize {
    match step {
        Step::Tree => MOST_TREE,
        Step::Targets => super::targets::MOST_TARGETS,
        Step::Found | Step::Owner | Step::Resolve | Step::Tag | Step::Attach => MOST_ANSWER,
    }
}

#[cfg(test)]
mod tests;
