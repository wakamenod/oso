//! One line of Claude Code's transcript of a conversation, `<projects>/<slug>/<id>.jsonl`, read
//! for a native session's earlier turns (ADR 0165, step 5): first what places it in the
//! conversation, read without decoding, then, for the lines shown, what it says.
//!
//! Must not depend on: files, threads or the UI; plain functions over a line's bytes.
//!
//! - A line of the conversation starts `{"parentUuid":`; any other is the CLI's own record,
//!   such as the account a session ran as, and is never read further. Of a line of the
//!   conversation, only its top-level fields are read first, by their brackets and quotes:
//!   an attachment, which may hold the account's details or a system prompt, is placed in
//!   the conversation and never decoded.
//! - A user or assistant line's `message` is the stream's, read by `messages` as the stream's
//!   is: the transcript's `toolUseResult` and `thinkingDurationMs` are the stream's
//!   `tool_use_result` and `thinking_duration_ms`.
//! - A message is the person's only where the transcript marks it so: sent by oso or typed in
//!   the TUI (its `promptSource`), not the CLI's own (`isMeta`), and from a person (its
//!   `origin`, where it says one). A message from another session is its own row (ADR 0200),
//!   by the line's `turnOrigin` or `origin`, never its text; anything else a user line says is
//!   what the stream's replay of it would show.
//! - One from another session that came while a turn ran is an attachment, `queued_command`
//!   with a `peer` origin: of an attachment only its `type`, `commandMode` and `origin` are
//!   placed, and of such a one only its `origin`, its `source_uuid` (the id its replay had
//!   live) and the line's `uuid` decoded.
//! - One of the person's that a turn read as it ran is a `queued_command` too, which says no
//!   `origin` (measured, CLI 2.1.358): one of `commandMode` `prompt` and `rowSource` `local`, each
//!   exactly so. The CLI may write another's words in that form, which nothing here could tell.
//!   Of such a one only its `prompt`, if that is a string, and the two ids are decoded.
//! - One that came another way is from claude.ai (ADR 0181): what oso sends has no `origin` and
//!   no `clientPlatform` (measured, CLI 2.1.330), so one sent as oso's are (`sdk`) with an
//!   `origin`, or of any source with a `clientPlatform`, is. It is never the person's here.

use std::ops::Range;
use std::path::PathBuf;

use serde_json::{Map, Value};

use super::messages::{assistant, user};
use super::peer;
use super::string;
use crate::sessions::driver::event::Message;
use crate::sessions::driver::event::images::Images;
use crate::sessions::driver::event::incoming::{Incoming, Peer};
use crate::sessions::history::scan::fields;
use crate::sessions::transcripts::MAX_CWD;

/// How every line of the conversation starts.
pub const MESSAGE_START: &[u8] = b"{\"parentUuid\":";

/// The longest id read, in bytes; a longer one is none.
pub const MAX_ID: usize = 64;

/// The prompt sources of a message the person sent: through oso, or typed in the TUI.
const PERSON: [&str; 4] = ["sdk", "typed", "queued", "suggestion_accepted"];

/// The prompt source of what oso sends, which a message from claude.ai has too.
const SENT: &str = "sdk";

/// The transcript's names for fields the stream names otherwise.
const RENAMED: [(&str, &str); 4] = [
    ("toolUseResult", "tool_use_result"),
    ("toolDenialKind", "non_execution_kind"),
    ("toolCallEnded", "call_ended"),
    ("thinkingDurationMs", "thinking_duration_ms"),
];

/// What a line of the conversation shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shows {
    /// A message the person sent.
    Prompt,
    /// A message the person sent that a turn read as it ran (ADR 0303).
    Steered,
    /// A message from another session, also one queued while a turn ran (ADR 0200).
    Peer,
    /// A message from claude.ai.
    Remote,
    /// Any other user or assistant message.
    Message,
    /// The conversation was compacted.
    Compacted,
    /// Nothing: an attachment but one queued from another session or by the person, a
    /// compaction's summary or another system line.
    Nothing,
}

impl Shows {
    /// Whether it starts a turn of the person's: their message, or one from claude.ai. One from
    /// another session starts a turn too, but not one a cut of the rows may start at, nor one
    /// counted as left out before them (ADR 0165, Q5-2); nor one read while a turn ran.
    pub fn starts_turn(self) -> bool {
        matches!(self, Self::Prompt | Self::Remote)
    }
}

