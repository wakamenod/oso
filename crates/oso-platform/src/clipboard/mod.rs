//! The OS clipboard, read and written off the UI thread (ADR 0074).
//!
//! Must not depend on: `window` or any other module of this crate; the clipboard is a
//! thing of its own, beside the window layer.
//!
//! [`Clipboard::start`] starts two threads (`threads`). A worker owns the system's
//! clipboard and does what is asked of it in order; reading can wait on another process,
//! as the app that copied the text may be slow to hand it over. The front answers the
//! host: it gives each read an answer within [`READ_TIMEOUT`], [`Contents::NoAnswer`] if
//! the worker has none by then, so the host never waits longer, and holds writes while a
//! read is out. A read that comes while the worker is still on an earlier one is
//! answered at once with [`Contents::NoAnswer`], and a worker stuck past [`GIVE_UP`] is
//! left behind for a new one.
//!
//! The backend remembers the change count after its own last write, so a read first asks
//! only whether anything newer is there, and reads text only if so. Each write and each
//! text read gets a [`Fingerprint`]: its length and a hash keyed by a value made for this
//! clipboard, so the host can tell text that came back from another app without reading
//! it on the UI thread.
//!
//! An image is read on the same worker, for the host to save to a file ([`Clipboard::read_image`]):
//! the first of the types an API for models takes as they are, PNG, JPEG, GIF and WebP, else
//! TIFF, which macOS apps often put there alone. Its bytes are copied, never decoded here. An
//! image read waits up to [`GIVE_UP`] for its answer, as nothing waits on it.
//!
//! A write may ask to be cleared after a while, as a secret's is (ADR 0283): once that time
//! has passed, the clipboard is emptied if its change count is still the one that write left,
//! so a copy made since, by oso or another app, stays. Only the count is looked at, never what
//! the clipboard holds. [`Clipboard::clear_now`] does it at once, for an exit. Neither is
//! atomic: the system has no way to clear only if nothing changed, so a copy another app
//! makes in the moment between the look and the clear goes too.
//!
//! Whether the clipboard carries a type, such as the marker an app puts beside text it pastes
//! itself, is asked on the same worker ([`Clipboard::has_type`]): only the list of types is
//! looked at, never what they hold, and the answer comes within [`TYPE_TIMEOUT`], as a key waits
//! on it (ADR 0175).
//!
//! Nothing here logs or prints text or an image, and the types that carry them print only
//! their length.

use std::fmt;
use std::io;
use std::sync::mpsc::Sender;
use std::time::Duration;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(test, feature = "dev"))]
mod memory;
#[cfg(not(target_os = "macos"))]
mod none;
mod threads;

use threads::{Factory, Message, Timing, WriteJob};

#[cfg(any(test, feature = "dev"))]
pub use memory::MemoryClipboard;

/// How long a read may take before the host is told [`Contents::NoAnswer`].
pub const READ_TIMEOUT: Duration = Duration::from_millis(500);

/// How long a look at the clipboard's types may take before the host is told it has no answer
/// (ADR 0175).
pub const TYPE_TIMEOUT: Duration = Duration::from_millis(200);

/// How long a read may take before its worker is left behind and a new one takes over,
/// as Emacs's `x-selection-timeout`.
pub const GIVE_UP: Duration = Duration::from_secs(5);

/// The most bytes of an image a read takes, 32 MiB: a screenshot of a large screen as PNG is a
/// few MiB, and one as TIFF can be ten times that.
pub const MAX_IMAGE: usize = 32 << 20;

/// Which clipboard to use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The system's. On a system with no backend yet, there is none: a write does
    /// nothing, and a read finds nothing.
    System,
    /// One in memory, for tests and the end-to-end flows, so that they never touch the
    /// person's. Only dev builds have it.
    #[cfg(any(test, feature = "dev"))]
    Memory,
}

/// The length of a text and a keyed hash of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Fingerprint {
    /// The length in bytes.
    pub len: usize,
    /// The hash, keyed by a value that lives only in this clipboard.
    pub hash: u64,
}

/// What the clipboard held when the host asked.
#[derive(Clone, PartialEq, Eq)]
pub enum Contents {
    /// What this clipboard wrote last, with nothing newer from another app.
    Own,
    /// Text another app put there.
    Text {
        /// The text.
        text: String,
        /// The clipboard marks it concealed, as a password manager does.
        concealed: bool,
        /// Its fingerprint.
        fingerprint: Fingerprint,
    },
    /// No text, or no clipboard.
    Nothing,
    /// Text longer than the clipboard was started to read, or than this read asked for, which was
    /// not kept.
    TooLarge,
    /// No answer within [`READ_TIMEOUT`], or a read still running from before.
    NoAnswer,
}

