//! Tests of the commands that run tests (ADR 0361, step 4). What each does was tried with cargo
//! 1.96.0 and Go 1.27.1 on small projects.
//!
//! Must not depend on: the disk, or a tool.

use std::path::{Path, PathBuf};

use oso_core::editor::NamedTest;
use proptest::prelude::*;

use super::{MAX_NAMES, Not, Which, test_command};

fn test(modules: &[&str], name: &str) -> NamedTest {
    NamedTest {
        name: name.to_owned(),
        modules: modules.iter().map(|name| (*name).to_owned()).collect(),
        range: 0..1,
        call: false,
        arguments: None,
    }
}

/// The command in `/w`, which has `files`, as its directory, written with `/` on Windows too, and its
/// words.
fn shown(files: &[&str], file: &str, which: Which<'_>) -> Result<String, Not> {
    let there = |path: &Path| files.iter().any(|file| Path::new("/w").join(file) == path);
    let found = test_command(Path::new("/w"), &Path::new("/w").join(file), which, &there)?;
    let words = found.words.join(" ");
    let directory = found.directory.display().to_string();
    let directory = directory.replace(std::path::MAIN_SEPARATOR, "/");
    Ok(format!("{directory}$ {} {words}", found.program))
}

/// A file, whether its test is in a module of the file's, and the commands for that test, which
/// `--exact` ends, and for the file.
const RUST: &[(&str, bool, &str, &str)] = &[
    (
        "a/src/lib.rs",
        true,
        "a$ cargo test --lib -- tests::adds",
        "a$ cargo test --lib",
    ),
    (
        "a/src/x.rs",
        true,
        "a$ cargo test --lib -- x::tests::adds",
        "a$ cargo test --lib -- x::",
    ),
    (
        "a/src/x/mod.rs",
        false,
        "a$ cargo test --lib -- x::it",
        "a$ cargo test --lib -- x::",
    ),
    (
        "a/src/x/y.rs",
        false,
        "a$ cargo test --lib -- x::y::it",
        "a$ cargo test --lib -- x::y::",
    ),
    (
        "a/src/type.rs",
        false,
        "a$ cargo test --lib -- r#type::it",
        "a$ cargo test --lib -- r#type::",
    ),
    (
        "b/src/main.rs",
        false,
        "b$ cargo test --bins -- it",
        "b$ cargo test --bins",
    ),
    (
        "b/src/x.rs",
        false,
        "b$ cargo test --bins -- x::it",
        "b$ cargo test --bins -- x::",
    ),
    (
        "c/src/x.rs",
        false,
        "c$ cargo test --lib --bins -- x::it",
        "c$ cargo test --lib --bins -- x::",
    ),
    (
        "a/src/bin/my-tool.rs",
        false,
        "a$ cargo test --bin my-tool -- it",
        "a$ cargo test --bin my-tool",
    ),
    (
        "a/src/bin/two/x.rs",
        false,
        "a$ cargo test --bin two -- x::it",
        "a$ cargo test --bin two -- x::",
    ),
    (
        "a/tests/whole.rs",
        false,
        "a$ cargo test --test whole -- it",
        "a$ cargo test --test whole",
    ),
    (
        "a/tests/dir/main.rs",
        false,
        "a$ cargo test --test dir -- it",
        "a$ cargo test --test dir",
    ),
    (
        "a/tests/dir/in.rs",
        false,
        "a$ cargo test --test dir -- r#in::it",
        "a$ cargo test --test dir -- r#in::",
    ),
    (
        "a/examples/e.rs",
        false,
        "a$ cargo test --example e -- it",
        "a$ cargo test --example e",
    ),
    (
        "a/benches/b.rs",
        false,
        "a$ cargo test --bench b -- it",
        "a$ cargo test --bench b",
    ),
];

