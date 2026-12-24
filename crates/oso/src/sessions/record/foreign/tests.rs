//! Lines of drivers this oso does not know: read apart from the sessions, written back byte for
//! byte, and said in few words (ADR 0341, step 4).
//!
//! Must not depend on: `app`; each test has a state directory of its own.

use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

use super::super::{FILE, MAX_BYTES, MAX_SESSIONS, read, write};
use super::left_alone;
use crate::sessions::identity::SessionId;

/// A record as a newer oso may write it: a session of Claude's, then one of a driver this oso
/// does not know, with keys and values it does not know either, and spaces no oso writes.
const NEWER: &str = concat!(
    r#"{"id":"0a0a0a0a-0a0a-4a0a-8a0a-0a0a0a0a0a0a","name":"oso-1","directory":"/work/oso","origin":"person","pinned":false,"archived":false,"native":true,"changed":20}"#,
    "\n",
    r#"{ "id":"0b0b0b0b-0b0b-4b0b-8b0b-0b0b0b0b0b0b","name":"oso 2","directory":"/work/oso","native":true,"driver":"opencode","conversation":"ses_\u0061bc","later":[1.50,{"é":null}],"wake":"often","changed":30 }"#,
    "\n",
);

struct Scratch(PathBuf);

impl Scratch {
    /// A state directory whose record holds `text`.
    fn holding(name: &str, text: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "oso-foreign-{name}-{}-{:?}",
            std::process::id(),
            std::time::SystemTime::now()
        ));
        fs::create_dir_all(&dir).unwrap();
        let scratch = Self(dir);
        write(&scratch.oso(), &[], &HashSet::new()).unwrap();
        fs::write(scratch.oso().join(FILE), text).unwrap();
        scratch
    }

    fn oso(&self) -> PathBuf {
        self.0.join("oso")
    }

    fn text(&self) -> String {
        fs::read_to_string(self.oso().join(FILE)).unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The session `n`'s line, with `more` in it.
fn line(n: u8, more: &str) -> String {
    let id = SessionId::from_random([n; 16]);
    format!(r#"{{"id":"{id}","name":"a","directory":"/w","changed":{n}{more}}}"#)
}

#[test]
fn a_newer_osos_session_is_no_session_here_and_its_line_stays_byte_for_byte() {
    let scratch = Scratch::holding("newer", NEWER);
    let theirs = NEWER.lines().nth(1).unwrap();
    let kept = read(&scratch.oso());
    let [mut ours] = <[_; 1]>::try_from(kept.sessions).unwrap();
    assert_eq!(ours.name, "oso-1");
    let [one] = kept.foreign.as_slice() else {
        panic!("{:?}", kept.foreign);
    };
    assert_eq!(one.driver.as_deref(), Some("opencode"));
    assert_eq!((one.changed, one.archived), (30, false));
    // Write after write, as this oso's session changes, is archived, and goes.
    let known: HashSet<SessionId> = [ours.id.clone()].into();
    for _ in 0..3 {
        ours.archived = !ours.archived;
        ours.changed += 7;
        write(&scratch.oso(), std::slice::from_ref(&ours), &known).unwrap();
        let text = scratch.text();
        assert_eq!(text.lines().count(), 2, "{text}");
        assert!(text.lines().any(|line| line == theirs), "{text}");
        assert_eq!(read(&scratch.oso()).sessions, [ours.clone()]);
    }
    write(&scratch.oso(), &[], &known).unwrap();
    assert_eq!(scratch.text(), format!("{theirs}\n"));
}

#[test]
fn any_driver_but_claudes_is_foreign_and_none_is_claudes() {
    for (more, foreign) in [
        ("", false),
        (r#","driver":null"#, false),
        (r#","driver":"claude""#, false),
        (r#","driver":"Claude""#, true),
        (r#","driver":"""#, true),
        (r#","driver":3"#, true),
        (r#","driver":{"name":"claude"}"#, true),
    ] {
        let scratch = Scratch::holding("drivers", &line(1, more));
        let kept = read(&scratch.oso());
        let counts = (kept.sessions.len(), kept.foreign.len());
        assert_eq!(counts, if foreign { (0, 1) } else { (1, 0) }, "{more}");
    }
}

/// Its directory is told, for the worktree that holds it, only where it is an absolute path.
#[test]
fn a_foreign_sessions_directory_is_told_if_it_is_absolute() {
    for (directory, told) in [
        (r#""/work/oso""#, Some("/work/oso")),
        (r#""work""#, None),
        (r#""./work""#, None),
        ("7", None),
        ("null", None),
    ] {
        let id = "0a0a0a0a-0a0a-4a0a-8a0a-0a0a0a0a0a0a";
        let line = format!(r#"{{"id":"{id}","directory":{directory},"driver":"x"}}"#);
        let scratch = Scratch::holding("directory", &line);
        let foreign = read(&scratch.oso()).foreign;
        assert_eq!(foreign[0].directory, told.map(PathBuf::from), "{directory}");
    }
}

#[test]
fn a_session_of_claudes_is_written_with_no_driver() {
    let scratch = Scratch::holding("claude", &line(1, r#","native":true,"driver":"claude""#));
    let sessions = read(&scratch.oso()).sessions;
    write(&scratch.oso(), &sessions, &HashSet::new()).unwrap();
    assert!(!scratch.text().contains("driver"), "{}", scratch.text());
}

#[test]
fn a_line_with_no_sessions_id_is_dropped_whatever_its_driver() {
    let bad = r#"{"id":"x","driver":"opencode","changed":1}"#;
    let none = r#"{"driver":"opencode","changed":1}"#;
    let scratch = Scratch::holding("ids", &format!("{bad}\n{none}\n"));
    assert_eq!(read(&scratch.oso()), Default::default());
    write(&scratch.oso(), &[], &HashSet::new()).unwrap();
    assert_eq!(scratch.text(), "");
}

#[test]
fn the_last_line_of_an_id_wins_of_either_kind() {
    let (claude, other) = (line(1, ""), line(1, r#","driver":"opencode""#));
    let scratch = Scratch::holding("last", &format!("{claude}\n{other}\n"));
    let kept = read(&scratch.oso());
    assert_eq!((kept.sessions.len(), kept.foreign.len()), (0, 1));
    fs::write(scratch.oso().join(FILE), format!("{other}\n{claude}\n")).unwrap();
    let kept = read(&scratch.oso());
    assert_eq!((kept.sessions.len(), kept.foreign.len()), (1, 0));
}

/// This oso's word on a session it holds, or has removed, wins over a line of another oso's that
/// gives the session a driver not known: no id is written twice, none comes back.
#[test]
fn a_foreign_line_of_a_session_held_or_removed_here_is_not_written_back() {
    let scratch = Scratch::holding("held", &line(1, ""));
    let ours = read(&scratch.oso()).sessions;
    let known: HashSet<SessionId> = ours.iter().map(|session| session.id.clone()).collect();
    let theirs = line(1, r#","driver":"opencode""#);
    for (sessions, known, kept) in [
        (ours.as_slice(), &HashSet::new(), (1, 0)),
        (&[], &known, (0, 0)),
        (&[], &HashSet::new(), (0, 1)),
    ] {
        fs::write(scratch.oso().join(FILE), &theirs).unwrap();
        write(&scratch.oso(), sessions, known).unwrap();
        let text = scratch.text();
        assert_eq!(text.lines().count(), kept.0 + kept.1, "{text}");
        let read = read(&scratch.oso());
        assert_eq!((read.sessions.len(), read.foreign.len()), kept, "{text}");
    }
}

#[test]
fn foreign_lines_count_among_the_most_sessions_and_bytes() {
    let driver = r#","driver":"opencode""#;
    let scratch = Scratch::holding(
        "caps",
        &format!("{}\n{}\n", line(1, driver), line(9, driver)),
    );
    let one = read(&Scratch::holding("one", &line(5, "")).oso())
        .sessions
        .remove(0);
    let many = |directory: String| -> Vec<_> {
        (0..MAX_SESSIONS - 1)
            .map(|n| {
                let mut bytes = [0xff; 16];
                bytes[..8].copy_from_slice(&(n as u64).to_le_bytes());
                let mut session = one.clone();
                session.id = SessionId::from_random(bytes);
                session.directory = PathBuf::from(&directory);
                session
            })
            .collect()
    };
    // Room for one of the two: the one that changed last stays.
    write(&scratch.oso(), &many("/w".into()), &HashSet::new()).unwrap();
    let kept = read(&scratch.oso());
    assert_eq!(kept.sessions.len(), MAX_SESSIONS - 1);
    assert_eq!(kept.foreign.len(), 1);
    assert_eq!(kept.foreign[0].changed, 9);
    // Within the bytes the file may have, whatever is dropped for them.
    let long = many(format!("/{}", "d".repeat(4000)));
    write(&scratch.oso(), &long, &HashSet::new()).unwrap();
    assert!(scratch.text().len() as u64 <= MAX_BYTES);
    assert_eq!(read(&scratch.oso()).foreign.len(), 1);
}

#[test]
fn what_is_left_alone_is_said_in_plain_words_and_archived_ones_are_not() {
    let said = |lines: &[String]| {
        let scratch = Scratch::holding("said", &lines.join("\n"));
        left_alone(&read(&scratch.oso()).foreign)
    };
    let of = |n: u8, name: &str| line(n, &format!(r#","driver":"{name}""#));
    assert_eq!(said(&[line(1, "")]), None);
    assert_eq!(
        said(&[of(1, "opencode")]).as_deref(),
        Some("1 session left alone: this oso does not know its driver (opencode)")
    );
    assert_eq!(
        said(&[of(1, "opencode"), of(2, "opencode"), of(3, "b-2")]).as_deref(),
        Some("3 sessions left alone: this oso does not know their drivers (b-2, opencode)")
    );
    assert_eq!(
        said(&[of(1, "a"), of(2, "b"), of(3, "c"), of(4, "d")]).as_deref(),
        Some("4 sessions left alone: this oso does not know their drivers (a, b, c, …)")
    );
    // What the record holds is not oso's word: a name that is no plain one is not said.
    for name in ["Open Code", "\\u001b[2J", "abcdefghijklmnopq", "é", ""] {
        assert_eq!(
            said(&[of(1, name)]).as_deref(),
            Some("1 session left alone: this oso does not know its driver"),
            "{name}"
        );
    }
    let archived = line(1, r#","driver":"opencode","archived":true"#);
    assert_eq!(said(&[archived]), None);
}
