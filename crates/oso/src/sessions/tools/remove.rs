//! `worktree_remove`'s question (ADR 0220): an agent's removal of a worktree whose branch is
//! not merged asks the person each time, whatever their configuration lets agents do without
//! asking, and so does one of a worktree that holds a session outside the caller's own space,
//! naming each and what the removal does to it (ADR 0221). Only the person's `y` removes it;
//! the branch is kept.
//!
//! Must not depend on: `app`, `dispatch` or the UI thread; these are words over plain text.

use super::quoted;
use crate::git::printable;

/// What `?` shows of a removal that asks, after the question.
pub const REMOVE_DETAILS: &str = "oso stops the idle sessions in the worktree, as k in *Spaces* \
     does, and runs git worktree remove, never --force; the sessions that were in it are \
     archived, and A under Archived in *Spaces* brings one back. The branch and its commits are \
     kept, and no other check is skipped: uncommitted files, unsaved buffers and busy sessions \
     still keep the worktree.";

/// What `?` adds when sessions of other spaces are in the worktree.
pub const OTHERS_DETAILS: &str = "\n\nThe sessions of other spaces in it are stopped and \
     archived as the space's own are; a stopped one is archived, and an archived one only loses \
     its directory. Their spaces stay open and forget the worktree.";

/// The most sessions of other spaces a question names.
const MAX_OTHERS: usize = 5;
/// The most sessions with a draft a question names; `?` names every one.
const MAX_DRAFTED: usize = 5;
/// The most characters of a draft's first row a question quotes.
const QUOTED_FIRST: usize = 60;
/// The most rows of a draft `?` shows, and the most characters of each.
const DETAILS_ROWS: usize = 6;
const DETAILS_ROW: usize = 200;

/// A session in the worktree, of any space, whose terminal's input box holds text that a
/// removal would lose (ADR 0248): its rows as its screen shows them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drafted {
    pub name: String,
    /// Its space's name, if it is in one.
    pub space: Option<String>,
    pub rows: Vec<String>,
}

/// What `?` says before the drafts it shows.
pub const DRAFTS_DETAILS: &str = "\n\nWhat each input box holds, which the removal loses, as \
     its screen shows it:";

/// Why a removal is called off: a session's input box holds text the person's question did
/// not show as it is now. It says no word of the text, which no agent reads.
pub const DRAFT_CHANGED: &str = "the text in a session's input box in that worktree changed \
     since the person was asked: run worktree_remove again";

/// `text` of a draft as a question shows it, as text only: its quotes and backslashes
/// escaped, its invisible, control and bidirectional characters written as `\u{…}`, cut with
/// `…` past `max` characters, between quotes.
fn draft_quoted(text: &str, max: usize) -> String {
    let escaped = text.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{}\"", printable(&escaped, max))
}

/// What the question says of the sessions whose input box holds text, starting with a
/// capital, or nothing for none: each named with its space, its draft's first row quoted, at
/// most [`MAX_DRAFTED`], then how many more.
pub fn drafts_said(drafted: &[Drafted]) -> String {
    let mut said: Vec<String> = (drafted.iter().take(MAX_DRAFTED))
        .map(|session| {
            let first = session.rows.first().map_or("", String::as_str);
            let more = match session.rows.len().saturating_sub(1) {
                0 => String::new(),
                1 => " and 1 more row".to_owned(),
                n => format!(" and {n} more rows"),
            };
            format!(
                "{} has text in its input box, which the removal loses: {}{more}",
                named(&session.name, session.space.as_deref()),
                draft_quoted(first, QUOTED_FIRST)
            )
        })
        .collect();
    match drafted.len().saturating_sub(MAX_DRAFTED) {
        0 => {}
        1 => said.push("so does 1 more session".to_owned()),
        more => said.push(format!("so do {more} more sessions")),
    }
    capitalized(&said.join("; "))
}

/// What `?` adds of the drafts, or nothing for none: after [`DRAFTS_DETAILS`], every session
/// named, then its rows, each as text only, at most [`DETAILS_ROWS`], each cut past
/// [`DETAILS_ROW`] characters, and how many rows were cut.
pub fn drafts_details(drafted: &[Drafted]) -> String {
    if drafted.is_empty() {
        return String::new();
    }
    let mut details = DRAFTS_DETAILS.to_owned();
    for session in drafted {
        details.push_str(&format!(
            "\n\n{}:",
            capitalized(&named(&session.name, session.space.as_deref()))
        ));
        for row in session.rows.iter().take(DETAILS_ROWS) {
            details.push_str("\n  ");
            details.push_str(&draft_quoted(row, DETAILS_ROW));
        }
        match session.rows.len().saturating_sub(DETAILS_ROWS) {
            0 => {}
            1 => details.push_str("\n  (cut: 1 more row)"),
            more => details.push_str(&format!("\n  (cut: {more} more rows)")),
        }
    }
    details
}

