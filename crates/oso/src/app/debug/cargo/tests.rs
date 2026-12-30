//! Tests of reading a `cargo run` line that is typed to debug a program.
//!
//! Must not depend on: the file system or a process.

use super::*;

fn asks(line: &str) -> CargoRun {
    CargoRun::of(line).unwrap().unwrap()
}

/// The words after those that every build has.
fn words(line: &str) -> Vec<String> {
    let build = asks(line).build;
    assert_eq!(
        build[..2],
        ["build", "--message-format=json-render-diagnostics"]
    );
    build[2..].to_vec()
}

#[test]
fn a_run_becomes_the_build_of_what_it_runs() {
    let run = asks("cargo run --bin shop -- --port 80 'a b' -- x");
    assert_eq!(run.args, ["--port", "80", "a b", "--", "x"]);
    assert_eq!(
        (run.below.as_str(), run.variable.as_str()),
        ("", "CARGO_PROFILE_DEV_DEBUG")
    );
    assert_eq!(words("cargo run --bin shop -- --port 80"), ["--bin=shop"]);
    assert!(words("cargo run").is_empty());
    assert!(asks("cargo r --").args.is_empty());
    assert_eq!(
        words("cargo r -p a --package=b -F x,y --example e --locked --all-features"),
        [
            "--package=a",
            "--package=b",
            "--features=x,y",
            "--example=e",
            "--locked",
            "--all-features"
        ]
    );
}

#[test]
fn tests_are_built_and_run_one_at_a_time_with_what_they_print() {
    let tests = asks("cargo test --lib -- a::adds --exact");
    assert_eq!(
        tests.build,
        [
            "test",
            "--no-run",
            "--message-format=json-render-diagnostics",
            "--lib"
        ]
    );
    assert_eq!(tests.variable, "CARGO_PROFILE_TEST_DEBUG");
    let harness = ["a::adds", "--exact", "--nocapture", "--test-threads=1"];
    assert_eq!(tests.args, harness);
    assert_eq!((tests.tests, tests.one()), (true, Some("a::adds")));
    // A name before `--` goes to the harness too, and what is said there stays.
    let some = asks("cargo t adds --test whole -r -- --show-output --test-threads 2");
    assert_eq!(some.args, ["adds", "--show-output", "--test-threads", "2"]);
    assert_eq!(some.one(), None);
    assert_eq!(some.build[3..], ["--test=whole", "--release"]);
    assert_eq!(some.variable, "CARGO_PROFILE_RELEASE_DEBUG");
    assert!(!asks("cargo run").tests);

    for (line, word) in [
        ("cargo test a b", "One name"),
        ("cargo test --config x", "--config"),
        ("cargo test --no-run", "--no-run"),
        ("cargo test --all-targets", "--all-targets"),
        ("cargo run --lib", "--lib"),
        ("cargo run --test whole", "--test"),
    ] {
        let why = CargoRun::of(line).unwrap_err();
        assert!(why.contains(word), "{line}: {why}");
    }
}

#[test]
fn the_variable_is_of_the_profile_that_builds() {
    for (line, variable) in [
        ("cargo run -r", "CARGO_PROFILE_RELEASE_DEBUG"),
        ("cargo run --release", "CARGO_PROFILE_RELEASE_DEBUG"),
        (
            "cargo run --profile release-lto",
            "CARGO_PROFILE_RELEASE_LTO_DEBUG",
        ),
        ("cargo run --profile=dev", "CARGO_PROFILE_DEV_DEBUG"),
        // The program's own word.
        ("cargo run -- --release", "CARGO_PROFILE_DEV_DEBUG"),
    ] {
        assert_eq!(asks(line).variable, variable, "{line}");
    }
}

#[test]
fn a_package_below_the_root_is_named_by_cd() {
    let run = asks("cd tools/x && cargo run --bin y");
    assert_eq!(
        (run.below.as_str(), run.build.last().unwrap().as_str()),
        ("tools/x", "--bin=y")
    );
    for line in [
        "cd .. && cargo run",
        "cd /tmp && cargo run",
        "cd a/../.. && cargo run",
    ] {
        assert!(CargoRun::of(line).is_err(), "{line}");
    }
}

#[test]
fn another_line_is_a_programs() {
    for line in [
        "",
        "cargo",
        "target/debug/shop cargo run",
        "./cargo run",
        "cargo build --bin shop",
        "cd x; cargo run",
        "cargo 'run",
    ] {
        assert_eq!(CargoRun::of(line), Ok(None), "{line}");
    }
}

#[test]
fn a_word_that_is_not_known_is_refused() {
    for (line, word) in [
        ("cargo run --config build.rustc='\"x\"'", "--config"),
        ("cargo run --manifest-path x/Cargo.toml", "--manifest-path"),
        ("cargo run --release=1", "--release=1"),
        ("cargo run && rm x", "&&"),
        ("cargo run shop", "shop"),
        ("cargo run --bin", "--bin needs a value"),
        ("cargo run --bin --release", "--bin needs a value"),
        ("cargo run --bin=", "--bin needs a value"),
        (
            "cargo run --profile a.b",
            "a.b is not the name of a profile",
        ),
    ] {
        let why = CargoRun::of(line).unwrap_err();
        assert!(why.contains(word), "{line}: {why}");
    }
}

#[test]
fn one_program_alone_is_taken_of_a_build() {
    let built = |name: &str| Built {
        name: name.to_owned(),
        path: "/w/x".into(),
        compiled: true,
        tests: false,
        from: "/w/a.rs".into(),
        package: "/w".into(),
    };
    assert_eq!(only(&[built("a")], false, None), Ok(&built("a")));
    assert!(
        only(&[], false, None)
            .unwrap_err()
            .contains("built no program")
    );
    assert_eq!(
        only(&[built("a"), built("b")], false, None).unwrap_err(),
        "Not debugged: name one with --bin of a, b"
    );
    let many: Vec<Built> = ["a", "b", "c", "d", "e", "f"].map(built).into();
    let why = only(&many, false, None).unwrap_err();
    assert!(why.ends_with("a, b, c, d, e and more"));

    // What `cargo test` builds beside the tests is not taken for them.
    let mut tests = built("whole");
    tests.tests = true;
    let both = [built("a"), tests.clone()];
    assert_eq!(only(&both, true, None), Ok(&tests));
    assert_eq!(only(&both, false, None), Ok(&built("a")));
    // Of several, the one that begins in the package's own file.
    let mut main = tests.clone();
    main.from = "/w/src/main.rs".into();
    let all = [tests.clone(), main.clone()];
    assert_eq!(only(&all, true, Some("src/main.rs")), Ok(&main));
    let why = only(&both[..1], true, None).unwrap_err();
    assert!(why.contains("built no tests"), "{why}");
    let why = only(&[tests.clone(), tests], true, None).unwrap_err();
    assert!(why.contains("--lib, --bin or --test"), "{why}");
}
