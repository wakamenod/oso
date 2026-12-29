//! The programs of a Rust project, for the prompt that asks what to debug (ADR 0371): a line
//! `cargo run …` for each, read from the project's `Cargo.toml` files and the names beside them.
//!
//! Must not depend on: the editor's state or a process. Cargo is not asked.
//!
//! - It reads the disk, so it is called off the UI thread, and only for a project that is trusted. Only
//!   what is under the root is read, links followed.
//! - A file can nest deep enough to need a large stack: a caller's thread has [`crate::config::STACK`].
//! - Each line runs from the root: `-p` names a package of the root's workspace, and `cd` goes to one that
//!   is not of it, which is only the one nearest to the person's file.
//! - What the rules are not sure of is left out: a pattern of members with more than `*`, a member that is
//!   one only as a dependency by path, and a name with characters that few have.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use toml::de::{DeTable, DeValue};

use crate::app::runs::bytes_of;
use crate::config::tear_down;

/// The most lines of a project.
const MAX_LINES: usize = 200;
/// The most packages looked at.
const MAX_PACKAGES: usize = 500;
/// The most names of a directory looked through.
const MAX_ENTRIES: usize = 2000;
/// The most directories looked in between a buffer's file and the root.
const MAX_ABOVE: usize = 32;
/// The most bytes read of a `Cargo.toml`; a larger one gives nothing.
const MAX_BYTES: usize = 256 * 1024;
/// The most bytes of a name.
const MAX_NAME: usize = 100;

/// A program that can be debugged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Offered {
    /// What a person would type for it.
    pub line: String,
    /// The `Cargo.toml` that has it, from the root.
    pub file: String,
}

/// The programs of the project at `root`: first those of the package nearest to the directory `from`, then
/// those of the root's own, then those of the other members of its workspace.
pub(super) fn programs(root: &Path, from: &Path) -> Vec<Offered> {
    let Ok(real) = root.canonicalize() else {
        return Vec::new();
    };
    let top = Manifest::read(&real, "").unwrap_or_default();
    let mut packages = vec![String::new()];
    packages.extend(members(&real, &top));
    let near = (from.ancestors().take(MAX_ABOVE))
        .take_while(|at| at.starts_with(root))
        .filter_map(|at| at.strip_prefix(root).ok()?.to_str())
        .find(|below| Manifest::read(&real, below).is_some_and(|read| read.package.is_some()));
    let mut lines = Vec::new();
    if let Some(near) = near {
        match packages.iter().position(|below| below == near) {
            Some(at) => packages[..=at].rotate_right(1),
            None if is_plain(near, "_-./") => {
                let of = Manifest::read(&real, near).unwrap_or_default();
                lines.extend(of.lines(&real, near, &format!("cd {near} && cargo run"), false));
            }
            None => {}
        }
    }
    for below in &packages {
        if lines.len() >= MAX_LINES {
            break;
        }
        if let Some(of) = Manifest::read(&real, below) {
            let named = !below.is_empty() || top.defaults;
            lines.extend(of.lines(&real, below, "cargo run", named));
        }
    }
    lines.truncate(MAX_LINES);
    lines
}

/// What is read of a `Cargo.toml`.
#[derive(Default)]
struct Manifest {
    package: Option<Package>,
    /// Of its workspace: the patterns of its members, and what is none though a pattern has it.
    members: Vec<String>,
    exclude: Vec<String>,
    /// Whether its workspace says which members are meant where none is named.
    defaults: bool,
}

struct Package {
    name: String,
    /// Whether the files in their usual places are programs too.
    finds: bool,
    /// The program that `cargo run` takes where none is named.
    first: Option<String>,
    declared: Vec<Program>,
}

struct Program {
    name: String,
    /// Its source from the package, if it is said.
    path: Option<PathBuf>,
    features: Vec<String>,
}

impl Manifest {
    /// The one in the directory `below` the root, whose real path is `real`.
    fn read(real: &Path, below: &str) -> Option<Self> {
        let bytes = bytes_of(&real.join(below).join("Cargo.toml"), real)?;
        if bytes.len() > MAX_BYTES {
            return None;
        }
        let table = DeTable::parse(str::from_utf8(&bytes).ok()?).ok()?;
        let read = Self::of(table.get_ref());
        tear_down(table.into_inner());
        Some(read)
    }

