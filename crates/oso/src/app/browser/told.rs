//! What the browser's threads tell the UI thread: the updater's, the loader's, the ones that read
//! and decode what pages gave, and CEF itself.
//!
//! Must not depend on: what is done about it.

use oso_browser::{Event, update};

use super::{Echo, Loaded, agent, downloads, questions, shots, text};
use crate::app::browser_update::{FontEvent, InstallEvent, Looked};

/// What a thread tells the UI thread of the browser.
#[derive(Debug)]
pub enum Told {
    /// The updater looked for a new CEF build (ADR 0206, step B7), new versions of the extensions
    /// (B5) and, in a dist, a newer dist (ADR 0212).
    Update(Box<Looked>),
    /// How far the updater is with a build it fetches, or that it fetches none now (ADR 0212).
    Progress(Option<update::Progress>),
    /// The updater's thread ended.
    UpdaterEnded,
    /// An install moved, or what the updater found asks about one (step B7b).
    Install(InstallEvent),
    /// Something about the font of the theme in use (ADR 0377).
    Font(FontEvent),
    /// The loading thread checked and loaded CEF's framework, or could not, and why.
    Loaded(Box<Result<Loaded, String>>),
    /// The loading thread still waits for the instance before, this process id, to go.
    WaitsForBefore(u32),
    /// CEF told something.
    Cef(Event),
    /// A page's snapshot was read and decoded (B3c).
    Shot(Box<shots::Decoded>),
    /// A thread checked a file given to a page's chooser (B4e).
    FileChecked(questions::files::Checked),
    /// A thread chose a place for a download, or could not (B4d).
    DownloadPlaced(downloads::Placed),
    /// A page's text was read and built, or why it could not be (B4c).
    PageText(Result<Box<text::Built>, &'static str>),
    /// An agent's page's text or tree was read and shaped, or why it could not be (B6a).
    AgentRead(Box<agent::Done>),
    /// A site's page opened in Brave, or did not, as the echo area says it (B4f), and how.
    Brave { said: String, echo: Echo },
    /// The person's own extensions' packages, verified, each by its name (ADR 0311, O3).
    OwnVerified(Vec<(String, Result<(), String>)>),
    /// The restart's thread is about to swap a CEF build into `oso.app`: CEF is to end first,
    /// and the answer says whether it did (B2).
    EndForSwap(std::sync::mpsc::Sender<Result<(), String>>),
}
