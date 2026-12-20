//! Scenario tests of keys typed in the review menu before the file's repository is known, through
//! the [`Dispatcher`] (ADR 0037, ADR 0117): they wait in order, text among them, a macro's replay
//! too, `C-g` or another window drops them, and none answers a question one of them asked.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU.

use std::time::{Duration, Instant};

use oso_core::buffer::{Baseline, Buffer};
use oso_core::editor::{Editor, ProjectRequest, ReviewRequest, ScopeKind};
use oso_core::project::{Found, TrustList};

use super::Dispatcher;
use super::macro_tests::clipboard;
use super::motion_tests::send;
use super::review_tests::{note, notes};
use super::terminal_tests::echo;
use crate::commands::review::tests::{in_project, repository};

/// Shows the file `name` of that repository as just opened: loaded, its repository asked for.
fn open_new(editor: &mut Editor, name: &str) -> ProjectRequest {
    let path = std::path::Path::new("/home/me/src/oso").join(name);
    let mut buffer = Buffer::visiting(path.clone());
    buffer.finish_empty();
    buffer.judge_secret(Some(std::slice::from_ref(&path)));
    buffer.set_baseline(Baseline {
        location: path,
        file: None,
    });
    let id = editor.add_buffer(buffer);
    editor.show(id);
    editor.request_project(id);
    editor.take_project_requests().pop().unwrap()
}

/// An editor showing a file just opened, whose repository the host has yet to say, with the
/// request and that repository; the review menu open over it.
fn just_opened() -> (Dispatcher, Editor, (ProjectRequest, Found)) {
    let (mut editor, _) = in_project(true);
    let known = repository();
    let request = open_new(&mut editor, "b.rs");
    let mut d = Dispatcher::new();
    send(&mut d, &mut editor, "C-u C-c a v");
    assert_eq!(d.menu_name(), Some("review"));
    (d, editor, (request, known))
}

#[test]
fn keys_typed_before_the_files_repository_is_known_wait_for_it() {
    let (mut d, mut editor, (request, known)) = just_opened();
    let shown = notes(&editor);
    assert_eq!(note(&shown, 7).1, None, "nothing false is said");
    assert_eq!(
        shown.line.as_deref(),
        Some("Review \u{b7} finding the file's repository\u{2026}")
    );
    send(&mut d, &mut editor, "p 7 RET");
    assert!(editor.prompt().is_none(), "held");
    assert!(editor.take_review_requests().is_empty());
    let _ = d.run_held_for_project(&mut editor);
    assert!(editor.prompt().is_none(), "not known yet");
    editor.project_found(&request, Some(known));
    let _ = d.run_held_for_project(&mut editor);
    assert_eq!(d.menu_name(), None);
    let asked = editor.take_review_requests();
    assert!(
        matches!(
            asked.as_slice(),
            [ReviewRequest::Open { scope: ScopeKind::PullRequest, revision, .. }]
                if revision.as_deref() == Some("7")
        ),
        "{asked:?}"
    );
}

#[test]
fn held_keys_say_why_they_cannot_run_once_the_file_is_in_no_repository() {
    let (mut d, mut editor, (request, _)) = just_opened();
    send(&mut d, &mut editor, "p");
    editor.project_found(&request, None);
    let _ = d.run_held_for_project(&mut editor);
    assert_eq!(d.menu_name(), Some("review"), "the menu stays");
    assert_eq!(echo(&editor), "not in a git repository");
}

#[test]
fn c_g_drops_the_keys_held_for_a_repository_and_so_does_another_window() {
    let (mut d, mut editor, (request, known)) = just_opened();
    send(&mut d, &mut editor, "p 7 C-g");
    assert_eq!(d.menu_name(), Some("review"), "one thing at a time");
    editor.project_found(&request, Some(known));
    let _ = d.run_held_for_project(&mut editor);
    assert!(editor.prompt().is_none(), "dropped");

    let (mut d, mut editor, (request, known)) = just_opened();
    send(&mut d, &mut editor, "w");
    let other = editor.add_buffer(Buffer::new("other"));
    editor.show(other);
    editor.project_found(&request, Some(known));
    let _ = d.run_held_for_project(&mut editor);
    assert!(
        editor.take_review_requests().is_empty(),
        "not run elsewhere"
    );
    // `q` and `C-g` close the menu at once.
    for key in ["q", "C-g"] {
        let (mut d, mut editor, _) = just_opened();
        send(&mut d, &mut editor, key);
        assert_eq!(d.menu_name(), None, "{key}");
    }
}

#[test]
fn a_macro_s_replay_waits_for_the_files_repository_too() {
    let (mut d, mut editor, (request, known)) = just_opened();
    send(&mut d, &mut editor, "C-g");
    editor.project_found(&request, Some(known.clone()));
    send(&mut d, &mut editor, "C-x ( C-u C-c a v w C-x )");
    assert_eq!(editor.take_review_requests().len(), 1);
    // Another file opened, its repository not known yet.
    let request = open_new(&mut editor, "c.rs");
    send(&mut d, &mut editor, "C-x e");
    let soon = || Instant::now() + Duration::from_secs(1);
    d.replay(&mut editor, soon());
    assert!(editor.macro_replaying(), "it waits, the menu open");
    assert!(editor.take_review_requests().is_empty());
    editor.project_found(&request, Some(known));
    d.replay(&mut editor, soon());
    assert!(!editor.macro_replaying());
    assert_eq!(editor.take_review_requests().len(), 1, "and goes on");
}

