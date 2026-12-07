//! The thumbnails of the pictures a native session's messages brought (ADR 0231, step 8): each
//! kept file's size, read once the keeper has written it, the newest first and a few at a time;
//! and its pixels, decoded at the size its transcript fits it to once a frame shows its block,
//! kept in the pixel cache with image-mode's pictures.
//!
//! Must not depend on: the transcript's rows or how they are drawn. A thumbnail here is a file,
//! the size a transcript fits it to and whether the last frame showed it.
//!
//! - A file is opened as any picture is, by the opener, and read by the helper in its sandbox:
//!   nothing of the file runs in oso.
//! - Each file has one slot, for its size and its pixels. A file whose size or pixels could not
//!   be read is not asked again.
//! - A thumbnail the last frame did not show lets go of its pixels; the cache may keep them.
//! - An animated GIF or WebP shows its first frame, still.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};

use oso_render::PaneImage;
use oso_view::client::{Answer, Ask};

use super::super::super::App;
use super::super::super::draw::{THUMB_IDS, ThumbDrawn};
use super::super::cache::Pixels;
use super::super::transform::orientation;
use super::Images;
use crate::sessions::images;
use crate::sessions::worker::SessionKey;

/// The sizes read at once.
const PROBES: usize = 4;

/// The thumbnails, by their files.
#[derive(Default)]
pub(in crate::app) struct Thumbs {
    serials: HashMap<PathBuf, u64>,
    thumbs: HashMap<u64, Thumb>,
    /// Each thumbnail's slot's serial.
    slots: HashMap<u64, u64>,
    /// Those whose size is to be read, the newest first.
    waiting: VecDeque<u64>,
    probing: usize,
    next: u64,
    /// Counts the sizes read or not, so that transcripts fit their thumbnails again.
    changed: u64,
}

struct Thumb {
    path: PathBuf,
    slot: u64,
    size: Size,
    /// The size its transcript fits it to, as shown.
    fit: Option<(u32, u32)>,
    /// The box its pixels were asked to fit, as its file has them, while asked or shown.
    asked: Option<(u32, u32)>,
    decoding: bool,
    /// Its pixels could not be read.
    failed: bool,
    picture: Option<PaneImage>,
}

/// What is known of a thumbnail's size.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Size {
    Waiting,
    Probing,
    /// As its file has it, and how it is turned and flipped to show.
    Read {
        width: u32,
        height: u32,
        turns: u8,
        flipped: bool,
    },
    Failed,
}

impl Thumb {
    /// The box its pixels are asked to fit, as its file has them, for its fit.
    fn box_for(&self) -> Option<(u32, u32)> {
        let Size::Read { turns, .. } = self.size else {
            return None;
        };
        let (width, height) = self.fit?;
        Some(if turns % 2 == 1 {
            (height, width)
        } else {
            (width, height)
        })
    }
}

impl Thumbs {
    /// Whether the request of `slot` is a thumbnail's.
    pub(super) fn owns(&self, slot: u64) -> bool {
        self.slots.contains_key(&slot)
    }

    /// Whether thumbnail `serial` is known, for the cache.
    pub(super) fn has(&self, serial: u64) -> bool {
        self.thumbs.contains_key(&serial)
    }

    /// Reads the sizes of the files at `paths`, given oldest first, before those waiting.
    fn want(&mut self, paths: Vec<PathBuf>, next_slot: &mut u64) {
        for path in paths {
            if self.serials.contains_key(&path) {
                continue;
            }
            let serial = self.next;
            self.next += 1;
            let slot = *next_slot;
            *next_slot += 1;
            self.serials.insert(path.clone(), serial);
            self.slots.insert(slot, serial);
            self.thumbs.insert(
                serial,
                Thumb {
                    path,
                    slot,
                    size: Size::Waiting,
                    fit: None,
                    asked: None,
                    decoding: false,
                    failed: false,
                    picture: None,
                },
            );
            self.waiting.push_front(serial);
        }
    }

    /// The sizes to read now, while fewer than [`PROBES`] are read.
    fn next_probes(&mut self) -> Vec<(u64, PathBuf, Ask)> {
        let mut asks = Vec::new();
        while self.probing < PROBES {
            let Some(serial) = self.waiting.pop_front() else {
                break;
            };
            let Some(thumb) = self.thumbs.get_mut(&serial) else {
                continue;
            };
            thumb.size = Size::Probing;
            self.probing += 1;
            asks.push((thumb.slot, thumb.path.clone(), Ask::Probe));
        }
        asks
    }

    /// Takes in what came of the size or the pixels asked for `slot`, the pixels kept in
    /// `cache`.
    pub(super) fn answered(&mut self, slot: u64, answer: Answer, cache: &mut super::Cache) {
        let Some(&serial) = self.slots.get(&slot) else {
            return;
        };
        let Some(thumb) = self.thumbs.get_mut(&serial) else {
            return;
        };
        if thumb.size == Size::Probing {
            self.probing = self.probing.saturating_sub(1);
            self.changed += 1;
            thumb.size = match answer {
                Answer::Info {
                    width,
                    height,
                    orientation: code,
                    ..
                } if width > 0 && height > 0 => {
                    let (turns, flipped) = orientation(code);
                    Size::Read {
                        width,
                        height,
                        turns,
                        flipped,
                    }
                }
                _ => Size::Failed,
            };
            return;
        }
        thumb.decoding = false;
        let (
            Answer::Pixels {
                width,
                height,
                rgba,
                ..
            },
            Some(asked),
        ) = (answer, thumb.asked)
        else {
            thumb.failed = true;
            return;
        };
        let pixels = Pixels {
            width,
            height,
            rgba: rgba.clone(),
            delay_ms: 0,
        };
        let version = cache.put_thumb((serial, asked), pixels);
        thumb.picture = Some(picture(serial, version, (width, height), rgba));
    }

