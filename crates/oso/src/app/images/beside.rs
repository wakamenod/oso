//! The pictures beside the one the picture viewer shows (ADR 0325): the next and the previous of
//! its group are read and decoded ahead by their paths, as no buffer shows them yet, so that
//! turning to one shows it at once; and the one shown is kept for turning back.
//!
//! Must not depend on: the viewer's thread, the views or the editor; it says what to ask next and
//! gives the answers to the view of whichever file the float opens.
//!
//! - At most three are kept, those the viewer names, and only while it is open. The files are the
//!   keeper's, which never change, so what was read of one is right for its buffer.
//! - One request is out at a time, the next picture's first.
//! - One that could not be read is not asked for again: its own view says why.

use std::path::{Path, PathBuf};

use oso_view::client::{Answer, Ask};

use super::cache::Pixels;
use super::transform::Transform;
use super::view::Info;

/// A picture beside the one shown, and what was read of it.
#[derive(Debug)]
struct One {
    path: PathBuf,
    /// Its requests' slot.
    slot: u64,
    info: Option<Info>,
    /// The box it was asked to fit, and its pixels once they came.
    asked: Option<(u32, u32)>,
    pixels: Option<Pixels>,
    waiting: bool,
    failed: bool,
}

/// The pictures kept for turning: the one shown, the next and the previous.
#[derive(Debug, Default)]
pub(super) struct Beside {
    pictures: Vec<One>,
}

impl Beside {
    /// Keeps the pictures at `paths` alone, the one shown first, then in the order to read them.
    pub(super) fn want(&mut self, paths: Vec<PathBuf>, next_slot: &mut u64) {
        let mut had = std::mem::take(&mut self.pictures);
        for path in paths {
            let one = match had.iter().position(|one| one.path == path) {
                Some(at) => had.swap_remove(at),
                None => {
                    let slot = *next_slot;
                    *next_slot += 1;
                    One {
                        path,
                        slot,
                        info: None,
                        asked: None,
                        pixels: None,
                        waiting: false,
                        failed: false,
                    }
                }
            };
            self.pictures.push(one);
        }
    }

    /// Whether `slot` is one of its requests'.
    pub(super) fn owns(&self, slot: u64) -> bool {
        self.pictures.iter().any(|one| one.slot == slot)
    }

    /// What to ask next of the pictures beside the one shown, to show each in `area` at most
    /// `most` times its own size: its header, then its pixels. None while an answer is out.
    pub(super) fn next_ask(&mut self, area: (u32, u32), most: f64) -> Option<(u64, PathBuf, Ask)> {
        if self.pictures.iter().any(|one| one.waiting) {
            return None;
        }
        for one in self.pictures.iter_mut().skip(1).filter(|one| !one.failed) {
            let ask = match one.info {
                None => Ask::Probe,
                Some(info) => {
                    let wanted = box_of(info, area, most)?;
                    if one.asked == Some(wanted) {
                        continue;
                    }
                    (one.asked, one.pixels) = (Some(wanted), None);
                    Ask::Decode {
                        max_width: wanted.0,
                        max_height: wanted.1,
                        frame: 0,
                    }
                }
            };
            one.waiting = true;
            return Some((one.slot, one.path.clone(), ask));
        }
        None
    }

    /// Takes in the answer to the request of `slot`.
    pub(super) fn answered(&mut self, slot: u64, answer: Answer) {
        let Some(one) = self.pictures.iter_mut().find(|one| one.slot == slot) else {
            return;
        };
        one.waiting = false;
        match answer {
            Answer::Info {
                format,
                width,
                height,
                frames,
                orientation,
            } => {
                one.info = Some(Info {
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
                delay_ms,
                rgba,
                ..
            } => {
                one.pixels = Some(Pixels {
                    width,
                    height,
                    rgba,
                    delay_ms,
                });
            }
            _ => one.failed = true,
        }
    }

    /// The request of `slot` could not be made.
    pub(super) fn stop(&mut self, slot: u64) {
        if let Some(one) = self.pictures.iter_mut().find(|one| one.slot == slot) {
            (one.waiting, one.failed) = (false, true);
        }
    }

    /// What was read of the picture at `path`'s header, if it was.
    pub(super) fn info(&self, path: &Path) -> Option<Info> {
        self.of(path)?.info
    }

    /// The pixels of the first frame of the picture at `path`, if they were read for the box
    /// `asked`.
    pub(super) fn pixels(&self, path: &Path, asked: (u32, u32)) -> Option<Pixels> {
        let one = self.of(path).filter(|one| one.asked == Some(asked))?;
        one.pixels.clone()
    }

    /// Keeps what the view of the picture at `path` read itself: its header, and its first
    /// frame's `pixels` for the box `asked`, unless there are some.
    pub(super) fn keep(&mut self, path: &Path, info: Info, asked: (u32, u32), pixels: Pixels) {
        let one = self.pictures.iter_mut().find(|one| one.path == path);
        if let Some(one) = one.filter(|one| one.pixels.is_none() && !one.waiting) {
            one.info = Some(info);
            (one.asked, one.pixels) = (Some(asked), Some(pixels));
        }
    }

    fn of(&self, path: &Path) -> Option<&One> {
        self.pictures.iter().find(|one| one.path == path)
    }
}

/// The box a picture with `info` is first asked to fit in `area`, at most `most` times its size.
pub(super) fn box_of(info: Info, area: (u32, u32), most: f64) -> Option<(u32, u32)> {
    let transform = Transform::oriented(info.orientation).at_most(most);
    transform.decoded((info.width, info.height), area)
}

#[cfg(test)]
mod tests;
