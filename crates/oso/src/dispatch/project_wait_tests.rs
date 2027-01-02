//! Scenario tests of keys typed in the review menu, or in those of runs and of the debugger, before the file's project is known, through
//! the [`Dispatcher`] (ADR 0037, ADR 0117): they wait in order, text among them, a macro's replay
//! too, `C-g` or another window drops them, and none answers a question one of them asked.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU.

use std::time::{Duration, Instant};

use oso_core::buffer::{Baseline, Buffer};
use oso_core::editor::{Editor, ProjectRequest, ReviewRequest, RunRequest, ScopeKind};
use oso_core::project::{Found, TrustList};

use super::Dispatcher;
use super::macro_tests::clipboard;
use super::motion_tests::send;
use super::review_tests::{note, notes};
use super::terminal_tests::echo;
use crate::commands::review::tests::{in_project, repository};

/// Runs what is held as the host does, one after the other, until nothing may run.
fn run_held(d: &mut Dispatcher, editor: &mut Editor) {
    while d.run_held_for_project(editor).is_some() {}
}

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
    run_held(&mut d, &mut editor);
    assert!(editor.prompt().is_none(), "not known yet");
    editor.project_found(&request, Some(known));
    run_held(&mut d, &mut editor);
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
    run_held(&mut d, &mut editor);
    assert_eq!(d.menu_name(), Some("review"), "the menu stays");
    assert_eq!(echo(&editor), "not in a git repository");
}

