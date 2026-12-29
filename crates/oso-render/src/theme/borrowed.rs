//! What the tests hold a theme with a palette of others to (ADR 0376): its own floors for the
//! colours code is drawn in, the palette's colours unchanged, and a notice of its author and licence.
//!
//! Must not depend on: `atlas`, `grid`, `rows`, `scene`, `shape`, `text` or the GPU.

use super::{Theme, contrast, rgb, themes};
use crate::pane::Face;

/// The themes whose palette is oso's own, held to every floor of ADR 0089.
const OWN: [&str; 4] = ["dark", "light", "dusk", "amber"];

/// A theme with a palette of others.
pub(super) struct Borrowed {
    name: &'static str,
    /// Its licence's text, in `licenses/`, and what the text must hold.
    licence: (&'static str, &'static str),
    /// The least contrast of a code colour on the background, on what a plain line sits on (the
    /// current line's band, an Org block's, a float's fill and a request's), and on a review's
    /// bands: as measured, rounded down, so that nothing takes it lower unseen.
    floors: [f32; 3],
    /// The palette's own colours, as they are drawn.
    kept: &'static [(Face, u32)],
}

const BORROWED: [Borrowed; 2] = [
    Borrowed {
        name: "dracula",
        licence: (
            include_str!("../../licenses/dracula-MIT.txt"),
            "Dracula Theme",
        ),
        floors: [4.5, 3.7, 3.0],
        kept: &[
            (Face::Text, 0xf8f8f2),
            (Face::SyntaxString, 0xf1fa8c),
            (Face::SyntaxKeyword, 0xff79c6),
            (Face::SyntaxType, 0x8be9fd),
            (Face::SyntaxFunction, 0x50fa7b),
            (Face::SyntaxConstant, 0xbd93f9),
            (Face::TerminalColor1, 0xff5555),
        ],
    },
    Borrowed {
        name: "alucard",
        licence: (
            include_str!("../../licenses/dracula-MIT.txt"),
            "Dracula Theme",
        ),
        floors: [4.7, 4.1, 3.4],
        kept: &[
            (Face::Text, 0x1f1f1f),
            (Face::SyntaxComment, 0x6c664b),
            (Face::SyntaxString, 0x846e15),
            (Face::SyntaxKeyword, 0xa3144d),
            (Face::SyntaxType, 0x036a96),
            (Face::SyntaxFunction, 0x14710a),
            (Face::SyntaxConstant, 0x644ac9),
            (Face::TerminalColor1, 0xcb3a2a),
        ],
    },
];

/// `theme`'s entry, if its palette is of others.
pub(super) fn of(theme: &Theme) -> Option<&'static Borrowed> {
    BORROWED.iter().find(|entry| entry.name == theme.name())
}

/// Whether `face` draws code, or a program's text, in a colour of the palette's.
fn is_code(face: Face) -> bool {
    matches!(
        face,
        Face::SyntaxComment
            | Face::SyntaxString
            | Face::SyntaxKeyword
            | Face::SyntaxType
            | Face::SyntaxFunction
            | Face::SyntaxConstant
            | Face::SyntaxMacro
            | Face::SyntaxLink
            | Face::SessionCode
            | Face::SessionStrongCode
            | Face::SessionEmphasis
            | Face::SessionLink
            | Face::OrgHeading2
            | Face::OrgHeading3
            | Face::OrgHeading4
            | Face::OrgHeading5
            | Face::OrgHeading6
            | Face::OrgHeading7
            | Face::OrgHeading8
            | Face::OrgTitle
            | Face::OrgProperty
            | Face::OrgVerbatim
            | Face::OrgCode
            | Face::OrgEmphasis
            | Face::OrgTable
            | Face::OrgDate
            | Face::OrgCheckbox
            | Face::TerminalColor1
            | Face::TerminalColor2
            | Face::TerminalColor3
            | Face::TerminalColor4
            | Face::TerminalColor5
            | Face::TerminalColor6
            | Face::TerminalColor9
            | Face::TerminalColor10
            | Face::TerminalColor11
            | Face::TerminalColor12
            | Face::TerminalColor13
            | Face::TerminalColor14
    )
}

/// The contrast `face` keeps on `behind` in `theme`, where ADR 0089 asks `floor`: that in oso's own
/// themes. In one with a palette of others, code has the theme's own floors, and the rest 4.5:1 at
/// most.
pub(super) fn floor(theme: &Theme, face: Face, behind: Face, floor: f32) -> f32 {
    let Some(entry) = of(theme) else {
        return floor;
    };
    if !is_code(face) {
        return floor.min(4.5);
    }
    let [text, line, band] = entry.floors;
    floor.min(match behind {
        Face::Text => text,
        Face::CurrentLine | Face::OrgBlock | Face::Float | Face::Request => line,
        _ => band,
    })
}

#[test]
fn a_theme_is_osos_own_or_has_an_entry() {
    let names: Vec<_> = themes().iter().map(Theme::name).collect();
    let borrowed = BORROWED.iter().map(|entry| entry.name);
    let mut listed: Vec<_> = OWN.into_iter().chain(borrowed).collect();
    listed.sort_unstable();
    let mut sorted = names.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, listed);
}

#[test]
fn a_palette_of_others_has_a_notice_and_its_licences_text() {
    let list = include_str!("../../third-party.md");
    for entry in &BORROWED {
        let row = list
            .lines()
            .find(|line| line.starts_with(&format!("| `{}` |", entry.name)));
        let row = row.unwrap_or_else(|| panic!("{} is not in third-party.md", entry.name));
        let (text, holder) = entry.licence;
        assert!(
            row.contains(holder),
            "{}: {holder} is not named",
            entry.name
        );
        assert!(
            text.contains("Copyright") && text.contains(holder),
            "{}",
            entry.name
        );
    }
}

#[test]
fn a_palettes_own_colours_are_drawn_unchanged() {
    for theme in &themes() {
        for &(face, colour) in of(theme).map_or(&[][..], |entry| entry.kept) {
            assert_eq!(
                theme.foreground(face),
                rgb(colour).linear(),
                "{}: {face:?}",
                theme.name()
            );
        }
    }
}

/// Code is read on the background at 3:1 at least, and comments in a dark theme at 4.5:1.
#[test]
fn a_palettes_code_keeps_a_least_contrast() {
    for entry in &BORROWED {
        assert!(entry.floors[0] >= 3.0, "{}", entry.name);
    }
    for theme in themes()
        .iter()
        .filter(|theme| theme.kind() == super::Kind::Dark)
    {
        let paper = theme.background(Face::Text);
        let ratio = contrast(theme.foreground(Face::SyntaxComment), paper);
        assert!(ratio >= 4.5, "{}: a comment {ratio:.2}", theme.name());
    }
}
