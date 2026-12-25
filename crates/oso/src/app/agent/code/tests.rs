//! Tests of an outline for an agent, from the path to the reply: what is refused, what the open
//! buffers add, and the thread's queue and time limit.
//!
//! Must not depend on: a running app; they hand over what the UI thread would find.

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use oso_syntax::Queries;

use super::{
    Ask, Call, FILE_BYTES, Held, KEPT, LOADING, MAX_WAITING, NO_PROJECT, PERSONS, Readers, SECRET,
    SEVERAL_NAMES, State, UNREADABLE, WITHIN, lock, outline_of,
};

/// A project of a test's own, with `a.rs` in it, and no link in its path.
struct Project(PathBuf);

impl Project {
    fn new(name: &str) -> Self {
        let name = format!("oso-agent-code-test-{}-{name}", std::process::id());
        let root = fs::canonicalize(std::env::temp_dir()).unwrap().join(name);
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join(".git")).unwrap();
        fs::write(root.join("a.rs"), "fn a() {}\n").unwrap();
        Self(root)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn ask(path: PathBuf) -> Ask {
    Ask {
        path,
        secret: Vec::new(),
        loading: Vec::new(),
        persons: Vec::new(),
        unsaved: Vec::new(),
    }
}

fn answer(ask: &Ask) -> Result<String, String> {
    let until = Instant::now() + Duration::from_secs(60);
    outline_of(ask, &mut Queries::new(), until).unwrap()
}

fn by_path(path: &Path) -> Held {
    Held {
        paths: vec![path.to_path_buf()],
        identity: None,
    }
}

#[test]
fn a_file_is_outlined_as_the_disk_has_it_now() {
    let project = Project::new("now");
    let ask = ask(project.path("a.rs"));
    let shown = project.path("a.rs");
    let first = format!(
        "{}: rust, 1 line, 1 definition\n1-1 fn a\n",
        shown.display()
    );
    assert_eq!(answer(&ask).unwrap(), first);
    fs::write(&shown, "\nfn b() {}\n").unwrap();
    assert!(answer(&ask).unwrap().ends_with("\n2-2 fn b\n"));
}

#[test]
fn a_file_of_no_project_with_two_names_too_large_or_not_there_is_refused() {
    let project = Project::new("refused");
    assert_eq!(
        answer(&ask(project.path("none.rs"))).unwrap_err(),
        UNREADABLE
    );
    let large = fs::File::create(project.path("large.rs")).unwrap();
    large.set_len(FILE_BYTES + 1).unwrap();
    assert_eq!(
        answer(&ask(project.path("large.rs"))).unwrap_err(),
        "the file is larger than 2 MiB"
    );
    fs::hard_link(project.path("a.rs"), project.path("b.rs")).unwrap();
    assert_eq!(
        answer(&ask(project.path("b.rs"))).unwrap_err(),
        SEVERAL_NAMES
    );
    fs::remove_file(project.path("b.rs")).unwrap();
    fs::remove_dir(project.path(".git")).unwrap();
    assert_eq!(answer(&ask(project.path("a.rs"))).unwrap_err(), NO_PROJECT);
}

/// A link in a project is judged by where it leads: to secrets, out of any project, or to a
/// file the person keeps.
#[test]
fn a_link_is_judged_by_where_it_leads() {
    let project = Project::new("links");
    fs::write(project.path(".env"), "KEY=1\n").unwrap();
    symlink(project.path(".env"), project.path("conf.ts")).unwrap();
    assert_eq!(answer(&ask(project.path("conf.ts"))).unwrap_err(), SECRET);

    let outside = Project::new("links-outside");
    fs::remove_dir(outside.path(".git")).unwrap();
    symlink(outside.path("a.rs"), project.path("out.rs")).unwrap();
    assert_eq!(
        answer(&ask(project.path("out.rs"))).unwrap_err(),
        NO_PROJECT
    );

    let kept = super::super::sites::files_in(&project.0).swap_remove(0);
    fs::create_dir_all(kept.parent().unwrap()).unwrap();
    fs::write(&kept, "x\n").unwrap();
    symlink(&kept, project.path("kept.rs")).unwrap();
    assert_eq!(answer(&ask(project.path("kept.rs"))).unwrap_err(), KEPT);
}

#[test]
fn a_file_a_buffer_withholds_is_refused_by_its_path_by_a_link_and_by_its_identity() {
    let project = Project::new("withheld");
    let file = project.path("a.rs");
    symlink(&file, project.path("link.rs")).unwrap();
    for path in [file.clone(), project.path("link.rs")] {
        let mut asked = ask(path);
        asked.persons = vec![by_path(&file)];
        assert_eq!(answer(&asked).unwrap_err(), PERSONS);
        asked.loading = vec![by_path(&file)];
        assert_eq!(answer(&asked).unwrap_err(), LOADING);
        asked.secret = vec![by_path(&file)];
        assert_eq!(answer(&asked).unwrap_err(), SECRET);
    }
    // The buffer's file was moved here since: its path is another, its identity the same.
    let metadata = fs::metadata(&file).unwrap();
    let mut asked = ask(file);
    asked.persons = vec![Held {
        paths: vec![project.path("before.rs")],
        identity: crate::loader::stamp_of(&metadata).unwrap().identity,
    }];
    assert_eq!(answer(&asked).unwrap_err(), PERSONS);
}

#[test]
fn unsaved_edits_of_the_file_are_said_and_not_outlined() {
    let project = Project::new("unsaved");
    let mut asked = ask(project.path("a.rs"));
    asked.unsaved = vec![by_path(&project.path("other.rs"))];
    assert_eq!(answer(&asked).unwrap().lines().count(), 2);
    asked.unsaved.push(by_path(&project.path("a.rs")));
    let said = answer(&asked).unwrap();
    assert!(
        said.lines()
            .nth(1)
            .unwrap()
            .starts_with("a buffer has unsaved edits"),
        "{said}"
    );
}

#[test]
fn the_thread_answers_calls_and_drops_one_whose_time_has_passed() {
    let project = Project::new("thread");
    let readers = Readers::default();
    let call = |asked: Instant| {
        let (reply, replied) = mpsc::channel();
        let ask = ask(project.path("a.rs"));
        let (told, ended) = mpsc::channel();
        let call = Call {
            ask,
            asked,
            reply,
            ended: Box::new(move |row| told.send(row).unwrap()),
        };
        readers.send(call);
        let answer = replied.recv_timeout(Duration::from_secs(60));
        (answer, ended.recv_timeout(Duration::from_secs(60)).unwrap())
    };
    // A late call is read nothing for, and told so.
    let Some(late) = Instant::now().checked_sub(WITHIN) else {
        return;
    };
    assert_eq!(
        call(late),
        (Ok(Err(super::NO_OUTLINE.to_owned())), super::LATE)
    );
    let (answer, ended) = call(Instant::now());
    assert_eq!(ended, super::GIVEN);
    let answer = answer.unwrap().unwrap();
    assert!(answer["text"].as_str().unwrap().ends_with("1-1 fn a\n"));
    assert_eq!(lock(&readers.shared).threads, 1);
}

#[test]
fn a_call_past_the_most_that_wait_comes_back_and_late_ones_keep_no_place() {
    let readers = Readers::default();
    // As if both threads hung.
    {
        let mut state = lock(&readers.shared);
        state.threads = 2;
        state.running = vec![Instant::now(); 2];
    }
    // What a call is told at once, if anything.
    let send = || {
        let (reply, replied) = mpsc::channel();
        readers.send(Call {
            ask: ask("/w/a.rs".into()),
            asked: Instant::now(),
            reply,
            ended: Box::new(|_| {}),
        });
        replied.try_recv().ok()
    };
    for _ in 0..MAX_WAITING {
        assert_eq!(send(), None);
    }
    assert_eq!(send(), Some(Err(super::WAITING.to_owned())));
    let Some(late) = Instant::now().checked_sub(WITHIN) else {
        return;
    };
    for call in &mut lock(&readers.shared).waiting {
        call.asked = late;
    }
    assert_eq!(send(), None);
    assert_eq!(lock(&readers.shared).waiting.len(), 1);
}

#[test]
fn a_second_thread_starts_only_while_the_first_hangs() {
    let now = Instant::now() + WITHIN;
    let mut state = State::default();
    assert!(state.needs_a_thread(now), "the first call's");
    state.threads = 1;
    assert!(!state.needs_a_thread(now), "it is idle");
    state.running = vec![now];
    assert!(!state.needs_a_thread(now), "it works");
    state.running = vec![now.checked_sub(WITHIN).unwrap()];
    assert!(state.needs_a_thread(now), "it hangs");
    state.threads = 2;
    state.running.push(now.checked_sub(WITHIN).unwrap());
    assert!(!state.needs_a_thread(now), "never a third");
}