#[test]
fn c_g_drops_the_keys_held_for_a_repository_and_so_does_another_window() {
    let (mut d, mut editor, (request, known)) = just_opened();
    send(&mut d, &mut editor, "p 7 C-g");
    assert_eq!(d.menu_name(), Some("review"), "one thing at a time");
    editor.project_found(&request, Some(known));
    run_held(&mut d, &mut editor);
    assert!(editor.prompt().is_none(), "dropped");

    let (mut d, mut editor, (request, known)) = just_opened();
    send(&mut d, &mut editor, "w");
    let other = editor.add_buffer(Buffer::new("other"));
    editor.show(other);
    editor.project_found(&request, Some(known));
    run_held(&mut d, &mut editor);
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
    run_held(&mut d, &mut editor);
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
    run_held(&mut d, &mut editor);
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
    run_held(&mut d, &mut editor);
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
    run_held(&mut d, &mut editor);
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
    run_held(&mut d, &mut editor);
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

/// As [`just_opened`], with the keys `menu` pressed in place of the review menu's.
fn just_opened_in(menu: &str, name: &str) -> (Dispatcher, Editor, (ProjectRequest, Found)) {
    let (mut editor, _) = in_project(true);
    let known = repository();
    let request = open_new(&mut editor, "src/b.rs");
    let mut d = Dispatcher::new();
    send(&mut d, &mut editor, menu);
    assert_eq!(d.menu_name(), Some(name));
    (d, editor, (request, known))
}

fn label(editor: &Editor) -> String {
    (editor.prompt()).map_or_else(String::new, |prompt| prompt.label().to_owned())
}

#[test]
fn the_keys_of_the_menus_of_runs_and_of_the_debugger_wait_for_the_project() {
    for (menu, name, key, says) in [
        ("C-c c", "run", "c", "Run in "),
        ("C-c b", "debug", "d", "Debug in "),
        ("C-c b", "debug", "D", "Debug in a terminal in "),
    ] {
        let (mut d, mut editor, (request, known)) = just_opened_in(menu, name);
        send(&mut d, &mut editor, key);
        assert!(editor.prompt().is_none(), "held: {menu}");
        assert_eq!(echo(&editor), "Finding the file's project\u{2026}");
        editor.project_found(&request, Some(known));
        run_held(&mut d, &mut editor);
        let label = label(&editor);
        assert!(
            label.starts_with(says) && label.ends_with("src/oso: "),
            "{label}"
        );
    }
}

#[test]
fn what_follows_such_a_key_is_typed_in_its_prompt() {
    let (mut d, mut editor, (request, known)) = just_opened_in("C-c c", "run");
    send(&mut d, &mut editor, "c l s RET");
    assert!(editor.take_run_requests().is_empty(), "held");
    editor.project_found(&request, Some(known));
    run_held(&mut d, &mut editor);
    let asked = editor.take_run_requests();
    let compiles =
        |of: &RunRequest| matches!(of, RunRequest::Compile { command, .. } if command == "ls");
    assert!(asked.iter().any(compiles), "{asked:?}");
}

#[test]
fn c_g_or_another_window_drops_a_key_of_the_runs_menu() {
    let (mut d, mut editor, (request, known)) = just_opened_in("C-c c", "run");
    send(&mut d, &mut editor, "t C-g");
    editor.project_found(&request, Some(known));
    run_held(&mut d, &mut editor);
    assert!(editor.take_run_requests().is_empty(), "dropped");

    let (mut d, mut editor, (request, known)) = just_opened_in("C-c c", "run");
    send(&mut d, &mut editor, "t");
    let other = editor.add_buffer(Buffer::new("other"));
    editor.show(other);
    editor.project_found(&request, Some(known));
    run_held(&mut d, &mut editor);
    assert!(editor.take_run_requests().is_empty(), "not run elsewhere");
    assert_eq!(
        echo(&editor),
        "The run menu's keys were dropped: the window changed"
    );
}

/// A prompt that opened by another way than the menu before the project was known.
#[test]
fn a_prompt_opened_early_gets_the_right_place_and_rows_and_keeps_what_was_typed() {
    let (mut editor, _) = in_project(true);
    let known = repository();
    let root = known.root.path.clone();
    editor.begin_run(&root, &root, "just ci", false);
    let request = open_new(&mut editor, "src/b.rs");
    let mut d = Dispatcher::new();
    send(&mut d, &mut editor, "C-x p c m a");
    assert!(
        label(&editor).ends_with("src/oso/src: "),
        "{}",
        label(&editor)
    );
    assert!(
        editor.take_run_requests().is_empty(),
        "nothing is offered yet"
    );
    crate::commands::projects_found(&mut editor);
    assert!(label(&editor).ends_with("src/oso/src: "), "not known yet");

    editor.project_found(&request, Some(known));
    crate::commands::projects_found(&mut editor);
    assert!(label(&editor).ends_with("src/oso: "), "{}", label(&editor));
    let prompt = editor.prompt().unwrap();
    assert_eq!(
        editor.buffer(prompt.buffer()).unwrap().text().to_string(),
        "ma"
    );
    let offers = |of: &RunRequest| matches!(of, RunRequest::Offer { .. });
    assert!(
        editor.take_run_requests().iter().any(offers),
        "its files' commands"
    );
    // What was typed runs, and no row in its place.
    send(&mut d, &mut editor, "k e RET");
    let asked = editor.take_run_requests();
    assert!(
        matches!(&asked[..], [RunRequest::Compile { command, row: false, .. }] if command == "make"),
        "{asked:?}"
    );
}

#[test]
fn an_empty_answer_to_a_prompt_that_was_put_right_runs_the_project_s_last_command() {
    let (mut editor, _) = in_project(true);
    let known = repository();
    let root = known.root.path.clone();
    editor.begin_run(&root, &root, "just ci", false);
    let request = open_new(&mut editor, "src/b.rs");
    let mut d = Dispatcher::new();
    send(&mut d, &mut editor, "C-x p c");
    editor.project_found(&request, Some(known));
    crate::commands::projects_found(&mut editor);
    let _ = editor.take_run_requests();
    send(&mut d, &mut editor, "RET");
    let asked = editor.take_run_requests();
    assert!(
        matches!(&asked[..], [RunRequest::Compile { command, .. }] if command == "just ci"),
        "{asked:?}"
    );
}

/// An answer given before the project is known waits, and runs where the project is.
#[test]
fn an_answer_given_too_early_waits_and_c_g_drops_it() {
    for quits in [false, true] {
        let (mut editor, _) = in_project(true);
        let request = open_new(&mut editor, "src/b.rs");
        let mut d = Dispatcher::new();
        send(&mut d, &mut editor, "C-x p c l s RET");
        assert!(editor.take_run_requests().is_empty(), "it waits");
        assert_eq!(echo(&editor), "Finding the file's project\u{2026}");
        if quits {
            send(&mut d, &mut editor, "C-g");
        }
        editor.project_found(&request, Some(repository()));
        assert_eq!(editor.take_run_requests().is_empty(), quits);
    }
}

/// As oso starts, the record of trusted projects may be read after the project is known (ADR 0361).
#[test]
fn keys_and_prompts_of_runs_wait_for_the_record_of_trusted_projects() {
    let (mut editor, _) = in_project(true);
    let trusted = editor.trust_list().cloned();
    assert!(trusted.is_some());
    let request = open_new(&mut editor, "src/b.rs");
    editor.project_found(&request, Some(repository()));
    editor.set_trust_list(None);
    editor.set_trust_record_unread(true);
    let mut d = Dispatcher::new();
    send(&mut d, &mut editor, "C-c c a");
    assert!(d.holds_for_project(), "the key itself");
    assert!(editor.take_run_requests().is_empty(), "held");
    assert_eq!(echo(&editor), "Finding the file's project\u{2026}");
    run_held(&mut d, &mut editor);
    assert!(editor.take_run_requests().is_empty(), "held on");
    editor.set_trust_record_unread(false);
    run_held(&mut d, &mut editor);
    let asked = editor.take_run_requests();
    assert!(matches!(&asked[..], [RunRequest::Test { .. }]), "{asked:?}");

    editor.set_trust_record_unread(true);
    send(&mut d, &mut editor, "C-x p c");
    crate::commands::projects_found(&mut editor);
    assert!(
        editor.take_run_requests().is_empty(),
        "nothing is offered yet"
    );
    editor.set_trust_list(trusted);
    editor.set_trust_record_unread(false);
    crate::commands::projects_found(&mut editor);
    let asked = editor.take_run_requests();
    let offers = |of: &RunRequest| matches!(of, RunRequest::Offer { .. });
    assert!(asked.iter().any(offers), "its files' commands: {asked:?}");
}

/// An editor in a file of a project that is in the record of trusted projects, as oso starts: the
/// record is still being read, so the project counts as not trusted.
fn record_unread() -> (Editor, Option<TrustList>) {
    let (mut editor, _) = in_project(true);
    let record = editor.trust_list().cloned();
    editor.set_trust_list(None);
    editor.set_trust_record_unread(true);
    (editor, record)
}

fn record_read(editor: &mut Editor, record: Option<TrustList>) {
    editor.set_trust_list(record);
    editor.set_trust_record_unread(false);
}

/// The commands that need a trusted project wait for the record by themselves, and the keys after them in order.
#[test]
fn a_command_that_needs_trust_waits_for_the_record_with_the_keys_after_it() {
    let (mut editor, record) = record_unread();
    let mut d = Dispatcher::new();
    send(
        &mut d,
        &mut editor,
        "M-x r e v i e w - p u l l - r e q u e s t RET",
    );
    assert!(d.holds_for_project());
    assert!(editor.prompt().is_none(), "it asks nothing yet");
    assert_eq!(echo(&editor), "Finding the file's project\u{2026}");
    send(&mut d, &mut editor, "7 RET");
    run_held(&mut d, &mut editor);
    assert!(editor.take_review_requests().is_empty(), "held on");
    record_read(&mut editor, record);
    run_held(&mut d, &mut editor);
    let asked = editor.take_review_requests();
    assert!(
        matches!(&asked[..], [ReviewRequest::Open { revision, .. }] if revision.as_deref() == Some("7")),
        "{asked:?}"
    );
    assert!(!d.holds_for_project());
}

/// Waiting trusts nothing: a project that is not in the record is refused as ever, and so is each where the record
/// cannot be read.
#[test]
fn once_the_record_is_read_a_project_it_does_not_hold_is_refused() {
    for record in [Some(TrustList::parse("").0), None] {
        let (mut editor, _) = record_unread();
        let mut d = Dispatcher::new();
        send(&mut d, &mut editor, "M-x g i t - s t a t u s RET");
        assert!(d.holds_for_project());
        record_read(&mut editor, record);
        run_held(&mut d, &mut editor);
        assert!(editor.take_git_requests().is_empty());
        assert_eq!(echo(&editor), crate::commands::vcs::RESTRICTED);
    }
}

#[test]
fn c_g_drops_a_command_that_waits_and_another_window_does_too() {
    let (mut editor, record) = record_unread();
    let mut d = Dispatcher::new();
    send(&mut d, &mut editor, "M-x g i t - s t a t u s RET");
    send(&mut d, &mut editor, "C-g");
    assert!(!d.holds_for_project());
    assert_eq!(echo(&editor), "Quit");

    send(&mut d, &mut editor, "M-x g i t - s t a t u s RET");
    // As a click in another file's window.
    let other = editor.add_buffer(Buffer::from_text("other.txt", "x"));
    editor.show(other);
    record_read(&mut editor, record);
    run_held(&mut d, &mut editor);
    assert!(editor.take_git_requests().is_empty());
    assert_eq!(echo(&editor), "Not run, as you went on; ask again");
}

/// The control socket's stands for a person's `M-x`: it waits, and its reply does not.
#[test]
fn a_command_from_the_control_socket_waits_too() {
    let (mut editor, record) = record_unread();
    let mut d = Dispatcher::new();
    assert_eq!(d.run_command(&mut editor, "git-status", None).1, Ok(()));
    assert!(d.holds_for_project());
    assert!(editor.take_git_requests().is_empty());
    record_read(&mut editor, record);
    run_held(&mut d, &mut editor);
    assert_eq!(editor.take_git_requests().len(), 1);
}

/// The host does what the command asked before the next key runs, as with keys typed one by one: the key may be for
/// the window that the host opens.
#[test]
fn the_host_has_its_turn_between_a_held_command_and_each_key_after_it() {
    let (mut editor, record) = record_unread();
    let mut d = Dispatcher::new();
    send(&mut d, &mut editor, "M-x g i t - s t a t u s RET");
    send(&mut d, &mut editor, "C-x 2");
    record_read(&mut editor, record);
    let windows = |editor: &Editor| editor.windows().count();
    let before = windows(&editor);

    assert!(d.run_held_for_project(&mut editor).is_some());
    assert_eq!(editor.take_git_requests().len(), 1, "the command alone");
    assert!(d.holds_for_project(), "the keys are still held");
    assert!(d.run_held_for_project(&mut editor).is_some());
    assert_eq!(windows(&editor), before, "half a key sequence");
    assert!(d.run_held_for_project(&mut editor).is_some());
    assert_eq!(windows(&editor), before + 1);
    assert!(!d.holds_for_project());
    assert!(d.run_held_for_project(&mut editor).is_none());
}

/// A question that the host opens for the command is not answered by what was typed before it.
#[test]
fn a_held_key_never_answers_a_question_the_host_opens_for_the_command() {
    let (mut editor, record) = record_unread();
    let mut d = Dispatcher::new();
    send(&mut d, &mut editor, "M-x g i t - s t a t u s RET y");
    record_read(&mut editor, record);
    assert!(d.run_held_for_project(&mut editor).is_some());
    // As the host does, once the command asked.
    editor.ask("Really? ", "git-status").unwrap();
    run_held(&mut d, &mut editor);
    let prompt = editor.prompt().expect("still asked");
    assert_eq!(
        prompt.message(),
        Some("what was typed before this question was dropped")
    );
    assert!(!d.holds_for_project());
}

/// `C-g` drops the rest also once the command ran, in a menu too.
#[test]
fn c_g_drops_the_keys_that_did_not_run_yet() {
    let (mut d, mut editor, (request, known)) = just_opened_in("C-c c", "run");
    send(&mut d, &mut editor, "a C-x 2");
    editor.project_found(&request, Some(known));
    assert!(d.run_held_for_project(&mut editor).is_some());
    assert_eq!(editor.take_run_requests().len(), 1, "the menu's key alone");
    let before = editor.windows().count();
    send(&mut d, &mut editor, "C-g");
    run_held(&mut d, &mut editor);
    assert_eq!(editor.windows().count(), before);
    assert!(!d.holds_for_project());
}
