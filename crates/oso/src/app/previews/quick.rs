//! What builds one edited file again after a whole build (ADR 0360, step 6c): the compiler for that
//! file, then the linker for the library of the app or the package's framework that has it.
//!
//! Must not depend on: processes or the file system: what it needs of a file it is given.
//!
//! - **Everything it writes goes to a folder of its own,** so `xcodebuild` finds its files as it left
//!   them. An output it does not know, or an unknown option that names a place in `xcodebuild`'s folder,
//!   gives no plan, and then only `xcodebuild` draws.
//! - **The compiler's module caches are the exception:** they are `xcodebuild`'s. If a module is missing in
//!   `ModuleCache.noindex`, the compiler makes it and those that use it anew there. If one is missing among the
//!   explicit ones, the compile may fail, and then only `xcodebuild` draws.
//! - It is wrong where other files use what the edit changed, such as a type's stored fields. So its
//!   picture is marked, and `xcodebuild` runs after it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::steps::{Step, Steps};

/// The option for what the compiler writes when it is only asked.
const SCANNED: &str = "-dependency-scan-serialize-diagnostics-path";
/// The options before what the compiler only reads, or keeps its modules in, when it is asked. The files
/// it would write in a build are among them: it is not told to build.
const ASKED: &[&str] = &[
    "-F",
    "-I",
    "-clang-build-session-file",
    "-clang-scanner-module-cache-path",
    "-const-gather-protocols-list",
    "-emit-localized-strings-path",
    "-emit-module-path",
    "-emit-objc-header-path",
    "-index-store-path",
    "-iquote",
    "-ivfsoverlay",
    "-ivfsstatcache",
    "-module-cache-path",
    "-output-file-map",
    "-sdk-module-cache-path",
];
/// Those as it compiles one file.
const COMPILED: &[&str] = &[
    "-F",
    "-I",
    "-c",
    "-clang-build-session-file",
    "-const-gather-protocols-file",
    "-debug-module-path",
    "-iquote",
    "-ivfsoverlay",
    "-ivfsstatcache",
    "-load-plugin-executable",
    "-load-resolved-plugin",
    "-module-cache-path",
    "-primary-file",
];
/// The linker's.
const LINKED: &[&str] = &["-F", "-L", "-add_ast_path", "-filelist", "-rpath"];

/// Where a build put things, and where this puts its own.
#[derive(Clone, Copy)]
pub(super) struct Folders<'a> {
    /// `xcodebuild`'s, from which all is read.
    pub(super) data: &'a Path,
    /// Where the apps are in it.
    pub(super) products: &'a Path,
    /// This one's, which is made anew each time.
    pub(super) own: &'a Path,
}

/// A command, and the list of files it reads, which is written first.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Planned {
    pub(super) step: Step,
    pub(super) list: Option<(PathBuf, String)>,
}

/// The whole of it.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Plan {
    pub(super) links: Vec<Planned>,
    /// Each library of the build with the one that takes its place.
    pub(super) libraries: Vec<(PathBuf, PathBuf)>,
}

/// The list of the files of a compiler's `step`, which is in the build's folder `data`.
pub(super) fn files_of<'a>(step: &'a Step, data: &Path) -> Option<&'a Path> {
    let mut lists = step.args.iter().filter_map(|arg| arg.strip_prefix('@'));
    let list = lists.next().filter(|list| is_below(list, data))?;
    lists.next().is_none().then_some(Path::new(list))
}

/// What asks the compiler for the commands of `module`, one for each file.
pub(super) fn asks(steps: &Steps, module: &str, folders: Folders<'_>) -> Option<Step> {
    let mut step = steps.all()?.0.get(module)?.clone();
    let lists = step.args.iter().filter_map(|arg| arg.strip_prefix('@'));
    if !lists.into_iter().all(|list| is_below(list, folders.data)) {
        return None;
    }
    let whole = ["-incremental", "-enable-batch-mode"];
    step.args.retain(|arg| !whole.contains(&arg.as_str()));
    let alone = ["-disable-batch-mode", "-driver-print-jobs"];
    step.args.extend(alone.map(str::to_owned));
    let scanned = own_file(step.after(SCANNED)?, folders)?;
    let at = step.args.iter().position(|arg| arg == SCANNED)?;
    step.args[at + 1] = scanned;
    leaves(&step.args, ASKED, folders).then_some(step)
}

