//! The fonts the window draws with: loaded in the family `set-font` chose (ADR 0338), then those
//! `[ui] font` names (ADR 0337), for the text's size and line height in force and the display's
//! scale, with or without ligatures (ADR 0339), and loaded again when one of them changes
//! (ADR 0324). What is wrong with the families named is said once, and what came of a choice when
//! it is made. `listing` lists the families `set-font` offers.
//!
//! Must not depend on: key presses or commands; a command changes the editor's size and chosen
//! family, and this follows them.

use super::App;
use crate::config::Look;
use crate::text::{self, Font, Used};

mod listing;

/// The families the frame's text is drawn in, made again only when the choice or `[ui] font`
/// changes, so that comparing the font in force with the one loaded stays a pointer's
/// comparison; and what has been seen of the choice.
#[derive(Debug, Default)]
pub(super) struct Fonts {
    /// `[ui] font`'s families as a look last gave them: a change drops the choice.
    configured: text::Families,
    /// The family chosen and the configured families it was put before, with the families
    /// that makes: it, then those of them that are not it.
    chosen: Option<(String, text::Families, text::Families)>,
    /// The choice as this last followed it, so that a new one is said once.
    seen: Option<String>,
    /// The family `[ui] font` came to when the fonts were last loaded with no choice: picking
    /// it goes back to the setting.
    configured_used: Option<String>,
    /// The listing of the families `set-font`'s prompt offers.
    listing: listing::Listing,
}

impl Fonts {
    /// The families to try: `chosen`, if any, then `configured`.
    fn families(&mut self, chosen: Option<&str>, configured: text::Families) -> text::Families {
        let Some(chosen) = chosen else {
            return configured;
        };
        if let Some((name, before, families)) = &self.chosen
            && name == chosen
            && *before == configured
        {
            return families.clone();
        }
        let rest = configured.iter().flat_map(|families| families.iter());
        let rest = rest.filter(|family| !family.eq_ignore_ascii_case(chosen));
        let families: text::Families = Some(
            std::iter::once(chosen.to_owned())
                .chain(rest.cloned())
                .collect(),
        );
        self.chosen = Some((chosen.to_owned(), configured, families.clone()));
        families
    }
}

impl App {
    /// `[ui] font_size`, with `line_height`, which the fonts follow once this event ends
    /// (`sync_font`). A new size replaces a zoom, but not the one a restart handed over
    /// (ADR 0324); new families replace the family chosen, but not one a restart handed over
    /// (ADR 0338).
    pub(super) fn apply_text_size(&mut self, look: Look) {
        let zoomed = look.handed_over.then(|| self.editor.zoomed_text_size());
        (self.editor).configure_text_size(self.configuration.font().1);
        if let Some(size) = zoomed.flatten() {
            self.editor.zoom_text_to(Some(size));
        }
        let configured = self.configuration.font().0;
        if configured != self.fonts.configured {
            if !look.handed_over {
                self.editor.choose_font(None);
            }
            self.fonts.configured = configured;
        }
    }

    /// Takes the family a restart handed over as chosen, with nothing said of it (ADR 0338).
    pub(super) fn carry_font(&mut self, family: &str) {
        self.editor.choose_font(Some(family));
        self.fonts.seen = self.editor.chosen_font().map(str::to_owned);
        self.sync_font();
    }

    /// The font in force for a window at `scale`: the family chosen, then `[ui] font`'s, the
    /// size zoomed to, else `[ui] font_size`, `[ui] line_height` and `[ui] ligatures`.
    pub(super) fn font_at(&mut self, scale: f64) -> Font {
        let (configured, _, line_height, ligatures) = self.configuration.font();
        let families = self.fonts.families(self.editor.chosen_font(), configured);
        Font::new(families, self.editor.text_size(), line_height, scale).with_ligatures(ligatures)
    }

    /// Reloads the font for a display with another scale. The surface still has
    /// the old display's pixels, so cells counted now would give a frame of the
    /// wrong size for one event, and a taller one moves the view. The editor learns
    /// the size from the `Resized` that follows, or from `draw_frame` if none does; the cells'
    /// pixels at once, which place a window's rows and find a click's (ADR 0246).
    pub(super) fn set_scale(&mut self, scale_factor: f64) {
        let font = self.font_at(scale_factor);
        if let Some(view) = &mut self.view {
            let redraw = view.load_font(font);
            view.redraw_if(redraw);
            self.editor.set_pixel_grid(view.render_state.pixel_grid());
        }
    }

