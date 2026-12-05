//! The files of the hosts the person lets agents open or show them (ADR 0206), under the state
//! directory's `browser/`: the agent channel never opens, changes or saves them, by any name a
//! link gives them, in every build, as a build without the browser shares the state directory
//! with one that has it.
//!
//! Must not depend on: the browser; this knows the files' names and nothing of their hosts.

use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

/// One list's file names in `browser/`.
pub(in crate::app) struct Names {
    /// The file's name.
    pub(in crate::app) file: &'static str,
    /// Where a write goes first, so that the file is whole or not there.
    pub(in crate::app) part: &'static str,
}

/// The hosts the person let agents open (`browser_open`).
pub(in crate::app) const AGENT_SITES: Names = Names {
    file: "agent-sites",
    part: "agent-sites.part",
};

/// The hosts the person let agents show them (`browser_show`).
pub(in crate::app) const SHOW_SITES: Names = Names {
    file: "show-sites",
    part: "show-sites.part",
};

/// Both lists.
const LISTS: [&Names; 2] = [&AGENT_SITES, &SHOW_SITES];

/// Both lists' files and their parts in the state directory, which the agent channel never
/// saves, whatever name a save reaches them by. Asks the environment, not the disk; none in
/// tests, which must not reach the person's state directory.
pub(in crate::app) fn files_agents_never_save() -> Vec<PathBuf> {
    let state = (!cfg!(test))
        .then(oso_platform::privacy::state_dir)
        .flatten();
    state.map_or_else(Vec::new, |state| files_in(&state.join("browser")))
}

/// Both lists' files and their parts in `directory`, the state directory's `browser/`.
fn files_in(directory: &Path) -> Vec<PathBuf> {
    (LISTS.iter())
        .flat_map(|list| [list.file, list.part])
        .map(|name| directory.join(name))
        .collect()
}

/// Whether `path` is either list's file, or its `.part`, in a directory named `browser`, as
/// under the state directory, which the agent channel never opens, changes or saves: an agent
/// would let itself open, or show the person, any site. Read from the path alone, with no I/O,
/// on the UI thread, its name matched after normalising the path, as a disk that ignores case
/// would.
pub(in crate::app) fn is_remembered_file(path: &Path) -> bool {
    let mut parts: Vec<&OsStr> = Vec::new();
    for part in path.components() {
        match part {
            Component::Normal(name) => parts.push(name),
            Component::ParentDir => {
                parts.pop();
            }
            Component::CurDir | Component::RootDir | Component::Prefix(_) => {}
        }
    }
    let [.., dir, name] = parts.as_slice() else {
        return false;
    };
    let is = |name: &OsStr, want: &str| folded(name) == want;
    let named = (LISTS.iter()).any(|list| is(name, list.file) || is(name, list.part));
    named && is(dir, "browser")
}

/// `name` as a disk that ignores case compares it, for names of plain ASCII: ASCII lowercased,
/// and the two other letters that fold into one (U+017F to `s`, U+212A to `k`).
fn folded(name: &OsStr) -> String {
    (name.to_string_lossy().chars())
        .map(|c| match c {
            '\u{17f}' => 's',
            '\u{212a}' => 'k',
            c => c.to_ascii_lowercase(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{files_agents_never_save, files_in, is_remembered_file};

    #[test]
    fn both_files_and_their_parts_are_never_saved_for_agents_in_any_build() {
        let files = files_in(Path::new("/x/browser"));
        assert_eq!(files.len(), 4);
        assert!(
            files.iter().all(|file| is_remembered_file(file)),
            "{files:?}"
        );
        // A test never reaches the person's state directory.
        assert!(files_agents_never_save().is_empty());
    }

    #[test]
    fn both_files_and_their_parts_are_the_persons() {
        for name in [
            "agent-sites",
            "agent-sites.part",
            "show-sites",
            "show-sites.part",
        ] {
            assert!(
                is_remembered_file(&Path::new("/x/browser").join(name)),
                "{name}"
            );
            assert!(
                !is_remembered_file(&Path::new("/x/other").join(name)),
                "{name}"
            );
        }
        assert!(!is_remembered_file(Path::new("/x/browser/history")));
        // Neither a way out and back in, nor other letters on a disk that ignores case.
        for path in [
            "/x/browser/profile/../show-sites",
            "/x/browser/./show-sites",
            "/x/other/../browser/agent-sites",
            "/x/Browser/Show-Sites",
            "/x/BROWSER/AGENT-SITES.PART",
            "/x/browser/\u{17f}how-\u{17f}ites",
        ] {
            assert!(is_remembered_file(Path::new(path)), "{path}");
        }
        for path in [
            "/x/browser/show-sites/..",
            "show-sites",
            "/x/browser/show-sites2",
        ] {
            assert!(!is_remembered_file(Path::new(path)), "{path}");
        }
    }
}
