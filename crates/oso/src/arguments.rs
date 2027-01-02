//! What the command line asks the editor for (ADR 0394): its options, the files it names, and the
//! place in each, as `FILE:120:8` or `+120:8 FILE` says it.
//!
//! Must not depend on: `app`, `config` or the disk: whether a file is there is asked through a
//! function the caller gives.
//!
//! - A name that is a file's is that file, whatever it ends in. Only then is a place cut off its
//!   end, and only if what is before it is there. Else the name is taken as it is written.
//! - So no name is refused, a drive's colon is never taken for a place's, and a file called
//!   `notes:12` opens.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

/// What `oso --version` says first, in one line that keeps its shape for scripts: the version, and
/// in parentheses the number of a dist, or that it is a development build or one built from source.
/// No build knows its commit.
pub(crate) fn version(dist: Option<u32>, dev: bool) -> String {
    let build = match dist {
        _ if dev => "development".to_owned(),
        Some(number) => format!("dist-{number}"),
        None => "self-built".to_owned(),
    };
    format!("oso {} ({build})", env!("CARGO_PKG_VERSION"))
}

/// The most files one command line may name: each is read on a thread of its own.
pub(crate) const MAX_FILES: usize = 64;

/// What the command line asks for.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Invocation {
    Help,
    Version,
    /// Open the editor, visiting the files given, the first of them shown, with the user
    /// configuration file unless `--no-config` says not to (ADR 0108).
    Open {
        files: Vec<Named>,
        config: bool,
    },
    /// Have the oso of this terminal take the files, and wait until the person is done with them
    /// (ADR 0394).
    Wait(Vec<Named>),
}

/// A place in a file, each from 1 as a person counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Place {
    pub(crate) line: usize,
    /// In characters.
    pub(crate) column: usize,
}

/// A file as the command line names it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Named {
    name: OsString,
    /// The place a `+120` before it gave. The name then has none of its own.
    place: Option<Place>,
}

impl Named {
    /// The file it means and the place in it, `there` saying whether a path has a file.
    pub(crate) fn file(self, there: impl Fn(&Path) -> bool) -> (PathBuf, Option<Place>) {
        if self.place.is_none()
            && let Some(name) = self.name.to_str()
            && let Some((file, place)) = cut_place(name, there)
        {
            return (file.into(), Some(place));
        }
        (self.name.into(), self.place)
    }
}

/// `name` without the place it ends in, and that place, if it ends in one, is no file itself, and
/// a file is there without it.
fn cut_place(name: &str, there: impl Fn(&Path) -> bool) -> Option<(&str, Place)> {
    let (one, last) = cut_number(name)?;
    // Only for a name that may have a place is the disk asked anything.
    if there(Path::new(name)) {
        return None;
    }
    let line = |line| Place { line, column: 1 };
    if there(Path::new(one)) {
        return Some((one, line(last)));
    }
    let (two, first) = cut_number(one)?;
    let place = Place {
        line: first,
        column: last,
    };
    there(Path::new(two)).then_some((two, place))
}

/// `name` without the `:120` it ends in, and the number.
fn cut_number(name: &str) -> Option<(&str, usize)> {
    let (file, digits) = name.rsplit_once(':')?;
    Some((file, number(digits)?)).filter(|_| !file.is_empty())
}

/// A line or a column. Programs that count from 0 mean the first one by it.
fn number(digits: &str) -> Option<usize> {
    if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok().map(|number: usize| number.max(1))
}

/// The place `+120` or `+120:8` gives the file after it.
fn plus_place(arg: &OsStr) -> Option<Place> {
    let place = arg.to_str()?.strip_prefix('+')?;
    let (line, column) = place.split_once(':').unwrap_or((place, "1"));
    Some(Place {
        line: number(line)?,
        column: number(column)?,
    })
}

