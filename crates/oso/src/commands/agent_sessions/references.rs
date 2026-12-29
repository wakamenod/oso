//! What `@cursor`, `@region`, `@diagnostics`, `@stack` and `@variables` in a native session's composer stand
//! for (ADR 0373): the parts of a send, read from the last source buffer the person used.
//!
//! Must not depend on: winit, the GPU, `bindings` or `sessions`; it reads the editor, and the
//! host puts the text together, as it does a send's.
//!
//! - Bytes are counted from bounds before any text is copied, against the room the draft has.
//! - A debugged program's calls and variables are those the host put together (ADR 0371). No value is
//!   among what is said of them.
//! - A buffer that may hold secrets gives its place only, and none of its diagnostics (ADR 0121).

mod file;

#[cfg(test)]
pub(crate) use file::put_file;

use std::ops::Range;

use oso_core::buffer::{Buffer, BufferId, Mode};
use oso_core::command::{Args, CommandError, Ctx};
use oso_core::diagnostic::{Diagnostic, Diagnostics, Severity, first_line};
use oso_core::editor::{
    Editor, Handed, HandedStop, ReferenceRow, SendDiagnostic, SendExcerpt, SendPart, SendStopped,
    Source,
};
use oso_core::sum_tree::Bias;
use oso_core::syntax::Highlight;

use super::send::{excerpt, send_diagnostic};

/// The lines either side of the cursor's that `@cursor` gives.
const AROUND: usize = 3;

/// The most diagnostics `@diagnostics` gives.
pub const MAX_DIAGNOSTICS: usize = 100;

/// A name that stands for something in the editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reference {
    /// The cursor's line and those around it.
    Cursor,
    /// The active regions.
    Region,
    /// The file's errors and warnings.
    Diagnostics,
    /// The calls of the program that stands under the debugger.
    Stack,
    /// The variables of the call looked at that show in the debugger's window.
    Variables,
}

impl Reference {
    /// Every one, in the order the list shows them.
    pub const ALL: [Self; 5] = [
        Self::Cursor,
        Self::Region,
        Self::Diagnostics,
        Self::Stack,
        Self::Variables,
    ];

    /// Its name, without the `@`.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Cursor => "cursor",
            Self::Region => "region",
            Self::Diagnostics => "diagnostics",
            Self::Stack => "stack",
            Self::Variables => "variables",
        }
    }

    /// The one whose name `after`, the text after an `@`, starts with, whole.
    pub fn at_start(after: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|reference| {
            let rest = after.strip_prefix(reference.name());
            rest.is_some_and(Self::ends_before)
        })
    }

    /// Whether a name ends before `rest`: where a path would.
    pub fn ends_before(rest: &str) -> bool {
        let mut rest = rest.chars();
        match rest.next() {
            Some('_' | '-' | '/' | '\\' | '@' | '＠') => false,
            Some('.' | ':') => !rest.next().is_some_and(|c| c.is_ascii_alphanumeric()),
            Some(c) => !c.is_ascii_alphanumeric(),
            None => true,
        }
    }

    /// Whether a debugger told what it stands for: its names are withheld from agents and logs.
    pub const fn is_debugged(self) -> bool {
        matches!(self, Self::Stack | Self::Variables)
    }
}

/// What a reference stands for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Referred {
    /// An excerpt for the cursor or for each region, or the diagnostics.
    pub parts: Vec<SendPart>,
    /// The buffer holds what its file does not, so that lines on disk may differ.
    pub unsaved: bool,
    /// The diagnostics left out past [`MAX_DIAGNOSTICS`].
    pub more: usize,
    /// The buffer's mode, which names the language of its code.
    pub mode: Mode,
}

/// The colours of a text, run by run: how many bytes, and what they are.
type Runs = Vec<(usize, Option<Highlight>)>;

/// The most bytes of a text the list shows beside its rows, and of a region it reads for that.
const PREVIEW: usize = 16 << 10;

