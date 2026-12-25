//! One window's view of one image-mode buffer (ADR 0231, steps 4a to 4c): how it shows its
//! picture, what it asks of the view helper next, the picture or the line it shows, and the line
//! that says why an answer gave no picture. Of an animation it shows the frame its buffer's
//! animation shows, asked for at once when that changes.
//!
//! Must not depend on: the opener's thread, the viewer or the frame; a view only takes answers
//! in and says what to ask.

use std::time::{Duration, Instant};

use oso_core::buffer::BufferId;
use oso_core::editor::ImageChange;
use oso_core::window::WindowId;
use oso_render::{PaneImage, Shown};
use oso_view::client::{Answer, Ask, Unavailable};
use oso_view::message::{Format, Refusal};

use super::super::draw::ImageShows;
use super::transform::{Room, Transform};

/// How long a window keeps a new size before its picture is decoded again to fit it.
pub(in crate::app) const REFIT_AFTER: Duration = Duration::from_secs(1);

/// The ids of the pictures views show, apart from pages' (their buffers') and their icons'.
pub(super) const VIEW_IDS: u64 = 1 << 62;

/// What a picture's header says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Info {
    pub(super) format: Format,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) frames: u32,
    /// The EXIF orientation it first shows in, 1 for none.
    pub(super) orientation: u8,
}

/// One window's view of one image-mode buffer.
pub(super) struct View {
    pub(super) window: WindowId,
    pub(super) buffer: BufferId,
    /// Its requests' slot, which also names its picture to the renderer.
    pub(super) slot: u64,
    /// The buffer's revision its file was probed at.
    pub(super) revision: u64,
    pub(super) info: Option<Info>,
    /// A request is out and not answered yet.
    pub(super) waiting: bool,
    /// The box its picture was asked to fit, as `transform` decodes it.
    pub(super) asked: Option<(u32, u32)>,
    /// The frame it asked for last.
    asked_frame: u32,
    /// The frame its picture is, and how long its file says the frame shows, in milliseconds.
    pub(super) frame: Option<(u32, u32)>,
    /// The box and frame its picture was asked for, by which the cache keeps it.
    pub(super) shown_key: Option<((u32, u32), u32)>,
    /// How it shows its picture, as image-mode's keys changed it.
    pub(super) transform: Transform,
    /// A key changed `transform`: its picture is asked for again at once, not once the window's
    /// size has settled.
    urgent: bool,
    /// The window's text area in device pixels, as last seen, and since when.
    area: ((u32, u32), Instant),
    pub(super) picture: Option<PaneImage>,
    /// Why there is no picture: nothing more is asked until the buffer loads again.
    pub(super) stopped: Option<String>,
    /// Shown in the frame being made.
    pub(super) seen: bool,
    /// Its picture is centred where it is smaller than the text area, as in the picture viewer
    /// (ADR 0325).
    pub(super) centred: bool,
}

impl View {
    pub(super) fn new(window: WindowId, buffer: BufferId, slot: u64, revision: u64) -> Self {
        Self {
            window,
            buffer,
            slot,
            revision,
            info: None,
            waiting: false,
            asked: None,
            asked_frame: 0,
            frame: None,
            shown_key: None,
            transform: Transform::default(),
            urgent: false,
            area: ((0, 0), Instant::now()),
            picture: None,
            stopped: None,
            seen: false,
            centred: false,
        }
    }

    /// How its picture shows in its window's text area as last seen, if it has one and there is
    /// room.
    pub(super) fn shown(&self) -> Option<Shown> {
        let info = self.info?;
        let area = self.area.0;
        let (width, height) = self.transform.shown((info.width, info.height), area)?;
        let inset = match self.centred {
            true => (
                area.0.saturating_sub(width) / 2,
                area.1.saturating_sub(height) / 2,
            ),
            false => (0, 0),
        };
        Some(Shown {
            width,
            height,
            scroll: self.transform.clamped((info.width, info.height), area),
            turns: self.transform.turns,
            flipped: self.transform.flipped,
            inset,
        })
    }

