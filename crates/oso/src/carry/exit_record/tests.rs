//! Tests of a restart's exit record: its form, what the person is told of it, the recorder's
//! thread, and the file written and read back in a scratch directory.
//!
//! Must not depend on: the app, processes or the person's state directory.

use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::{DIR, FILE, PART, Record, Recorder, Step, read, said, write};

fn ms(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

fn record(steps: &[(Step, Option<u64>)]) -> Record {
    Record {
        pid: 75,
        steps: steps
            .iter()
            .map(|&(step, took)| (step, took.map(ms)))
            .collect(),
    }
}

/// A fresh private directory for one test, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let test = std::thread::current();
        let test = test.name().unwrap_or("test").replace("::", "-");
        let name = format!("oso-exit-{}-{test}", std::process::id());
        let path = fs::canonicalize(std::env::temp_dir()).unwrap().join(name);
        let _ = fs::remove_dir_all(&path);
        fs::create_dir(&path).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        }
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_record_holds_names_and_times_only_and_reads_back() {
    let written = record(&[
        (Step::Emergency, Some(0)),
        (Step::Records, Some(412)),
        (Step::CefShutdown, None),
    ]);
    let text = written.text();
    assert_eq!(
        text,
        "oso-exit 1\npid 75\nemergency 0\nrecords 412\ncef-shutdown -\n"
    );
    assert_eq!(Record::parse(&text, 75), Some(written));
}

#[test]
fn a_record_of_another_process_or_form_is_none() {
    let text = record(&[(Step::Git, Some(3))]).text();
    assert_eq!(Record::parse(&text, 76), None, "another process's");
    assert_eq!(Record::parse(&text.replace("exit 1", "exit 2"), 75), None);
    assert_eq!(Record::parse(&text.replace("git", "gît"), 75), None);
    assert_eq!(Record::parse(&text.replace(" 3", " three"), 75), None);
    assert_eq!(Record::parse("", 75), None);
}

#[test]
fn the_slowest_steps_come_first_with_one_under_way_before_all() {
    let exit = record(&[
        (Step::Records, Some(1_200)),
        (Step::Dictation, Some(40)),
        (Step::BrowserPages, Some(2_500)),
        (Step::CefShutdown, None),
    ]);
    assert_eq!(
        exit.slowest(ms(1_000)).as_deref(),
        Some("cef-shutdown under way, browser-pages 2.5 s, records 1.2 s")
    );
    assert_eq!(exit.total(), ms(3_740));
    assert_eq!(record(&[(Step::Git, Some(10))]).slowest(ms(1_000)), None);
}

#[test]
fn the_recorder_writes_a_step_under_way_then_its_time() {
    let seen = Arc::new(Mutex::new(Vec::<Record>::new()));
    let kept = Arc::clone(&seen);
    let mut recorder = Recorder::writing_with(move |record| {
        kept.lock().unwrap().push(record.clone());
        Ok(())
    });
    let ran = recorder.step(Step::Servers, || 7);
    assert_eq!(ran, 7);
    recorder.begin(Step::CefShutdown);
    recorder.finish(Duration::from_secs(5));
    let seen = seen.lock().unwrap();
    let last = seen.last().unwrap();
    assert_eq!(last.pid, std::process::id());
    let names: Vec<_> = last.steps.iter().map(|(step, _)| *step).collect();
    assert_eq!(names, [Step::Servers, Step::CefShutdown]);
    assert!(
        last.steps.iter().all(|(_, took)| took.is_some()),
        "ended by finish"
    );
}

#[test]
fn a_recorder_that_is_off_writes_nothing_and_runs_each_step() {
    let mut recorder = Recorder::off();
    assert_eq!(recorder.step(Step::Git, || "ran"), "ran");
    recorder.finish(Duration::ZERO);
}

#[test]
fn what_is_written_is_read_back_and_replaces_the_last() {
    let scratch = Scratch::new();
    assert_eq!(read(&scratch.0, 75), None, "nothing written yet");
    let first = record(&[(Step::Emergency, None)]);
    write(&scratch.0, &first).unwrap();
    assert_eq!(read(&scratch.0, 75), Some(first));
    let second = record(&[(Step::Emergency, Some(1)), (Step::Trial, Some(2))]);
    write(&scratch.0, &second).unwrap();
    assert_eq!(read(&scratch.0, 75), Some(second));
    assert_eq!(read(&scratch.0, 76), None, "another process's");
    assert!(!scratch.0.join(DIR).join(PART).exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: PathBuf| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(scratch.0.join(DIR).join(FILE)), 0o600);
        assert_eq!(mode(scratch.0.join(DIR)), 0o700);
    }
}

#[test]
fn a_record_too_large_or_not_a_file_is_not_read() {
    let scratch = Scratch::new();
    write(&scratch.0, &record(&[(Step::Git, Some(1))])).unwrap();
    let path = scratch.0.join(DIR).join(FILE);
    let mut text = record(&[(Step::Git, Some(1))]).text();
    text.push_str(&"git 1\n".repeat(1_000));
    fs::write(&path, &text).unwrap();
    assert_eq!(read(&scratch.0, 75), None, "past 4 KiB");
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    assert_eq!(read(&scratch.0, 75), None, "a directory");
}

#[test]
fn the_person_is_told_the_slowest_steps_and_the_time_outside_them() {
    let exit = record(&[
        (Step::Records, Some(300)),
        (Step::CefShutdown, Some(28_700)),
    ]);
    assert_eq!(
        said(Duration::from_millis(30_100), Some(&exit)),
        "oso-restart: the oso before took 30.1 s to end: cef-shutdown 28.7 s; 1.1 s went \
         outside its exit steps"
    );
    let quick = record(&[(Step::Records, Some(300))]);
    assert_eq!(
        said(Duration::from_millis(12_000), Some(&quick)),
        "oso-restart: the oso before took 12.0 s to end: its exit steps took 0.3 s; 11.7 s went \
         outside its exit steps"
    );
    let hung = record(&[(Step::Records, Some(300)), (Step::CefShutdown, None)]);
    assert_eq!(
        said(Duration::from_millis(12_000), Some(&hung)),
        "oso-restart: the oso before took 12.0 s to end: cef-shutdown under way"
    );
    assert_eq!(
        said(Duration::from_millis(12_000), None),
        "oso-restart: the oso before took 12.0 s to end; it left no record of its exit"
    );
}
