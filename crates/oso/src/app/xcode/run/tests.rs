//! Tests of a run against a fake `xcode-build-server`. The program started is `/bin/sh`, whose
//! first argument, `config`, is then a script in the directory it runs in: the fake, which no
//! test makes executable, so that no test runs a file it just wrote.
//!
//! Must not depend on: Xcode, or a real `xcode-build-server`.

use super::*;

const LONG: Duration = Duration::from_secs(60);

struct Scratch {
    root: PathBuf,
    target: Target,
    trust: TrustedRoot,
}

impl Scratch {
    /// A project at `ios` under a root of its own, bound by the fake `script`.
    fn new(name: &str, script: &str) -> Self {
        let root = fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("oso-bind-run-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let dir = root.join("ios");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("config"), script).unwrap();
        Self {
            trust: TrustedRoot::for_tests(root.clone()),
            root,
            target: Target {
                dir,
                project: Project {
                    name: "My App.xcworkspace".into(),
                    workspace: true,
                    schemes: Vec::new(),
                },
                scheme: "App $(id) \"x\"".into(),
            },
        }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.target.dir.join(name)
    }

    fn run(&self, again: bool, limit: Duration, handle: &Arc<Handle>) -> (Ended, Vec<String>) {
        let sh = Executable::absolute("/bin/sh").unwrap();
        run(&sh, &self.target, &self.trust, (again, limit), handle)
    }

    fn bind(&self, again: bool) -> (Ended, Vec<String>) {
        self.run(again, LONG, &Arc::default())
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

const WRITES: &str =
    "for word; do echo \"<$word>\"; done; echo late >&2; echo '{}' > buildServer.json\n";

#[test]
fn it_is_given_the_names_as_they_are_and_writes_the_file() {
    let mut scratch = Scratch::new("writes", WRITES);
    let (ended, lines) = scratch.bind(false);
    assert_eq!(ended, Ended::Bound, "{lines:?}");
    let given = [
        "<-workspace>",
        "<My App.xcworkspace>",
        "<-scheme>",
        "<App $(id) \"x\">",
    ];
    assert_eq!(lines[..4], given);
    assert_eq!(lines[4], "late");

    scratch.target.project.workspace = false;
    assert_eq!(scratch.bind(true).1[0], "<-project>");
}

#[test]
fn a_file_there_is_written_again_only_when_asked() {
    let scratch = Scratch::new("there", WRITES);
    fs::write(scratch.file(FILE), "mine").unwrap();
    assert_eq!(scratch.bind(false), (Ended::There, Vec::new()));
    assert_eq!(fs::read_to_string(scratch.file(FILE)).unwrap(), "mine");
    assert_eq!(scratch.bind(true).0, Ended::Bound);
    assert_eq!(fs::read_to_string(scratch.file(FILE)).unwrap(), "{}\n");
}

#[test]
fn nothing_runs_when_a_link_or_the_first_file_is_in_the_way() {
    let scratch = Scratch::new("link", "echo ran > ran\n");
    let elsewhere = scratch.root.join("elsewhere");
    std::os::unix::fs::symlink(&elsewhere, scratch.file(FILE)).unwrap();
    assert!(matches!(scratch.bind(true).0, Ended::NotStarted(_)));
    fs::remove_file(scratch.file(FILE)).unwrap();
    std::os::unix::fs::symlink(&elsewhere, scratch.file(FIRST)).unwrap();
    assert!(matches!(scratch.bind(true).0, Ended::NotStarted(_)));
    fs::remove_file(scratch.file(FIRST)).unwrap();
    assert!(!scratch.file("ran").exists());
}

#[test]
fn nothing_runs_for_a_name_refused_or_a_trust_taken_back() {
    let mut scratch = Scratch::new("refused", "echo ran > ran\n");
    let scheme = std::mem::replace(&mut scratch.target.scheme, "a'b".into());
    assert!(matches!(scratch.bind(false).0, Ended::NotStarted(_)));
    scratch.target.scheme = scheme;
    scratch.trust.revoke();
    assert!(matches!(scratch.bind(false).0, Ended::NotStarted(_)));
    assert!(!scratch.file("ran").exists());
}

#[test]
fn a_failure_and_a_run_that_writes_nothing_say_so() {
    let scratch = Scratch::new("fails", "echo 'no such scheme'; exit 3\n");
    let (ended, lines) = scratch.bind(false);
    assert!(matches!(ended, Ended::Failed(_)), "{ended:?}");
    assert_eq!(lines, ["no such scheme"]);
    let scratch = Scratch::new("nothing", "exit 0\n");
    let none = Ended::Failed("it wrote no buildServer.json".into());
    assert_eq!(scratch.bind(false).0, none);
}

#[test]
fn it_ends_at_its_limit_and_when_stopped() {
    let scratch = Scratch::new("slow", "echo begun; exec sleep 600\n");
    let ended = scratch.run(false, Duration::from_millis(300), &Arc::default());
    assert_eq!(ended.0, Ended::TimedOut);

    let handle = Arc::new(Handle::default());
    let stops = Arc::clone(&handle);
    let stopper = std::thread::spawn(move || {
        // Once it runs.
        while stops.ender.lock().unwrap().is_none() {
            std::thread::sleep(Duration::from_millis(5));
        }
        stops.stop();
    });
    assert_eq!(scratch.run(false, LONG, &handle).0, Ended::Stopped);
    stopper.join().unwrap();
    // Stopped before it began.
    assert_eq!(scratch.run(false, LONG, &handle), (Ended::Stopped, vec![]));
}

#[test]
fn only_the_end_of_what_it_wrote_is_kept() {
    let mut wrote = vec![b'a'; MAX_OUTPUT];
    keep_end(&mut wrote, b"end");
    assert_eq!(wrote.len(), MAX_OUTPUT);
    assert!(wrote.ends_with(b"aend"));
}