    /// Makes `change` to how it shows its picture in `room`, or says why not. Nothing changes
    /// before its file's header is read.
    pub(super) fn change(&mut self, change: ImageChange, room: Room) -> Result<(), &'static str> {
        let Some(info) = self.info else {
            return Ok(());
        };
        self.transform
            .change(change, (info.width, info.height), room)?;
        self.urgent = true;
        Ok(())
    }

    /// What its window shows now.
    pub(super) fn shows(&self) -> ImageShows {
        if let (Some(picture), Some(shown)) = (&self.picture, self.shown()) {
            ImageShows::Picture(picture.clone(), shown, Vec::new(), None)
        } else if let Some(line) = &self.stopped {
            ImageShows::Line(line.clone())
        } else {
            ImageShows::Line("Decoding the picture…".into())
        }
    }

    /// Takes in its answer; pixels become its picture at `version`, which the cache gave those
    /// pixels and no others, so that the renderer never takes other pixels for one it holds.
    pub(super) fn answered(&mut self, answer: Answer, version: u64) {
        self.waiting = false;
        match answer {
            Answer::Info {
                format,
                width,
                height,
                frames,
                orientation,
            } => {
                // No key changed it yet: a key before the header changes nothing.
                if self.info.is_none() {
                    self.transform = Transform::oriented(orientation).at_most(self.transform.most);
                }
                self.info = Some(Info {
                    format,
                    width,
                    height,
                    frames,
                    orientation,
                });
            }
            Answer::Pixels {
                width,
                height,
                frame,
                delay_ms,
                rgba,
            } => {
                self.frame = Some((frame, delay_ms));
                self.shown_key = self.asked.map(|asked| (asked, frame));
                self.picture = Some(PaneImage {
                    id: VIEW_IDS | self.slot,
                    version,
                    keep: true,
                    width,
                    height,
                    pixels: rgba,
                });
            }
            other => self.stopped = Some(why(&other)),
        }
    }

    /// What to ask now for its window's text area of `area` device pixels, showing `frame`, if
    /// anything.
    pub(super) fn next_ask(&mut self, area: (u32, u32), frame: u32, now: Instant) -> Option<Ask> {
        if area != self.area.0 {
            self.area = (area, now);
        }
        if self.waiting || self.stopped.is_some() {
            return None;
        }
        let Some(info) = self.info else {
            self.waiting = true;
            return Some(Ask::Probe);
        };
        let fitted = self.transform.decoded((info.width, info.height), area)?;
        let settled = self.urgent || now.duration_since(self.area.1) >= REFIT_AFTER;
        let wanted = match self.asked {
            None => true,
            // Another frame is asked for at once, at the size that fits now.
            Some(asked) => frame != self.asked_frame || (asked != fitted && settled),
        };
        if !wanted {
            return None;
        }
        self.asked = Some(fitted);
        self.asked_frame = frame;
        self.urgent = false;
        self.waiting = true;
        Some(Ask::Decode {
            max_width: fitted.0,
            max_height: fitted.1,
            frame,
        })
    }

    /// When it asks again to fit its window's new size, if it waits for that.
    pub(super) fn refit_at(&self) -> Option<Instant> {
        let info = self.info?;
        let fitted = self
            .transform
            .decoded((info.width, info.height), self.area.0);
        let refits =
            self.stopped.is_none() && self.asked.is_some_and(|asked| Some(asked) != fitted);
        refits.then_some(self.area.1 + REFIT_AFTER)
    }
}

