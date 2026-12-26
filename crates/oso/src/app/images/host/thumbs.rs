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
//! - A thumbnail the last frame did not show lets go of its pixels; the cache may keep them,
//!   and once shown again a frame is drawn for those it gives.
//! - An animated GIF or WebP shows its first frame, still.
//! - The inline images of an Org or Markdown buffer (ADR 0246, PR 8) are thumbnails too, each
//!   buffer's apart from a transcript's and from another buffer's, as each fits them to its own
//!   windows: a file is a thumbnail of each owner that shows it.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};

use oso_render::PaneImage;
use oso_view::client::{Answer, Ask};

use super::super::super::App;
use super::super::super::draw::{THUMB_IDS, ThumbDrawn};
use super::super::super::inline_images::InlineSize;
use super::super::cache::Pixels;
use super::super::transform::orientation;
use super::Images;
use crate::sessions::images;
use crate::sessions::worker::SessionKey;

/// The sizes read at once.
const PROBES: usize = 4;

/// The owner of a native session's transcript's thumbnails; a buffer's inline images are
/// owned by its id plus one.
const TRANSCRIPT: u64 = 0;

/// The thumbnails, by their files.
#[derive(Default)]
pub(in crate::app) struct Thumbs {
    /// Each thumbnail's serial, by its owner and its file.
    serials: HashMap<(u64, PathBuf), u64>,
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
    owner: u64,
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