/// `native-composer-reference`: lists the names over the selected composer.
pub(super) fn list(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::super::not_in_prompt(ctx)?;
    let buffer = ctx.editor.current().1;
    if buffer.mode() != Mode::Composer {
        let why = "This buffer is no native session's composer";
        return Err(CommandError::new(why));
    }
    if buffer.is_secret() {
        let why = "The composer holds secret text: C-x k drops it";
        return Err(CommandError::new(why));
    }
    open_list(ctx.editor, false)
}

/// Opens the list over the selected composer, after the `@` just `typed` there if so.
pub fn open_list(editor: &mut Editor, typed: bool) -> Result<(), CommandError> {
    // oso puts nothing into a shell command (ADR 0374).
    let first = editor.current().1.text().chunks().next();
    if first.is_some_and(|text| text.starts_with('!')) {
        return Err(CommandError::new("A shell command takes no reference"));
    }
    let source = editor.reference_source();
    let rows = Reference::ALL.map(|reference| row(source.as_ref(), reference));
    let files = editor.composers_files(file::put_file);
    let opened = editor.open_reference_list(rows.into(), typed, files);
    opened
        .map(drop)
        .map_err(|why| CommandError::new(why.to_string()))
}

/// The row of `reference`: what it stands for in `source`, if there is one.
fn row(source: Option<&Source<'_>>, reference: Reference) -> ReferenceRow {
    let stands = (source.ok_or_else(|| CommandError::new(NO_SOURCE)))
        .and_then(|source| Ok((source, standing(source, reference)?)));
    let (said, (text, colours)) = match &stands {
        Ok((source, stands)) => (said(source, stands), preview(source, reference, stands)),
        Err(why) => (why.to_string(), (String::new(), Runs::new())),
    };
    ReferenceRow {
        name: reference.name(),
        said,
        text,
        colours,
        refused: stands.is_err(),
    }
}

/// `walk.rs:13-19`, or what of `walk.rs` there is, for a row.
fn said(source: &Source<'_>, stands: &Standing) -> String {
    if let Some((place, said)) = &stands.told {
        let file = place.as_ref().and_then(|at| at.path.as_ref()?.file_name());
        let file = file.map(|name| name.to_string_lossy());
        let line = place.as_ref().map_or(0, |at| at.first);
        return file.map_or(said.clone(), |file| format!("{file}:{line}: {said}"));
    }
    let name = source.buffer.name();
    if let Some((_, errors, warnings)) = &stands.found {
        return format!("{name}: {}", counted(*errors, *warnings));
    }
    let places: Vec<String> = (stands.places.iter().take(3))
        .map(|place| match place.first == place.last {
            true => place.first.to_string(),
            false => format!("{}-{}", place.first, place.last),
        })
        .collect();
    let more = if stands.places.len() > 3 { ", …" } else { "" };
    let only = if stands.withheld { ", place only" } else { "" };
    format!("{name}:{}{more}{only}", places.join(", "))
}

/// `2 errors, 1 warning`, without what there is none of.
pub fn counted(errors: u32, warnings: u32) -> String {
    let count = |count: u32, one: &str| match count {
        0 => None,
        1 => Some(format!("1 {one}")),
        _ => Some(format!("{count} {one}s")),
    };
    let counts = [count(errors, "error"), count(warnings, "warning")];
    counts.into_iter().flatten().collect::<Vec<_>>().join(", ")
}

/// The text `reference` stands for, as far as the list shows it, and its colours, run by run: none
/// of a buffer that may hold secrets.
fn preview(source: &Source<'_>, reference: Reference, stands: &Standing) -> (String, Runs) {
    let (mut shown, mut runs) = (String::new(), Runs::new());
    if stands.withheld {
        return (shown, runs);
    }
    if reference.is_debugged() {
        let text = told(source, reference).map(|(_, _, handed)| handed.text.clone());
        return (text.unwrap_or_default(), runs);
    }
    if let Ok(Some(ranges)) = ranges(source, reference) {
        let text = source.buffer.text();
        for range in ranges {
            if !shown.is_empty() {
                shown.push('\n');
                runs.push((1, None));
            }
            let room = PREVIEW.saturating_sub(shown.len());
            let end = text.clip_offset(range.end.min(range.start + room), Bias::Left);
            let kept = range.start..end.max(range.start);
            shown.push_str(&text.slice(kept.clone()).to_string());
            match source.buffer.highlights() {
                Some(highlights) => {
                    let coloured = highlights.runs(kept);
                    runs.extend(coloured.map(|(range, highlight)| (range.len(), highlight)));
                }
                None => runs.push((kept.len(), None)),
            }
            if shown.len() >= PREVIEW {
                break;
            }
        }
        return (shown, runs);
    }
    if let Ok((found, _)) = diagnostics(source.buffer, PREVIEW) {
        for found in found {
            let severity = found.severity.word();
            shown.push_str(&format!("{}: {severity}: {}\n", found.line, found.message));
        }
    }
    (shown, runs)
}

