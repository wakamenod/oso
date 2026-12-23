//! A find's frames of other processes (ADR 0313, "Find in frames"): a frame of a site other
//! than its parent's runs in a process of its own, which the main frame's tree does not list.
//! Once the tree is read, the browser's frame targets are listed (`Target.getTargets`), and each
//! whose parent frame is one of the find's frames joins it: a flat session is attached to it,
//! through which its world is made and the find's calls go. The sessions are detached once the
//! find ends or its frames are dropped, whatever ended it: one whose answer had not come by
//! then is ended once it comes ([`App::late_attach_answered`]).
//!
//! Must not depend on: how a frame is drawn, or CEF's own types; the browser crate writes the
//! requests, and this reads their answers.
//!
//! - The list holds every page's frame targets: only the ids of this page's are kept, and
//!   nothing else of the list. A frame is this page's when its parent frame is the main frame
//!   or one of the find's frames, the frames taken from the list included.
//! - At most [`MOST_FRAMES`] frames in all and [`MOST_DEPTH`] deep, as the tree's; at most
//!   [`MOST_LISTED`] targets of the list looked at, and [`MOST_TARGETS`] bytes of it read.
//! - A session's id is Chromium's, bounded and checked for its shape; a frame whose session
//!   cannot be had is left out of the find.

use oso_browser::devtools::Request;
use oso_browser::{Cef, PageId};
use serde_json::Value;

use super::super::super::App;
use super::super::world::{self, Answered, Calls, MOST_UNAWAITED};
use super::Step;
use super::frames::{Frame, Frames, MOST_DEPTH, MOST_FRAMES, Setup, Via, most};

/// The most bytes of the list of frame targets read: every page's are in it.
pub(super) const MOST_TARGETS: usize = 256 << 10;
/// The most targets of the list looked at.
const MOST_LISTED: usize = 512;
/// The most bytes of a target's or a frame's id kept.
const MOST_ID: usize = 128;
/// The most bytes of a session's id kept.
const MOST_SESSION: usize = 128;
/// The most sessions awaited to be ended as they come; past it, the oldest is no longer.
const MOST_LATE: usize = 64;

/// The main frame's id in its `Page.getFrameTree` answer, if it has one of a kept length.
pub(super) fn main_of(tree: &Value) -> Option<String> {
    let id = tree.get("frameTree")?.get("frame")?.get("id")?.as_str()?;
    (!id.is_empty() && id.len() <= MOST_ID).then(|| id.to_owned())
}

/// Lists the browser's frame targets for the find's frames, once the main frame's tree was
/// read; if that cannot be asked, there are none.
pub(super) fn ask(frames: &mut Frames, cef: Option<&Cef>, page: PageId) {
    let mut calls = Calls::new(page, None, most);
    if frames.main.is_some() && calls.call(cef, Request::FrameTargets, Step::Targets) {
        frames.targets = Some(calls);
    } else {
        frames.listed = true;
    }
}

/// The answer to the list of frame targets: each of this page's joins the find, a session in it
/// asked for; then the frames are all there are.
pub(super) fn listed(
    frames: &mut Frames,
    cef: Option<&Cef>,
    (page, id): (PageId, u32),
    answer: Result<Vec<u8>, String>,
) {
    let Some(mut calls) = frames.targets.take() else {
        return;
    };
    frames.listed = true;
    let Answered::Own(Step::Targets, bytes) = calls.answered(cef, (page, id), answer) else {
        return;
    };
    let Some(main) = frames.main.clone() else {
        return;
    };
    let Ok(list) = serde_json::from_slice::<Value>(&bytes) else {
        return;
    };
    let known: Vec<(String, usize)> = (frames.frames.iter())
        .map(|frame| (frame.id.clone(), frame.parent))
        .collect();
    for (target, parent) in frame_targets(&list, &main, &known) {
        let mut calls = Calls::new(page, None, most);
        let setup = if calls.call(cef, Request::Attach { target: &target }, Step::Attach) {
            Setup::Attaching
        } else {
            Setup::Failed
        };
        frames.frames.push(Frame {
            id: target,
            parent,
            via: Via::Page,
            calls,
            setup,
        });
    }
}

