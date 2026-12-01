//! A web page's buffer (ADR 0206, B2): a buffer of kind `Page`, whose browser the tip crate
//! maps to its id. Its text is what the host says of the page, its title, its address and how
//! it goes, which shows where the page's view does not.
//!
//! Must not depend on: `window`, `editor` or `command`.
//!
//! It visits no file, so it is never saved, copied in an emergency or counted as unsaved, and
//! its text is not carried over a restart as text. It is read-only, keeps no undo record, its
//! mode is `Page`, and the agent channel does not read it: its title is a page's own text
//! (ADR 0206, B6).

use super::{Buffer, Mode};

impl Buffer {
    /// An empty web page's buffer called `name`.
    pub(crate) fn page(name: impl Into<String>) -> Self {
        Self {
            page: true,
            mode: Mode::Page,
            no_history: true,
            withheld_from_agents: true,
            ..Self::new(name)
        }
    }

    /// Whether this is a web page's buffer.
    pub fn is_page(&self) -> bool {
        self.page
    }
}

#[cfg(test)]
mod tests {
    use crate::buffer::{Buffer, Mode, ReadOnly};

    #[test]
    fn a_page_s_buffer_is_read_only_and_withheld() {
        let buffer = Buffer::page("*web: example.com*");
        assert!(buffer.is_page());
        assert_eq!(buffer.read_only(), Some(ReadOnly::Page));
        assert_eq!(buffer.mode(), Mode::Page);
        assert!(buffer.withheld_from_agents());
        assert!(buffer.path().is_none());
        assert!(!Buffer::new("x").is_page());
    }
}
