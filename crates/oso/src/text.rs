//! The font, loaded through the text system in the families `[ui] font` names (ADR 0337), at the
//! size and line height in force (ADR 0324), with or without its ligatures (ADR 0339).
//!
//! Must not depend on: `app`, the GPU or buffer text; it only picks the font.

use std::sync::Arc;

use oso_platform::text::{self, FontRequest, NullTextSystem, TextError, TextSystem};

/// The families tried after those `[ui] font` names, or alone without it (ADR 0036, ADR 0337).
/// SF Mono is found by name only where it is installed as a font; Menlo ships with every macOS.
pub const FONT_FAMILIES: &[&str] = &["SF Mono", "Menlo"];

/// How much larger a scaled line's font is than the base font: Org's level-1 headings
/// (ADR 0246, PR 6).
pub const HEADING_SCALE: f64 = 1.2;

/// The families `[ui] font` names, in the order they are tried, or `None` for the defaults
/// alone. Shared, so that comparing two fonts after each event costs a pointer's comparison.
pub type Families = Option<Arc<[String]>>;

/// What fonts are loaded for: the families named (ADR 0337), the text's size and line height
/// (ADR 0324), whether it joins characters (ADR 0339), and the window's scale. Two equal ones give the same cells and glyphs, so fonts
/// are loaded again only when it changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Font {
    /// The families `[ui] font` names.
    pub families: Families,
    /// The size, in tenths of a point.
    pub size: u16,
    /// A row's height as a multiple of the size, in hundredths, or `None` for the font's own
    /// line.
    pub line_height: Option<u16>,
    /// `[ui] ligatures`: whether the font joins characters by its own rules.
    pub ligatures: bool,
    /// The physical pixels per point, as its bits.
    scale: u64,
}

impl Font {
    /// The font of `families`, of `size` tenths of a point and `line_height` hundredths of it,
    /// for a window at `scale`, without ligatures.
    pub fn new(families: Families, size: u16, line_height: Option<u16>, scale: f64) -> Self {
        Self {
            families,
            size,
            line_height,
            ligatures: false,
            scale: scale.to_bits(),
        }
    }

    /// This font, joining characters by its own rules if `ligatures`.
    pub fn with_ligatures(self, ligatures: bool) -> Self {
        Self { ligatures, ..self }
    }

    /// The physical pixels per point.
    pub fn scale(&self) -> f64 {
        f64::from_bits(self.scale)
    }

    /// This font at `scale`.
    pub fn at(&self, scale: f64) -> Self {
        Self {
            scale: scale.to_bits(),
            ..self.clone()
        }
    }
}

/// The family a load used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Used {
    /// One `[ui] font` names, and whether it is monospaced.
    Named { family: String, monospaced: bool },
    /// One of [`FONT_FAMILIES`]: none was named, or none named is installed.
    Default(&'static str),
    /// None: this OS has no text backend, or no family is installed, and no text is drawn.
    Nothing,
}

impl Used {
    /// The family's name, if one was used.
    pub fn family(&self) -> Option<&str> {
        match self {
            Used::Named { family, .. } => Some(family),
            Used::Default(family) => Some(family),
            Used::Nothing => None,
        }
    }
}

/// Whether `families` names `family`, case ignored.
pub fn names(families: &Families, family: &str) -> bool {
    let mut families = families.iter().flat_map(|families| families.iter());
    families.any(|name| name.eq_ignore_ascii_case(family))
}

/// Loads `font`. Where text cannot be drawn (no backend on this OS, or no font),
/// the grid still exists and nothing is drawn on it.
///
/// Whoever puts the text system it gives in the renderer also gives the editor the renderer's
/// pixel grid, as `app::fonts` does: a window's rows are placed in its cells' height (ADR 0246).
pub fn load(font: &Font) -> Box<dyn TextSystem> {
    load_used(font).0
}

/// Loads `font` in the first installed family of those `[ui] font` names, then of
/// [`FONT_FAMILIES`], and says which it used. Each is tried alone, so that the one used is known.
fn load_used(font: &Font) -> (Box<dyn TextSystem>, Used) {
    let size_pt = f32::from(font.size) / 10.0;
    let line_height = font.line_height.map(|times| f32::from(times) / 100.0);
    let scale = font.scale();
    let started = std::time::Instant::now();
    let named = font.families.iter().flat_map(|families| families.iter());
    let named = named.map(|family| (family.as_str(), None));
    let defaults = FONT_FAMILIES.iter().map(|&family| (family, Some(family)));
    for (family, default) in named.chain(defaults) {
        let request = FontRequest {
            families: &[family],
            size_pt,
            line_height,
            ligatures: font.ligatures,
        };
        match text::load(&request, scale) {
            Ok(system) => {
                log::debug!(
                    "{family} loaded at {size_pt} pt and scale {scale} in {:?}: {:?}",
                    started.elapsed(),
                    system.metrics()
                );
                let used = default.map_or_else(
                    || Used::Named {
                        family: family.to_owned(),
                        monospaced: true,
                    },
                    Used::Default,
                );
                return (system, used);
            }
            Err(TextError::NoFont) => {}
            Err(e) => {
                log::warn!("{e}; drawing no text");
                break;
            }
        }
    }
    let request = FontRequest {
        families: FONT_FAMILIES,
        size_pt,
        line_height,
        ligatures: font.ligatures,
    };
    (
        Box::new(NullTextSystem::new(&request, scale)),
        Used::Nothing,
    )
}

