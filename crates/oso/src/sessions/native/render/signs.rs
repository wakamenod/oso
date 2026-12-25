//! What is drawn as a picture in a session's rows (ADR 0355): the icon of a tool, over blanks, the
//! icon of the one file a call works on, over blanks before its path, and the mark of a call that
//! runs or failed, in place of its character.
//!
//! Must not depend on: the theme, the UI or a picture's shape; a [`Sign`] says what a place stands for,
//! and the host which picture and colour that has.
//!
//! - Only these functions put a sign in a row, at a byte of the text they add themselves. So nothing
//!   Claude or a tool says is ever drawn as one, whatever characters it holds.
//! - Rows drawn for no pictures (`[ui] marks = "text"`) have a character for each tool, and neither
//!   a file's icon nor its blanks.

use super::{Face, Icon, Rendered};

/// The blanks an icon stands over: two that it takes, and one that parts it from what follows.
const BLANKS: &str = "   ";

/// What one place of a row's text stands for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sign {
    /// What a tool does, over the first of its blanks.
    Tool(Icon),
    /// The file of this path, over the first of its blanks.
    File(String),
    /// How a call or thinking is going, whose mark is the character there; `runs` while it does,
    /// and does not wait for the person.
    State { runs: bool },
}

impl Rendered {
    /// A row with nothing in it yet, whose signs are drawn as pictures if `pictures`.
    pub(super) fn drawn_with(pictures: bool) -> Self {
        Self {
            signs: pictures.then(Vec::new),
            ..Self::default()
        }
    }

    /// The mark of a row that a call or a thought has, in `face`.
    pub(super) fn mark(&mut self, mark: &str, face: Face) {
        let at = self.text.len();
        if let Some(signs) = &mut self.signs
            && mark.starts_with(['…', '✗'])
        {
            signs.push((
                at,
                Sign::State {
                    runs: face == Face::Running,
                },
            ));
        }
        self.put(mark, Some(face));
    }

    /// The place of a tool's icon: its blanks, or `badge`, its character and a space.
    pub(super) fn tool_icon(&mut self, badge: &str, icon: Icon) {
        let at = self.text.len();
        let text = match &mut self.signs {
            Some(signs) => {
                signs.push((at, Sign::Tool(icon)));
                BLANKS
            }
            None => badge,
        };
        self.put(text, Some(Face::Icon(icon)));
    }

    /// The blanks of a thought's row where a tool's has its icon, so that their words are in line.
    pub(super) fn no_icon(&mut self) {
        self.put(if self.signs.is_some() { BLANKS } else { "  " }, None);
    }

    /// The icon of the file at `path`, before the path as the row shows it.
    pub(super) fn file_icon(&mut self, path: &str) {
        let at = self.text.len();
        if let Some(signs) = &mut self.signs {
            signs.push((at, Sign::File(path.to_owned())));
            self.put(BLANKS, None);
        }
    }
}

#[cfg(test)]
mod tests;