/// The compiler's command for `file` among those in `said`, the answer to [`asks`] of a step in `dir`,
/// with its outputs in this one's folder, and the object file the build has.
pub(super) fn compile(
    said: &str,
    dir: &Path,
    file: &Path,
    folders: Folders<'_>,
) -> Option<(Step, PathBuf)> {
    let mut jobs = said
        .lines()
        .filter_map(|line| Step::read(dir, line, &["swift-frontend"]))
        .filter(|step| {
            let is_it = |primary: &str| plain(Path::new(primary)) == plain(file);
            step.after("-primary-file").is_some_and(is_it)
        });
    let mut step = jobs.next().filter(|step| {
        let compiles = ["-frontend", "-c"].map(str::to_owned);
        step.args.starts_with(&compiles)
    })?;
    if jobs.next().is_some() {
        return None;
    }
    let object = PathBuf::from(step.after("-o")?);
    let mut args = Vec::new();
    let mut words = std::mem::take(&mut step.args).into_iter();
    while let Some(word) = words.next() {
        match word.as_str() {
            // What Xcode's search is built from.
            "-index-store-path" | "-index-unit-output-path" => {
                words.next()?;
            }
            "-index-system-modules" | "-index-ignore-clang-modules" => {}
            "-o" => args.extend([word, own_file(&words.next()?, folders)?]),
            // It names no place: the option with `-path` after it does, a folder.
            "-emit-localized-strings" => args.push(word),
            word if word.starts_with("-emit-") || word == "-serialize-diagnostics-path" => {
                if !word.ends_with("-path") {
                    return None;
                }
                let place = own_file(&words.next()?, folders)?;
                args.extend([word.to_owned(), place]);
            }
            word if word.contains("output") || word.contains("save-temps") => return None,
            _ => args.push(word),
        }
    }
    step.args = args;
    leaves(&step.args, COMPILED, folders).then_some((step, object))
}

/// The links after the file with this `object` was compiled, for the app whose library is `library`.
/// `read` gives a list of files that a link has.
pub(super) fn links(
    steps: &Steps,
    object: &Path,
    library: &Path,
    folders: Folders<'_>,
    read: &dyn Fn(&Path) -> Option<String>,
) -> Option<Plan> {
    let own = |path: &str| own_file(path, folders);
    // What takes whose place, by the name without `/private`.
    let mut changed = HashMap::from([(plain(object), own(object.to_str()?)?)]);
    let mut plan = Plan {
        links: Vec::new(),
        libraries: Vec::new(),
    };
    for link in steps.all()?.1 {
        let output = link.after("-o")?;
        let is_part = link.args.iter().any(|arg| arg == "-r");
        let packages = folders.products.join("PackageFrameworks");
        let is_library = plain(Path::new(output)) == plain(library) || is_below(output, &packages);
        if is_of_another(output, library) {
            continue;
        }
        if !is_part && !is_library {
            // The app may load it: with the changed code, the picture could be one of the old code.
            if has_any(link, &changed, folders, read)? {
                return None;
            }
            continue;
        }
        let Some(planned) = link_again(link, &changed, folders, read)? else {
            continue;
        };
        let new = own(output)?;
        if is_library {
            let place = (PathBuf::from(output), PathBuf::from(&new));
            plan.libraries.push(place);
        } else {
            changed.insert(plain(Path::new(output)), new);
        }
        plan.links.push(planned);
    }
    (!plan.libraries.is_empty()).then_some(plan)
}

/// Whether `output` is in the bundle of a program that the app of `library` does not load, as a widget's.
fn is_of_another(output: &str, library: &Path) -> bool {
    let is = |path: &Path, kind: &str| path.extension().is_some_and(|its| its == kind);
    let (output, library) = (plain(Path::new(output)), plain(library));
    let app = library.ancestors().find(|path| is(path, "app"));
    output.ancestors().any(|path| {
        ["appex", "xpc", "xctest"].iter().any(|kind| is(path, kind))
            || (is(path, "app") && Some(path) != app)
    })
}

/// Whether `link`, which is not done again, has any of what is in `changed`. `None` if it is not known.
fn has_any(
    link: &Step,
    changed: &HashMap<PathBuf, String>,
    folders: Folders<'_>,
    read: &dyn Fn(&Path) -> Option<String>,
) -> Option<bool> {
    let is_changed = |file: &str| changed.contains_key(&plain(Path::new(&unescaped(file))));
    // An app's own program, which only starts its library, gets its list by `-Xlinker` words.
    let args = link.args.iter().map(String::as_str);
    let words: Vec<_> = args.filter(|arg| *arg != "-Xlinker").collect();
    for (at, word) in words.iter().enumerate() {
        let is_named = at > 0 && words[at - 1] == "-filelist";
        let list = match word.strip_prefix('@') {
            _ if is_named => word,
            Some(list) if is_list(word) => list,
            _ if is_changed(word) => return Some(true),
            _ => continue,
        };
        if !is_below(list, folders.data) {
            return None;
        }
        if read(Path::new(list))?.lines().any(is_changed) {
            return Some(true);
        }
    }
    Some(false)
}

