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

/// What decides whether a picture may be taken now.
#[derive(Debug, Clone, Copy, Default)]
struct Now {
    /// A window shows a buffer that may hold secrets, or a key or a preedit is withheld around
    /// one, as the dev screenshot refuses.
    secret: bool,
    /// A prompt is open: its typed text shows in previews and matches in the windows.
    prompt: bool,
    /// A composition is open: its preedit is drawn in the window.
    composing: bool,
    /// The kills or past prompts are listed (ADR 0091).
    kills: bool,
}

/// Why a picture may not be taken `now`, if it may not (ADR 0259). Typing, keys in progress, a
/// menu, a search or a macro do not hold one: what they show is painted over.
fn refused(now: Now) -> Option<&'static str> {
    if now.secret {
        return Some("a buffer that may hold secrets is shown; ask the person");
    }
    if now.prompt {
        return Some("the person is answering a prompt");
    }
    if now.composing {
        return Some("the person is composing text");
    }
    if now.kills {
        return Some("the person is choosing from kills or past prompts");
    }
    None
}

impl App {
    /// The channel's `picture`, of the window `window` alone if given: planned and submitted
    /// here, finished on a thread of its own, which replies.
    pub(super) fn agent_picture(&mut self, window: Option<u64>, reply: Sender<Reply>) {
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
        let editor = &self.editor;
        let now = Now {
            secret: editor.shows_secret() || editor.around_secret(),
            prompt: !editor.prompts().is_empty(),
            composing: self.composing(),
            kills: editor.kill_list_open(),
        };
        if let Some(why) = refused(now) {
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
        let captured =
            self.capture_frame_with(copy, false, |panes| picture::covers(panes, grid, surface));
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

    use super::{Now, refused};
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
            covers(panes, grid, surface)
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

    #[test]
    fn a_picture_waits_for_each_thing_whose_text_the_state_never_gives() {
        assert_eq!(refused(Now::default()), None);
        let cases = [
            (
                Now {
                    secret: true,
                    ..Now::default()
                },
                "may hold secrets",
            ),
            (
                Now {
                    prompt: true,
                    ..Now::default()
                },
                "answering a prompt",
            ),
            (
                Now {
                    composing: true,
                    ..Now::default()
                },
                "composing",
            ),
            (
                Now {
                    kills: true,
                    ..Now::default()
                },
                "kills or past prompts",
            ),
        ];
        for (now, said) in cases {
            let why = refused(now).unwrap();
            assert!(why.contains(said), "{now:?}: {why}");
        }
    }
}
