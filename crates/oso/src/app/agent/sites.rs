//! The files the person keeps under the state directory for themselves, which the agent channel
//! never opens, changes or saves, by any name a link gives them, in every build, as a build
//! without the browser shares the state directory with one that has it: the hosts the person
//! lets agents open or show them (ADR 0206) and the sites whose pages of theirs they let agents
//! read (ADR 0293) and their own extensions they allowed (ADR 0311), in `browser/`, the Org files whose tangle targets the person said yes to
//! (ADR 0228), in `org/`, and the items they chose from the completion popup (ADR 0295), in
//! `completion/`, and the devices and arguments kept for their Flutter packages (ADR 0343), in
//! `flutter/`, and the histories of their prompts (ADR 0395), in `input/`.
//!
//! Must not depend on: the browser or Org; this knows the files' names and nothing of what they
//! hold.

use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

/// One list's file names, and the directory of the state directory's they are in.
pub(in crate::app) struct Names {
    /// The directory's name.
    pub(in crate::app) directory: &'static str,
    /// The file's name.
    pub(in crate::app) file: &'static str,
    /// Where a write goes first, so that the file is whole or not there.
    pub(in crate::app) part: &'static str,
}

/// The hosts the person let agents open (`browser_open`).
pub(in crate::app) const AGENT_SITES: Names = Names {
    directory: "browser",
    file: "agent-sites",
    part: "agent-sites.part",
};

/// The hosts the person let agents show them (`browser_show`).
pub(in crate::app) const SHOW_SITES: Names = Names {
    directory: "browser",
    file: "show-sites",
    part: "show-sites.part",
};

/// `[browser] agent_read_sites` as the person said `y` to it (ADR 0293).
pub(in crate::app) const READ_SITES: Names = Names {
    directory: "browser",
    file: "read-sites",
    part: "read-sites.part",
};

/// The person's own extensions they said `y` to (ADR 0311).
pub(in crate::app) const OWN_EXTENSIONS: Names = Names {
    directory: "browser",
    file: "own-extensions",
    part: "own-extensions.part",
};

/// The Org files whose tangle targets the person said yes to, with their targets.
pub(in crate::app) const TANGLE_FILES: Names = Names {
    directory: "org",
    file: "tangle-files",
    part: "tangle-files.part",
};

/// The items the person chose from the completion popup (ADR 0295): a planted history would
/// steer which item `RET` inserts.
pub(in crate::app) const COMPLETION_HISTORY: Names = Names {
    directory: "completion",
    file: "completion-history",
    part: "completion-history.part",
};

/// The device and the extra arguments kept for each Flutter package (ADR 0343): planted
/// arguments would run with the person's next `flutter-run`.
pub(in crate::app) const FLUTTER_PROJECTS: Names = Names {
    directory: "flutter",
    file: "projects",
    part: "projects.part",
};

/// What the person answered at the prompts whose histories are kept (ADR 0395): a planted one
/// would stand first at `M-x`, where `RET` runs it.
pub(in crate::app) const INPUT_HISTORY: Names = Names {
    directory: "input",
    file: "input-history",
    part: "input-history.part",
};

/// Every list.
const LISTS: [&Names; 8] = [
    &AGENT_SITES,
    &SHOW_SITES,
    &READ_SITES,
    &OWN_EXTENSIONS,
    &TANGLE_FILES,
    &COMPLETION_HISTORY,
    &FLUTTER_PROJECTS,
    &INPUT_HISTORY,
];

/// Every list's file and its part in the state directory, which the agent channel never
/// saves, whatever name a save reaches them by. Asks the environment, not the disk; none in
/// tests, which must not reach the person's state directory.
pub(in crate::app) fn files_agents_never_save() -> Vec<PathBuf> {
    let state = (!cfg!(test))
        .then(oso_platform::privacy::state_dir)
        .flatten();
    state.map_or_else(Vec::new, |state| files_in(&state))
}

/// Every list's file and its part in `state`, the state directory.
pub(super) fn files_in(state: &Path) -> Vec<PathBuf> {
    (LISTS.iter())
        .flat_map(|list| [(list.directory, list.file), (list.directory, list.part)])
        .map(|(directory, name)| state.join(directory).join(name))
        .collect()
}

/// Whether `path` is a list's file, or its `.part`, in a directory of the list's name, as under
/// the state directory, which the agent channel never opens, changes or saves: an agent would
/// let itself open, or show the person, any site, or have its Org text tangle unasked. Read
/// from the path alone, with no I/O, on the UI thread, its name matched after normalising the
/// path, as a disk that ignores case would.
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
    (LISTS.iter())
        .any(|list| is(dir, list.directory) && (is(name, list.file) || is(name, list.part)))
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
        let files = files_in(Path::new("/x"));
        assert_eq!(files.len(), 16);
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
            "read-sites",
            "read-sites.part",
            "own-extensions",
            "own-extensions.part",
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
        // The Org files whose targets the person said yes to, in `org/` alone.
        for name in ["tangle-files", "tangle-files.part"] {
            assert!(
                is_remembered_file(&Path::new("/x/org").join(name)),
                "{name}"
            );
            assert!(
                !is_remembered_file(&Path::new("/x/browser").join(name)),
                "{name}"
            );
        }
        assert!(!is_remembered_file(Path::new("/x/org/agent-sites")));
        // The completion history, in `completion/` alone (ADR 0295).
        for name in ["completion-history", "completion-history.part"] {
            assert!(
                is_remembered_file(&Path::new("/x/completion").join(name)),
                "{name}"
            );
            assert!(
                !is_remembered_file(&Path::new("/x/org").join(name)),
                "{name}"
            );
        }
        // What is kept for Flutter's packages, in `flutter/` alone (ADR 0343).
        for name in ["projects", "projects.part"] {
            assert!(
                is_remembered_file(&Path::new("/x/flutter").join(name)),
                "{name}"
            );
            assert!(
                !is_remembered_file(&Path::new("/x/org").join(name)),
                "{name}"
            );
        }
        // Neither a way out and back in, nor other letters on a disk that ignores case.
        for path in [
            "/x/browser/profile/../show-sites",
            "/x/browser/./show-sites",
            "/x/other/../browser/agent-sites",
            "/x/Browser/Show-Sites",
            "/x/BROWSER/AGENT-SITES.PART",
            "/x/browser/\u{17f}how-\u{17f}ites",
            "/x/ORG/Tangle-Files",
            "/x/org/notes/../tangle-files.part",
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
