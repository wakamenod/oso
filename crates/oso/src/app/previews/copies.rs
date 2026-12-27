//! The changed copies of a project's Swift files that hold previews (ADR 0360, step 6), and the
//! overlay that gives them to the compiler in the files' places.
//!
//! Must not depend on: the editor or processes. It reads the project and writes in oso's own
//! folder for the build, so it runs on a thread.
//!
//! - **Every file with previews gets a copy,** not only the one that is drawn: with one `#Preview`
//!   left, Xcode compiles all files that hold any at each edit. And the next file's previews are
//!   then in the build already.
//! - A copy depends on its file alone. So it changes only as the file does, which is how Xcode
//!   knows what to compile again.
//! - The files are read from the disk, as the rest of the build is. The project's walk is that of
//!   `project-find-file`, and follows no link.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use oso_core::rope::Rope;
use oso_core::syntax::{Defun, DefunKind};
use oso_platform::file_meta::open_regular_here;
use oso_platform::privacy::PrivateDir;
use oso_syntax::{Document, Highlighted, Language, Queries};
use serde_json::json;

use super::copy::{self, Preview};
use crate::app::servers::hash_of;
use crate::sessions::record::replace_file;
use crate::walk::{self, Limits};

/// The largest file whose previews are drawn.
const MAX_FILE: u64 = 1024 * 1024;
/// The most files that get a copy.
const MAX_COPIES: usize = 2000;
/// How long one file is parsed before the thread looks whether it is stopped.
const SLICE: std::time::Duration = std::time::Duration::from_millis(20);
/// What a file with previews holds.
const MARKS: [&str; 2] = ["#Preview", "PreviewProvider"];
/// The overlay's name. Its number goes up whenever oso writes the copies differently: Xcode then
/// sees another option and compiles all of them again, though no file of the project changed.
const OVERLAY: &str = "overlay-1.yaml";
const PART: &str = "part";

const TOO_LARGE: &str = "The file is over 1 MiB: oso does not draw its previews.";
const NOT_SAVED: &str = "This preview is not in the file as it was last saved. Save it, then g.";
const NESTED: &str = "oso draws only previews that stand directly in the file.";
const UNREADABLE: &str = "The file could not be read or parsed.";

/// The preview to draw.
pub(super) struct Wanted {
    /// Its file, from the project's root.
    pub(super) file: String,
    /// Its text, and how many of the same text stand before it.
    pub(super) text: String,
    pub(super) nth: usize,
}

/// What the compiler gets.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Made {
    pub(super) overlay: PathBuf,
    /// The wanted preview's function in the built code.
    pub(super) function: String,
    pub(super) texts: Texts,
}

/// The project's files that name previews, each with the hash of its text.
type Texts = BTreeMap<String, String>;

/// Why there are none.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Not {
    Stopped,
    Because(String),
}

impl From<&str> for Not {
    fn from(why: &str) -> Self {
        Self::Because(why.to_owned())
    }
}

/// Writes the copies of the files of the project at `root` in `folder`, which is for them alone.
pub(super) fn make(
    root: &Path,
    wanted: &Wanted,
    folder: &PrivateDir,
    stop: &dyn Fn() -> bool,
) -> Result<Made, Not> {
    let mut queries = Queries::new();
    let mut texts = Texts::new();
    let mut function = None;
    let mut written = BTreeSet::new();
    let mut roots = Vec::new();
    let failed = |e: std::io::Error| Not::Because(format!("A changed copy was not written: {e}"));
    for file in swift_files(root, stop)? {
        if stop() {
            return Err(Not::Stopped);
        }
        let is_wanted = file == wanted.file;
        let text = match read(&root.join(&file)) {
            Ok(text) => text,
            Err(why) if is_wanted => return Err(why.into()),
            Err(_) => continue,
        };
        if !names_previews(&text) {
            continue;
        }
        texts.insert(file.clone(), hash_of(&text));
        let tag = hash_of(&file);
        let defuns = match defuns_of(&text, &mut queries, stop) {
            Some(defuns) => defuns,
            None if stop() => return Err(Not::Stopped),
            None if is_wanted => return Err(UNREADABLE.into()),
            None => continue,
        };
        let previews = previews_in(&text, &defuns);
        let (copy, told) = copy::drawn(&text, &tag, &previews);
        if is_wanted {
            let number = find(&text, &defuns, &previews, wanted)?;
            told[number]?;
            function = Some(copy::function_name(&tag, number));
        }
        if previews.is_empty() || written.len() >= MAX_COPIES && !is_wanted {
            continue;
        }
        let name = format!("{tag}.swift");
        put(folder, &name, &copy).map_err(failed)?;
        roots.extend(names_of(&root.join(&file)).into_iter().map(|place| {
            json!({ "type": "file", "name": place, "external-contents": folder.path().join(&name) })
        }));
        written.insert(name);
    }
    let function = function.ok_or(NOT_SAVED)?;
    // JSON is YAML too. Errors name the project's own files.
    let overlay = json!({
        "version": 0,
        "case-sensitive": "false",
        "use-external-names": "false",
        "roots": roots,
    });
    put(folder, OVERLAY, &overlay.to_string()).map_err(failed)?;
    written.insert(OVERLAY.to_owned());
    remove_others(folder, &written);
    Ok(Made {
        overlay: folder.path().join(OVERLAY),
        function,
        texts,
    })
}

