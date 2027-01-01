//! The echo area's line taken out and put back (ADR 0292): a command the agent runs on a space
//! out of sight says nothing in the person's echo area, and the agent hears what it said.
//!
//! Must not depend on: `command`, `keymap`, or the host's window, threads or I/O.

use std::fmt;

use super::Editor;
use super::messages::Echo;

/// The echo area's line, and the news that waits behind it, taken out by [`Editor::keep_echo`] to be put back by
/// [`Editor::put_back_echo`]: a command the agent runs on a space out of sight says nothing in
/// the person's echo area (ADR 0292).
pub struct KeptEcho(Option<Echo>, Option<Echo>);

impl fmt::Debug for KeptEcho {
    /// Whether it holds a line, and none of its text, which may come from around a buffer that
    /// holds secrets.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeptEcho")
            .field("holds", &(self.0.is_some() || self.1.is_some()))
            .finish()
    }
}

impl Editor {
    /// Takes the echo area's line out, leaving it empty, to be put back with
    /// [`Editor::put_back_echo`] (ADR 0292).
    pub fn keep_echo(&mut self) -> KeptEcho {
        KeptEcho(self.echo.line.take(), self.echo.news.take())
    }

    /// Puts back the line [`Editor::keep_echo`] took out, in place of what was said since.
    /// Returns what was said since, unless it is withheld from the control socket and the
    /// agent channel.
    pub fn put_back_echo(&mut self, kept: KeptEcho) -> Option<String> {
        let news = std::mem::replace(&mut self.echo.news, kept.1);
        let said = std::mem::replace(&mut self.echo.line, kept.0).or(news);
        said.filter(|echo| !echo.withheld).map(|echo| echo.text)
    }
}