    fn of(table: &DeTable<'_>) -> Self {
        let workspace = get(table, "workspace").and_then(DeValue::as_table);
        let words = |name| workspace.map_or_else(Vec::new, |of| strings(of, name));
        let bins = get(table, "bin").and_then(DeValue::as_array);
        let declared: Vec<Program> = (bins.into_iter().flatten())
            .filter_map(|bin| {
                let bin = bin.get_ref().as_table()?;
                Some(Program {
                    name: string(bin, "name")?,
                    path: string(bin, "path").map(PathBuf::from),
                    features: strings(bin, "required-features"),
                })
            })
            .collect();
        let package = get(table, "package").and_then(DeValue::as_table);
        let package = package.and_then(|of| {
            // In the edition of 2015, one that says its programs has no others.
            let old = get(of, "edition").is_none_or(|edition| edition.as_str() == Some("2015"));
            let finds = get(of, "autobins").and_then(DeValue::as_bool);
            Some(Package {
                name: string(of, "name")?,
                finds: finds.unwrap_or(!old || declared.is_empty()),
                first: string(of, "default-run"),
                declared,
            })
        });
        Self {
            package,
            members: words("members"),
            exclude: words("exclude"),
            defaults: workspace.is_some_and(|of| of.contains_key("default-members")),
        }
    }

    /// The lines of its package, which is `below` the root, each beginning with `run`, and with the
    /// package's name if `named`.
    fn lines(&self, real: &Path, below: &str, run: &str, named: bool) -> Vec<Offered> {
        let Some(package) = &self.package else {
            return Vec::new();
        };
        if named && !is_plain(&package.name, "_-") {
            return Vec::new();
        }
        let of = if named {
            format!(" -p {}", package.name)
        } else {
            String::new()
        };
        let file = Path::new(below).join("Cargo.toml");
        let file = oso_dap::limits::shown(&file.display().to_string(), 1024);
        let programs = package.programs(real, below).into_iter();
        programs
            .filter(|program| {
                is_plain(&program.name, "_-")
                    && (program.features.iter()).all(|feature| is_plain(feature, "_-+./"))
            })
            .map(|program| {
                let features = if program.features.is_empty() {
                    String::new()
                } else {
                    format!(" --features {}", program.features.join(","))
                };
                Offered {
                    line: format!("{run}{of} --bin {}{features}", program.name),
                    file: file.clone(),
                }
            })
            .collect()
    }
}

impl Package {
    /// Its programs: the one that `cargo run` takes, then the package's namesake, then by name.
    fn programs(&self, real: &Path, below: &str) -> Vec<Program> {
        let mut all: Vec<Program> = (self.declared.iter())
            .map(|program| Program {
                name: program.name.clone(),
                path: None,
                features: program.features.clone(),
            })
            .collect();
        if self.finds {
            let found = found(real, &real.join(below), &self.name);
            // One that is said is not found again, under its file's name.
            all.extend(found.into_iter().filter(|found| {
                let place = found.path.as_deref().map(plain_path);
                !(self.declared.iter()).any(|said| {
                    said.name == found.name || said.path.as_deref().map(plain_path) == place
                })
            }));
        }
        all.sort_by_cached_key(|program| {
            (
                self.first.as_ref() != Some(&program.name),
                program.name != self.name,
                program.name.clone(),
            )
        });
        all
    }
}

/// `path` without the parts that say nothing, as `./`.
fn plain_path(path: &Path) -> PathBuf {
    path.components()
        .filter(|part| !matches!(part, std::path::Component::CurDir))
        .collect()
}

/// The programs in the usual places of the package `name` at `at`: `src/main.rs`, and those of `src/bin`.
fn found(real: &Path, at: &Path, name: &str) -> Vec<Program> {
    let is_file = |path: &str| inside(real, &at.join(path)).is_some_and(|path| path.is_file());
    let mut found = Vec::new();
    let mut add = |name: &str, path: String| {
        if is_file(&path) {
            found.push(Program {
                name: name.to_owned(),
                path: Some(path.into()),
                features: Vec::new(),
            });
        }
    };
    add(name, "src/main.rs".to_owned());
    for entry in names_in(real, &at.join("src/bin")) {
        if entry.starts_with('.') {
            continue;
        }
        match entry.strip_suffix(".rs") {
            Some(stem) => add(stem, format!("src/bin/{entry}")),
            None => add(&entry, format!("src/bin/{entry}/main.rs")),
        }
    }
    found
}

