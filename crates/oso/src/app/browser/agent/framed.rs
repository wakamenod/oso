//! An agent's reading of a page's frames (ADR 0206, B6a, as amended): once the page's own
//! document is read, each frame let in (`frames`) in turn, its text in an isolated world of its
//! own and its tree; through the page for a frame of its process, through a session (`sessions`)
//! for one of another.
//!
//! Must not depend on: CEF's own types; the browser crate writes the requests.
//!
//! - A frame counts only if it still shows the document it was listed with once it was read, at a
//!   host let in: one that moved meanwhile gives nothing.
//! - The frames are begun within [`super::WAIT`] of the reading's start, while at most
//!   [`MOST_KEPT`] bytes of their answers are kept. One not read is said to be there, not read,
//!   and one at a host not let in, not lent.

use std::time::Instant;

use oso_browser::devtools::Request;
use oso_core::buffer::BufferId;
use serde_json::Value;

use super::super::super::App;
use super::super::find::session_of;
use super::WAIT;
use super::frames::{self, Frame, Hosts, Listed, MOST_FRAMES, Target};
use super::lending::lent_site;
use super::reading::{Reading, Step};
use super::shaping::{Kind, unread};
use crate::channel::Connection;

/// The most bytes of a page's frames' answers kept: past them, no other frame is read.
const MOST_KEPT: usize = 16 << 20;

/// What was read of a frame.
#[derive(Debug)]
pub(super) struct FrameRead {
    pub(super) frame: Frame,
    pub(super) text: Option<Vec<u8>>,
    pub(super) tree: Option<Vec<u8>>,
}

/// What a reading gives of a page's frames: those read, and the hosts of those that could not
/// be, each with whether it is not lent.
#[derive(Debug, Default)]
pub(super) struct Gave {
    pub(super) read: Vec<FrameRead>,
    pub(super) left: Vec<(String, bool)>,
}

/// A frame to read.
#[derive(Debug)]
enum Next {
    /// One whose document is known.
    Frame(Frame),
    /// One in a process of its own, at a host, that far down.
    Target(Target, String, usize),
}

/// Where a reading is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Stage {
    /// The page's frames are being listed.
    #[default]
    Listing,
    /// The page's own document is being read.
    Page,
    /// A session in the next frame is being made, or its frames listed.
    Opening,
    /// A frame is being read.
    Frame,
    /// The frame read is looked up again.
    Checking,
}

/// A reading's frames.
#[derive(Debug, Default)]
pub(super) struct Frames {
    pub(super) stage: Stage,
    pub(super) hosts: Hosts,
    /// The frames of the page's own process, until its own document is read.
    listed: Option<Listed>,
    targets: Vec<Target>,
    /// Those not begun, the next last, and the one being opened.
    waiting: Vec<Next>,
    opening: Option<(Target, String, usize)>,
    /// The sessions of the targets opened.
    sessions: Vec<(String, String)>,
    /// How many were begun.
    begun: usize,
    gave: Gave,
    since: Option<Instant>,
}

impl Frames {
    /// The frame being read, if it is a child one.
    pub(super) fn current(&mut self) -> Option<&mut FrameRead> {
        (self.stage == Stage::Frame)
            .then(|| self.gave.read.last_mut())
            .flatten()
    }

    /// The session the frame at hand is reached through, if it has one.
    pub(super) fn session(&self) -> Option<String> {
        let target = match self.stage {
            Stage::Listing | Stage::Page => return None,
            Stage::Opening => &self.opening.as_ref()?.0.id,
            Stage::Frame | Stage::Checking => self.gave.read.last()?.frame.target.as_ref()?,
        };
        (self.sessions.iter())
            .find(|(held, _)| held == target)
            .map(|(_, session)| session.clone())
    }

    /// Whether it still uses `session`.
    pub(super) fn holds(&self, session: &str) -> bool {
        self.sessions.iter().any(|(_, held)| held == session)
    }

    /// Whether the page's own document was read, so that what is left is its frames.
    pub(super) fn past_page(&self) -> bool {
        !matches!(self.stage, Stage::Listing | Stage::Page)
    }

