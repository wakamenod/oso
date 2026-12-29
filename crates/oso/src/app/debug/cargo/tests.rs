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
    };
    assert_eq!(only(&[built("a")]), Ok(&built("a")));
    assert!(only(&[]).unwrap_err().contains("built no program"));
    assert_eq!(
        only(&[built("a"), built("b")]).unwrap_err(),
        "Not debugged: name one with --bin of a, b"
    );
    let many: Vec<Built> = ["a", "b", "c", "d", "e", "f"].map(built).into();
    assert!(only(&many).unwrap_err().ends_with("a, b, c, d, e and more"));
}
