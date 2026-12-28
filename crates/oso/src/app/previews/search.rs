//! Looks through a project's Kotlin files for the annotation classes that stand for previews
//! (ADR 0360), on a thread of its own, `oso-preview-search`.
//!
//! Must not depend on: the editor or processes. It reads the project's files, writes nothing and
//! runs nothing, so it is done in a restricted project too, as a search of one is (ADR 0114).
//!
//! - The files are those of `project-find-file`'s walk, but no link, and none whose name says that
//!   it may hold secrets.
//! - Only a file that says `annotation class` is parsed, those that say `Preview` too first.
//! - Past any limit the look ends with what it has, and says that it was cut.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use oso_core::buffer::Buffer;
use oso_core::rope::Rope;
use oso_platform::file_meta::open_regular_here;
use oso_syntax::{Document, Highlighted, Language, Queries};

use super::own::Classes;
use crate::walk::{self, Limits};

/// The most Kotlin files looked at, the largest of them, and the most that are parsed.
const MAX_FILES: usize = 20_000;
const MAX_FILE: u64 = 1024 * 1024;
const MAX_PARSED: usize = 200;
/// The most annotation classes kept of a project, and the most annotations on them: they are gone
/// through on the UI thread.
const MAX_CLASSES: usize = 1_000;
const MAX_USED: usize = 5_000;
/// How long a look takes at most.
const MAX_TIME: Duration = Duration::from_secs(5);
/// How long one file is parsed before the thread looks whether it is stopped.
const SLICE: Duration = Duration::from_millis(20);

/// The annotation classes of the files that have some, by the files' paths.
#[derive(Debug, Default)]
pub(super) struct Found {
    pub(super) files: BTreeMap<PathBuf, Classes>,
    /// A limit ended the look before it had seen all.
    pub(super) cut: bool,
}

impl Found {
    /// Puts `classes` in as those of the file at `path`, or leaves them out where that is too much.
    pub(super) fn put(&mut self, path: PathBuf, classes: Classes) {
        self.files.remove(&path);
        self.cut |= classes.is_cut();
        let (mut count, mut used) = classes.size();
        for (classes, on_them) in self.files.values().map(Classes::size) {
            count += classes;
            used += on_them;
        }
        if count > MAX_CLASSES || used > MAX_USED {
            self.cut = true;
        } else {
            self.files.insert(path, classes);
        }
    }
}

/// Looks through the project at `root`; `None` once `stop` says so.
pub(super) fn all(root: &Path, stop: &dyn Fn() -> bool) -> Option<Found> {
    within(root, stop, (MAX_FILES, MAX_PARSED, MAX_TIME))
}

fn within(
    root: &Path,
    stop: &dyn Fn() -> bool,
    (max_files, max_parsed, time): (usize, usize, Duration),
) -> Option<Found> {
    let until = Instant::now() + time;
    let late = || Instant::now() >= until;
    let ends = || stop() || late();
    let mut kotlin = Kotlin {
        paths: Vec::new(),
        most: max_files,
        over: false,
    };
    let home = walk::real_home(oso_platform::privacy::home().as_deref());
    let walked = walk::walk_files(root, home.as_deref(), Limits::PROJECT, &ends, &mut kotlin);
    let mut found = Found {
        cut: walked.is_err() || kotlin.over,
        ..Found::default()
    };
    // Those that say no `Preview` are read again after the others.
    let (mut later, mut parsed) = (Vec::new(), 0);
    let mut queries = Queries::new();
    let mut parse = |path: PathBuf, text: &str, found: &mut Found| {
        if parsed == max_parsed {
            found.cut = true;
            return false;
        }
        parsed += 1;
        if let Some(classes) = classes_in(text, &mut queries, &ends) {
            found.put(path, classes);
        }
        true
    };
    for path in kotlin.paths {
        if ends() {
            break;
        }
        let path = root.join(&*path);
        match read(&path) {
            Some(text) if text.contains("Preview") => {
                if !parse(path, &text, &mut found) {
                    break;
                }
            }
            Some(_) => later.push(path),
            None => {}
        }
    }
    for path in later {
        if ends() {
            break;
        }
        if let Some(text) = read(&path)
            && !parse(path, &text, &mut found)
        {
            break;
        }
    }
    found.cut |= late();
    (!stop()).then_some(found)
}

/// The annotation classes of each of `paths`, `None` for one that has none now.
pub(super) fn these(paths: &[PathBuf], stop: &dyn Fn() -> bool) -> Vec<(PathBuf, Option<Classes>)> {
    let mut queries = Queries::new();
    (paths.iter())
        .map(|path| {
            let text = Some(path)
                .filter(|path| is_read(path))
                .and_then(|path| read(path));
            let classes = text.and_then(|text| classes_in(&text, &mut queries, stop));
            (path.clone(), classes)
        })
        .collect()
}

struct Kotlin {
    paths: Vec<Box<str>>,
    most: usize,
    over: bool,
}

impl walk::Visit for Kotlin {
    fn file(&mut self, file: walk::File<'_>) {
        if file.link || !is_read(Path::new(&*file.path)) {
            return;
        }
        if self.paths.len() == self.most {
            self.over = true;
            return;
        }
        self.paths.push(file.path);
    }

    fn lists_links(&self) -> bool {
        false
    }
}

/// Whether the file at `path` is a Kotlin file by its name, and none that may hold secrets.
fn is_read(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension == "kt")
        && !Buffer::name_may_hold_secrets(path)
}

/// The text of the file at `path`, if it can have an annotation class.
fn read(path: &Path) -> Option<String> {
    let (file, meta) = open_regular_here(path).ok()??;
    if meta.len() > MAX_FILE {
        return None;
    }
    let mut text = String::new();
    // It may have grown since.
    let read = file.take(MAX_FILE + 1).read_to_string(&mut text).ok()?;
    let fits = read as u64 <= MAX_FILE && text.contains("annotation class");
    fits.then(|| text.trim_start_matches('\u{feff}').replace("\r\n", "\n"))
}

/// The annotation classes in `text`, `None` if there are none or it could not be parsed.
fn classes_in(text: &str, queries: &mut Queries, stop: &dyn Fn() -> bool) -> Option<Classes> {
    let rope = Rope::from(text);
    let mut document = Document::new(Language::Kotlin, rope.clone());
    loop {
        match document.highlight(queries, &[], SLICE, oso_platform::thread_time::now) {
            Highlighted::Done => break,
            Highlighted::Paused if stop() => return None,
            Highlighted::Paused => {}
            Highlighted::Failed(_) => return None,
        }
    }
    let classes = Classes::of(&rope, document.defuns());
    (!classes.is_empty()).then_some(classes)
}

#[cfg(test)]
mod tests;
