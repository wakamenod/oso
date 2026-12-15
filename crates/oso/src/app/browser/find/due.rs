//! When a find gives up (ADR 0206, "Find in a page"; ADR 0313, "Find in frames"): an answer
//! that has not come in [`WAIT`], of the main frame, of a child frame, or of the list of frames
//! of other processes, is given up, and what waited on it is left out or asked again.
//!
//! Must not depend on: how a frame is drawn, or CEF's own types.

use std::time::Instant;

use super::super::super::App;
use super::super::world;
use super::{Step, WAIT, frames};

impl App {
    /// Gives up on an answer that has not come in [`WAIT`]. Nothing is asked again until the
    /// prompt's text changes.
    pub(in crate::app::browser) fn find_due(&mut self) {
        let revision =
            (self.browser.finding.as_ref()).and_then(|finding| self.find_revision(finding.prompt));
        let Some(finding) = &mut self.browser.finding else {
            return;
        };
        let now = Instant::now();
        // A child frame that does not answer is left out of the find.
        let mut late = false;
        // A list of frame targets that does not come leaves their frames out.
        if (finding.frames.targets.as_mut()).is_some_and(|calls| calls.give_up(now, WAIT).is_some())
        {
            finding.frames.targets = None;
            finding.frames.listed = true;
            late = true;
        }
        // A session asked for and given up is ended if it comes.
        let mut attaches = Vec::new();
        for frame in &mut finding.frames.frames {
            let awaited = frame.calls.awaited();
            if frame.calls.give_up(now, WAIT).is_some() {
                if let Some((id, world::Step::Own(Step::Attach))) = awaited {
                    attaches.push((frame.calls.page(), id));
                }
                frame.setup = frames::Setup::Failed;
                late = true;
            }
        }
        self.attaches_late(attaches);
        let Some(finding) = &mut self.browser.finding else {
            return;
        };
        if late {
            finding.frames.moves.clear();
        }
        let Some(step) = finding.calls.give_up(now, WAIT) else {
            if late {
                self.sync_find();
            }
            return;
        };
        let dropped = (step != world::Step::Own(Step::Found)).then(|| {
            finding.world_wanted = true;
            std::mem::take(&mut finding.frames)
        });
        // The string is sent again once the text changes, even back to this.
        finding.told = None;
        finding.read_at = revision;
        finding.stalled = Some(revision);
        self.say_in_find("The page did not answer");
        if let Some(dropped) = dropped {
            self.let_frames_go(&dropped);
        }
    }

    /// When [`App::find_due`] has something to do.
    pub(in crate::app::browser) fn find_deadline(&self) -> Option<Instant> {
        let finding = self.browser.finding.as_ref()?;
        let frames = finding.frames.frames.iter();
        let deadlines = frames.filter_map(|frame| frame.calls.deadline(WAIT));
        let targets = (finding.frames.targets.as_ref()).and_then(|calls| calls.deadline(WAIT));
        deadlines
            .chain(targets)
            .chain(finding.calls.deadline(WAIT))
            .min()
    }
}