impl fmt::Debug for Contents {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Own => f.write_str("Own"),
            // Never the text: it could reach a log.
            Self::Text {
                text, concealed, ..
            } => f
                .debug_struct("Text")
                .field("len", &text.len())
                .field("concealed", concealed)
                .finish_non_exhaustive(),
            Self::Nothing => f.write_str("Nothing"),
            Self::TooLarge => f.write_str("TooLarge"),
            Self::NoAnswer => f.write_str("NoAnswer"),
        }
    }
}

/// The type of an image on the clipboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageKind {
    /// PNG, `public.png` on macOS.
    Png,
    /// JPEG, `public.jpeg`.
    Jpeg,
    /// GIF, `com.compuserve.gif`.
    Gif,
    /// WebP, `org.webmproject.webp`.
    Webp,
    /// TIFF, `public.tiff`, which models' APIs do not take as it is.
    Tiff,
}

impl ImageKind {
    /// Every type, in the order a read prefers them.
    pub const ALL: [Self; 5] = [Self::Png, Self::Jpeg, Self::Gif, Self::Webp, Self::Tiff];

    /// The type's name in lower case, as `png` or `jpeg`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpeg",
            Self::Gif => "gif",
            Self::Webp => "webp",
            Self::Tiff => "tiff",
        }
    }

    /// The file name extension for an image of this type, in lower case.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Gif => "gif",
            Self::Webp => "webp",
            Self::Tiff => "tiff",
        }
    }
}

/// An image read from the clipboard: its type and its bytes, as the app that copied it gave
/// them.
#[derive(Clone, PartialEq, Eq)]
pub struct Image {
    /// Its type.
    pub kind: ImageKind,
    /// Its bytes, at most [`MAX_IMAGE`], never empty.
    pub bytes: Vec<u8>,
}

impl fmt::Debug for Image {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Never the bytes: they could reach a log.
        f.debug_struct("Image")
            .field("kind", &self.kind)
            .field("len", &self.bytes.len())
            .finish()
    }
}

/// What an image read found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImageContents {
    /// An image, of the first type there in the order the module gives.
    Image(Image),
    /// No image of a type it reads.
    Nothing,
    /// The clipboard is marked concealed, as a password manager marks its own, so nothing
    /// was read.
    Concealed,
    /// An image larger than [`MAX_IMAGE`], which was not kept.
    TooLarge,
    /// No answer within [`GIVE_UP`], a read still running from before, or another app wrote
    /// the clipboard during the read.
    NoAnswer,
    /// This system has no clipboard backend that reads images yet.
    Unsupported,
}

/// What the clipboard tells the host, from its own thread.
#[derive(Debug)]
pub enum Event {
    /// The text written for `id` is on the clipboard, with this fingerprint.
    Written {
        /// The id the host gave the write.
        id: u64,
        /// The text's fingerprint.
        fingerprint: Fingerprint,
    },
    /// The answer to a read.
    Read(Contents),
    /// The answer to an image read.
    Image(ImageContents),
    /// Whether the clipboard carries the type asked about: `None` with no answer within
    /// [`TYPE_TIMEOUT`], a read still running from before, or no clipboard. `Some(false)` while
    /// it holds what this clipboard wrote last.
    HasType(Option<bool>),
    /// A read did not return within [`GIVE_UP`]; a new worker has taken over.
    NotAnswering,
    /// What became of the clear the write `id` asked for, when its time came or on
    /// [`Clipboard::clear_now`] (ADR 0283).
    Cleared {
        /// The id the host gave the write.
        id: u64,
        /// The clipboard still held that write and was emptied. False if anything wrote it
        /// since, or this system has no clipboard to clear.
        cleared: bool,
    },
}

/// What a backend found on reading.
#[cfg_attr(
    not(any(target_os = "macos", test, feature = "dev")),
    expect(
        dead_code,
        reason = "only the macOS backend and the one in memory find text; Linux and Windows have none until their window layers (ADR 0074)"
    )
)]
enum Found {
    Text { text: String, concealed: bool },
    Nothing,
    TooLarge,
}

/// One system's clipboard. Its methods may wait on other processes, and run only on the
/// backend's thread.
trait Backend {
    /// A number that changes whenever anything writes the clipboard, if the system has
    /// one.
    fn change_count(&mut self) -> Option<i64>;
    /// Replaces what the clipboard holds with `text`, marked concealed for clipboard
    /// managers if `concealed`. Returns the change count after it.
    fn write(&mut self, text: &str, concealed: bool) -> Option<i64>;
    /// Reads the text, if there is any and it is at most `max` bytes.
    fn read(&mut self, max: usize) -> Found;
    /// Reads an image, if there is one of a type it reads and it is at most `max` bytes.
    /// [`ImageContents::NoAnswer`] when another app wrote the clipboard during the read.
    fn read_image(&mut self, max: usize) -> ImageContents;
    /// Whether the clipboard carries the type `name`, looking at its list of types alone; `None`
    /// with no clipboard.
    fn has_type(&mut self, name: &str) -> Option<bool>;
    /// Empties the clipboard. Returns the change count after it.
    fn clear(&mut self) -> Option<i64>;
}

