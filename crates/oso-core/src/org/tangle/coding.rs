//! The coding a text names for itself, as Emacs 32 finds it when it writes or reads the text,
//! and the bytes of a tangled target in that coding.
//!
//! Must not depend on: `buffer`, `syntax` or `display_map`.
//!
//! Emacs's `find-auto-coding` looks, in order, at the file's name, at `coding:` in the `-*-`
//! line (the first line, the second after `#!` or `'\"`) when it ends in the first 1,024
//! characters, at a Local Variables block in the last 3,072 characters, at an XML
//! declaration's `encoding` and at an HTML `<meta charset>`; the first found wins. Emacs
//! writes a tangled target in the coding found, and reads an Org file in it; oso writes a
//! target the same way (`encode`), and refuses an Org file that names a coding other than
//! UTF-8, as oso reads it as UTF-8.
//!
//! The names read are Emacs's for UTF-8, UTF-8 with a signature, Latin-1, EUC-JP, Shift_JIS,
//! CP932 and ISO-2022-JP, with their aliases and `-unix`, `-dos` or `-mac`. A name in a `-*-`
//! line or a Local Variables block is matched as written, as Emacs does; one in XML or HTML in
//! lower case. Whatever Emacs would ask the person about, or that this does not know, is
//! refused, never guessed: a name not listed; `unibyte:` or `enable-character-translation:`;
//! a byte order mark or compiled Lisp's header at the start; a declaration in a file Emacs
//! writes by its name alone (an image, an archive, `RMAIL`); a declaration Emacs's own pattern
//! may read where this one does not; and a Shift_JIS name in XML or HTML, which Emacs 32 drops
//! through an error in its own check of the name.

use std::path::Path;

use regex::Regex;

mod encode;

pub(super) use encode::encode;

/// A character set Emacs writes a target in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Charset {
    Utf8,
    /// UTF-8 after a byte order mark.
    Utf8Signature,
    Latin1,
    EucJp,
    ShiftJis,
    Cp932,
    Iso2022Jp,
}

/// The line break a target is written with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Eol {
    Lf,
    CrLf,
    Cr,
}

/// A coding Emacs writes a target in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Coding {
    pub charset: Charset,
    pub eol: Eol,
}

impl Coding {
    /// What a target that names no coding is written in.
    pub const UTF8: Self = Self {
        charset: Charset::Utf8,
        eol: Eol::Lf,
    };
}

/// The coding Emacs's name `name` is, matched as written. A name without `-unix`, `-dos` or
/// `-mac` writes LF, as a new file gets on macOS and Linux.
fn named(name: &str) -> Option<Coding> {
    let (base, eol) = if let Some(base) = name.strip_suffix("-unix") {
        (base, Eol::Lf)
    } else if let Some(base) = name.strip_suffix("-dos") {
        (base, Eol::CrLf)
    } else if let Some(base) = name.strip_suffix("-mac") {
        (base, Eol::Cr)
    } else {
        (name, Eol::Lf)
    };
    let charset = match base {
        "utf-8" | "mule-utf-8" | "cp65001" => Charset::Utf8,
        "utf-8-with-signature" => Charset::Utf8Signature,
        "iso-latin-1" | "iso-8859-1" | "latin-1" => Charset::Latin1,
        "japanese-iso-8bit" | "euc-japan-1990" | "euc-japan" | "euc-jp" => Charset::EucJp,
        "japanese-shift-jis" | "shift_jis" | "sjis" => Charset::ShiftJis,
        "japanese-cp932" | "cp932" => Charset::Cp932,
        "iso-2022-jp" | "junet" => Charset::Iso2022Jp,
        _ => return None,
    };
    Some(Coding { charset, eol })
}

/// The coding an XML or HTML name gives, lower-cased as Emacs reads it: any UTF-8 keeps the
/// new file's UTF-8 with LF, and a Shift_JIS name is refused (see the module's notes).
fn named_in_markup(name: &str) -> Option<Coding> {
    let coding = named(&name.to_lowercase())?;
    match coding.charset {
        Charset::Utf8 | Charset::Utf8Signature => Some(Coding::UTF8),
        Charset::ShiftJis => None,
        _ => Some(coding),
    }
}

/// What one place Emacs looks in gives: refused (`None`), nothing, or a coding.
type Found = Option<Option<Coding>>;

/// How many characters at the start Emacs reads a `-*-` line's `coding:` in.
const HEAD: usize = 1024;
/// How many characters at the end Emacs reads a Local Variables block in.
const TAIL: usize = 3072;

