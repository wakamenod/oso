//! The changed copy of a Swift file, from which its previews are drawn (ADR 0360, step 6).
//!
//! Must not depend on: the editor, processes or the file system: it is given the text and where the
//! grammar found the previews.
//!
//! - Each `#Preview` becomes a function where it stood, on the same lines, so that an error keeps its
//!   line and one inside `#if` is only there where the person's own is.
//! - What is not surely read stays as the person wrote it, with why it has no function: no picture
//!   rather than a guessed one.

use std::ops::Range;

/// oso's drawing program, which looks a preview's function up by its name.
pub(super) const PROGRAM: &str = include_str!("draw.swift");

/// The name of a preview's function in the built code, before its file's tag and its number.
pub(super) const FUNCTION: &str = "oso_preview_";

/// How deep strings may stand in the interpolations of others, so that no file can use up the stack.
const MAX_NESTED: usize = 64;

const UNREAD: &str = "oso cannot read this #Preview's arguments or its closure.";
const ARGUMENTS: &str = "oso does not draw previews with `arguments:` yet.";
const TRAITS: &str = "oso does not draw previews with this trait yet.";
const LATE: &str = "oso draws a preview only if its @Previewable lines come first.";
const AVAILABLE: &str = "oso does not draw a PreviewProvider with attributes yet.";
/// Traits that change only the device or the room, which oso chooses itself.
const LAYOUTS: [&str; 7] = [
    "defaultLayout",
    "sizeThatFitsLayout",
    "portrait",
    "portraitUpsideDown",
    "landscapeLeft",
    "landscapeRight",
    "landscape",
];

/// A preview that stands directly in the file.
pub(super) struct Preview<'a> {
    /// All of it, without the attributes before it.
    pub(super) range: Range<usize>,
    /// The type, of a `PreviewProvider`.
    pub(super) provider: Option<&'a str>,
}

/// The function of the preview `number` of the file with this `tag`.
pub(super) fn function_name(tag: &str, number: usize) -> String {
    format!("{FUNCTION}{tag}_{number}")
}

/// `text` with a function for each of `previews`, which come in its order, and for each of them why
/// it has none. An app holds those of all its files, which `tag`, letters and digits, tells apart.
pub(super) fn drawn(
    text: &str,
    tag: &str,
    previews: &[Preview<'_>],
) -> (String, Vec<Result<(), &'static str>>) {
    let mut out = String::with_capacity(text.len() + 256 * previews.len());
    let mut told = Vec::with_capacity(previews.len());
    let mut at = 0;
    for (number, preview) in previews.iter().enumerate() {
        let symbol = function_name(tag, number);
        let written = match preview.provider {
            Some(name) => of_provider(text, preview.range.start, name, &symbol)
                .map(|function| format!("{}; {function}", &text[preview.range.clone()])),
            None => of_macro(&text[preview.range.clone()], &symbol),
        };
        out.push_str(&text[at..preview.range.start]);
        at = preview.range.end;
        match written {
            Ok(written) => {
                out.push_str(&written);
                told.push(Ok(()));
            }
            Err(why) => {
                out.push_str(&text[preview.range.clone()]);
                told.push(Err(why));
            }
        }
    }
    out.push_str(&text[at..]);
    (out, told)
}

/// `text` with the `#Preview`s at `ranges` taken out, their lines kept: for the project's other
/// files, whose macros the compiler then does not expand again.
pub(super) fn blanked(text: &str, ranges: &[Range<usize>]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for range in ranges {
        out.push_str(&text[at..range.start]);
        out.push_str(&lines_of(&text[range.clone()]));
        at = range.end;
    }
    out.push_str(&text[at..]);
    out
}

fn lines_of(text: &str) -> String {
    "\n".repeat(text.bytes().filter(|byte| *byte == b'\n').count())
}

fn function(name: &str, before: &str, view: &str) -> String {
    // On the main actor as a whole: in Swift 6 `out` may not be handed over to it.
    format!(
        "@MainActor @_cdecl(\"{name}\") public func {name}(_ out: UnsafeMutableRawPointer) \
         {{ {before}out.assumingMemoryBound(to: AnyView?.self).pointee = AnyView({view}) }}"
    )
}

fn of_provider(text: &str, start: usize, name: &str, symbol: &str) -> Result<String, &'static str> {
    // `@available(…)` holds for its type alone, and the function would need it too.
    let before = text[..start].trim_end();
    let line = before.rsplit('\n').next().unwrap_or_default().trim_start();
    if line.starts_with('@') {
        return Err(AVAILABLE);
    }
    Ok(function(symbol, "", &format!("{name}.previews")))
}

