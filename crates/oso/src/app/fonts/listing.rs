//! The rows of `set-font`'s prompt (ADR 0338): as it opens, the installed monospaced families are
//! listed on a thread of their own, `oso-font-list`, as reading each family's font takes tens of
//! milliseconds; the prompt says it waits until they come, and what is typed meanwhile stays.
//! The families the theme names come first (ADR 0376), then `[ui] font`'s, then the rest from A
//! to Z.
//!
//! Must not depend on: key presses or how a frame is drawn.

use std::sync::Arc;

use oso_core::complete::Candidate;
use oso_core::minibuffer::{Kind, PromptId};

use super::super::{App, UserEvent};
use super::Settled;
use crate::commands::fonts::{FONT_HISTORY, FONTS_LIST};
use crate::text;

/// What the listing for the prompt is at.
#[derive(Debug, Default)]
pub(super) struct Listing {
    /// The prompt whose opening asked for a listing.
    asked: Option<PromptId>,
    /// The listings asked for, so that only the last one's families are taken.
    number: u64,
}

/// The rows for `families`, installed and monospaced: those the theme names first, in its order,
/// then `[ui] font`'s in its own, then the rest from A to Z, case ignored; `used`, the family
/// drawn in, said to be so, and each one named too, with what names it.
fn rows(families: &[String], settled: &Settled, used: Option<&str>) -> Arc<[Candidate]> {
    let lists = [&settled.theme, &settled.configured];
    let named = |family: &str| lists.iter().any(|list| text::names(list, family));
    let first = (lists.iter().copied().flatten()).flat_map(|list| list.iter());
    let first = first.filter_map(|name| {
        families
            .iter()
            .find(|family| family.eq_ignore_ascii_case(name))
    });
    let mut rest: Vec<&String> = families.iter().filter(|family| !named(family)).collect();
    rest.sort_by_cached_key(|family| family.to_lowercase());
    let mut rows: Vec<&String> = Vec::with_capacity(families.len());
    for family in first.chain(rest) {
        if !rows.contains(&family) {
            rows.push(family);
        }
    }
    (rows.into_iter())
        .map(|family| {
            let notes = [
                (
                    used.is_some_and(|used| used.eq_ignore_ascii_case(family)),
                    "in use",
                ),
                (text::names(&settled.theme, family), "the theme's"),
                (text::names(&settled.configured, family), "[ui] font"),
            ];
            let notes: Vec<&str> = (notes.into_iter())
                .filter_map(|(is, note)| is.then_some(note))
                .collect();
            Candidate::new(family.as_str(), "", notes.join(", "))
        })
        .collect()
}

/// What the prompt says when no family came: none is monospaced, or this OS lists none.
fn none_listed() -> &'static str {
    if cfg!(target_os = "macos") {
        "No monospaced font is installed"
    } else {
        "Fonts can be chosen only on macOS for now"
    }
}

impl App {
    /// While `set-font`'s prompt is the innermost, asks once, as it opens, for the families.
    pub(super) fn sync_font_listing(&mut self) {
        let ours = |prompt: &&oso_core::minibuffer::Prompt| {
            prompt.kind()
                == Kind::Complete {
                    history: FONT_HISTORY,
                }
        };
        let Some(prompt) = self.editor.prompt().filter(ours).map(|prompt| prompt.id()) else {
            return;
        };
        let listing = &mut self.fonts.listing;
        if listing.asked == Some(prompt) {
            return;
        }
        listing.asked = Some(prompt);
        listing.number += 1;
        let number = listing.number;
        self.editor.await_rows(prompt);
        let waker = self.waker.clone();
        let started = std::thread::Builder::new()
            .name("oso-font-list".into())
            .spawn(move || {
                let families = oso_platform::text::monospaced_families();
                waker.send(UserEvent::FontsListed(number, families));
            });
        if let Err(e) = started {
            log::warn!("not listing the fonts: {e}");
            self.editor.give_rows(prompt, Arc::from([]), false);
            self.editor
                .prompt_says(format!("The fonts could not be listed: {e}"));
        }
        self.request_redraw();
    }

    /// The listing `number` found `families`: the rows of the prompt that asked, if it is still
    /// open and no later listing was asked for.
    pub(in crate::app) fn fonts_listed(&mut self, number: u64, families: Vec<String>) {
        let listing = &self.fonts.listing;
        if number != listing.number {
            return;
        }
        let Some(prompt) = listing.asked else {
            return;
        };
        let used = self.view.as_ref().and_then(|view| view.font_used.family());
        let items = rows(&families, &self.settled_fonts(), used);
        self.editor.set_listed(FONTS_LIST, Arc::clone(&items));
        self.editor.give_rows(prompt, items, false);
        let innermost = self.editor.prompt().map(oso_core::minibuffer::Prompt::id);
        if families.is_empty() && innermost == Some(prompt) {
            self.editor.prompt_says(none_listed());
        }
        self.request_redraw();
    }
}

#[cfg(test)]
mod tests {
    use super::{Settled, rows};
    use crate::text::Families;

    fn texts(families: &[&str], configured: &[&str], used: Option<&str>) -> Vec<String> {
        themed(families, &[], configured, used)
    }

    fn themed(
        families: &[&str],
        theme: &[&str],
        configured: &[&str],
        used: Option<&str>,
    ) -> Vec<String> {
        let owned = |names: &[&str]| -> Vec<String> {
            names.iter().map(|&family| family.to_owned()).collect()
        };
        let named =
            |names: &[&str]| -> Families { (!names.is_empty()).then(|| owned(names).into()) };
        let settled = Settled {
            theme: named(theme),
            configured: named(configured),
        };
        rows(&owned(families), &settled, used)
            .iter()
            .map(|row| format!("{} {}", row.text(), row.annotation()))
            .map(|row| row.trim_end().to_owned())
            .collect()
    }

    #[test]
    fn the_configured_families_come_first_in_their_order_then_the_rest_a_to_z() {
        let families = ["Menlo", "andale Mono", "Monaco", "Courier New", "PT Mono"];
        assert_eq!(
            texts(
                &families,
                &["PT Mono", "Missing", "monaco"],
                Some("PT Mono")
            ),
            [
                "PT Mono in use, [ui] font",
                "Monaco [ui] font",
                "andale Mono",
                "Courier New",
                "Menlo",
            ]
        );
    }

    #[test]
    fn the_themes_families_come_before_the_configured_ones() {
        assert_eq!(
            themed(
                &["Menlo", "Monaco", "PT Mono"],
                &["Missing", "PT Mono"],
                &["Monaco", "pt mono"],
                Some("PT Mono")
            ),
            [
                "PT Mono in use, the theme's, [ui] font",
                "Monaco [ui] font",
                "Menlo"
            ]
        );
    }

    #[test]
    fn with_no_setting_the_default_in_use_is_said_to_be() {
        assert_eq!(
            texts(&["Monaco", "Menlo"], &[], Some("Menlo")),
            ["Menlo in use", "Monaco"]
        );
        assert!(texts(&[], &["Monaco"], None).is_empty());
    }

    #[test]
    fn a_family_named_twice_is_one_row() {
        assert_eq!(
            texts(&["Monaco"], &["Monaco", "MONACO"], None),
            ["Monaco [ui] font"]
        );
    }
}
