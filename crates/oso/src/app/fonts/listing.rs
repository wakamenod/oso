//! The rows of `set-font`'s prompt (ADR 0338): as it opens, the installed monospaced families are
//! listed on a thread of their own, `oso-font-list`, as reading each family's font takes tens of
//! milliseconds; the prompt says it waits until they come, and what is typed meanwhile stays.
//! The families `[ui] font` names come first, then the rest from A to Z.
//!
//! Must not depend on: key presses or how a frame is drawn.

use std::sync::Arc;

use oso_core::complete::Candidate;
use oso_core::minibuffer::{Kind, PromptId};

use super::super::{App, UserEvent};
use crate::commands::fonts::{FONT_HISTORY, FONTS_LIST};
use crate::text::{Families, Used};

/// What the listing for the prompt is at.
#[derive(Debug, Default)]
pub(super) struct Listing {
    /// The prompt whose opening asked for a listing.
    asked: Option<PromptId>,
    /// The listings asked for, so that only the last one's families are taken.
    number: u64,
}

/// The rows for `families`, installed and monospaced: those of `configured` first, in its order,
/// then the rest from A to Z, case ignored; `used`, the family drawn in, said to be so, and each
/// configured one too.
fn rows(families: &[String], configured: &Families, used: Option<&str>) -> Arc<[Candidate]> {
    let configured: &[String] = configured.as_deref().unwrap_or_default();
    let named = |family: &str| (configured.iter()).any(|name| name.eq_ignore_ascii_case(family));
    let first = (configured.iter()).filter_map(|name| {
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
            let in_use = used.is_some_and(|used| used.eq_ignore_ascii_case(family));
            let annotation = match (in_use, named(family)) {
                (true, true) => "in use, [ui] font",
                (true, false) => "in use",
                (false, true) => "[ui] font",
                (false, false) => "",
            };
            Candidate::new(family.as_str(), "", annotation)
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
        let used = self.view.as_ref().and_then(|view| match &view.font_used {
            Used::Named { family, .. } => Some(family.clone()),
            Used::Default(family) => Some((*family).to_owned()),
            Used::Nothing => None,
        });
        let items = rows(&families, &self.fonts.configured, used.as_deref());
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
    use super::rows;
    use crate::text::Families;

    fn texts(families: &[&str], configured: &[&str], used: Option<&str>) -> Vec<String> {
        let families: Vec<String> = families.iter().map(|&family| family.to_owned()).collect();
        let configured: Families = (!configured.is_empty())
            .then(|| configured.iter().map(|&family| family.to_owned()).collect());
        rows(&families, &configured, used)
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
