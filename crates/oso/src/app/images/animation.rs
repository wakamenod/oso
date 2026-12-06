//! Each image-mode buffer's animation (ADR 0231, step 4c): the frame its windows show, whether it
//! plays, and how fast, as Emacs 32's image-mode animates the image a buffer shows.
//!
//! Must not depend on: the viewer, the views or the editor; the host says what was asked, and
//! what was shown when, and reads which frame to show and when the next is due.
//!
//! - `RET` plays from the frame shown, or from the first if the last shows, 0.2 s after the key,
//!   once through: it stops on the last frame, or on the first backwards. Another `RET` stops it.
//! - Each frame shows for the delay its file gives over the speed, at least 10 ms. A frame whose
//!   file gives no delay, or 0, shows for 100 ms: `image` gives 0 for both, where Emacs gives
//!   100 ms to the first and 10 ms to the second.
//! - The next frame is due its delay after the frame was asked for, or 10 ms after it showed if
//!   that is later, as Emacs takes the time a frame took to load off its delay.
//! - How late the host takes each due frame is added up, the sum cut by a tenth first each time;
//!   past 2 s the animation stops and says so, as Emacs's does.
//! - `f`, `b` and `F` show another frame, between the first and the last, and do not stop a
//!   playing animation, which goes on from its own next frame, as Emacs's timer does.
//! - A speed change says the new speed as Emacs prints it, and starts a playing animation again
//!   from the frame shown.

use std::time::{Duration, Instant};

use oso_core::buffer::BufferId;
use oso_core::editor::{ImageChange, ImageSpeed};

/// How long after `RET` the animation starts, as Emacs's `image-animate`.
const START_AFTER: Duration = Duration::from_millis(200);

/// The shortest a frame shows, Emacs's `image-minimum-frame-delay`.
const MIN_DELAY: Duration = Duration::from_millis(10);

/// How long a frame whose file gives no delay shows, Emacs's `image-default-frame-delay`.
const DEFAULT_DELAY_MS: u32 = 100;

/// The longest a frame shows, however slow the speed: a speed halved past counting is 0.
const MAX_DELAY: Duration = Duration::from_secs(24 * 60 * 60);

/// How late, in seconds, the frames may add up to before the animation stops.
const TOO_LATE: f64 = 2.0;

/// What image-mode's animation keys say of a picture of one frame.
pub(super) const NO_ANIMATION: &str = "No image animation.";

/// What an animation that stopped for being late says.
pub(super) const TOO_BIG: &str = "Stopping animation; animation possibly too big";

/// How fast an animation plays: below 0 backwards.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Speed {
    factor: f64,
    /// Emacs's number for it became a float, halved once: it prints as `1.0`, not `1`.
    float: bool,
}

impl Speed {
    const NORMAL: Self = Self {
        factor: 1.0,
        float: false,
    };

    fn changed(self, change: ImageSpeed) -> Self {
        match change {
            ImageSpeed::Faster => Self {
                factor: self.factor * 2.0,
                ..self
            },
            ImageSpeed::Slower => Self {
                factor: self.factor * 0.5,
                float: true,
            },
            ImageSpeed::Reverse => Self {
                factor: -self.factor,
                ..self
            },
            ImageSpeed::Reset => Self {
                factor: if self.factor < 0.0 { -1.0 } else { 1.0 },
                float: false,
            },
        }
    }

    pub(super) const fn factor(self) -> f64 {
        self.factor
    }

    /// The speed as Emacs prints it: `2`, `-1`, `0.5`, `1.0`.
    fn text(self) -> String {
        if self.float {
            format!("{:?}", self.factor)
        } else {
            format!("{}", self.factor)
        }
    }
}

/// Where a playing animation stands.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    /// Frame `next` is to show at `due`.
    Waiting { next: u32, due: Instant },
    /// Frame `at` was asked for at `asked`, and no window has shown the frame shown yet.
    Showing { at: u32, asked: Instant },
}

/// What a tick did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tick {
    /// Nothing was due.
    Idle,
    /// A frame was due, and is the one to show now.
    Showed,
    /// A frame was due, but the frames had come too late: the animation stopped.
    Stopped,
}