fn of_macro(text: &str, symbol: &str) -> Result<String, &'static str> {
    let head = text.strip_prefix("#Preview").ok_or(UNREAD)?;
    let mut at = text.len() - head.len();
    at = gap(text, at);
    let mut frame = String::new();
    if text[at..].starts_with('(') {
        let end = balanced(text, at).ok_or(UNREAD)?;
        frame = layout(&text[at + 1..end - 1])?;
        at = gap(text, end);
    }
    if !text[at..].starts_with('{') || balanced(text, at) != Some(text.len()) {
        return Err(UNREAD);
    }
    let body = &text[at + 1..text.len() - 1];
    let (properties, rest) = body.split_at(previewables(body)?);
    let properties = properties.replace("@Previewable", "");
    // The struct is inside the function, so that an `@available` before both holds for all of it.
    let view = format!(
        "{}struct __OsoPreview: View {{{properties}{}var body: some View {{{rest}}} }}; ",
        lines_of(&text[..at]),
        if properties.trim().is_empty() {
            ""
        } else {
            "; "
        },
    );
    Ok(function(symbol, &view, &format!("__OsoPreview(){frame}")))
}

/// The view modifier for a `#Preview`'s arguments, if oso knows them all.
fn layout(arguments: &str) -> Result<String, &'static str> {
    let mut label = None;
    let mut frame = String::new();
    for argument in split(arguments).ok_or(UNREAD)? {
        let argument = &argument[gap(argument, 0)..];
        let word = word_at(argument, 0);
        let mut value = argument;
        if !word.is_empty() && argument[word.len()..].trim_start().starts_with(':') {
            label = Some(word);
            value = argument[word.len()..].trim_start()[1..].trim_start();
        }
        match label {
            // The name, or the end of a list with a comma at its end.
            None => {}
            Some("arguments") => return Err(ARGUMENTS),
            Some("traits") if value.is_empty() => {}
            Some("traits") => {
                let value = value.strip_prefix('.').ok_or(TRAITS)?;
                let name = word_at(value, 0);
                let rest = value[name.len()..].trim();
                if name == "fixedLayout" && rest.starts_with('(') {
                    frame = format!(".frame{rest}");
                } else if !rest.is_empty() || !LAYOUTS.contains(&name) {
                    return Err(TRAITS);
                }
            }
            Some(_) => return Err(UNREAD),
        }
    }
    Ok(frame)
}

/// The length of `body`'s first lines that declare `@Previewable`s, which become properties.
fn previewables(body: &str) -> Result<usize, &'static str> {
    const WORD: &str = "@Previewable";
    let mut end = 0;
    loop {
        let at = gap(body, end);
        if !body[at..].starts_with(WORD) {
            break;
        }
        end = declaration(body, at + WORD.len()).ok_or(UNREAD)?;
    }
    // One further down is the macro's too.
    let mut at = end;
    while at < body.len() {
        if body[at..].starts_with(WORD) {
            return Err(LATE);
        }
        at = token(body, at).ok_or(UNREAD)?;
    }
    Ok(end)
}

/// The end of the declaration at `at`: its line's, unless the line cannot end there.
fn declaration(text: &str, mut at: usize) -> Option<usize> {
    let mut named = false;
    let mut last = 0;
    while at < text.len() {
        let byte = text.as_bytes()[at];
        match byte {
            b';' => return Some(at + 1),
            b'\n' if named && !b"=,.:+-*/&|?<([{".contains(&last) => {
                let after = gap(text, at);
                let next = text[after..].bytes().next();
                if !next.is_some_and(|next| b".=?:,{+-*/&|".contains(&next)) {
                    return Some(at);
                }
                // It goes on there. What was passed is not walked again.
                at = after;
                continue;
            }
            _ => {}
        }
        let word = word_at(text, at);
        if !word.is_empty() {
            named |= word == "var";
            last = b'a';
            at += word.len();
            continue;
        }
        let comment = text[at..].starts_with("//") || text[at..].starts_with("/*");
        let next = match byte {
            b'(' | b'[' | b'{' => balanced(text, at)?,
            b')' | b']' | b'}' => return None,
            _ => token(text, at)?,
        };
        if !comment && !byte.is_ascii_whitespace() {
            // A bracket or a string is whole by now.
            last = if next - at > 1 { b'a' } else { byte };
        }
        at = next;
    }
    named.then_some(at)
}

