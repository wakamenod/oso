//! `*Downloads*` as text: a row a download, the newest first, with its name, its state, its size
//! and percent as far as they are known, and its host, each cut to its column; only the rows
//! that fit.
//!
//! Must not depend on: the app or CEF; downloads in, text out.

use super::super::super::page_list::screen::Screen;
use super::super::tests::download;
use super::super::{Download, Run};
use super::{Look, Row, chosen_index, draw, rows};

fn text(downloads: &[Download], columns: usize) -> String {
    let rows = rows(downloads);
    draw(&rows, 0, (&Screen::new(rows.len(), 8).lines(0), columns)).text
}

#[test]
fn a_row_says_its_name_state_amount_and_host_the_newest_first() {
    let downloads = [
        download(
            1,
            Run::Going {
                received: 1_048_576,
                total: Some(4 * 1_048_576),
            },
        ),
        download(2, Run::Done { bytes: 2048 }),
        download(
            3,
            Run::Going {
                received: 512,
                total: None,
            },
        ),
        download(4, Run::Cancelled),
        download(5, Run::Interrupted),
    ];
    let lines: Vec<String> = text(&downloads, 80)
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect();
    assert_eq!(
        lines,
        [
            "file5.zip failed example.com",
            "file4.zip cancelled example.com",
            "file3.zip running 512 B example.com",
            "file2.zip done 2.0 KiB example.com",
            "file1.zip running 1.0 MiB of 4.0 MiB 25% example.com",
        ]
    );
}

#[test]
fn the_columns_line_up_and_a_long_name_is_cut_to_its_room() {
    let mut long = download(1, Run::Done { bytes: 1 });
    long.name = format!("{}.zip", "a".repeat(200));
    let downloads = [long, download(2, Run::Cancelled)];
    let drawn = text(&downloads, 60);
    let lines: Vec<&str> = drawn.lines().collect();
    let state_at = |line: &str, word: &str| line[..line.find(word).unwrap()].chars().count();
    assert_eq!(state_at(lines[0], "cancelled"), state_at(lines[1], "done"));
    assert!(
        lines.iter().all(|line| line.chars().count() <= 60),
        "{drawn}"
    );
    assert!(lines[1].contains('…'), "{drawn}");
}

#[test]
fn only_the_rows_that_fit_are_written_and_the_chosen_stays_chosen() {
    let downloads: Vec<Download> = (1..=30)
        .map(|id| download(id, Run::Done { bytes: 1 }))
        .collect();
    let rows: Vec<Row> = rows(&downloads);
    let drawn = draw(&rows, 12, (&Screen::new(30, 5).lines(10), 60));
    let lines: Vec<&str> = drawn.text.lines().collect();
    assert_eq!(lines.len(), 5);
    assert_eq!((lines[0], lines[4]), ("↑ 10 more rows", "↓ 17 more rows"));
    assert!(lines[1].starts_with("file20.zip"), "{}", drawn.text);
    assert_eq!(&drawn.text[drawn.cursor..drawn.cursor + 10], "file18.zip");
    assert_eq!(chosen_index(&rows, Some(18)), Some(12));
    assert_eq!(chosen_index(&rows, Some(99)), Some(0));
    assert_eq!(chosen_index(&[], Some(1)), None);
    let strong: Vec<&str> = (drawn.looks.iter())
        .filter(|(_, look)| *look == Look::Strong)
        .map(|(range, _)| drawn.text[range.clone()].trim_end())
        .collect();
    assert!(strong.starts_with(&["done", "done"]), "{strong:?}");
}

#[test]
fn in_a_narrow_float_the_name_is_kept_before_the_host() {
    let downloads = [download(
        1,
        Run::Going {
            received: 1_887_437,
            total: Some(4 * 1_048_576),
        },
    )];
    let line = text(&downloads, 52).lines().next().unwrap().to_owned();
    assert!(
        line.starts_with("file1.zip  running  1.8 MiB of 4.0 MiB  45%"),
        "{line}"
    );
}
