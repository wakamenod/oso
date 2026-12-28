//! The agent channel's `picture` on the UI thread (ADR 0259): refused while the person is in
//! the middle of what a picture would show and the state never gives, else planned from the
//! frame's windows, the frame captured offscreen with the window's own pane list, and the rest
//! handed to the picture's thread, which replies and then wakes the UI to log the outcome.
//!
//! Must not depend on: the capture's pixels, which never reach the UI thread.

use std::sync::mpsc::Sender;
use std::time::Instant;

use crate::app::App;
use crate::app::UserEvent;
use crate::app::draw::NotCaptured;
use crate::channel::Reply;
use crate::channel::picture::{self, PictureJob};
use crate::channel::sight;

impl App {
    /// The channel's `picture`, of the window `window` alone if given: planned and submitted
    /// here, finished on a thread of its own, which replies. Refused for a session whose space
    /// is away, as it shows only the space in front.
    pub(super) fn agent_picture(
        &mut self,
        connection: crate::channel::Connection,
        window: Option<u64>,
        reply: Sender<Reply>,
    ) {
        // A picture shows only the space in front (ADR 0292).
        if let Some(why) = self.picture_away(connection) {
            let _ = reply.send(Err(why));
            return;
        }
        let asked = match window {
            Some(window) => format!("picture of window {window}"),
            None => "picture".to_owned(),
        };
        match self.start_picture(window) {
            Ok(job) => {
                let waker = self.waker.clone();
                let base64 = crate::carry::base64::base64;
                job.spawn(base64, reply, move |row| {
                    let _ = waker.send(UserEvent::AgentPicture(format!("{asked}: {row}")));
                });
            }
            Err(why) => {
                self.agent_log(&format!("{asked}: refused: {why}"));
                let _ = reply.send(Err(why));
            }
        }
    }

    /// Checks, plans and submits a picture, and takes its turn in the pace.
    fn start_picture(&mut self, window: Option<u64>) -> Result<PictureJob, String> {
        // What windows would show and the state never gives (ADR 0294's rule).
        if let Some(why) = sight::hold(&self.editor) {
            return Err(why.into());
        }
        let Some(view) = &self.view else {
            return Err("oso has no window yet".into());
        };
        let grid = view.render_state.pixel_grid();
        let surface = view.render_state.surface_size();
        let plan = picture::plan(&self.editor, grid, surface, window)?;
        self.agent.pictures.start(Instant::now())?;
        let copy = Some(plan.copy.pixels());
        let floats = (grid, self.editor.frame().cards().is_some());
        let captured = self.capture_frame_with(copy, (false, true), |panes| {
            picture::covers(panes, floats, surface)
        });
        match captured {
            Ok((capture, covers)) => Ok(PictureJob {
                capture,
                plan,
                covers,
            }),
            Err(failed) => {
                self.agent.pictures.ended();
                Err(match failed {
                    NotCaptured::NoWindow => "oso has no window yet",
                    NotCaptured::Capture(e) => picture::submit_failed(&e),
                }
                .into())
            }
        }
    }

    /// A picture ended: the next may start, and `*Agent*` says how it went.
    pub(in crate::app) fn agent_picture_ended(&mut self, row: &str) {
        self.agent.pictures.ended();
        self.agent_log(row);
    }
}

#[cfg(test)]
mod tests {
    use oso_core::buffer::{Buffer, Mode};
    use oso_core::editor::Editor;
    use oso_core::frame::{FloatPlace, FrameSize, PixelGrid};

    use crate::app::draw::{Cells, with_panes};
    use crate::channel::picture::{covers, plan};

    /// The frame the window would draw, with a buffer float open over the one window, which
    /// shows a file the agent may read: the float is covered where it is, within what is drawn.
    #[test]
    fn a_float_over_a_window_the_agent_may_read_is_covered() {
        let mut editor = Editor::with_buffer(Buffer::from_text("a.rs", "fn main() {}\n"));
        editor.set_frame_size(FrameSize {
            rows: 42,
            columns: 200,
        });
        let grid = PixelGrid::new(10.0, 20.0);
        let surface = (2100, 900);
        let before = plan(&editor, grid, surface, None).unwrap();
        let id = editor.add_internal_buffer("*Pages*", Mode::Fundamental);
        editor.set_internal_text(id, "one\ntwo\nthree");
        editor
            .open_buffer_float(id, FloatPlace::CompletionPlace { rows: 20 })
            .unwrap();
        let plan = plan(&editor, grid, surface, None).unwrap();
        assert_eq!(plan, before, "a float changes no window's area");
        let covered = with_panes(&editor, &[], &mut Cells::default(), |panes| {
            covers(panes, (grid, false), surface)
        });
        assert!(!covered.is_empty());
        let shown = plan.shown[0];
        assert!(
            covered
                .iter()
                .all(|cover| cover.intersection(shown).is_some()),
            "{covered:?} over {shown:?}"
        );
    }
}
