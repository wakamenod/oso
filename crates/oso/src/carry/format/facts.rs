//! What a carried buffer's entry says of its file beside its item (ADR 0055): its line ending,
//! byte order mark, baseline and stamps, written and read back checked.
//!
//! Must not depend on: `app` or the file system; these are values.

use std::path::Path;
use std::time::{Duration, SystemTime};

use oso_core::buffer::{Baseline, FileFacts, FileStamp};
use oso_core::decode::{FileInfo, LineEnding};
use serde_json::{Map, Value, json};

use super::{flag, optional_path, u64_of};

/// What a carried buffer's entry says beside its item. An error if a path is not UTF-8.
pub fn facts_state(item: usize, facts: &FileFacts) -> Result<Value, String> {
    Ok(json!({
        "item": item,
        "bom": facts.info.bom,
        "line_ending": match facts.info.line_ending {
            LineEnding::Lf => "lf",
            LineEnding::Crlf => "crlf",
        },
        "binary": facts.info.binary,
        "baseline": match &facts.baseline {
            None => Value::Null,
            Some(baseline) => json!({
                "location": utf8(&baseline.location)?,
                "file": baseline.file.map(stamp_state),
            }),
        },
        "changed_on_disk": facts.changed_on_disk,
        "save_over": facts.save_over.map(stamp_state),
        "own_spelling": facts.own_spelling.as_deref().map(utf8).transpose()?,
    }))
}

fn utf8(path: &Path) -> Result<&str, String> {
    path.to_str().ok_or_else(|| {
        format!(
            "cannot hand over a path that is not UTF-8: {}",
            path.display()
        )
    })
}

fn stamp_state(stamp: FileStamp) -> Value {
    let (before_epoch, since) = match stamp.modified.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(since) => (false, since),
        Err(e) => (true, e.duration()),
    };
    json!({
        "secs": since.as_secs(),
        "nanos": since.subsec_nanos(),
        "before_epoch": before_epoch,
        "len": stamp.len,
        "mode": stamp.mode,
        "identity": stamp.identity.map(|(device, inode)| json!([device, inode])),
    })
}

pub(super) fn parse_facts(text: &Map<String, Value>) -> Result<FileFacts, String> {
    let line_ending = match text.get("line_ending").and_then(Value::as_str) {
        Some("lf") => LineEnding::Lf,
        Some("crlf") => LineEnding::Crlf,
        _ => return Err("a buffer's line ending is not understood".into()),
    };
    let baseline = match text.get("baseline") {
        None | Some(Value::Null) => None,
        Some(Value::Object(baseline)) => Some(Baseline {
            location: optional_path(baseline, "location")?.ok_or("a baseline has no location")?,
            file: optional_stamp(baseline, "file")?,
        }),
        Some(_) => return Err("a buffer's baseline is not an object".into()),
    };
    Ok(FileFacts {
        info: FileInfo {
            bom: flag(text, "bom")?,
            line_ending,
            binary: flag(text, "binary")?,
            ..FileInfo::default()
        },
        baseline,
        changed_on_disk: flag(text, "changed_on_disk")?,
        save_over: optional_stamp(text, "save_over")?,
        own_spelling: optional_path(text, "own_spelling")?,
    })
}

fn optional_stamp(object: &Map<String, Value>, name: &str) -> Result<Option<FileStamp>, String> {
    let stamp = match object.get(name) {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::Object(stamp)) => stamp,
        Some(_) => return Err(format!("{name} is not a file stamp")),
    };
    let since = Duration::new(
        u64_of(stamp, "secs")?,
        u32::try_from(u64_of(stamp, "nanos")?)
            .ok()
            .filter(|&nanos| nanos < 1_000_000_000)
            .ok_or("a stamp's nanos are not a fraction")?,
    );
    let modified = if flag(stamp, "before_epoch")? {
        SystemTime::UNIX_EPOCH.checked_sub(since)
    } else {
        SystemTime::UNIX_EPOCH.checked_add(since)
    }
    .ok_or("a stamp's time is out of range")?;
    let identity = match stamp.get("identity") {
        None | Some(Value::Null) => None,
        Some(identity) => match identity.as_array().map(Vec::as_slice) {
            Some([device, inode]) => device.as_u64().zip(inode.as_u64()),
            _ => None,
        }
        .map(Some)
        .ok_or("a stamp's identity is not a device and an inode")?,
    };
    Ok(Some(FileStamp {
        identity,
        modified,
        len: u64_of(stamp, "len")?,
        mode: u32::try_from(u64_of(stamp, "mode")?).map_err(|_| "a stamp's mode is too large")?,
    }))
}