/// Why a name stands for nothing where no window of the space showed a file.
pub const NO_SOURCE: &str = "No file in this space's windows";

/// What a reference stands for by its bounds alone: no text is copied, so that a frame may ask.
/// Two with places are equal only where the same text of the same buffer goes. Two of diagnostics are
/// equal where the counts are: those are what the person is told, so a server that reports again with
/// other messages and the same counts stops no send, as the stop could say nothing else than before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    buffer: BufferId,
    revision: u64,
    /// The cursor's or each region's place, without its text; none for the diagnostics.
    pub places: Vec<SendExcerpt>,
    /// The file the diagnostics are of, and how many errors and warnings it has.
    pub found: Option<(SendExcerpt, u32, u32)>,
    /// The line of the call looked at, if known, and what is said of the calls or variables that go. Their
    /// change's number stands for the text in `revision`.
    pub told: Option<(Option<SendExcerpt>, String)>,
    /// The buffer may hold secrets: the places go alone.
    pub withheld: bool,
    /// The buffer holds what its file does not.
    pub unsaved: bool,
    /// The bytes of the places' text, as far as it goes.
    pub bytes: usize,
}

/// What `reference` stands for in `source` now.
///
/// # Errors
///
/// Why there is nothing behind it.
pub fn standing(source: &Source<'_>, reference: Reference) -> Result<Standing, CommandError> {
    let buffer = source.buffer;
    if reference.is_debugged() {
        let (change, stop, handed) = told(source, reference)?;
        return Ok(Standing {
            buffer: source.id,
            revision: change,
            places: Vec::new(),
            found: None,
            told: Some((stop.place.clone(), handed.said.clone())),
            withheld: false,
            unsaved: false,
            bytes: handed.text.len(),
        });
    }
    let withheld = buffer.is_secret();
    let mut standing = Standing {
        buffer: source.id,
        revision: buffer.revision(),
        places: Vec::new(),
        found: None,
        told: None,
        withheld,
        unsaved: unsaved(buffer),
        bytes: 0,
    };
    match ranges(source, reference)? {
        Some(ranges) => {
            if !withheld {
                standing.bytes = ranges.iter().map(Range::len).sum();
            }
            let place = |range| excerpt(buffer, range, None);
            standing.places = ranges.into_iter().map(place).collect();
        }
        None => {
            let counts = reported(buffer)?.counts();
            standing.found = Some((excerpt(buffer, 0..0, None), counts.errors, counts.warnings));
        }
    }
    Ok(standing)
}

/// Where the program debugged in the project of `source` stands, and what `reference` gives of it, with the
/// number of its last change; or why nothing goes.
fn told<'a>(
    source: &Source<'a>,
    reference: Reference,
) -> Result<(u64, &'a HandedStop, &'a Handed), CommandError> {
    let (change, stop) = source.stopped.ok_or_else(|| {
        let name = source.buffer.name();
        CommandError::new(format!("No program is debugged in the project of {name}"))
    })?;
    let stop = stop.as_ref().map_err(|why| CommandError::new(*why))?;
    let handed = match reference {
        Reference::Stack => &stop.stack,
        _ => &stop.variables,
    };
    let handed = handed.as_ref().map_err(|why| CommandError::new(*why))?;
    Ok((change, stop, handed))
}

