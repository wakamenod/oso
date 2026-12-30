//! Tests of which open files' texts are kept as those a program was built from, and their bound
//! (ADR 0371).
//!
//! Must not depend on: the host's threads or files.

use std::path::PathBuf;

use super::*;
use crate::buffer::{Baseline, Buffer, BufferId, FileStamp, Unplaced};
use crate::display_map::TabWidth;
use crate::load::decode_all;

pub(super) fn open(editor: &mut Editor, path: &str, text: &str) -> BufferId {
    let mut buffer = Buffer::visiting(PathBuf::from(path));
    buffer.apply_load(decode_all(text.as_bytes(), TabWidth::default()));
    buffer.judge_secret(Some(&[PathBuf::from(path)]));
    buffer.set_baseline(Baseline {
        location: PathBuf::from(path),
        file: Some(STAMP),
    });
    editor.add_buffer(buffer)
}

pub(super) const STAMP: FileStamp = FileStamp {
    modified: std::time::UNIX_EPOCH,
    len: 1,
    mode: 0,
    identity: None,
};

/// Keeps the texts of `root` and says that their files were the same all through the build.
fn keep(editor: &mut Editor, root: &str) {
    let same = DiskState::File(STAMP);
    let seen: Vec<_> = (editor.keep_built_texts(Path::new(root)).into_iter())
        .map(|file| (file, same, same))
        .collect();
    editor.built_files_seen(&seen);
}

pub(super) fn first_line(editor: &Editor, id: BufferId) -> Result<usize, Unplaced> {
    editor.buffer(id).unwrap().lines_as_built(&[0])[0]
}

#[test]
fn the_open_files_of_the_root_are_kept_and_let_go() {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", "scratch"));
    let ours = open(&mut editor, "/w/a.rs", "a\n");
    let secret = open(&mut editor, "/w/.env", "a\n");
    let other = open(&mut editor, "/v/a.rs", "a\n");
    keep(&mut editor, "/w");
    let later = open(&mut editor, "/w/b.rs", "a\n");
    assert_eq!(first_line(&editor, ours), Ok(0));
    assert_eq!(first_line(&editor, secret), Err(Unplaced::Secret));
    assert_eq!(first_line(&editor, other), Err(Unplaced::NoText));
    assert_eq!(first_line(&editor, later), Err(Unplaced::NoText));
    keep(&mut editor, "/v");
    editor.forget_built_texts(Path::new("/w"));
    assert_eq!(first_line(&editor, ours), Err(Unplaced::NoText));
    assert_eq!(first_line(&editor, secret), Err(Unplaced::NoText));
    assert_eq!(first_line(&editor, other), Ok(0));
}

#[test]
fn all_the_texts_together_have_a_bound_of_files_and_of_bytes() {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", "scratch"));
    let files: Vec<BufferId> = (0..=MAX_FILES)
        .map(|n| open(&mut editor, &format!("/w/{n}.rs"), "a\n"))
        .collect();
    keep(&mut editor, "/w");
    assert_eq!(first_line(&editor, files[MAX_FILES - 1]), Ok(0));
    assert_eq!(first_line(&editor, files[MAX_FILES]), Err(Unplaced::NoRoom));
    // Those of another root count too, and make room once they are let go.
    let other = open(&mut editor, "/v/a.rs", "a\n");
    keep(&mut editor, "/v");
    assert_eq!(first_line(&editor, other), Err(Unplaced::NoRoom));
    editor.forget_built_texts(Path::new("/w"));
    let large = "a\n".repeat(4 << 20);
    let more: Vec<BufferId> = (0..8)
        .map(|n| open(&mut editor, &format!("/v/{n}.rs"), &large))
        .collect();
    keep(&mut editor, "/v");
    assert_eq!(first_line(&editor, other), Ok(0));
    assert_eq!(first_line(&editor, more[6]), Ok(0));
    assert_eq!(
        first_line(&editor, more[7]),
        Err(Unplaced::NoRoom),
        "two bytes past 64 MiB"
    );
}

#[test]
fn a_file_is_looked_at_where_it_is_and_only_what_was_the_same_is_used() {
    let mut editor = Editor::with_buffer(Buffer::from_text("t", "scratch"));
    let (one, two) = (
        open(&mut editor, "/w/a.rs", "a\n"),
        open(&mut editor, "/w/b.rs", "a\n"),
    );
    let three = open(&mut editor, "/w/c.rs", "a\n");
    let files = editor.keep_built_texts(Path::new("/w"));
    let places: Vec<_> = files
        .iter()
        .map(|file| file.location.to_str().unwrap())
        .collect();
    assert_eq!(places, ["/w/a.rs", "/w/b.rs", "/w/c.rs"]);
    let same = DiskState::File(STAMP);
    editor.built_files_seen(&[
        (files[0].clone(), same, same),
        (files[1].clone(), same, DiskState::Gone),
    ]);
    assert_eq!(first_line(&editor, one), Ok(0));
    assert_eq!(first_line(&editor, two), Err(Unplaced::OnDisk));
    assert_eq!(first_line(&editor, three), Err(Unplaced::Unchecked));
}