/// Emacs's patterns for the places it looks in, compiled once a plan.
pub(super) struct Detector {
    /// Names Emacs writes by, whatever the text says (`auto-coding-alist`), and `RMAIL`.
    by_name: Regex,
    cookie_coding: Regex,
    tail_header: Regex,
    xml_start: Regex,
    xml_loose: Regex,
    xml_end: Regex,
    xml_end_loose: Regex,
    xml_encoding: Regex,
    html_start: Regex,
    html_loose: Regex,
    head_end: Regex,
    charset: Regex,
    html_meta: Regex,
}

/// Compiles a pattern written here; they are fixed and valid, so a failure is a bug.
#[expect(
    clippy::expect_used,
    reason = "the patterns are constants checked by the tests"
)]
fn compile(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a coding pattern compiles")
}

/// Emacs's `\s-` in a buffer with the standard syntax table.
const SPACE: &str = r"[ \t\n\r\f]";

impl Detector {
    pub(super) fn new() -> Self {
        Self {
            by_name: compile(concat!(
                r"(?i)(?:\.(?:arc|zip|lzh|lha|zoo|[jew]ar|xpi|rar|7z|squashfs|exe|sx[dmicw]|odt",
                r"|tar|t[bg]z|gz|z|bz|bz2|xz|gpg|jpe?g|png|gif|tiff?|p[bpgn]m|pdf|rmail)",
                r"|/\.editorconfig|/#[^/]+#|/rmail|/loaddefs\.el)$",
            )),
            cookie_coding: compile(r"(?i)(?:.*;)?[ \t]*coding:[ \t]*([^ ;]+)"),
            tail_header: compile(
                r"(?i)[\r\n]([^\r\n]*)[ \t]*Local Variables:[ \t]*([^\r\n]*)[\r\n]",
            ),
            xml_start: compile(&format!(r"(?i)\A{SPACE}*<\?xml")),
            xml_loose: compile(r"(?i)\A\s*<\?xml"),
            xml_end: compile(&format!(r#"["']{SPACE}*\?>"#)),
            xml_end_loose: compile(r#"["']\s*\?>"#),
            xml_encoding: compile(r#"(?i)encoding=["'](.+?)["']"#),
            html_start: compile(&format!(
                r"(?i)\A{SPACE}*(?:<!doctype{SPACE}+(?:html|netscape)|<html)"
            )),
            html_loose: compile(r"(?i)\A\s*(?:<!doctype\s+(?:html|netscape)|<html)"),
            head_end: compile(r"(?i)</head>"),
            charset: compile(r"(?i)charset="),
            html_meta: compile(&format!(
                r#"(?i)<meta{SPACE}+(?:http-equiv=["']?content-type["']?{SPACE}+content=["']text/[a-z0-9]+;{SPACE}*)?(charset=)["']?(.+?)["' \t\n\r\f/>]"#
            )),
        }
    }

    /// The coding Emacs writes the target at `path` with text `text` in, or `None` if this
    /// cannot tell: see the module's notes.
    pub(super) fn coding(&self, path: &Path, text: &str) -> Option<Coding> {
        if text.starts_with('\u{feff}') || text.starts_with(";ELC") {
            return None;
        }
        let coding = self.declared(text)?;
        if self.by_name.is_match(&path.to_string_lossy()) && coding != Coding::UTF8 {
            return None;
        }
        Some(coding)
    }

    /// The coding `text` names, the first place Emacs finds one in winning.
    fn declared(&self, text: &str) -> Option<Coding> {
        let found = match self.head(text)? {
            Some(coding) => Some(coding),
            None => match self.tail(text)? {
                Some(coding) => Some(coding),
                None => match self.xml(text)? {
                    Some(coding) => Some(coding),
                    None => self.html(text)?,
                },
            },
        };
        Some(found.unwrap_or(Coding::UTF8))
    }

    /// The `-*-` line's `coding:`, which Emacs reads when it ends in the first 1,024
    /// characters. When there is more than one, the last after a `;` wins, as in Emacs's
    /// pattern.
    fn head(&self, text: &str) -> Found {
        let Some((offset, inner)) = cookie_inner(text) else {
            return Some(None);
        };
        let lower = inner.to_ascii_lowercase();
        if folds(inner)
            || lower.contains("unibyte:")
            || lower.contains("enable-character-translation:")
        {
            return None;
        }
        let Some(found) = self.cookie_coding.captures(inner) else {
            return Some(None);
        };
        let name = found.get(1)?;
        if text[..offset + name.end()].chars().count() > HEAD {
            // Whether Emacs reads it depends on where its first `coding:` falls.
            return None;
        }
        Some(Some(named(name.as_str())?))
    }

    /// A Local Variables block's `coding:` in the last 3,072 characters, read as Emacs's
    /// `find-auto-coding` reads it: after the tail's first page break, if any, the first
    /// `coding:` line between the block's header and its `End:` line, with the header's
    /// prefix and suffix.
    fn tail(&self, text: &str) -> Found {
        let chars = text.chars().count();
        let start = byte_of_char(text, chars.saturating_sub(TAIL));
        let tail = &text[start..];
        let lower = fold(tail);
        let unusual = lower.contains("unibyte:") || lower.contains("enable-character-translation:");
        if !(lower.contains("coding:") || unusual) {
            return Some(None);
        }
        if folds(tail) {
            return None;
        }
        let from = tail
            .find("\n\u{c}")
            .into_iter()
            .chain(tail.find("\r\u{c}"))
            .min()
            .map_or(0, |at| at + 2);
        let Some(header) = self.tail_header.captures(&tail[from..]) else {
            return Some(None);
        };
        if unusual {
            return None;
        }
        let prefix = header.get(1).map_or("", |m| m.as_str());
        let suffix = header.get(2).map_or("", |m| m.as_str());
        if !(prefix.is_ascii() && suffix.is_ascii()) {
            // Emacs folds case in them as this does not.
            return None;
        }
        let (prefix, suffix) = (regex::escape(prefix), regex::escape(suffix));
        // From the line break that ends the header, as Emacs searches.
        let pos = from + header.get(0)?.end() - 1;
        let end = Regex::new(&format!(
            r"(?i)[\r\n]{prefix}[ \t]*End *:[ \t]*{suffix}[\r\n]?"
        ))
        .ok()?;
        let stop = end.find(&tail[pos..]).map_or(tail.len(), |m| pos + m.end());
        let coding = Regex::new(&format!(
            r"(?i)[\r\n]{prefix}[ \t]*coding[ \t]*:[ \t]*([^ \t\r\n]+)[ \t]*{suffix}[\r\n]"
        ))
        .ok()?;
        match coding.captures(&tail[pos..stop]) {
            Some(found) => Some(Some(named(found.get(1)?.as_str())?)),
            None => Some(None),
        }
    }

    /// An XML declaration's `encoding`, read as Emacs's `sgml-xml-auto-coding-function` reads
    /// it.
    fn xml(&self, text: &str) -> Found {
        let Some(start) = self.xml_start.find(text) else {
            // Emacs's white space may be wider than this pattern's.
            return (!self.xml_loose.is_match(text)).then_some(None);
        };
        let rest = &text[start.end()..];
        let Some(end) = self.xml_end.find(rest) else {
            return (!self.xml_end_loose.is_match(rest)).then_some(None);
        };
        if self
            .xml_end_loose
            .find(rest)
            .is_some_and(|loose| loose.start() < end.start())
        {
            return None;
        }
        let declaration = &rest[..end.end()];
        if folds(declaration) {
            return None;
        }
        match self.xml_encoding.captures(declaration) {
            Some(found) => Some(Some(named_in_markup(found.get(1)?.as_str())?)),
            // Emacs guesses the coding of a declaration without one from the bytes, which an
            // escape or a NUL may make it read as another.
            None if text.contains(['\u{1b}', '\0']) => None,
            None => Some(Some(Coding::UTF8)),
        }
    }

    /// An HTML document's `<meta charset>`, read as Emacs's
    /// `sgml-html-meta-auto-coding-function` reads it: in a text that starts with `<html` or
    /// `<!doctype html`, up to `</head>` or else the first ten lines.
    fn html(&self, text: &str) -> Found {
        let Some(start) = self.html_start.find(text) else {
            return (!self.html_loose.is_match(text)).then_some(None);
        };
        let bound = match self.head_end.find(text) {
            Some(found) => found.end(),
            None => text
                .match_indices('\n')
                .nth(9)
                .map_or(text.len(), |(at, _)| at + 1),
        };
        if start.end() > bound {
            return Some(None);
        }
        let region = &text[..bound];
        let first = self.charset.find(region);
        if first.is_some_and(|m| !m.as_str().is_ascii()) {
            return None;
        }
        match self.html_meta.captures(region) {
            // Unless Emacs's wider patterns may find another first.
            Some(found) if first.map(|m| m.start()) == found.get(1).map(|m| m.start()) => {
                Some(Some(named_in_markup(found.get(2)?.as_str())?))
            }
            Some(_) => None,
            None => first.is_none().then_some(None),
        }
    }
}

/// The text between a `-*-` line's markers, white space trimmed, and where it starts, as
/// Emacs's `set-auto-mode-1` finds it: on the first line, or the second after `#!` or `'\"`.
fn cookie_inner(text: &str) -> Option<(usize, &str)> {
    let first_end = text.find('\n').unwrap_or(text.len());
    let mut line = (0, &text[..first_end]);
    if (line.1.starts_with("#!") || line.1.starts_with("'\\\"")) && !line.1.contains("-*-") {
        // Emacs looks for the first marker in both lines.
        let rest = text.get(first_end + 1..).unwrap_or("");
        line = (
            first_end + 1,
            &rest[..rest.find('\n').unwrap_or(rest.len())],
        );
    }
    let (at, line) = line;
    let start = line.find("-*-")? + 3;
    let len = line[start..].find("-*-")?;
    let inner = &line[start..start + len];
    let trimmed = inner.trim_start_matches([' ', '\t']);
    let offset = at + start + inner.len() - trimmed.len();
    Some((offset, trimmed.trim_end_matches([' ', '\t'])))
}

/// The characters Emacs's case folding matches to an ASCII letter and Rust's may not.
const FOLDING: [char; 4] = ['\u{130}', '\u{131}', '\u{17f}', '\u{212a}'];

/// Whether `text` holds a character Emacs may fold to an ASCII letter.
fn folds(text: &str) -> bool {
    text.contains(FOLDING)
}

/// `text` with ASCII lower-cased and the characters Emacs folds to an ASCII letter folded.
fn fold(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\u{130}' | '\u{131}' => 'i',
            '\u{17f}' => 's',
            '\u{212a}' => 'k',
            c => c.to_ascii_lowercase(),
        })
        .collect()
}

/// The byte offset of character `index` in `text`, or its length.
fn byte_of_char(text: &str, index: usize) -> usize {
    text.char_indices()
        .nth(index)
        .map_or(text.len(), |(at, _)| at)
}

/// Whether a coding name is UTF-8 with LF line breaks.
pub(super) fn is_utf8(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name == "utf-8" || name == "utf-8-unix"
}

/// The entries of the `-*-` line of `text`, if it has one, as `(key, value)` pairs, a lone
/// word being the mode.
pub(super) fn cookie(text: &str) -> Option<Vec<(String, String)>> {
    let mut lines = text.split('\n');
    let mut line = lines.next()?;
    if line.starts_with("#!") {
        line = lines.next()?;
    }
    let start = line.find("-*-")? + 3;
    let len = line[start..].find("-*-")?;
    let inner = line[start..start + len].trim();
    if !inner.contains(':') {
        return Some(vec![("mode".to_owned(), inner.to_owned())]);
    }
    Some(
        inner
            .split(';')
            .filter_map(|entry| {
                let (key, value) = entry.split_once(':')?;
                Some((key.trim().to_ascii_lowercase(), value.trim().to_owned()))
            })
            .collect(),
    )
}

/// Whether the last 3,000 characters of `text` hold a Local Variables block.
pub(super) fn local_variables(text: &str) -> Option<usize> {
    let tail = tail_start(text);
    text[tail..]
        .to_ascii_lowercase()
        .find("local variables:")
        .map(|at| tail + at)
}

/// Where the last 3,000 characters of `text` start.
fn tail_start(text: &str) -> usize {
    text.char_indices().rev().nth(2999).map_or(0, |(at, _)| at)
}

/// Whether an XML declaration `text` starts with, if any, names UTF-8 or nothing: Emacs reads
/// and writes a file that starts with one in the coding its `encoding` names.
pub(super) fn xml_utf8(text: &str) -> bool {
    let head = text.trim_start();
    if !starts_ignoring_case(head, "<?xml") {
        return true;
    }
    let Some(end) = head.find("?>") else {
        return true;
    };
    let decl = head[..end].to_ascii_lowercase();
    let Some(at) = decl.find("encoding=") else {
        return true;
    };
    let rest = &decl[at + "encoding=".len()..];
    let Some(rest) = rest.strip_prefix(['"', '\'']) else {
        return true;
    };
    rest.find(['"', '\''])
        .is_none_or(|close| is_utf8(&rest[..close]))
}

/// Whether `text` starts with `prefix`, ignoring ASCII case.
fn starts_ignoring_case(text: &str, prefix: &str) -> bool {
    text.get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}
