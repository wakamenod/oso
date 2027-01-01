//! Tests of reading which programs cargo built.
//!
//! Must not depend on: the file system or a process.

use super::*;

/// As cargo 1.96 writes it, with the parts that are not read left out.
fn artifact(name: &str, kind: &str, executable: &str, fresh: &str) -> String {
    format!(
        "{{\"reason\":\"compiler-artifact\",\"manifest_path\":\"/w/Cargo.toml\",\"target\":{{\"kind\":[\"{kind}\"],\"name\":\"{name}\",\"src_path\":\"/w/src/{name}.rs\"}},\"profile\":{{\"test\":false}},\"filenames\":[],\"executable\":{executable},\"fresh\":{fresh}}}"
    )
}

fn read(lines: &[String]) -> (Vec<String>, Vec<Built>) {
    let mut reader = Reader::Cargo(Vec::new());
    let shown = (lines.iter()).filter(|line| reader.line(line)).cloned();
    (shown.collect(), reader.finish())
}

#[test]
fn the_programs_are_read_and_their_lines_are_not_shown() {
    let error = "error[E0308]: mismatched types".to_owned();
    let (shown, built) = read(&[
        "   Compiling shop v0.1.0 (/w/shop)".into(),
        artifact("shop_core", "lib", "null", "false"),
        artifact(
            "build-script-build",
            "custom-build",
            "\"/w/target/debug/build/x\"",
            "false",
        ),
        "{\"reason\":\"build-script-executed\",\"env\":[]}".into(),
        artifact("shop", "bin", "\"/w/target/debug/shop\"", "false"),
        artifact("try", "example", "\"/w/target/debug/examples/try\"", "true"),
        error.clone(),
        "{\"reason\":\"build-finished\",\"success\":true}".into(),
    ]);
    assert_eq!(
        shown,
        ["   Compiling shop v0.1.0 (/w/shop)".to_owned(), error]
    );
    let program = |name: &str, path: &str, compiled| Built {
        name: name.to_owned(),
        path: path.into(),
        compiled,
        tests: false,
        from: format!("/w/src/{name}.rs").into(),
        package: "/w".into(),
    };
    assert_eq!(
        built,
        [
            program("shop", "/w/target/debug/shop", true),
            program("try", "/w/target/debug/examples/try", false),
        ]
    );
}

#[test]
fn a_line_that_only_looks_like_cargos_is_shown() {
    for line in [
        "{\"reason\":\"",
        "{\"reason\":\"compiler-artifact\"",
        "{ \"a\": 1 }",
        "",
    ] {
        assert_eq!(
            read(&[line.to_owned()]),
            (vec![line.to_owned()], Vec::new())
        );
    }
}

#[test]
fn a_program_of_tests_is_told_from_an_ordinary_one() {
    let of_tests = |name: &str, kind: &str, executable: &str| {
        artifact(name, kind, executable, "false").replace("\"test\":false", "\"test\":true")
    };
    let (_, built) = read(&[
        artifact("shop", "bin", "\"/w/target/debug/shop\"", "false"),
        of_tests("shop", "lib", "\"/w/target/debug/deps/shop-1\""),
        of_tests("whole", "test", "\"/w/target/debug/deps/whole-2\""),
        of_tests("none", "lib", "null"),
    ]);
    let told: Vec<_> = built.iter().map(|of| (&*of.name, of.tests)).collect();
    assert_eq!(told, [("shop", false), ("shop", true), ("whole", true)]);
}

#[test]
fn what_is_not_said_is_not_taken_as_compiled() {
    let one = artifact("shop", "bin", "\"/w/shop\"", "null");
    assert!(!read(&[one]).1[0].compiled);
    assert_eq!(read(&[artifact("shop", "bin", "null", "false")]).1, []);
}

#[test]
fn a_build_of_very_many_is_bounded() {
    let many = vec![artifact("shop", "bin", "\"/w/shop\"", "false"); MAX_BUILT + 5];
    let (shown, built) = read(&many);
    assert_eq!((shown.len(), built.len()), (0, MAX_BUILT));
}

#[test]
fn a_tool_s_last_line_is_where_its_python_is_and_all_is_shown() {
    let of = |text: &str| {
        let mut reader = Reader::of(&Builds::OfTool).unwrap();
        assert_eq!(reader.shown(text), text);
        reader.finish().pop().map(|built| built.path)
    };
    let python = std::path::absolute("/w/shop/.venv/bin/python").unwrap();
    let line = python.display();
    assert_eq!(
        of(&format!("Resolved 2 packages\n{line}\n\n")),
        Some(python.clone())
    );
    for not in ["", "error: no lock\n", ".venv/bin/python\n"] {
        assert_eq!(of(not), None, "{not:?}");
    }
    assert_eq!(
        of(&format!("{line}\nwarning: late\n")),
        None,
        "only the last one counts"
    );
    assert_eq!(of(&format!("/{}\n", "a".repeat(5000))), None);
    assert!(Reader::of(&Builds::ByGo).is_none());
}
