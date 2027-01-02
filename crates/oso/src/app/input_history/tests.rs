//! What becomes of the answers, and the file over a quit, a clear and another instance.
//!
//! Must not depend on: the app or the window.

use oso_core::buffer::Buffer;

use super::*;
use crate::app::stamped::{History, parse, text};

fn editor() -> Editor {
    Editor::with_buffer(Buffer::from_text("main.rs", ""))
}

fn answer(history: &str, text: &str, listed: bool) -> RecordedAnswer {
    RecordedAnswer {
        history: history.to_owned(),
        text: text.to_owned(),
        listed,
    }
}

fn texts(answers: &Answers) -> Vec<String> {
    let entries = &answers.kept.history().entries;
    entries.iter().map(|entry| entry.text.to_string()).collect()
}

#[test]
fn a_row_is_kept_and_what_is_typed_past_the_list_is_not() {
    let (editor, mut answers) = (editor(), Answers::default());
    for (history, text, listed, judged) in [
        ("command", "find-file", true, Judged::Kept),
        ("git-pull-source", "origin/main", true, Judged::Kept),
        (
            "git-pull-source",
            "https://a:token@host/x",
            false,
            Judged::Left,
        ),
        ("worktree-branch", "my-new-branch", false, Judged::Left),
        ("apropos", "window split", false, Judged::Kept),
        ("shell-command", "curl -H token", false, Judged::Left),
        ("isearch", "needle", false, Judged::Left),
        ("buffer", "main.rs", true, Judged::Kept),
        ("buffer", "a-new-buffer", false, Judged::Left),
        ("buffer", "no-longer-there", true, Judged::Left),
    ] {
        let judged_as = answers.judge(&editor, &answer(history, text, listed));
        assert_eq!(judged_as, judged, "{history} {text}");
    }
    assert_eq!(
        texts(&answers),
        ["main.rs", "window split", "origin/main", "find-file"]
    );
}

#[test]
fn a_buffer_that_may_hold_secrets_is_not_kept_whatever_its_name() {
    let secret = Buffer::visiting("/w/.ssh/main.rs".into());
    let (editor, mut answers) = (Editor::with_buffer(secret), Answers::default());
    let (_, buffer) = editor.current();
    let name = buffer.name().to_owned();
    assert!(buffer.is_secret());
    let judged = answers.judge(&editor, &answer("buffer", &name, true));
    assert_eq!(judged, Judged::Left);
}

#[cfg(unix)]
#[test]
fn a_place_is_kept_once_something_is_there_and_not_after_a_clear() {
    let (editor, mut answers) = (editor(), Answers::default());
    for (id, text) in [(0, "/w/there"), (1, "/w/gone"), (2, "/w/late")] {
        let answer = answer("file", text, false);
        assert_eq!(answers.judge(&editor, &answer), Judged::Place);
        answers.places.push_back((id, answer));
    }
    answers.looked(1, false);
    answers.looked(0, true);
    answers.looked(0, true);
    assert_eq!(texts(&answers), ["/w/there"]);
    answers.forget();
    answers.looked(2, true);
    assert_eq!(texts(&answers), ["/w/there"], "its clear came first");
}

#[test]
fn what_the_file_held_goes_behind_what_the_editor_has_once() {
    let (mut editor, mut answers) = (editor(), Answers::default());
    editor.carry_history("command", ["carried".to_owned(), "both".to_owned()]);
    answers.kept.note("command", "both");
    answers.kept.note("command", "filed");
    answers.give(&mut editor);
    answers.kept.note("command", "another instance's");
    answers.give(&mut editor);
    let (name, held) = editor.histories().next().unwrap();
    assert_eq!(name, "command");
    assert_eq!(held.collect::<Vec<_>>(), ["carried", "both", "filed"]);
}

#[test]
fn a_clear_before_the_file_is_read_gives_nothing_of_it() {
    let (mut editor, mut answers) = (editor(), Answers::default());
    answers.forget();
    answers.kept.note("command", "filed");
    answers.give(&mut editor);
    assert_eq!(editor.histories().count(), 0);
}