fn word_at(text: &str, at: usize) -> &str {
    let rest = &text[at..];
    let end = rest.find(|c: char| !(c.is_alphanumeric() || c == '_'));
    &rest[..end.unwrap_or(rest.len())]
}

/// The parts of `text` between its outer commas.
fn split(text: &str) -> Option<Vec<&str>> {
    let (mut parts, mut from, mut at) = (Vec::new(), 0, 0);
    while at < text.len() {
        match text.as_bytes()[at] {
            b',' => {
                parts.push(&text[from..at]);
                at += 1;
                from = at;
            }
            b'(' | b'[' | b'{' => at = balanced(text, at)?,
            _ => at = token(text, at)?,
        }
    }
    parts.push(&text[from..]);
    Some(parts)
}

/// Past the blanks and the comments at `at`.
fn gap(text: &str, mut at: usize) -> usize {
    loop {
        let rest = &text[at..];
        let blank = rest.len() - rest.trim_start().len();
        if blank > 0 {
            at += blank;
        } else if (rest.starts_with("//") || rest.starts_with("/*"))
            && let Some(end) = token(text, at)
        {
            at = end;
        } else {
            return at;
        }
    }
}

/// The end of the bracket that opens at `at`, if all in it are closed in order.
fn balanced(text: &str, at: usize) -> Option<usize> {
    balanced_in(text, at, 0)
}

/// [`balanced`], inside `nested` strings.
fn balanced_in(text: &str, mut at: usize, nested: usize) -> Option<usize> {
    let mut open = Vec::new();
    loop {
        match text.as_bytes().get(at)? {
            b'(' => open.push(b')'),
            b'[' => open.push(b']'),
            b'{' => open.push(b'}'),
            closer @ (b')' | b']' | b'}') => {
                if open.pop() != Some(*closer) {
                    return None;
                }
                if open.is_empty() {
                    return Some(at + 1);
                }
            }
            _ => {
                at = token_in(text, at, nested)?;
                continue;
            }
        }
        at += 1;
    }
}

/// The end of the comment, the string or the character at `at`.
fn token(text: &str, at: usize) -> Option<usize> {
    token_in(text, at, 0)
}

/// [`token`], inside `nested` strings.
fn token_in(text: &str, at: usize, nested: usize) -> Option<usize> {
    let rest = &text[at..];
    if rest.starts_with("//") {
        return Some(rest.find('\n').map_or(text.len(), |end| at + end));
    }
    if rest.starts_with("/*") {
        // Swift's nest.
        let (mut depth, mut end) = (0_usize, 0);
        loop {
            let left = &rest[end..];
            if left.starts_with("/*") {
                depth += 1;
                end += 2;
            } else if left.starts_with("*/") {
                depth -= 1;
                end += 2;
                if depth == 0 {
                    return Some(at + end);
                }
            } else {
                end += left.chars().next()?.len_utf8();
            }
        }
    }
    let hashes = rest.len() - rest.trim_start_matches('#').len();
    if rest[hashes..].starts_with('"') {
        return string(text, at + hashes, hashes, nested);
    }
    if hashes > 0 {
        return Some(at + hashes);
    }
    Some(at + rest.chars().next()?.len_utf8())
}

/// The end of the string whose quote is at `at`, after `hashes` of `#`.
fn string(text: &str, at: usize, hashes: usize, nested: usize) -> Option<usize> {
    if nested >= MAX_NESTED {
        return None;
    }
    let quote = if text[at..].starts_with("\"\"\"") {
        "\"\"\""
    } else {
        "\""
    };
    let hashes = "#".repeat(hashes);
    let (close, escape) = (format!("{quote}{hashes}"), format!("\\{hashes}"));
    let mut at = at + quote.len();
    loop {
        let rest = &text[at..];
        if rest.starts_with(&close) {
            return Some(at + close.len());
        }
        if rest.starts_with(&escape) {
            at += escape.len();
            if text[at..].starts_with('(') {
                at = balanced_in(text, at, nested + 1)?;
                continue;
            }
        }
        let next = text[at..].chars().next()?;
        if next == '\n' && quote.len() == 1 {
            return None;
        }
        at += next.len_utf8();
    }
}

#[cfg(test)]
mod tests;
