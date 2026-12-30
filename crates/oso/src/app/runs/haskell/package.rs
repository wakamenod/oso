//! What a `.cabal` file says of a package's test suites (ADR 0361): its name, and of each suite the
//! directories, the modules and the packages it uses.
//!
//! Must not depend on: the editor, files, threads or processes; these are rules over text.
//!
//! - It is read by its indentation, as cabal reads it. A field below `if` counts whether that holds or not,
//!   and what a `common` section says counts for a suite that imports it.
//! - A file is untrusted: a name that is no name of a package or a suite is none here, so that none is an
//!   option or another target of the tool it is given to.
//! - Sections in braces are not read, nor is a file over [`MAX_BYTES`].

use super::super::named::MAX_BYTES;

/// The most sections read.
const MAX_SECTIONS: usize = 200;

/// How far an import of an import is followed.
const MAX_IMPORTS: usize = 8;

/// The fields read, of a section or of the file.
const FIELDS: [&str; 7] = [
    "name",
    "import",
    "hs-source-dirs",
    "main-is",
    "other-modules",
    "build-depends",
    "packages",
];

const SECTIONS: [&str; 9] = [
    "library",
    "executable",
    "test-suite",
    "benchmark",
    "common",
    "foreign-library",
    "flag",
    "source-repository",
    "custom-setup",
];

/// A package, as far as its tests need it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Package {
    pub(super) name: String,
    pub(super) suites: Vec<Suite>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Suite {
    pub(super) name: String,
    /// Below the package's directory; the package's own is an empty one.
    pub(super) directories: Vec<String>,
    pub(super) main: Vec<String>,
    pub(super) modules: Vec<String>,
    /// The names of the packages it is built with.
    pub(super) uses: Vec<String>,
}

/// A section, or the file's own fields, by the order in [`FIELDS`].
#[derive(Debug, Default)]
struct Section<'a> {
    kind: String,
    name: &'a str,
    fields: [Vec<&'a str>; FIELDS.len()],
}

impl<'a> Section<'a> {
    /// The values of `field`, which commas and blanks part.
    fn values(&self, field: &str) -> impl Iterator<Item = &'a str> + use<'a> {
        let at = FIELDS.iter().position(|known| *known == field);
        let lines = at.map_or_else(Vec::new, |at| self.fields[at].clone());
        (lines.into_iter())
            .flat_map(|line| line.split([',', ' ', '\t']))
            .map(|value| value.trim_matches('"'))
            .filter(|value| !value.is_empty())
    }

    /// The packages that `build-depends` names, which commas alone part: `text >=2 && <3`.
    fn uses(&self) -> impl Iterator<Item = String> + use<'a> {
        let at = FIELDS.iter().position(|known| *known == "build-depends");
        let lines = at.map_or_else(Vec::new, |at| self.fields[at].clone());
        let word = |c: char| c.is_ascii_alphanumeric() || c == '-';
        // The commas in `text:{a, b}` part the libraries of one package.
        let mut within = false;
        let parts = move |c: char| {
            within = (within || c == '{') && c != '}';
            c == ',' && !within
        };
        (lines.into_iter())
            .flat_map(move |line| line.split(parts))
            .map(move |value| value.trim().split(|c| !word(c)).next().unwrap_or_default())
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
    }
}

/// Whether `name` is one that a package, or a suite, may have here.
fn is_unit(name: &str) -> bool {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    (1..=100).contains(&name.len()) && !name.starts_with('-') && name.chars().all(word)
}

/// The file's own fields, and its sections.
fn sections(text: &str) -> Vec<Section<'_>> {
    let mut sections = vec![Section::default()];
    // The indentation of the section at hand, and of the field that goes on, with which it is.
    let mut within = 0;
    let mut field: Option<(usize, Option<usize>)> = None;
    for line in text.lines() {
        let said = line.trim();
        if said.is_empty() || said.starts_with("--") {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        if let Some((of, at)) = field
            && indent > of
        {
            if let (Some(at), Some(section)) = (at, sections.last_mut()) {
                section.fields[at].push(said);
            }
            continue;
        }
        field = None;
        let (word, rest) = said.split_once([' ', '\t']).unwrap_or((said, ""));
        let word = word.to_ascii_lowercase();
        if SECTIONS.contains(&word.as_str()) && !said.contains(':') {
            if sections.len() > MAX_SECTIONS {
                break;
            }
            within = indent;
            sections.push(Section {
                kind: word,
                name: rest.trim(),
                ..Section::default()
            });
            continue;
        }
        let Some((key, value)) = said.split_once(':') else {
            continue;
        };
        if indent <= within && sections.len() > 1 {
            // A field of the file's own after a section, of which none is read.
            field = Some((indent, None));
            continue;
        }
        let key = key.trim().to_ascii_lowercase();
        let at = FIELDS.iter().position(|known| *known == key);
        if let (Some(at), Some(section)) = (at, sections.last_mut()) {
            section.fields[at].push(value.trim());
        }
        field = Some((indent, at));
    }
    sections
}

