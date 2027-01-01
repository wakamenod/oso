//! Which lines run a Python program, with which words, and which are refused.
//!
//! Must not depend on: Python, or the disk.

use super::*;

fn run(line: &str) -> PythonRun {
    PythonRun::of(line).unwrap().unwrap()
}

#[test]
fn a_file_or_a_module_runs_and_what_follows_it_is_the_program_s() {
    let file = run("python main.py --port 80 -O \"a b\" -m");
    assert_eq!(file.target, Target::File("main.py".into()));
    assert_eq!(file.args, ["--port", "80", "-O", "a b", "-m"]);
    assert_eq!((&*file.below, file.name()), ("", "main.py"));
    let module = run("cd tools/x && python3 -m shop.cli run");
    assert_eq!(module.target, Target::Module("shop.cli".into()));
    assert_eq!(
        (&*module.below, &module.args[..]),
        ("tools/x", &["run".to_owned()][..])
    );
    // As the line of a test has it.
    let test = run("python -m pytest tests/test_cart.py::test_adds");
    assert_eq!(
        (test.name(), &*test.args[0]),
        ("pytest", "tests/test_cart.py::test_adds")
    );
    assert_eq!(run("python ./src/日本.py").name(), "./src/日本.py");
}

#[test]
fn a_few_flags_go_on_each_with_its_value() {
    assert_eq!(
        run("python -B -u -X dev -Xdev -W error::DeprecationWarning -Wignore main.py").flags,
        [
            "-B",
            "-u",
            "-X",
            "dev",
            "-X",
            "dev",
            "-W",
            "error::DeprecationWarning",
            "-W",
            "ignore"
        ]
    );
    assert_eq!(run("python -OO -m shop").flags, ["-OO"]);
}

#[test]
fn what_is_no_program_of_the_project_is_refused() {
    for words in [
        "",
        "-c 'print(1)'",
        "-i main.py",
        "-",
        "--version",
        "-X importtime main.py",
        "-X",
        "-W",
        "-W 'a b' main.py",
        "-BO main.py",
        "-m",
        "-m ''",
        "-m ../x",
        "-m shop/cli",
        "-m shop.",
        "-m -x",
        "main",
        "../main.py",
        "/w/main.py",
        "a/../../main.py",
        "'' main.py",
    ] {
        let line = format!("python {words}");
        assert!(PythonRun::of(&line).is_err(), "{line}");
    }
    assert!(PythonRun::of("cd .. && python main.py").is_err());
}

#[test]
fn any_other_line_is_not_python_s() {
    for line in [
        "python3.14 main.py",
        "./python main.py",
        ".venv/bin/python main.py",
        "uv run main.py",
        "pythonx main.py",
        "cargo run",
        "python \"main",
        "",
    ] {
        assert_eq!(PythonRun::of(line), Ok(None), "{line}");
    }
}

#[test]
fn a_run_of_tests_is_known_and_the_one_test_by_its_whole_name() {
    for (line, tests, one) in [
        (
            "python -m pytest -s t/test_a.py::Adds::test_b",
            Some(TestsOf::Pytest),
            Some("Adds::test_b"),
        ),
        (
            "python -m pytest t/test_a.py::test_b",
            Some(TestsOf::Pytest),
            Some("test_b"),
        ),
        ("python -m pytest t/test_a.py", Some(TestsOf::Pytest), None),
        (
            "python -m pytest -k b t/test_a.py::test_b",
            Some(TestsOf::Pytest),
            None,
        ),
        (
            "python -m unittest -v t.test_a.Adds.test_b",
            Some(TestsOf::Unittest),
            Some("t.test_a.Adds.test_b"),
        ),
        ("python -m unittest t.test_a", Some(TestsOf::Unittest), None),
        ("python -m shop t.A.test_a", None, None),
        ("python pytest.py", None, None),
    ] {
        let run = run(line);
        assert_eq!((run.tests(), run.one()), (tests, one), "{line}");
    }
}