/// One buffer's animation.
#[derive(Debug)]
pub(super) struct Animation {
    pub(super) buffer: BufferId,
    /// The buffer's revision its file was probed at.
    revision: u64,
    pub(super) frames: u32,
    /// The frame its windows show, from 0.
    pub(super) frame: u32,
    pub(super) speed: Speed,
    step: Option<Step>,
    /// How late its frames came, in seconds, each earlier one counting a tenth less.
    tardiness: f64,
}

impl Animation {
    fn new(buffer: BufferId, revision: u64, frames: u32) -> Self {
        Self {
            buffer,
            revision,
            frames,
            frame: 0,
            speed: Speed::NORMAL,
            step: None,
            tardiness: 0.0,
        }
    }

    pub(super) const fn playing(&self) -> bool {
        self.step.is_some()
    }

    /// What its buffer's modeline says after its mode, `[2/12]`, as Emacs's does.
    pub(super) fn note(&self) -> String {
        format!("[{}/{}]", self.frame + 1, self.frames)
    }

    /// Makes `change`, one of image-mode's animation keys, at `now`; what to say, if anything.
    fn change(&mut self, change: ImageChange, now: Instant) -> Option<String> {
        match change {
            ImageChange::Animate => {
                if self.step.take().is_none() {
                    self.start(now);
                }
                None
            }
            ImageChange::Frame(by) => {
                self.show(i64::from(self.frame).saturating_add(by));
                None
            }
            ImageChange::FrameNumber(number) => {
                self.show(number.saturating_sub(1));
                None
            }
            ImageChange::Speed(change) => {
                self.speed = self.speed.changed(change);
                if self.playing() {
                    self.start(now);
                }
                Some(format!("Image speed is now {}", self.speed.text()))
            }
            _ => None,
        }
    }

    /// Plays from the frame shown, or from the first if the last shows, after a moment.
    fn start(&mut self, now: Instant) {
        let next = if self.frame + 1 >= self.frames {
            0
        } else {
            self.frame
        };
        self.step = Some(Step::Waiting {
            next,
            due: now + START_AFTER,
        });
        self.tardiness = 0.0;
    }

    /// Shows `frame`, or the first or the last past them.
    fn show(&mut self, frame: i64) {
        let last = i64::from(self.frames.saturating_sub(1));
        self.frame = u32::try_from(frame.clamp(0, last)).unwrap_or_default();
    }

    /// When its next frame is due, if it plays and has shown the one before.
    fn due(&self) -> Option<Instant> {
        match self.step {
            Some(Step::Waiting { due, .. }) => Some(due),
            _ => None,
        }
    }

    /// At `now`, shows the frame due, if one is.
    fn tick(&mut self, now: Instant) -> Tick {
        let Some(Step::Waiting { next, due }) = self.step else {
            return Tick::Idle;
        };
        if due > now {
            return Tick::Idle;
        }
        self.tardiness = self.tardiness * 0.9 + now.duration_since(due).as_secs_f64();
        if self.tardiness >= TOO_LATE {
            self.step = None;
            return Tick::Stopped;
        }
        self.frame = next;
        self.step = Some(Step::Showing {
            at: next,
            asked: now,
        });
        Tick::Showed
    }

    /// The frame a window must show for it to go on, if it waits for one.
    fn awaits(&self) -> Option<u32> {
        matches!(self.step, Some(Step::Showing { .. })).then_some(self.frame)
    }

    /// A window showed the frame it awaits at `now`, its file giving it `delay_ms`: the next
    /// frame is due, or it stops at the last.
    fn shown(&mut self, delay_ms: u32, now: Instant) {
        let Some(Step::Showing { at, asked }) = self.step else {
            return;
        };
        let next = if self.speed.factor < 0.0 {
            at.checked_sub(1)
        } else {
            at.checked_add(1).filter(|next| *next < self.frames)
        };
        self.step = next.map(|next| Step::Waiting {
            next,
            due: (asked + self.delay(delay_ms)).max(now + MIN_DELAY),
        });
    }

