//! What a session thread does with each frame its server sends (ADR 0138, Bounds): the
//! flood count, the JSON's bounds, answers to oso's requests, answers to the server's, and its
//! notifications. An `Err` says why the message stops the server.
//!
//! Must not depend on: the process, or how the pipes' threads read; this reads what they
//! handed over, and gives the reader its room back.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use oso_core::buffer::Buffer;
use serde_json::{Value, json};

use crate::framing::Frame;
use crate::json::{self, JsonError};
use crate::limits::MESSAGE_BYTES_MAX;
use crate::position::Encoding;
use crate::protocol::{self, Incoming, Outcome, Published};
use crate::uri;

use super::super::Diagnosed;
use super::super::diagnosed::Kind;
use super::super::documents::Diagnose;
use super::super::pipes::FRAME_COST;
use super::run::Run;
use super::{Asked, Session};

impl Session {
    /// One frame from the server. `Err` says why it stops the server.
    pub(super) fn frame(&mut self, run: &mut Run, frame: Frame) -> Result<(), String> {
        let now = Instant::now();
        let bytes = match frame {
            Frame::Dropped { len } => {
                run.credit.release(FRAME_COST);
                run.flooded(now, len)?;
                self.reporter.log(format!(
                    "dropped a message of {len} bytes, over {MESSAGE_BYTES_MAX}"
                ));
                return Ok(());
            }
            Frame::Message(bytes) => bytes,
        };
        run.credit.release(FRAME_COST + bytes.len());
        run.flooded(now, bytes.len() as u64)?;
        let value = match json::parse(&bytes) {
            Ok(value) => value,
            Err(JsonError::TooManyValues) => {
                self.reporter.log(format!(
                    "dropped a message of {} bytes with too many values",
                    bytes.len()
                ));
                return Ok(());
            }
            Err(error) => return Err(format!("sent a message that is not JSON ({error})")),
        };
        // Told apart, an error keeps only its code and message (ADR 0192, step 4).
        let retrigger = protocol::retriggered(&value);
        let incoming =
            protocol::classify(value).map_err(|_| "sent a message that is not JSON-RPC")?;
        match incoming {
            Incoming::Answer { id, outcome } => self.answer(run, (id, outcome, retrigger), now)?,
            Incoming::Stray => self.reporter.log("an answer to no request".into()),
            // While a command it ran waits, its edit is the UI's to answer (step 13b).
            Incoming::Request { id, method, params } if method == "workspace/applyEdit" => {
                self.apply_edit_asked(run, id, &params)?;
            }
            Incoming::Request { id, method, params } => {
                let answer = protocol::answer_for(
                    &method,
                    &params,
                    self.start.section.as_deref(),
                    self.start.options.as_ref().unwrap_or(&Value::Null),
                );
                self.reporter.log(match &answer {
                    Ok(_) => format!("asked {method}, answered"),
                    Err((code, _)) => format!("asked {method}, answered with error {code}"),
                });
                run.send(&protocol::answer(&id, answer))?;
                match method.as_str() {
                    // Each document is asked about again (ADR 0192, step 4).
                    "workspace/diagnostic/refresh" => self.pull_all(run, now),
                    "workspace/inlayHint/refresh" => self.reporter.hints_changed(),
                    // Its choices are not offered, but its text may be all that says why the server
                    // does nothing.
                    "window/showMessageRequest" => self.show_message(&params, now),
                    _ => {}
                }
            }
            Incoming::Unanswerable { method } => self
                .reporter
                .log(format!("asked {method} with an id oso cannot answer")),
            Incoming::Notification { method, params } => {
                self.notification(run, &method, &params, now)
            }
        }
        Ok(())
    }

