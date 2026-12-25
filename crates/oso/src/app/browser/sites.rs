//! Where oso's own words name a site: it shows whole or, with no room, `…` in its place, never
//! a part, as `bank.example` of `bank.example.evil.example` is another site's name (ADR 0313, "A
//! site is never cut, as amended").
//!
//! Must not depend on: CEF or the pages; words in, words out.
//!
//! - A [`Label`] knows where in it a site is. A prompt is told so (ADR 0315); a notice is fitted
//!   as it is said to the [`Room`] the echo row or a toast has then.
//! - The address in a row of a list is cut in its path, after its site, or is `https://…`.

use std::ops::Range;

use oso_core::frame::FloatFamily;
use oso_core::minibuffer::cells_of;

use super::super::App;
use super::super::draw::toast;
use super::Echo;
use super::page_list::rows::padded;

/// What stands for a site there is no room for.
const NO_ROOM: &str = "…";

/// Words, and where they say a site, in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::app) struct Label {
    pub(super) text: String,
    pub(super) sites: Vec<Range<usize>>,
}

impl Label {
    /// With `words` after it.
    pub(in crate::app) fn say(mut self, words: &str) -> Self {
        self.text.push_str(words);
        self
    }

    /// With `words` after it that name a site.
    pub(super) fn site(mut self, words: &str) -> Self {
        if words.is_empty() {
            return self;
        }
        let start = self.text.len();
        self.text.push_str(words);
        self.sites.push(start..self.text.len());
        self
    }

    /// With `other` after it.
    pub(super) fn then(mut self, other: &Self) -> Self {
        let start = self.text.len();
        self.text.push_str(&other.text);
        (self.sites).extend((other.sites.iter()).map(|site| start + site.start..start + site.end));
        self
    }

    /// With `address` after it, its site marked as one.
    pub(in crate::app) fn address(self, address: &str) -> Self {
        let site = site_in(address);
        self.say(&address[..site.start])
            .site(&address[site.clone()])
            .say(&address[site.end..])
    }

    /// Its words, with `…` for each site `room` does not surely show whole.
    pub(super) fn fitted(&self, room: Room) -> String {
        let mut out = String::new();
        let mut from = 0;
        for site in &self.sites {
            out.push_str(&self.text[from..site.start]);
            let (words, more) = (&self.text[site.clone()], site.end < self.text.len());
            out.push_str(if room.shows(&out, words, more) {
                words
            } else {
                NO_ROOM
            });
            from = site.end;
        }
        out.push_str(&self.text[from..]);
        out
    }
}

/// The cells a notice surely has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Room {
    /// Those of one row.
    pub(super) columns: usize,
    /// The words go on on a second row, as a toast's do.
    pub(super) wraps: bool,
}

impl Room {
    /// Whether `site` after `before` shows whole, with `more` words after it, for whose `…` a
    /// cell is left. A toast's word goes to its second row whole where the first cannot hold it.
    pub(super) fn shows(self, before: &str, site: &str, more: bool) -> bool {
        let needs = cells_of(site) + usize::from(more);
        let before_it = cells_of(before);
        let joined = cells_of(before.rsplit(' ').next().unwrap_or_default());
        before_it + needs <= self.columns
            || (self.wraps && before_it <= self.columns && joined + needs <= self.columns)
    }
}

impl App {
    /// The cells a notice said now surely has: the echo row's, or a toast's in the narrowest of
    /// where it may be placed, as the selection may still move before it is drawn.
    pub(super) fn notice_room(&self) -> Room {
        if !self.editor.toasts() {
            return Room {
                columns: self.editor.frame().echo.columns,
                wraps: false,
            };
        }
        let pages = (self.editor.frame().windows().iter())
            .filter(|(id, _)| {
                (self.editor.window_by_id(*id))
                    .and_then(|window| self.editor.buffer(window.buffer()))
                    .is_some_and(oso_core::buffer::Buffer::is_page)
            })
            .map(|(_, regions)| regions.text);
        let (columns, rows) = pages
            .chain([self.editor.float_anchor(FloatFamily::Tell)])
            .map(|anchor| toast::room(&self.editor, anchor))
            .fold((usize::MAX, usize::MAX), |least, room| {
                (least.0.min(room.0), least.1.min(room.1))
            });
        Room {
            columns,
            wraps: rows > 1,
        }
    }

    /// Says `said` in the echo area as `echo` says.
    pub(super) fn echo_as(&mut self, echo: Echo, said: String) {
        match echo {
            Echo::Shown => self.editor.echo(said),
            Echo::Withheld => self.editor.echo_withheld_text(said),
        }
    }

    /// `label`'s words for a notice said now, each site whole or `…`.
    pub(super) fn noticed(&self, label: &Label) -> String {
        label.fitted(self.notice_room())
    }
}

/// `address` in exactly `width` cells, its path cut with `…` or padded with blanks; one whose
/// site does not show whole says its scheme alone, `https://…`.
pub(super) fn padded_address(address: &str, width: usize) -> String {
    let site = site_in(address);
    let needs = cells_of(&address[..site.end]) + usize::from(site.end < address.len());
    if site.is_empty() || needs <= width {
        return padded(address, width);
    }
    padded(&format!("{}{NO_ROOM}", &address[..site.start]), width)
}

/// `site` in exactly `width` cells, or `…` if it has no room whole.
pub(super) fn padded_site(site: &str, width: usize) -> String {
    let fits = cells_of(site) <= width;
    padded(if fits { site } else { NO_ROOM }, width)
}

/// `address` without its path, and then without its site, `…` for what is left out.
pub(super) fn shorter_addresses(address: &str) -> [String; 2] {
    let site = site_in(address);
    [site.end, site.start].map(|end| format!("{}{NO_ROOM}", &address[..end]))
}

/// Where the site of `address`, its host and its port, is in it; nowhere, at its end, in one
/// with none, as `data:`.
fn site_in(address: &str) -> Range<usize> {
    let Some(at) = address.find("://") else {
        return address.len()..address.len();
    };
    let start = at + "://".len();
    let end = address[start..].find(['/', '?', '#', '\\']);
    start..end.map_or(address.len(), |end| start + end)
}

#[cfg(test)]
#[path = "sites_tests.rs"]
mod tests;