#[test]
fn a_rust_file_s_path_tells_its_program_and_its_module() {
    let files = [
        "a/Cargo.toml",
        "a/src/lib.rs",
        "b/Cargo.toml",
        "b/src/main.rs",
        "c/Cargo.toml",
        "c/src/lib.rs",
        "c/src/main.rs",
        "a/src/bin/two/main.rs",
        "a/tests/dir/main.rs",
        "a/tests/common/mod.rs",
    ];
    let (inner, top) = (test(&["tests"], "adds"), test(&[], "it"));
    for (file, nested, one, all) in RUST {
        let test = if *nested { &inner } else { &top };
        let one = format!("/w/{one} --exact");
        assert_eq!(shown(&files, file, Which::One(test)), Ok(one), "{file}");
        let which = Which::File(std::slice::from_ref(test));
        assert_eq!(
            shown(&files, file, which),
            Ok(format!("/w/{all}")),
            "{file}"
        );
    }
    // Of all, the file does not matter, nor whether it is Rust's.
    for file in ["b/src/main.rs", "b/build.rs", "b/notes.md"] {
        let all = "/w/b$ cargo test --workspace --no-fail-fast";
        assert_eq!(shown(&files, file, Which::All), Ok(all.into()), "{file}");
    }
    // Several programs may take it in; no program is there; or its path is no module's.
    for file in [
        "a/tests/common/mod.rs",
        "a/build.rs",
        "a/src/my-x.rs",
        "a/src/1.rs",
        "a/tests/-x.rs",
    ] {
        assert_eq!(
            shown(&files, file, Which::One(&top)),
            Err(Not::Unclear),
            "{file}"
        );
    }
    assert_eq!(
        shown(&["Cargo.toml"], "src/x.rs", Which::One(&top)),
        Err(Not::Unclear)
    );
}

#[test]
fn a_go_file_s_tests_run_in_its_package_by_their_names() {
    let files = ["go.mod", "deep/go.mod"];
    let (one, two) = (test(&[], "TestAdd"), test(&[], "TestÄ_b"));
    let run = |file: &str, which: Which<'_>| shown(&files, file, which);
    let same = |command: &str| Ok(command.to_owned());
    assert_eq!(
        run("s_test.go", Which::One(&one)),
        same("/w$ go test -json -run ^TestAdd$ .")
    );
    let both = [one.clone(), two];
    let found = run("a/b.c/s_test.go", Which::File(&both));
    assert_eq!(
        found,
        same("/w$ go test -json -run ^(TestAdd|TestÄ_b)$ ./a/b.c")
    );
    assert_eq!(
        run("deep/x/s_test.go", Which::One(&one)),
        same("/w/deep$ go test -json -run ^TestAdd$ ./x")
    );
    for file in ["deep/x/s_test.go", "deep/x/s.go", "deep/x/notes.md"] {
        assert_eq!(run(file, Which::All), same("/w/deep$ go test -json ./..."));
    }
    let many = vec![one.clone(); MAX_NAMES + 1];
    assert_eq!(
        run("a/s_test.go", Which::File(&many)),
        same("/w$ go test -json ./a")
    );
    assert_eq!(run("a/s.go", Which::One(&one)), Err(Not::Tests));
    for file in ["a.../s_test.go", "a b/s_test.go", "a@v/s_test.go"] {
        assert_eq!(run(file, Which::One(&one)), Err(Not::Unclear), "{file}");
    }
}

#[test]
fn there_is_none_without_a_package_a_test_or_a_language_of_these() {
    let one = test(&[], "it");
    assert_eq!(shown(&[], "src/x.rs", Which::One(&one)), Err(Not::Package));
    assert_eq!(
        shown(&["Cargo.toml"], "a.py", Which::One(&one)),
        Err(Not::Language)
    );
    assert_eq!(
        shown(&["Cargo.toml"], "src/lib.rs", Which::File(&[])),
        Err(Not::Tests)
    );
    // One above the root is not looked for.
    let there = |path: &Path| path == Path::new("/Cargo.toml");
    let file = PathBuf::from("/w/src/lib.rs");
    let found = test_command(Path::new("/w"), &file, Which::One(&one), &there);
    assert_eq!(found, Err(Not::Package));
}

proptest! {
    /// Whatever the names, what comes from them is never an option nor a pattern of its own.
    #[test]
    fn no_name_becomes_an_option_or_a_pattern(
        part in "\\PC{0,8}", name in "\\PC{0,8}", go in any::<bool>(), tests in any::<bool>(),
    ) {
        let file = match (go, tests) {
            (true, _) => format!("{part}/s_test.go"),
            (false, true) => format!("tests/{part}.rs"),
            (false, false) => format!("src/{part}.rs"),
        };
        let files = ["go.mod", "Cargo.toml", "src/lib.rs"];
        let there = |path: &Path| files.iter().any(|file| Path::new("/w").join(file) == path);
        let one = test(&[&part], &name);
        let path = Path::new("/w").join(&file);
        if let Ok(found) = test_command(Path::new("/w"), &path, Which::One(&one), &there) {
            let own = ["--lib", "--test", "--", "--exact", "-json", "-run"];
            for word in &found.words {
                prop_assert!(!word.starts_with('-') || own.contains(&&word[..]), "{word:?}");
                prop_assert!(!word.contains(char::is_whitespace) && !word.contains("..."), "{word:?}");
            }
            if go {
                prop_assert_eq!(&found.words[3], &format!("^{name}$"));
            }
        }
    }
}