    /// The request of `slot` could not be made: its size or pixels are not read.
    pub(super) fn stop(&mut self, slot: u64) {
        let Some(thumb) = (self.slots.get(&slot)).and_then(|serial| self.thumbs.get_mut(serial))
        else {
            return;
        };
        if thumb.size == Size::Probing {
            self.probing = self.probing.saturating_sub(1);
            self.changed += 1;
            thumb.size = Size::Failed;
        } else {
            thumb.decoding = false;
            thumb.failed = true;
        }
    }

    /// The pixels to ask for those of `seen` the last frame showed without them, theirs taken
    /// from `cache` where it holds them; those not seen let go of theirs.
    fn seen(&mut self, seen: &[u64], cache: &mut super::Cache) -> Vec<(u64, PathBuf, Ask)> {
        let mut asks = Vec::new();
        for (serial, thumb) in &mut self.thumbs {
            if !seen.contains(serial) {
                thumb.picture = None;
                if !thumb.decoding {
                    thumb.asked = None;
                }
                continue;
            }
            let Some(wanted) = thumb.box_for() else {
                continue;
            };
            if thumb.decoding || thumb.failed || thumb.asked == Some(wanted) {
                if let Some(asked) = thumb.asked.filter(|_| thumb.picture.is_some()) {
                    cache.thumb_drawn((*serial, asked));
                }
                continue;
            }
            thumb.asked = Some(wanted);
            if let Some((pixels, version)) = cache.get_thumb((*serial, wanted)) {
                let size = (pixels.width, pixels.height);
                thumb.picture = Some(picture(*serial, version, size, pixels.rgba));
                cache.thumb_drawn((*serial, wanted));
                continue;
            }
            thumb.decoding = true;
            let ask = Ask::Decode {
                max_width: wanted.0,
                max_height: wanted.1,
                frame: 0,
            };
            asks.push((thumb.slot, thumb.path.clone(), ask));
        }
        asks
    }
}

/// Thumbnail `serial`'s picture, of `size` pixels at `version`.
fn picture(
    serial: u64,
    version: u64,
    (width, height): (u32, u32),
    pixels: std::sync::Arc<[u8]>,
) -> PaneImage {
    PaneImage {
        id: THUMB_IDS | serial,
        version,
        keep: true,
        width,
        height,
        pixels,
    }
}

impl Images {
    /// The serial of the thumbnail of the file at `path`, and its size as shown, once read.
    pub(in crate::app) fn thumb_size(&self, path: &Path) -> Option<(u64, (u32, u32))> {
        let serial = *self.thumbs.serials.get(path)?;
        let Size::Read {
            width,
            height,
            turns,
            ..
        } = self.thumbs.thumbs.get(&serial)?.size
        else {
            return None;
        };
        let shown = if turns % 2 == 1 {
            (height, width)
        } else {
            (width, height)
        };
        Some((serial, shown))
    }

    /// Counts the thumbnails' sizes read, or not: a transcript whose count is behind fits its
    /// thumbnails again.
    pub(in crate::app) const fn thumbs_changed(&self) -> u64 {
        self.thumbs.changed
    }

    /// Thumbnail `serial` shows at `fit` pixels, after it is turned.
    pub(in crate::app) fn fit_thumb(&mut self, serial: u64, fit: (u32, u32)) {
        if let Some(thumb) = self.thumbs.thumbs.get_mut(&serial) {
            thumb.fit = Some(fit);
        }
    }
}

impl App {
    /// The keeper kept `names`, pictures of session `key`'s transcript: their sizes are read,
    /// the newest first.
    pub(in crate::app) fn pictures_kept(&mut self, key: SessionKey, names: Vec<String>) {
        let id = (self.hosting.table().get(key)).map(|session| session.id.clone());
        let directory = id
            .zip(images::root())
            .and_then(|(id, root)| images::session_directory(&root, &id));
        let Some(directory) = directory else {
            return;
        };
        let paths = names.iter().map(|name| directory.join(name)).collect();
        let Images {
            thumbs, next_slot, ..
        } = &mut self.images;
        thumbs.want(paths, next_slot);
        self.probe_thumbs();
    }

    /// Asks for the sizes to read next.
    pub(super) fn probe_thumbs(&mut self) {
        for (slot, path, ask) in self.images.thumbs.next_probes() {
            self.ask_image(slot, path, ask);
        }
    }

    /// Before a frame: the thumbnails with pixels, by serial, while they come to at most what
    /// `shown` bytes of image-mode's pictures leave of [`super::SHOWN_BUDGET`].
    pub(in crate::app) fn thumb_draws(&self, shown: u64, out: &mut HashMap<u64, ThumbDrawn>) {
        out.clear();
        let budget = super::SHOWN_BUDGET.saturating_sub(shown);
        let mut total = 0;
        for (serial, thumb) in &self.images.thumbs.thumbs {
            let (Some(image), Size::Read { turns, flipped, .. }) = (&thumb.picture, thumb.size)
            else {
                continue;
            };
            total += image.pixels.len() as u64;
            if total > budget {
                return;
            }
            let drawn = ThumbDrawn {
                image: image.clone(),
                turns,
                flipped,
            };
            out.insert(*serial, drawn);
        }
    }

    /// After a frame: `seen`, the thumbnails it showed, ask for their pixels; the others let go
    /// of theirs.
    pub(in crate::app) fn thumbs_seen(&mut self, seen: &[u64]) {
        let Images { thumbs, cache, .. } = &mut self.images;
        for (slot, path, ask) in thumbs.seen(seen, cache) {
            self.ask_image(slot, path, ask);
        }
    }
}

#[cfg(test)]
mod tests;