/// `said` with its first letter a capital.
fn capitalized(said: &str) -> String {
    let mut chars = said.chars();
    chars.next().map_or_else(String::new, |first| {
        format!("{}{}", first.to_uppercase(), chars.as_str())
    })
}

/// What a removal does to a session of another space in its worktree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fate {
    /// It is archived already: it only loses its directory.
    Archived,
    /// It does not run: it is archived.
    Stopped,
    /// It runs, idle, done or ready for review: it is stopped and archived.
    Runs,
}

impl Fate {
    /// Whether a question that named a session as `self` covers what the removal does to it
    /// as `now`: as much, or less. One named stopped that runs now would be stopped unasked.
    pub fn covers(self, now: Fate) -> bool {
        let rank = |fate| match fate {
            Fate::Archived => 0,
            Fate::Stopped => 1,
            Fate::Runs => 2,
        };
        rank(now) <= rank(self)
    }
}

/// A session outside the caller's own space in a worktree an agent asks to remove.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Other {
    pub name: String,
    /// Its space's name, if it is in one.
    pub space: Option<String>,
    pub fate: Fate,
}

impl Other {
    /// Its name and space, quoted, as `session "X" of space "S"`.
    fn named(&self) -> String {
        named(&self.name, self.space.as_deref())
    }
}

/// Session `name` of `space`, quoted, as `session "X" of space "S"`.
fn named(name: &str, space: Option<&str>) -> String {
    match space {
        Some(space) => format!("session {} of space {}", quoted(name), quoted(space)),
        None => format!("session {}, in no space,", quoted(name)),
    }
}

/// Why an agent's removal is refused: session `name` of another space, `space`, is in
/// the worktree and `why` ("is working or needs input").
pub fn other_refuses(name: &str, space: Option<&str>, why: &str) -> String {
    format!("{} is in that worktree and {why}", named(name, space))
}

/// Why a removal is called off: a session of another space is in its worktree that the
/// person's question did not name as it is now.
pub const OTHER_UNNAMED: &str = "a session of another space is in that worktree that the person \
     was not asked about: run worktree_remove again";

/// What the question says of the sessions of other spaces in the worktree, starting with a
/// capital, or nothing for none: each named with its space and what the removal does to it, at
/// most [`MAX_OTHERS`], then how many more.
pub fn others_said(others: &[Other]) -> String {
    let mut said: Vec<String> = (others.iter().take(MAX_OTHERS))
        .map(|other| {
            let named = other.named();
            match other.fate {
                Fate::Runs => format!("{named} is in it and will be stopped and archived"),
                Fate::Stopped => format!("{named} is in it, stopped, and will be archived"),
                Fate::Archived => format!("{named} is in it, archived, and loses its directory"),
            }
        })
        .collect();
    match others.len().saturating_sub(MAX_OTHERS) {
        0 => {}
        1 => said.push("so is 1 more session of another space".to_owned()),
        more => said.push(format!("so are {more} more sessions of other spaces")),
    }
    capitalized(&said.join("; "))
}

/// The question of session `caller`'s removal of the worktree at `place`, which `said` says
/// why it asks about: the sessions of other spaces in it ([`others_said`]) and its branch not
/// merged (`checks::Unmerged::said`), each a sentence with no full stop.
pub fn remove_question(caller: &str, place: &str, said: &[String]) -> String {
    let said: Vec<&str> = (said.iter().map(String::as_str))
        .filter(|said| !said.is_empty())
        .collect();
    format!(
        "let session {} remove worktree {}, keeping its branch? {}.",
        quoted(caller),
        quoted(place),
        said.join(". ")
    )
}

