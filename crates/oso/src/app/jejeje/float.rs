//! `*jejeje*` on the UI thread (ADR 0191, ADR 0193): what `jejeje-test`, `t` and
//! `jejeje-info` start, the buffer float that shows their output as it comes, and the summary
//! in the echo area.
//!
//! Must not depend on: processes or the file system; the thread runs, this only reads the
//! buffer and the configuration, and writes `*jejeje*`.
//!
//! - One `*jejeje*`, in a float centred on the frame, at most 100 columns and 75% wide and 30
//!   rows and 60% high, opened empty so that it follows what comes.
//! - A new test or `je info` stops the one that runs, with its group, and empties the buffer;
//!   output of an older run is dropped.
//! - Output is added at the end only ([`Editor::append_internal_text`]), so a run of MiBs
//!   costs what each chunk adds.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use oso_core::buffer::{BufferId, Mode};
use oso_core::frame::{Bound, FloatPlace, Percent};

use super::super::App;
use super::results::Chunk;
use super::testing::{InfoJob, Stop, TestJob};
use super::{Job, RUN_LIMIT};
use crate::config::{Jejeje, RunCommand, typed_run};

/// `*jejeje*`'s name.
const RESULTS: &str = "*jejeje*";
/// Where its float goes: centred, at most 100 columns and 75%, 30 rows and 60%, as jejeje.el's.
const PLACE: FloatPlace = FloatPlace::Centred {
    columns: Bound {
        max: 100,
        share: Percent::new(75),
        least: 0,
    },
    rows: Bound {
        max: 30,
        share: Percent::new(60),
        least: 0,
    },
};
/// How long oso's exit waits for a run to have ended with its group.
const EXIT_WAIT: Duration = Duration::from_millis(300);

impl App {
    /// Starts a test of `buffer`'s file, with the run command `typed`, if the person typed one.
    pub(in crate::app) fn start_test(&mut self, buffer: BufferId, typed: Option<String>) {
        let Some(shown) = self.editor.buffer(buffer) else {
            return self.editor.message("The buffer tested is gone");
        };
        if let Some(why) = shown.why_withheld() {
            return self
                .editor
                .message(why.says("A buffer that may hold secrets is not given to je"));
        }
        let Some(file) = shown.path().filter(|path| path.is_absolute()) else {
            return self
                .editor
                .message("jejeje-test needs a buffer visiting a file");
        };
        let file = file.to_path_buf();
        let modified = shown.is_modified();
        // With no project, the solution's own directory is left out of `PATH`.
        let project = (shown.project())
            .and_then(|id| self.editor.project(id))
            .map(|project| project.root().to_path_buf())
            .or_else(|| file.parent().map(Path::to_path_buf));
        let jejeje = self.configuration.jejeje().clone();
        let command = match command_for(&jejeje, &file, typed.as_deref()) {
            Ok(command) => command,
            Err(e) => return self.editor.message(e),
        };
        let Some(out_dir) = oso_platform::privacy::cache_home() else {
            return self
                .editor
                .message("No cache directory for the built program: HOME is not set");
        };
        let Some(stop) = self.show_jejeje() else {
            return;
        };
        self.jejeje.last_test = Some((buffer, typed));
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        self.editor
            .message(format!("Testing {}…", crate::git::printable(&name, 200)));
        let job = TestJob {
            run: self.jejeje.runs,
            configured: jejeje.je.clone(),
            project,
            file,
            modified,
            command,
            tle_ms: u32::try_from(jejeje.tle().as_millis()).unwrap_or(u32::MAX),
            out_dir: out_dir.join("oso").join("jejeje"),
            base_limit: RUN_LIMIT,
            stop,
        };
        self.send_jejeje(Job::Test(job));
    }

    /// The last test again, else a test of the buffer beneath the float.
    pub(in crate::app) fn test_again(&mut self) {
        match self.jejeje.last_test.clone() {
            Some((buffer, typed)) => self.start_test(buffer, typed),
            None => {
                let beneath = self.editor.tiled().0.buffer();
                self.start_test(beneath, None);
            }
        }
    }

    /// Starts `je info` in `buffer`'s directory.
    pub(in crate::app) fn start_info(&mut self, buffer: BufferId) {
        let Some(shown) = self.editor.buffer(buffer) else {
            return;
        };
        let project = (shown.project())
            .and_then(|id| self.editor.project(id))
            .map(|project| project.root().to_path_buf());
        let directory = self.editor.default_directory(buffer);
        let project = project.or_else(|| Some(directory.clone()));
        let Some(stop) = self.show_jejeje() else {
            return;
        };
        let job = InfoJob {
            run: self.jejeje.runs,
            configured: self.configuration.jejeje().je.clone(),
            project,
            directory,
            stop,
        };
        self.send_jejeje(Job::Info(job));
    }

