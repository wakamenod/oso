//! Tests on lines in the form that Xcode writes.
//!
//! Must not depend on: Xcode, or files.

use super::*;

const LOG: &str = r"
SwiftDriver My\ App normal arm64 com.apple.xcode.tools.swift.compiler (in target 'My App' from project 'My App')
    cd /tmp/my\ app
    builtin-SwiftDriver -- /X/usr/bin/swiftc -module-name My_App -Onone @/d/My_App.SwiftFileList -Xcc -fa\=1

SwiftDriver\ Compilation\ Requirements My\ App normal arm64 (in target 'My App' from project 'My App')
    cd /tmp/my\ app
    builtin-Swift-Compilation-Requirements -- /X/usr/bin/swiftc -module-name Never

Ld /d/My\ App.debug.dylib normal (in target 'My App' from project 'My App')
    cd /tmp/my\ app
    /X/usr/bin/clang -dynamiclib -filelist /d/a\ b.LinkFileList -o /d/My\ App.debug.dylib

CodeSign /d/My\ App.app (in target 'My App' from project 'My App')
    cd /tmp/my\ app
    /X/usr/bin/clang -o /d/no-link
";

fn read(log: &str) -> Steps {
    let mut steps = Steps::default();
    for piece in log.as_bytes().chunks(11) {
        steps.take(piece);
    }
    steps
}

#[test]
fn a_build_says_its_compiles_and_links() {
    let steps = read(LOG);
    let (modules, links) = steps.all().unwrap();
    assert_eq!(modules.len(), 1);
    let app = &modules["My_App"];
    assert_eq!(
        (app.dir.as_path(), app.program.as_str()),
        (Path::new("/tmp/my app"), "swiftc")
    );
    assert_eq!(app.args[3..], ["@/d/My_App.SwiftFileList", "-Xcc", "-fa=1"]);
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].after("-o"), Some("/d/My App.debug.dylib"));
    assert_eq!(links[0].after("-filelist"), Some("/d/a b.LinkFileList"));
}

#[test]
fn a_later_build_says_a_step_anew_and_the_others_stay() {
    let mut steps = read(LOG);
    let second = LOG.replace("-Onone", "-O").replace("-dynamiclib ", "");
    let only_compile = second.split("Ld ").next().unwrap();
    steps.take(only_compile.as_bytes());
    let (modules, links) = steps.all().unwrap();
    assert!(modules["My_App"].args.contains(&"-O".into()));
    assert!(links[0].args.contains(&"-dynamiclib".into()));
    steps.take(second.as_bytes());
    let links = steps.all().unwrap().1;
    assert_eq!(links.len(), 1);
    assert!(!links[0].args.contains(&"-dynamiclib".into()));
}

#[test]
fn what_is_not_in_xcodes_form_is_no_step() {
    let none = |log: &str| {
        let steps = read(log);
        let (modules, links) = steps.all().unwrap();
        modules.is_empty() && links.is_empty()
    };
    let swift = "    builtin-SwiftDriver -- /X/swiftc -module-name A\n";
    assert!(!none(&format!("S\n    cd /p\n{swift}")));
    for log in [
        // No folder, one that is not whole, another program, no path, none in the step's own lines.
        format!("S\n{swift}"),
        format!("S\n    cd p\n{swift}"),
        format!("S\n    cd /p /q\n{swift}"),
        format!("S\n    cd /p\n\n{swift}"),
        "S\n    cd /p\n    builtin-SwiftDriver -- /bin/sh -module-name A\n".into(),
        "S\n    cd /p\n    builtin-SwiftDriver -- swiftc -module-name A\n".into(),
        "S\n    cd /p\n    builtin-SwiftDriver -- /X/swiftc -module-name A -module-name B\n".into(),
        "S\n    cd /p\n    builtin-SwiftDriver -- /X/swiftc -module-name A; rm x\n".into(),
        "Ld /o\n    cd /p\n    /X/ld -o /o\n".into(),
        "Ld /o\n    cd /p\n    /X/clang -c /o\n".into(),
    ] {
        assert!(none(&log), "{log}");
    }
}

#[test]
fn too_much_is_not_kept() {
    let step = |module: usize, size: usize| {
        let word = "x".repeat(size);
        format!(
            "S\n    cd /p\n    builtin-SwiftDriver -- /X/swiftc -module-name M{module} {word}\n"
        )
    };
    let mut steps = read(&step(0, 1000));
    // As if others had taken most of the room.
    steps.kept += MAX_KEPT - 5000;
    // The same step again and again takes no more.
    for _ in 0..20 {
        steps.take(step(1, 1000).as_bytes());
    }
    assert_eq!(steps.all().unwrap().0.len(), 2);
    for module in 2..10 {
        steps.take(step(module, 1000).as_bytes());
    }
    assert!(steps.all().is_none());
    assert!(read(&step(0, MAX_LINE)).all().is_none());
}

#[test]
fn many_short_commands_are_not_kept_for_ever() {
    let link = |to: usize| format!("Ld x\n    cd /\n    /X/clang -o /{to}\n");
    let mut steps = Steps::default();
    for to in 0..MAX_STEPS {
        steps.take(link(to).as_bytes());
    }
    // One that is there already is not one more, and is the last now.
    steps.take(link(0).as_bytes());
    let links = steps.all().unwrap().1;
    assert_eq!(links.len(), MAX_STEPS);
    assert_eq!(links[MAX_STEPS - 1].after("-o"), Some("/0"));
    steps.take(link(MAX_STEPS).as_bytes());
    assert!(steps.all().is_none());
    steps.take(link(0).as_bytes());
    assert!(steps.links.is_empty() && steps.all().is_none());

    // Nor many words of one letter.
    let many = format!(
        "Ld x\n    cd /\n    /X/clang -o /1{}\n",
        " a".repeat(MAX_LINE / 3)
    );
    assert!(read(&many).all().is_none());
}

#[test]
fn words_are_read_as_written_and_no_shell_is_played() {
    let read = |line: &str| words(line).map(|words| words.join("|"));
    assert_eq!(read(r"a  b\ c '#d e' x'y z'").unwrap(), "a|b c|#d e|xy z");
    assert_eq!(
        read(r#""a \"b\" \\" '' -D\=1"#).unwrap(),
        r#"a "b" \||-D=1"#
    );
    assert_eq!(read(r"a\$b\(c\)").unwrap(), "a$b(c)");
    assert_eq!(read("").unwrap(), "");
    for line in [
        "a;b",
        "a $b",
        "a `b`",
        "a|b",
        "a > b",
        "$(a)",
        "a*",
        "a & b",
        "'a",
        "\"a",
        "a\\",
        "\"$a\"",
        "\"\\n\"",
        "a\tb",
        "'a\u{1b}'",
    ] {
        assert_eq!(words(line), None, "{line}");
    }
}