/// Where the members of the workspace that `top`, the root's, has are, from the root, without the root's own.
fn members(real: &Path, top: &Manifest) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut all = Vec::new();
    for pattern in &top.members {
        let by_name = !pattern.contains('*');
        for below in matching(real, pattern) {
            let path = Path::new(&below);
            let left_out = !by_name
                && top
                    .exclude
                    .iter()
                    .any(|out| path.starts_with(plain_path(Path::new(out))));
            if !below.is_empty() && !left_out && seen.insert(below.clone()) {
                all.push(below);
            }
            if all.len() >= MAX_PACKAGES {
                return all;
            }
        }
    }
    all
}

/// The directories under the root that `pattern` names, where `*` stands for any part of one name.
fn matching(real: &Path, pattern: &str) -> Vec<String> {
    let mut found = vec![String::new()];
    if pattern.starts_with('/') || pattern.contains(['?', '[', '\\']) || pattern.contains("**") {
        return Vec::new();
    }
    for part in pattern.split('/').filter(|part| !matches!(*part, "" | ".")) {
        if part == ".." {
            return Vec::new();
        }
        let join = |below: &str, name: &str| {
            if below.is_empty() {
                name.to_owned()
            } else {
                format!("{below}/{name}")
            }
        };
        let mut next = Vec::new();
        for below in &found {
            if part.contains('*') {
                let mut names = names_in(real, &real.join(below));
                names.retain(|name| fits(name, part));
                next.extend(names.iter().map(|name| join(below, name)));
            } else {
                next.push(join(below, part));
            }
            if next.len() >= MAX_PACKAGES {
                next.truncate(MAX_PACKAGES);
                break;
            }
        }
        found = next;
    }
    found
}

/// Whether `name` is as `pattern`, whose `*` each stand for any characters.
fn fits(name: &str, pattern: &str) -> bool {
    let mut parts = pattern.split('*');
    let Some(mut left) = name.strip_prefix(parts.next().unwrap_or_default()) else {
        return false;
    };
    let mut parts: Vec<&str> = parts.collect();
    let last = parts.pop();
    for part in parts {
        let Some(at) = left.find(part) else {
            return false;
        };
        left = &left[at + part.len()..];
    }
    last.map_or(left.is_empty(), |last| left.ends_with(last))
}

/// The names in the directory `at`, sorted, if it is under the root.
fn names_in(real: &Path, at: &Path) -> Vec<String> {
    let entries = inside(real, at).and_then(|at| fs::read_dir(at).ok());
    let mut names: Vec<String> = (entries.into_iter().flatten().take(MAX_ENTRIES))
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .collect();
    names.sort();
    names
}

/// The real path of `path`, if it is under the root.
fn inside(real: &Path, path: &Path) -> Option<PathBuf> {
    path.canonicalize()
        .ok()
        .filter(|path| path.starts_with(real))
}

/// Whether `word` can stand in a line as it is: letters, digits and `more`, and no option.
fn is_plain(word: &str, more: &str) -> bool {
    let known = |c: char| c.is_ascii_alphanumeric() || more.contains(c);
    !word.is_empty() && word.len() <= MAX_NAME && !word.starts_with('-') && word.chars().all(known)
}

fn get<'t, 'i>(table: &'t DeTable<'i>, name: &str) -> Option<&'t DeValue<'i>> {
    table.get(name).map(|value| value.get_ref())
}

fn string(table: &DeTable<'_>, name: &str) -> Option<String> {
    get(table, name)?.as_str().map(str::to_owned)
}

fn strings(table: &DeTable<'_>, name: &str) -> Vec<String> {
    let all = get(table, name).and_then(DeValue::as_array);
    (all.into_iter().flatten())
        .filter_map(|value| value.get_ref().as_str().map(str::to_owned))
        .collect()
}

#[cfg(all(test, unix))]
mod tests;
