//! The tests of reading a file's indentation from its text (ADR 0392).
//!
//! Must not depend on: `buffer` or `editor`.

use super::super::{Answer, Budget, Line, Settings, Style, bash, c, javascript, json, rust};
use super::{HEAD, from_text};
use crate::rope::Rope;

fn spaces(size: u32) -> Settings {
    Settings::new(size, Style::Spaces, 8).unwrap()
}

/// What `text` is read as by `rules`, in a mode of `otherwise` columns.
fn read(text: &str, rules: super::Rules, otherwise: u32) -> Option<Settings> {
    from_text(&Rope::from(text), rules, spaces(otherwise))
}

/// A Rust function whose levels are `size` deep.
fn levels(size: usize) -> String {
    let level = " ".repeat(size);
    format!("fn f() {{\n{level}if a {{\n{level}{level}b();\n{level}}}\n}}\n")
}

#[test]
fn the_width_of_the_levels_is_read() {
    for size in [2, 3, 8] {
        let wanted = spaces(u32::try_from(size).unwrap());
        assert_eq!(read(&levels(size), rust, 4), Some(wanted), "{size}");
    }
    let json_text = "{\n    \"a\": [\n        1\n    ]\n}\n";
    assert_eq!(read(json_text, json, 2), Some(spaces(4)));
}

#[test]
fn a_text_that_says_nothing_new_is_not_read() {
    // Written as it would be taken anyway, flat, empty, and blank.
    for text in [&levels(4), "fn f() {}\nfn g() {}\n", "", "\n  \n\n"] {
        assert_eq!(read(text, rust, 4), None, "{text:?}");
    }
    // Every width is as good: what the file would take anyway stays.
    assert_eq!(read("// a\n  // b\n", rust, 4), None);
}

#[test]
fn tabs_are_read_as_one_a_level_as_wide_as_they_are_shown() {
    let text = "int f(void)\n{\n\tif (a) {\n\t\tb();\n\t}\n}\n";
    for width in [4, 8] {
        let otherwise = Settings::new(2, Style::Spaces, width).unwrap();
        let wanted = Settings::new(width, Style::Tabs, width);
        assert_eq!(from_text(&Rope::from(text), c, otherwise), wanted);
    }
}

#[test]
fn of_mixed_widths_the_one_that_moves_the_fewest_lines_is_read() {
    let mixed = format!("{}{}{}", levels(2), levels(2), levels(3));
    assert_eq!(read(&mixed, rust, 4), Some(spaces(2)));
    // The commoner step is of lines lined up with something; the rarer one is the level.
    let lined_up = "f() {\n    if a; then\n        b \\\n          c\n        d \\\n          e\n        g \\\n          h\n    fi\n}\n";
    assert_eq!(read(lined_up, bash, 8), Some(spaces(4)));
}

#[test]
fn a_comment_s_lines_do_not_count() {
    let text = format!("/*\n   a\n   */\n// x\n   // y\n{}", levels(2));
    assert_eq!(read(&text, rust, 4), Some(spaces(2)));
}

#[test]
fn a_guess_the_rules_move_more_lines_at_is_not_taken() {
    // Rules that want every line at the margin, whatever the width: nothing is better.
    fn flat(_: &Rope, _: Settings, lines: &[Line], _: &mut Budget) -> Vec<Answer> {
        vec![Answer::Column(0); lines.len()]
    }
    assert_eq!(read(&levels(2), flat, 4), None);
    // Rules that keep every line.
    fn keep(_: &Rope, _: Settings, lines: &[Line], _: &mut Budget) -> Vec<Answer> {
        vec![Answer::Keep; lines.len()]
    }
    assert_eq!(read(&levels(2), keep, 4), None);
}

#[test]
fn one_line_by_chance_at_another_width_does_not_set_it() {
    // Out of place throughout: three of its lines move at two columns, and four at four.
    let messy = "fn f() {\nlet x = 1;\n  if x {\ny();\n}\n}\n";
    assert_eq!(read(messy, rust, 4), None);
}

#[test]
fn a_small_file_is_read_where_the_width_puts_most_of_its_lines_right() {
    // The lines between the braces, and whether two columns count for them: a line at 2 is right
    // then, one at 0 moves either way.
    for (lines, counts) in [
        (&[2][..], true),
        (&[2, 0], true),
        (&[2, 2, 0], true),
        (&[2, 0, 0], false),
        (&[2, 2, 0, 0], true),
        (&[2, 0, 0, 0], false),
        // One line right at four columns as the mode's: fewer move at four.
        (&[4, 4, 2], false),
    ] {
        let body: String = (lines.iter())
            .map(|&lead| format!("{}a();\n", " ".repeat(lead)))
            .collect();
        let wanted = counts.then(|| spaces(2));
        let text = format!("fn f() {{\n{body}}}\n");
        assert_eq!(read(&text, rust, 4), wanted, "{lines:?}");
    }
}

#[test]
fn only_the_head_is_read() {
    let past = format!("{}{}", "fn g() {}\n".repeat(HEAD / 10 + 1), levels(2));
    assert_eq!(read(&past, rust, 4), None);
    let within = format!("{}{}", levels(2), "fn g() {}\n".repeat(HEAD / 5));
    assert_eq!(read(&within, rust, 4), Some(spaces(2)));
    // A first line longer than the head, and one cut inside a character.
    let long = format!("{}\n{}", "あ".repeat(HEAD), levels(2));
    assert_eq!(read(&long, javascript, 4), None);
}

#[test]
fn a_file_with_carriage_returns_is_read_alike() {
    assert_eq!(
        read(&levels(2).replace('\n', "\r\n"), rust, 4),
        Some(spaces(2))
    );
}
