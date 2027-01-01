//! The names that a project's own files give to what can be run (ADR 0361): a justfile's recipes, a
//! makefile's targets and the scripts of `package.json`. Each is read from the file's text alone.
//!
//! Must not depend on: the editor, files or processes. No tool is asked, and nothing is run.
//!
//! - A file is untrusted: a name is one of [`is_name`]'s few characters, so that it is never an
//!   option or a variable of the tool it is given to, and at most [`MAX_NAMES`] are read.
//! - A file over [`MAX_BYTES`], or one that is not UTF-8, gives none.
//! - What the rules are not sure of is left out, as a target that a condition surrounds.
//! - Files that one of them includes are not read.
//! - What stands at a cursor is found by the same reading, so that a key runs only what the list has.

use std::collections::HashSet;
use std::ops::Range;

use serde_json::Value;

/// The most bytes of a file that is read.
pub(super) const MAX_BYTES: usize = 1024 * 1024;
/// The most names read from a file.
const MAX_NAMES: usize = 200;
/// The most bytes of a name.
const MAX_NAME: usize = 100;

/// What a file is read as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reads {
    Justfile,
    Makefile,
    PackageJson,
}

/// The names in `bytes`, all of a file, that run on `system`, one of `std::env::consts::OS`: in their
/// order there, but a `package.json`'s by name, as the JSON reader keeps no order.
pub(super) fn names(reads: Reads, bytes: &[u8], system: &str) -> Vec<String> {
    if bytes.len() > MAX_BYTES {
        return Vec::new();
    }
    let Ok(text) = std::str::from_utf8(bytes) else {
        return Vec::new();
    };
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    match reads {
        Reads::Justfile => listed(recipes(text, system)),
        Reads::Makefile => listed(targets(text)),
        Reads::PackageJson => scripts(text),
    }
}

/// A recipe or a rule of a file.
#[derive(Debug, PartialEq, Eq)]
struct Part {
    /// Its bytes, from the comments and attributes right above it to the end of its last command.
    range: Range<usize>,
    /// Its names, with the bytes of each that stands on its first line; or why it is not listed.
    names: Result<Vec<(String, Range<usize>)>, Unlisted>,
}

/// Why a recipe is not among those that can be run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Unlisted {
    /// It needs an argument.
    Argument,
    Private,
    /// It is for other systems.
    System,
    /// Its name is not one that is given to a tool.
    Name,
}

/// The names of `parts` that are listed.
fn listed(parts: Vec<Part>) -> Vec<String> {
    let names = parts.into_iter().filter_map(|part| part.names.ok());
    kept(names.flatten().map(|(name, _)| name))
}

/// The recipe or the target at `cursor`, an offset in `text`, the whole of a justfile or a makefile: the one
/// that it is in, or whose comments it is on. `None` where it is in none, as between two.
pub(super) fn at(
    reads: Reads,
    text: &str,
    cursor: usize,
    system: &str,
) -> Option<Result<String, Unlisted>> {
    if text.len() > MAX_BYTES {
        return None;
    }
    let parts = match reads {
        Reads::Justfile => recipes(text, system),
        Reads::Makefile => targets(text),
        Reads::PackageJson => return None,
    };
    // The end of a file whose last line has no end is on that line.
    let last = cursor == text.len() && !text.ends_with('\n');
    let part = (parts.into_iter())
        .find(|part| part.range.contains(&cursor) || (last && part.range.end == cursor))?;
    let names = match part.names {
        Ok(names) => names,
        Err(why) => return Some(Err(why)),
    };
    let on = (names.iter()).position(|(_, range)| range.start <= cursor && cursor <= range.end);
    let (name, _) = names.into_iter().nth(on.unwrap_or(0))?;
    Some(if is_name(&name) {
        Ok(name)
    } else {
        Err(Unlisted::Name)
    })
}

/// Whether `name` may be given to a tool: letters, digits and `_ - . : / @`, not starting with `-`.
pub(super) fn is_name(name: &str) -> bool {
    let known = |c: char| c.is_ascii_alphanumeric() || "_-.:/@".contains(c);
    !name.is_empty() && name.len() <= MAX_NAME && !name.starts_with('-') && name.chars().all(known)
}

/// The names of `all` that may be given to a tool, each once, in their order.
fn kept(all: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = HashSet::new();
    (all.into_iter())
        .filter(|name| is_name(name) && seen.insert(name.clone()))
        .take(MAX_NAMES)
        .collect()
}

/// The scripts of a `package.json`.
fn scripts(text: &str) -> Vec<String> {
    let read: Option<Value> = serde_json::from_str(text).ok();
    let scripts = read
        .as_ref()
        .and_then(|all| all.get("scripts")?.as_object());
    let mut names: Vec<String> = (scripts.into_iter().flatten())
        .filter(|(_, command)| command.is_string())
        .map(|(name, _)| name.clone())
        .collect();
    // So whichever way the reader is built: a dependency can make it keep the order.
    names.sort();
    kept(names)
}