    /// What the frames gave, for the reading's thread.
    pub(super) fn taken(self) -> Gave {
        self.gave
    }

    fn leave(&mut self, host: String, unlent: bool) {
        if !self.gave.left.contains(&(host.clone(), unlent)) {
            self.gave.left.push((host, unlent));
        }
    }

    /// The frames of one process, `listed`, wait to be read, but for the first if it is the
    /// page's own, and those of other processes right below each.
    fn queue(&mut self, listed: Listed, first_too: bool) {
        for host in listed.kept_out {
            self.leave(host, true);
        }
        let mut next = Vec::new();
        for (at, frame) in listed.frames.into_iter().enumerate() {
            let mut kept_out = Vec::new();
            let mut found = Vec::new();
            for (target, host) in frames::below(&self.targets, &frame) {
                if self.hosts.let_in(&host) {
                    found.push(Next::Target(target.clone(), host, frame.depth + 1));
                } else {
                    kept_out.push(host);
                }
            }
            for host in kept_out {
                self.leave(host, true);
            }
            if at > 0 || first_too {
                next.push(Next::Frame(frame));
            }
            next.append(&mut found);
        }
        self.waiting.extend(next.into_iter().rev());
    }

    /// The next frame to read, if there is one and time and room for it by `now`; the rest are
    /// left out else.
    fn next(&mut self, now: Instant) -> Option<Next> {
        let kept: usize = (self.gave.read.iter())
            .flat_map(|read| [&read.text, &read.tree])
            .flatten()
            .map(Vec::len)
            .sum();
        let late = self.since.is_none_or(|since| now >= since + WAIT);
        if late || kept > MOST_KEPT || self.begun >= MOST_FRAMES {
            while let Some(next) = self.waiting.pop() {
                match next {
                    Next::Frame(frame) => self.leave(frame.host, false),
                    Next::Target(_, host, _) => self.leave(host, false),
                }
            }
        }
        let next = self.waiting.pop()?;
        self.begun += 1;
        Some(next)
    }
}

impl App {
    /// The reading of the page of `buffer` lists the page's frames, before it reads: those at
    /// `hosts` are read.
    pub(super) fn agent_frames_ask(&mut self, buffer: BufferId, hosts: Hosts) {
        if let Some(reading) = self.agent_reading(buffer) {
            reading.frames.since = Some(Instant::now());
            reading.frames.hosts = hosts;
        }
        self.agent_ask(buffer, Some((Request::FrameTree, Step::Frames)));
    }

    /// `bytes` answers the reading of the page of `buffer` at `step`, one of its frames' own.
    pub(super) fn agent_frames_answered(&mut self, buffer: BufferId, step: Step, bytes: &[u8]) {
        let Ok(answer) = serde_json::from_slice::<Value>(bytes) else {
            return self.agent_read_unanswered(buffer);
        };
        let Some(reading) = self.agent_reading(buffer) else {
            return;
        };
        let frames = &mut reading.frames;
        match (step, frames.stage) {
            (Step::Frames, Stage::Listing) => {
                let site = lent_site(&reading.address).unwrap_or_default();
                let listed = frames::listed(&answer, (&site, 0), None, &frames.hosts);
                // The list must be of the document the reading is of.
                if (listed.frames.first()).is_some_and(|main| main.host == site) {
                    // Queued once the frames of other processes are listed.
                    frames.listed = Some(listed);
                    return self.agent_ask(buffer, Some((Request::FrameTargets, Step::Targets)));
                }
                self.agent_document_ask(buffer);
            }
            (Step::Targets, Stage::Listing) => {
                frames.targets = frames::targets(&answer);
                self.agent_document_ask(buffer);
            }
            (Step::Attach, Stage::Opening) => {
                let Some((session, (target, ..))) =
                    session_of(&answer).zip(frames.opening.as_ref())
                else {
                    return self.agent_read_unanswered(buffer);
                };
                frames.sessions.push((target.id.clone(), session));
                self.agent_ask(buffer, Some((Request::FrameTree, Step::Frames)));
            }
            (Step::Frames, Stage::Opening) => {
                let Some((target, host, depth)) = frames.opening.take() else {
                    return;
                };
                let id = Some(target.id.as_str());
                let listed = frames::listed(&answer, (&host, depth), id, &frames.hosts);
                frames.queue(listed, true);
                // Its own first frame was counted as it was opened.
                frames.begun = frames.begun.saturating_sub(1);
                self.agent_frame_next(buffer);
            }
            (Step::Frames, Stage::Checking) => {
                let kept = frames.gave.read.last().is_some_and(|read| {
                    let from = (read.frame.host.as_str(), 0);
                    let target = read.frame.target.as_deref();
                    same_document(&answer, from, target, &frames.hosts, &read.frame)
                });
                if !kept && let Some(moved) = frames.gave.read.pop() {
                    frames.leave(moved.frame.host, false);
                }
                self.agent_frame_next(buffer);
            }
            _ => self.agent_read_unanswered(buffer),
        }
    }

