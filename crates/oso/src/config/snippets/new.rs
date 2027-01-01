//! A new snippet of the person's own (ADR 0383): where its file goes, what of the selected text is in
//! it, and which folders its save may make.
//!
//! Must not depend on: `app` or the file system; paths and text in, paths and text out.

use std::path::{Path, PathBuf};

use oso_core::buffer::Mode;

use super::super::modes::MODES;
use super::look::{FILE_BYTES_MAX, FOLDER, names_a_word};
use super::{head_of, mode_named};

/// Where the file of the snippet typed as `word` in `mode` goes, beside `config_file`, and its name to
/// say, `rust/tfn`.
///
/// # Errors
///
/// If `word` is no name for a file: what to do instead.
pub fn place(config_file: &Path, mode: Mode, word: &str) -> Result<(PathBuf, String), String> {
    if word.is_empty() {
        return Err("A snippet needs a word to type for it".into());
    }
    if !names_a_word(word) {
        return Err(
            "The word names the file: up to 64 letters, digits, _ and -. For another, put word = \"...\" above a line --- in the file"
                .into(),
        );
    }
    let language = (MODES.iter()).find(|(_, known)| *known == mode);
    let (Some(beside), Some((language, _))) = (config_file.parent(), language) else {
        return Err("No snippet can be made for this buffer".into());
    };
    let name = format!("{language}/{word}");
    Ok((beside.join(FOLDER).join(language).join(word), name))
}

/// The folders that the save of `file` may make if they are not there, the outer one first: the one
/// `config_file` is in, the one for snippets in it, and one language's directly in that. None for any
/// other file.
pub fn folders(config_file: &Path, file: &Path) -> Vec<PathBuf> {
    let (Some(beside), Some(holds)) = (config_file.parent(), file.parent()) else {
        return Vec::new();
    };
    let all = beside.join(FOLDER);
    if holds == all {
        return vec![beside.to_path_buf(), all];
    }
    let language = holds.file_name().and_then(|name| name.to_str());
    if holds.parent() == Some(all.as_path()) && language.and_then(mode_named).is_some() {
        return vec![beside.to_path_buf(), all, holds.to_path_buf()];
    }
    Vec::new()
}

/// What the file has at first: `selected`, which gives the same text when it is put in, without the
/// indentation that all its lines have.
///
/// # Errors
///
/// If it is longer than a snippet may be.
pub fn text_of(selected: &str) -> Result<String, String> {
    let selected = selected.replace("\r\n", "\n");
    let selected = selected.strip_suffix('\n').unwrap_or(&selected);
    if selected.trim().is_empty() {
        return Ok(String::new());
    }
    let mut text = escaped(&unindented(selected));
    text.push('\n');
    // Its own first lines would be read as a head.
    if !head_of(&text).0.is_empty() {
        text.insert_str(0, "description = \"\"\n---\n");
    }
    if text.len() as u64 > FILE_BYTES_MAX {
        return Err(format!(
            "The selected text is longer than a snippet may be, {} KiB",
            FILE_BYTES_MAX >> 10
        ));
    }
    Ok(text)
}

/// `text` with the blanks that each line starts with taken off, as far as they are the same in all; one
/// of blanks alone is empty.
fn unindented(text: &str) -> String {
    let blanks = |line: &str| line.len() - line.trim_start_matches([' ', '\t']).len();
    let mut lines = text.split('\n').filter(|line| !line.trim().is_empty());
    let first = lines.next().unwrap_or("");
    let shared = lines.fold(&first[..blanks(first)], |shared, line| {
        let same = (shared.bytes().zip(line.bytes()))
            .take_while(|(a, b)| a == b)
            .count();
        &shared[..same]
    });
    let lines: Vec<&str> = (text.split('\n'))
        .map(|line| match line.trim().is_empty() {
            true => "",
            false => &line[shared.len()..],
        })
        .collect();
    lines.join("\n")
}

/// `text` with a `\` before each `$`, and before each `\` that would escape what follows it.
fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text.chars().peekable();
    while let Some(c) = rest.next() {
        let escapes = c == '\\' && matches!(rest.peek(), Some('\\' | '$' | '}'));
        if c == '$' || escapes {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests;