/// The base font and a scaled line's, [`HEADING_SCALE`] times as large (ADR 0246): the renderer
/// draws a scaled line's rows with the second, the same font at a scale that many times larger.
/// With the family the base font used, and, for one `[ui] font` names, whether it is monospaced.
pub fn load_both(font: &Font) -> (Box<dyn TextSystem>, Box<dyn TextSystem>, Used) {
    let (base, mut used) = load_used(font);
    if let Used::Named { monospaced, .. } = &mut used {
        *monospaced = base.monospaced();
    }
    (base, load(&font.at(font.scale() * HEADING_SCALE)), used)
}

/// What to say of the `families` the theme `theme` names, as [`said`] does. Its first, before
/// others, is one made for oso that no one can get by themselves: the line names it only where
/// this oso can download it, `fetchable` (ADR 0377).
pub fn said_of_theme(
    theme: &str,
    families: &Families,
    used: &Used,
    fetchable: bool,
) -> Option<String> {
    let by = format!("{theme}'s font");
    let named = families.as_deref()?;
    let family = used.family()?;
    if names(families, family) {
        return said(&by, families, used);
    }
    let missing = match named {
        [_, plain @ ..] if !fetchable && !plain.is_empty() => plain,
        all => all,
    };
    let verb = if missing.len() == 1 { "is" } else { "are" };
    let missing = missing.join(", ");
    Some(format!(
        "{by}: {missing} {verb} not installed; using {family}"
    ))
}

