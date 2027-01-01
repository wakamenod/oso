//! Lines that begin with `uv run` and `poetry run`: what the tool is asked, what runs then, and what is refused.
//!
//! Must not depend on: a process or the file system.

use super::super::python::Target;
use super::*;

fn of(line: &str) -> ToolRun {
    ToolRun::of(line).unwrap().unwrap()
}

fn refused(line: &str) -> String {
    ToolRun::of(line).unwrap_err()
}

#[test]
fn what_is_typed_for_a_tool_runs_as_python_would_run_it() {
    let file = Target::File("main.py".into());
    for line in [
        "uv run main.py --port 80",
        "uv run python main.py --port 80",
        "poetry run python main.py --port 80",
    ] {
        let of = of(line);
        assert_eq!((&of.run.target, of.run.args.len()), (&file, 2), "{line}");
    }
    for line in [
        "uv run -m shop",
        "uv run --module shop",
        "uv run python -m shop",
        "poetry run python3 -m shop",
    ] {
        assert_eq!(of(line).run.target, Target::Module("shop".into()), "{line}");
    }
    let test = of("cd tools && uv run --locked pytest -s tests/test_a.py::test_b");
    assert_eq!(test.run.below, "tools");
    assert_eq!(test.run.one(), Some("test_b"));
    assert_eq!(of("uv run python -X dev main.py").run.flags, ["-X", "dev"]);
    // What follows the file is the program's, never uv's.
    assert_eq!(of("uv run main.py --with x").run.args, ["--with", "x"]);
    for other in [
        "uv sync",
        "uvx ruff",
        "poetry install",
        "python main.py",
        "uv",
    ] {
        assert_eq!(ToolRun::of(other), Ok(None), "{other}");
    }
}

#[test]
fn the_tool_is_asked_for_its_python_with_the_person_s_own_flags() {
    let ready = of("uv run --locked --extra web --group=dev --locked main.py").ready(false);
    assert_eq!((ready.tool, ready.then), ("uv", None));
    assert_eq!(
        ready.words[..5],
        ["run", "--locked", "--extra=web", "--group=dev", "python"]
    );
    assert_eq!(ready.words[5..7], ["-I", "-c"]);
    let ready = of("poetry run python main.py").ready(false);
    assert_eq!((ready.tool, ready.words.len()), ("poetry", 5));
    assert_eq!(ready.words[..2], ["run", "python"]);
}

#[test]
fn a_file_with_its_own_list_gets_its_own_environment_only_if_uv_is_given_it() {
    let find = [
        "python",
        "find",
        "--no-python-downloads",
        "--script",
        "a.py",
    ];
    let ready = of("uv run --offline a.py").ready(true);
    assert_eq!(
        ready.words,
        ["sync", "--inexact", "--offline", "--script", "a.py"]
    );
    assert_eq!(ready.then.unwrap(), find);
    // Left as it is, there is nothing to make ready.
    let ready = of("uv run --no-sync a.py").ready(true);
    assert_eq!(
        (&ready.words[..], ready.then),
        (&find.map(str::to_owned)[..], None)
    );

    assert_eq!(of("uv run a.py").list_unused(), None);
    for line in ["uv run python a.py", "poetry run python a.py"] {
        let of = of(line);
        assert_eq!(of.ready(true), of.ready(false), "{line}");
        assert!(of.list_unused().unwrap().starts_with("a.py's own list"));
    }
}

#[test]
fn what_names_another_program_place_or_server_is_refused_by_name() {
    for line in [
        "uv run --with rich main.py",
        "uv run --isolated main.py",
        "uv run --python 3.12 main.py",
        "uv run -p 3.12 main.py",
        "uv run --env-file .env main.py",
        "uv run --directory /x main.py",
        "uv run --index=https://a.example main.py",
        "uv run -s main.py",
        "uv run serve",
        "uv run -",
        "uv run https://a.example/b",
        "poetry run serve",
        "poetry run main.py",
        "poetry run -m shop",
    ] {
        let word = line.split(' ').nth(2).unwrap();
        assert!(refused(line).starts_with(word), "{line}: {}", refused(line));
    }
    for line in [
        "uv run",
        "poetry run",
        "uv run --extra",
        "uv run --extra -x main.py",
        "uv run --package=a/b main.py",
        "uv run ../main.py",
        "uv run https://a.example/b.py",
        "uv run python -c pass",
        "uv run -m",
        "cd .. && uv run main.py",
    ] {
        refused(line);
    }
}

#[test]
fn a_list_of_packages_is_known_by_its_first_line() {
    let list = "# requires-python = \">=3.12\"\n# ///\n";
    assert!(is_listed(format!("#!/x\n# /// script\n{list}").as_bytes()));
    assert!(is_listed(b"# /// script\r\n# ///\r\n"));
    for not in [
        "",
        "#/// script\n",
        "x = '# /// script'\n",
        " # /// script\n",
        "# /// other\n",
    ] {
        assert!(!is_listed(not.as_bytes()), "{not:?}");
    }
}
