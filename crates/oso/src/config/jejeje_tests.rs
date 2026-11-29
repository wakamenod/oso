//! The tests of `[jejeje]` in [`parse`](super::parse): `je`, `tle`, the run table with its
//! defaults, and what is said of a bad entry (ADR 0191).
//!
//! Must not depend on: `app`, `dispatch` or the file system; these run on strings alone.

use std::path::PathBuf;
use std::time::Duration;

use super::jejeje::{Jejeje, RunCommand};
use super::tests::{Fixture, messages};

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

fn absolute() -> &'static str {
    if cfg!(windows) {
        "C:/bin/je.exe"
    } else {
        "/opt/bin/je"
    }
}

#[test]
fn nothing_set_finds_je_on_path_with_two_seconds_and_the_defaults() {
    let f = Fixture::new();
    for text in ["", "[jejeje]\n"] {
        let loaded = f.parse(text);
        assert_eq!(messages(&loaded), Vec::<String>::new());
        let jejeje = &loaded.settings.jejeje;
        assert_eq!(jejeje, &Jejeje::default());
        assert_eq!(jejeje.je, None);
        assert_eq!(jejeje.tle(), Duration::from_secs(2));
    }
}

#[test]
fn oso_has_a_run_command_for_seven_languages() {
    let jejeje = Jejeje::default();
    let cpp = jejeje.run_for("cpp").expect("C++");
    assert_eq!(cpp.run, words(&["{out}"]));
    assert_eq!(cpp.compile.as_ref().map(|c| c[0].as_str()), Some("g++"));
    assert_eq!(jejeje.run_for("cc"), Some(cpp.clone()));
    let c = jejeje.run_for("c").expect("C");
    assert_eq!(c.compile.as_ref().map(|c| c[0].as_str()), Some("gcc"));
    let rust = jejeje.run_for("rs").expect("Rust");
    assert_eq!(rust.compile.as_ref().map(|c| c[0].as_str()), Some("rustc"));
    let go = jejeje.run_for("go").expect("Go");
    assert_eq!(go.compile.as_ref().map(|c| c[0].as_str()), Some("go"));
    for (extension, program) in [("py", "python3"), ("js", "node"), ("rb", "ruby")] {
        let command = jejeje.run_for(extension).expect(extension);
        assert_eq!(command.compile, None, "{extension}");
        assert_eq!(command.run, words(&[program, "{file}"]), "{extension}");
    }
    assert_eq!(jejeje.run_for("hs"), None);
    assert_eq!(jejeje.run_for("CPP"), None);
    // Every default passes the checks a table's words do.
    for extension in ["cpp", "cc", "c", "py", "rs", "go", "js", "rb"] {
        let command = jejeje.run_for(extension).unwrap();
        assert!(super::jejeje::holds(&command), "{extension}");
    }
}

#[test]
fn each_entry_is_taken_as_written_and_a_table_replaces_a_default() {
    let f = Fixture::new();
    let text = format!(
        "[jejeje]\nje = \"{}\"\ntle = 3.5\n\
         [jejeje.run.cpp]\ncompile = [\"clang++\", \"-O2\", \"-o\", \"{{out}}\", \"{{file}}\"]\n\
         run = [\"{{out}}\"]\n\
         [jejeje.run.hs]\nrun = [\"runghc\", \"{{dir}}/{{stem}}.hs\"]\n",
        absolute()
    );
    let loaded = f.parse(&text);
    assert_eq!(messages(&loaded), Vec::<String>::new());
    let jejeje = &loaded.settings.jejeje;
    assert_eq!(jejeje.je, Some(PathBuf::from(absolute())));
    assert_eq!(jejeje.tle(), Duration::from_millis(3500));
    assert_eq!(
        jejeje.run_for("cpp"),
        Some(RunCommand {
            compile: Some(words(&["clang++", "-O2", "-o", "{out}", "{file}"])),
            run: words(&["{out}"]),
        })
    );
    assert_eq!(
        jejeje.run_for("hs"),
        Some(RunCommand {
            compile: None,
            run: words(&["runghc", "{dir}/{stem}.hs"]),
        })
    );
    // The defaults the file does not replace stay.
    assert_eq!(jejeje.run_for("py"), Jejeje::default().run_for("py"));
    // A whole number of seconds is taken too.
    let loaded = f.parse("[jejeje]\ntle = 5\n");
    assert_eq!(messages(&loaded), Vec::<String>::new());
    assert_eq!(loaded.settings.jejeje.tle(), Duration::from_secs(5));
}

#[test]
fn a_bad_entry_is_said_and_left_out() {
    let f = Fixture::new();
    for (entry, said) in [
        ("je = \"je\"", "[jejeje] je takes an absolute path"),
        ("je = \"bin/je\"", "[jejeje] je takes an absolute path"),
        ("je = 1", "takes the absolute path of je, not a number"),
        (
            "tle = 0",
            "[jejeje] tle takes a number of seconds from 0.1 to 60",
        ),
        ("tle = 61", "from 0.1 to 60"),
        ("tle = -1.0", "from 0.1 to 60"),
        ("tle = \"2\"", "from 0.1 to 60"),
        ("tle = nan", "from 0.1 to 60"),
        ("runner = \"x\"", "runner"),
        ("run = 1", "[jejeje.run] must be a table"),
    ] {
        let loaded = f.parse(&format!("[jejeje]\n{entry}\n"));
        let messages = messages(&loaded);
        assert_eq!(messages.len(), 1, "{entry}: {messages:?}");
        assert!(messages[0].contains(said), "{entry}: {}", messages[0]);
        assert_eq!(loaded.settings.jejeje, Jejeje::default(), "{entry}");
    }
}