/// Where a line is in the conversation, and what it shows, read without decoding it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Head {
    pub uuid: String,
    /// The line it follows: its parent, or across a compaction the line before it.
    pub parent: Option<String>,
    pub shows: Shows,
    /// Another id the session's rows may know it by: of a message queued while a turn ran, the id
    /// its replay had on the stream, which its attachment's line does not (ADR 0200).
    pub alias: Option<String>,
}

/// What a line shown says.
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    /// A message the person sent: its text, its line's id and its pictures.
    Prompt {
        text: String,
        uuid: Option<String>,
        images: Images,
    },
    /// A message the person sent that a turn read as it ran: its text and its line's id.
    Steered {
        text: String,
        uuid: Option<String>,
    },
    /// A message from another session, and its line's id.
    Peer {
        peer: Peer,
        uuid: Option<String>,
    },
    /// A message from claude.ai: its text and its line's id.
    Remote {
        text: String,
        uuid: Option<String>,
    },
    /// Tool results, or a message that is not the person's.
    User(Incoming),
    Assistant(Message),
    Compacted {
        pre: Option<u64>,
        post: Option<u64>,
        uuid: Option<String>,
    },
}

/// A line that is not one JSON object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unreadable;

/// Where `line`, one line of a transcript without its `\n`, is in the conversation: `None`
/// for a line that is not of the conversation, has no id, or is of a side chain.
///
/// # Errors
///
/// A line of the conversation whose fields do not read, such as one nested too deep.
pub fn head(line: &[u8]) -> Result<Option<Head>, Unreadable> {
    if !line.starts_with(MESSAGE_START) {
        return Ok(None);
    }
    let [
        kind,
        subtype,
        uuid,
        parent,
        logical,
        side,
        meta,
        compact,
        source,
        turn,
        origin,
        platform,
        attachment,
    ] = fields(
        line,
        [
            "type",
            "subtype",
            "uuid",
            "parentUuid",
            "logicalParentUuid",
            "isSidechain",
            "isMeta",
            "isCompactSummary",
            "promptSource",
            "turnOrigin",
            "origin",
            "clientPlatform",
            "attachment",
        ],
    );
    let value = |range: Option<Range<usize>>| range.map(|range| &line[range]);
    let yes = |range| value(range) == Some(b"true".as_slice());
    // Every line of the conversation has a type: none read means none of its fields did.
    if kind.is_none() {
        return Err(Unreadable);
    }
    let Some(uuid) = value(uuid).and_then(short) else {
        return Ok(None);
    };
    if yes(side) {
        return Ok(None);
    }
    let mut alias = None;
    let shows = match value(kind) {
        Some(b"\"assistant\"") => Shows::Message,
        Some(b"\"system\"") => match value(subtype).and_then(short).as_deref() {
            Some("compact_boundary") => Shows::Compacted,
            _ => Shows::Nothing,
        },
        Some(b"\"user\"") if yes(compact) => Shows::Nothing,
        Some(b"\"user\"") => user_shows(
            yes(meta),
            [source, turn, origin, platform].map(|range| {
                let said: Option<&[u8]> = value(range);
                said.filter(|value| *value != b"null")
            }),
        ),
        Some(b"\"attachment\"") => match queued(value(attachment)) {
            Some((shows, source)) => {
                alias = source;
                shows
            }
            None => Shows::Nothing,
        },
        _ => Shows::Nothing,
    };
    let parent = value(parent)
        .and_then(short)
        .or_else(|| value(logical).and_then(short));
    Ok(Some(Head {
        uuid,
        parent,
        shows,
        alias,
    }))
}

/// What a user line shows, the CLI's own if `meta`, by its `promptSource`, `turnOrigin`, `origin`
/// and `clientPlatform`, each where it says one.
fn user_shows(meta: bool, [source, turn, origin, platform]: [Option<&[u8]>; 4]) -> Shows {
    let (has_origin, has_platform) = (origin.is_some(), platform.is_some());
    let origin = origin
        .and_then(|origin| value_of(origin, "kind"))
        .and_then(short);
    if turn.and_then(short).as_deref() == Some("peer") || origin.as_deref() == Some("peer") {
        return Shows::Peer;
    }
    let source = source.and_then(short).unwrap_or_default();
    let person = !meta
        && PERSON.contains(&source.as_str())
        && origin.as_deref().is_none_or(|origin| origin == "human");
    match person {
        false => Shows::Message,
        true if has_platform || (source == SENT && has_origin) => Shows::Remote,
        true => Shows::Prompt,
    }
}

