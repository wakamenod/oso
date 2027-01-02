//! What is asked for a file whose project is not known yet: the answer is given by hand here, as late as a test
//! wants (ADR 0361).
//!
//! Must not depend on: the host or its threads.

use std::path::Path;

use crate::buffer::{Baseline, Buffer, BufferId};
use crate::editor::{DebugPlace, DebugRequest, Editor, ProjectRequest, RunRequest, TestsAsked};
use crate::project::{Found, RootIdentity, TrustList};

/// An editor showing `/w/shop/src/a.rs` as just opened, whose project is asked for and not answered.
fn just_opened() -> (Editor, BufferId, ProjectRequest) {
    let path = Path::new("/w/shop/src/a.rs").to_path_buf();
    let mut buffer = Buffer::visiting(path.clone());
    buffer.finish_empty();
    buffer.set_baseline(Baseline {
        location: path,
        file: None,
    });
    let mut editor = Editor::with_buffer(Buffer::from_text("other", "x"));
    let id = editor.add_buffer(buffer);
    editor.show(id);
    editor.request_project(id);
    let request = editor.take_project_requests().pop().unwrap();
    assert!(editor.project_looked_for(id));
    (editor, id, request)
}

fn shop() -> Option<Found> {
    Some(Found {
        root: RootIdentity {
            path: "/w/shop".into(),
            identity: None,
        },
        worktree_of: None,
        checked_main: None,
    })
}

fn compile(buffer: BufferId) -> RunRequest {
    RunRequest::Compile {
        buffer,
        command: "make".into(),
        here: false,
        secret: false,
        row: false,
    }
}

#[test]
fn a_run_waits_for_its_file_s_project_and_goes_in_order() {
    let (mut editor, id, request) = just_opened();
    let send = RunRequest::Send {
        buffer: id,
        whole: false,
    };
    let asked = [compile(id), send];
    for of in asked.clone() {
        editor.request_run(of);
    }
    assert_eq!(editor.echo_text(), "Finding the file's project\u{2026}");
    assert_eq!(editor.take_run_requests(), []);
    assert_eq!(editor.take_run_requests(), [], "it waits on");
    // What asks for no file's project goes on.
    editor.request_run(RunRequest::Replace);
    assert_eq!(editor.take_run_requests(), [RunRequest::Replace]);
    editor.project_found(&request, shop());
    assert_eq!(editor.run_root(id), Path::new("/w/shop"));
    assert_eq!(editor.take_run_requests(), asked);
    assert_eq!(editor.take_run_requests(), [], "once");
}

#[test]
fn in_no_project_it_goes_once_that_is_known() {
    let (mut editor, id, request) = just_opened();
    editor.request_run(compile(id));
    assert_eq!(editor.take_run_requests(), []);
    editor.project_found(&request, None);
    assert_eq!(editor.take_run_requests(), [compile(id)]);
    assert_eq!(editor.run_root(id), Path::new("/w/shop/src"));
}

#[test]
fn the_debugger_waits_too() {
    let (mut editor, buffer, request) = just_opened();
    let start = DebugRequest::Start {
        buffer,
        line: "a".into(),
        place: DebugPlace::AsLast,
    };
    editor.request_debug(start.clone());
    editor.request_debug(DebugRequest::Quit { buffer });
    assert_eq!(
        editor.take_debug_requests(),
        [DebugRequest::Quit { buffer }]
    );
    editor.project_found(&request, shop());
    assert_eq!(editor.take_debug_requests(), [start]);
}

#[test]
fn a_person_who_went_on_or_quit_gets_no_run() {
    let (mut editor, id, request) = just_opened();
    let test = RunRequest::Test {
        buffer: id,
        which: TestsAsked::All,
        show: false,
    };
    editor.request_run(test.clone());
    assert_eq!(editor.take_run_requests(), []);
    let other = editor.add_buffer(Buffer::from_text("b", "b"));
    editor.show(other);
    assert_eq!(editor.take_run_requests(), [], "still looked for");
    editor.project_found(&request, shop());
    assert_eq!(editor.take_run_requests(), [], "the person went on");
    assert_eq!(editor.echo_text(), "Not run, as you went on; ask again");

    let (mut editor, _, request) = just_opened();
    assert!(!editor.drop_early(), "nothing waits");
    editor.request_run(test);
    assert_eq!(editor.take_run_requests(), []);
    assert!(editor.drop_early());
    editor.project_found(&request, shop());
    assert_eq!(editor.take_run_requests(), []);
}

#[test]
fn a_request_from_a_file_whose_project_is_known_goes_at_once() {
    let (mut editor, id, request) = just_opened();
    editor.project_found(&request, shop());
    editor.request_run(compile(id));
    assert_eq!(editor.echo_text(), "");
    assert_eq!(editor.take_run_requests(), [compile(id)]);
}

/// As oso starts, the record of trusted projects may come after the project.
#[test]
fn a_run_waits_for_the_record_of_trusted_projects() {
    for refused in [false, true] {
        let (mut editor, id, request) = just_opened();
        editor.set_trust_record_unread(true);
        editor.request_run(compile(id));
        editor.project_found(&request, shop());
        assert_eq!(editor.take_run_requests(), [], "the record is not read");
        editor.set_trust_list((!refused).then(|| TrustList::parse("").0));
        editor.set_trust_record_unread(false);
        // The host looks whether the project is trusted: here it is not, whether or not the record could be read.
        assert_eq!(editor.take_run_requests(), [compile(id)]);
        let project = editor.buffer(id).unwrap().project().unwrap();
        assert!(!editor.project_trusted(project));
    }
}

/// A worktree is trusted by its main repository, which the host checks only after it read the record.
#[test]
fn in_a_worktree_a_run_waits_for_the_look_at_its_main_repository() {
    let (mut editor, id, request) = just_opened();
    editor.set_trust_record_unread(true);
    let worktree = |checked_main| {
        shop().map(|found| Found {
            worktree_of: Some("/w/main".into()),
            checked_main,
            ..found
        })
    };
    editor.project_found(&request, worktree(None));
    editor.request_run(compile(id));
    assert_eq!(editor.take_run_requests(), []);
    editor.request_project(id);
    editor.set_trust_record_unread(false);
    assert_eq!(editor.take_run_requests(), [], "the main one is looked at");
    let again = editor.take_project_requests().pop().unwrap();
    let main = RootIdentity {
        path: "/w/main".into(),
        identity: None,
    };
    editor.project_found(&again, worktree(Some(main)));
    assert_eq!(editor.take_run_requests(), [compile(id)]);
}