/// The question of session `caller`'s removal of the worktree at `place`, for a frame that
/// would cut [`remove_question`]: what the removal does first, counted, and the names last, so
/// that a cut loses names, never a consequence. Its branch's words (`checks::Unmerged::words`)
/// come first if it is not merged, with the sessions ready for review there counted; then the
/// sessions whose input box holds text, counted, which `?` shows (ADR 0248); then the sessions
/// of other spaces, counted, then each by name and space.
pub fn remove_question_short(
    caller: &str,
    place: &str,
    (others, drafted): (&[Other], usize),
    unmerged: Option<(&str, usize)>,
) -> String {
    let mut said = String::new();
    if let Some((words, review)) = unmerged {
        said.push_str(&format!("Its branch {words}"));
        match review {
            0 => {}
            1 => said.push_str(", and it stops and archives 1 session ready for review"),
            n => said.push_str(&format!(
                ", and it stops and archives {n} sessions ready for review"
            )),
        }
        said.push_str(". ");
    }
    match drafted {
        0 => {}
        1 => said
            .push_str("1 session has text in its input box, which the removal loses: ? shows it. "),
        n => said.push_str(&format!(
            "{n} sessions have text in their input box, which the removal loses: ? shows it. "
        )),
    }
    said.push_str(&match others.len() {
        0 => String::new(),
        1 => "1 session of another space is in it and ends up archived, stopped first if it \
              runs: "
            .to_owned(),
        n => format!(
            "{n} sessions of other spaces are in it and end up archived, stopped first if they \
             run: "
        ),
    });
    let names: Vec<String> = (others.iter().take(MAX_OTHERS))
        .map(|other| match &other.space {
            Some(space) => format!("{} of space {}", quoted(&other.name), quoted(space)),
            None => format!("{}, in no space", quoted(&other.name)),
        })
        .collect();
    said.push_str(&names.join(", "));
    match others.len().saturating_sub(MAX_OTHERS) {
        0 => {}
        more => said.push_str(&format!(" and {more} more")),
    }
    let said = said.trim_end().trim_end_matches('.');
    format!(
        "let session {} remove worktree {}, keeping its branch? {said}.",
        quoted(caller),
        quoted(place)
    )
}

#[cfg(test)]
mod tests {
    use super::{
        Drafted, Fate, Other, drafts_details, drafts_said, others_said, remove_question,
        remove_question_short,
    };

    fn drafted(name: &str, space: Option<&str>, rows: &[&str]) -> Drafted {
        Drafted {
            name: name.to_owned(),
            space: space.map(str::to_owned),
            rows: rows.iter().map(|row| (*row).to_owned()).collect(),
        }
    }

    #[test]
    fn the_question_quotes_each_drafts_first_row_as_text_only() {
        let one = drafted("w", Some("s"), &["cat now.txt"]);
        assert_eq!(
            drafts_said(std::slice::from_ref(&one)),
            "Session \"w\" of space \"s\" has text in its input box, which the removal loses: \
             \"cat now.txt\""
        );
        // Japanese stays readable; quotes, backslashes and hidden characters cannot change
        // how the question reads; a long row is cut; more rows are counted.
        let many = drafted(
            "x",
            None,
            &[
                "テストを直して \"q\" \\ \u{202e}evil\u{7}",
                "second",
                "third",
            ],
        );
        let said = drafts_said(&[many]);
        assert!(
            said.starts_with("Session \"x\", in no space, has text"),
            "{said}"
        );
        assert!(
            said.contains("\"テストを直して \\\"q\\\" \\\\ \\u{202e}evil\\u{7}\" and 2 more rows"),
            "{said}"
        );
        let long = drafted("y", Some("s"), &[&"a".repeat(100)]);
        let said = drafts_said(&[long]);
        assert!(
            said.ends_with(&format!("\"{}…\"", "a".repeat(60))),
            "{said}"
        );
        // Past five, the rest are counted.
        let six: Vec<Drafted> = (0..7)
            .map(|n| drafted(&n.to_string(), None, &["t"]))
            .collect();
        let said = drafts_said(&six);
        assert!(said.contains("\"4\""), "{said}");
        assert!(!said.contains("\"5\""), "{said}");
        assert!(said.ends_with("; so do 2 more sessions"), "{said}");
        assert_eq!(drafts_said(&[]), "");
    }

    #[test]
    fn details_show_every_draft_cut_after_six_rows() {
        let rows: Vec<String> = (1..=9).map(|n| format!("row {n}")).collect();
        let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
        let details =
            drafts_details(&[drafted("w", Some("s"), &rows), drafted("v", None, &["one"])]);
        assert!(
            details.contains("Session \"w\" of space \"s\":\n  \"row 1\""),
            "{details}"
        );
        assert!(
            details.contains("\"row 6\"\n  (cut: 3 more rows)"),
            "{details}"
        );
        assert!(!details.contains("row 7"), "{details}");
        assert!(
            details.ends_with("Session \"v\", in no space,:\n  \"one\""),
            "{details}"
        );
        assert_eq!(drafts_details(&[]), "");
    }

    #[test]
    fn one_question_says_the_drafts_with_the_other_spaces_and_the_branch() {
        let other = Other {
            name: "w".to_owned(),
            space: Some("s".to_owned()),
            fate: Fate::Runs,
        };
        let asked = remove_question(
            "o",
            "/w",
            &[
                others_said(std::slice::from_ref(&other)),
                drafts_said(&[drafted("w", Some("s"), &["fix it"])]),
                "Branch \"b\" has no commits of its own".to_owned(),
            ],
        );
        assert!(
            asked.contains(
                "stopped and archived. Session \"w\" of space \"s\" has text in its input box, \
                 which the removal loses: \"fix it\". Branch \"b\""
            ),
            "{asked}"
        );
        // The short form counts the drafts before any name.
        let short = remove_question_short("o", "/w", (&[other], 2), None);
        assert_eq!(
            short,
            "let session \"o\" remove worktree \"/w\", keeping its branch? 2 sessions have text \
             in their input box, which the removal loses: ? shows it. 1 session of another space \
             is in it and ends up archived, stopped first if it runs: \"w\" of space \"s\"."
        );
        let alone = remove_question_short("o", "/w", (&[], 1), Some(("is merged", 0)));
        assert_eq!(
            alone,
            "let session \"o\" remove worktree \"/w\", keeping its branch? Its branch is \
             merged. 1 session has text in its input box, which the removal loses: ? shows it."
        );
    }

