//! The fonts the window draws with: loaded in the family `set-font` chose (ADR 0338), then those
//! the theme names (ADR 0376), then those `[ui] font` names (ADR 0337), for the text's size and
//! line height in force and the display's scale, with or without ligatures (ADR 0339), and
//! loaded again when one of them changes (ADR 0324). What is wrong with the families named is
//! said once, and what came of a choice when it is made. `listing` lists the families `set-font`
//! offers.
//!
//! Must not depend on: key presses or commands; a command changes the editor's size, theme and
//! chosen family, and this follows them.

use super::App;
use crate::config::Look;
use crate::text::{self, Families, Font};

mod listing;

/// The families the settings give, with no family chosen: the theme's, then `[ui] font`'s.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Settled {
    theme: Families,
    configured: Families,
}

impl Settled {
    /// The family tried first, if any is named.
    fn first(&self) -> Option<&str> {
        let mut named = [&self.theme, &self.configured].into_iter().flatten();
        named.find_map(|families| families.first().map(String::as_str))
    }
}

/// The families the frame's text is drawn in, made again only when the choice, the theme's font
/// or `[ui] font` changes, so that comparing the font in force with the one loaded stays a
/// pointer's comparison; and what has been seen of the choice.
#[derive(Debug, Default)]
pub(super) struct Fonts {
    /// The families each theme names, by its index among the renderer's.
    themes: Vec<Families>,
    /// `[ui] font`'s families as a look last gave them: a change drops the choice.
    configured: Families,
    /// The family chosen and the settled families it was put before, with the families that
    /// makes, each once.
    made: Option<(Option<String>, Settled, Families)>,
    /// The choice as this last followed it, so that a new one is said once.
    seen: Option<String>,
    /// The family the settings came to when the fonts were last loaded with no choice, and the
    /// settings then: picking it goes back to them.
    settled_used: Option<(Settled, String)>,
    /// `[ui] font`'s families as last tried, so that what is wrong with them is said once.
    configured_said: Families,
    /// The themes whose missing font was said, by index: each once.
    themes_said: Vec<usize>,
    /// The listing of the families `set-font`'s prompt offers.
    listing: listing::Listing,
}

impl Fonts {
    /// No font chosen or configured, with those the renderer's `themes` name.
    pub(super) fn named_by(themes: &[oso_render::theme::Theme]) -> Self {
        let families = |theme: &oso_render::theme::Theme| -> Families {
            let named = theme.fonts();
            (!named.is_empty()).then(|| named.iter().map(|&family| family.to_owned()).collect())
        };
        Self {
            themes: themes.iter().map(families).collect(),
            ..Self::default()
        }
    }

    /// The families to try: `chosen`, if any, then the `settled` ones.
    fn families(&mut self, chosen: Option<&str>, settled: Settled) -> Families {
        match (chosen, &settled.theme, &settled.configured) {
            (None, None, _) => return settled.configured,
            (None, _, None) => return settled.theme,
            _ => {}
        }
        if let Some((name, before, families)) = &self.made
            && name.as_deref() == chosen
            && *before == settled
        {
            return families.clone();
        }
        let mut made: Vec<String> = chosen.map(str::to_owned).into_iter().collect();
        for family in [&settled.theme, &settled.configured]
            .into_iter()
            .flatten()
            .flat_map(|families| families.iter())
        {
            if !made.iter().any(|name| name.eq_ignore_ascii_case(family)) {
                made.push(family.clone());
            }
        }
        let families: Families = Some(made.into());
        self.made = Some((chosen.map(str::to_owned), settled, families.clone()));
        families
    }

