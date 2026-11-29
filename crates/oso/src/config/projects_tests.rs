//! The tests of `[projects]` in [`parse`](super::parse): the directories looked for projects
//! in, how deep, and what is said of a bad entry (ADR 0197).
//!
//! Must not depend on: `app`, `dispatch` or the file system; these run on strings alone.

use super::projects::{DEFAULT_SEARCH_DEPTH, Projects};
use super::tests::{Fixture, messages};

/// The root of the file system, as a TOML string.
fn root() -> &'static str {
    if cfg!(windows) { "\"C:/\"" } else { "\"/\"" }
}

fn absolute() -> &'static str {
    if cfg!(windows) { "C:/src" } else { "/srv/src" }
}

#[test]
fn nothing_set_looks_nowhere() {
    let f = Fixture::new();
    for text in ["", "[projects]\n"] {
        let loaded = f.parse(text);
        assert_eq!(messages(&loaded), Vec::<String>::new());
        let projects = &loaded.settings.projects;
        assert_eq!(projects, &Projects::default());
        assert!(projects.search_path.is_empty());
        assert_eq!(projects.search_depth(), DEFAULT_SEARCH_DEPTH);
    }
}

#[test]
fn the_directories_and_the_depth_are_kept_as_written() {
    let f = Fixture::new();
    let text = format!(
        "[projects]\nsearch-path = [\"~/src\", \"{}\", \"~/src\"]\nsearch-depth = 3\n",
        absolute()
    );
    let loaded = f.parse(&text);
    assert_eq!(messages(&loaded), Vec::<String>::new());
    let projects = &loaded.settings.projects;
    // Each once.
    assert_eq!(projects.search_path, ["~/src", absolute()]);
    assert_eq!(projects.search_depth(), 3);
}

#[test]
fn a_bad_directory_is_said_and_the_others_kept() {
    let f = Fixture::new();
    for (entry, said) in [
        ("\"src\"", "[projects] search-path takes an absolute path"),
        (
            "1",
            "[projects] search-path takes a directory's path, not a number",
        ),
        (
            "\"~/src/../..\"",
            "[projects] search-path takes paths with no `..`",
        ),
        ("\"//host/share\"", "takes a path on this computer"),
        (
            "\"~/\"",
            "takes a directory below the home directory or the root",
        ),
        (
            root(),
            "takes a directory below the home directory or the root",
        ),
    ] {
        let text = format!("[projects]\nsearch-path = [{entry}, \"~/kept\"]\n");
        let loaded = f.parse(&text);
        let messages = messages(&loaded);
        assert_eq!(messages.len(), 1, "{entry}: {messages:?}");
        assert!(messages[0].contains(said), "{entry}: {}", messages[0]);
        assert_eq!(loaded.settings.projects.search_path, ["~/kept"], "{entry}");
    }
}

#[test]
fn a_bad_entry_is_said_and_left_out() {
    let f = Fixture::new();
    let many = vec!["\"~/a\""; 17].join(", ");
    for (entry, said) in [
        (
            "search-path = \"~/src\"".to_owned(),
            "[projects] search-path takes a list of directories, such as [\"~/src\"], not a string",
        ),
        (
            format!("search-path = [{many}]"),
            "[projects] search-path takes at most 16 directories",
        ),
        (
            "search-depth = 0".to_owned(),
            "[projects] search-depth takes a whole number of levels from 1 to 4",
        ),
        ("search-depth = 5".to_owned(), "from 1 to 4"),
        (
            "search-depth = \"2\"".to_owned(),
            "from 1 to 4, not a string",
        ),
        (
            "depth = 2".to_owned(),
            "unknown name \"depth\" in [projects]",
        ),
    ] {
        let loaded = f.parse(&format!("[projects]\n{entry}\n"));
        let messages = messages(&loaded);
        assert_eq!(messages.len(), 1, "{entry}: {messages:?}");
        assert!(messages[0].contains(said), "{entry}: {}", messages[0]);
        assert_eq!(loaded.settings.projects, Projects::default(), "{entry}");
    }
    let loaded = f.parse("projects = 1\n");
    assert!(messages(&loaded)[0].contains("[projects] must be a table"));
}
