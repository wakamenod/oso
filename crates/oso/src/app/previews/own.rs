//! The annotations of a Kotlin project's own that stand for several previews (ADR 0360): which
//! definition a name means in a file, and the previews it stands for.
//!
//! Must not depend on: the editor, threads or the file system: it is given texts, and `search`
//! reads the project's files.
//!
//! - A name means what Kotlin takes it for, by the words alone: what the file imports by that name,
//!   else one of the file's own package, else one of a package it imports whole. A definition inside
//!   a class is not found.
//! - An annotation of the project's own comes before Google's of the same name, if the name means it.
//! - Of two definitions of one name in one package, as in two variants of an app, neither counts.
//! - A circle of annotations ends where it closes. One that is too deep, stands for too many
//!   previews, or takes too many steps to work out stands for none.
//! - A name that is none of the project's nor of Google's, but has `Preview` in it, can be a library's
//!   annotation that stands for previews: only a drawing tells. So can an own one that has such a one
//!   on it.
//! - The texts can be a project's that nobody trusts, and names are worked out on the UI thread as
//!   the listed file changes. So all that is read, kept and walked has a bound.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use oso_core::editor::{PreviewNames, google_previews};
use oso_core::rope::Rope;
use oso_core::syntax::{Defun, DefunKind, Defuns};

/// How deep annotations are looked at inside annotations, and the most previews one stands for.
const MAX_DEPTH: usize = 8;
const MAX_STANDS_FOR: usize = 50;
/// The most lookups of a full name for one annotation, and for all those of a file.
const MAX_STEPS: usize = 2_000;
const MAX_ALL_STEPS: usize = 10_000;
/// The most annotation classes kept of a file, and the most annotations on them.
const MAX_CLASSES: usize = 500;
const MAX_USED: usize = 2_000;
/// The most bytes read of a file's head: what stands before its first definition.
const HEAD_BYTES: usize = 64 * 1024;
/// The most bytes read of an annotation's name or a preview's.
const NAME_BYTES: usize = 200;

/// Packages whose annotations are no project's own.
const KNOWN: [&str; 6] = [
    "android.",
    "androidx.",
    "java.",
    "javax.",
    "kotlin.",
    "kotlinx.",
];
/// Names that a file has with no import, or mostly by a whole package: no search is started for one.
const COMMON: [&str; 12] = [
    "Composable",
    "Deprecated",
    "JvmField",
    "JvmName",
    "JvmOverloads",
    "JvmStatic",
    "OptIn",
    "Preview",
    "PreviewParameter",
    "Suppress",
    "Test",
    "Throws",
];
/// Names with `Preview` in them that stand for none: Compose's own, and what marks a screenshot test.
const NO_PREVIEWS: [&str; 3] = ["Preview", "PreviewParameter", "PreviewTest"];

/// What a file's head says of the names in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Head {
    package: String,
    /// What is imported, by the name it has here.
    named: BTreeMap<String, String>,
    /// The packages that are imported whole.
    whole: Vec<String>,
    /// Whether its package or one of those can be the project's.
    has_own: bool,
}

impl Head {
    /// That of a Kotlin file which starts with `text`.
    pub(super) fn of(text: &str) -> Self {
        let mut head = Self {
            package: super::names::package(text).map(bare).unwrap_or_default(),
            ..Self::default()
        };
        for line in super::names::lines(text) {
            for part in line.split(';') {
                let Some(import) = part.trim().strip_prefix("import ") else {
                    continue;
                };
                let (path, alias) = match import.split_once(" as ") {
                    Some((path, alias)) => (bare(path), Some(bare(alias))),
                    None => (bare(import), None),
                };
                match path.strip_suffix(".*") {
                    Some(package) => head.whole.push(package.to_owned()),
                    None => {
                        let name = alias.unwrap_or_else(|| last(&path).to_owned());
                        head.named.entry(name).or_insert(path);
                    }
                }
            }
        }
        head.has_own = (std::iter::once(&head.package).chain(&head.whole))
            .any(|package| !is_known(&format!("{package}.")));
        head
    }

