//! The text of `*report: NAME*` (ADR 0352, section 10): its parts, what it withholds, and that no worker's text can pass
//! for a line of oso's.
//!
//! Must not depend on: files, git or the app.

use super::super::reply::{Changed, Compared};
use super::super::{Claim, Outcome, Report, Status, Words};
use super::*;

fn report(summary: &str) -> Report {
    Report {
        number: 2,
        filed: "2026-12-28T04:02:11+09:00".to_owned(),
        read: false,
        words: Words {
            status: Status::Done,
            summary: summary.to_owned(),
            commands: vec![Claim {
                command: "just test".to_owned(),
                outcome: Outcome::Passed,
                note: None,
            }],
            left: vec!["the docs".to_owned()],
            stopped: None,
        },
    }
}

fn facts() -> Facts {
    Facts {
        since: Compared {
            since: Since::Changed(1),
            secret: 0,
        },
        tree: Ok(Tree {
            commit: "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d".to_owned(),
            branch: Some("fix-login".to_owned()),
            compared_with: "origin/main".to_owned(),
            files: ["src/login.rs", "../out", "/etc/hosts"]
                .map(|path| Changed {
                    path: path.to_owned(),
                    lines: Some((12, 3)),
                })
                .to_vec(),
            more_files: 0,
            uncommitted: 1,
            secret: 1,
            not_looked_at: 0,
        }),
        unsaved: 0,
        shared: false,
        commands: vec![Checked {
            mark: Mark::Ran(End::Status(1)),
            differs: true,
            edited_after: false,
            by_subagent: false,
            directory: None,
        }],
    }
}

fn ran(text: Text) -> Ran {
    Ran {
        from: From::Stream,
        gap: false,
        earlier_not_kept: 0,
        withheld: 0,
        more: false,
        commands: vec![Command {
            number: 7,
            text,
            end: End::Status(1),
            named: true,
            by_subagent: false,
            directory: None,
        }],
    }
}

#[test]
fn oso_speaks_first_then_the_worker_then_its_commands() {
    let page = page(
        "fix-login",
        &report("Done."),
        &facts(),
        &ran(Text::MayHoldSecret),
    );
    assert_eq!(
        page.text,
        "\
Report 2 of fix-login  2026-12-28 04:02

What oso saw
  Work tree  1 file changed since the report
  Commit     1a2b3c4d5e on fix-login
  Changed    3 files against origin/main, 1 not committed
                  +12 -3  src/login.rs
                  +12 -3  ../out
                  +12 -3  /etc/hosts
             1 file that may hold secrets, not named
  Commands   1. ran, ended with 1; the worker says another end

What the worker says  not checked by oso
  Status     done
  Summary    Done.
  Commands   1. just test
                passed
  Left       - the docs

Commands it ran  newest first
     7  ran, ended with 1; in the report
        not shown: it may hold a secret
"
    );
}

/// The list of files is read from a file that any program of the user's can write.
#[test]
fn only_a_file_under_the_worktree_opens() {
    let page = page("a", &report(""), &facts(), &ran(Text::MayHoldSecret));
    let line = page.text.lines().position(|line| line.contains("login.rs"));
    assert_eq!(page.files, [(line.unwrap(), "src/login.rs".to_owned())]);
}

#[test]
fn a_workers_text_never_begins_a_line_nor_hides_a_character() {
    let forged = "ok\nWhat oso saw\r\n  Work tree  unchanged\u{202e}\u{1b}[31m";
    let text = Text::Given {
        text: forged.to_owned(),
        whole: None,
    };
    let page = page("a\nWhat oso saw", &report(forged), &facts(), &ran(text));
    let at_the_edge: Vec<&str> = (page.text.lines())
        .filter(|line| !line.is_empty() && !line.starts_with(' '))
        .collect();
    assert_eq!(at_the_edge.len(), 4, "{at_the_edge:?}");
    assert!(at_the_edge[0].starts_with("Report 2 of a"));
    assert!(!page.text.contains(['\r', '\u{202e}', '\u{1b}']));
}
