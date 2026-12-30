//! What Java's and Kotlin's tools call the tests of a file (ADR 0361, step 7d): the class, with its package,
//! and the test.
//!
//! Must not depend on: the editor, the disk, or one of the tools; these are rules over text.
//!
//! - The package is what the file declares, as Kotlin leaves a part of it out of the path.
//! - A file whose declaration is not understood has none that is known, and is not taken as one in no package:
//!   its tests would be asked for by a name that is no test's.

use std::path::Path;

use oso_core::editor::NamedTest;

/// Whether `file` is one of Java's or Kotlin's. A script of Kotlin's, `.kts`, is none that has tests.
pub(super) fn is_jvm(file: &Path) -> bool {
    file.extension()
        .is_some_and(|end| end == "java" || end == "kt")
}

/// Whether `name` can be one of Java's: letters, digits, `_` and `$`.
pub(super) fn is_name(name: &str) -> bool {
    let word = |c: char| c == '_' || c == '$' || c.is_alphanumeric();
    !name.is_empty() && !name.starts_with(char::is_numeric) && name.chars().all(word)
}

/// The package that the file `text` declares, empty with none; `None` where that is not clear.
pub(super) fn package_of(text: &str) -> Option<String> {
    let line_after = |rest: &str| rest.find('\n').map_or(rest.len(), |at| at + 1);
    let mut rest = text.strip_prefix('\u{feff}').unwrap_or(text);
    loop {
        rest = rest.trim_start();
        if let Some(comment) = rest.strip_prefix("/*") {
            rest = comment.split_once("*/")?.1;
        } else if rest.starts_with("//") {
            rest = &rest[line_after(rest)..];
        } else if rest.starts_with("@file:") {
            rest = &rest[annotation(rest)?..];
        } else {
            break;
        }
    }
    let declared = rest
        .strip_prefix("package")
        .filter(|declared| declared.starts_with(char::is_whitespace));
    let Some(declared) = declared else {
        let later = |line: &str| line.trim_start().starts_with("package ");
        return (!rest.lines().any(later)).then(String::new);
    };
    let end = declared.find([';', '\n', '/']).unwrap_or(declared.len());
    let package = declared[..end].trim();
    package.split('.').all(is_name).then(|| package.to_owned())
}

/// Where the annotation that `text` begins with ends: with its line, or the one that closes its brackets. `None`
/// if none does, as where a string in it holds one.
fn annotation(text: &str) -> Option<usize> {
    let mut open = 0_usize;
    for (at, sign) in text.char_indices() {
        match sign {
            '(' | '[' => open += 1,
            ')' | ']' => open = open.saturating_sub(1),
            '\n' if open == 0 => return Some(at + 1),
            _ => {}
        }
    }
    (open == 0).then_some(text.len())
}

/// The class of `test`, in `package`, by its name as the tools have it: `p.OneTest$Inner`. `None` for one with
/// a name in backquotes that Java could not have.
pub(super) fn class_of(package: &str, test: &NamedTest) -> Option<String> {
    let named = !test.modules.is_empty() && test.modules.iter().all(|name| is_name(name));
    named.then(|| in_package(package, &test.modules.join("$")))
}

/// The classes that `tests` are in, each once, without those around which there is another: that one has their
/// tests too.
pub(super) fn classes_of(package: &str, tests: &[NamedTest]) -> Option<Vec<String>> {
    let mut classes: Vec<String> = Vec::new();
    for test in tests {
        let outer = test.modules.first().filter(|name| is_name(name))?;
        let class = in_package(package, outer);
        if !classes.contains(&class) {
            classes.push(class);
        }
    }
    Some(classes)
}

fn in_package(package: &str, class: &str) -> String {
    match package {
        "" => class.to_owned(),
        _ => format!("{package}.{class}"),
    }
}

#[cfg(test)]
mod tests;