#[test]
fn a_bad_run_table_is_said_and_the_default_stays() {
    let f = Fixture::new();
    for (table, said) in [
        (
            "[jejeje.run.cpp]\ncompile = [\"g++\"]\n",
            "[jejeje.run.cpp] needs run",
        ),
        (
            "[jejeje.run.cpp]\nrun = \"a.out\"\n",
            "takes a list of words",
        ),
        ("[jejeje.run.cpp]\nrun = []\n", "from 1 to 64 words"),
        (
            "[jejeje.run.cpp]\nrun = [1]\n",
            "words of at most 4096 bytes",
        ),
        // No shell runs a command: a word is one argument, and `je` splits `run` on spaces.
        (
            "[jejeje.run.py]\nrun = [\"python3\", \"my file.py\"]\n",
            "[jejeje.run.py] run takes words with no space",
        ),
        (
            "[jejeje.run.py]\nrun = [\"python3\", \"a\\tb\"]\n",
            "takes words with no space",
        ),
        (
            "[jejeje.run.py]\nrun = [\"sh\", \"-c\", \"x\\u0007\"]\n",
            "no control character",
        ),
        (
            "[jejeje.run.cpp]\ncompile = [\"g++\", \"-o\", \"{out}\", \"a\\u0000\"]\nrun = [\"{out}\"]\n",
            "no control character",
        ),
        // Only the four placeholders.
        (
            "[jejeje.run.py]\nrun = [\"python3\", \"{path}\"]\n",
            "takes only {file}, {dir}, {stem} and {out}",
        ),
        (
            "[jejeje.run.py]\nrun = [\"python3\", \"{file\"]\n",
            "takes only {file}, {dir}, {stem} and {out}",
        ),
        (
            "[jejeje.run.py]\nrun = [\"python3\", \"file}\"]\n",
            "takes only {file}, {dir}, {stem} and {out}",
        ),
        // The program is a name oso finds on PATH, an absolute path, or what compile made.
        (
            "[jejeje.run.py]\nrun = [\"./python3\", \"{file}\"]\n",
            "the program is a name on PATH, an absolute path or {out}",
        ),
        (
            "[jejeje.run.py]\nrun = [\"{file}\"]\n",
            "the program is a name on PATH, an absolute path or {out}",
        ),
        (
            "[jejeje.run.py]\nrun = [\"{dir}/python3\"]\n",
            "the program is a name on PATH, an absolute path or {out}",
        ),
        ("[jejeje.run.py]\nshell = true\nrun = [\"x\"]\n", "shell"),
        (
            "[jejeje.run.\"c++\"]\nrun = [\"x\"]\n",
            "an extension takes",
        ),
        ("[jejeje.run.CPP]\nrun = [\"x\"]\n", "an extension takes"),
        (
            "[jejeje.run]\ncpp = 1\n",
            "[jejeje.run.cpp] must be a table",
        ),
    ] {
        let loaded = f.parse(&format!("[jejeje]\n{table}"));
        let messages = messages(&loaded);
        assert_eq!(messages.len(), 1, "{table}: {messages:?}");
        assert!(messages[0].contains(said), "{table}: {}", messages[0]);
        let jejeje = &loaded.settings.jejeje;
        for extension in ["cpp", "py"] {
            assert_eq!(
                jejeje.run_for(extension),
                Jejeje::default().run_for(extension),
                "{table}"
            );
        }
    }
}

#[test]
fn too_many_run_tables_are_refused_whole() {
    let f = Fixture::new();
    let mut text = String::from("[jejeje.run]\n");
    for n in 0..65 {
        text.push_str(&format!("x{n} = {{ run = [\"x\"] }}\n"));
    }
    let loaded = f.parse(&text);
    let messages = messages(&loaded);
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(messages[0].contains("at most 64"), "{}", messages[0]);
    assert_eq!(loaded.settings.jejeje.run_for("x0"), None);
}

#[test]
fn a_typed_run_command_takes_what_a_table_s_run_takes() {
    use super::jejeje::typed_run;
    assert_eq!(
        typed_run("  python3   {file} -v "),
        Ok(words(&["python3", "{file}", "-v"]))
    );
    assert_eq!(typed_run("{out}"), Ok(words(&["{out}"])));
    for (typed, said) in [
        ("", "takes a list of words, the program first"),
        ("./a.out", "takes a program first"),
        (
            "sh -c {x}",
            "takes only {file}, {dir}, {stem} and {out} in braces",
        ),
        ("ruby\u{7}", "takes words with no control character"),
    ] {
        let refused = typed_run(typed).unwrap_err();
        assert!(refused.contains(said), "{typed:?}: {refused}");
    }
    let many = vec!["x"; 65].join(" ");
    assert!(typed_run(&many).is_err());
}
