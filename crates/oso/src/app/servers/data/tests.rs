//! Tests of a Java server's directories (ADR 0356): which one a root gets, what is removed and
//! what never is, and who holds the lock.
//!
//! Must not depend on: the editor, or a server but for the shell's `sleep`.

use std::fs;

use super::*;

const JAVA: Wanted = Wanted {
    keeps: Keeps::Jdtls,
    named: false,
};
const KOTLIN: Wanted = Wanted {
    keeps: Keeps::KotlinLsp,
    named: false,
};

/// [`super::take`] of a start no one stops.
fn take(state: &Path, root: &Path, wanted: Wanted) -> Result<Taken, String> {
    super::take(state, root, wanted, &|| false)
}

fn take_within(state: &Path, root: &Path, wanted: Wanted, wait: Duration) -> Result<Taken, String> {
    super::take_within(state, root, wanted, &|| false, wait)
}

/// How long a lock that was just let go is asked for. A program that another test starts at that moment
/// has a copy of it until it runs, and a directory whose lock is held is passed over.
const LET_GO: Duration = Duration::from_secs(10);

/// [`take`] for Java, again until what it gave is as `wanted`, for [`LET_GO`] at most: the last it gave.
fn take_until(
    state: &Path,
    root: &Path,
    wanted: impl Fn(&Result<Taken, String>) -> bool,
) -> Result<Taken, String> {
    let until = Instant::now() + LET_GO;
    loop {
        let taken = take(state, root, JAVA);
        if wanted(&taken) || Instant::now() > until {
            return taken;
        }
        drop(taken);
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// [`take_until`] it is the directory called `name`.
fn take_named(state: &Path, root: &Path, name: &str) -> Taken {
    let is_it = |taken: &Taken| name_of(&directory_of(taken)) == name;
    take_until(state, root, |taken| taken.as_ref().is_ok_and(is_it)).unwrap()
}

/// A private directory of a test's own, removed at its end.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("oso-java-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        PrivateDir::open(&dir).unwrap();
        // As `/tmp` is a link on macOS, and a link is refused.
        Self(dir.canonicalize().unwrap())
    }

    fn state(&self) -> PathBuf {
        self.0.join("state")
    }

    /// A project's root, made.
    fn project(&self, name: &str) -> PathBuf {
        let root = self.0.join(name);
        fs::create_dir_all(&root).unwrap();
        root
    }

    /// The directory of `root`'s first server, as a run leaves it, with data in it.
    fn used(&self, root: &Path) -> PathBuf {
        let taken = take(&self.state(), root, JAVA).unwrap();
        let directory = directory_of(&taken);
        fs::create_dir_all(directory.join("data/.metadata")).unwrap();
        fs::write(directory.join("data/.metadata/index"), "x").unwrap();
        directory
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The directory whose `data` the server is given.
fn directory_of(taken: &Taken) -> PathBuf {
    assert_eq!(
        (&taken.args[0], &taken.args[2]),
        (&"-configuration".into(), &"-data".into())
    );
    let data = Path::new(&taken.args[3]);
    let directory = data.parent().unwrap();
    assert_eq!(data, directory.join("data"));
    assert_eq!(Path::new(&taken.args[1]), directory.join("configuration"));
    directory.to_owned()
}

fn name_of(directory: &Path) -> String {
    directory.file_name().unwrap().to_str().unwrap().to_owned()
}

/// The published values of the 128-bit FNV-1a.
#[test]
fn the_hash_is_fnv_1a() {
    assert_eq!(hash_of(""), "6c62272e07bb014262b821756295c58d");
    assert_eq!(hash_of("a"), "d228cb696f1a8caf78912b704e4a8964");
    assert_eq!(hash_of("foobar"), "343e1662793c64bf6f0d3597ba446f18");
    assert_eq!(hash_of("/p").len(), HASH_LETTERS);
}

#[test]
fn a_root_has_one_directory_again_and_another_root_another() {
    let scratch = Scratch::new("again");
    let (a, b) = (scratch.project("a"), scratch.project("b"));
    let first = scratch.used(&a);
    assert_eq!(name_of(&first), hash_of(a.to_str().unwrap()));
    assert_eq!(
        fs::read_to_string(first.join("root")).unwrap(),
        a.to_str().unwrap()
    );
    let again = take_named(&scratch.state(), &a, &name_of(&first));
    assert_eq!(directory_of(&again), first, "with its data");
    assert!(first.join("data/.metadata/index").exists());
    let other = take(&scratch.state(), &b, JAVA).unwrap();
    assert_ne!(directory_of(&other), first);
}

#[test]
fn servers_of_one_root_get_four_directories_and_no_fifth() {
    let scratch = Scratch::new("four");
    let root = scratch.project("a");
    let hash = hash_of(root.to_str().unwrap());
    let mut taken: Vec<Taken> = Vec::new();
    for place in PLACES {
        let next = take(&scratch.state(), &root, JAVA).unwrap();
        assert_eq!(name_of(&directory_of(&next)), format!("{hash}{place}"));
        taken.push(next);
    }
    let why = take(&scratch.state(), &root, JAVA).unwrap_err();
    assert!(why.contains("all 4 directories"), "{why}");
    // One let go is had again.
    drop(taken.remove(1));
    let next = take_named(&scratch.state(), &root, &format!("{hash}-2"));
    assert_eq!(name_of(&directory_of(&next)), format!("{hash}-2"));
}

/// A name is no proof: the path in the `root` file is compared before a directory is used.
#[test]
fn a_directory_of_another_path_is_passed_over() {
    let scratch = Scratch::new("collide");
    let (root, other) = (scratch.project("a"), scratch.project("b"));
    let first = scratch.used(&root);
    fs::write(first.join("root"), other.to_str().unwrap()).unwrap();
    let next = take(&scratch.state(), &root, JAVA).unwrap();
    assert!(name_of(&directory_of(&next)).ends_with("-2"));
    // Nor is one used that has data and no such file.
    let second = name_of(&directory_of(&next));
    drop(next);
    fs::remove_file(first.join("root")).unwrap();
    let next = take_named(&scratch.state(), &root, &second);
    assert!(name_of(&directory_of(&next)).ends_with("-2"));
    assert!(!first.join("root").exists(), "nor made ours");
}

#[test]
fn a_project_that_is_gone_loses_its_directories_and_no_other_does() {
    let scratch = Scratch::new("gone");
    let (gone, stays) = (scratch.project("gone"), scratch.project("stays"));
    let first = scratch.used(&gone);
    let held = take_named(&scratch.state(), &gone, &name_of(&first));
    let second = scratch.used(&gone);
    drop(held);
    assert!(name_of(&second).ends_with("-2"));
    let kept = scratch.used(&stays);
    assert!(
        first.exists() && second.exists(),
        "while the project is there"
    );
    fs::remove_dir(&gone).unwrap();
    let taken = take_until(&scratch.state(), &stays, |taken| {
        let gets = |taken: &Taken| directory_of(taken) == kept;
        taken.as_ref().is_ok_and(gets) && !first.exists() && !second.exists()
    });
    let taken = taken.unwrap();
    assert!(!first.exists() && !second.exists());
    assert_eq!(directory_of(&taken), kept);
    assert!(kept.join("data/.metadata/index").exists());
}

#[test]
fn a_directory_in_use_is_not_removed() {
    let scratch = Scratch::new("in-use");
    let (gone, other) = (scratch.project("gone"), scratch.project("other"));
    let taken = take(&scratch.state(), &gone, JAVA).unwrap();
    let directory = directory_of(&taken);
    fs::remove_dir(&gone).unwrap();
    drop(take(&scratch.state(), &other, JAVA).unwrap());
    assert!(directory.exists(), "a server uses it");
    drop(taken);
    drop(take_until(&scratch.state(), &other, |_| !directory.exists()).unwrap());
    assert!(!directory.exists());
}

/// What a removal refuses: each directory here is one of a project that is gone, but for one
/// thing.
#[test]
fn a_directory_of_doubtful_origin_is_never_removed() {
    let scratch = Scratch::new("doubt");
    let other = scratch.project("other");
    let make = |name: &str| {
        let root = scratch.project(name);
        let directory = scratch.used(&root);
        fs::remove_dir(&root).unwrap();
        (directory, root)
    };
    let (missing, _) = make("missing");
    fs::remove_file(missing.join("root")).unwrap();
    let (not_text, _) = make("not-text");
    fs::write(not_text.join("root"), b"\xff\xfe").unwrap();
    let (a_directory, _) = make("a-directory");
    fs::remove_file(a_directory.join("root")).unwrap();
    fs::create_dir(a_directory.join("root")).unwrap();
    let (long, _) = make("long");
    fs::write(long.join("root"), "/x".repeat(40_000)).unwrap();
    // A path that is gone too, but whose hash is another.
    let (another, _) = make("another");
    fs::write(another.join("root"), "/made/up/elsewhere").unwrap();
    let (empty, _) = make("empty");
    fs::write(empty.join("root"), "").unwrap();
    // A relative path, with the hash that it has.
    let (relative, _) = make("relative");
    let named = relative.with_file_name(hash_of("made/up"));
    fs::rename(&relative, &named).unwrap();
    fs::write(named.join("root"), "made/up").unwrap();
    // Names of another form.
    let (ninth, _) = make("ninth");
    let to_ninth = ninth.with_file_name(format!("{}-9", name_of(&ninth)));
    fs::rename(&ninth, &to_ninth).unwrap();
    let (upper, _) = make("upper");
    let to_upper = upper.with_file_name(format!("X{}", name_of(&upper)));
    fs::rename(&upper, &to_upper).unwrap();

    drop(take(&scratch.state(), &other, JAVA).unwrap());
    for (directory, why) in [
        (missing, "no root file"),
        (not_text, "a root file that is no text"),
        (a_directory, "a root file that is a directory"),
        (long, "a root file that is too long"),
        (another, "a path of another hash"),
        (empty, "an empty path"),
        (named, "a relative path"),
        (to_ninth, "a ninth place"),
        (to_upper, "a longer name"),
    ] {
        assert!(directory.join("data/.metadata/index").exists(), "{why}");
    }
}

/// The same for what Unix's modes and links can make of one.
#[cfg(unix)]
#[test]
fn a_link_an_open_directory_and_a_root_that_cannot_be_looked_at_are_kept() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let scratch = Scratch::new("links");
    let other = scratch.project("other");
    let make = |name: &str| {
        let root = scratch.project(name);
        let directory = scratch.used(&root);
        (directory, root)
    };
    // The directory itself moved away, a link in its place.
    let (linked, root) = make("linked");
    let away = scratch.0.join("away");
    fs::rename(&linked, &away).unwrap();
    symlink(&away, &linked).unwrap();
    fs::remove_dir(root).unwrap();
    // One other users may enter.
    let (loose, root) = make("loose");
    fs::set_permissions(&loose, fs::Permissions::from_mode(0o755)).unwrap();
    fs::remove_dir(root).unwrap();
    // A root file that may not be read.
    let (unread, root) = make("unread");
    fs::set_permissions(unread.join("root"), fs::Permissions::from_mode(0o0)).unwrap();
    fs::remove_dir(root).unwrap();
    // A root under a directory that may not be entered: not known to be gone.
    let (behind, _) = make("closed/in");
    fs::set_permissions(scratch.0.join("closed"), fs::Permissions::from_mode(0o0)).unwrap();
    // A root that is now a link that leads nowhere: something is there.
    let (dangling, root) = make("dangling");
    fs::remove_dir(&root).unwrap();
    symlink("/made/up", &root).unwrap();

    drop(take(&scratch.state(), &other, JAVA).unwrap());
    fs::set_permissions(scratch.0.join("closed"), fs::Permissions::from_mode(0o700)).unwrap();
    for (directory, why) in [
        (away, "what a link leads to"),
        (loose, "a directory others may enter"),
        (unread, "a root file that may not be read"),
        (behind, "a root that cannot be looked at"),
        (dangling, "a root that is a link"),
    ] {
        assert!(directory.join("data/.metadata/index").exists(), "{why}");
    }
}

/// A link inside the data is removed, and never what it leads to.
#[cfg(unix)]
#[test]
fn a_removal_follows_no_link() {
    let scratch = Scratch::new("follow");
    let (gone, other) = (scratch.project("gone"), scratch.project("other"));
    let directory = scratch.used(&gone);
    fs::write(other.join("App.java"), "class App {}").unwrap();
    std::os::unix::fs::symlink(&other, directory.join("data/link")).unwrap();
    fs::remove_dir(&gone).unwrap();
    drop(take_until(&scratch.state(), &other, |_| !directory.exists()).unwrap());
    assert!(!directory.exists());
    assert!(other.join("App.java").exists());
}

/// Only the child that is passed the lock's file holds it: every other child of oso starts
/// without it, so that none keeps a directory locked.
#[cfg(unix)]
#[test]
fn only_the_child_that_is_passed_the_lock_holds_it() {
    use std::os::fd::AsFd;

    use oso_platform::process::{self, Executable, PassedFd, Sink, Source, Spawn};

    let scratch = Scratch::new("holds");
    let root = scratch.project("a");
    let sleep = Executable::absolute("/bin/sleep").unwrap();
    let start = |lock: Option<&File>| {
        process::spawn(&Spawn {
            executable: &sleep,
            args: &["300".into()],
            cwd: None,
            project: None,
            inherit: &[],
            stdin: Source::Closed,
            stdout: Sink::Null,
            stderr: Sink::Null,
            own_process_group: true,
            own_session: false,
            set: &[],
            terminal: None,
            pass_fd: lock.map(|lock| PassedFd::new(lock.as_fd())),
            args_logged: true,
        })
        .unwrap()
    };
    let first = hash_of(root.to_str().unwrap());
    let second = format!("{first}-2");
    let place = |name: &str| name_of(&directory_of(&take_named(&scratch.state(), &root, name)));

    let taken = take(&scratch.state(), &root, JAVA).unwrap();
    let mut another = start(None);
    drop(taken);
    // Both sleep for longer than a place is asked for.
    let free = place(&first);
    let mut server = {
        let taken = take_named(&scratch.state(), &root, &first);
        start(Some(&taken.lock))
    };
    // The first place, had even once while the server runs, is a failure.
    let held = take_until(&scratch.state(), &root, |taken| {
        let named = taken.as_ref().map(|taken| name_of(&directory_of(taken)));
        named.is_ok_and(|name| name == first || name == second)
    });
    let held = name_of(&directory_of(&held.unwrap()));
    server.kill().unwrap();
    server.wait().unwrap();
    let free_again = place(&first);
    another.kill().unwrap();
    another.wait().unwrap();
    assert_eq!(
        free, first,
        "a child that was not passed it does not hold it"
    );
    assert_eq!(held, second, "the server does, with oso's own closed");
    assert_eq!(free_again, first, "until it ends");
}

#[test]
fn a_command_that_names_its_data_keeps_it() {
    let words = |words: &[&str]| {
        words
            .iter()
            .map(|word| (*word).to_owned())
            .collect::<Vec<_>>()
    };
    let of = |keeps, command: &[&str]| Wanted::of(keeps, &words(command));
    assert_eq!(of(Keeps::Jdtls, &["jdtls", "-data", "/x"]), None);
    assert_eq!(of(Keeps::Jdtls, &["jdtls", "--jvm-arg=-Xmx2G"]), Some(JAVA));
    let plain = of(Keeps::KotlinLsp, &["kotlin-lsp", "--system-paths"]);
    assert_eq!(plain, Some(KOTLIN));
    let named = Some(Wanted {
        named: true,
        ..KOTLIN
    });
    for command in [["k", "--system-path=/x"], ["--system-path", "/x"]] {
        assert_eq!(of(Keeps::KotlinLsp, &command), named);
    }
}

/// The directory kotlin-lsp is given.
fn kotlin_directory(taken: &Taken) -> PathBuf {
    let [word] = &taken.args[..] else {
        panic!("one word: {:?}", taken.args);
    };
    let path = word.to_str().unwrap().strip_prefix("--system-path=");
    let system = Path::new(path.unwrap());
    assert_eq!(system.file_name().unwrap(), "system");
    system.parent().unwrap().to_owned()
}

/// ADR 0359: a start stopped as it waits for the directory ends then, and one stopped as it gets it
/// lets it go.
#[test]
fn a_start_that_is_stopped_gets_no_directory() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let scratch = Scratch::new("stopped");
    let (root, state) = (scratch.project("a"), scratch.state());
    let first = take(&state, &root, KOTLIN).unwrap();
    let stop = AtomicBool::new(false);
    let stopped = || stop.load(Ordering::SeqCst);
    std::thread::scope(|scope| {
        let waits = scope.spawn(|| super::take(&state, &root, KOTLIN, &stopped));
        std::thread::sleep(3 * LOOK_AGAIN);
        assert!(!waits.is_finished());
        stop.store(true, Ordering::SeqCst);
        assert_eq!(waits.join().unwrap().unwrap_err(), "it was stopped first");
    });
    drop(first);
    for wanted in [KOTLIN, JAVA] {
        assert!(super::take(&state, &root, wanted, &stopped).is_err());
        assert!(take_within(&state, &root, wanted, LET_GO).is_ok());
    }
}