/// The rules whose targets a makefile names itself: no pattern, no name made of a variable, none within a
/// condition, and none that starts with `.`, as `.PHONY` does.
fn targets(text: &str) -> Vec<Part> {
    let mut parts: Vec<Part> = Vec::new();
    // Another mark than a tab starts the commands of its rules.
    if text.contains(".RECIPEPREFIX") {
        return parts;
    }
    let mut defines = 0_usize;
    let mut conditions = 0_usize;
    // Whether commands here are the last part's, and where the comments right above began.
    let mut within = false;
    let mut above = None;
    for (line, range) in joined(text) {
        let first = line.split_whitespace().next().unwrap_or_default();
        match first {
            // The text of a variable, which may look like a rule.
            "define" => defines += 1,
            "endef" => defines = defines.saturating_sub(1),
            "override" if line.split_whitespace().nth(1) == Some("define") => defines += 1,
            "ifeq" | "ifneq" | "ifdef" | "ifndef" if defines == 0 => conditions += 1,
            "endif" if defines == 0 => conditions = conditions.saturating_sub(1),
            _ => {}
        }
        // A rule's command.
        if line.starts_with('\t') {
            above = None;
            if let Some(part) = parts.last_mut().filter(|_| within) {
                part.range.end = range.end;
            }
            continue;
        }
        if line.starts_with('#') {
            above.get_or_insert(range.start);
            continue;
        }
        let above = above.take().unwrap_or(range.start);
        // A blank line and a condition may stand among a rule's commands.
        let among = ["", "ifeq", "ifneq", "ifdef", "ifndef", "else", "endif"];
        within &= defines == 0 && among.contains(&first);
        if defines + conditions > 0 {
            continue;
        }
        if let Some(names) = rule(&line, first) {
            within = true;
            let at = |(name, from): (String, usize)| {
                let from = range.start + from;
                let to = from + name.len();
                (name, from..to)
            };
            parts.push(Part {
                range: above..range.end,
                names: Ok(names.into_iter().map(at).collect()),
            });
        }
    }
    parts
}

/// The targets of the rule that `line` is, whose first word is `first`, each with where it stands there.
/// `None` if it is no rule or names none itself.
fn rule(line: &str, first: &str) -> Option<Vec<(String, usize)>> {
    let rule = line.split('#').next().unwrap_or_default();
    let (before, after) = rule.split_once(':')?;
    // `A = b:c` and `A := b` set variables, and `all: A = b` sets one for a target.
    let sets = after.split(';').next().unwrap_or_default().contains('=');
    if before.contains(['=', '$', '%', '(']) || sets || DIRECTIVES.contains(&first) {
        return None;
    }
    let before = before.trim_end().trim_end_matches('&');
    let mut names = Vec::new();
    let mut from = 0;
    for word in before.split(char::is_whitespace) {
        if !(word.is_empty() || word.starts_with('.')) {
            names.push((word.to_owned(), from));
        }
        // The blank that ended it may be more than a byte.
        from += word.len();
        from += before[from..].chars().next().map_or(0, char::len_utf8);
    }
    (!names.is_empty()).then_some(names)
}

/// The words that start a line of a makefile that is no rule, whatever else it holds.
const DIRECTIVES: &[&str] = &[
    "endef", "endif", "export", "include", "-include", "override", "private", "sinclude",
    "undefine", "unexport", "vpath",
];

/// The lines of `text`, those that end in `\` joined with the next, each with its bytes there. A line is as
/// long as its bytes up to the first `\`.
fn joined(text: &str) -> impl Iterator<Item = (String, Range<usize>)> {
    let mut lines = text.split_inclusive('\n');
    let mut at = 0;
    std::iter::from_fn(move || {
        let start = at;
        let mut next = || {
            let line = lines.next()?;
            at += line.len();
            let line = line.strip_suffix('\n').unwrap_or(line);
            Some(line.strip_suffix('\r').unwrap_or(line))
        };
        let mut line = next()?.to_owned();
        while line.ends_with('\\') {
            line.pop();
            line.push(' ');
            line.push_str(next().unwrap_or_default());
        }
        Some((line, start..at))
    })
}

