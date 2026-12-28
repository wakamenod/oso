//! Every command oso tells the person to run exists: each `M-x NAME` in a string literal of the
//! crates' code, and in the user guide, names a command of `crates/oso/src/commands`.
//!
//! Must not depend on: the file system or the other checks; it sees only paths and texts.
//!
//! - A command's name is the literal its `Command { name: ".." }` starts with, or the first
//!   argument of a macro or function that makes a `Command`, in the file that defines it or a
//!   module below. A constant there is read where it is defined: in the same file, else in the
//!   one place that has a constant of its name.
//! - A name put in by `format!`, `M-x {name}`, is read nowhere: a file with one is listed in
//!   [`MADE`] with the names it puts in, which must be literals there and commands.
//! - Tests are not read, nor what goes to the log. Comments are no literals.
//! - A name joined to `"M-x "` in another way is not seen.

use std::collections::BTreeSet;

use crate::lexer::{Tok, Token, skip_group, test_item_lines, tokenize_with_strings};
use crate::parallel;

/// Where the commands are.
const COMMANDS: &str = "crates/oso/src/commands/";

/// The files that put a name into `M-x {..}`, and the names. One with none looks the name up in
/// the registry, or is given it by a caller.
const MADE: &[(&str, &[&str])] = &[
    (
        "crates/oso/src/app/browser_update/install.rs",
        &["browser-update-install", "dist-update-install"],
    ),
    (
        "crates/oso/src/app/servers/importing.rs",
        &["java-reload-project", "kotlin-reload-project"],
    ),
    ("crates/oso/src/dispatch/describe/registry.rs", &[]),
    ("crates/oso/src/dispatch/extended.rs", &[]),
];

/// What stands after an `M-x`.
#[derive(Debug, PartialEq, Eq)]
enum Named {
    Name(String),
    /// A placeholder of `format!`.
    Made,
}

/// What a file gives: its commands' names, what its literals name after `M-x` with the lines,
/// and its other literals that are a listed name.
#[derive(Default)]
struct Read {
    commands: Vec<String>,
    /// The constants that name commands, each with its line.
    constants: Vec<(String, usize)>,
    /// Each constant that is a literal, with it.
    defined: Vec<(String, String)>,
    named: Vec<(usize, Named)>,
    literals: Vec<String>,
}

/// What is wrong with `files`, the crates' sources, and `guide`, the user guide's pages, each
/// given as paths and texts.
pub fn problems(files: &[(String, String)], guide: &[(String, String)]) -> Vec<String> {
    found(files, guide, MADE)
}

fn found(
    files: &[(String, String)],
    guide: &[(String, String)],
    made: &[(&str, &[&str])],
) -> Vec<String> {
    let makers = makers(files);
    let reads = parallel::map(files, |(at, src)| read(at, src, &makers, made));
    let (commands, mut problems) = commands(files, &reads);
    let mut check = |at: &str, line: usize, name: &str| {
        if !commands.contains(name) {
            problems.push(format!("{at}:{line}: M-x {name}: no command has this name"));
        }
    };
    for (at, text) in guide {
        for (line, named) in named(text) {
            if let Named::Name(name) = named {
                check(at, line + 1, &name);
            }
        }
    }
    let mut unlisted = Vec::new();
    for ((at, _), read) in files.iter().zip(&reads) {
        for (line, named) in &read.named {
            match named {
                Named::Name(name) => check(at, *line, name),
                Named::Made if made.iter().any(|(file, _)| file == at) => {}
                Named::Made => unlisted.push(format!(
                    "{at}:{line}: M-x with a name put in: list the file and its names in MADE, \
                     crates/oso/tests/architecture/command_names.rs"
                )),
            }
        }
    }
    problems.extend(unlisted);
    for (file, names) in made {
        let read = (files.iter().zip(&reads)).find(|((at, _), _)| at == file);
        let puts = |read: &Read| read.named.iter().any(|(_, named)| *named == Named::Made);
        let Some((_, read)) = read.filter(|(_, read)| puts(read)) else {
            problems.push(format!("{file} puts no name after M-x: take it off MADE"));
            continue;
        };
        for name in *names {
            if !read.literals.iter().any(|literal| literal == name) {
                problems.push(format!(
                    "{file} does not hold {name:?}: mend its row in MADE"
                ));
            } else if !commands.contains(name) {
                problems.push(format!("{file}: M-x {name}: no command has this name"));
            }
        }
    }
    problems
}

