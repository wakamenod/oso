//! A find over a page's frames (ADR 0313, "Find in frames"), as the find's flow takes it: the
//! main frame's tree read once its world is made, each child frame made ready, the string told
//! to every frame, and the current match moved over them in document order, one call at a time.
//!
//! Must not depend on: how a frame is drawn, or CEF's own types.

use oso_browser::PageId;
use oso_browser::devtools::Request;
use oso_browser::scripts::{Call, FindStrings};
use serde_json::Value;

use super::super::super::App;
use super::super::world::Calls;
use super::frames::{self, Frame, Move, Setup, Via};
use super::{Step, order, targets};

impl App {
    /// Whether the find under way goes over child frames.
    pub(super) fn many_frames(&self) -> bool {
        (self.browser.finding.as_ref()).is_some_and(|finding| finding.frames.many())
    }

    /// Before the first string is told, the page's child frames are made ready; then, with
    /// every answer in, the next move over them: `true` while the find waits for them.
    pub(super) fn frames_wait(&mut self) -> bool {
        if self.ask_frames() {
            return true;
        }
        self.resolve_frames();
        let Some(finding) = &self.browser.finding else {
            return true;
        };
        if finding.frames.awaiting() || !finding.frames.settled() {
            return true;
        }
        let moving = finding.frames.pick || !finding.frames.moves.is_empty();
        moving && self.move_in_frames()
    }

    /// Asks for the main frame's tree, once its world is made: `true` if the find waits for it.
    pub(super) fn ask_frames(&mut self) -> bool {
        let engine = self.browser.engine.borrow();
        let Some(finding) = &mut self.browser.finding else {
            return false;
        };
        if finding.frames.asked {
            return false;
        }
        finding.frames.asked = true;
        if !finding
            .calls
            .call(engine.cef.as_ref(), Request::FrameTree, Step::Tree)
        {
            finding.frames.read = true;
            return false;
        }
        true
    }

    /// The main frame's tree came, or failed with `None`: each child frame's world is made.
    pub(super) fn frames_listed(&mut self, page: PageId, bytes: Option<&[u8]>) {
        let tree = bytes.and_then(|bytes| serde_json::from_slice::<Value>(bytes).ok());
        let listed = tree.as_ref().map(frames::child_frames).unwrap_or_default();
        let engine = self.browser.engine.borrow();
        let Some(finding) = &mut self.browser.finding else {
            return;
        };
        finding.frames.read = true;
        finding.frames.main = tree.as_ref().and_then(targets::main_of);
        for (id, parent) in listed {
            let mut calls = Calls::new(page, None, frames::most);
            let ready = if calls.make_world_in(engine.cef.as_ref(), &id, None) {
                Setup::Making
            } else {
                Setup::Failed
            };
            finding.frames.frames.push(Frame {
                id,
                parent,
                via: Via::Page,
                calls,
                setup: ready,
            });
        }
        // Then the frames of other processes, which the tree does not list.
        targets::ask(&mut finding.frames, engine.cef.as_ref(), page);
    }

    /// Resolves the child frames' elements whose parents' worlds are made.
    pub(super) fn resolve_frames(&mut self) {
        let engine = self.browser.engine.borrow();
        if let Some(finding) = &mut self.browser.finding {
            let main = finding.calls.context();
            frames::resolve_waiting(&mut finding.frames, engine.cef.as_ref(), main);
        }
    }

    /// Frame `frame`'s script answered with `bytes`: what it said is kept for the order, and
    /// once every frame has answered and every move is made, the prompt says it.
    pub(super) fn frame_found(&mut self, page: PageId, frame: usize, bytes: &[u8]) {
        let changed = {
            let Some(finding) = &mut self.browser.finding else {
                return;
            };
            let frames = &mut finding.frames;
            let said = serde_json::from_slice::<Value>(bytes)
                .ok()
                .and_then(|answer| {
                    frames::counted_of(&answer, &finding.nonce, frames.frames.len())
                });
            let Some((counted, top, more, changed)) = said else {
                if frame > 0 {
                    frames.frames[frame - 1].setup = Setup::Failed;
                }
                return;
            };
            if frames.counted.len() <= frame {
                frames.counted.resize_with(frame + 1, Default::default);
                frames.more.resize(frame + 1, false);
            }
            frames.counted[frame] = counted;
            frames.more[frame] = more;
            frames.top = top;
            changed
        };
        if changed {
            self.page_shot_changed(page);
        }
    }