/// The recipes of a justfile. Those that run with no argument are listed: not those with a parameter that
/// needs one, the private ones, and those of other systems than `system`, one of `std::env::consts::OS`.
fn recipes(text: &str, system: &str) -> Vec<Part> {
    let mut parts: Vec<Part> = Vec::new();
    let mut left = text;
    // Whether an attribute above hides the next recipe.
    let mut hidden = false;
    // The systems that attributes above name, and whether one is this.
    let mut systems: Option<bool> = None;
    // Whether indented lines here are the last part's, and where the comments and attributes right above began.
    let mut within = false;
    let mut above = None;
    while !left.is_empty() {
        let start = text.len() - left.len();
        // A recipe's lines are indented.
        if left.starts_with([' ', '\t', '\n', '\r', '#']) {
            let (line, rest) = left.split_once('\n').unwrap_or((left, ""));
            left = rest;
            if line.starts_with('#') {
                above.get_or_insert(start);
                within = false;
            } else {
                above = None;
                if let Some(part) = parts
                    .last_mut()
                    .filter(|_| within && !line.trim().is_empty())
                {
                    part.range.end = text.len() - left.len();
                }
            }
            continue;
        }
        let (words, rest) = statement(left);
        left = rest;
        if words.first().is_some_and(|word| word == "[") {
            above.get_or_insert(start);
            within = false;
            for word in &words {
                hidden |= word == "private";
                if let Some(this) = is_system(word, system) {
                    systems = Some(systems.unwrap_or(false) || this);
                }
            }
            continue;
        }
        let from = above.take().unwrap_or(start);
        let elsewhere = systems.take() == Some(false);
        let hidden = std::mem::take(&mut hidden);
        let found = recipe(&words);
        within = found.is_some();
        let Some((name, alone)) = found else {
            continue;
        };
        let names = if hidden || name.starts_with('_') {
            Err(Unlisted::Private)
        } else if elsewhere {
            Err(Unlisted::System)
        } else if alone {
            // A recipe has one name, wherever the cursor is.
            Ok(vec![(name.to_owned(), start..start)])
        } else {
            Err(Unlisted::Argument)
        };
        parts.push(Part {
            range: from..text.len() - left.len(),
            names,
        });
    }
    parts
}

/// Whether the attribute `word` names the system `system`, or `None` for one that names none.
fn is_system(word: &str, system: &str) -> Option<bool> {
    match word {
        "unix" => Some(system != "windows"),
        "linux" | "macos" | "windows" | "openbsd" | "freebsd" | "netbsd" | "dragonfly"
        | "android" => Some(word == system),
        _ => None,
    }
}

/// The recipe that `words` begin, if they do, and whether it runs with no argument.
fn recipe(words: &[String]) -> Option<(&str, bool)> {
    let words = match words {
        [quiet, rest @ ..] if quiet == "@" => rest,
        words => words,
    };
    let (name, rest) = words.split_first()?;
    let end = rest.iter().position(|word| word == ":" || word == ":=")?;
    if rest[end] == ":=" || !name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
        return None;
    }
    let mut parameters = rest[..end].iter().map(String::as_str).peekable();
    let mut depth = 0_usize;
    let mut any = false;
    while let Some(word) = parameters.next() {
        match word {
            "(" => depth += 1,
            ")" => depth = depth.saturating_sub(1),
            _ if depth > 0 => {}
            "*" => any = true,
            "$" => {}
            // One or more: it needs an argument unless it has a default.
            "+" => any = false,
            _ if parameters.peek() == Some(&"=") => {
                parameters.next();
                // The default is one value, or one in parentheses, whose words are passed over.
                match parameters.next() {
                    Some("(") => depth += 1,
                    Some(_) => {}
                    None => return Some((name, false)),
                }
                any = false;
            }
            _ if std::mem::take(&mut any) => {}
            _ => return Some((name, false)),
        }
    }
    Some((name, true))
}

/// The words of the statement that `text` starts with, up to the end of its line, and what follows
/// it. A string is one word and may go over lines, as a line that ends in `\` does.
fn statement(text: &str) -> (Vec<String>, &str) {
    let mut words = Vec::new();
    let mut left = text;
    while let Some(c) = left.chars().next() {
        let length = match c {
            '\n' => return (words, &left[1..]),
            '#' => {
                left = &left[left.find('\n').unwrap_or(left.len())..];
                continue;
            }
            '\\' if left[1..].starts_with(['\n', '\r']) => {
                left = left.split_once('\n').map_or("", |(_, rest)| rest);
                continue;
            }
            _ if c.is_whitespace() => {
                left = &left[c.len_utf8()..];
                continue;
            }
            '\'' | '"' | '`' => string(left, c),
            ':' if left.starts_with(":=") => 2,
            _ if is_word(c) => left.find(|c| !is_word(c)).unwrap_or(left.len()),
            _ => c.len_utf8(),
        };
        words.push(left[..length].to_owned());
        left = &left[length..];
    }
    (words, left)
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '-'
}

/// The length of the string that `text` starts with, whose mark is `quote`, once or three times.
fn string(text: &str, quote: char) -> usize {
    let three = String::from(quote).repeat(3);
    let mark = if text.starts_with(&three) {
        &three[..]
    } else {
        &three[..1]
    };
    let mut at = mark.len();
    while at < text.len() {
        let rest = &text[at..];
        if rest.starts_with(mark) {
            return at + mark.len();
        }
        let mut next = rest.chars();
        // Only a string in double quotes has escapes.
        if next.next() == Some('\\') && quote == '"' {
            next.next();
        }
        at = text.len() - next.as_str().len();
    }
    text.len()
}

#[cfg(test)]
mod tests;