/// What `bytes`, all of a `.cabal` file, say; `None` where they name no package.
pub(super) fn package(bytes: &[u8]) -> Option<Package> {
    if bytes.len() > MAX_BYTES {
        return None;
    }
    let text = String::from_utf8_lossy(bytes);
    let sections = sections(text.trim_start_matches('\u{feff}'));
    let name = sections.first()?.values("name").next()?;
    let suites = (sections.iter())
        .filter(|section| section.kind == "test-suite" && is_unit(section.name))
        .map(|section| suite(section, &sections));
    is_unit(name).then(|| Package {
        name: name.to_owned(),
        suites: suites.collect(),
    })
}

/// `section`, a test suite, with what it imports of `sections`.
fn suite(section: &Section<'_>, sections: &[Section<'_>]) -> Suite {
    let mut suite = Suite {
        name: section.name.to_owned(),
        ..Suite::default()
    };
    let mut of = vec![section];
    let mut next = 0;
    while next < of.len() && next < MAX_IMPORTS {
        let section = of[next];
        next += 1;
        let owned = |field| section.values(field).map(str::to_owned);
        (suite.directories).extend(section.values("hs-source-dirs").map(plain));
        suite.main.extend(owned("main-is"));
        suite.modules.extend(owned("other-modules"));
        suite.uses.extend(section.uses());
        for import in section.values("import") {
            let common = |of: &&Section<'_>| of.kind == "common" && of.name == import;
            of.extend(sections.iter().find(common));
        }
    }
    if suite.directories.is_empty() {
        suite.directories.push(String::new());
    }
    suite
}

/// `path` with no `.` in it and no `/` at its end.
fn plain(path: &str) -> String {
    let parts: Vec<&str> = (path.split('/'))
        .filter(|part| !part.is_empty() && *part != ".")
        .collect();
    parts.join("/")
}

/// The entries that `packages:` of a `cabal.project` has.
pub(super) fn of_project(text: &str) -> Vec<String> {
    let sections = sections(text);
    let packages = sections.first().map(|all| all.values("packages"));
    packages.into_iter().flatten().map(plain_entry).collect()
}

/// The entries that `packages:` of a `stack.yaml` has, as a list below it or in brackets beside it; the
/// directory itself where it has none.
pub(super) fn of_stack(text: &str) -> Vec<String> {
    let mut entries = Vec::new();
    let mut lines = text.lines();
    let Some(first) = lines.find_map(|line| line.strip_prefix("packages:")) else {
        return vec![String::new()];
    };
    let first = first.split(" #").next().unwrap_or_default().trim();
    if let Some(list) = first.strip_prefix('[') {
        entries.extend(list.trim_end_matches(']').split(','));
    }
    for line in lines {
        let said = line.trim();
        if said.is_empty() || said.starts_with('#') {
            continue;
        }
        let Some(entry) = said.strip_prefix("- ") else {
            break;
        };
        entries.push(entry.split(" #").next().unwrap_or_default());
    }
    (entries.into_iter())
        .map(|entry| entry.trim().trim_matches(['"', '\'']))
        .filter(|entry| !entry.is_empty())
        .map(plain_entry)
        .collect()
}

/// `entry` as a directory: what a `.cabal` file named itself is in.
fn plain_entry(entry: &str) -> String {
    let directory = match entry.rsplit_once('/') {
        Some((directory, file)) if file.ends_with(".cabal") => directory,
        None if entry.ends_with(".cabal") => "",
        _ => entry,
    };
    if entry.starts_with('/') {
        // Not below the project: no directory here has such a name.
        return "..".to_owned();
    }
    plain(directory)
}

#[cfg(test)]
mod tests;