    /// Follows the family chosen, the families, the text's size and line height: where one
    /// changed since the fonts were loaded, loads them again, and lays the frame out on the new
    /// cells, of which the window holds another count. Called after every event, before what
    /// places pages and sizes terminals by the cells, and costs a comparison when none changed.
    /// Does nothing before the window is open. Then lists the families for `set-font`'s prompt
    /// if it just opened.
    pub(super) fn sync_font(&mut self) {
        let Some(view) = &self.view else {
            return;
        };
        let scale = view.font.scale();
        let chosen = self.take_choice();
        // At the scale loaded for: a new one comes with its event (`set_scale`).
        let font = self.font_at(scale);
        let Some(view) = &mut self.view else {
            return;
        };
        if font != view.font {
            let redraw = view.load_font(font);
            view.redraw_if(redraw);
            self.update_frame_size();
        }
        self.note_configured_used();
        if let Some(chosen) = chosen {
            self.say_chosen(&chosen);
        }
        self.say_font();
        self.sync_font_listing();
    }

    /// The family newly chosen, if any. One `[ui] font` uses goes back to the setting at once.
    fn take_choice(&mut self) -> Option<String> {
        let chosen = self.editor.chosen_font();
        if chosen == self.fonts.seen.as_deref() {
            return None;
        }
        self.fonts.seen = chosen.map(str::to_owned);
        let chosen = self.fonts.seen.clone()?;
        let configured = self.fonts.configured_used.as_deref();
        if configured.is_some_and(|family| family.eq_ignore_ascii_case(&chosen)) {
            self.editor.choose_font(None);
            self.fonts.seen = None;
        }
        Some(chosen)
    }

    /// Notes the family `[ui] font` came to, while no family is chosen.
    fn note_configured_used(&mut self) {
        let Some(view) = &self.view else {
            return;
        };
        if self.editor.chosen_font().is_none() {
            self.fonts.configured_used = match &view.font_used {
                Used::Named { family, .. } => Some(family.clone()),
                Used::Default(family) => Some((*family).to_owned()),
                Used::Nothing => None,
            };
        }
    }

    /// Says what came of choosing `family` (ADR 0338).
    fn say_chosen(&mut self, family: &str) {
        let Some(view) = &self.view else {
            return;
        };
        let used = match &view.font_used {
            Used::Named { family, .. } => Some(family.as_str()),
            Used::Default(family) => Some(*family),
            Used::Nothing => None,
        };
        let said = if self.editor.chosen_font().is_none() {
            format!("Font: {family}, as configured")
        } else if used.is_some_and(|used| used.eq_ignore_ascii_case(family)) {
            format!("Font: {family} until the next start; [ui] font = {family:?} keeps it")
        } else {
            // Gone since it was listed: the setting's families are drawn in.
            self.editor.choose_font(None);
            self.fonts.seen = None;
            format!("Font: {family:?} is not installed")
        };
        self.editor.message(said);
    }

    /// Says what is wrong with the families `[ui] font` names, once the fonts loaded in them:
    /// once for each value it takes, and not again at a zoom or a display's scale (ADR 0337).
    fn say_font(&mut self) {
        let Some(view) = &mut self.view else {
            return;
        };
        if view.font_said == view.font.families {
            return;
        }
        view.font_said = view.font.families.clone();
        if let Some(said) = crate::text::said(&view.font.families, &view.font_used) {
            log::info!("{said}");
            self.editor.message(said);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::Fonts;
    use crate::text::Families;

    fn named(families: &[&str]) -> Families {
        Some(families.iter().map(|&family| family.to_owned()).collect())
    }

    #[test]
    fn with_no_choice_the_configured_families_are_tried_as_they_are() {
        let configured = named(&["Monaco"]);
        let families = Fonts::default().families(None, configured.clone());
        assert!(Arc::ptr_eq(
            families.as_ref().unwrap(),
            configured.as_ref().unwrap()
        ));
    }

    #[test]
    fn the_chosen_family_goes_first_once_and_is_made_again_only_on_a_change() {
        let mut fonts = Fonts::default();
        let configured = named(&["monaco", "Menlo"]);
        let first = fonts.families(Some("Monaco"), configured.clone());
        assert_eq!(first, named(&["Monaco", "Menlo"]));
        let again = fonts.families(Some("Monaco"), configured.clone());
        assert!(Arc::ptr_eq(
            first.as_ref().unwrap(),
            again.as_ref().unwrap()
        ));
        assert_eq!(
            fonts.families(Some("Menlo"), configured),
            named(&["Menlo", "monaco"])
        );
        assert_eq!(fonts.families(Some("Menlo"), None), named(&["Menlo"]));
    }
}