#[test]
fn an_answer_given_again_is_once_in_the_file_at_its_latest_stamp() {
    let mut ours: History<Answer> = History::default();
    ours.note("command", "a", 10);
    ours.note("command", "b", 11);
    ours.note("command", "a", 12);
    let mut theirs: History<Answer> = History::default();
    theirs.note("command", "b", 20);
    ours.merge(&theirs);
    let held: Vec<_> = (ours.entries.iter())
        .map(|one| (&*one.text, one.at))
        .collect();
    assert_eq!(held, [("b", 20), ("a", 12)]);
}

#[test]
fn lines_the_rules_do_not_keep_now_leave_the_file() {
    let lines = [
        r#"{"cleared":0,"version":1}"#,
        r#"{"at":5,"history":"command","text":"find-file"}"#,
        r#"{"at":4,"history":"shell-command","text":"curl token"}"#,
        r#"{"at":3,"history":"file","text":"/w/.env"}"#,
        r#"{"at":2,"history":"command","text":"a\nb"}"#,
        r#"{"at":1,"history":"command"}"#,
        "garbage",
    ]
    .join("\n");
    let history: History<Answer> = parse(lines.as_bytes()).unwrap();
    let kept = "{\"cleared\":0,\"version\":1}\n\
                {\"at\":5,\"history\":\"command\",\"text\":\"find-file\"}\n";
    assert_eq!(text(&history), kept);
    assert!(!format!("{history:?}").contains("find-file"));
}

/// Two instances on one file, as a restart has for a moment, and a clear against both.
#[cfg(unix)]
mod on_disk {
    use std::fs;
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::PathBuf;

    use super::*;
    use crate::app::stamped::{read, write};

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(test: &str) -> Self {
            let name = format!("oso-input-history-{}-{test}", std::process::id());
            let path = fs::canonicalize(std::env::temp_dir()).unwrap().join(name);
            let _ = fs::remove_dir_all(&path);
            fs::create_dir(&path).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
            Self(path)
        }

        fn texts(&self) -> Vec<String> {
            let held: History<Answer> = read(&self.0).unwrap();
            held.entries
                .iter()
                .map(|one| one.text.to_string())
                .collect()
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn neither_instance_loses_the_others_answers() {
        let scratch = Scratch::new("two");
        let (mut one, mut other) = (History::<Answer>::default(), History::<Answer>::default());
        one.note("command", "one's", 10);
        other.note("command", "other's", 11);
        write(&scratch.0, &one, false).unwrap();
        write(&scratch.0, &other, false).unwrap();
        one.note("command", "one's", 12);
        write(&scratch.0, &one, false).unwrap();
        assert_eq!(scratch.texts(), ["one's", "other's"]);
    }

    /// The instance going wrote its answers and the new one read them. A clear in the new one
    /// holds when the one going writes once more, and what is answered next is kept.
    #[test]
    fn a_clear_in_the_new_instance_beats_a_late_write_of_the_one_going() {
        let scratch = Scratch::new("restart");
        let mut going = History::<Answer>::default();
        going.note("command", "before", 10);
        write(&scratch.0, &going, false).unwrap();
        let mut new: History<Answer> = read(&scratch.0).unwrap();
        new.clear(20);
        write(&scratch.0, &new, true).unwrap();
        write(&scratch.0, &going, false).unwrap();
        assert!(scratch.texts().is_empty(), "{:?}", scratch.texts());
        new.note("command", "after", 21);
        write(&scratch.0, &new, false).unwrap();
        assert_eq!(scratch.texts(), ["after"]);
    }

    /// The other way: cleared in the one going, before the new one reads.
    #[test]
    fn a_clear_in_the_instance_going_is_what_the_new_one_reads() {
        let scratch = Scratch::new("going");
        let mut going = History::<Answer>::default();
        going.note("command", "before", 10);
        write(&scratch.0, &going, false).unwrap();
        going.clear(20);
        write(&scratch.0, &going, true).unwrap();
        let mut answers = Answers::default();
        let read = Event::Known(read(&scratch.0).unwrap());
        assert_eq!(answers.kept.took(read), (true, None));
        let mut editor = editor();
        answers.give(&mut editor);
        assert_eq!(editor.histories().count(), 0);
    }
}