    /// Tells every frame to find `strings`, none current; the first is made current once all
    /// have answered.
    pub(super) fn tell_frames(&mut self, strings: &[Box<str>], ignore_case: bool) {
        let engine = self.browser.engine.borrow();
        let cef = engine.cef.as_ref();
        let Some(finding) = &mut self.browser.finding else {
            return;
        };
        let (backward, nonce) = (finding.backward, finding.nonce.clone());
        let call = || Call::FindSet {
            strings: FindStrings(strings),
            ignore_case,
            backward,
            pick: false,
            nonce: &nonce,
        };
        let frames = &mut finding.frames;
        frames.current = None;
        frames.moves.clear();
        frames.pick = true;
        frames.shown = None;
        let children: Vec<usize> = frames.contexts().map(|(frame, _)| frame).collect();
        for frame in children {
            frames.call(cef, frame, call());
        }
        let sent = finding.calls.context().is_some_and(|context| {
            let request = Request::Evaluate {
                context,
                call: call(),
            };
            finding.calls.call(cef, request, Step::Found)
        });
        drop(engine);
        if !sent {
            self.say_in_find("The page could not be searched");
        }
    }

    /// With every frame's answer in, the next move over the frames: `true` if one went, which
    /// the find waits for; else the prompt says where the find is.
    pub(super) fn move_in_frames(&mut self) -> bool {
        if let Some(finding) = &mut self.browser.finding {
            let step = (!finding.frames.pick && finding.frames.moves.is_empty())
                .then(|| (!finding.steps.is_empty()).then(|| finding.steps.remove(0)))
                .flatten();
            plan(&mut finding.frames, finding.backward, step);
        }
        loop {
            let next = match &mut self.browser.finding {
                Some(finding) if !finding.frames.moves.is_empty() => finding.frames.moves.remove(0),
                _ => break,
            };
            if self.send_move(next) {
                return true;
            }
        }
        let Some(finding) = &self.browser.finding else {
            return false;
        };
        let said = if finding.told.as_deref() == Some("") {
            String::new()
        } else {
            finding
                .frames
                .said(finding.frames.more.iter().any(|more| *more))
        };
        // Said once: this runs after every event.
        if finding.frames.shown.as_deref() != Some(said.as_str()) {
            if let Some(finding) = &mut self.browser.finding {
                finding.frames.shown = Some(said.clone());
            }
            self.say_in_find(&said);
        }
        false
    }

    /// Sends `next`: `false` if it could not be, its frame then left out.
    fn send_move(&mut self, next: Move) -> bool {
        let engine = self.browser.engine.borrow();
        let cef = engine.cef.as_ref();
        let Some(finding) = &mut self.browser.finding else {
            return false;
        };
        let nonce = finding.nonce.clone();
        let (frame, call) = match next {
            Move::At { frame, index } => (
                frame,
                Call::FindAt {
                    index,
                    nonce: &nonce,
                },
            ),
            Move::Step { frame, backward } => (
                frame,
                Call::FindStep {
                    backward,
                    nonce: &nonce,
                },
            ),
            Move::Show { frame, child } => {
                let key = u32::try_from(child).unwrap_or(u32::MAX);
                let y = finding.frames.top.unwrap_or(0);
                (
                    frame,
                    Call::FindShow {
                        key,
                        y,
                        nonce: &nonce,
                    },
                )
            }
        };
        if frame == 0 {
            finding.calls.context().is_some_and(|context| {
                let request = Request::Evaluate { context, call };
                finding.calls.call(cef, request, Step::Found)
            })
        } else {
            finding.frames.call(cef, frame, call)
        }
    }

    /// Ends the find in each child frame, as in the main frame.
    pub(super) fn end_frames(&mut self, frames: &frames::Frames, keep: bool) {
        let engine = self.browser.engine.borrow();
        let Some(cef) = &engine.cef else {
            return;
        };
        for (at, context) in frames.contexts() {
            let frame = &frames.frames[at - 1];
            let call = Call::FindEnd { keep };
            let request = Request::Evaluate { context, call };
            let request = match frame.via.session() {
                Some(session) => {
                    let request = &request;
                    Request::InSession { session, request }
                }
                None => request,
            };
            cef.devtools(
                frame.calls.page(),
                request,
                super::super::world::MOST_UNAWAITED,
            );
        }
    }
}

/// Plans the moves to the match the find begins at, once every frame has answered the string
/// told, or with `step` the next one that way.
fn plan(frames: &mut frames::Frames, backward: bool, step: Option<bool>) {
    let counted = frames.counted();
    let row = order::row(&counted);
    let from = frames.current.filter(|at| *at < row.len());
    let to = if frames.pick {
        frames.pick = false;
        order::first(&counted, &row, backward)
    } else if let Some(back) = step {
        match from {
            Some(at) => order::next(&row, at, back),
            None => order::first(&counted, &row, back),
        }
    } else {
        return;
    };
    let Some(to) = to else {
        frames.current = None;
        return;
    };
    let stepped = step.filter(|_| from.is_some());
    frames.moves = frames::moves(&counted, from.map(|at| row[at]), row[to], stepped);
    frames.current = Some(to);
}
