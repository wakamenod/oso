//! Where a file or a directory is, as the rows that pick one say it (ADR 0330): from the name of
//! the open project it is in, or from the home directory as `~`.
//!
//! Must not depend on: `app` or winit; a place is read from the editor's state alone.

use std::collections::HashSet;
use std::path::Path;

use oso_core::complete::{WORD_GAP, typed_form};
use oso_core::editor::Editor;

/// The projects a buffer has open, gathered once for a list, and the home directory.
pub(super) struct Places<'a> {
    home: Option<&'a Path>,
    /// Each open project's root, and whether a place in it starts with its name.
    roots: Vec<(&'a Path, bool)>,
}

impl<'a> Places<'a> {
    pub(super) fn of(editor: &'a Editor) -> Self {
        let open: HashSet<_> = (editor.buffers())
            .filter_map(|(_, buffer)| buffer.project())
            .collect();
        let roots: Vec<&Path> = (open.into_iter())
            .filter_map(|id| Some(editor.project(id)?.root()))
            .collect();
        Self::among(&roots, editor.home())
    }

    /// The places in the projects at `roots`. One does not start with its project's name where
    /// another open project has that name; nor where the root is the home directory; nor where
    /// the name holds what parts a row's words, so that no directory can be named to read as one.
    fn among(roots: &[&'a Path], home: Option<&'a Path>) -> Self {
        let named = |root: &Path| {
            let name = root.file_name()?;
            let alone = roots
                .iter()
                .filter(|other| other.file_name() == Some(name))
                .count()
                == 1;
            let plain = !name.to_string_lossy().contains(WORD_GAP.trim());
            (alone && plain && Some(root) != home).then_some(())
        };
        let roots = (roots.iter())
            .map(|root| (*root, named(root).is_some()))
            .collect();
        Self { home, roots }
    }

    /// The root of the innermost open project that holds `path`, if a place in it starts with
    /// its name.
    fn root(&self, path: &Path) -> Option<&'a Path> {
        (self.roots.iter())
            .filter(|(root, _)| path.starts_with(root))
            .max_by_key(|(root, _)| root.components().count())
            .filter(|(_, named)| *named)
            .map(|(root, _)| *root)
    }

    /// `directory` as a row says it: `weather/src`, or `~/notes`.
    pub(super) fn of_directory(&self, directory: &Path) -> String {
        let above = self.root(directory).and_then(Path::parent);
        match above.and_then(|above| directory.strip_prefix(above).ok()) {
            Some(named) => typed_form(named, false, None),
            None if Some(directory) == self.home => "~".to_owned(),
            None => typed_form(directory, false, self.home),
        }
    }

    /// Where the place of `path` starts in `row`, its whole path as [`typed_form`] gives it: at
    /// its project's name, or at its start.
    pub(super) fn start_in(&self, row: &str, path: &Path) -> usize {
        let Some(root) = self.root(path) else {
            return 0;
        };
        let root = typed_form(root, false, self.home);
        let inside = row
            .strip_prefix(root.as_str())
            .is_some_and(|rest| rest.starts_with('/'));
        match root.rfind('/') {
            Some(slash) if inside => slash + 1,
            _ => 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    /// An absolute path on this system.
    fn at(path: &str) -> PathBuf {
        let root = if cfg!(windows) { r"C:\" } else { "/" };
        Path::new(root).join(path)
    }

    /// The place of the file `path` with the projects at `roots` open, both as a buffer's row
    /// says it and as a recent file's, which are the same.
    fn place(roots: &[&str], path: &str) -> String {
        let (home, path) = (at("home/me"), at(path));
        let roots: Vec<PathBuf> = roots.iter().map(|root| at(root)).collect();
        let roots: Vec<&Path> = roots.iter().map(PathBuf::as_path).collect();
        let places = Places::among(&roots, Some(&home));
        let said = places.of_directory(path.parent().unwrap());
        let row = typed_form(&path, false, Some(&home));
        let (start, slash) = (places.start_in(&row, &path), row.rfind('/').unwrap());
        assert_eq!(row[start..slash.max(start + 1)], said, "{row}");
        said
    }

    #[test]
    fn a_place_in_an_open_project_starts_with_its_name_and_any_other_from_home() {
        let open = ["home/me/work/weather", "home/me/work/atlas"];
        assert_eq!(
            place(&open, "home/me/work/weather/src/forecast/mod.rs"),
            "weather/src/forecast"
        );
        assert_eq!(place(&open, "home/me/work/weather/LICENSE"), "weather");
        assert_eq!(place(&open, "home/me/work/atlas/src/main.rs"), "atlas/src");
        assert_eq!(
            place(&open, "home/me/work/weathers/main.rs"),
            "~/work/weathers"
        );
        assert_eq!(place(&open, "home/me/todo.md"), "~");
        assert_eq!(place(&[], "home/me/work/weather/LICENSE"), "~/work/weather");
        let outside = place(&open, "srv/data/rain.csv");
        assert!(outside.ends_with("/srv/data"), "{outside}");
    }

    #[test]
    fn the_innermost_project_counts() {
        let open = ["home/me/work/weather", "home/me/work/weather/vendor/rain"];
        assert_eq!(
            place(&open, "home/me/work/weather/vendor/rain/src/a.rs"),
            "rain/src"
        );
        assert_eq!(
            place(&open, "home/me/work/weather/vendor/b.rs"),
            "weather/vendor"
        );
    }

    #[test]
    fn two_open_projects_of_one_name_are_both_written_from_home() {
        let open = [
            "home/me/work/api",
            "home/me/old/api",
            "home/me/work/weather",
        ];
        assert_eq!(place(&open, "home/me/work/api/src/a.rs"), "~/work/api/src");
        assert_eq!(place(&open, "home/me/old/api/src/a.rs"), "~/old/api/src");
        assert_eq!(place(&open, "home/me/work/weather/src/a.rs"), "weather/src");
        // A file of the inner one is never said to be in the outer, whose name is its own.
        let nested = ["home/me/weather", "home/me/weather/api", "home/me/old/api"];
        assert_eq!(place(&nested, "home/me/weather/api/a.rs"), "~/weather/api");
    }

    #[test]
    fn a_home_directory_that_is_a_project_is_still_a_tilde() {
        assert_eq!(place(&["home/me"], "home/me/notes/todo.md"), "~/notes");
    }

    #[test]
    fn a_project_named_as_a_rows_words_is_written_from_home() {
        for name in ["web page · https", "a·b"] {
            let root = format!("home/me/{name}");
            let said = place(&[root.as_str()], &format!("{root}/index.html"));
            assert_eq!(said, format!("~/{name}"));
        }
    }
}