/// `T` asks to trust the project (ADR 0114), and a `y` typed before the question shows is no
/// answer to it.
#[test]
fn a_held_key_never_answers_the_question_another_asked() {
    let (mut d, mut editor, (request, known)) = just_opened();
    let record = TrustList::parse("").0;
    editor.set_trust_list(Some(record));
    send(&mut d, &mut editor, "T y");
    editor.project_found(&request, Some(known));
    let project = editor.current().1.project().unwrap();
    let _ = d.run_held_for_project(&mut editor);
    let asked = editor.prompt().expect("T asks").label().to_owned();
    assert!(asked.starts_with("Trust ~/src/oso?"), "{asked}");
    assert_eq!(
        editor.prompt().unwrap().message(),
        Some("what was typed before this question was dropped")
    );
    assert!(!editor.project_trusted(project));
    send(&mut d, &mut editor, "y");
    assert!(
        editor.project_trusted(project),
        "typed once it shows, it does"
    );
}

/// In a repository not trusted, a held `p 7 RET` is refused as typed later: it opens nothing.
#[test]
fn held_keys_in_a_repository_not_trusted_open_nothing() {
    let (mut d, mut editor, (request, known)) = just_opened();
    let record = TrustList::parse("").0;
    editor.set_trust_list(Some(record));
    send(&mut d, &mut editor, "p 7 RET");
    editor.project_found(&request, Some(known));
    let project = editor.current().1.project().unwrap();
    let _ = d.run_held_for_project(&mut editor);
    assert!(editor.prompt().is_none());
    assert!(editor.take_review_requests().is_empty());
    assert!(!editor.project_trusted(project));
    assert_eq!(d.menu_name(), Some("review"));
    let said = echo(&editor);
    assert!(said.contains("not trusted to run"), "{said}");
}

/// Text from an input method, or pasted, goes on in its place among the keys, and goes with them.
#[test]
fn text_held_behind_the_keys_keeps_its_place_and_c_g_drops_it_too() {
    let type_ahead = |d: &mut Dispatcher, editor: &mut Editor| {
        send(d, editor, "p 1");
        let _ = d.commit_text(editor, "2");
        let _ = d.insert_text(editor, "3");
        send(d, editor, "4");
    };
    let (mut d, mut editor, (request, known)) = just_opened();
    type_ahead(&mut d, &mut editor);
    editor.project_found(&request, Some(known));
    let _ = d.run_held_for_project(&mut editor);
    send(&mut d, &mut editor, "RET");
    let asked = editor.take_review_requests();
    assert!(
        matches!(
            asked.as_slice(),
            [ReviewRequest::Open { revision, .. }]
                if revision.as_deref() == Some("1234")
        ),
        "{asked:?}"
    );

    let (mut d, mut editor, (request, known)) = just_opened();
    type_ahead(&mut d, &mut editor);
    send(&mut d, &mut editor, "C-g");
    editor.project_found(&request, Some(known));
    let _ = d.run_held_for_project(&mut editor);
    assert!(editor.prompt().is_none());
    assert_eq!(d.menu_name(), Some("review"));
}

/// A held yank waits for the clipboard in its turn (ADR 0074), and what was typed after it then
/// waits behind it.
#[test]
fn what_follows_a_held_yank_goes_on_after_it() {
    let (mut d, mut editor, (request, known)) = just_opened();
    send(&mut d, &mut editor, "p 1 C-y 4 RET");
    editor.project_found(&request, Some(known));
    let _ = d.run_held_for_project(&mut editor);
    assert!(d.waits_for_clipboard());
    assert!(editor.take_review_requests().is_empty());
    assert!(d.take_clipboard_request().is_some());
    let _ = d.clipboard_answered(&mut editor, &clipboard("23"));
    let asked = editor.take_review_requests();
    assert!(
        matches!(
            asked.as_slice(),
            [ReviewRequest::Open { revision, .. }] if revision.as_deref() == Some("1234")
        ),
        "{asked:?}"
    );
}

/// Known to be in no repository, a macro's replay goes on too, and ends.
#[test]
fn a_macro_s_replay_ends_where_there_is_no_repository() {
    let (mut d, mut editor, (request, known)) = just_opened();
    send(&mut d, &mut editor, "C-g");
    editor.project_found(&request, Some(known));
    send(&mut d, &mut editor, "C-x ( C-u C-c a v w C-x )");
    let request = open_new(&mut editor, "c.rs");
    send(&mut d, &mut editor, "C-x e");
    let soon = || Instant::now() + Duration::from_secs(1);
    d.replay(&mut editor, soon());
    assert!(editor.macro_replaying());
    editor.project_found(&request, None);
    d.replay(&mut editor, soon());
    assert!(!editor.macro_replaying());
}