/// ADR 0359: kotlin-lsp has one directory for a root, beside Java's, and a second server waits for
/// it, while another project's does not.
#[test]
fn a_second_kotlin_server_waits_for_the_one_directory() {
    let scratch = Scratch::new("kotlin");
    let (root, other) = (scratch.project("a"), scratch.project("b"));
    let state = scratch.state();
    let java = take(&state, &root, JAVA).unwrap();
    let first = take(&state, &root, KOTLIN).unwrap();
    let directory = kotlin_directory(&first);
    assert_eq!(directory.parent().unwrap(), state.join("kotlin-lsp"));
    assert_eq!(name_of(&directory), name_of(&directory_of(&java)));
    let why = take_within(&state, &root, KOTLIN, Duration::ZERO).unwrap_err();
    assert!(why.starts_with("another oso's Kotlin server"), "{why}");

    std::thread::scope(|scope| {
        let waits = scope.spawn(|| take(&state, &root, KOTLIN));
        assert!(take_within(&state, &other, KOTLIN, Duration::ZERO).is_ok());
        assert!(!waits.is_finished());
        drop(first);
        assert_eq!(kotlin_directory(&waits.join().unwrap().unwrap()), directory);
    });
}

/// ADR 0359: the first import is marked once, by the one who asks for it, not by the taking.
#[test]
fn a_project_s_first_import_is_marked_once() {
    let scratch = Scratch::new("first");
    let root = scratch.project("a");
    let taken = |wanted| take(&scratch.state(), &root, wanted).unwrap();
    assert!(taken(JAVA).first_import.is_none(), "jdtls imports itself");
    drop(taken(KOTLIN));
    // A command that names its own place is marked too, and given no word.
    let named = Wanted {
        named: true,
        ..KOTLIN
    };
    let first = taken(named);
    assert!(first.args.is_empty());
    (first.first_import.expect("not marked yet").0)().unwrap();
    drop(first.lock);
    assert!(taken(KOTLIN).first_import.is_none());
}