    /// Whether choosing `family` goes back to the `settled` families: it is the one they came
    /// to, or, where no font was loaded for them yet, the first they name.
    fn goes_back(&self, family: &str, settled: &Settled) -> bool {
        let used = match &self.settled_used {
            Some((before, used)) if before == settled => Some(used.as_str()),
            _ => settled.first(),
        };
        used.is_some_and(|used| used.eq_ignore_ascii_case(family))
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

    /// The families the settings give: those of the theme kept, not of one `load-theme` only
    /// previews, unless `[theme] font` is off (ADR 0376), and `[ui] font`'s.
    fn settled_fonts(&self) -> Settled {
        let theme = (self.configuration.theme_font())
            .then(|| self.fonts.themes.get(self.editor.theme()).cloned())
            .flatten()
            .flatten();
        let configured = self.configuration.font().0;
        Settled { theme, configured }
    }

    /// The font in force for a window at `scale`: the family chosen, then the theme's and `[ui]
    /// font`'s, the size zoomed to, else `[ui] font_size`, `[ui] line_height` and `[ui]
    /// ligatures`.
    pub(super) fn font_at(&mut self, scale: f64) -> Font {
        let (_, _, line_height, ligatures) = self.configuration.font();
        let settled = self.settled_fonts();
        let families = self.fonts.families(self.editor.chosen_font(), settled);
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

    /// Follows the family chosen, the theme's font, the families, the text's size and line
    /// height: where one changed since the fonts were loaded, loads them again, and lays the
    /// frame out on the new cells, of which the window holds another count. Called after every
    /// event, before what places pages and sizes terminals by the cells, and costs a comparison
    /// when none changed. Does nothing before the window is open. Then lists the families for
    /// `set-font`'s prompt if it just opened.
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
        self.note_settled_used();
        if let Some(chosen) = chosen {
            self.say_chosen(&chosen);
        }
        self.say_font();
        self.sync_font_listing();
    }

    /// The family newly chosen, if any. One the settings come to goes back to them at once.
    fn take_choice(&mut self) -> Option<String> {
        let chosen = self.editor.chosen_font();
        if chosen == self.fonts.seen.as_deref() {
            return None;
        }
        self.fonts.seen = chosen.map(str::to_owned);
        let chosen = self.fonts.seen.clone()?;
        if self.fonts.goes_back(&chosen, &self.settled_fonts()) {
            self.editor.choose_font(None);
            self.fonts.seen = None;
        }
        Some(chosen)
    }

    /// Notes the family the settings came to, while no family is chosen.
    fn note_settled_used(&mut self) {
        let Some(used) = self.view.as_ref().and_then(|view| view.font_used.family()) else {
            return;
        };
        if self.editor.chosen_font().is_some() {
            return;
        }
        let settled = self.settled_fonts();
        let noted = &self.fonts.settled_used;
        if !(noted.as_ref()).is_some_and(|(before, family)| *before == settled && family == used) {
            self.fonts.settled_used = Some((settled, used.to_owned()));
        }
    }

    /// Says what came of choosing `family` (ADR 0338).
    fn say_chosen(&mut self, family: &str) {
        let Some(view) = &self.view else {
            return;
        };
        let used = view.font_used.family();
        let theme = self.settled_fonts().theme;
        let said = if self.editor.chosen_font().is_none() {
            match self.editor.theme_name() {
                Some(name) if text::names(&theme, family) => {
                    format!("Font: {family}, as the theme {name} names it")
                }
                _ => format!("Font: {family}, as configured"),
            }
        } else if used.is_some_and(|used| used.eq_ignore_ascii_case(family)) {
            let keeps = if theme.is_some() {
                format!("[theme] font = false and [ui] font = {family:?} keep it")
            } else {
                format!("[ui] font = {family:?} keeps it")
            };
            format!("Font: {family} until the next start; {keeps}")
        } else {
            // Gone since it was listed: the settings' families are drawn in.
            self.editor.choose_font(None);
            self.fonts.seen = None;
            format!("Font: {family:?} is not installed")
        };
        self.editor.message(said);
    }

    /// The family the theme in use names first, whatever the settings say of it.
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    pub(super) fn theme_family(&self) -> Option<String> {
        let named = self.fonts.themes.get(self.editor.theme())?.as_deref()?;
        named.first().cloned()
    }

    /// The family the settings want first, while none is chosen over it.
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    pub(super) fn wanted_family(&self) -> Option<String> {
        let chosen = self.editor.chosen_font().is_some();
        let settled = self.settled_fonts();
        settled.first().filter(|_| !chosen).map(str::to_owned)
    }

    /// Whether the text is drawn in `family` now.
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    pub(super) fn draws_in(&self, family: &str) -> bool {
        let used = self.view.as_ref().and_then(|view| view.font_used.family());
        used.is_some_and(|used| used.eq_ignore_ascii_case(family))
    }

    /// Loads the fonts again if [`loads_again`] says so: a family may have been installed since
    /// they were loaded (ADR 0377). `changed`, that macOS just told of a change.
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    pub(super) fn reload_wanted_font(&mut self, changed: bool) {
        let wanted = self.wanted_family();
        let Some(view) = &mut self.view else {
            return;
        };
        if !loads_again(wanted.as_deref(), view.font_used.family(), changed) {
            return;
        }
        let redraw = view.load_font(view.font.clone());
        view.redraw_if(redraw);
        self.update_frame_size();
        self.note_settled_used();
    }

    /// What to say of the theme's families, if it was not said of this theme before: `fetchable`,
    /// that this oso can download the first (ADR 0377). `None` with a family chosen, as the
    /// settings' were not tried then.
    pub(super) fn theme_line(&self, fetchable: bool) -> Option<String> {
        let view = self.view.as_ref()?;
        if self.editor.chosen_font().is_some()
            || (self.fonts.themes_said).contains(&self.editor.theme())
        {
            return None;
        }
        let theme = self.editor.theme_name().unwrap_or("the theme");
        let families = self.settled_fonts().theme;
        text::said_of_theme(theme, &families, &view.font_used, fetchable)
    }

    /// Says [`App::theme_line`], once for each theme (ADR 0376).
    pub(super) fn say_theme_font(&mut self, fetchable: bool) {
        if let Some(line) = self.theme_line(fetchable) {
            self.fonts.themes_said.push(self.editor.theme());
            log::info!("{line}");
            self.editor.message(line);
        }
    }

    /// No line follows of the themes that name `family` first: something else was said of it.
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    pub(super) fn theme_font_was_said(&mut self, family: &str) {
        let fonts = &mut self.fonts;
        for (index, families) in fonts.themes.iter().enumerate() {
            let first = families.as_deref().and_then(<[String]>::first);
            if first.is_some_and(|first| first == family) && !fonts.themes_said.contains(&index) {
                fonts.themes_said.push(index);
            }
        }
    }

    /// Says what is wrong with the families the theme names, once for each theme, and with
    /// those `[ui] font` names, once for each value it takes, when the fonts loaded came to
    /// them; not again at a zoom or a display's scale (ADR 0337, ADR 0376). Where this oso may
    /// download the theme's, `theme_font_due` says the first of them.
    fn say_font(&mut self) {
        #[cfg(not(all(feature = "browser", target_os = "macos", target_arch = "aarch64")))]
        self.say_theme_font(false);
        let Some(view) = &self.view else {
            return;
        };
        // The family chosen is drawn in: the settings' were not tried.
        if self.editor.chosen_font().is_some() {
            return;
        }
        let used = &view.font_used;
        let settled = self.settled_fonts();
        let by_theme = (used.family()).is_some_and(|used| text::names(&settled.theme, used));
        if by_theme || self.fonts.configured_said == settled.configured {
            return;
        }
        let said = text::said("[ui] font", &settled.configured, used);
        self.fonts.configured_said = settled.configured;
        if let Some(said) = said {
            log::info!("{said}");
            self.editor.message(said);
        }
    }
}

/// Whether the fonts are loaded again for `wanted`, the family the settings want first, `None`
/// if one was chosen over it, while the text is drawn in `used`: when it is not drawn in it, and
/// at each change macOS tells of (`changed`) also when it is. macOS takes a family's files one by
/// one, and gives its bold or italic font for the upright one while that is not there yet.
#[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
fn loads_again(wanted: Option<&str>, used: Option<&str>, changed: bool) -> bool {
    wanted
        .is_some_and(|wanted| changed || used.is_none_or(|used| !used.eq_ignore_ascii_case(wanted)))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::{Fonts, Settled};
    use crate::text::Families;

    fn named(families: &[&str]) -> Families {
        Some(families.iter().map(|&family| family.to_owned()).collect())
    }

    fn settled(theme: &[&str], configured: &[&str]) -> Settled {
        let families = |names: &[&str]| (!names.is_empty()).then(|| named(names)).flatten();
        Settled {
            theme: families(theme),
            configured: families(configured),
        }
    }

    fn same(one: &Families, other: &Families) -> bool {
        Arc::ptr_eq(one.as_ref().unwrap(), other.as_ref().unwrap())
    }

    #[test]
    fn with_one_list_and_no_choice_the_families_are_tried_as_they_are() {
        for only in [settled(&[], &["Monaco"]), settled(&["Monaco"], &[])] {
            let families = Fonts::default().families(None, only.clone());
            assert!(same(&families, &only.theme.or(only.configured)));
        }
        assert_eq!(Fonts::default().families(None, Settled::default()), None);
    }

    #[test]
    fn the_chosen_family_goes_first_once_and_is_made_again_only_on_a_change() {
        let mut fonts = Fonts::default();
        let configured = settled(&[], &["monaco", "Menlo"]);
        let first = fonts.families(Some("Monaco"), configured.clone());
        assert_eq!(first, named(&["Monaco", "Menlo"]));
        let again = fonts.families(Some("Monaco"), configured.clone());
        assert!(same(&first, &again));
        assert_eq!(
            fonts.families(Some("Menlo"), configured),
            named(&["Menlo", "monaco"])
        );
        assert_eq!(
            fonts.families(Some("Menlo"), Settled::default()),
            named(&["Menlo"])
        );
    }

    /// ADR 0376: the choice, the theme's, `[ui] font`'s.
    #[test]
    fn the_themes_families_go_between_the_choice_and_the_configured_ones() {
        let mut fonts = Fonts::default();
        let both = settled(&["PT Mono", "Monaco"], &["monaco", "Courier"]);
        let first = fonts.families(None, both.clone());
        assert_eq!(first, named(&["PT Mono", "Monaco", "Courier"]));
        assert!(same(&first, &fonts.families(None, both.clone())));
        assert_eq!(
            fonts.families(Some("Courier"), both),
            named(&["Courier", "PT Mono", "Monaco"])
        );
    }

    #[test]
    fn choosing_what_the_settings_came_to_goes_back_to_them() {
        let mut fonts = Fonts::default();
        let (dracula, dark) = (
            settled(&["Missing", "PT Mono"], &["Menlo"]),
            settled(&[], &["Menlo"]),
        );
        fonts.settled_used = Some((dracula.clone(), "PT Mono".to_owned()));
        assert!(fonts.goes_back("pt mono", &dracula));
        assert!(!fonts.goes_back("Missing", &dracula));
        assert!(
            !fonts.goes_back("Menlo", &dracula),
            "the theme's goes before it"
        );
        // The theme changed while a family was chosen: what dracula came to says nothing of dark.
        assert!(!fonts.goes_back("PT Mono", &dark));
        assert!(fonts.goes_back("Menlo", &dark));
    }

    /// The first change macOS tells of may come with a family's italic font alone there.
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    #[test]
    fn each_change_loads_the_wanted_family_again_also_when_it_is_drawn_in() {
        let wanted = Some("PT Mono");
        for used in [None, Some("Menlo"), Some("pt mono")] {
            assert!(super::loads_again(wanted, used, true), "{used:?}");
        }
        assert!(super::loads_again(wanted, Some("Menlo"), false));
        assert!(!super::loads_again(wanted, Some("pt mono"), false));
        // One chosen with `set-font` stays.
        assert!(!super::loads_again(None, Some("Menlo"), true));
    }

    #[test]
    fn every_theme_of_the_renderer_has_the_font_it_names() {
        let themes = oso_render::theme::themes();
        let fonts = Fonts::named_by(&themes);
        assert_eq!(fonts.themes.len(), themes.len());
        for (theme, families) in themes.iter().zip(&fonts.themes) {
            let own = ["dark", "light", "dusk"].contains(&theme.name());
            assert_eq!(families.is_none(), own, "{}", theme.name());
            assert_eq!(
                families.as_deref().unwrap_or_default(),
                theme.fonts(),
                "{}",
                theme.name()
            );
        }
    }
}