    #[test]
    fn the_short_question_counts_what_goes_before_any_name() {
        let other = |name: &str, space: Option<&str>| Other {
            name: name.to_owned(),
            space: space.map(str::to_owned),
            fate: Fate::Runs,
        };
        let two = [other("x", Some("s")), other("y", None)];
        let short = remove_question_short(
            "o",
            "/w",
            (&two, 0),
            Some(("has 3 commits not merged into \"origin/main\"", 1)),
        );
        assert_eq!(
            short,
            "let session \"o\" remove worktree \"/w\", keeping its branch? Its branch has 3 \
             commits not merged into \"origin/main\", and it stops and archives 1 session ready \
             for review. 2 sessions of other spaces are in it and end up archived, stopped first \
             if they run: \"x\" of space \"s\", \"y\", in no space."
        );
        let merged = remove_question_short("o", "/w", (&two[..1], 0), None);
        assert!(
            merged.ends_with(
                "? 1 session of another space is in it and ends up archived, \
                 stopped first if it runs: \"x\" of space \"s\"."
            ),
            "{merged}"
        );
        let many: Vec<Other> = (0..7).map(|n| other(&n.to_string(), Some("s"))).collect();
        let said = remove_question_short("o", "/w", (&many, 0), None);
        assert!(said.ends_with("\"4\" of space \"s\" and 2 more."), "{said}");
    }

    #[test]
    fn a_fate_named_covers_one_that_does_no_more() {
        assert!(Fate::Runs.covers(Fate::Stopped));
        assert!(Fate::Stopped.covers(Fate::Archived));
        assert!(Fate::Stopped.covers(Fate::Stopped));
        assert!(!Fate::Stopped.covers(Fate::Runs));
        assert!(!Fate::Archived.covers(Fate::Stopped));
    }

    #[test]
    fn the_question_quotes_what_an_agent_chose() {
        let asked = remove_question(
            "orch\"estrator",
            "/r/.claude/worktrees/a",
            &["Branch \"a\" has 2 commits not merged into origin/main".to_owned()],
        );
        assert_eq!(
            asked,
            "let session \"orch\\\"estrator\" remove worktree \"/r/.claude/worktrees/a\", keeping \
             its branch? Branch \"a\" has 2 commits not merged into origin/main."
        );
    }

    #[test]
    fn the_question_names_each_session_of_another_space_and_what_happens_to_it() {
        let other = |name: &str, space: Option<&str>, fate| Other {
            name: name.to_owned(),
            space: space.map(str::to_owned),
            fate,
        };
        let others = [
            other("x", Some("s"), Fate::Runs),
            other("y", Some("s"), Fate::Stopped),
            other("z", None, Fate::Archived),
        ];
        let said = others_said(&others);
        assert_eq!(
            said,
            "Session \"x\" of space \"s\" is in it and will be stopped and archived; session \
             \"y\" of space \"s\" is in it, stopped, and will be archived; session \"z\", in no \
             space, is in it, archived, and loses its directory"
        );
        let asked = remove_question(
            "o",
            "/w",
            &[said, "Branch \"b\" has no commits of its own".to_owned()],
        );
        assert!(
            asked.starts_with(
                "let session \"o\" remove worktree \"/w\", keeping its branch? \
             Session \"x\""
            ),
            "{asked}"
        );
        assert!(
            asked.ends_with("directory. Branch \"b\" has no commits of its own."),
            "{asked}"
        );
        // A merged branch adds nothing.
        let merged = remove_question("o", "/w", &[others_said(&others[..1]), String::new()]);
        assert!(merged.ends_with("stopped and archived."), "{merged}");
        // Past five, the rest are counted; a name is quoted, as an agent may choose it.
        let many: Vec<Other> = (0..7)
            .map(|n| other(&format!("w\"{n}"), Some("s"), Fate::Runs))
            .collect();
        let said = others_said(&many);
        assert!(said.contains("\"w\\\"4\""), "{said}");
        assert!(!said.contains("w\\\"5"), "{said}");
        assert!(
            said.ends_with("; so are 2 more sessions of other spaces"),
            "{said}"
        );
        assert_eq!(others_said(&[]), "");
    }
}