/// The one line that says why an answer gave no picture.
pub(in crate::app) fn why(answer: &Answer) -> String {
    match answer {
        Answer::Refused(Refusal::TooLarge { width, height }) => {
            format!("The picture is too large to show: {width} × {height} pixels.")
        }
        Answer::Refused(Refusal::FileTooLarge) => {
            "The file is too large to show as a picture.".into()
        }
        Answer::Refused(Refusal::Unknown) => "This picture's format is not shown here.".into(),
        Answer::Refused(Refusal::NoFrame) => "The picture has no frame to show.".into(),
        Answer::Refused(Refusal::Memory) | Answer::TooMuchMemory => {
            "Decoding the picture would take too much memory.".into()
        }
        Answer::TimedOut => "Decoding the picture took too long.".into(),
        Answer::Unavailable(unavailable) => unavailable_line(*unavailable).into(),
        // A PDF's answers and refusals: the picture helper gives none.
        Answer::Failed
        | Answer::Info { .. }
        | Answer::Pixels { .. }
        | Answer::Page { .. }
        | Answer::Outline(_)
        | Answer::Labels(_)
        | Answer::Text(_)
        | Answer::Refused(Refusal::TooManyPages | Refusal::Locked) => {
            "The picture could not be read: the file is damaged or cut short.".into()
        }
    }
}