    /// The full names that `name` can mean here, the first that exists being the one.
    fn meanings(&self, name: &str) -> impl Iterator<Item = String> {
        let named =
            (self.named.get(name).cloned()).or_else(|| name.contains('.').then(|| name.into()));
        let packages = (named.is_none()).then(|| std::iter::once(&self.package).chain(&self.whole));
        let within = move |package: &String| match package.as_str() {
            "" => name.to_owned(),
            package => format!("{package}.{name}"),
        };
        (named.into_iter()).chain(packages.into_iter().flatten().map(within))
    }

    /// Whether `name` can be an annotation of the project's own that is worth a search.
    pub(super) fn may_be_own(&self, name: &str) -> bool {
        match self.named.get(name) {
            Some(path) => !is_known(path),
            None if name.contains('.') => !is_known(name),
            None => self.has_own && !COMMON.contains(&name),
        }
    }
}

/// Whether `path` is in a package that is no project's own.
fn is_known(path: &str) -> bool {
    KNOWN.iter().any(|known| path.starts_with(known))
}

/// `path` as it is compared: with no spaces, and no backticks around its parts. A package can be as
/// long as a file's head and is copied for each name in it, so only the start of a long one is taken.
fn bare(path: &str) -> String {
    path.chars()
        .filter(|c| !c.is_whitespace() && *c != '`')
        .take(NAME_BYTES)
        .collect()
}

fn last(path: &str) -> &str {
    path.rsplit('.').next().unwrap_or(path)
}

/// Whether an annotation of this `name`, which is none of the project's, may stand for previews that
/// only a drawing tells.
fn may_be_librarys(name: &str) -> bool {
    let name = last(name);
    name.contains("Preview") && !NO_PREVIEWS.contains(&name) && google_previews(name).is_none()
}