/// The names of the commands, and the constants that name one but cannot be read.
fn commands<'a>(files: &[(String, String)], reads: &'a [Read]) -> (BTreeSet<&'a str>, Vec<String>) {
    let mut names: BTreeSet<&str> = (reads.iter())
        .flat_map(|read| read.commands.iter().map(String::as_str))
        .collect();
    let mut problems = Vec::new();
    for ((at, _), read) in files.iter().zip(reads) {
        for (constant, line) in &read.constants {
            let values = |read: &'a Read| {
                (read.defined.iter())
                    .filter(|(name, _)| name == constant)
                    .map(|(_, value)| value.as_str())
                    .collect::<BTreeSet<&str>>()
            };
            let mut found = values(read);
            if found.is_empty() {
                found = reads.iter().flat_map(values).collect();
            }
            if found.len() == 1 {
                names.extend(found);
            } else {
                problems.push(format!(
                    "{at}:{line}: a command's name, {constant}, cannot be read: {} constants are \
                     called so",
                    found.len()
                ));
            }
        }
    }
    (names, problems)
}

/// Whether `at` holds code that is no test's: a crate's `src`, outside its test modules' files.
fn is_code(at: &str) -> bool {
    let mut parts = at.split('/').skip(2);
    parts.next() == Some("src")
        && !at.ends_with("tests.rs")
        && !parts.any(|part| part == "tests" || part.ends_with("_tests"))
}

/// A macro or function that makes a `Command` of its first argument, a name.
struct Maker {
    /// The path of the file that defines it, without `.rs`.
    module: String,
    name: String,
    is_macro: bool,
}

impl Maker {
    /// Whether code of the file `at` may call it.
    fn reaches(&self, at: &str) -> bool {
        at.strip_prefix(&self.module)
            .is_some_and(|rest| rest == ".rs" || rest.starts_with('/'))
    }
}

/// The makers the commands' files define.
fn makers(files: &[(String, String)]) -> Vec<Maker> {
    let mut makers = Vec::new();
    for (at, src) in files {
        if !(at.starts_with(COMMANDS) && is_code(at)) {
            continue;
        }
        let (tokens, _) = tokenize_with_strings(src);
        for (i, token) in tokens.iter().enumerate() {
            let is_macro = token.is_ident("macro_rules");
            if !is_macro && !token.is_ident("fn") {
                continue;
            }
            let named = i + if is_macro { 2 } else { 1 };
            let Some(Tok::Ident(name)) = tokens.get(named).map(|token| &token.tok) else {
                continue;
            };
            let end = skip_group(&tokens, named + 1);
            let makes = if is_macro {
                (tokens[named..end].windows(2))
                    .any(|pair| pair[0].is_ident("Command") && pair[1].is_punct('{'))
            } else {
                tokens.get(end).is_some_and(|token| token.is_punct('-'))
                    && tokens.get(end + 1).is_some_and(|token| token.is_punct('>'))
                    && (tokens.get(end + 2)).is_some_and(|token| token.is_ident("Command"))
            };
            if makes {
                makers.push(Maker {
                    module: at.trim_end_matches(".rs").to_owned(),
                    name: name.clone(),
                    is_macro,
                });
            }
        }
    }
    makers
}

/// Reads the file `at`, whose literals that `made` lists are kept.
fn read(at: &str, src: &str, makers: &[Maker], made: &[(&str, &[&str])]) -> Read {
    let mut read = Read::default();
    if !is_code(at) {
        return read;
    }
    let (tokens, texts) = tokenize_with_strings(src);
    let tests = test_item_lines(&tokens);
    let makers: Vec<&Maker> = (makers.iter()).filter(|maker| maker.reaches(at)).collect();
    let in_a_test = |line: usize| (tests.iter()).any(|(from, to)| (*from..=*to).contains(&line));
    for (i, token) in tokens.iter().enumerate() {
        if at.starts_with(COMMANDS)
            && names_a_command(&tokens[..i], &makers)
            && !in_a_test(token.line)
            && let Some(constant) = constant(&tokens[i..])
        {
            read.constants.push((constant.to_owned(), token.line));
        }
    }
    for text in texts {
        let in_test = in_a_test(text.line);
        let before = &tokens[..text.at];
        if in_test || is_logged(before) {
            continue;
        }
        let found = named(&text.written);
        read.named.extend(
            found
                .into_iter()
                .map(|(down, named)| (text.line + down, named)),
        );
        if let Some(constant) = defined(before) {
            let value = text.written.clone();
            read.defined.push((constant.to_owned(), value));
        }
        if at.starts_with(COMMANDS) && names_a_command(before, &makers) {
            read.commands.push(text.written.clone());
        }
        if made
            .iter()
            .any(|(_, names)| names.contains(&text.written.as_str()))
        {
            read.literals.push(text.written);
        }
    }
    read
}

/// The constant a path at the start of `tokens` ends with, if it is one.
fn constant(tokens: &[Token]) -> Option<&str> {
    let mut path = tokens;
    while let [_, sep, rest @ ..] = path
        && sep.tok == Tok::PathSep
    {
        path = rest;
    }
    match &path.first()?.tok {
        Tok::Ident(name) if name.starts_with(|c: char| c.is_ascii_uppercase()) => Some(name),
        _ => None,
    }
}

