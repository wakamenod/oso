//! kotlin-lsp's import of the project (ADR 0359), which runs its build: only when oso asks for it,
//! once for a project by itself and then on the person's command. The server would import at each
//! start and after each saved build file, so it is told to use no build tool, but while an import
//! that oso asked for runs.
//!
//! Must not depend on: the UI, or the disk but through what the gate gave
//! ([`super::super::FirstImport`]).
//!
//! - An import is `intellij/reloadWorkspace` with the entry's own options, answered as it ends. The
//!   same request with the import off follows, which keeps what the server learned.
//! - Between the two a saved build file would run the build once more.
//! - What the server says of an import goes to `*LSP*`; that one failed, to the person too.

use std::path::Path;

use serde_json::{Map, Value, json};

use crate::limits::{DEFINITION_WAIT, IMPORT_WAIT};
use crate::protocol::{self, Outcome};
use crate::uri;

use super::super::{FileChange, Import};
use super::run::Run;
use super::{Asked, Session};

/// The server's own request that reads its settings again and imports with them.
const RELOAD: &str = "intellij/reloadWorkspace";
/// The setting that names a build tool for each folder: `""` is none.
const BUILD_TOOLS: &str = "buildTools";
/// What the person does about an import that did not end well.
const AGAIN: &str = "M-x kotlin-reload-project imports the project again";

/// Where the import that oso asked for is.
#[derive(Debug, Default)]
pub(super) struct Importing {
    /// The gate's: the project was never imported.
    pub(super) first: Option<super::super::FirstImport>,
    /// One runs.
    runs: bool,
    /// Why the one that runs failed, as the server said before it answered.
    failed: Option<String>,
}

/// `options` with the import of the folder at `root_uri` off.
pub(super) fn import_off(options: Option<&Value>, root_uri: &str) -> Value {
    let mut options = match options {
        Some(Value::Object(options)) => options.clone(),
        _ => Map::new(),
    };
    // The server names a folder with a `/` at its end, and was given it without.
    let folder = root_uri.trim_end_matches('/');
    options.insert(
        BUILD_TOOLS.into(),
        json!({folder: "", format!("{folder}/"): ""}),
    );
    Value::Object(options)
}

/// Whether the file at `path` is one a Gradle or Maven build is read from.
fn is_build_file(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    ["pom.xml", "gradle.properties"].contains(&name)
        || [".gradle", ".gradle.kts", ".versions.toml"]
            .iter()
            .any(|end| name.ends_with(end))
}

impl Session {
    /// Whether the server imports only when oso asks.
    pub(super) fn reloads(&self) -> bool {
        self.start.imports_by == Some(Import::Reload)
    }

    /// Imports a project that never was, as `run`'s server is ready: marked first, so that its
    /// build runs unasked once, whatever becomes of it. `Err` says why it stops the server.
    pub(super) fn first_import(&mut self, run: &mut Run) -> Result<(), String> {
        // One stopped before it was ready is told nothing more, and imports at its next start.
        let wanted = self.reloads() && run.stopping.is_none();
        let Some(first) = run.importing.first.take().filter(|_| wanted) else {
            return Ok(());
        };
        match (first.0)() {
            Ok(()) => self.reload(run),
            Err(why) => {
                self.say(format!("the project was not imported: {why}; {AGAIN}"));
                Ok(())
            }
        }
    }

    /// Asks `run`'s server, which is ready, to import the project. `Err` says why it stops the
    /// server.
    pub(super) fn reload(&mut self, run: &mut Run) -> Result<(), String> {
        if run.importing.runs {
            self.say("the project is being imported already".to_owned());
            return Ok(());
        }
        self.reporter.log(format!(
            "asked to import the project (request {})",
            run.next_id
        ));
        run.importing.runs = true;
        run.importing.failed = None;
        run.build_changed = false;
        let options = self.start.options.clone().unwrap_or_else(|| json!({}));
        run.request(
            Asked::Import,
            RELOAD,
            json!({"initializationOptions": options}),
            IMPORT_WAIT,
        )
    }

    /// The import ended with `outcome`, or, with none, was not answered in time: a failure is
    /// said, and the import is off again. `Err` says why it stops the server.
    pub(super) fn imported(
        &mut self,
        run: &mut Run,
        outcome: Option<&Outcome>,
    ) -> Result<(), String> {
        run.importing.runs = false;
        let failed = run.importing.failed.take();
        let why = match outcome {
            Some(Outcome::Result(_)) => failed,
            Some(Outcome::Error { code, message }) => {
                Some(format!("{} ({code})", protocol::shown(message)))
            }
            None => Some(format!(
                "no answer in {} minutes",
                IMPORT_WAIT.as_secs() / 60
            )),
        };
        match why {
            Some(why) => self.say(format!("the import failed: {why}; {AGAIN}")),
            None => self.reporter.log("the import ended".into()),
        }
        let root_uri = uri::from_path(&self.start.root).unwrap_or_default();
        let options = import_off(self.start.options.as_ref(), &root_uri);
        run.request(
            Asked::ImportOff,
            RELOAD,
            json!({"initializationOptions": options}),
            DEFINITION_WAIT,
        )
    }

    /// What the server says of an import as it ends: which folder's failed.
    pub(super) fn import_state(&mut self, run: &mut Run, params: &Value) {
        if !run.importing.runs {
            return;
        }
        let folders = params.get("folders").and_then(Value::as_array);
        let failed = folders
            .into_iter()
            .flatten()
            .find(|folder| folder.get("status").and_then(Value::as_str) == Some("FAILED"));
        run.importing.failed = failed.map(|folder| {
            let why = folder.get("message").and_then(Value::as_str);
            protocol::shown(why.unwrap_or("the server does not say why"))
        });
    }

    /// `run` crashed: said if it took an import with it, which its next run does not repeat.
    pub(super) fn import_cut_off(&mut self, run: &Run) {
        if run.importing.runs {
            self.say(format!("the import did not end; {AGAIN}"));
        }
    }

    /// Of files changed on disk: the UI is told of a build file's, as
    /// [`Session::build_changed`] tells it.
    pub(super) fn build_files_changed(&mut self, run: &mut Run, changes: &[FileChange]) {
        if self.reloads()
            && changes.iter().any(|change| is_build_file(&change.path))
            && !std::mem::replace(&mut run.build_changed, true)
        {
            self.reporter.build_changed();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_import_is_off_beside_the_person_s_options_and_over_their_build_tools() {
        let tools = json!({"file:///w": "", "file:///w/": ""});
        for root in ["file:///w", "file:///w/"] {
            assert_eq!(import_off(None, root), json!({"buildTools": tools}));
        }
        let options = json!({"other": 1, "buildTools": {"file:///w": "maven"}});
        assert_eq!(
            import_off(Some(&options), "file:///w"),
            json!({"other": 1, "buildTools": tools})
        );
    }

    #[test]
    fn a_build_file_is_known_by_its_name() {
        for name in [
            "build.gradle",
            "build.gradle.kts",
            "settings.gradle.kts",
            "gradle.properties",
            "gradle/libs.versions.toml",
            "app/pom.xml",
        ] {
            assert!(is_build_file(&Path::new("/w").join(name)), "{name}");
        }
        for name in [
            "Main.kt",
            "script.kts",
            "my-pom.xml",
            "Cargo.toml",
            "gradle",
        ] {
            assert!(!is_build_file(&Path::new("/w").join(name)), "{name}");
        }
    }
}