/// Whether the files of the project at `root` that name previews are those of `texts`, as they were.
pub(super) fn unchanged(root: &Path, texts: &Texts) -> bool {
    let text = |file: String| {
        let text = read(&root.join(&file)).ok()?;
        names_previews(&text).then(|| (file, hash_of(&text)))
    };
    swift_files(root, &|| false)
        .is_ok_and(|files| files.into_iter().filter_map(text).collect::<Texts>() == *texts)
}

fn names_previews(text: &str) -> bool {
    MARKS.iter().any(|mark| text.contains(mark))
}

/// The project's Swift files, from its root, in order.
fn swift_files(root: &Path, stop: &dyn Fn() -> bool) -> Result<Vec<String>, Not> {
    struct Swift(Vec<String>);
    impl walk::Visit for Swift {
        fn file(&mut self, file: walk::File<'_>) {
            if !file.link && file.path.ends_with(".swift") {
                self.0.push(file.path.into_string());
            }
        }
        fn lists_links(&self) -> bool {
            false
        }
    }
    let mut found = Swift(Vec::new());
    let home = oso_platform::privacy::home().and_then(|home| fs::canonicalize(home).ok());
    match walk::walk_files(root, home.as_deref(), Limits::PROJECT, stop, &mut found) {
        Ok(()) => {}
        Err(walk::Ended::Stopped) => return Err(Not::Stopped),
        Err(walk::Ended::Cut) => return Err("The project has too many files.".into()),
    }
    found.0.sort_unstable();
    Ok(found.0)
}

fn read(path: &Path) -> Result<String, &'static str> {
    let Ok(Some((file, found))) = open_regular_here(path) else {
        return Err(UNREADABLE);
    };
    if found.len() > MAX_FILE {
        return Err(TOO_LARGE);
    }
    let mut text = String::new();
    // It may have grown since.
    match file.take(MAX_FILE + 1).read_to_string(&mut text) {
        Ok(read) if read as u64 > MAX_FILE => Err(TOO_LARGE),
        Ok(_) => Ok(plain(&text)),
        Err(_) => Err(UNREADABLE),
    }
}

/// `text` with the line breaks a buffer has, and one at its end: without that the grammar cuts a
/// last `#Preview("a") { … }` off before its closure.
fn plain(text: &str) -> String {
    let mut text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text
}

/// The definitions in `text`, `None` if it cannot be parsed or once `stop` says so.
fn defuns_of(text: &str, queries: &mut Queries, stop: &dyn Fn() -> bool) -> Option<Vec<Defun>> {
    let mut document = Document::new(Language::Swift, Rope::from(text));
    loop {
        match document.highlight(queries, &[], SLICE, oso_platform::thread_time::now) {
            Highlighted::Done => return Some(document.defuns().iter().cloned().collect()),
            Highlighted::Paused if stop() => return None,
            Highlighted::Paused => {}
            Highlighted::Failed(_) => return None,
        }
    }
}

/// The previews among `defuns` that stand directly in the file.
fn previews_in<'a>(text: &'a str, defuns: &[Defun]) -> Vec<Preview<'a>> {
    let mut end = 0;
    let mut previews = Vec::new();
    // The outer of two comes first, so one inside another starts before that one's end.
    for defun in defuns {
        let inside = defun.range.start < end;
        end = end.max(defun.range.end);
        if inside || defun.kind != DefunKind::Preview {
            continue;
        }
        let macro_ = text[defun.range.clone()].starts_with("#Preview");
        previews.push(Preview {
            range: defun.range.clone(),
            provider: (!macro_).then(|| &text[defun.name.clone()]),
        });
    }
    previews
}

/// Which of `previews` the `wanted` one is.
fn find(
    text: &str,
    defuns: &[Defun],
    previews: &[Preview<'_>],
    wanted: &Wanted,
) -> Result<usize, &'static str> {
    let same = |range: &std::ops::Range<usize>| text[range.clone()] == wanted.text;
    let range = (defuns.iter())
        .filter(|defun| defun.kind == DefunKind::Preview && same(&defun.range))
        .nth(wanted.nth)
        // The editor's own parse cuts the last one as `plain` says: only its closure is missing.
        .or_else(|| {
            let last = defuns
                .iter()
                .rfind(|defun| defun.kind == DefunKind::Preview)?;
            let rest = text[last.range.clone()].strip_prefix(wanted.text.as_str())?;
            (wanted.nth == 0 && rest.trim_start().starts_with('{')).then_some(last)
        })
        .map(|defun| &defun.range)
        .ok_or(NOT_SAVED)?;
    (previews.iter())
        .position(|preview| preview.range == *range)
        .ok_or(NESTED)
}

/// The names a compiler may call the file at `path` by: Xcode leaves `/private` out where macOS
/// has a link without it.
fn names_of(path: &Path) -> BTreeSet<PathBuf> {
    let real = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let mut names = BTreeSet::from([path.to_owned(), real.clone()]);
    if let Ok(short) = real.strip_prefix("/private") {
        let short = Path::new("/").join(short);
        if fs::canonicalize(&short).is_ok_and(|same| same == real) {
            names.insert(short);
        }
    }
    names
}

/// Writes `text` as `name`, unless it is what is there.
fn put(folder: &PrivateDir, name: &str, text: &str) -> std::io::Result<()> {
    let there = fs::read(folder.path().join(name));
    if there.is_ok_and(|there| there == text.as_bytes()) {
        return Ok(());
    }
    replace_file(folder, name, PART, text)
}

/// Removes the copies of files that have no previews any more.
fn remove_others(folder: &PrivateDir, written: &BTreeSet<String>) {
    for entry in fs::read_dir(folder.path()).into_iter().flatten().flatten() {
        let name = entry.file_name();
        if !name.to_str().is_some_and(|name| written.contains(name)) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests;