    /// The page's own document of the reading of the page of `buffer` was read, or the frame at
    /// hand: the frame is looked up again, or the next begun.
    pub(super) fn agent_document_read_on(&mut self, buffer: BufferId) {
        let Some(reading) = self.agent_reading(buffer) else {
            return;
        };
        if reading.frames.stage == Stage::Frame {
            reading.frames.stage = Stage::Checking;
            return self.agent_ask(buffer, Some((Request::FrameTree, Step::Frames)));
        }
        if let Some(listed) = reading.frames.listed.take() {
            reading.frames.queue(listed, false);
        }
        self.agent_frame_next(buffer);
    }

    /// The frame at hand of the reading of the page of `buffer` could not be read: left out.
    pub(super) fn agent_frame_failed(&mut self, buffer: BufferId) {
        if let Some(reading) = self.agent_reading(buffer) {
            let frames = &mut reading.frames;
            let host = match frames.stage {
                Stage::Opening => frames.opening.take().map(|(_, host, _)| host),
                _ => frames.gave.read.pop().map(|read| read.frame.host),
            };
            if let Some(host) = host {
                frames.leave(host, false);
            }
        }
        self.agent_frame_next(buffer);
    }

    /// The reading of the page of `buffer` reads its next frame, or with none left, what was
    /// read is shaped.
    fn agent_frame_next(&mut self, buffer: BufferId) {
        let Some(reading) = self.agent_reading(buffer) else {
            return;
        };
        let kind = Kind::of(&reading.ask.what);
        let frame = match reading.frames.next(Instant::now()) {
            None => return self.agent_read_shape(buffer),
            Some(Next::Target(target, host, depth)) => {
                let id = target.id.clone();
                reading.frames.stage = Stage::Opening;
                reading.frames.opening = Some((target, host, depth));
                let request = Request::Attach { target: &id };
                self.agent_ask(buffer, Some((request, Step::Attach)));
                let asked = (self.agent_reading(buffer))
                    .and_then(|reading| Some((reading.calls.page(), reading.calls.awaited()?.0)));
                self.agent_session_asked(asked);
                return;
            }
            Some(Next::Frame(frame)) => frame,
        };
        let id = frame.id.clone();
        reading.frames.stage = Stage::Frame;
        reading.frames.gave.read.push(FrameRead {
            frame,
            text: None,
            tree: None,
        });
        if kind == Kind::Tree {
            let request = Request::AxTree { frame: Some(&id) };
            return self.agent_ask(buffer, Some((request, Step::Tree)));
        }
        let session = reading.frames.session();
        let engine = self.browser.engine.borrow();
        let sent = (self.browser.agent.reading.iter_mut())
            .find(|reading| reading.buffer == buffer)
            .is_some_and(|reading| {
                let cef = engine.cef.as_ref();
                reading.calls.make_world_in(cef, &id, session.as_deref())
            });
        drop(engine);
        if sent {
            self.wake_after(WAIT);
        } else {
            self.agent_read_unanswered(buffer);
        }
    }

