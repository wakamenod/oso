//! Opening the place that a line of a run's log names (ADR 0343, `flutter run`): looked for on a
//! thread of its own, `oso-flutter-place`, and opened at its line in the log's window.
//!
//! Must not depend on: key presses or the log's text; the command read the place out of it.
//!
//! - `package:NAME/PATH` is looked up in the package's own `.dart_tool/package_config.json`, or the
//!   nearest one above it up to the project's root; `file:` is a local path; anything else is a path from
//!   the package's directory.
//! - **Only a regular file under the project's root or the run's SDK opens,** its links followed: the app
//!   writes the log, so it may name anything.
//! - A place on another computer, or an automounter's or a device's, is never looked at.
//! - The configuration is outside text: at most [`MAX_CONFIG`] bytes, read from a regular file.
//! - It opens only while the window the command ran in still shows the log.

use std::io::Read as _;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use oso_core::buffer::BufferId;
use oso_core::editor::VisitColumn;
use oso_core::window::WindowId;
use oso_lsp::{json, uri};

use super::super::App;
use crate::app::UserEvent;
use crate::app::dired::lexically_clean;
use crate::git::printable;
use crate::sessions::paths::resolved;

/// The most looks that run at once: one that a hung disk holds is not waited for.
const MAX_LOOKS: usize = 4;
/// The most bytes read of a package configuration.
const MAX_CONFIG: u64 = 4 * 1024 * 1024;
/// The most characters of a place said.
const MAX_SAID: usize = 120;

/// The looks under way.
#[derive(Default)]
pub(super) struct Looks(Arc<AtomicUsize>);

/// Where the places of a run's log are looked for.
#[derive(Debug, Clone)]
pub(super) struct Base {
    pub(super) root: PathBuf,
    /// The package's directory.
    pub(super) directory: PathBuf,
    /// The SDK that the run was started from, once it is known.
    pub(super) sdk: Option<PathBuf>,
}

/// What a look found: the file, or what to say.
#[derive(Debug)]
pub(crate) struct Looked {
    window: WindowId,
    log: BufferId,
    found: Result<PathBuf, String>,
    line: usize,
    column: usize,
}

impl App {
    /// `flutter-visit-place`: opens the file that `place` in `log` names, if it may.
    pub(super) fn visit_flutter_place(
        &mut self,
        log: BufferId,
        place: String,
        (line, column): (usize, usize),
    ) {
        let Some(base) = self.flutter_base(log) else {
            return;
        };
        let window = self.editor.window().id();
        let running = Arc::clone(&self.flutter.looks.0);
        if running.fetch_add(1, Ordering::AcqRel) >= MAX_LOOKS {
            running.fetch_sub(1, Ordering::AcqRel);
            return (self.editor).echo("Still looking for the files asked before; not looked for");
        }
        let waker = self.waker.clone();
        let held = Arc::clone(&running);
        let spawned = thread::Builder::new()
            .name("oso-flutter-place".into())
            .spawn(move || {
                let found = find(&place, &base);
                held.fetch_sub(1, Ordering::AcqRel);
                let looked = Looked {
                    window,
                    log,
                    found,
                    line,
                    column,
                };
                let _ = waker.send(UserEvent::Flutter(super::Done::Looked(looked)));
            });
        if let Err(e) = spawned {
            running.fetch_sub(1, Ordering::AcqRel);
            self.editor
                .error(format!("The place could not be looked for: {e}"));
        }
    }

    pub(super) fn flutter_looked(&mut self, looked: Looked) {
        let here = self.editor.window();
        if here.id() != looked.window || here.buffer() != looked.log {
            return;
        }
        match looked.found {
            // `M-,` goes back to the log.
            Ok(path) => {
                let column = VisitColumn::Chars(looked.column.saturating_sub(1));
                (self.editor).xref_visit(path, oso_core::load::UNASKED, looked.line, column);
                self.serve_files();
            }
            Err(why) => self.editor.echo(why),
        }
        self.request_redraw();
    }
}