/// The constant whose value a literal after `before` is: `const NAME: &str =`.
fn defined(before: &[Token]) -> Option<&str> {
    match before {
        [.., constant, name, colon, and, text, equals]
            if constant.is_ident("const")
                && colon.is_punct(':')
                && and.is_punct('&')
                && text.is_ident("str")
                && equals.is_punct('=') =>
        {
            match &name.tok {
                Tok::Ident(name) => Some(name),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Whether what comes after `before`, a literal or a constant, is a command's name.
fn names_a_command(before: &[Token], makers: &[&Maker]) -> bool {
    match before {
        [.., command, open, name, colon]
            if command.is_ident("Command") && open.is_punct('{') && colon.is_punct(':') =>
        {
            name.is_ident("name")
        }
        [.., called, bang, open] if bang.is_punct('!') && open.is_punct('(') => {
            (makers.iter()).any(|maker| maker.is_macro && called.is_ident(&maker.name))
        }
        [.., called, open] if open.is_punct('(') => {
            (makers.iter()).any(|maker| !maker.is_macro && called.is_ident(&maker.name))
        }
        _ => false,
    }
}

/// Whether a literal after `before` is what a `log::error!` or the like says.
fn is_logged(before: &[Token]) -> bool {
    matches!(before, [.., log, sep, _, bang, open]
        if log.is_ident("log") && sep.tok == Tok::PathSep && bang.is_punct('!') && open.is_punct('('))
}

/// What `text` names after each `M-x`, with how many lines down. The name may be on the next
/// line, after a `\` too. `C-M-x` is another key, and a quote or a capital after `M-x` no name.
fn named(text: &str) -> Vec<(usize, Named)> {
    const KEY: &str = "M-x";
    let mut found = Vec::new();
    for (at, _) in text.match_indices(KEY) {
        let rest = &text[at + KEY.len()..];
        let name = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '\\');
        if text[..at].ends_with('-') || name.len() == rest.len() {
            continue;
        }
        let end = name
            .find(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'))
            .unwrap_or(name.len());
        let named = match &name[..end] {
            "" if name.starts_with('{') => Named::Made,
            "" => continue,
            name => Named::Name(name.to_owned()),
        };
        let down = text[..text.len() - name.len()].matches('\n').count();
        found.push((down, named));
    }
    found
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{found, makers, read};
    use crate::workspace::Workspace;

    /// A table with each way a command is made.
    const TABLE: &str = r#"
        macro_rules! person { ($name:literal, $doc:literal) => { Command { name: $name, doc: $doc } }; }
        const fn row(name: &'static str, doc: &'static str) -> Command { Command { name, doc } }
        const COMMANDS: &[Command] = &[
            Command { name: "trust-project", doc: "Trust it." },
            person!("git-status", "Show it."),
            row("java-reload-project", "Import it."),
        ];
        const KEYS: &[(&str, &str)] = &[("D", "delete-file")];
        fn other() { say("project-trust"); let menu = Menu { name: "delete-file" }; }
        #[cfg(test)]
        mod tests { const C: Command = Command { name: "delete-file", doc: "A test's." }; }
    "#;

    fn files(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(at, src)| ((*at).to_owned(), (*src).to_owned()))
            .collect()
    }

    /// The table, and `src` in a file of the app.
    fn with(src: &str) -> Vec<(String, String)> {
        files(&[
            ("crates/oso/src/commands/all.rs", TABLE),
            ("crates/oso/src/app/said.rs", src),
        ])
    }

    /// The names of the commands `files` define, and what cannot be read.
    fn commands(files: &[(String, String)]) -> (BTreeSet<String>, Vec<String>) {
        let makers = makers(files);
        let reads: Vec<_> = (files.iter())
            .map(|(at, src)| read(at, src, &makers, &[]))
            .collect();
        let (names, problems) = super::commands(files, &reads);
        (names.into_iter().map(str::to_owned).collect(), problems)
    }

    #[test]
    fn a_command_s_name_is_read_from_each_way_it_is_made() {
        let mut list = with("const NOT_HERE: Command = Command { name: \"elsewhere\" };");
        // A module below may call what its parent defines; another file's `row` is its own.
        list.extend(files(&[
            ("crates/oso/src/commands/all/more.rs", "row(\"below\", D)"),
            ("crates/oso/src/commands/alls.rs", "row(\"beside\", D)"),
        ]));
        let names: Vec<_> = commands(&list).0.into_iter().collect();
        assert_eq!(
            names,
            [
                "below",
                "git-status",
                "java-reload-project",
                "trust-project"
            ]
        );
    }

    #[test]
    fn a_constant_s_command_is_read_where_the_constant_is_defined() {
        let table = "pub const HERE: &str = \"here\";\n\
                     const A: Command = Command { name: HERE, doc: D };\n\
                     const B: Command = Command { name: other::THERE, doc: D };\n\
                     const C: Command = Command { name: TWICE, doc: D };\n";
        let (names, problems) = commands(&files(&[
            ("crates/oso/src/commands/all.rs", table),
            (
                "crates/oso-core/src/other.rs",
                "pub const THERE: &'static str = \"there\"; const HERE: &str = \"not-here\"; \
                 const TWICE: &str = \"one\";",
            ),
            ("crates/oso/src/app/said.rs", "const TWICE: &str = \"two\";"),
        ]));
        assert_eq!(names.into_iter().collect::<Vec<_>>(), ["here", "there"]);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(
            problems[0].starts_with("crates/oso/src/commands/all.rs:4: a command's name, TWICE,"),
            "{problems:?}"
        );
    }

    #[test]
    fn a_name_no_command_has_is_told_with_its_file_and_line() {
        let src = "const NEW: &str = \"A new file: M-x delete-file removes it\";\n\
                   const NOT: &str = \"Not trusted (M-x project-trust, then g)\";\n\
                   const LONG: &str = \"Not trusted: M-x \\\n    project-trust\";\n\
                   const RIGHT: &str = r#\"M-x trust-project, \"M-x git-status\"\"#;\n";
        assert_eq!(
            found(&with(src), &[], &[]),
            [
                "crates/oso/src/app/said.rs:1: M-x delete-file: no command has this name",
                "crates/oso/src/app/said.rs:2: M-x project-trust: no command has this name",
                "crates/oso/src/app/said.rs:4: M-x project-trust: no command has this name",
            ]
        );
    }

    #[test]
    fn what_is_no_message_or_names_nothing_passes() {
        let src = "// M-x delete-file\n\
                   const PROMPT: &str = \"M-x \";\n\
                   const KEYS: &str = \"M-x RET, `M-x` runs one, C-M-x evaluates\";\n\
                   fn a() { log::error!(\"M-x gave no name\"); }\n\
                   #[cfg(test)]\nmod tests { const T: &str = \"M-x trust-extension\"; }\n";
        assert_eq!(found(&with(src), &[], &[]), Vec::<String>::new());
        let mut tests = with("");
        tests.extend(files(&[
            ("crates/oso/src/app/said_tests.rs", "\"M-x no-such\""),
            ("crates/oso/src/app/said/tests/a.rs", "\"M-x no-such\""),
            ("crates/oso/tests/e2e/a.rs", "\"M-x no-such\""),
        ]));
        assert_eq!(found(&tests, &[], &[]), Vec::<String>::new());
    }

    #[test]
    fn a_file_that_puts_a_name_in_is_listed_with_its_names() {
        const AT: &str = "crates/oso/src/app/said.rs";
        let src = "let command = \"java-reload-project\";\nformat!(\"M-x {command} imports\")";
        let list = with(src);
        let unlisted = found(&list, &[], &[]);
        assert_eq!(unlisted.len(), 1, "{unlisted:?}");
        assert!(
            unlisted[0].starts_with(&format!("{AT}:2: ")),
            "{unlisted:?}"
        );
        assert_eq!(
            found(&list, &[], &[(AT, &["java-reload-project"])]),
            Vec::<String>::new()
        );
        // A name the file no longer holds, and one that is no command.
        let gone = found(&list, &[], &[(AT, &["git-status"])]);
        assert_eq!(gone.len(), 1, "{gone:?}");
        let list = with(&src.replace("java-", "kotlin-"));
        assert_eq!(
            found(&list, &[], &[(AT, &["kotlin-reload-project"])]),
            [format!(
                "{AT}: M-x kotlin-reload-project: no command has this name"
            )]
        );
        // A row whose file puts none in.
        assert_eq!(found(&with(""), &[], &[(AT, &[])]).len(), 1);
    }

    #[test]
    fn the_guide_is_read_over_its_lines_ends() {
        let guide = files(&[(
            "docs/user/a.md",
            "Run `M-x git-status`, or `M-x\ndelete-file` there.\n`M-x` runs any.\n",
        )]);
        assert_eq!(
            found(&with(""), &guide, &[]),
            ["docs/user/a.md:2: M-x delete-file: no command has this name"]
        );
    }

    /// A scan that took any literal for a command's name would find no name wrong.
    #[test]
    fn the_workspace_s_commands_are_found() {
        let files = Workspace::current().rust_sources();
        let (names, unread) = commands(&files);
        assert_eq!(unread, Vec::<String>::new());
        assert!(names.len() >= 1000, "too few commands: {}", names.len());
        assert!(names.iter().all(|name| !name.contains(' ')));
        assert!(!names.contains("delete-file") && !names.contains("project-trust"));
    }
}