/// What to say of the `families` that `by` names, `[ui] font` or a theme, once a font loaded
/// that they were tried for, if anything: that none is installed, or the one used is not
/// monospaced (ADR 0337).
pub fn said(by: &str, families: &Families, used: &Used) -> Option<String> {
    let named = families.as_deref()?;
    let family = used.family()?;
    if names(families, family) {
        let proportional = matches!(used, Used::Named { monospaced, .. } if !monospaced);
        return proportional.then(|| {
            format!(
                "{by}: {family:?} is not monospaced; each character is centered in cells as \
                 wide as its M"
            )
        });
    }
    let quoted: Vec<String> = named.iter().map(|family| format!("{family:?}")).collect();
    Some(match &quoted[..] {
        [one] => format!("{by}: {one} is not installed; using {family}"),
        more => format!(
            "{by}: none of {} is installed; using {family}",
            more.join(", ")
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cells of `font`: a row's height, the same for a scaled line's, and the row's width.
    fn cells(size: u16, line_height: Option<u16>, scale: f64) -> [f32; 3] {
        let (base, scaled, _) = load_both(&Font::new(None, size, line_height, scale));
        [
            base.metrics().height,
            scaled.metrics().height,
            base.metrics().width,
        ]
    }

    /// Both ends of the sizes and of the line heights, at two displays' scales, give cells with
    /// room for text, a scaled line's larger.
    #[test]
    fn every_size_and_line_height_gives_cells_on_each_display() {
        for size in [80, 130, 155, 320] {
            for line_height in [None, Some(100), Some(130), Some(200)] {
                let [one, two] = [1.0, 2.0].map(|scale| cells(size, line_height, scale));
                for [height, scaled, width] in [one, two] {
                    let said = format!("{size} {line_height:?}: {height} {scaled} {width}");
                    assert!(width >= 4.0 && height > width && scaled > height, "{said}");
                    assert_eq!(height.fract() + width.fract(), 0.0, "{said}");
                }
                assert!(two[0] > one[0] && two[2] > one[2]);
            }
        }
    }

    /// A larger size and a larger line height are never shorter rows, and a line height no
    /// taller than the font's own line is that line.
    #[test]
    fn rows_grow_with_the_size_and_the_line_height() {
        for scale in [1.0, 2.0] {
            let own = cells(130, None, scale)[0];
            assert_eq!(cells(130, Some(100), scale)[0], own);
            assert!(cells(130, Some(130), scale)[0] > own);
            let heights: Vec<f32> = (80..=320)
                .step_by(10)
                .map(|size| cells(size, Some(130), scale)[0])
                .collect();
            assert!(heights.is_sorted(), "{heights:?}");
        }
    }

    /// The font of `families` at 13 pt and scale 2, and the family it used.
    #[cfg(target_os = "macos")]
    fn load_named(families: &[&str]) -> (Box<dyn TextSystem>, Used, Families) {
        let families: Families = Some(families.iter().map(|&family| family.to_owned()).collect());
        let (base, _, used) = load_both(&Font::new(families.clone(), 130, None, 2.0));
        (base, used, families)
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_named_family_is_used_and_said_nothing_of() {
        let (monaco, used, families) = load_named(&["Monaco"]);
        let monospaced = true;
        let family = "Monaco".to_owned();
        assert_eq!(used, Used::Named { family, monospaced });
        assert_eq!(said("[ui] font", &families, &used), None);
        let default = load(&Font::new(None, 130, None, 2.0)).metrics();
        assert_ne!(
            monaco.metrics(),
            default,
            "Monaco's cells, not the default's"
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_first_installed_family_named_is_used() {
        let (_, used, _) = load_named(&["No Such Font oso", "Monaco", "Menlo"]);
        let monospaced = true;
        let family = "Monaco".to_owned();
        assert_eq!(used, Used::Named { family, monospaced });
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_missing_family_falls_back_to_the_default_and_says_so() {
        let (_, used, families) = load_named(&["No Such Font oso"]);
        let Used::Default(default) = used else {
            panic!("{used:?}");
        };
        assert_eq!(
            said("[ui] font", &families, &used).unwrap(),
            format!("[ui] font: \"No Such Font oso\" is not installed; using {default}")
        );
        let (_, used, families) = load_named(&["No Such Font oso", "Nor This oso"]);
        assert_eq!(
            said("[ui] font", &families, &used).unwrap(),
            format!(
                "[ui] font: none of \"No Such Font oso\", \"Nor This oso\" is installed; \
                 using {default}"
            )
        );
    }

    /// A theme's font missing, `[ui] font`'s is drawn in, and named (ADR 0376); the family no one
    /// can get by themselves only where this oso can download it (ADR 0377).
    #[test]
    fn a_missing_font_of_a_theme_says_what_is_used_instead() {
        let named = |families: &[&str]| -> Families {
            Some(families.iter().map(|&family| family.to_owned()).collect())
        };
        let used = Used::Named {
            family: "Monaco".to_owned(),
            monospaced: true,
        };
        let line = |families: &[&str]| said_of_theme("dracula", &named(families), &used, false);
        assert_eq!(
            line(&["JB Mono Square", "JetBrains Mono"]).unwrap(),
            "dracula's font: JetBrains Mono is not installed; using Monaco"
        );
        assert_eq!(
            line(&["One", "Two", "Three"]).unwrap(),
            "dracula's font: Two, Three are not installed; using Monaco"
        );
        assert_eq!(
            line(&["One"]).unwrap(),
            "dracula's font: One is not installed; using Monaco"
        );
        assert_eq!(line(&["JB Mono Square", "monaco"]), None);
        let theme = named(&["JB Mono Square", "JetBrains Mono"]);
        assert_eq!(
            said_of_theme("dracula", &theme, &used, true).unwrap(),
            "dracula's font: JB Mono Square, JetBrains Mono are not installed; using Monaco"
        );
        let plain = named(&["JB Mono Square", "monaco"]);
        for fetchable in [false, true] {
            let said = |theme, used| said_of_theme("dracula", theme, used, fetchable);
            assert_eq!(said(&plain, &used), None, "its plain font is drawn in");
            assert_eq!(said(&theme, &Used::Nothing), None);
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_family_not_monospaced_is_used_and_said_so() {
        let (_, used, families) = load_named(&["Helvetica"]);
        let monospaced = false;
        let family = "Helvetica".to_owned();
        assert_eq!(used, Used::Named { family, monospaced });
        assert_eq!(
            said("[ui] font", &families, &used).unwrap(),
            "[ui] font: \"Helvetica\" is not monospaced; each character is centered in cells \
             as wide as its M"
        );
    }

    /// Helvetica ships with macOS and joins `fi`. A heading's font follows the base font's.
    #[cfg(target_os = "macos")]
    #[test]
    fn ligatures_are_as_asked_in_both_fonts() {
        let families: Families = Some(Arc::from(["Helvetica".to_owned()]));
        let font = Font::new(families, 130, None, 2.0);
        for (ligatures, glyphs) in [(true, 1), (false, 2)] {
            let (base, scaled, _) = load_both(&font.clone().with_ligatures(ligatures));
            for mut system in [base, scaled] {
                let mut out = Vec::new();
                system.shape("fi", text::FontStyle::Regular, &mut out);
                assert_eq!(out.len(), glyphs, "{ligatures}");
            }
        }
        assert_ne!(
            font.clone().with_ligatures(true),
            font,
            "a change loads the fonts again"
        );
    }

    /// Without `[ui] font`, nothing is said, whatever was used.
    #[test]
    fn the_defaults_say_nothing() {
        for used in [Used::Default("Menlo"), Used::Nothing] {
            assert_eq!(said("[ui] font", &None, &used), None);
        }
        let named: Families = Some(Arc::from(["Go Mono Square UD".to_owned()]));
        assert_eq!(
            said("[ui] font", &named, &Used::Nothing),
            None,
            "no text is drawn at all"
        );
    }
}
