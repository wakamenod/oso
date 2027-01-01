//! Which lines build a Go program, with which words of Go's, and which are refused.
//!
//! Must not depend on: Go, or the disk.

use std::path::Path;

use super::*;

fn run(line: &str) -> GoRun {
    GoRun::of(line).unwrap().unwrap()
}

/// The words after those that every build has.
fn built(line: &str) -> Vec<String> {
    let words = run(line).build("/s/prog");
    let [flags, no_stamp] = FOR_DEBUGGING;
    assert_eq!(words[..5], ["build", "-o", "/s/prog", flags, no_stamp]);
    words[5..].to_vec()
}

#[test]
fn a_package_is_built_and_what_follows_it_is_the_program_s() {
    let line = "go run ./cmd/shop --port 80 -race \"a b\" x.go";
    assert_eq!(built(line), ["./cmd/shop"]);
    assert_eq!(run(line).args, ["--port", "80", "-race", "a b", "x.go"]);
    assert_eq!(run(line).below, "");
    let below = run("cd tools/x && go run . --go");
    assert_eq!(
        (&*below.below, &below.args[..]),
        ("tools/x", &["--go".to_owned()][..])
    );
    assert_eq!(built("go run main.go sub.go in.txt"), ["main.go", "sub.go"]);
    assert_eq!(
        built("go run cmd/a/main.go cmd/a/b.go"),
        ["cmd/a/main.go", "cmd/a/b.go"]
    );
}

#[test]
fn a_program_is_named_after_its_directory_or_its_first_file() {
    let root = Path::new("/w/shop");
    for (line, name) in [
        ("go run .", "shop"),
        ("go run ./", "shop"),
        ("go run ./cmd/till", "till"),
        ("cd tools/x && go run .", "x"),
        ("go run cmd/a/main.go", "main"),
    ] {
        assert_eq!(run(line).name(root), name, "{line}");
    }
    assert_eq!(run("go run .").name(Path::new("/")), NO_NAME);
}

#[test]
fn a_few_flags_go_on_each_in_one_word() {
    assert_eq!(
        built("go run -race --tags a,b_c.1 -mod vendor -mod=mod ./x"),
        ["-race", "-tags=a,b_c.1", "-mod=vendor", "-mod=mod", "./x"]
    );
}

#[test]
fn what_can_name_a_program_or_another_file_is_refused() {
    for flag in [
        "-exec wrap",
        "-toolexec=wrap",
        "-ldflags=-extld=wrap",
        "-gcflags=-N",
        "-overlay=o.json",
        "-modfile=x.mod",
        "-C ..",
        "-race=wrap",
        "-tags -exec=wrap",
        "-tags=a,-b",
        "-tags=",
        "-tags=a b",
        "-mod=x",
        "-",
        "--",
        "-tags",
    ] {
        let line = format!("go run {flag} ./x");
        assert!(GoRun::of(&line).is_err(), "{line}");
    }
}

#[test]
fn only_a_package_of_the_project_is_built() {
    for package in [
        "",
        "./...",
        "...",
        "..",
        "./../x",
        "/w/x",
        "cmd/shop",
        "example.com/x@latest",
        "./x@v1",
        "../main.go",
        "/w/main.go",
        "a/main.go b/main.go",
        "\"./x y\"",
    ] {
        let line = format!("go run {package}");
        assert!(GoRun::of(&line).is_err(), "{line}");
    }
    assert!(GoRun::of("cd .. && go run .").is_err());
}

#[test]
fn any_other_line_is_not_go_s() {
    for line in [
        "go",
        "go build .",
        "gorun .",
        "./go run .",
        "cargo run",
        "go \"run",
        "",
    ] {
        assert_eq!(GoRun::of(line), Ok(None), "{line}");
    }
}

#[test]
fn a_test_is_built_and_run_where_its_package_is() {
    let one = run("go test -run '^TestAdd$' ./cart");
    let words = one.build("/s/cart");
    let [flags, no_stamp] = FOR_DEBUGGING;
    assert_eq!(
        words,
        ["test", "-c", "-o", "/s/cart", flags, no_stamp, "./cart"]
    );
    assert_eq!(one.args, ["-test.v", "-test.run=^TestAdd$"]);
    assert_eq!(
        (one.one.as_deref(), &*one.runs_in()),
        (Some("TestAdd"), "cart")
    );
    assert_eq!(one.name(Path::new("/w/shop")), "cart");
    let below = run("cd tools && go test -race -run=Add");
    assert_eq!((below.one.as_deref(), &*below.runs_in()), (None, "tools"));
    assert_eq!(below.build("/s/tools")[6..], ["-race", "."]);
    assert_eq!(run("cd tools && go test ./x/y").runs_in(), "tools/x/y");
    // Flags may follow the package, and the arguments stand after `-args`.
    let all = run("go test ./cart -v --run ^TestA -tags=a -args -update x");
    assert_eq!(all.args, ["-test.v", "-test.run=^TestA", "-update", "x"]);
    assert_eq!(all.build("/s/cart")[6..], ["-tags=a", "./cart"]);
    assert_eq!(run("go test -args -x").args, ["-test.v", "-x"]);
    // A program runs where Go does.
    assert_eq!(run("cd tools && go run ./x").runs_in(), "tools");
}

#[test]
fn what_go_test_would_do_more_is_refused() {
    for line in [
        "go test ./...",
        "go test ./a ./b",
        "go test -exec=wrap ./a",
        "go test -count=1 ./a",
        "go test -coverprofile=x ./a",
        "go test -run ./a -toolexec wrap",
        "go test -run=",
        "go test -run",
        "go test example.com/x",
        "go run -run X ./a",
        "go run -v ./a",
    ] {
        assert!(GoRun::of(line).is_err(), "{line}");
    }
    for only in ["TestAdd", "^TestAdd", "^(A|B)$", "^$", "^A/b$"] {
        assert_eq!(whole_name(only), None, "{only}");
    }
}
