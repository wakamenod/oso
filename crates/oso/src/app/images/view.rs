//! One window's view of one image-mode buffer (ADR 0231, step 4a): what it asks of the view
//! helper next, the picture or the line it shows, and the line that says why an answer gave no
//! picture.
//!
//! Must not depend on: the opener's thread, the viewer or the frame; a view only takes answers
//! in and says what to ask.

use std::time::{Duration, Instant};

use oso_core::buffer::BufferId;
use oso_core::window::WindowId;
use oso_render::PaneImage;
use oso_view::client::{Answer, Ask, Unavailable};
use oso_view::message::{Format, Refusal};

use super::super::draw::ImageShows;

/// How long a window keeps a new size before its picture is decoded again to fit it.
const REFIT_AFTER: Duration = Duration::from_secs(1);

/// The ids of the pictures views show, apart from pages' (their buffers') and their icons'.
const VIEW_IDS: u64 = 1 << 62;

/// What a picture's header says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Info {
    pub(super) format: Format,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) frames: u32,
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
    /// The size its picture was asked for at, fitted to the window's text area.
    pub(super) asked: Option<(u32, u32)>,
    /// The window's text area in device pixels, as last seen, and since when.
    area: ((u32, u32), Instant),
    pub(super) picture: Option<PaneImage>,
    /// Why there is no picture: nothing more is asked until the buffer loads again.
    pub(super) stopped: Option<String>,
    /// Shown in the frame being made.
    pub(super) seen: bool,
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
            area: ((0, 0), Instant::now()),
            picture: None,
            stopped: None,
            seen: false,
        }
    }

    /// What its window shows now.
    pub(super) fn shows(&self) -> ImageShows {
        if let Some(picture) = &self.picture {
            ImageShows::Picture(picture.clone())
        } else if let Some(line) = &self.stopped {
            ImageShows::Line(line.clone())
        } else {
            ImageShows::Line("Decoding the picture…".into())
        }
    }

    /// Takes in its answer.
    pub(super) fn answered(&mut self, answer: Answer) {
        self.waiting = false;
        match answer {
            Answer::Info {
                format,
                width,
                height,
                frames,
            } => {
                self.info = Some(Info {
                    format,
                    width,
                    height,
                    frames,
                });
            }
            Answer::Pixels {
                width,
                height,
                rgba,
                ..
            } => {
                let version = self
                    .picture
                    .as_ref()
                    .map_or(0, |picture| picture.version + 1);
                self.picture = Some(PaneImage {
                    id: VIEW_IDS | self.slot,
                    version,
                    width,
                    height,
                    pixels: rgba,
                });
            }
            other => self.stopped = Some(why(&other)),
        }
    }

    /// What to ask now for its window's text area of `area` device pixels, if anything.
    pub(super) fn next_ask(&mut self, area: (u32, u32), now: Instant) -> Option<Ask> {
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
        let fitted = fit((info.width, info.height), area);
        let settled = now.duration_since(self.area.1) >= REFIT_AFTER;
        let wanted = match self.asked {
            None => true,
            Some(asked) => asked != fitted && settled,
        };
        if !wanted || fitted.0 == 0 || fitted.1 == 0 {
            return None;
        }
        self.asked = Some(fitted);
        self.waiting = true;
        Some(Ask::Decode {
            max_width: fitted.0,
            max_height: fitted.1,
            frame: 0,
        })
    }

    /// When it asks again to fit its window's new size, if it waits for that.
    pub(super) fn refit_at(&self) -> Option<Instant> {
        let info = self.info?;
        let refits = self.stopped.is_none()
            && self
                .asked
                .is_some_and(|asked| asked != fit((info.width, info.height), self.area.0));
        refits.then_some(self.area.1 + REFIT_AFTER)
    }
}

