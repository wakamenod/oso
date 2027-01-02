//! What a language server starts with, and the gate its thread runs before each start (ADR
//! 0138, Which servers; ADR 0192): the trust, the program, the programs it runs itself and the
//! files it takes its flags from, or an Xcode project nothing serves (ADR 0346), with what each
//! project has been told once, a worktree's Python environment (ADR 0347), dune's root for
//! OCaml's (ADR 0378), and the directory of a Java or Kotlin server's data (ADR 0356, ADR 0359).
//!
//! Must not depend on: the window system or the editor; the gate runs on the server's thread and
//! looks at files only through `find`, `flutter::near` and `data`, which alone writes.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use oso_lsp::server::{Found, Gate, Refused, Start};

use super::{data, find};
use crate::app::flutter;
use crate::app::flutter::near::Near;
use crate::config::{LspEntry, Needs, Withheld};
use crate::git::TrustedRoot;

/// The variable that names a Python environment.
const VIRTUAL_ENV: &str = "VIRTUAL_ENV";

/// The variable that names dune's root.
const DUNE_ROOT: &str = "DUNE_ROOT";

/// What the server of `entry` for `root` starts with, started by a visit to the file at `visited`.
pub(super) fn start_of(
    root: &Path,
    entry: &LspEntry,
    visited: Option<&str>,
    number: usize,
) -> Start {
    Start {
        name: entry.name.clone(),
        number,
        root: root.to_owned(),
        inherit: entry.env.clone(),
        section: entry.section.clone(),
        options: entry.options.clone(),
        settings_by_section: entry.settings_by_section,
        trigger_file: visited.map(str::to_owned),
        shows_classes: entry.shows_classes,
        snippets: entry.snippets,
        root_alone: entry.root_alone,
        finds_no_programs: entry.withholds.is_some(),
        imports_by: entry.imports_by,
        needs: entry.needs.map(|needs| needs.of),
        leaves_out: entry.leaves_out.clone(),
    }
}

/// The gate the server's thread runs before each start: the trust, then the program, then the
/// programs it runs itself and the files it takes its flags from, each missing one said once a
/// project in `said` (ADR 0192). One that is off starts nothing (ADR 0390): where its program is installed, `said` notes it
/// for the person. `asked` says that the person asked for the server, by `lsp-start` or `lsp-restart`.
pub(super) fn gate(
    trust: &TrustedRoot,
    entry: &LspEntry,
    (root, near): (&Path, &Near),
    (said, asked): (&Said, bool),
) -> Gate {
    let trust = trust.clone();
    let (helpers, flags_from, options) = (entry.helpers, entry.flags_from, entry.options.clone());
    let said = said.clone();
    let how = find::Where {
        in_project: entry.in_project.clone(),
        when_there: entry.when_there.clone(),
        command: entry.command.clone(),
        also_in: entry.also_in,
        xcode: entry.xcode,
    };
    let in_sdk = entry.in_sdk.clone();
    let (needs, withholds, fixed) = (entry.needs, entry.withholds, entry.set);
    let off = entry.off.is_some();
    // The person's own choice of it stands.
    let main_venv = entry.main_venv && !entry.env.iter().any(|name| name == VIRTUAL_ENV);
    let asks_dune = entry.asks_dune && !entry.env.iter().any(|name| name == DUNE_ROOT);
    let wanted = (entry.keeps_data).and_then(|keeps| data::Wanted::of(keeps, &entry.command));
    let near = near.clone();
    let root = root.to_owned();
    Box::new(move || {
        trust.check()?;
        let mut notes = Vec::new();
        let mut sdk_said = None;
        // With no choice left, why each program inside the project was passed over goes with
        // the reason, so that it reaches `*LSP*` too.
        let found = match &in_sdk {
            Some(in_sdk) => near
                .sdk(
                    in_sdk.sdk.as_deref(),
                    &root,
                    &mut notes,
                    flutter::find::dart,
                )
                .map(|dart| {
                    sdk_said = dart.said;
                    let args = how.command.iter().skip(1).map(Into::into).collect();
                    (dart.executable, args)
                }),
            None => find::program(&how, &root, &mut notes),
        };
        if off {
            may_say(found.is_ok(), asked, &said)?;
        }
        let (executable, mut args) = found.map_err(|why| {
            std::iter::once(why)
                .chain(notes.iter().cloned())
                .collect::<Vec<_>>()
                .join("; ")
        })?;
        let lacks = lacking(needs, executable.path(), &root)?;
        may_be_kept_from(withholds, executable.path())?;
        let (options, mut missing) =
            find::helpers(helpers, options.as_ref(), |name| find::on_path(name, &root));
        missing.extend(find::no_flags(flags_from, &root));
        missing.extend(sdk_said);
        if how.xcode {
            missing.extend(find::unserved(&near.directory(&root), &root));
        }
        missing.retain(|line| said.first(&root, line));
        let mut set = told(main_venv, asks_dune, (&root, &near), &mut notes);
        set.extend((fixed.iter()).map(|&(name, value)| (name.to_owned(), value.into())));
        notes.extend(withholds.map(|withheld| withheld.note.to_owned()));
        // Last, so that nothing is made for a server that does not start.
        let (mut lock, mut first_import) = (None, None);
        if let Some(wanted) = wanted {
            let state = oso_platform::privacy::state_dir()
                .ok_or("no directory for its data: oso has no state directory")?;
            let taken = data::take(&state, &root, wanted, &|| trust.revoked())?;
            args.extend(taken.args);
            lock = Some(taken.lock);
            first_import = taken.first_import;
        }
        Ok(Found {
            lock,
            executable,
            args,
            set,
            notes,
            options,
            said: missing,
            first_import,
            lacks,
        })
    })
}