/// The name of the annotation whose text starts with `text`.
fn called(text: &str) -> &str {
    let text = text.trim_start_matches('@');
    let part = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.' | '`');
    text.split(|c| !part(c)).next().unwrap_or_default()
}

/// An annotation, by its name as it is written, and what names it as a preview.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Used {
    name: String,
    preview: Option<String>,
}

/// An annotation class of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Class {
    /// Its name with its package.
    name: String,
    used: Vec<Used>,
}

/// The annotation classes of a file that have annotations.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Classes {
    head: Head,
    classes: Vec<Class>,
    /// It has more of them than are kept.
    cut: bool,
}

impl Classes {
    /// Those of the file `text`, whose definitions are `defuns`, in one pass over these.
    pub(super) fn of(text: &Rope, defuns: &Defuns) -> Self {
        let first = defuns.iter().next().map_or(0, |defun| defun.range.start);
        let head = Head::of(&text.slice(0..first.min(HEAD_BYTES)).to_string());
        let part = |range: &std::ops::Range<usize>| {
            let end = range.end.min(range.start + NAME_BYTES);
            text.slice(range.start..end).to_string()
        };
        let mut marks = defuns.marks().filter(|mark| is_annotation(mark)).peekable();
        let (mut classes, mut count, mut cut) = (Vec::new(), 0, false);
        // Where the definitions so far end: one that starts before that is inside another.
        let mut end = 0;
        for defun in defuns.iter() {
            let direct = defun.range.start >= end;
            end = end.max(defun.range.end);
            let kept = direct && defun.kind == DefunKind::Type && !cut;
            let mut used = Vec::new();
            while let Some(mark) = marks.next_if(|mark| mark.range.start < defun.range.start) {
                if !kept || cut {
                    continue;
                }
                cut = count == MAX_USED || classes.len() == MAX_CLASSES;
                count += 1;
                used.push(Used {
                    name: bare(called(&part(&mark.range))),
                    preview: (!mark.name.is_empty()).then(|| part(&mark.name)),
                });
            }
            // One whose annotations were not all read would stand for a part of its previews.
            if used.is_empty() || cut {
                continue;
            }
            let name = bare(&part(&defun.name));
            let name = match head.package.as_str() {
                "" => name,
                package => format!("{package}.{name}"),
            };
            classes.push(Class { name, used });
        }
        Self { head, classes, cut }
    }

    /// How many annotation classes and annotations are kept.
    pub(super) fn size(&self) -> (usize, usize) {
        let used = self.classes.iter().map(|class| class.used.len()).sum();
        (self.classes.len(), used)
    }

    /// Whether the file has more of them than are kept.
    pub(super) fn is_cut(&self) -> bool {
        self.cut
    }

    /// The file's head.
    pub(super) fn head(&self) -> &Head {
        &self.head
    }

    pub(super) fn is_empty(&self) -> bool {
        self.classes.is_empty()
    }
}

/// Whether `mark` is an annotation, a `@Preview` or another.
fn is_annotation(mark: &Defun) -> bool {
    matches!(mark.kind, DefunKind::Mark | DefunKind::Annotation)
}

/// The annotation classes of a project, by their names with their packages.
#[derive(Default)]
pub(super) struct Known<'a> {
    /// `None` for one that is there twice.
    classes: BTreeMap<&'a str, Option<(&'a Head, &'a Class)>>,
}

impl<'a> Known<'a> {
    /// Those of `files`.
    pub(super) fn of(files: impl IntoIterator<Item = &'a Classes>) -> Self {
        let mut classes = BTreeMap::new();
        for file in files {
            for class in &file.classes {
                (classes.entry(class.name.as_str()))
                    .and_modify(|there| *there = None)
                    .or_insert(Some((&file.head, class)));
            }
        }
        Self { classes }
    }

    /// What the annotations `names` stand for in a file with this `head`: those that are the project's
    /// own, nothing where that is too much or took too long, and those that may be a library's.
    pub(super) fn all<'n>(
        &self,
        head: &Head,
        names: impl IntoIterator<Item = &'n String>,
    ) -> (HashMap<String, PreviewNames>, BTreeSet<String>) {
        let mut left = MAX_ALL_STEPS;
        let (mut found, mut libraries) = (HashMap::new(), BTreeSet::new());
        for name in names {
            let mut walk = Walk {
                known: self,
                path: Vec::new(),
                names: Vec::new(),
                library: false,
                steps: left.min(MAX_STEPS),
            };
            let steps = walk.steps;
            if let Some((head, class)) = walk.meant(head, name) {
                walk.path.push(&class.name);
                let whole = walk.add(head, class);
                let names = if whole { walk.names } else { Vec::new() };
                found.insert(name.clone(), names);
                walk.library &= whole;
            } else {
                walk.library = may_be_librarys(name);
            }
            if walk.library {
                libraries.insert(name.clone());
            }
            left -= steps - walk.steps;
            if left == 0 {
                break;
            }
        }
        (found, libraries)
    }
}

/// The previews of one annotation, as they are gathered.
struct Walk<'k, 'a> {
    known: &'k Known<'a>,
    /// The classes it is inside.
    path: Vec<&'a str>,
    names: PreviewNames,
    /// One of the annotations may be a library's.
    library: bool,
    /// How many names may still be looked up.
    steps: usize,
}

impl<'a> Walk<'_, 'a> {
    /// The class `name` means in a file with this `head`.
    fn meant(&mut self, head: &Head, name: &str) -> Option<(&'a Head, &'a Class)> {
        for full in head.meanings(name) {
            self.steps = self.steps.checked_sub(1)?;
            if let Some(there) = self.known.classes.get(full.as_str()) {
                return *there;
            }
        }
        None
    }

    /// Adds the previews of `class`. Returns whether that was all of them.
    fn add(&mut self, head: &Head, class: &'a Class) -> bool {
        for used in &class.used {
            let meant = self.meant(head, &used.name);
            if self.steps == 0 {
                return false;
            }
            if let Some((head, inner)) = meant {
                if self.path.contains(&inner.name.as_str()) {
                    continue;
                }
                if self.path.len() == MAX_DEPTH {
                    return false;
                }
                self.path.push(&inner.name);
                let whole = self.add(head, inner);
                self.path.pop();
                if !whole {
                    return false;
                }
            } else if last(&used.name) == "Preview" {
                self.names.push(used.preview.clone());
            } else if let Some(googles) = google_previews(last(&used.name)) {
                (self.names).extend(googles.iter().map(|name| Some((*name).to_owned())));
            } else {
                self.library |= may_be_librarys(&used.name);
            }
            if self.names.len() > MAX_STANDS_FOR {
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests;