    /// Reads the sizes of the files at `paths`, given oldest first, before those waiting, as
    /// `owner`'s thumbnails.
    fn want(&mut self, owner: u64, paths: Vec<PathBuf>, next_slot: &mut u64) {
        for path in paths {
            if self.serials.contains_key(&(owner, path.clone())) {
                continue;
            }
            let serial = self.next;
            self.next += 1;
            let slot = *next_slot;
            *next_slot += 1;
            self.serials.insert((owner, path.clone()), serial);
            self.slots.insert(slot, serial);
            self.thumbs.insert(
                serial,
                Thumb {
                    owner,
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

    /// The files at `paths` are not there to read: `owner`'s thumbnails of no size.
    fn lost(&mut self, owner: u64, paths: Vec<PathBuf>, next_slot: &mut u64) {
        let first = self.next;
        self.want(owner, paths, next_slot);
        // The newest wait first.
        for serial in first..self.next {
            self.waiting.retain(|waits| *waits != serial);
            if let Some(thumb) = self.thumbs.get_mut(&serial) {
                thumb.size = Size::Failed;
                self.changed += 1;
            }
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
            // An inline image whose pixels cannot be read loses its block.
            self.changed += 1;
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
            self.changed += 1;
        }
    }

    /// Forgets `owner`'s thumbnails, their sizes and pixels, so that its files are read again
    /// when asked: answers still to come for them are dropped.
    fn forget(&mut self, owner: u64) {
        let gone: Vec<u64> = (self.thumbs.iter())
            .filter(|(_, thumb)| thumb.owner == owner)
            .map(|(serial, _)| *serial)
            .collect();
        for serial in gone {
            let Some(thumb) = self.thumbs.remove(&serial) else {
                continue;
            };
            if thumb.size == Size::Probing {
                self.probing = self.probing.saturating_sub(1);
            }
            self.slots.remove(&thumb.slot);
            self.serials.remove(&(owner, thumb.path));
        }
        self.waiting
            .retain(|serial| self.thumbs.contains_key(serial));
    }

    /// How many of `serials` have their pixels.
    fn with_pixels(&self, serials: &[u64]) -> usize {
        (serials.iter())
            .filter(|serial| (self.thumbs.get(serial)).is_some_and(|thumb| thumb.picture.is_some()))
            .count()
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
    /// The serial of the thumbnail of the file at `path`, and its size as shown, once its size
    /// was read, or could not be.
    pub(in crate::app) fn thumb_size(&self, path: &Path) -> Option<(u64, Option<(u32, u32)>)> {
        let serial = *self.thumbs.serials.get(&(TRANSCRIPT, path.to_path_buf()))?;
        match self.thumbs.thumbs.get(&serial)?.size {
            Size::Waiting | Size::Probing => None,
            Size::Failed => Some((serial, None)),
            Size::Read {
                width,
                height,
                turns,
                ..
            } => {
                let shown = if turns % 2 == 1 {
                    (height, width)
                } else {
                    (width, height)
                };
                Some((serial, Some(shown)))
            }
        }
    }

    /// Counts the thumbnails' sizes read, or not: a transcript whose count is behind fits its
    /// thumbnails again.
    pub(in crate::app) const fn thumbs_changed(&self) -> u64 {
        self.thumbs.changed
    }

    /// What is known of the picture at `path` as an inline image of `owner`'s: its serial and
    /// its size as shown once read, or failed where its size or its pixels could not be read.
    pub(in crate::app) fn inline_size(&self, owner: u64, path: &Path) -> InlineSize {
        let Some(serial) = self.thumbs.serials.get(&(owner, path.to_path_buf())) else {
            return InlineSize::Unasked;
        };
        let Some(thumb) = self.thumbs.thumbs.get(serial) else {
            return InlineSize::Unasked;
        };
        match thumb.size {
            Size::Waiting | Size::Probing => InlineSize::Waiting,
            Size::Failed => InlineSize::Failed,
            Size::Read { .. } if thumb.failed => InlineSize::Failed,
            Size::Read {
                width,
                height,
                turns,
                ..
            } => InlineSize::Read {
                serial: *serial,
                size: if turns % 2 == 1 {
                    (height, width)
                } else {
                    (width, height)
                },
            },
        }
    }

    /// Whether the picture at `path`, an inline image of `owner`'s, has its pixels.
    pub(in crate::app) fn inline_decoded(&self, owner: u64, path: &Path) -> bool {
        (self.thumbs.serials.get(&(owner, path.to_path_buf())))
            .and_then(|serial| self.thumbs.thumbs.get(serial))
            .is_some_and(|thumb| thumb.picture.is_some())
    }

    /// Forgets `owner`'s inline images, so that its pictures are read again when asked.
    pub(in crate::app) fn forget_inline(&mut self, owner: u64) {
        self.thumbs.forget(owner);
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
    /// the newest first. Those of `lost` it could not keep, so they are not opened.
    pub(in crate::app) fn pictures_kept(
        &mut self,
        key: SessionKey,
        names: Vec<String>,
        lost: Vec<String>,
    ) {
        let id = (self.hosting.table().get(key)).map(|session| session.id.clone());
        let directory = id
            .zip(images::root())
            .and_then(|(id, root)| images::session_directory(&root, &id));
        let Some(directory) = directory else {
            return;
        };
        let paths = |names: &[String]| names.iter().map(|name| directory.join(name)).collect();
        let Images {
            thumbs, next_slot, ..
        } = &mut self.images;
        thumbs.want(TRANSCRIPT, paths(&names), next_slot);
        thumbs.lost(TRANSCRIPT, paths(&lost), next_slot);
        self.probe_thumbs();
    }

    /// Reads the sizes of the pictures at `paths`, inline images of `owner`'s, in order.
    pub(in crate::app) fn want_inline(&mut self, owner: u64, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        let Images {
            thumbs, next_slot, ..
        } = &mut self.images;
        thumbs.want(owner, paths, next_slot);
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
            // As fitted, which an inline image may be larger than its pixels; else its pixels.
            let shown = thumb.fit.unwrap_or(match turns % 2 {
                1 => (image.height, image.width),
                _ => (image.width, image.height),
            });
            total += image.pixels.len() as u64;
            if total > budget {
                return;
            }
            let drawn = ThumbDrawn {
                image: image.clone(),
                turns,
                flipped,
                shown,
                faded: 0.0,
            };
            out.insert(*serial, drawn);
        }
    }

    /// After a frame: `seen`, the thumbnails it showed, ask for their pixels; the others let go
    /// of theirs.
    pub(in crate::app) fn thumbs_seen(&mut self, seen: &[u64]) {
        let Images { thumbs, cache, .. } = &mut self.images;
        let had = thumbs.with_pixels(seen);
        let asks = thumbs.seen(seen, cache);
        // Pixels the cache gave show in the next frame, which no answer asks for.
        let cached = self.images.thumbs.with_pixels(seen) > had;
        for (slot, path, ask) in asks {
            self.ask_image(slot, path, ask);
        }
        if cached {
            self.request_redraw();
        }
    }
}

#[cfg(test)]
mod tests;