/// The text `reference` gives of `source`, or `None` for one that is no part of its text.
fn ranges(
    source: &Source<'_>,
    reference: Reference,
) -> Result<Option<Vec<Range<usize>>>, CommandError> {
    match reference {
        Reference::Cursor => Ok(Some(vec![around(source.buffer, source.cursor)?])),
        Reference::Region if source.regions.is_empty() => Err(CommandError::new(format!(
            "No region in {}",
            source.buffer.name()
        ))),
        Reference::Region => Ok(Some(source.regions.clone())),
        Reference::Diagnostics | Reference::Stack | Reference::Variables => Ok(None),
    }
}

/// Whether `buffer` holds what its file does not, so that lines on disk may differ.
fn unsaved(buffer: &Buffer) -> bool {
    buffer.path().is_some() && buffer.is_modified()
}

/// What `reference` stands for in `source`, its text at most `room` bytes, or its place only.
///
/// # Errors
///
/// Why there is nothing behind it, or that it is too long.
pub fn referred(
    source: &Source<'_>,
    reference: Reference,
    place_only: bool,
    room: usize,
) -> Result<Referred, CommandError> {
    let buffer = source.buffer;
    if reference.is_debugged() {
        let (_, stop, handed) = told(source, reference)?;
        if !place_only {
            fits(handed.text.len(), room)?;
        }
        let stopped = SendStopped {
            what: reference.name(),
            place: stop.place.clone(),
            text: (!place_only).then(|| handed.text.clone()),
        };
        return Ok(Referred {
            parts: vec![SendPart::Stopped(stopped)],
            unsaved: false,
            more: 0,
            mode: Mode::Fundamental,
        });
    }
    let (parts, more) = match ranges(source, reference)? {
        Some(ranges) => (excerpts(buffer, ranges, place_only, room)?, 0),
        None => {
            let (diagnostics, more) = diagnostics(buffer, room)?;
            (vec![SendPart::Diagnostics(diagnostics)], more)
        }
    };
    Ok(Referred {
        parts,
        unsaved: unsaved(buffer),
        more,
        mode: buffer.mode(),
    })
}

/// The cursor's line and [`AROUND`] either side, without the empty one after a last line break.
fn around(buffer: &Buffer, cursor: usize) -> Result<Range<usize>, CommandError> {
    let text = buffer.text();
    if text.is_empty() {
        return Err(CommandError::new(format!("{} is empty", buffer.name())));
    }
    let row = text.offset_to_point(cursor).row;
    let end = text.max_point();
    let last_row = match end.column {
        0 => end.row.saturating_sub(1),
        _ => end.row,
    };
    let first = row.saturating_sub(AROUND);
    let last = (row + AROUND).min(last_row);
    Ok(text.line_start(first)..text.line_end(last))
}

/// An excerpt of `buffer` for each of `ranges`, with its text unless `place_only` or the buffer may
/// hold secrets.
fn excerpts(
    buffer: &Buffer,
    ranges: Vec<Range<usize>>,
    place_only: bool,
    room: usize,
) -> Result<Vec<SendPart>, CommandError> {
    let with_text = !place_only && !buffer.is_secret();
    if with_text {
        fits(ranges.iter().map(Range::len).sum(), room)?;
    }
    let part = |range: Range<usize>| {
        let text = with_text.then(|| buffer.text().slice(range.clone()).to_string());
        SendPart::Excerpt(excerpt(buffer, range, text))
    };
    Ok(ranges.into_iter().map(part).collect())
}

/// The diagnostics of `buffer`, if it has errors or warnings that may be given.
fn reported(buffer: &Buffer) -> Result<&Diagnostics, CommandError> {
    let name = buffer.name();
    if buffer.is_secret() {
        return Err(CommandError::new(format!(
            "{name} may hold secrets: its diagnostics are not given"
        )));
    }
    let set = buffer
        .diagnostics()
        .ok_or_else(|| CommandError::new(format!("No language server reported on {name}")))?;
    let counts = set.counts();
    if counts.errors + counts.warnings == 0 {
        return Err(CommandError::new(format!(
            "No errors or warnings in {name}"
        )));
    }
    Ok(set)
}