/// The variables with a value that a server gets for `root`: a worktree's Python environment if
/// `main_venv`, and dune's root if `asks_dune`, where dune would take another. `notes` says so.
fn told(
    main_venv: bool,
    asks_dune: bool,
    (root, near): (&Path, &Near),
    notes: &mut Vec<String>,
) -> Vec<(String, OsString)> {
    let mut set = Vec::new();
    if main_venv
        && let Some(venv) = find::main_venv(root, near.main_repository(root).as_deref(), notes)
    {
        set.push((VIRTUAL_ENV.into(), venv.into()));
    }
    if asks_dune && let Some(own) = find::dune_root(root) {
        notes.push(
            "dune is told that this project is its root: it would take one above it, and pass \
             over this one"
                .to_owned(),
        );
        set.push((DUNE_ROOT.into(), own.into()));
    }
    set
}

/// What a server that is off is refused with (ADR 0390): without a word here, and where its program is `installed`, `said` has
/// the app tell of it. That it is not installed is said as of any other, but only when the person `asked`: then this is `Ok`,
/// as the search for it has the reason.
fn may_say(installed: bool, asked: bool, said: &Said) -> Result<(), Refused> {
    if installed {
        said.off(asked);
    } else if asked {
        return Ok(());
    }
    Err(Refused::Quietly)
}

/// Whether the server at `program` can be kept from what `withheld` names: `Err` says why not, for the person. Not on
/// Windows, nor through a program that stands in for it ([`find::stand_in`]).
fn may_be_kept_from(withheld: Option<Withheld>, program: &Path) -> Result<(), String> {
    let Some(withheld) = withheld else {
        return Ok(());
    };
    if cfg!(windows) {
        return Err(withheld.on_windows.to_owned());
    }
    match find::stand_in(program) {
        Some(what) => Err(format!(
            "{} {what}, {}",
            program.display(),
            withheld.by_a_stand_in
        )),
        None => Ok(()),
    }
}

/// What the server at `program` goes without where the program `needs` names is not installed, for
/// the person. `Err` where the server is itself a script which that program runs (ADR 0367).
fn lacking(needs: Option<Needs>, program: &Path, root: &Path) -> Result<Option<String>, String> {
    let Some(needs) = needs.filter(|needs| find::on_path(needs.program, root).is_none()) else {
        return Ok(None);
    };
    if find::is_npms(program) {
        return Err(needs.server_without.to_owned());
    }
    Ok(Some(needs.without.to_owned()))
}

/// The lines each project has been told, shared by the gates of every server, so that a line
/// is said once a project, not at each start.
#[derive(Debug, Clone, Default)]
pub(super) struct Said {
    lines: Arc<Mutex<HashSet<(PathBuf, String)>>>,
    off: Arc<Off>,
}

/// What a run of oso has told of a server that is off (ADR 0390): one entry alone is.
#[derive(Debug, Default)]
struct Off {
    /// Whether it was told.
    told: AtomicBool,
    /// Whether the app is to tell it now.
    to_tell: AtomicBool,
}

impl Said {
    /// Whether `line` is new to the project at `root`, which it is no longer.
    fn first(&self, root: &Path, line: &str) -> bool {
        self.lines
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert((root.to_owned(), line.to_owned()))
    }

    /// A server that is off is installed: the app is to tell it, once in a run of oso, and each time it is `asked` for.
    fn off(&self, asked: bool) {
        if !self.off.told.swap(true, Ordering::Relaxed) || asked {
            self.off.to_tell.store(true, Ordering::Relaxed);
        }
    }

    /// Whether the app is to tell of the server that is off, which it does now.
    pub(super) fn tells_off(&self) -> bool {
        self.off.to_tell.swap(false, Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests;
