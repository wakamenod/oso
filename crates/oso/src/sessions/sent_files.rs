//! The files a `SendUserFile` call of a native session sends the person (ADR 0318): each one
//! checked, and a picture read, on `oso-sent-files`, a thread of its own, one call at a time.
//! What it found goes back as the call's pictures and cards, a picture with its bytes, for the
//! images' keeper to keep.
//!
//! Must not depend on: `app`, the UI thread, the keeper's thread or a decoder; only a file's
//! leading bytes are looked at.
//!
//! - A call whose result came live is read. The checks, in order, the first that fails giving
//!   the card's reason: not on another computer or a device, also through a link; not a name
//!   that may hold secrets, nor where it leads; a regular file, with no link at its last name,
//!   opened without waiting; this user's; with `attach`, a card and nothing read; a picture by its
//!   leading bytes, PNG, JPEG, GIF or WebP, else a card and nothing more read; at most
//!   [`MAX_IMAGE`] bytes, and at most [`MAX_CALL`] for the call's pictures in all.
//! - A relative path is taken from the session's directory; `~` is not expanded.
//! - A call of a turn read from the transcript reads no file: each of its pictures is the copy
//!   kept then, looked for by its name, or a card. Which file was no picture is not recorded, so
//!   a card says "no longer kept" by the path's extension alone.
//! - What goes wrong says no path in the log.

use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Sender};
use std::thread;

use oso_core::buffer::{Buffer, ImageFormat};
use oso_platform::clipboard::ImageKind;

use super::driver::claude::wire::images::{
    Image, Images, KEPT, MAX_IMAGE, SentFrom, Source, Why, sent_name,
};
use super::driver::claude::wire::tools::Sent;
use super::paths::{self, Unresolved};

/// The most bytes of pictures one call reads, in all.
pub const MAX_CALL: usize = 64 << 20;

/// The leading bytes read to tell a picture.
const LEADING: usize = 16;

/// The extensions a path that was a picture may have, for a card of a turn read from the
/// transcript.
const PICTURE_EXTENSIONS: [&str; 5] = ["png", "jpg", "jpeg", "gif", "webp"];

/// What to read of one `SendUserFile` call.
#[derive(Clone, Debug)]
pub struct Job {
    /// The call's id, which names the kept copies.
    pub id: String,
    pub sent: Sent,
    /// The session's directory, for a relative path.
    pub directory: PathBuf,
    /// The session's private directory of kept pictures, where a turn read from the transcript
    /// finds them.
    pub kept: Option<PathBuf>,
    /// Its result came live: the files are read. Else only the kept copies are looked for.
    pub live: bool,
}

/// What is told what one job found, on the reader's thread: the call's id and its files.
pub type Done = Box<dyn FnOnce(String, Images) + Send>;

/// The thread that reads the files, one call after another. It starts with its first job, and a
/// new one takes over from one that ended.
#[derive(Default)]
pub struct Reader(Option<Sender<(Job, Done)>>);

impl std::fmt::Debug for Reader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reader").finish_non_exhaustive()
    }
}

impl Reader {
    /// Reads `job`'s files, then calls `done` with what it found, on the reader's thread. Nothing
    /// is told if no thread could start, which is logged.
    pub fn read(&mut self, job: Job, done: Done) {
        let work = match &self.0 {
            Some(jobs) => match jobs.send((job, done)) {
                Ok(()) => return,
                // Its thread ended, with a panic: a new one takes over.
                Err(back) => back.0,
            },
            None => (job, done),
        };
        let (jobs, inbox) = mpsc::channel::<(Job, Done)>();
        let started = thread::Builder::new()
            .name("oso-sent-files".into())
            .spawn(move || {
                for (job, done) in inbox {
                    let found = read(&job);
                    done(job.id, found);
                }
            });
        if let Err(e) = started {
            log::warn!("could not start the thread that reads sent files: {e}");
            self.0 = None;
            return;
        }
        let _ = jobs.send(work);
        self.0 = Some(jobs);
    }
}

/// What `job`'s files are: a picture, with its bytes if it was read live, or a card each.
pub fn read(job: &Job) -> Images {
    let mut budget = MAX_CALL;
    let mut found = Images {
        read: Vec::with_capacity(job.sent.files.len()),
        unread: job.sent.more,
        at_point: Default::default(),
    };
    for (n, path) in job.sent.files.iter().enumerate() {
        let (source, name, bytes) = if job.live {
            read_one(job, n, path, &mut budget)
        } else {
            kept_one(job, n, path)
        };
        found.read.push(Image {
            source,
            name,
            bytes,
            sent: Some(Box::new(SentFrom {
                path: path.clone(),
                caption: job.sent.caption.clone().filter(|_| n == 0),
            })),
        });
    }
    found
}