/// Parses `oso [--no-config] [FILE...]` and `oso --wait FILE...`. `--` ends the options, so a file named `-x` can be
/// opened as `oso -- -x`.
pub(crate) fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Invocation, String> {
    let mut files = Vec::new();
    let mut config = true;
    let mut options = true;
    let mut place = None;
    let mut waits = false;
    for arg in args {
        if options && arg == "--" {
            options = false;
        } else if options && (arg == "-h" || arg == "--help") {
            return Ok(Invocation::Help);
        } else if options && arg == "--version" {
            return Ok(Invocation::Version);
        } else if options && arg == "--wait" {
            waits = true;
        } else if options && arg == "--no-config" {
            config = false;
        } else if options && arg.to_string_lossy().starts_with('-') && arg != "-" {
            return Err(format!("unknown option {}", arg.to_string_lossy()));
        } else if options
            && place.is_none()
            && let Some(given) = plus_place(&arg)
        {
            place = Some(given);
        } else if files.len() == MAX_FILES {
            return Err(format!("at most {MAX_FILES} files can be opened at once"));
        } else {
            files.push(Named {
                name: arg,
                place: place.take(),
            });
        }
    }
    if let Some(Place { line, .. }) = place {
        return Err(format!(
            "+{line} needs a file after it (a file of that name is ./+{line})"
        ));
    }
    if !waits {
        return Ok(Invocation::Open { files, config });
    }
    if files.is_empty() {
        return Err("--wait needs a file".into());
    }
    if !config {
        return Err("--wait goes to an oso that runs, so --no-config does nothing".into());
    }
    Ok(Invocation::Wait(files))
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{Invocation, MAX_FILES, Named};

    fn parse(args: &[&str]) -> Result<Invocation, String> {
        super::parse(args.iter().map(Into::into))
    }

    fn open(files: &[&str], config: bool) -> Result<Invocation, String> {
        let named = |name: &&str| Named {
            name: name.into(),
            place: None,
        };
        Ok(Invocation::Open {
            files: files.iter().map(named).collect(),
            config,
        })
    }

    /// The files `args` mean where those of `there` are, each with its line and column.
    fn meant(args: &[&str], there: &[&str]) -> Vec<(PathBuf, Option<(usize, usize)>)> {
        let Ok(Invocation::Open { files, .. }) = parse(args) else {
            panic!("{args:?} opens nothing");
        };
        let is_there = |path: &Path| there.iter().any(|one| Path::new(one) == path);
        let file = |named: Named| {
            let (path, place) = named.file(is_there);
            (path, place.map(|place| (place.line, place.column)))
        };
        files.into_iter().map(file).collect()
    }

    fn one(arg: &str, there: &[&str]) -> (String, Option<(usize, usize)>) {
        let (path, place) = meant(&[arg], there).remove(0);
        (path.to_str().unwrap().to_owned(), place)
    }

    #[test]
    fn parses_files_and_options() {
        assert_eq!(parse(&[]), open(&[], true));
        assert_eq!(parse(&["notes.md"]), open(&["notes.md"], true));
        assert_eq!(parse(&["a", "b", "a"]), open(&["a", "b", "a"], true));
        assert_eq!(parse(&["--", "-x", "-y"]), open(&["-x", "-y"], true));
        assert_eq!(parse(&["-"]), open(&["-"], true));
        assert_eq!(parse(&["a", "--help"]), Ok(Invocation::Help));
        assert_eq!(parse(&["--version"]), Ok(Invocation::Version));
        assert_eq!(parse(&["--", "--version"]), open(&["--version"], true));
    }

    #[test]
    fn the_version_says_which_build_it_is() {
        let version = env!("CARGO_PKG_VERSION");
        for (dist, dev, build) in [
            (Some(3), false, "dist-3"),
            (None, false, "self-built"),
            (None, true, "development"),
        ] {
            assert_eq!(
                super::version(dist, dev),
                format!("oso {version} ({build})")
            );
        }
    }

    #[test]
    fn no_config_starts_with_the_defaults_in_every_build() {
        assert_eq!(parse(&["--no-config"]), open(&[], false));
        assert_eq!(parse(&["--no-config", "a"]), open(&["a"], false));
        assert_eq!(parse(&["--", "--no-config"]), open(&["--no-config"], true));
    }

    #[test]
    fn wait_takes_files_and_nothing_else() {
        let Ok(Invocation::Wait(files)) = parse(&["--wait", "+3", "a", "b"]) else {
            panic!("it waits for two files");
        };
        assert_eq!(files.len(), 2);
        // As a program adds its file's name at the end.
        assert!(matches!(parse(&["a", "--wait"]), Ok(Invocation::Wait(_))));
        assert_eq!(parse(&["--", "--wait"]), open(&["--wait"], true));
        assert_eq!(parse(&["--wait"]), Err("--wait needs a file".into()));
        assert!(parse(&["--wait", "--no-config", "a"]).is_err());
    }

    #[test]
    fn rejects_unknown_options_and_too_many_files() {
        assert_eq!(parse(&["-q"]), Err("unknown option -q".into()));
        assert!(parse(&["a"; MAX_FILES]).is_ok());
        let error = parse(&["a"; MAX_FILES + 1]).unwrap_err();
        assert_eq!(error, "at most 64 files can be opened at once");
    }

    #[test]
    fn a_place_is_cut_off_a_file_that_is_there() {
        let there = ["src/a.rs"];
        for (arg, place) in [
            ("src/a.rs", None),
            ("src/a.rs:120", Some((120, 1))),
            ("src/a.rs:120:8", Some((120, 8))),
            ("src/a.rs:0:0", Some((1, 1))),
        ] {
            assert_eq!(one(arg, &there), ("src/a.rs".into(), place), "{arg}");
        }
    }

    #[test]
    fn a_name_is_as_written_where_it_is_a_file_or_nothing_is_there_without_the_place() {
        // A file of that very name goes first, and the longer name before the shorter.
        assert_eq!(one("a:12", &["a", "a:12"]), ("a:12".into(), None));
        assert_eq!(one("a:12:8", &["a", "a:12:8"]), ("a:12:8".into(), None));
        assert_eq!(one("a:12:8", &["a", "a:12"]), ("a:12".into(), Some((8, 1))));
        for arg in [
            "new.rs:12",
            "a:",
            "a:x",
            "a:-1",
            "a:+1",
            "a:1:",
            "a:1:2:3",
            ":12",
            "a:99999999999999999999999",
        ] {
            assert_eq!(one(arg, &["a", ""]), (arg.into(), None), "{arg}");
        }
    }

    #[test]
    fn a_drive_is_no_file_with_a_place() {
        let there = [r"C:\a.rs", "C:"];
        assert_eq!(one(r"C:\a.rs", &there), (r"C:\a.rs".into(), None));
        assert_eq!(
            one(r"C:\a.rs:120:8", &there),
            (r"C:\a.rs".into(), Some((120, 8)))
        );
        assert_eq!(one(r"D:\a.rs:120", &there), (r"D:\a.rs:120".into(), None));
    }

    #[test]
    fn a_plus_gives_the_next_file_its_place() {
        let file = |path: &str, place| (PathBuf::from(path), place);
        assert_eq!(
            meant(&["+120", "a", "b", "+3:4", "c"], &[]),
            [
                file("a", Some((120, 1))),
                file("b", None),
                file("c", Some((3, 4)))
            ]
        );
        // The name after it is a name, and nothing else.
        assert_eq!(meant(&["+2", "a:12"], &["a"]), [file("a:12", Some((2, 1)))]);
        assert_eq!(meant(&["--", "+2", "./+3"], &[]).len(), 2);
        for name in ["+", "+x", "+1:", "+1:2:3", "+-1"] {
            assert_eq!(meant(&[name], &[]), [file(name, None)], "{name}");
        }
        let error = parse(&["a", "+12"]).unwrap_err();
        assert_eq!(
            error,
            "+12 needs a file after it (a file of that name is ./+12)"
        );
    }

    #[test]
    fn the_disk_is_asked_nothing_of_a_plain_name() {
        let asked = |args: &[&str]| {
            let Ok(Invocation::Open { files, .. }) = parse(args) else {
                panic!("{args:?} opens nothing");
            };
            let count = std::cell::Cell::new(0);
            for named in files {
                named.file(|_| {
                    count.set(count.get() + 1);
                    false
                });
            }
            count.get()
        };
        assert_eq!(asked(&["a", "b:x", "+1", "c:12"]), 0);
        assert_eq!(asked(&["a:12:8"]), 3);
    }
}
