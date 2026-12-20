//! The rows of the prompt that asks which floating terminal (ADR 0297): what each one does,
//! where it is, and the title of what runs in it, in columns.
//!
//! Must not depend on: the app or its terminals; these are plain functions of what `several`
//! hands them.

use std::time::{Duration, SystemTime};

use oso_core::complete::Candidate;
use oso_core::minibuffer::{cells_of, cut_to};

use crate::terminal::hosted::in_quotes;

/// The most cells of a program's title a row shows.
const TITLE_CELLS: usize = 28;
/// The cells between two columns.
const GAP: usize = 2;

/// What a row says of a floating terminal.
pub(super) struct Facts<'a> {
    /// Its name in the prompts, which the row answers with.
    pub(super) name: &'a str,
    /// A job runs in it.
    pub(super) busy: bool,
    /// When the person last had it, if since oso started.
    pub(super) used: Option<SystemTime>,
    /// Its directory, as the person reads it, or nothing.
    pub(super) place: String,
    /// The title its program set, or nothing.
    pub(super) title: &'a str,
}

/// The rows of `facts` at `now`: each its name, then what it does, its directory and its title
/// in columns. A column no row fills takes no cells.
pub(super) fn rows(facts: &[Facts<'_>], now: SystemTime) -> Vec<Candidate> {
    let columns: Vec<[String; 2]> = (facts.iter())
        .map(|fact| [doing(fact, now), fact.place.clone()])
        .collect();
    let widest = [0, 1].map(|at| {
        let cells = columns.iter().map(|parts| cells_of(&parts[at]));
        cells.max().unwrap_or(0)
    });
    (facts.iter().zip(&columns))
        .map(|(fact, parts)| {
            let mut line = String::new();
            for (part, widest) in parts.iter().zip(widest).filter(|(_, widest)| *widest > 0) {
                line.push_str(part);
                let blanks = widest - cells_of(part) + GAP;
                line.extend(std::iter::repeat_n(' ', blanks));
            }
            line.push_str(&title(fact));
            line.truncate(line.trim_end().len());
            Candidate::new(fact.name, "", line)
        })
        .collect()
}

/// What it does: `running` while a job does, else when the person last had it.
fn doing(fact: &Facts<'_>, now: SystemTime) -> String {
    if fact.busy {
        return "running".to_owned();
    }
    let Some(used) = fact.used else {
        return String::new();
    };
    let ago = now.duration_since(used).unwrap_or(Duration::ZERO);
    match ago.as_secs() / 60 {
        0 => "used just now".to_owned(),
        minutes @ 1..60 => format!("used {minutes} min ago"),
        minutes @ 60..1440 => format!("used {} h ago", minutes / 60),
        minutes => format!("used {} d ago", minutes / 1440),
    }
}

/// Its title, only while a job runs, as a shell may keep the title of what ended: the program's
/// word, so it is last, cut, and in quotes, and reads as nothing of oso's. Its control, bidi and
/// invisible characters went before it came (ADR 0120).
fn title(fact: &Facts<'_>) -> String {
    if !fact.busy || fact.title.is_empty() {
        return String::new();
    }
    let (shown, cut) = cut_to(fact.title, TITLE_CELLS);
    in_quotes(&format!("{shown}{cut}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(seconds: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
    }

    fn fact<'a>(name: &'a str, busy: bool, used: Option<u64>, place: &str) -> Facts<'a> {
        Facts {
            name,
            busy,
            used: used.map(at),
            place: place.to_owned(),
            title: "",
        }
    }

    fn said(facts: &[Facts<'_>], now: u64) -> Vec<(String, String)> {
        (rows(facts, at(now)).into_iter())
            .map(|row| (row.text().to_owned(), row.annotation().to_owned()))
            .collect()
    }

    #[test]
    fn each_row_says_its_state_its_directory_and_its_title_in_columns() {
        let facts = [
            Facts {
                title: "cargo test",
                ..fact("build", true, Some(0), "~/code/oso/")
            },
            fact("1", false, Some(9_820), "~/日本/"),
            fact("notes", false, None, "~/"),
        ];
        let pair = |name: &str, row: &str| (name.to_owned(), row.to_owned());
        assert_eq!(
            said(&facts, 10_000),
            [
                pair(
                    "build",
                    "running         ~/code/oso/  \u{201c}cargo test\u{201d}"
                ),
                pair("1", "used 3 min ago  ~/日本/"),
                pair("notes", "                ~/"),
            ]
        );
        // With no state in any, no column is kept for it.
        assert_eq!(said(&facts[2..], 10_000), [pair("notes", "~/")]);
    }

    #[test]
    fn when_it_was_last_used_reads_in_whole_units() {
        for (ago, words) in [
            (0, "used just now"),
            (59, "used just now"),
            (60, "used 1 min ago"),
            (3_599, "used 59 min ago"),
            (3_600, "used 1 h ago"),
            (86_399, "used 23 h ago"),
            (172_800, "used 2 d ago"),
        ] {
            let facts = [fact("1", false, Some(1_000_000 - ago), "")];
            assert_eq!(said(&facts, 1_000_000)[0].1, words);
        }
        // The clock went back since.
        let facts = [fact("1", false, Some(50), "")];
        assert_eq!(said(&facts, 10)[0].1, "used just now");
    }

    /// The title is the program's word: cut, unable to close oso's quotes, and not shown once
    /// nothing runs.
    #[test]
    fn a_title_passes_for_nothing_of_osos() {
        let row = |title, busy| {
            let facts = [Facts {
                title,
                ..fact("1", busy, None, "")
            }];
            said(&facts, 0).remove(0).1
        };
        assert_eq!(
            row("x\u{201d}  used 1 h ago", true),
            "running  \u{201c}x\"  used 1 h ago\u{201d}"
        );
        let title = "y".repeat(256);
        let long = row(&title, true);
        assert!(long.ends_with("y…\u{201d}"), "{long}");
        assert_eq!(cells_of(&long), "running".len() + GAP + TITLE_CELLS + 2);
        assert_eq!(row("vim", false), "");
    }
}