    /// The agent that holds the page of `buffer`: its own, or lent to it.
    pub(super) fn agent_holder(&self, buffer: BufferId) -> Option<Connection> {
        let engine = self.browser.engine.borrow();
        let page = (engine.pages.iter()).find(|page| page.buffer == buffer)?;
        page.agent
            .or_else(|| page.loan.as_ref().map(|loan| loan.connection))
    }

    /// The loan of the page of `buffer` ended: the readings of the agent it was lent to end, also
    /// if every agent may still read the page unlent (ADR 0293), which gives fewer frames.
    pub(super) fn loan_reads_gone(&mut self, buffer: BufferId) {
        let (ended, going): (Vec<Reading>, Vec<Reading>) =
            std::mem::take(&mut self.browser.agent.reading)
                .into_iter()
                .partition(|reading| reading.buffer == buffer && reading.held.is_some());
        self.browser.agent.reading = going;
        for reading in ended {
            unread(reading.reply, reading.inside, "the loan of the page ended");
        }
    }

    /// The reading of the page of `buffer`, if one runs.
    fn agent_reading(&mut self, buffer: BufferId) -> Option<&mut Reading> {
        (self.browser.agent.reading.iter_mut()).find(|reading| reading.buffer == buffer)
    }
}

/// Whether the frames of `answer`, a `Page.getFrameTree` answer in the process of `target`, whose
/// first is below a document of `from`, still have `frame`, at the same document, let in.
pub(super) fn same_document(
    answer: &Value,
    from: (&str, usize),
    target: Option<&str>,
    hosts: &Hosts,
    frame: &Frame,
) -> bool {
    (frames::listed(answer, from, target, hosts).frames.iter())
        .any(|now| now.id == frame.id && now.loader == frame.loader && now.host == frame.host)
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use serde_json::{Value, json};

    use super::super::frames::{Hosts, listed, targets};
    use super::{Frames, Next, same_document};

    fn page(loader: &str, host: &str) -> Value {
        json!({ "frameTree": {
            "frame": { "id": "main", "loaderId": "m", "url": "https://a.test/" },
            "childFrames": [{ "frame": {
                "id": "in", "loaderId": loader, "url": format!("https://{host}/x"),
            }}],
        }})
    }

    #[test]
    fn frames_of_other_processes_are_read_only_at_the_hosts_let_in() {
        let mut frames = Frames {
            hosts: Hosts::Only(vec!["a.test".into(), "doc.test".into()]),
            targets: targets(&json!({ "targetInfos": [
                {"type": "iframe", "targetId": "doc", "parentFrameId": "main", "url": "https://doc.test/"},
                {"type": "iframe", "targetId": "ads", "parentFrameId": "main", "url": "https://ads.test/"},
            ]})),
            since: Some(Instant::now()),
            ..Frames::default()
        };
        let list = listed(&page("x", "a.test"), ("a.test", 0), None, &frames.hosts);
        frames.queue(list, false);
        let now = Instant::now();
        let Some(Next::Target(target, host, depth)) = frames.next(now) else {
            panic!("the other site's frame comes first");
        };
        assert_eq!((target.id.as_str(), host.as_str()), ("doc", "doc.test"));
        assert_eq!(depth, 1);
        assert!(matches!(frames.next(now), Some(Next::Frame(frame)) if frame.id == "in"));
        assert!(frames.next(now).is_none());
        assert_eq!(frames.taken().left, [("ads.test".to_owned(), true)]);
    }

    #[test]
    fn a_frame_that_moved_is_not_the_one_read() {
        let hosts = Hosts::Only(vec!["a.test".into(), "b.test".into()]);
        let read = listed(&page("x", "a.test"), ("a.test", 0), None, &hosts).frames[1].clone();
        let same =
            |now: &Value, hosts: &Hosts| same_document(now, ("a.test", 0), None, hosts, &read);
        assert!(same(&page("x", "a.test"), &hosts));
        assert!(!same(&page("y", "a.test"), &hosts), "another document");
        assert!(!same(&page("x", "b.test"), &hosts), "another host");
        assert!(!same(&page("x", "a.test"), &Hosts::None), "no longer lent");
        assert!(!same(&json!({}), &hosts));
    }
}