/// `link` with what is in `changed` in its place and its outputs in this one's folder. `Some(None)` if it
/// has none of it.
#[expect(
    clippy::option_option,
    reason = "a link that needs nothing is no failure, and `?` reads best at both ends"
)]
fn link_again(
    link: &Step,
    changed: &HashMap<PathBuf, String>,
    folders: Folders<'_>,
    read: &dyn Fn(&Path) -> Option<String>,
) -> Option<Option<Planned>> {
    let list = (link.args.iter()).find_map(|arg| arg.strip_prefix('@').filter(|_| is_list(arg)));
    let Some(list) = link.after("-filelist").or(list) else {
        return Some(None);
    };
    if !is_below(list, folders.data) {
        return None;
    }
    let files = read(Path::new(list))?;
    let swapped = |file: &str| changed.get(&plain(Path::new(&unescaped(file)))).cloned();
    if !files.lines().any(|file| swapped(file).is_some()) {
        return Some(None);
    }
    // Each of the two programs reads its own form of a list.
    let is_swift = link.program == "swiftc";
    let files = files.lines().map(|file| match swapped(file) {
        Some(new) if is_swift => new.replace(' ', "\\ "),
        Some(new) => new,
        None => file.to_owned(),
    });
    let files = files.map(|file| file + "\n").collect();
    let own_list = own_file(list, folders)?;

    let mut step = link.clone();
    let mut out = false;
    for at in 0..step.args.len() {
        let arg = step.args[at].clone();
        // The linker's own options come one word at a time, each after `-Xlinker`.
        if arg == "-Xlinker" {
            continue;
        }
        if std::mem::take(&mut out) {
            step.args[at] = own_file(&arg, folders)?;
        } else if arg == list {
            step.args[at].clone_from(&own_list);
        } else if arg.strip_prefix('@') == Some(list) {
            step.args[at] = format!("@{own_list}");
        } else if matches!(arg.as_str(), "-map" | "-save-temps") || arg.starts_with("-emit-module")
        {
            return None;
        } else {
            out = matches!(arg.as_str(), "-o" | "-dependency_info" | "-object_path_lto");
        }
    }
    if !leaves(&step.args, LINKED, folders) {
        return None;
    }
    Some(Some(Planned {
        step,
        list: Some((own_list.into(), files)),
    }))
}

/// Whether `args` leave the build's folder as it is: each that names a place there is a file to read, or
/// follows one of the options `known`.
fn leaves(args: &[String], known: &[&str], folders: Folders<'_>) -> bool {
    let data = plain(folders.data);
    let Some(data) = data.to_str() else {
        return false;
    };
    // The word after one of these is for another program, as it stands.
    let passed_on = ["-Xcc", "-Xlinker"];
    let words: Vec<_> = (args.iter().map(String::as_str))
        .filter(|arg| !passed_on.contains(arg))
        .collect();
    words.iter().enumerate().all(|(at, word)| {
        let before = at.checked_sub(1).map_or("", |before| words[before]);
        let is_value = before.starts_with('-') && !before.contains('/');
        let joined = ["-F", "-I", "-L", "@"];
        !word.contains(data)
            || known.contains(&before)
            || joined.iter().any(|option| {
                word.strip_prefix(option)
                    .is_some_and(|path| is_below(path, folders.data))
            })
            || (!is_value && is_below(word, folders.data))
    })
}

/// Whether `arg` names a list of files. `@rpath/…` and `@loader_path` are places in an app.
fn is_list(arg: &str) -> bool {
    arg.starts_with("@/")
}

/// Where this one writes what the build wrote to `path`, which must be the build's own: the same place
/// below its own folder, so that no two are one.
fn own_file(path: &str, folders: Folders<'_>) -> Option<String> {
    let (path, data) = (plain(Path::new(path)), plain(folders.data));
    let below = path.strip_prefix(data).ok()?;
    let steps = below.components();
    let inside = steps.clone().count() > 0
        && (steps.into_iter()).all(|part| matches!(part, std::path::Component::Normal(_)));
    let own = inside.then(|| folders.own.join(below))?;
    own.to_str().map(str::to_owned)
}

fn is_below(path: &str, folder: &Path) -> bool {
    let path = plain(Path::new(path));
    let up = path
        .components()
        .any(|part| part == std::path::Component::ParentDir);
    !up && path.starts_with(plain(folder))
}

/// `path` as Xcode writes it, which leaves out the `/private` of the system's folders.
pub(super) fn plain(path: &Path) -> PathBuf {
    match path.strip_prefix("/private") {
        Ok(rest) => Path::new("/").join(rest),
        Err(_) => path.to_owned(),
    }
}

pub(super) fn unescaped(file: &str) -> String {
    file.replace("\\ ", " ")
}

#[cfg(test)]
mod tests;