/// Whose message queued while a turn ran an attachment, `attachment` its value's bytes, is:
/// another session's (ADR 0200) by its `origin`'s `kind`, or the person's (ADR 0303) by having no
/// `origin` and its `rowSource`; both by its `type` and `commandMode`, each exactly as the CLI
/// writes it. With it, the id its replay had, its `source_uuid`, if it reads.
fn queued(attachment: Option<&[u8]>) -> Option<(Shows, Option<String>)> {
    let attachment = attachment?;
    let [kind, mode, origin, row, source] = fields(
        attachment,
        ["type", "commandMode", "origin", "rowSource", "source_uuid"],
    );
    let value = |range: Option<Range<usize>>| range.map(|range| &attachment[range]);
    if value(kind) != Some(b"\"queued_command\"".as_slice())
        || value(mode) != Some(b"\"prompt\"".as_slice())
    {
        return None;
    }
    let shows = match value(origin) {
        Some(origin) if value_of(origin, "kind") == Some(b"\"peer\"".as_slice()) => Shows::Peer,
        None if value(row) == Some(b"\"local\"".as_slice()) => Shows::Steered,
        _ => return None,
    };
    Some((shows, value(source).and_then(short)))
}

/// The directory a line of the conversation says it ran in, if it says one.
pub fn cwd(line: &[u8]) -> Option<PathBuf> {
    if !line.starts_with(MESSAGE_START) {
        return None;
    }
    let [cwd] = fields(line, ["cwd"]);
    let cwd = &line[cwd?];
    if cwd.len() > MAX_CWD + 2 {
        return None;
    }
    serde_json::from_slice::<String>(cwd)
        .ok()
        .map(PathBuf::from)
}

/// When `line`, a line of the conversation, was written, in milliseconds since the epoch, as its
/// `timestamp` says it in UTC, `2026-11-15T15:36:29.287Z`: none for any other form.
pub fn written(line: &[u8]) -> Option<u64> {
    let [timestamp] = fields(line, ["timestamp"]);
    let value = &line[timestamp?];
    let text = value.strip_prefix(b"\"")?.strip_suffix(b"\"")?;
    millis_of(std::str::from_utf8(text).ok()?)
}

/// `text`, a time as `YYYY-MM-DDTHH:MM:SS`, then `.` and up to 9 digits or none, then `Z`, in
/// milliseconds since the epoch: none for another form, or a time before the epoch.
fn millis_of(text: &str) -> Option<u64> {
    let text = text.strip_suffix('Z')?;
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    let digits = |range: Range<usize>| -> Option<u64> {
        let part = whole.get(range)?;
        part.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| part.parse().ok())?
    };
    let marks = (whole.as_bytes().iter())
        .enumerate()
        .filter(|(at, _)| [4, 7, 10, 13, 16].contains(at));
    let marked = marks.map(|(_, mark)| *mark).eq(*b"--T::");
    if whole.len() != 19
        || !marked
        || fraction.len() > 9
        || !fraction.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let (hour, minute, second) = (digits(11..13)?, digits(14..16)?, digits(17..19)?);
    if hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let month = u8::try_from(digits(5..7)?).ok()?;
    let day = u8::try_from(digits(8..10)?).ok()?;
    let date = oso_core::date::Date::new(i64::try_from(digits(0..4)?).ok()?, month, day)?;
    let days = u64::try_from(date.days()).ok()?;
    let millis = (fraction.bytes().chain(std::iter::repeat(b'0')).take(3))
        .fold(0, |millis, digit| millis * 10 + u64::from(digit - b'0'));
    Some(((days * 24 + hour) * 60 + minute) * 60_000 + second * 1000 + millis)
}

