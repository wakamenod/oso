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
    /// Its licences' texts, in `licenses/`, each with whose it is, as the text and the notice say.
    licences: &'static [(&'static str, &'static str)],
    /// The least contrast of a code colour on the background, on what a plain line sits on (the
    /// current line's band, an Org block's, a float's fill and a request's), and on a review's
    /// bands: as measured, rounded down, so that nothing takes it lower unseen.
    floors: [f32; 3],
    /// The palette's own colours, as they are drawn.
    kept: &'static [(Face, u32)],
}

const BORROWED: [Borrowed; 13] = [
    Borrowed {
        name: "dracula",
        licences: &[(
            include_str!("../../licenses/dracula-MIT.txt"),
            "Dracula Theme",
        )],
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
        licences: &[(
            include_str!("../../licenses/dracula-MIT.txt"),
            "Dracula Theme",
        )],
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
    Borrowed {
        name: "tokyo-night",
        licences: &[
            (
                include_str!("../../licenses/tokyonight-Apache-2.0.txt"),
                "Apache License",
            ),
            (include_str!("../../licenses/tokyo-night-MIT.txt"), "Enkia"),
        ],
        floors: [4.5, 3.8, 3.0],
        kept: &[
            (Face::Text, 0xc0caf5),
            (Face::SyntaxString, 0x9ece6a),
            (Face::SyntaxKeyword, 0x9d7cd8),
            (Face::SyntaxType, 0x2ac3de),
            (Face::SyntaxFunction, 0x7aa2f7),
            (Face::SyntaxConstant, 0xff9e64),
            (Face::SyntaxMacro, 0x7dcfff),
            (Face::TerminalColor1, 0xf7768e),
            (Face::TerminalColor2, 0x9ece6a),
            (Face::TerminalColor3, 0xe0af68),
            (Face::TerminalColor4, 0x7aa2f7),
            (Face::TerminalColor5, 0xbb9af7),
            (Face::TerminalColor6, 0x7dcfff),
        ],
    },
    Borrowed {
        name: "catppuccin-mocha",
        licences: &[(
            include_str!("../../licenses/catppuccin-MIT.txt"),
            "Catppuccin",
        )],
        floors: [5.8, 4.5, 3.0],
        kept: &[
            (Face::Text, 0xcdd6f4),
            (Face::SyntaxComment, 0x9399b2),
            (Face::SyntaxString, 0xa6e3a1),
            (Face::SyntaxKeyword, 0xcba6f7),
            (Face::SyntaxType, 0xf9e2af),
            (Face::SyntaxFunction, 0x89b4fa),
            (Face::SyntaxConstant, 0xfab387),
            (Face::SyntaxMacro, 0xcba6f7),
            (Face::TerminalColor1, 0xf38ba8),
            (Face::TerminalColor2, 0xa6e3a1),
            (Face::TerminalColor3, 0xf9e2af),
            (Face::TerminalColor4, 0x89b4fa),
            (Face::TerminalColor5, 0xf5c2e7),
            (Face::TerminalColor6, 0x94e2d5),
        ],
    },
    Borrowed {
        name: "kanagawa-dragon",
        licences: &[(
            include_str!("../../licenses/kanagawa-MIT.txt"),
            "Tommaso Laurenzi",
        )],
        floors: [4.5, 3.9, 3.0],
        kept: &[
            (Face::Text, 0xc5c9c5),
            (Face::SyntaxString, 0x8a9a7b),
            (Face::SyntaxKeyword, 0x8992a7),
            (Face::SyntaxType, 0x8ea4a2),
            (Face::SyntaxFunction, 0x8ba4b0),
            (Face::SyntaxConstant, 0xb6927b),
            (Face::SyntaxMacro, 0xc4746e),
            (Face::TerminalColor1, 0xc4746e),
            (Face::TerminalColor2, 0x8a9a7b),
            (Face::TerminalColor3, 0xc4b28a),
            (Face::TerminalColor4, 0x8ba4b0),
            (Face::TerminalColor5, 0xa292a3),
            (Face::TerminalColor6, 0x8ea4a2),
        ],
    },
    Borrowed {
        name: "rose-pine",
        licences: &[(
            include_str!("../../licenses/rose-pine-MIT.txt"),
            "Rosé Pine",
        )],
        floors: [3.3, 2.9, 2.5],
        kept: &[
            (Face::Text, 0xe0def4),
            (Face::SyntaxComment, 0x908caa),
            (Face::SyntaxString, 0xf6c177),
            (Face::SyntaxKeyword, 0x31748f),
            (Face::SyntaxType, 0x9ccfd8),
            (Face::SyntaxFunction, 0xebbcba),
            (Face::SyntaxConstant, 0xf6c177),
            (Face::SyntaxMacro, 0xc4a7e7),
            (Face::TerminalColor1, 0xeb6f92),
            (Face::TerminalColor2, 0x31748f),
            (Face::TerminalColor3, 0xf6c177),
            (Face::TerminalColor4, 0x9ccfd8),
            (Face::TerminalColor5, 0xc4a7e7),
            (Face::TerminalColor6, 0xebbcba),
        ],
    },
    Borrowed {
        name: "gruvbox-dark-hard",
        licences: &[(include_str!("../../licenses/gruvbox-MIT.txt"), "NpX")],
        floors: [2.99, 3.7, 3.2],
        kept: &[
            (Face::Text, 0xebdbb2),
            (Face::SyntaxString, 0xb8bb26),
            (Face::SyntaxKeyword, 0xfb4934),
            (Face::SyntaxType, 0xfabd2f),
            (Face::SyntaxFunction, 0xb8bb26),
            (Face::SyntaxConstant, 0xd3869b),
            (Face::SyntaxMacro, 0x8ec07c),
            (Face::TerminalColor1, 0xcc241d),
            (Face::TerminalColor2, 0x98971a),
            (Face::TerminalColor3, 0xd79921),
            (Face::TerminalColor4, 0x458588),
            (Face::TerminalColor5, 0xb16286),
            (Face::TerminalColor6, 0x689d6a),
        ],
    },
    Borrowed {
        name: "moonfly",
        licences: &[(
            include_str!("../../licenses/moonfly-MIT.txt"),
            "vim-moonfly-colors authors",
        )],
        floors: [5.9, 5.1, 3.4],
        kept: &[
            (Face::Text, 0xc6c6c6),
            (Face::SyntaxComment, 0x949494),
            (Face::SyntaxString, 0xc6c684),
            (Face::SyntaxKeyword, 0xcf87e8),
            (Face::SyntaxType, 0x36c692),
            (Face::SyntaxFunction, 0x74b2ff),
            (Face::SyntaxConstant, 0xde935f),
            (Face::SyntaxMacro, 0xe65e72),
            (Face::TerminalColor1, 0xff5d5d),
            (Face::TerminalColor2, 0x8cc85f),
            (Face::TerminalColor3, 0xe3c78a),
            (Face::TerminalColor4, 0x80a0ff),
            (Face::TerminalColor5, 0xcf87e8),
            (Face::TerminalColor6, 0x79dac8),
        ],
    },
    Borrowed {
        name: "oxocarbon",
        licences: &[(
            include_str!("../../licenses/oxocarbon-MIT.txt"),
            "Riccardo Mazzarini",
        )],
        floors: [4.5, 3.7, 3.0],
        kept: &[
            (Face::Text, 0xd0d0d0),
            (Face::SyntaxString, 0xbe95ff),
            (Face::SyntaxKeyword, 0x78a9ff),
            (Face::SyntaxType, 0x78a9ff),
            (Face::SyntaxFunction, 0x3ddbd9),
            (Face::SyntaxConstant, 0x82cfff),
            (Face::SyntaxMacro, 0x08bdba),
            (Face::TerminalColor1, 0xee5396),
            (Face::TerminalColor2, 0x42be65),
            (Face::TerminalColor3, 0xff7eb6),
            (Face::TerminalColor4, 0x78a9ff),
            (Face::TerminalColor5, 0xbe95ff),
            (Face::TerminalColor6, 0x3ddbd9),
        ],
    },
    Borrowed {
        name: "vague",
        licences: &[(
            include_str!("../../licenses/vague-MIT.txt"),
            "Alberto Hernandez",
        )],
        floors: [4.5, 3.8, 3.1],
        kept: &[
            (Face::Text, 0xcdcdcd),
            (Face::SyntaxString, 0xe8b589),
            (Face::SyntaxKeyword, 0x6e94b2),
            (Face::SyntaxType, 0x9bb4bc),
            (Face::SyntaxFunction, 0xc48282),
            (Face::SyntaxConstant, 0xaeaed1),
            (Face::SyntaxMacro, 0xb4d4cf),
            (Face::TerminalColor1, 0xd8647e),
            (Face::TerminalColor2, 0x7fa563),
            (Face::TerminalColor3, 0xf3be7c),
            (Face::TerminalColor4, 0x6e94b2),
            (Face::TerminalColor5, 0xbb9dbd),
            (Face::TerminalColor6, 0xaeaed1),
        ],
    },
    Borrowed {
        name: "cyberdream",
        licences: &[(
            include_str!("../../licenses/cyberdream-MIT.txt"),
            "Scott McKendry",
        )],
        floors: [4.7, 3.7, 3.0],
        kept: &[
            (Face::Text, 0xffffff),
            (Face::SyntaxComment, 0x7b8496),
            (Face::SyntaxString, 0x5eff6c),
            (Face::SyntaxKeyword, 0xffbd5e),
            (Face::SyntaxType, 0xbd5eff),
            (Face::SyntaxFunction, 0x5ea1ff),
            (Face::SyntaxConstant, 0xff5ea0),
            (Face::SyntaxMacro, 0x5ef1ff),
            (Face::TerminalColor1, 0xff6e5e),
            (Face::TerminalColor2, 0x5eff6c),
            (Face::TerminalColor3, 0xf1ff5e),
            (Face::TerminalColor4, 0x5ea1ff),
            (Face::TerminalColor5, 0xbd5eff),
            (Face::TerminalColor6, 0x5ef1ff),
        ],
    },
    Borrowed {
        name: "flexoki-light",
        licences: &[(include_str!("../../licenses/flexoki-MIT.txt"), "Steph Ango")],
        floors: [3.3, 3.3, 2.8],
        kept: &[
            (Face::Text, 0x100f0f),
            (Face::SyntaxComment, 0x878580),
            (Face::SyntaxString, 0x24837b),
            (Face::SyntaxKeyword, 0x66800b),
            (Face::SyntaxType, 0x205ea6),
            (Face::SyntaxFunction, 0xbc5215),
            (Face::SyntaxConstant, 0x5e409d),
            (Face::SyntaxMacro, 0xa02f6f),
            (Face::TerminalColor1, 0xaf3029),
            (Face::TerminalColor2, 0x66800b),
            (Face::TerminalColor3, 0xad8301),
            (Face::TerminalColor4, 0x205ea6),
            (Face::TerminalColor5, 0xa02f6f),
            (Face::TerminalColor6, 0x24837b),
        ],
    },
    Borrowed {
        name: "everforest-dark-hard",
        licences: &[(include_str!("../../licenses/everforest-MIT.txt"), "sainnhe")],
        floors: [4.5, 3.7, 3.0],
        kept: &[
            (Face::Text, 0xd3c6aa),
            (Face::SyntaxString, 0x83c092),
            (Face::SyntaxKeyword, 0xe67e80),
            (Face::SyntaxType, 0xdbbc7f),
            (Face::SyntaxFunction, 0xa7c080),
            (Face::SyntaxConstant, 0xd699b6),
            (Face::SyntaxMacro, 0xa7c080),
            (Face::TerminalColor1, 0xe67e80),
            (Face::TerminalColor2, 0xa7c080),
            (Face::TerminalColor3, 0xdbbc7f),
            (Face::TerminalColor4, 0x7fbbb3),
            (Face::TerminalColor5, 0xd699b6),
            (Face::TerminalColor6, 0x83c092),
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
        for (text, holder) in entry.licences {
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

/// How far a colour is dimmed at the most in a window without focus, where oso's own themes keep
/// `floor` (ADR 0260): a palette's code colours, some of them under 3.6:1 undimmed, and its text
/// may be a little under it.
pub(super) fn dimmed_floor(theme: &Theme, face: Face, floor: f32) -> f32 {
    if of(theme).is_none() {
        return floor;
    }
    if face == Face::Text {
        return floor.min(4.8);
    }
    if is_code(face) { floor - 0.1 } else { floor }
}

/// Code is read on the background at 3:1 at least, rounded: `gruvbox-dark-hard`'s red is 2.996:1.
/// Comments in a dark theme are read at 4.5:1.
#[test]
fn a_palettes_code_keeps_a_least_contrast() {
    for entry in &BORROWED {
        assert!(entry.floors[0] >= 2.99, "{}", entry.name);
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
