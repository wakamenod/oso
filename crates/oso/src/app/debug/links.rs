//! Whether a program of macOS uses Objective-C (ADR 0371), told by its file: it names the libraries that it loads.
//!
//! Must not depend on: the editor's state, or a process: nothing is run, and LLDB is not asked.
//!
//! - Only the file's first bytes are read, and a file that is not as expected is one that does not.
//! - A program that gets Objective-C through a library of its own alone is not told.

use std::fs::File;
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::Path;

/// The library that every program with objects of Objective-C loads; Swift's do too.
const RUNTIME: &[u8] = b"/usr/lib/libobjc.A.dylib";
/// What a file for one kind of processor begins with, and one for several, whose numbers stand the other way round.
const ONE: u32 = 0xfeed_facf;
const SEVERAL: u32 = 0xcafe_babe;
/// How long the start of each is, and how long what the second says of each processor's part.
const HEAD: usize = 32;
const PART: usize = 20;
/// The most parts looked at, and the most bytes that say what one loads.
const PARTS_MAX: usize = 8;
const SAID_MAX: usize = 64 * 1024;
/// The entries that name a library: one that is needed, one that may be missing, and one that is handed on.
const LOADS: [u32; 3] = [0xc, 0x8000_0018, 0x8000_001f];

/// Whether the program at `path` loads the runtime of Objective-C. It reads the disk.
pub(super) fn uses_objc(path: &Path) -> bool {
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    parts(&mut file)
        .into_iter()
        .any(|at| loads(&mut file, at).is_some_and(|said| names_it(&said)))
}

/// Where the program for each processor begins in the file.
fn parts(file: &mut File) -> Vec<u64> {
    let Some(head) = read(file, 0, 8) else {
        return Vec::new();
    };
    if number(&head, 0) == Some(ONE) {
        return vec![0];
    }
    let big = |bytes: &[u8], at: usize| number(bytes, at).map(u32::swap_bytes);
    if big(&head, 0) != Some(SEVERAL) {
        return Vec::new();
    }
    let count = big(&head, 4)
        .map_or(0, |count| count as usize)
        .min(PARTS_MAX);
    let told = read(file, 8, count * PART).unwrap_or_default();
    told.chunks_exact(PART)
        .filter_map(|part| big(part, 8))
        .map(u64::from)
        .collect()
}

/// What the program at `at` in the file says that it is made of, its libraries among it.
fn loads(file: &mut File, at: u64) -> Option<Vec<u8>> {
    let head = read(file, at, HEAD)?;
    let long = number(&head, 20)? as usize;
    (number(&head, 0) == Some(ONE) && long <= SAID_MAX).then_some(())?;
    read(file, at + HEAD as u64, long)
}

/// Whether one of the entries `said` names the runtime.
fn names_it(mut said: &[u8]) -> bool {
    while let (Some(kind), Some(long)) = (number(said, 0), number(said, 4)) {
        let long = long as usize;
        if long < 8 || long > said.len() {
            return false;
        }
        let (entry, rest) = said.split_at(long);
        said = rest;
        let name = number(entry, 8).and_then(|at| entry.get(at as usize..));
        if LOADS.contains(&kind)
            && name.is_some_and(|name| name.split(|byte| *byte == 0).next() == Some(RUNTIME))
        {
            return true;
        }
    }
    false
}

/// The number at `at`, as this kind of processor writes it.
fn number(bytes: &[u8], at: usize) -> Option<u32> {
    let bytes = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

/// `long` bytes of `file` from `at`, or `None` if it has fewer.
fn read(file: &mut File, at: u64, long: usize) -> Option<Vec<u8>> {
    let mut bytes = vec![0; long];
    file.seek(SeekFrom::Start(at)).ok()?;
    file.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

#[cfg(test)]
mod tests;