    /// An answer to request `id`; `retrigger` when the server cancelled it and asks for it
    /// again.
    pub(super) fn answer(
        &mut self,
        run: &mut Run,
        (id, outcome, retrigger): (i64, Outcome, bool),
        now: Instant,
    ) -> Result<(), String> {
        let Some((asked, deadline)) = run.pending.remove(&id) else {
            self.reporter
                .log(format!("an answer to no request (id {id})"));
            return Ok(());
        };
        match (asked, outcome) {
            (Asked::Initialize, Outcome::Result(result)) => {
                let encoding = protocol::chosen_encoding(&result)
                    .ok_or("chose a position encoding oso did not offer")?;
                run.send(&protocol::notification("initialized", json!({})))?;
                run.ready = true;
                run.encoding = encoding;
                run.sync = protocol::sync(&result);
                let completing = protocol::completing(&result);
                run.resolves = completing.resolves;
                run.actions.acting = protocol::acting(&result);
                run.renaming = protocol::renaming(&result);
                run.pulls.pulling = protocol::pulling(&result);
                run.formatting = protocol::formatting(&result);
                run.implementing = protocol::implementing(&result);
                run.hinting = protocol::hinting(&result);
                self.reporter.completing(completing);
                self.judge_language(&result);
                self.open_documents(run)?;
                self.send_changed(run)?;
                let name = protocol::server_name(&result)
                    .map(|name| format!(" as {name}"))
                    .unwrap_or_default();
                self.reporter.log(format!(
                    "initialized{name} in {} ms, positions in {}",
                    now.duration_since(run.started).as_millis(),
                    match encoding {
                        Encoding::Utf8 => "UTF-8",
                        Encoding::Utf16 => "UTF-16",
                    }
                ));
                self.reporter.state(run.state());
                self.first_import(run)?;
            }
            (Asked::Initialize, Outcome::Error { code, message }) => {
                return Err(format!("refused initialize: {message} ({code})"));
            }
            (Asked::Shutdown, _) => run.exit(now),
            (Asked::Command(name), outcome) => self.ran_command(id, name, &outcome),
            (Asked::Import, outcome) => self.imported(run, Some(&outcome))?,
            (Asked::ImportOff, outcome) => self.ran_command(id, "turning the import off", &outcome),
            (Asked::Ask(ask), outcome) => self.answered(run, (id, ask), outcome, deadline, now),
            (Asked::Pull(pull), outcome) => {
                let took = (now + crate::limits::PULL_WAIT)
                    .saturating_duration_since(deadline)
                    .as_millis();
                self.pulled(run, (id, pull), outcome, (retrigger, took, now));
            }
        }
        Ok(())
    }

    /// Shows and logs the text of a message or a question of the server's.
    fn show_message(&mut self, params: &Value, now: Instant) {
        if let Some((severity, text)) = protocol::message(params) {
            self.reporter.log(format!("message: {text}"));
            self.reporter.show(severity, text.to_owned(), true, now);
        }
    }

    /// A notification from the server.
    pub(super) fn notification(
        &mut self,
        run: &mut Run,
        method: &str,
        params: &Value,
        now: Instant,
    ) {
        match method {
            "$/progress" => {
                if let Some((token, progress)) = protocol::progress(params) {
                    run.progress(token, progress);
                    self.reporter.state(run.state());
                }
            }
            "window/showMessage" => self.show_message(params, now),
            "window/logMessage" => {
                if let Some((_, text)) = protocol::message(params) {
                    self.reporter.log(format!("log: {text}"));
                }
            }
            "textDocument/publishDiagnostics" => self.published(run, params),
            // jdtls's own. Its text and its commands are not used.
            "language/actionableNotification" => {
                self.reporter.log(format!("told {method}"));
                self.build_changed(run, params);
            }
            // kotlin-lsp's own (ADR 0359): the build's output, and how an import ended.
            "intellij/importLog" => {
                if let Some((_, text)) = protocol::message(params).filter(|(_, t)| !t.is_empty()) {
                    self.reporter.log(format!("import: {text}"));
                }
            }
            "intellij/workspaceImportState" => self.import_state(run, params),
            _ => self.reporter.log(format!("told {method}")),
        }
    }