/// The frames of other processes in a `Target.getTargets` answer that are this page's, each
/// with its parent's index: 0 for the main frame `main`, then the frames `known` from 1, each
/// with its parent's index, then each taken here. A frame whose parent is not among them, or
/// that would be past [`MOST_FRAMES`] or [`MOST_DEPTH`], is not taken.
pub(super) fn frame_targets(
    list: &Value,
    main: &str,
    known: &[(String, usize)],
) -> Vec<(String, usize)> {
    let listed: Vec<(&str, &str)> = (list.get("targetInfos").and_then(Value::as_array))
        .into_iter()
        .flatten()
        .take(MOST_LISTED)
        .filter(|info| info.get("type").and_then(Value::as_str) == Some("iframe"))
        .filter_map(|info| {
            let id = info.get("targetId")?.as_str()?;
            let parent = info.get("parentFrameId")?.as_str()?;
            (!id.is_empty() && id.len() <= MOST_ID).then_some((id, parent))
        })
        .collect();
    // Every frame of the find, by its index: its id and its depth below the main frame.
    let mut frames: Vec<(String, usize)> = vec![(main.to_owned(), 0)];
    for (id, parent) in known {
        let depth = frames
            .get(*parent)
            .map_or(MOST_DEPTH, |(_, depth)| depth + 1);
        frames.push((id.clone(), depth));
    }
    let mut out = Vec::new();
    // A frame may be listed before its parent: each pass takes those whose parent is known.
    for _ in 0..MOST_DEPTH {
        let mut took = false;
        for &(id, parent) in &listed {
            if frames.len() >= MOST_FRAMES {
                return out;
            }
            if frames.iter().any(|(known, _)| known == id) {
                continue;
            }
            let Some(at) = frames.iter().position(|(known, _)| known == parent) else {
                continue;
            };
            let depth = frames[at].1 + 1;
            if depth > MOST_DEPTH {
                continue;
            }
            frames.push((id.to_owned(), depth));
            out.push((id.to_owned(), at));
            took = true;
        }
        if !took {
            break;
        }
    }
    out
}

/// The session's id in the answer to `Target.attachToTarget`, if of a kept length and only
/// of the letters and digits Chromium writes it with.
pub(in crate::app::browser) fn session_of(answer: &Value) -> Option<String> {
    let session = answer.get("sessionId")?.as_str()?;
    let shaped = !session.is_empty()
        && session.len() <= MOST_SESSION
        && session.bytes().all(|byte| byte.is_ascii_alphanumeric());
    shaped.then(|| session.to_owned())
}

/// Ends the sessions of the find's frames of other processes, unawaited: what a session asked
/// for whose answer has not come is, with its page and id.
fn detach(frames: &Frames, cef: Option<&Cef>) -> Vec<(PageId, u32)> {
    let mut late = Vec::new();
    for frame in &frames.frames {
        if let Some((id, world::Step::Own(Step::Attach))) = frame.calls.awaited() {
            late.push((frame.calls.page(), id));
        }
        let (Some(cef), Some(session)) = (cef, frame.via.session()) else {
            continue;
        };
        cef.devtools(
            frame.calls.page(),
            Request::Detach { session },
            MOST_UNAWAITED,
        );
    }
    late
}

impl App {
    /// The find's `frames` go: each session in them is ended, and each asked for and not yet
    /// come is ended once it comes.
    pub(super) fn let_frames_go(&mut self, frames: &Frames) {
        let late = detach(frames, self.browser.engine.borrow().cef.as_ref());
        let ended = (frames.frames.iter())
            .filter(|frame| frame.via.session().is_some())
            .count();
        if ended + late.len() > 0 {
            log::debug!("find: {ended} frame sessions ended, {} awaited", late.len());
        }
        self.attaches_late(late);
    }

    /// Ends each of these sessions once its answer comes, the oldest dropped past [`MOST_LATE`].
    pub(in crate::app::browser) fn attaches_late(&mut self, late: Vec<(PageId, u32)>) {
        let kept = &mut self.browser.late_attaches;
        kept.extend(late);
        let over = kept.len().saturating_sub(MOST_LATE);
        kept.drain(..over);
    }

    /// The answer `id` of `page`, if it is a session's whose find's frames went: the session is
    /// ended. Else the answer is given back.
    pub(super) fn late_attach_answered(
        &mut self,
        page: PageId,
        id: u32,
        answer: Result<Vec<u8>, String>,
    ) -> Result<(), Result<Vec<u8>, String>> {
        let kept = &mut self.browser.late_attaches;
        let Some(at) = kept.iter().position(|&late| late == (page, id)) else {
            return Err(answer);
        };
        kept.remove(at);
        let session = (answer.ok())
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .as_ref()
            .and_then(session_of);
        let engine = self.browser.engine.borrow();
        if let (Some(cef), Some(session)) = (&engine.cef, session) {
            cef.devtools(page, Request::Detach { session: &session }, MOST_UNAWAITED);
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "targets_tests.rs"]
mod tests;