fn unavailable_line(unavailable: Unavailable) -> &'static str {
    match unavailable {
        Unavailable::NoSandbox => "Pictures are not shown: the view helper has no sandbox here.",
        Unavailable::Mismatch => "Restart oso: its image helper is from another build.",
        Unavailable::NotStarted => "Pictures are not shown: the view helper did not start.",
        Unavailable::Broken => "Pictures are not shown: the view helper keeps failing.",
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use oso_core::buffer::Buffer;
    use oso_core::editor::Editor;
    use oso_view::client::{Answer, Ask, Unavailable};
    use oso_view::message::{Format, Refusal};

    use super::{REFIT_AFTER, View, why};

    fn view() -> View {
        let editor = Editor::with_buffer(Buffer::from_text("a.png", ""));
        let window = editor.window();
        View::new(window.id(), window.buffer(), 7, 0)
    }

    fn info(width: u32, height: u32) -> Answer {
        Answer::Info {
            format: Format::Png,
            width,
            height,
            frames: 1,
            orientation: 1,
        }
    }

    #[test]
    fn a_view_probes_then_decodes_to_fit_and_waits_between() {
        let mut view = view();
        let now = Instant::now();
        assert_eq!(view.next_ask((400, 300), 0, now), Some(Ask::Probe));
        assert_eq!(
            view.next_ask((400, 300), 0, now),
            None,
            "it waits for the answer"
        );
        view.answered(info(800, 400), 0);
        let decode = Ask::Decode {
            max_width: 400,
            max_height: 200,
            frame: 0,
        };
        assert_eq!(view.next_ask((400, 300), 0, now), Some(decode));
        assert_eq!(view.next_ask((400, 300), 0, now), None);
    }

    #[test]
    fn a_new_size_asks_again_only_once_it_has_settled() {
        let mut view = view();
        let start = Instant::now();
        view.next_ask((400, 300), 0, start);
        view.answered(info(800, 400), 0);
        view.next_ask((400, 300), 0, start);
        view.waiting = false;
        let resized = start + Duration::from_millis(10);
        assert_eq!(view.next_ask((200, 300), 0, resized), None);
        assert_eq!(view.refit_at(), Some(resized + REFIT_AFTER));
        let later = resized + REFIT_AFTER;
        assert_eq!(
            view.next_ask((200, 300), 0, later),
            Some(Ask::Decode {
                max_width: 200,
                max_height: 100,
                frame: 0,
            })
        );
        assert_eq!(view.refit_at(), None);
    }

    #[test]
    fn a_key_s_change_asks_at_once_and_a_turn_asks_for_it_upright() {
        use oso_core::editor::ImageChange;

        use super::super::transform::Room;
        let room = Room {
            area: (400, 300),
            cell: (10, 20),
        };
        let mut view = view();
        let start = Instant::now();
        view.next_ask(room.area, 0, start);
        view.answered(info(800, 400), 0);
        view.next_ask(room.area, 0, start);
        view.waiting = false;
        assert_eq!(view.change(ImageChange::Zoom(0.5), room), Ok(()));
        assert_eq!(
            view.next_ask(room.area, 0, start),
            Some(Ask::Decode {
                max_width: 200,
                max_height: 100,
                frame: 0,
            }),
            "no wait for a settled size"
        );
        view.waiting = false;
        view.change(ImageChange::Initial, room).unwrap();
        view.change(ImageChange::Turn(1), room).unwrap();
        // Turned, it shows 150 × 300, decoded upright as 300 × 150.
        assert_eq!(
            view.next_ask(room.area, 0, start),
            Some(Ask::Decode {
                max_width: 300,
                max_height: 150,
                frame: 0,
            })
        );
    }

    #[test]
    fn a_picture_first_shows_as_its_orientation_says_and_is_decoded_as_stored() {
        use oso_core::editor::ImageChange;

        use super::super::transform::Room;
        let room = Room {
            area: (400, 300),
            cell: (10, 20),
        };
        let mut view = view();
        let start = Instant::now();
        view.next_ask(room.area, 0, start);
        let turned = |orientation| Answer::Info {
            format: Format::Jpeg,
            width: 800,
            height: 400,
            frames: 1,
            orientation,
        };
        view.answered(turned(6), 0);
        assert_eq!((view.transform.turns, view.transform.flipped), (1, false));
        // Turned, 800 × 400 fits as 150 × 300, decoded as stored: 300 × 150.
        assert_eq!(
            view.next_ask(room.area, 0, start + REFIT_AFTER),
            Some(Ask::Decode {
                max_width: 300,
                max_height: 150,
                frame: 0,
            })
        );
        view.waiting = false;
        view.change(ImageChange::Turn(1), room).unwrap();
        // The header again keeps what the keys did.
        view.answered(turned(6), 0);
        assert_eq!(view.transform.turns, 2);
    }

    #[test]
    fn a_small_picture_is_not_asked_again_for_a_larger_window() {
        let mut view = view();
        let start = Instant::now();
        view.next_ask((400, 300), 0, start);
        view.answered(info(40, 30), 0);
        view.next_ask((400, 300), 0, start);
        view.waiting = false;
        let later = start + REFIT_AFTER * 2;
        assert_eq!(view.next_ask((800, 600), 0, later), None);
        assert_eq!(view.refit_at(), None);
    }

    #[test]
    fn a_refusal_stops_the_view_with_its_line() {
        let mut view = view();
        view.next_ask((400, 300), 0, Instant::now());
        view.answered(
            Answer::Refused(Refusal::TooLarge {
                width: 70_000,
                height: 2,
            }),
            0,
        );
        assert_eq!(view.next_ask((400, 300), 0, Instant::now()), None);
        assert_eq!(
            view.stopped.as_deref(),
            Some("The picture is too large to show: 70000 × 2 pixels.")
        );
        assert_eq!(
            why(&Answer::Unavailable(Unavailable::Mismatch)),
            "Restart oso: its image helper is from another build."
        );
    }

    #[test]
    fn another_frame_is_asked_for_at_once_and_its_delay_kept() {
        let mut view = view();
        let start = Instant::now();
        view.next_ask((400, 300), 0, start);
        view.answered(info(40, 30), 0);
        view.next_ask((400, 300), 0, start);
        let pixels = |frame, delay_ms| Answer::Pixels {
            width: 40,
            height: 30,
            frame,
            delay_ms,
            rgba: vec![0; 40 * 30 * 4].into(),
        };
        view.answered(pixels(0, 70), 0);
        assert_eq!(view.frame, Some((0, 70)));
        // In the middle of a resize too: the frame does not wait for the size to settle.
        assert_eq!(
            view.next_ask((200, 300), 1, start),
            Some(Ask::Decode {
                max_width: 40,
                max_height: 30,
                frame: 1
            })
        );
        view.answered(pixels(1, 0), 7);
        assert_eq!(view.frame, Some((1, 0)));
        assert_eq!(view.shown_key, Some(((40, 30), 1)), "the cache's key");
        assert_eq!(
            view.picture.as_ref().map(|picture| picture.version),
            Some(7)
        );
        assert_eq!(view.next_ask((200, 300), 1, start), None);
    }
}