    /// A diagnostics report (step 6). One for a file outside the project, or whose name may
    /// hold secrets, as a compiler's message can quote the file, is dropped and only counted;
    /// the rest is kept, and goes to the UI: an open document's as its set, any other's as it
    /// is kept (6b), with those the store's bounds let go.
    fn published(&mut self, run: &mut Run, params: &Value) {
        let Some(report) = protocol::published(params, |uri| self.codes_left_out_at(uri)) else {
            self.reporter
                .log("a diagnostics report that does not read".into());
            return;
        };
        let Some(path) = uri::to_path(&report.uri).filter(|path| self.judged(path)) else {
            run.diagnostics_dropped += 1;
            return;
        };
        let open = self.deliver_diagnostics(&path, (&report, Kind::Published), run.encoding);
        self.keep_report(run, (path.clone(), Kind::Published), report);
        if !open {
            self.deliver_file(path, run.encoding);
        }
    }

    /// Keeps `report`, of `kind`, for the file at `path`, and lets go what the bounds then let
    /// go: a file's report for the UI too, a pulled one's result id with it.
    pub(super) fn keep_report(
        &mut self,
        run: &mut Run,
        (path, kind): (PathBuf, Kind),
        report: Published,
    ) {
        // The paths open, gathered once, and only if the bounds are reached.
        let documents = &self.documents;
        let opened = std::cell::OnceCell::new();
        let gone = self.diagnosed.put(kind, path, report, |path| {
            opened.get_or_init(|| documents.paths()).contains(path)
        });
        for (path, kind) in gone {
            match kind {
                Kind::Published => self.forget_file(path),
                Kind::Pulled => {
                    for document in self.documents.ids_at(&path) {
                        run.pulls.set_result_id(document, None);
                    }
                }
            }
        }
    }

    /// Whether a report for the file at `path` is kept: one inside the project, whose name may
    /// not hold secrets, as a compiler's message can quote the file.
    pub(super) fn judged(&self, path: &std::path::Path) -> bool {
        // The root as a URI reads back, so that both are in one form: on Windows, the drive
        // letter upper case and no `\\?\` prefix.
        let root = uri::from_path(&self.start.root).and_then(|root| uri::to_path(&root));
        root.as_ref().is_some_and(|root| path.starts_with(root))
            && !Buffer::name_may_hold_secrets(path)
    }

    /// Hands the UI the report kept for the file at `path`, or an empty one if none is, for a
    /// file no document open with the server holds.
    pub(super) fn deliver_file(&mut self, path: PathBuf, encoding: Encoding) {
        match self.diagnosed.get(&path, Kind::Published) {
            Some(report) => self.reporter.diagnostics(Diagnosed::File {
                path,
                report,
                encoding,
            }),
            None => self.forget_file(path),
        }
    }

    /// Tells the UI to forget the report of the file at `path`, whose diagnostics the store let
    /// go or a document holds now: an empty one, whose encoding counts for nothing.
    pub(super) fn forget_file(&mut self, path: PathBuf) {
        self.reporter.diagnostics(Diagnosed::File {
            path,
            report: Arc::new(Published {
                uri: String::new(),
                version: None,
                diagnostics: Vec::new(),
            }),
            encoding: Encoding::Utf16,
        });
    }

    /// Hands the UI the set `report`, of `kind`, gives the document open at `path`, with that
    /// of the other kind's report kept for it, if one is open, and says whether one is.
    pub(super) fn deliver_diagnostics(
        &mut self,
        path: &std::path::Path,
        (report, kind): (&Published, Kind),
        encoding: Encoding,
    ) -> bool {
        let other = self.diagnosed.get(path, kind.other());
        match self.documents.diagnose(
            path,
            (report, kind),
            other.as_deref(),
            &self.start.name,
            encoding,
        ) {
            Diagnose::For {
                id,
                revision,
                diagnostics,
            } => self.reporter.diagnostics(Diagnosed::Open {
                id,
                revision,
                diagnostics,
            }),
            Diagnose::NotOpen => return false,
            Diagnose::Stale => self.reporter.log(format!(
                "a diagnostics report for version {} is past: a newer one follows",
                report.version.unwrap_or_default()
            )),
        }
        true
    }

    pub(super) fn dropped_diagnostics(&mut self, run: &mut Run) {
        let count = std::mem::take(&mut run.diagnostics_dropped);
        self.reporter.log(format!(
            "dropped {count} diagnostics reports for files outside the project or whose names \
             may hold secrets"
        ));
    }
}