/// Text a write computes on the backend's thread, so that joining it costs the UI thread
/// nothing.
pub type MakeText = Box<dyn FnOnce() -> String + Send>;

/// The host's handle on the clipboard. Dropping it ends the threads once the worker has
/// done what it was asked.
pub struct Clipboard {
    messages: Sender<Message>,
    #[cfg(any(test, feature = "dev"))]
    memory: Option<MemoryClipboard>,
}

impl fmt::Debug for Clipboard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Clipboard").finish_non_exhaustive()
    }
}

/// How long the front waits on a worker, as the host sees it.
const TIMING: Timing = Timing {
    answer: READ_TIMEOUT,
    types: TYPE_TIMEOUT,
    give_up: GIVE_UP,
};

impl Clipboard {
    /// Starts the clipboard's threads over `source`, reading at most `max_read` bytes of
    /// text. `report` gets every [`Event`], on another thread.
    ///
    /// # Errors
    ///
    /// When a thread cannot be started.
    pub fn start(
        source: Source,
        max_read: usize,
        report: impl Fn(Event) + Send + 'static,
    ) -> io::Result<Self> {
        match source {
            #[cfg(any(test, feature = "dev"))]
            Source::Memory => {
                let memory = MemoryClipboard::default();
                let shared = memory.clone();
                let make: Factory = Box::new(move || Box::new(shared.clone()));
                let mut clipboard = Self::spawn(make, max_read, TIMING, report)?;
                clipboard.memory = Some(memory);
                Ok(clipboard)
            }
            Source::System => Self::spawn(Box::new(system), max_read, TIMING, report),
        }
    }

    fn spawn(
        make: Factory,
        max_read: usize,
        timing: Timing,
        report: impl Fn(Event) + Send + 'static,
    ) -> io::Result<Self> {
        Ok(Self {
            messages: threads::start(make, max_read, timing, report)?,
            #[cfg(any(test, feature = "dev"))]
            memory: None,
        })
    }

    /// Puts the text `text` makes on the clipboard, marked concealed if `concealed`, and
    /// reports [`Event::Written`] with `id`. Writes happen in order, and one not yet
    /// started when a newer one comes is dropped, with no report.
    ///
    /// With `clear_after`, the clipboard is emptied that long after the write if it still
    /// holds it, and [`Event::Cleared`] says whether it did (ADR 0283). A newer write that
    /// reaches the clipboard drops the clear with no report, as the clipboard no longer
    /// holds this one.
    pub fn write(&self, id: u64, concealed: bool, clear_after: Option<Duration>, text: MakeText) {
        // A send fails only once the threads have ended, with the process.
        let _ = self.messages.send(Message::Write(WriteJob {
            id,
            concealed,
            clear_after,
            text,
        }));
    }

    /// Empties the clipboard at once if it still holds the write `id`, which asked to be
    /// cleared, after any write before this call, and reports [`Event::Cleared`] with `id`
    /// (ADR 0283). For an exit, which waits on the answer for a moment.
    pub fn clear_now(&self, id: u64) {
        let _ = self.messages.send(Message::ClearNow(id));
    }

    /// Reads the clipboard, and reports [`Event::Read`] within [`READ_TIMEOUT`].
    pub fn read(&self) {
        self.read_at_most(usize::MAX);
    }

    /// As [`Self::read`], of text of at most `max` bytes, if that is less than this clipboard was
    /// started to read. The system gives a text only whole, on the clipboard's own thread: a longer
    /// one is let go there once its length is known, and [`Contents::TooLarge`] is the answer.
    pub fn read_at_most(&self, max: usize) {
        let _ = self.messages.send(Message::Read(max));
    }

    /// Reads an image from the clipboard, and reports [`Event::Image`] within [`GIVE_UP`].
    /// A read while another, of text or an image, is out is answered at once with
    /// [`ImageContents::NoAnswer`].
    pub fn read_image(&self) {
        let _ = self.messages.send(Message::ReadImage);
    }

    /// Asks whether the clipboard carries the type `name`, and reports [`Event::HasType`] within
    /// [`TYPE_TIMEOUT`]. Nothing it holds is read (ADR 0175). A look while a read is out is
    /// answered at once with `None`.
    pub fn has_type(&self, name: &'static str) {
        let _ = self.messages.send(Message::HasType(name));
    }

    /// The clipboard in memory, if it was started over one.
    #[cfg(any(test, feature = "dev"))]
    pub fn memory(&self) -> Option<&MemoryClipboard> {
        self.memory.as_ref()
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        let _ = self.messages.send(Message::Close);
    }
}

#[cfg(target_os = "macos")]
fn system() -> Box<dyn Backend + Send> {
    Box::new(macos::Pasteboard)
}

#[cfg(not(target_os = "macos"))]
fn system() -> Box<dyn Backend + Send> {
    Box::new(none::NoClipboard)
}

#[cfg(test)]
mod clear_tests;
#[cfg(test)]
mod tests;