/// A picture of `size` scaled down to fit `area`, keeping its proportions, never up.
fn fit((width, height): (u32, u32), (most_width, most_height): (u32, u32)) -> (u32, u32) {
    if width <= most_width && height <= most_height {
        return (width, height);
    }
    let (width, height) = (u64::from(width), u64::from(height));
    let (most_width, most_height) = (u64::from(most_width), u64::from(most_height));
    // The side that limits it, as width × most_height against height × most_width.
    let (fitted_width, fitted_height) = if width * most_height >= height * most_width {
        (most_width, (height * most_width / width).max(1))
    } else {
        ((width * most_height / height).max(1), most_height)
    };
    let to_u32 = |side: u64| u32::try_from(side).unwrap_or(u32::MAX);
    (to_u32(fitted_width), to_u32(fitted_height))
}

/// The one line that says why an answer gave no picture.
fn why(answer: &Answer) -> String {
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
        Answer::Failed | Answer::Info { .. } | Answer::Pixels { .. } => {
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

    use super::{REFIT_AFTER, View, fit, why};

    #[test]
    fn a_picture_is_scaled_down_to_fit_and_never_up() {
        assert_eq!(fit((100, 50), (400, 300)), (100, 50));
        assert_eq!(fit((800, 400), (400, 300)), (400, 200));
        assert_eq!(fit((400, 800), (400, 300)), (150, 300));
        assert_eq!(fit((10_000, 1), (400, 300)), (400, 1));
        assert_eq!(fit((5, 5), (0, 0)).0, 0);
    }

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
        }
    }

    #[test]
    fn a_view_probes_then_decodes_to_fit_and_waits_between() {
        let mut view = view();
        let now = Instant::now();
        assert_eq!(view.next_ask((400, 300), now), Some(Ask::Probe));
        assert_eq!(
            view.next_ask((400, 300), now),
            None,
            "it waits for the answer"
        );
        view.answered(info(800, 400));
        let decode = Ask::Decode {
            max_width: 400,
            max_height: 200,
            frame: 0,
        };
        assert_eq!(view.next_ask((400, 300), now), Some(decode));
        assert_eq!(view.next_ask((400, 300), now), None);
    }

    #[test]
    fn a_new_size_asks_again_only_once_it_has_settled() {
        let mut view = view();
        let start = Instant::now();
        view.next_ask((400, 300), start);
        view.answered(info(800, 400));
        view.next_ask((400, 300), start);
        view.waiting = false;
        let resized = start + Duration::from_millis(10);
        assert_eq!(view.next_ask((200, 300), resized), None);
        assert_eq!(view.refit_at(), Some(resized + REFIT_AFTER));
        let later = resized + REFIT_AFTER;
        assert_eq!(
            view.next_ask((200, 300), later),
            Some(Ask::Decode {
                max_width: 200,
                max_height: 100,
                frame: 0,
            })
        );
        assert_eq!(view.refit_at(), None);
    }

    #[test]
    fn a_small_picture_is_not_asked_again_for_a_larger_window() {
        let mut view = view();
        let start = Instant::now();
        view.next_ask((400, 300), start);
        view.answered(info(40, 30));
        view.next_ask((400, 300), start);
        view.waiting = false;
        let later = start + REFIT_AFTER * 2;
        assert_eq!(view.next_ask((800, 600), later), None);
        assert_eq!(view.refit_at(), None);
    }

    #[test]
    fn a_refusal_stops_the_view_with_its_line() {
        let mut view = view();
        view.next_ask((400, 300), Instant::now());
        view.answered(Answer::Refused(Refusal::TooLarge {
            width: 70_000,
            height: 2,
        }));
        assert_eq!(view.next_ask((400, 300), Instant::now()), None);
        assert_eq!(
            view.stopped.as_deref(),
            Some("The picture is too large to show: 70000 × 2 pixels.")
        );
        assert_eq!(
            why(&Answer::Unavailable(Unavailable::Mismatch)),
            "Restart oso: its image helper is from another build."
        );
    }
}