/// The errors of `buffer`, then its warnings, at most [`MAX_DIAGNOSTICS`], each with its message's
/// first line, and how many were left out.
fn diagnostics(buffer: &Buffer, room: usize) -> Result<(Vec<SendDiagnostic>, usize), CommandError> {
    let set = reported(buffer)?;
    let of = |severity: Severity| {
        set.iter()
            .filter(move |diagnostic: &Diagnostic<'_>| diagnostic.severity() == severity)
    };
    let all = || of(Severity::Error).chain(of(Severity::Warning));
    let count = all().count();
    let kept = || all().take(MAX_DIAGNOSTICS);
    fits(
        kept()
            .map(|diagnostic| first_line(diagnostic.message()).len())
            .sum(),
        room,
    )?;
    let sent = kept().map(|diagnostic| {
        let mut sent = send_diagnostic(buffer, &diagnostic, false);
        sent.message = first_line(&sent.message).to_owned();
        sent
    });
    Ok((sent.collect(), count.saturating_sub(MAX_DIAGNOSTICS)))
}

/// Refuses `bytes` past `room`.
fn fits(bytes: usize, room: usize) -> Result<(), CommandError> {
    if bytes <= room {
        return Ok(());
    }
    Err(CommandError::new(format!(
        "That is {} KiB; the message has room for {} KiB",
        bytes.div_ceil(1024),
        room >> 10
    )))
}

#[cfg(test)]
mod tests {
    use oso_core::buffer::Replacement;
    use oso_core::diagnostic::{New, Tags};

    use super::*;

    const ROOM: usize = 64 << 10;

    fn source(buffer: &Buffer, cursor: usize, regions: Vec<Range<usize>>) -> Source<'_> {
        Source {
            id: Editor::default().window().buffer(),
            buffer,
            cursor,
            regions,
            stopped: None,
        }
    }

    /// The first and last lines of each excerpt, and its text.
    fn lines(referred: &Referred) -> Vec<(usize, usize, Option<&str>)> {
        let excerpt = |part| match part {
            &SendPart::Excerpt(SendExcerpt {
                first,
                last,
                ref text,
                ..
            }) => (first, last, text.as_deref()),
            other => panic!("{other:?}"),
        };
        referred.parts.iter().map(excerpt).collect()
    }

    fn numbered(lines: usize) -> Buffer {
        let text: String = (1..=lines).map(|line| format!("{line}\n")).collect();
        Buffer::from_text("n.rs", &text)
    }

    fn at_line(buffer: &Buffer, line: usize) -> usize {
        buffer.text().line_start(line - 1)
    }

    #[test]
    fn the_cursor_gives_its_line_and_three_either_side_within_the_text() {
        let buffer = numbered(9);
        for (line, first, last) in [(5, 2, 8), (1, 1, 4), (9, 6, 9), (10, 7, 9)] {
            let at = source(&buffer, at_line(&buffer, line), vec![]);
            let got = referred(&at, Reference::Cursor, false, ROOM).unwrap();
            let text: Vec<String> = (first..=last).map(|line| line.to_string()).collect();
            assert_eq!(
                lines(&got),
                [(first, last, Some(text.join("\n").as_str()))],
                "{line}"
            );
        }
        let one = Buffer::from_text("n.rs", "only");
        let got = referred(&source(&one, 2, vec![]), Reference::Cursor, false, ROOM).unwrap();
        assert_eq!(lines(&got), [(1, 1, Some("only"))]);
        let blank = Buffer::from_text("n.rs", "\n");
        let got = referred(&source(&blank, 1, vec![]), Reference::Cursor, false, ROOM).unwrap();
        assert_eq!(lines(&got), [(1, 1, Some(""))]);
    }

    #[test]
    fn an_empty_buffer_and_no_region_say_so() {
        let empty = Buffer::from_text("n.rs", "");
        let why = |buffer: &Buffer, reference| {
            referred(&source(buffer, 0, vec![]), reference, false, ROOM)
                .unwrap_err()
                .to_string()
        };
        assert_eq!(why(&empty, Reference::Cursor), "n.rs is empty");
        assert_eq!(why(&numbered(2), Reference::Region), "No region in n.rs");
        assert_eq!(
            why(&numbered(2), Reference::Diagnostics),
            "No language server reported on n.rs"
        );
    }

    /// What a frame is told is what goes, with no text, and an edit or another buffer is another.
    #[test]
    fn what_stands_is_what_is_given_without_its_text() {
        let buffer = diagnosed(numbered(9), &[(0..1, Severity::Error, "bad")]);
        let at = source(&buffer, 0, vec![0..4, 6..7]);
        for reference in Reference::ALL.into_iter().filter(|of| !of.is_debugged()) {
            let stands = standing(&at, reference).unwrap();
            assert_eq!(stands, standing(&at, reference).unwrap());
            let given = referred(&at, reference, true, ROOM).unwrap();
            let places: Vec<SendPart> = stands
                .places
                .iter()
                .cloned()
                .map(SendPart::Excerpt)
                .collect();
            match reference {
                Reference::Diagnostics => {
                    let (_, errors, warnings) = stands.found.unwrap();
                    assert_eq!((errors, warnings), (1, 0));
                }
                _ => assert_eq!(places, given.parts),
            }
        }
        let stood = standing(&at, Reference::Region).unwrap();
        assert_eq!(stood.bytes, 5);
        let mut editor = Editor::default();
        let id = editor.add_buffer(numbered(9));
        let edit = Replacement {
            range: 0..1,
            text: "2",
        };
        editor.apply_edits(id, &[edit]).unwrap();
        let after = source(editor.buffer(id).unwrap(), 0, vec![0..4, 6..7]);
        assert_ne!(standing(&after, Reference::Region).unwrap(), stood);
        let moved = source(&buffer, 0, vec![0..4, 6..8]);
        assert_ne!(standing(&moved, Reference::Region).unwrap(), stood);
    }

    #[test]
    fn a_debugged_program_gives_what_was_put_together_or_says_why_not() {
        let buffer = numbered(9);
        let handed = |said: &str, text: &str| Handed {
            said: said.into(),
            text: text.into(),
        };
        let stop = Ok(HandedStop {
            place: Some(excerpt(&buffer, 0..1, None)),
            stack: Ok(handed("1 call", "main  n.rs:1\n")),
            variables: Err("The variables are still asked for"),
        });
        let mut at = source(&buffer, 0, vec![]);
        let why = |at: &Source<'_>, of| standing(at, of).unwrap_err().to_string();
        assert_eq!(
            why(&at, Reference::Stack),
            "No program is debugged in the project of n.rs"
        );
        at.stopped = Some((7, &stop));
        assert_eq!(
            why(&at, Reference::Variables),
            "The variables are still asked for"
        );
        let stands = standing(&at, Reference::Stack).unwrap();
        assert_eq!(preview(&at, Reference::Stack, &stands).0, "main  n.rs:1\n");
        let given = referred(&at, Reference::Stack, false, ROOM).unwrap();
        let [SendPart::Stopped(sent)] = &given.parts[..] else {
            panic!("{given:?}");
        };
        assert_eq!(sent.text.as_deref(), Some("main  n.rs:1\n"));
        assert!(referred(&at, Reference::Stack, false, 3).is_err());
        // Another change of what the debugger told is another thing, whatever is said of it.
        at.stopped = Some((8, &stop));
        assert_ne!(standing(&at, Reference::Stack).unwrap(), stands);
    }

    #[test]
    fn each_region_is_an_excerpt() {
        let buffer = numbered(9);
        // The first ends at a line's start, which it leaves out.
        let at = source(&buffer, 0, vec![0..4, 6..7]);
        let got = referred(&at, Reference::Region, false, ROOM).unwrap();
        assert_eq!(lines(&got), [(1, 2, Some("1\n2\n")), (4, 4, Some("4"))]);
    }

    #[test]
    fn text_past_the_room_is_refused_and_its_place_is_not() {
        let buffer = Buffer::from_text("n.rs", &"x".repeat(ROOM + 1));
        let at = source(&buffer, 0, vec![]);
        let why = referred(&at, Reference::Cursor, false, ROOM).unwrap_err();
        assert_eq!(
            why.to_string(),
            "That is 65 KiB; the message has room for 64 KiB"
        );
        let place = referred(&at, Reference::Cursor, true, ROOM).unwrap();
        assert_eq!(lines(&place), [(1, 1, None)]);
        assert!(referred(&at, Reference::Cursor, false, ROOM + 1).is_ok());
    }

    #[test]
    fn a_buffer_that_may_hold_secrets_gives_its_place_only() {
        let mut buffer = Buffer::visiting("/work/.env".into());
        assert!(buffer.is_secret(), "judged by its name");
        buffer = with_error(buffer);
        let at = source(&buffer, 0, std::iter::once(0..1).collect());
        for reference in [Reference::Region, Reference::Diagnostics] {
            match referred(&at, reference, false, ROOM) {
                Ok(got) => assert_eq!(lines(&got)[0].2, None),
                Err(why) => assert_eq!(
                    why.to_string(),
                    ".env may hold secrets: its diagnostics are not given"
                ),
            }
        }
    }

    fn with_error(buffer: Buffer) -> Buffer {
        diagnosed(buffer, &[(0..0, Severity::Error, "bad")])
    }

    fn diagnosed(mut buffer: Buffer, of: &[(Range<usize>, Severity, &str)]) -> Buffer {
        let entries = of.iter().map(|&(ref range, severity, message)| New {
            range: range.clone(),
            severity,
            tags: Tags::default(),
            source: "",
            code: "",
            message,
        });
        buffer.set_followed(true);
        let set = Diagnostics::new("server", entries, buffer.text().len());
        let revision = buffer.revision();
        buffer.take_diagnostics(revision, set);
        buffer
    }

    /// The list's text and colours are those of what goes, and no more.
    #[test]
    fn the_preview_is_the_text_that_goes_with_a_run_for_each_byte() {
        let buffer = numbered(9);
        let at = source(&buffer, 8, vec![0..4, 6..7]);
        for (reference, text) in [
            (Reference::Cursor, "2\n3\n4\n5\n6\n7\n8\n"),
            (Reference::Region, "1\n2\n\n4"),
        ] {
            let stands = standing(&at, reference).unwrap();
            let (shown, runs) = preview(&at, reference, &stands);
            assert_eq!(shown.trim_end(), text.trim_end());
            assert_eq!(runs.iter().map(|(len, _)| len).sum::<usize>(), shown.len());
        }
        let long = Buffer::from_text("n.rs", &"あ".repeat(PREVIEW));
        let at = source(&long, 0, std::iter::once(0..long.text().len()).collect());
        let stands = standing(&at, Reference::Region).unwrap();
        let (shown, _) = preview(&at, Reference::Region, &stands);
        assert_eq!(shown.len(), PREVIEW / 3 * 3);
        let secret = Buffer::visiting("/work/.env".into());
        let at = source(&secret, 0, std::iter::once(0..0).collect());
        if let Ok(stands) = standing(&at, Reference::Region) {
            assert_eq!(preview(&at, Reference::Region, &stands).0, "");
        }
    }

    #[test]
    fn errors_come_before_warnings_and_the_rest_is_counted() {
        let mut of = vec![
            (0..1, Severity::Hint, "hint"),
            (0..1, Severity::Information, "information"),
        ];
        of.extend((0..MAX_DIAGNOSTICS).map(|_| (2..3, Severity::Warning, "unused\nmore")));
        of.push((4..5, Severity::Error, "bad"));
        let buffer = diagnosed(numbered(9), &of);
        let at = source(&buffer, 0, vec![]);
        let got = referred(&at, Reference::Diagnostics, false, ROOM).unwrap();
        let [SendPart::Diagnostics(sent)] = &got.parts[..] else {
            panic!("{got:?}");
        };
        assert_eq!((sent.len(), got.more), (MAX_DIAGNOSTICS, 1));
        assert_eq!((sent[0].line, sent[0].message.as_str()), (3, "bad"));
        assert_eq!((sent[1].line, sent[1].message.as_str()), (2, "unused"));
        let hints = diagnosed(numbered(9), &of[..2]);
        let why = referred(
            &source(&hints, 0, vec![]),
            Reference::Diagnostics,
            false,
            ROOM,
        );
        assert_eq!(
            why.unwrap_err().to_string(),
            "No errors or warnings in n.rs"
        );
    }
}