    /// Adds what the run `run` wrote next to `*jejeje*`, if it is the one shown.
    pub(in crate::app) fn show_jejeje_output(&mut self, run: u64, chunk: &Chunk) {
        let Some(id) = self.jejeje.results.filter(|_| run == self.jejeje.runs) else {
            return;
        };
        // Each chunk is a turn of its own for the wraps, as a native session's batch is.
        self.editor.refill_wraps();
        self.editor
            .append_internal_text(id, &chunk.text, &chunk.runs);
    }

    /// Says how the run `run` ended, if it is the one shown.
    pub(in crate::app) fn jejeje_ended(&mut self, run: u64, said: String) {
        if run != self.jejeje.runs {
            return;
        }
        self.jejeje.stop = None;
        // The echo area only: what a tool wrote, as a compiler's first error line, stays out of
        // `*Messages*` and the log.
        if !said.is_empty() {
            self.editor.echo(said);
        }
    }

    /// Ends the run under way, with its group, at oso's exit: waits a little for it.
    pub(in crate::app) fn leave_jejeje(&mut self) {
        let mut stops = self.leave_preparing();
        if let Some(stop) = self.jejeje.stop.take() {
            stop.ask();
            stops.push(stop);
        }
        // Asked together, so each waits on what is left of one wait: the thread runs one job
        // at a time, and the others have not begun.
        let until = std::time::Instant::now() + EXIT_WAIT;
        for stop in stops {
            stop.wait(until.saturating_duration_since(std::time::Instant::now()));
        }
    }

    /// Stops the run under way, empties `*jejeje*` and shows it in its float, for a new run;
    /// that run's stop.
    pub(super) fn show_jejeje(&mut self) -> Option<Arc<Stop>> {
        if let Some(old) = self.jejeje.stop.take() {
            old.ask();
        }
        let id = match self
            .jejeje
            .results
            .filter(|&id| self.editor.buffer(id).is_some())
        {
            Some(id) => id,
            None => {
                let id = self.editor.add_internal_buffer(RESULTS, Mode::Jejeje);
                // Its long lines wrap at the float's width, not past its edge (ADR 0193).
                self.editor.set_wraps(id, true);
                id
            }
        };
        self.jejeje.results = Some(id);
        self.jejeje.runs += 1;
        self.editor.set_internal_text(id, "");
        if let Err(why) = self.editor.open_buffer_float(id, PLACE) {
            self.editor.error(format!("Cannot show {RESULTS}: {why}"));
            return None;
        }
        let stop = Arc::new(Stop::default());
        self.jejeje.stop = Some(stop.clone());
        Some(stop)
    }
}

/// The command that tests `file`: its extension's, from `[jejeje.run]` or oso's own, with
/// `typed`, if the person typed one, in place of its `run`. A table's `compile` still runs
/// first.
pub(super) fn command_for(
    jejeje: &Jejeje,
    file: &Path,
    typed: Option<&str>,
) -> Result<RunCommand, String> {
    let extension = (file.extension().and_then(|e| e.to_str()))
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let known = jejeje.run_for(&extension);
    match typed {
        Some(typed) => Ok(RunCommand {
            compile: known.and_then(|known| known.compile),
            run: typed_run(typed)?,
        }),
        None => known.ok_or_else(|| {
            let shown = crate::git::printable(&extension, 16);
            format!(
                "No run command for .{shown} files: [jejeje.run.{shown}] in config.toml gives one"
            )
        }),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::command_for;
    use crate::config::{Jejeje, RunCommand};

    fn words(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    #[test]
    fn the_file_s_extension_chooses_and_a_typed_command_replaces_its_run() {
        let jejeje = Jejeje::default();
        let cpp = command_for(&jejeje, Path::new("/a/Main.CPP"), None).unwrap();
        assert_eq!(cpp.run, words(&["{out}"]));
        let typed = command_for(&jejeje, Path::new("/a/main.cpp"), Some("{out} -v")).unwrap();
        assert_eq!(
            typed,
            RunCommand {
                compile: cpp.compile,
                run: words(&["{out}", "-v"]),
            }
        );
        let typed = command_for(&jejeje, Path::new("/a/main.kt"), Some("kotlin {file}")).unwrap();
        assert_eq!(typed.compile, None);
        let refused = command_for(&jejeje, Path::new("/a/main.kt"), None).unwrap_err();
        assert_eq!(
            refused,
            "No run command for .kt files: [jejeje.run.kt] in config.toml gives one"
        );
        let refused = command_for(&jejeje, Path::new("/a/main.py"), Some("./a.out")).unwrap_err();
        assert!(refused.contains("takes a program first"), "{refused}");
    }
}
