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
//!
//! Its modeline says what the host sets in a [`PageLine`]: the words oso chose, then the page's
//! site, its path and its title, which the modeline fits to its cells (`editor::status`). Its
//! header says them in an order of its own (ADR 0328).

use super::{Buffer, Mode};

/// What a page buffer's modeline says after `Page` (ADR 0206, B2c). oso's own words come from
/// `mark` and `security`, which the modeline writes itself, so that no site's text can stand
/// for them; the site's are in `origin`, `path` and `title`, which the host cleaned: no
/// control, bidi or invisible character. The modeline shows them in this order (ADR 0313);
/// narrowed, `title` gives way first, then the downloads' percent, then `path`, then the
/// buffer's name, then `zoom`, then `origin`, and oso's words, `loading`, `keys` and the
/// downloads' count never go.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageLine {
    pub mark: PageMark,
    pub security: PageSecurity,
    /// Its site, as `github.com`, `127.0.0.1:8765` or `data:`, or nothing. It shows
    /// whole, or `…` in its place: a part of it could be another site's name.
    pub origin: String,
    /// The rest of its address after `origin`, `/a/b?c#d`, or nothing. Cut, it keeps its start.
    pub path: String,
    /// The page's title, or nothing; it gives way first.
    pub title: String,
    /// How far it has loaded, in percent, while it loads.
    pub loading: Option<u8>,
    /// Where the keys go, said only for the page the selected window shows (ADR 0313).
    pub keys: PageKeys,
    /// The page's zoom in percent, only when it is not 100 (ADR 0313).
    pub zoom: Option<u16>,
    /// The frame's downloads under way, said only for the page the selected window shows
    /// (ADR 0313).
    pub downloads: Option<PageDownloads>,
}

/// The frame's downloads under way, as a page's modeline says them last: `↓2 45%`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PageDownloads {
    /// How many; never dropped.
    pub count: u32,
    /// How far they have come together, in percent, when their sizes are known; it gives way
    /// after the title.
    pub percent: Option<u8>,
}

/// Whose page it is, as its modeline says first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PageMark {
    /// The person's: nothing.
    #[default]
    Own,
    /// An agent's own page (B6a): `agent`.
    Agent,
    /// The person's page lent to an agent (B6c): `lent`.
    Lent,
    /// The person's page that every agent may read unlent, as `[browser] agent_read_sites`
    /// lets (ADR 0293): `read`.
    Read,
}

/// What its modeline says of its address's security.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PageSecurity {
    /// Nothing, as for `about:blank`.
    #[default]
    Unsaid,
    /// `https`.
    Https,
    /// `not secure`, for `http:` and `data:`.
    NotSecure,
    /// `certificate refused` (B4d).
    CertificateRefused,
    /// `failed`: its main frame's last load failed (ADR 0313).
    Failed,
    /// `ended`: its renderer ended (ADR 0313).
    Ended,
}

/// Where the keys typed over a page go, as its modeline says last (ADR 0313).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PageKeys {
    /// Nothing: the page is not in the selected window.
    #[default]
    Unsaid,
    /// `field`: to a field in the page one types in, all but oso's kept keys.
    Field,
    /// `page`: oso's page keys, and the rest to the page.
    Page,
    /// `oso`: to oso, as a prompt, link hints, a menu, a key sequence or a prefix argument
    /// holds them, or the page does not have the keyboard.
    Oso,
    /// `C-q`: the next key goes to the page as it is.
    Quoted,
}

impl PageKeys {
    /// What the modeline says.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Unsaid => "",
            Self::Field => "field",
            Self::Page => "page",
            Self::Oso => "oso",
            Self::Quoted => "C-q",
        }
    }
}

impl PageMark {
    /// What the modeline says.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Own => "",
            Self::Agent => "agent",
            Self::Lent => "lent",
            Self::Read => "read",
        }
    }
}

impl PageSecurity {
    /// What the modeline says.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Unsaid => "",
            Self::Https => "https",
            Self::NotSecure => "not secure",
            Self::CertificateRefused => "certificate refused",
            Self::Failed => "failed",
            Self::Ended => "ended",
        }
    }
}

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

    /// What its modeline says after `Page`, once the host set it.
    pub fn page_line(&self) -> Option<&PageLine> {
        self.notes.page.as_deref()
    }

    pub(crate) fn set_page_line(&mut self, line: PageLine) {
        self.notes.page = Some(Box::new(line));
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
