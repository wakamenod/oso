//! Tests of reading a session's earlier turns from its transcript: where it is looked for,
//! which files are read, what a line still being written, a long one and the deadline do, on
//! transcripts written to a scratch directory.
//!
//! Must not depend on: `app`, or the person's own transcripts.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::*;
use crate::sessions::driver::claude::wire::transcript::Said;
use crate::sessions::native::past::Since;

const RECORDED: &str = include_str!("../native/fixtures/2.1.330/transcript.jsonl");

/// A directory of its own under the system's temporary one, removed when dropped: `projects`
/// and the session's `work` directory in it.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("oso-past-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("projects")).unwrap();
        std::fs::create_dir_all(dir.join("work")).unwrap();
        Self(dir)
    }

    fn projects(&self) -> PathBuf {
        self.0.join("projects")
    }

    fn work(&self) -> PathBuf {
        self.0.join("work")
    }

    /// Writes `text` as `id`'s transcript in the project directory `slug`.
    fn write(&self, slug: &str, id: &SessionId, text: &str) -> PathBuf {
        let dir = self.projects().join(slug);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{}.jsonl", id.as_str()));
        std::fs::write(&path, text).unwrap();
        path
    }

    /// The recorded transcript, run in `directory`.
    fn recorded(directory: &Path) -> String {
        let cwd = serde_json::to_string(&directory.to_string_lossy()).unwrap();
        RECORDED.replace(r#""/w/proj""#, &cwd)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn id() -> SessionId {
    SessionId::parse("00000000-0000-4000-8000-0000000000aa").unwrap()
}

/// All of `id()`'s conversation.
fn ask() -> PastAsk {
    PastAsk {
        id: id(),
        after: Vec::new(),
    }
}

/// A deadline an hour away, which no read here comes near even on a busy machine: only the
/// test of the deadline depends on time. [`DEADLINE`], the product's, is for a mount that
/// hangs, and a loaded machine can pass it reading a small file.
fn far() -> Instant {
    Instant::now() + Duration::from_secs(3600)
}

fn prompts(past: &Past) -> Vec<&str> {
    (past.said.iter())
        .filter_map(|said| match said {
            Said::Prompt { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

#[test]
fn the_transcript_under_its_directorys_slug_is_read() {
    let scratch = Scratch::new("slug");
    let work = scratch.work();
    scratch.write(&slug_of(&work), &id(), &Scratch::recorded(&work));
    let past = read_in(&scratch.projects(), &ask(), &work, far());
    assert_eq!(past.missing, None);
    assert_eq!(past.unreadable, 0);
    assert!(!past.cut);
    assert_eq!(prompts(&past).len(), 4);
    assert_eq!(prompts(&past)[0], "Reply with the single word apple.");
}

#[test]
fn a_transcript_elsewhere_is_found_and_one_of_another_directory_is_not_read() {
    let scratch = Scratch::new("elsewhere");
    let work = scratch.work();
    let path = scratch.write("-some-other-slug", &id(), &Scratch::recorded(&work));
    let past = read_in(&scratch.projects(), &ask(), &work, far());
    assert_eq!(past.missing, None);
    assert_eq!(prompts(&past).len(), 4);
    std::fs::write(&path, Scratch::recorded(Path::new("/somewhere/else"))).unwrap();
    let past = read_in(&scratch.projects(), &ask(), &work, far());
    assert_eq!(past.missing, Some(Missing::Elsewhere));
    assert!(past.said.is_empty());
}

#[test]
fn no_transcript_says_so() {
    let scratch = Scratch::new("none");
    let past = read_in(&scratch.projects(), &ask(), &scratch.work(), far());
    assert_eq!(past.missing, Some(Missing::NotFound));
    let past = read_in(&scratch.0.join("gone"), &ask(), &scratch.work(), far());
    assert_eq!(past.missing, Some(Missing::NotFound));
}

#[cfg(unix)]
#[test]
fn a_link_or_a_second_name_is_not_read() {
    let scratch = Scratch::new("link");
    let work = scratch.work();
    let real = scratch.0.join("real.jsonl");
    std::fs::write(&real, Scratch::recorded(&work)).unwrap();
    let dir = scratch.projects().join(slug_of(&work));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{}.jsonl", id().as_str()));
    std::os::unix::fs::symlink(&real, &path).unwrap();
    let past = read_in(&scratch.projects(), &ask(), &work, far());
    assert_eq!(
        past.missing,
        Some(Missing::NotFound),
        "a link is no file here"
    );
    std::fs::remove_file(&path).unwrap();
    std::fs::hard_link(&real, &path).unwrap();
    let past = read_in(&scratch.projects(), &ask(), &work, far());
    assert_eq!(past.missing, Some(Missing::NotRead));
}

#[test]
fn a_line_being_written_or_with_no_fields_is_not_read() {
    let scratch = Scratch::new("partial");
    let work = scratch.work();
    let mut text = Scratch::recorded(&work);
    let last = text.trim_end().rsplit('\n').next().unwrap().to_owned();
    // The newest line again, cut short, and one that does not read.
    let bad = last.replace(r#""type":"assistant""#, r#""type":"assistant","#);
    text.push_str(&bad);
    text.push('\n');
    text.push_str(&last[..last.len() / 2]);
    scratch.write(&slug_of(&work), &id(), &text);
    let past = read_in(&scratch.projects(), &ask(), &work, far());
    assert_eq!(past.missing, None);
    assert_eq!(prompts(&past).len(), 4);
}

#[test]
fn a_line_that_does_not_decode_is_counted() {
    let scratch = Scratch::new("bad");
    let work = scratch.work();
    let mut text = Scratch::recorded(&work);
    let last = text.trim_end().rsplit('\n').next().unwrap().to_owned();
    // Placed by its fields, which read, but not one JSON object as a whole.
    let bad = last.replace(r#""text":"plum""#, r#""text":"plum\x""#);
    assert_ne!(bad, last);
    text = text.replace(&last, &bad);
    scratch.write(&slug_of(&work), &id(), &text);
    let past = read_in(&scratch.projects(), &ask(), &work, far());
    assert_eq!(past.unreadable, 1);
    assert_eq!(prompts(&past).len(), 4);
    assert_eq!(
        past.after(),
        ["1 line of its transcript did not read, and is not shown."]
    );
}

#[test]
fn a_read_past_its_deadline_shows_nothing() {
    let scratch = Scratch::new("slow");
    let work = scratch.work();
    let recorded = Scratch::recorded(&work);
    let line = recorded.lines().nth(1).unwrap();
    let text = format!("{line}\n").repeat(LINES_PER_LOOK * 2);
    scratch.write(&slug_of(&work), &id(), &text);
    let gone = Instant::now().checked_sub(Duration::from_secs(1)).unwrap();
    let past = read_in(&scratch.projects(), &ask(), &work, gone);
    assert_eq!(past.missing, Some(Missing::TooSlow));
}

#[test]
fn an_attachment_is_never_shown_and_a_transcript_naming_no_directory_is_not_read() {
    let scratch = Scratch::new("attachment");
    let work = scratch.work();
    let attachment = format!(
        r#"{{"parentUuid":null,"type":"attachment","attachment":{{"email":"someone@example.com"}},"uuid":"{}"}}"#,
        "00000000-0000-4000-8000-0000000000ff"
    );
    let text = Scratch::recorded(&work).replacen('\n', &format!("\n{attachment}\n"), 1);
    scratch.write(&slug_of(&work), &id(), &text);
    let past = read_in(&scratch.projects(), &ask(), &work, far());
    assert_eq!(past.missing, None);
    let said = format!("{:?}", past.said);
    assert!(!said.contains("someone@example.com"), "{said}");
    // With no line naming a directory, it is not known to be the session's.
    let anywhere: String = (RECORDED.lines())
        .map(|line| format!("{}\n", line.replace(r#""cwd":"/w/proj","#, "")))
        .collect();
    assert!(!anywhere.contains("\"cwd\""));
    scratch.write(&slug_of(&work), &id(), &anywhere);
    let past = read_in(&scratch.projects(), &ask(), &work, far());
    assert_eq!(past.missing, Some(Missing::Elsewhere));
}

#[cfg(unix)]
#[test]
fn a_project_directory_that_is_a_link_is_not_looked_in() {
    let scratch = Scratch::new("dir-link");
    let work = scratch.work();
    let real = scratch.0.join("real");
    std::fs::create_dir_all(&real).unwrap();
    std::fs::write(
        real.join(format!("{}.jsonl", id().as_str())),
        Scratch::recorded(&work),
    )
    .unwrap();
    std::os::unix::fs::symlink(&real, scratch.projects().join(slug_of(&work))).unwrap();
    let past = read_in(&scratch.projects(), &ask(), &work, far());
    assert_eq!(past.missing, Some(Missing::NotFound));
}

#[test]
fn after_a_message_the_rows_hold_only_the_later_turns_are_read() {
    let scratch = Scratch::new("after");
    let work = scratch.work();
    let text = Scratch::recorded(&work);
    scratch.write(&slug_of(&work), &id(), &text);
    // The rows end at the reply "Kiwi.": the plum turn follows.
    let kiwi = (text.lines())
        .find(|line| line.contains(r#""text":"Kiwi.""#))
        .and_then(|line| line.rsplit(r#""uuid":""#).next())
        .map(|rest| rest.trim_end_matches(['"', '}']).to_owned())
        .unwrap();
    let ask = PastAsk {
        id: id(),
        after: vec![kiwi],
    };
    let past = read_in(&scratch.projects(), &ask, &work, far());
    assert!(past.after_rows);
    assert_eq!(past.since, Since::After { last: true });
    assert_eq!(prompts(&past), ["Reply with the single word plum."]);
    // None found: rows holding the conversation say nothing of it.
    let gone = PastAsk {
        id: SessionId::parse("00000000-0000-4000-8000-0000000000bb").unwrap(),
        after: vec!["x".into()],
    };
    let past = read_in(&scratch.projects(), &gone, &work, far());
    assert_eq!(past.missing, Some(Missing::NotFound));
    assert!(past.after().is_empty());
}

/// What a stopped session's read handed on, and the name of the thread it ran on.
fn read_stopped(projects: Option<PathBuf>, work: &Path) -> (Option<String>, Past) {
    let (sent, got) = std::sync::mpsc::channel();
    read_stopped_in(projects, ask(), work.to_path_buf(), move |past| {
        let name = std::thread::current().name().map(str::to_owned);
        sent.send((name, past)).unwrap();
    })
    .unwrap();
    got.recv_timeout(Duration::from_secs(10)).unwrap()
}

#[test]
fn a_stopped_sessions_read_runs_on_its_own_thread_and_reads_the_whole_conversation() {
    let scratch = Scratch::new("stopped");
    let work = scratch.work();
    scratch.write(&slug_of(&work), &id(), &Scratch::recorded(&work));
    let (thread, past) = read_stopped(Some(scratch.projects()), &work);
    assert_eq!(thread.as_deref(), Some("oso-native-past"));
    assert_eq!(past.missing, None);
    assert!(!past.after_rows);
    assert_eq!(prompts(&past)[0], "Reply with the single word apple.");
    assert_eq!(past.since, Since::Start);
}

#[test]
fn a_stopped_sessions_read_with_no_transcripts_directory_or_file_says_so() {
    let scratch = Scratch::new("stopped-none");
    let (_, past) = read_stopped(None, &scratch.work());
    assert_eq!(past.missing, Some(Missing::NotFound));
    let (_, past) = read_stopped(Some(scratch.projects()), &scratch.work());
    assert_eq!(past.missing, Some(Missing::NotFound));
    assert_eq!(
        past.after(),
        ["Its earlier turns are not shown: its transcript was not found."]
    );
}

/// Places `text`, written as `work`'s transcript, reading only its last `tail` bytes.
fn placed_from_tail(scratch: &Scratch, text: &str, tail: usize) -> Placed {
    let work = scratch.work();
    let path = scratch.write(&slug_of(&work), &id(), text);
    let mut file = File::open(path).unwrap();
    let len = file.metadata().unwrap().len();
    let ran_here = |cwd: &Path| cwd == work;
    place(&mut file, len, tail as u64, far(), ran_here).unwrap()
}

#[test]
fn a_session_that_moved_to_another_directory_since_its_start_still_reads() {
    let scratch = Scratch::new("moved");
    let (start, since) = (
        Scratch::recorded(&scratch.work()),
        Scratch::recorded(Path::new("/somewhere/else")),
    );
    let placed = placed_from_tail(&scratch, &format!("{start}{since}"), since.len());
    assert!(matches!(placed, Placed::Whole(index) if !index.is_empty()));
}

#[test]
fn a_transcript_that_started_in_another_directory_is_not_read_from_its_tail() {
    let scratch = Scratch::new("started-elsewhere");
    let (start, since) = (
        Scratch::recorded(Path::new("/somewhere/else")),
        Scratch::recorded(&scratch.work()),
    );
    let placed = placed_from_tail(&scratch, &format!("{start}{since}"), since.len());
    assert!(matches!(placed, Placed::Elsewhere));
}
