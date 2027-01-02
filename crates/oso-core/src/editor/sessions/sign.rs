//! The sign of what waits for the person (ADR 0121, ADR 0315, as amended): who waits, for what, how many
//! more do, and the key that goes there; or, with nothing waiting, who told them something (ADR 0393). The host says who; every row that shows the sign says the same.
//!
//! Must not depend on: how a row lays it out or drops parts of it.

use super::super::Editor;
use crate::display_map::escape;
use crate::minibuffer::cut_to;

/// The cells of a name before it is cut.
const NAME_CELLS: usize = 24;

/// The key that goes to what waits.
const KEY: &str = "C-c C-j";

/// What a sign is of, which its mark and its colours say.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SignKind {
    /// Something waits for an answer.
    #[default]
    Waits,
    /// A session told the person something, and waits for no answer: `failed` if that something did.
    Told { failed: bool },
}

/// What waits for the person or was told them, or nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WaitSign {
    name: String,
    word: &'static str,
    count: usize,
    kind: SignKind,
    more: String,
    total: String,
    text: String,
    dark: bool,
}

impl WaitSign {
    /// The sign that `count` wait, the next of them `name`, for `word`: `approval`, `asks`. A name can come from
    /// outside oso: what would break the row, reorder it or not show in it is taken out, and `?` stands for a
    /// name with nothing left.
    pub fn new(name: &str, word: &'static str, count: usize) -> Self {
        if count == 0 {
            return Self::default();
        }
        let mut shown: String = name.chars().filter(|&c| escape(c).is_none()).collect();
        if shown.trim().is_empty() {
            shown = "?".to_owned();
        }
        let (kept, cut) = cut_to(&shown, NAME_CELLS);
        let name = format!("{kept}{cut}");
        let more = match count - 1 {
            0 => String::new(),
            more => format!(" · +{more}"),
        };
        Self {
            text: format!("{name} {word}{more} · {KEY}  "),
            name,
            word,
            count,
            kind: SignKind::Waits,
            more,
            total: count.to_string(),
            dark: false,
        }
    }

    /// The sign that `count` sessions told the person something they have not seen, the next to go to
    /// `name`, whose thing failed if `failed`.
    pub fn told(name: &str, failed: bool, count: usize) -> Self {
        let word = if failed { "failed" } else { "tells you" };
        let sign = Self::new(name, word, count);
        match sign.is_empty() {
            true => sign,
            false => Self {
                kind: SignKind::Told { failed },
                ..sign
            },
        }
    }

    pub fn kind(&self) -> SignKind {
        self.kind
    }

    /// The same, its mark blinked off if `dark`.
    #[must_use]
    pub fn blinked(self, dark: bool) -> Self {
        Self {
            dark: dark && self.count > 0,
            ..self
        }
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub fn count(&self) -> usize {
        self.count
    }

    pub fn is_dark(&self) -> bool {
        self.dark
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn word(&self) -> &'static str {
        self.word
    }

    /// ` · +2` where two more wait, or nothing.
    pub fn more(&self) -> &str {
        &self.more
    }

    /// How many wait, for a row with no room for the name.
    pub fn total(&self) -> &str {
        &self.total
    }

    pub fn key(&self) -> &'static str {
        KEY
    }

    /// Its mark, with the blank after it.
    pub fn mark(&self) -> &'static str {
        match self.kind {
            _ if self.is_empty() => "",
            SignKind::Waits => "⚠ ",
            SignKind::Told { failed: false } => "✓ ",
            SignKind::Told { failed: true } => "✗ ",
        }
    }

    /// The mark as it is drawn: blanks as wide while it blinks off, so nothing after it moves.
    pub fn mark_drawn(&self) -> &'static str {
        if self.dark { "  " } else { self.mark() }
    }

    /// All of it after the mark, in one line, with the gap after it.
    pub fn text(&self) -> &str {
        &self.text
    }
}

impl Editor {
    /// Sets what waits for the person, for the selected window's status. The host asks for a frame
    /// itself.
    pub fn set_wait_sign(&mut self, sign: WaitSign) {
        self.sessions.sign = sign;
    }

    /// What waits for the person, as last set.
    pub fn wait_sign(&self) -> &WaitSign {
        &self.sessions.sign
    }
}

#[cfg(test)]
mod tests {
    use super::{SignKind, WaitSign};
    use crate::minibuffer::cells_of;

    #[test]
    fn it_says_who_waits_for_what_how_many_more_and_the_key() {
        let whole = |sign: &WaitSign| format!("{}{}", sign.mark(), sign.text());
        let one = WaitSign::new("fix-login", "approval", 1);
        assert_eq!(whole(&one), "⚠ fix-login approval · C-c C-j  ");
        let three = WaitSign::new("fix-login", "approval", 3);
        assert_eq!(whole(&three), "⚠ fix-login approval · +2 · C-c C-j  ");
        assert_eq!(three.total(), "3");
        let none = WaitSign::new("", "", 0).blinked(true);
        assert_eq!((whole(&none).as_str(), none), ("", WaitSign::default()));
    }

    /// Another mark and another word than what waits has, so that no colour is needed to tell them apart.
    #[test]
    fn what_was_told_has_a_mark_and_a_word_of_its_own() {
        let whole = |sign: &WaitSign| format!("{}{}", sign.mark(), sign.text());
        let done = WaitSign::told("make-dist", false, 1);
        assert_eq!(whole(&done), "✓ make-dist tells you · C-c C-j  ");
        assert_eq!(done.kind(), SignKind::Told { failed: false });
        let failed = WaitSign::told("make-dist", true, 3);
        assert_eq!(whole(&failed), "✗ make-dist failed · +2 · C-c C-j  ");
        assert_eq!(WaitSign::told("make-dist", true, 0), WaitSign::default());
    }

    #[test]
    fn it_blinks_off_in_the_same_cells_and_keeps_its_words() {
        let lit = WaitSign::new("fix-login", "approval", 1);
        let dark = lit.clone().blinked(true);
        assert_eq!(cells_of(dark.mark_drawn()), cells_of(lit.mark_drawn()));
        assert_eq!((dark.mark_drawn(), lit.mark_drawn()), ("  ", "⚠ "));
        assert_eq!((dark.mark(), dark.text()), (lit.mark(), lit.text()));
        assert_eq!(dark.blinked(false), lit);
    }

    #[test]
    fn a_name_cannot_break_reorder_or_hide_in_the_row() {
        // A line's end, a control, a bidi override and isolate, a zero-width space and a tag character.
        let sign = WaitSign::new(
            "fix\n\u{1b}[2J\u{202e}-lo\u{2066}g\u{200b}i\u{e0041}n",
            "approval",
            2,
        );
        assert_eq!(sign.name(), "fix[2J-login");
        assert_eq!(sign.text(), "fix[2J-login approval · +1 · C-c C-j  ");
        let hidden = WaitSign::new("\u{2067}\u{e0041}\u{feff} ", "approval", 1);
        assert_eq!(hidden.text(), "? approval · C-c C-j  ");
    }

    #[test]
    fn a_long_name_is_cut() {
        let sign = WaitSign::new(&"名前".repeat(20), "question", 1);
        assert!(cells_of(sign.name()) <= 24 && sign.name().ends_with('…'));
    }
}