    /// How long a frame whose file gives it `delay_ms` shows at its speed.
    fn delay(&self, delay_ms: u32) -> Duration {
        let stated = if delay_ms == 0 {
            DEFAULT_DELAY_MS
        } else {
            delay_ms
        };
        let seconds = f64::from(stated) / 1000.0 / self.speed.factor.abs();
        Duration::try_from_secs_f64(seconds)
            .unwrap_or(MAX_DELAY)
            .clamp(MIN_DELAY, MAX_DELAY)
    }
}

/// The animations of the buffers views show.
#[derive(Debug, Default)]
pub(super) struct Animations(Vec<Animation>);

impl Animations {
    pub(super) fn iter(&self) -> impl Iterator<Item = &Animation> {
        self.0.iter()
    }

    /// `buffer`'s animation, if it has one.
    pub(super) fn of(&self, buffer: BufferId) -> Option<&Animation> {
        self.0.iter().find(|animation| animation.buffer == buffer)
    }

    /// The frame `buffer`'s windows show of its file probed at `revision`: 0 with no animation.
    pub(super) fn frame(&self, buffer: BufferId, revision: u64) -> u32 {
        self.of(buffer)
            .filter(|animation| animation.revision == revision)
            .map_or(0, |animation| animation.frame)
    }

    /// `buffer`'s animation of `frames` frames, its file probed at `revision`: made, or made
    /// again if the buffer loaded since.
    pub(super) fn get(&mut self, buffer: BufferId, revision: u64, frames: u32) -> &mut Animation {
        let at = self
            .0
            .iter()
            .position(|animation| animation.buffer == buffer);
        let fresh = Animation::new(buffer, revision, frames);
        match at {
            Some(at) => {
                if self.0[at].revision != revision || self.0[at].frames != frames {
                    self.0[at] = fresh;
                }
                &mut self.0[at]
            }
            None => {
                self.0.push(fresh);
                let last = self.0.len() - 1;
                &mut self.0[last]
            }
        }
    }

    /// Forgets `buffer`'s animation, as its file now has one frame; whether it had one.
    pub(super) fn forget(&mut self, buffer: BufferId) -> bool {
        let before = self.0.len();
        self.0.retain(|animation| animation.buffer != buffer);
        self.0.len() != before
    }

    /// Makes `change`, one of image-mode's animation keys, to `buffer`'s animation, whose file,
    /// probed at `revision`, has `frames` frames; what to say, if anything.
    pub(super) fn change(
        &mut self,
        (buffer, revision, frames): (BufferId, u64, u32),
        change: ImageChange,
        now: Instant,
    ) -> Option<String> {
        if frames <= 1 {
            return Some(NO_ANIMATION.into());
        }
        self.get(buffer, revision, frames).change(change, now)
    }

    /// When the next frame of one is due, the earliest.
    pub(super) fn due(&self) -> Option<Instant> {
        self.0.iter().filter_map(Animation::due).min()
    }

    /// At `now`, shows each frame due: whether one shows, and whether one stopped.
    pub(super) fn tick(&mut self, now: Instant) -> (bool, bool) {
        let ticks = self.0.iter_mut().map(|animation| animation.tick(now));
        ticks.fold((false, false), |(showed, stopped), tick| {
            (
                showed || tick == Tick::Showed,
                stopped || tick == Tick::Stopped,
            )
        })
    }

    /// Each animation that awaits a frame goes on if `shown` gives the delay of that frame as a
    /// window of its buffer shows it at `now`.
    pub(super) fn showed(&mut self, now: Instant, shown: impl Fn(BufferId, u32) -> Option<u32>) {
        for animation in &mut self.0 {
            if let Some(frame) = animation.awaits()
                && let Some(delay_ms) = shown(animation.buffer, frame)
            {
                animation.shown(delay_ms, now);
            }
        }
    }

    /// Forgets the animations whose buffer is gone, and stops those no window shows.
    pub(super) fn keep(
        &mut self,
        exists: impl Fn(BufferId) -> bool,
        seen: impl Fn(BufferId) -> bool,
    ) {
        self.0.retain(|animation| exists(animation.buffer));
        for animation in self
            .0
            .iter_mut()
            .filter(|animation| !seen(animation.buffer))
        {
            animation.step = None;
        }
    }
}

#[cfg(test)]
mod tests;