/// The file `place` names, if it may be opened; else why not, for a person.
fn find(place: &str, base: &Base) -> Result<PathBuf, String> {
    let said = printable(place, MAX_SAID);
    let path = match place.strip_prefix("package:") {
        Some(rest) => in_package(rest, base)?,
        None if place.starts_with("file:") => uri::to_path(place),
        None => Some(base.directory.join(place)),
    };
    let path = path.map(|path| lexically_clean(&path, &base.directory));
    let missing = || format!("No file {said}");
    let path = path.ok_or_else(missing)?;
    let real = resolved(&path).ok_or_else(missing)?;
    let within = std::iter::once(&base.root)
        .chain(&base.sdk)
        .filter_map(|within| resolved(within))
        .any(|within| real.starts_with(within));
    if !within {
        return Err(format!("{said} is in neither the project nor the SDK"));
    }
    if !std::fs::metadata(&real).is_ok_and(|metadata| metadata.is_file()) {
        return Err(missing());
    }
    Ok(path)
}

/// The path of `NAME/PATH`, what follows `package:`, as the package configuration has it.
fn in_package(rest: &str, base: &Base) -> Result<Option<PathBuf>, String> {
    let Some((name, path)) = rest.split_once('/') else {
        return Ok(None);
    };
    let (at, config) = configuration(base)?;
    let packages = config["packages"].as_array();
    let package = (packages.into_iter().flatten()).find(|package| package["name"] == *name);
    let Some(package) = package else {
        let name = printable(name, MAX_SAID);
        return Err(format!(
            "The package {name} is not in {CONFIG}: run pub get"
        ));
    };
    let word = |key: &str| package[key].as_str().unwrap_or_default();
    let found = uri::from_path(&at)
        .and_then(|at| joined(&at, word("rootUri")))
        .and_then(|root| joined(&root, word("packageUri")))
        .and_then(|lib| joined(&lib, path))
        .and_then(|file| uri::to_path(&file));
    Ok(found)
}

/// Where a package's configuration is, from its directory.
const CONFIG: &str = ".dart_tool/package_config.json";

/// The nearest configuration from the package's directory up to the project's root, and the
/// directory it is in, which its own relative places are from.
fn configuration(base: &Base) -> Result<(PathBuf, serde_json::Value), String> {
    let none = || format!("No {CONFIG}: run pub get");
    let found = (base.directory.ancestors())
        .take_while(|directory| directory.starts_with(&base.root))
        .find_map(|directory| {
            let real = resolved(&directory.join(CONFIG))?;
            real.is_file()
                .then_some((directory.join(".dart_tool"), real))
        });
    let (at, file) = found.ok_or_else(none)?;
    let unread = || format!("{CONFIG} could not be read");
    let (opened, metadata) = oso_platform::file_meta::open_for_reading(&file)
        .ok()
        .flatten()
        .ok_or_else(unread)?;
    if metadata.len() > MAX_CONFIG {
        return Err(format!("{CONFIG} is too large"));
    }
    let mut bytes = Vec::new();
    (opened.take(MAX_CONFIG).read_to_end(&mut bytes)).map_err(|_| unread())?;
    Ok((at, json::parse(&bytes).map_err(|_| unread())?))
}

/// The URI `to`, read from the directory `from`, a `file:` URI: `to` itself if it is one too, else
/// the path from `from`, its `.` and `..` taken out. `None` for any other URI, or one that goes above
/// the file system's root.
fn joined(from: &str, to: &str) -> Option<String> {
    if to.starts_with("file:") {
        return Some(to.trim_end_matches('/').to_owned());
    }
    if to.starts_with('/') || to.contains([':', '?', '#']) {
        return None;
    }
    let mut parts: Vec<&str> = from.strip_prefix("file:///")?.split('/').collect();
    for part in to.split('/') {
        match part {
            "" | "." => {}
            ".." => drop(parts.pop()?),
            part => parts.push(part),
        }
    }
    Some(format!("file:///{}", parts.join("/")))
}

#[cfg(all(test, unix))]
mod tests;