/// What `line`, placed by [`head`] as showing `shows`, says: `None` when it shows nothing.
///
/// # Errors
///
/// A line that is not one JSON object.
pub fn said(line: &[u8], shows: Shows) -> Result<Option<Said>, Unreadable> {
    // Never decoded: an attachment may hold the account's details.
    if shows == Shows::Nothing {
        return Ok(None);
    }
    // One queued: its origin alone is decoded, or of the person's its text.
    if matches!(shows, Shows::Peer | Shows::Steered) {
        let [kind, attachment, uuid] = fields(line, ["type", "attachment", "uuid"]);
        if kind.map(|kind| &line[kind]) == Some(b"\"attachment\"".as_slice()) {
            return Ok(queued_said(line, shows, attachment, uuid));
        }
        if shows == Shows::Steered {
            return Ok(None);
        }
    }
    let Ok(Value::Object(mut object)) = serde_json::from_slice::<Value>(line) else {
        return Err(Unreadable);
    };
    for (from, to) in RENAMED {
        if let Some(value) = object.remove(from) {
            object.insert(to.to_owned(), value);
        }
    }
    Ok(match shows {
        Shows::Compacted => Some(compacted(&object)),
        Shows::Message if string(&object, "type") == "assistant" => {
            assistant(&object).map(Said::Assistant)
        }
        Shows::Message => user(&object).map(Said::User),
        // A prompt of pictures alone shows them under an empty one (ADR 0231, step 8).
        Shows::Prompt => user(&object).and_then(|user| {
            let images = user.images.map(|images| *images).unwrap_or_default();
            let text = user
                .text
                .or_else(|| (!images.is_empty()).then(String::new))?;
            Some(Said::Prompt {
                text,
                uuid: user.uuid,
                images,
            })
        }),
        Shows::Remote => user(&object)
            .and_then(|user| Some((user.text?, user.uuid)))
            .map(|(text, uuid)| Said::Remote { text, uuid }),
        Shows::Peer => user(&object).and_then(|user| {
            // Tool results are what they are, whatever the line's marks.
            if !user.results.is_empty() {
                return Some(Said::User(user));
            }
            let peer = match user.peer {
                Some(peer) => peer,
                None => peer::from_text(user.text.as_deref()?),
            };
            Some(Said::Peer {
                peer,
                uuid: user.uuid,
            })
        }),
        // Of an attachment alone, above.
        Shows::Steered | Shows::Nothing => None,
    })
}

/// A message queued while a turn ran, placed as showing `placed`, `line` its attachment's line and
/// `attachment` and `uuid` where their values are: of another session's only its `origin` is
/// decoded, of the person's only its `prompt`.
fn queued_said(
    line: &[u8],
    placed: Shows,
    attachment: Option<Range<usize>>,
    uuid: Option<Range<usize>>,
) -> Option<Said> {
    let attachment = &line[attachment?];
    // Placed as one, but read again: the line may not be the one placed.
    queued(Some(attachment)).filter(|(shows, _)| *shows == placed)?;
    let uuid = uuid.and_then(|uuid| short(&line[uuid]));
    let [origin, prompt] = fields(attachment, ["origin", "prompt"]);
    if placed == Shows::Steered {
        let text = serde_json::from_slice::<String>(&attachment[prompt?]).ok()?;
        return Some(Said::Steered { text, uuid });
    }
    let origin = serde_json::from_slice::<Value>(&attachment[origin?]).ok()?;
    Some(Said::Peer {
        peer: peer::of(Some(&origin), None)?,
        uuid,
    })
}

fn compacted(object: &Map<String, Value>) -> Said {
    let meta = object.get("compactMetadata").and_then(Value::as_object);
    let number = |key| meta.and_then(|meta| meta.get(key)).and_then(Value::as_u64);
    Said::Compacted {
        pre: number("preTokens"),
        post: number("postTokens"),
        uuid: Some(string(object, "uuid")).filter(|id| !id.is_empty()),
    }
}

/// The value of `key` at the top level of the JSON object `object`, by its bytes.
fn value_of<'a>(object: &'a [u8], key: &str) -> Option<&'a [u8]> {
    let [range] = fields(object, [key]);
    range.map(|range| &object[range])
}

/// The string a short JSON string's bytes, quotes included, hold: none past [`MAX_ID`] or
/// when empty.
fn short(value: &[u8]) -> Option<String> {
    if value.first() != Some(&b'"') || value.len() > MAX_ID + 2 {
        return None;
    }
    serde_json::from_slice::<String>(value)
        .ok()
        .filter(|text| !text.is_empty())
}

#[cfg(test)]
mod tests;