/// What a picture or a card is made of: its source, its kept name and its bytes.
type Found = (Source, Option<String>, Option<Arc<[u8]>>);

/// A card of a file of `len` bytes, if looked at, for `why`, if a check said.
fn card(len: Option<u64>, why: Option<Why>) -> Found {
    (Source::File { len, why }, None, None)
}

/// The `n`th file of `job`, at `written`, checked and, if a picture, read, within `budget`.
fn read_one(job: &Job, n: usize, written: &str, budget: &mut usize) -> Found {
    let path = job.directory.join(written);
    let leads = match paths::resolve(&path) {
        Ok(leads) => leads,
        Err(Unresolved::Elsewhere) => return card(None, Some(Why::Elsewhere)),
        Err(Unresolved::Missing) => return card(None, Some(Why::NotFound)),
    };
    if Buffer::name_may_hold_secrets(&path) || Buffer::name_may_hold_secrets(&leads) {
        return card(None, Some(Why::Secret));
    }
    let (mut file, metadata) = match oso_platform::file_meta::open_regular_here(&path) {
        Ok(Some(opened)) => opened,
        Ok(None) => return card(None, Some(Why::NotRegular)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return card(None, Some(Why::NotFound)),
        Err(e) => {
            log::warn!("a sent file could not be opened: {e}");
            return card(None, Some(Why::NotRead));
        }
    };
    if !oso_platform::privacy::is_this_users(&metadata) {
        return card(None, Some(Why::NotTheirs));
    }
    let len = metadata.len();
    if job.sent.attach {
        return card(Some(len), None);
    }
    let mut bytes = Vec::new();
    if let Err(e) = (&mut file).take(LEADING as u64).read_to_end(&mut bytes) {
        log::warn!("a sent file could not be read: {e}");
        return card(Some(len), Some(Why::NotRead));
    }
    let Some(kind) = ImageFormat::of_leading_bytes(&bytes).and_then(kept_kind) else {
        return card(Some(len), None);
    };
    if len > MAX_IMAGE as u64 {
        return card(Some(len), Some(Why::TooLarge));
    }
    if len > *budget as u64 {
        return card(Some(len), Some(Why::TooManyBytes));
    }
    match read_rest(&mut file, bytes, (*budget).min(MAX_IMAGE)) {
        Ok(bytes) => {
            *budget -= bytes.len();
            let name = sent_name(&job.id, n, kind);
            let len = bytes.len();
            // A picture with no name to keep it under is not held.
            let bytes = name.is_some().then(|| Arc::from(bytes));
            (Source::Data { kind, len }, name, bytes)
        }
        // It grew past the limit since it was looked at.
        Err(e) if e.kind() == io::ErrorKind::FileTooLarge => card(Some(len), Some(Why::TooLarge)),
        Err(e) => {
            log::warn!("a sent file could not be read: {e}");
            card(Some(len), Some(Why::NotRead))
        }
    }
}

/// The rest of `file` after `bytes`, its leading ones, at most `max` bytes in all.
fn read_rest(file: &mut File, mut bytes: Vec<u8>, max: usize) -> io::Result<Vec<u8>> {
    let room = (max + 1).saturating_sub(bytes.len());
    file.take(room as u64).read_to_end(&mut bytes)?;
    if bytes.len() > max {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    Ok(bytes)
}

/// The kept type a picture of `format` is kept as, of those a transcript keeps.
fn kept_kind(format: ImageFormat) -> Option<ImageKind> {
    KEPT.into_iter().find(|kind| kind.name() == format.name())
}

/// The `n`th file of `job`, of a turn read from the transcript, at `written`: the copy kept
/// then, if it is there, or a card. Nothing at `written` is looked at.
fn kept_one(job: &Job, n: usize, written: &str) -> Found {
    if job.sent.attach {
        return card(None, None);
    }
    let copy = (job.kept.as_deref()).and_then(|kept| {
        KEPT.into_iter().find_map(|kind| {
            let name = sent_name(&job.id, n, kind)?;
            let metadata = std::fs::symlink_metadata(kept.join(&name)).ok()?;
            metadata.is_file().then(|| {
                let len = usize::try_from(metadata.len()).unwrap_or(usize::MAX);
                (Source::Data { kind, len }, Some(name), None)
            })
        })
    });
    copy.unwrap_or_else(|| {
        let picture = Path::new(written)
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| {
                PICTURE_EXTENSIONS
                    .iter()
                    .any(|known| extension.eq_ignore_ascii_case(known))
            });
        card(None, picture.then_some(Why::NoLongerKept))
    })
}

#[cfg(test)]
mod tests;
