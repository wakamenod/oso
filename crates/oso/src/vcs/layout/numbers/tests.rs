//! Tests of the counts' column: past the longest path, kept while it fits, and gone where it
//! does not; and of the blanks the icons are drawn over.
//!
//! Must not depend on: `app`, `dispatch` or winit; these are pure functions' tests.

use std::collections::HashMap;

use oso_render::{Face, Icon};

use super::super::{File, Head, Laid, Numbers, Section, View, lay_out};
use crate::vcs::status::Counts;

fn file(path: &str, counts: Option<Counts>) -> File {
    File {
        path: path.as_bytes().to_vec(),
        from: None,
        letters: [b'M', b' '],
        counts,
        whole_only: None,
        reads: true,
        deleted: false,
    }
}

/// The text of a status of these files, not staged and staged, laid out as `view` says.
fn laid(unstaged: Vec<File>, staged: Vec<File>, view: &View) -> Laid {
    let sections = vec![(Section::Unstaged, unstaged), (Section::Staged, staged)];
    lay_out(&Head::default(), &[], sections, &HashMap::new(), view)
}

/// The lines of `laid` that are files'.
fn lines(laid: &Laid) -> Vec<String> {
    let text = laid.text.text().to_string();
    (text.lines())
        .filter(|line| line.starts_with("M "))
        .map(str::to_owned)
        .collect()
}

fn files() -> (Vec<File>, Vec<File>) {
    (
        vec![
            file("a.rs", Some(Some((3, 120)))),
            file("src/tables.rs", Some(Some((40, 0)))),
            file("new", None),
        ],
        vec![file("b.png", Some(None))],
    )
}

fn icons(_: &str) -> (Icon, Face) {
    (Icon::Rust, Face::IconOrange)
}

#[test]
fn counts_stand_in_one_column_across_the_sections() {
    let (unstaged, staged) = files();
    let laid = laid(unstaged, staged, &View::default());
    assert_eq!(
        lines(&laid),
        [
            "M  a.rs            +3 -120",
            "M  src/tables.rs  +40   -0",
            "M  new",
            "M  b.png          binary",
        ]
    );
    let numbers = laid.built.numbers.unwrap();
    assert_eq!((numbers.column, numbers.end()), (18, 26));
    assert_eq!(laid.built.largest, 123);
}

#[test]
fn an_icons_blanks_come_before_each_heading_branch_and_path() {
    let (unstaged, staged) = files();
    let view = View {
        icons: Some(icons),
        ..View::default()
    };
    let laid = laid(unstaged, staged, &view);
    assert_eq!(lines(&laid)[0], "M     a.rs            +3 -120");
    let text = laid.text.text().to_string();
    assert!(text.starts_with("Head:        (detached)"), "{text}");
    assert!(text.contains("\n   Unstaged changes (3)"), "{text}");
    // Never a character of oso's own in the text: copying gives blanks.
    assert!(!text.chars().any(|c| ('\u{E000}'..='\u{F8FF}').contains(&c)));
    let shown: Vec<_> = laid.built.icons.iter().map(|icon| icon.1).collect();
    let rust = Icon::Rust;
    let (unstaged, staged) = (Icon::Unstaged, Icon::Staged);
    assert_eq!(
        shown,
        [Icon::Branch, unstaged, rust, rust, rust, staged, rust]
    );
    for (at, ..) in &laid.built.icons {
        assert_eq!(&text[*at..at + 3], "   ", "at {at}");
    }
}

#[test]
fn a_wide_character_takes_its_two_cells() {
    let unstaged = vec![
        file("港.rs", Some(Some((1, 1)))),
        file("ab.rs", Some(Some((1, 1)))),
    ];
    let laid = laid(unstaged, Vec::new(), &View::default());
    assert_eq!(lines(&laid), ["M  港.rs  +1 -1", "M  ab.rs  +1 -1"]);
}

#[test]
fn counts_follow_their_paths_where_the_column_does_not_fit() {
    let (unstaged, staged) = files();
    let view = |columns| View {
        columns: Some(columns),
        ..View::default()
    };
    let fits = laid(unstaged.clone(), staged.clone(), &view(26));
    assert!(fits.built.numbers.is_some());
    // A column less, and the longest path stands apart: the others keep a column of their own.
    let narrow = laid(unstaged.clone(), staged.clone(), &view(25));
    assert_eq!(
        lines(&narrow),
        [
            "M  a.rs   +3 -120",
            "M  src/tables.rs  +40 -0",
            "M  new",
            "M  b.png  binary",
        ]
    );
    // No room for any past its path.
    let none = laid(unstaged, staged, &view(13));
    assert_eq!(none.built.numbers, None);
    assert_eq!(
        lines(&none),
        [
            "M  a.rs  +3 -120",
            "M  src/tables.rs  +40 -0",
            "M  new",
            "M  b.png  binary",
        ]
    );
}

#[test]
fn one_long_rename_stands_apart_and_the_others_keep_their_column() {
    let renamed = File {
        from: Some(b"tables/weekday.toml".to_vec()),
        letters: [b'M', b' '],
        ..file("tables/week.toml", Some(Some((1, 0))))
    };
    let files = || {
        vec![
            file("README.md", Some(Some((1, 1)))),
            file("src/tables.rs", Some(Some((312, 188)))),
        ]
    };
    let view = |columns, numbers| View {
        columns: Some(columns),
        numbers,
        ..View::default()
    };
    let mixed = laid(files(), vec![renamed.clone()], &view(45, None));
    assert_eq!(
        lines(&mixed),
        [
            "M  README.md        +1   -1",
            "M  src/tables.rs  +312 -188",
            "M  tables/weekday.toml -> tables/week.toml  +1 -0",
        ]
    );
    let numbers = mixed.built.numbers.unwrap();
    assert_eq!((numbers.end(), numbers.next), (27, Some(53)));
    // At the width it names, and no sooner, the rename joins them.
    let still = laid(files(), vec![renamed.clone()], &view(52, Some(numbers)));
    assert_eq!(lines(&still), lines(&mixed));
    let wide = laid(files(), vec![renamed], &view(53, Some(numbers)));
    let numbers = wide.built.numbers.unwrap();
    assert_eq!((numbers.end(), numbers.next), (53, None));
}

#[test]
fn the_column_shown_stays_while_it_fits_and_goes_with_the_last_counted_file() {
    let was = Numbers {
        column: 30,
        added: 4,
        removed: 5,
        ..Numbers::default()
    };
    let view = |columns| View {
        columns: Some(columns),
        numbers: Some(was),
        ..View::default()
    };
    let one = || vec![file("a.rs", Some(Some((3, 1))))];
    let kept = laid(one(), Vec::new(), &view(40));
    assert_eq!(kept.built.numbers, Some(was));
    let narrower = laid(one(), Vec::new(), &view(39));
    assert_eq!(
        narrower.built.numbers.map(|numbers| numbers.column),
        Some(9)
    );
    let none = laid(vec![file("new", None)], Vec::new(), &view(40));
    assert_eq!(none.built.numbers, None);
}
