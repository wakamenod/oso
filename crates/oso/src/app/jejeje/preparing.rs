//! `jejeje-prepare` on the UI thread (ADR 0191): the judge read, the fetch of its contests, the
//! prompt that completes over them or reads text when none came, and `je prepare`'s end.
//!
//! Must not depend on: processes or the file system; the thread runs, this only reads the
//! buffer and the configuration, and opens prompts.
//!
//! - The contest prompt opens as its keys would as soon as the judge is read, its rows on their
//!   way, so that what is typed meanwhile goes in it; `RET` waits for them. They fill it once
//!   `je contests` answers; when it fails, the prompt takes any text as what to prepare. Closed
//!   before, it stops the fetch.
//! - A prompt opens late, when the contests are read, only if it could not open at once: only
//!   while the buffer asked over is still the selected window's, no prompt is open and no keys
//!   are in progress. Its answer counts only for that buffer, and one closed without it is
//!   forgotten, as a branch's prompt is (ADR 0127).
//! - A newer fetch drops an older one's answer. One `je prepare` runs at a time.
//! - What `je prepare` wrote shows in `*jejeje*`'s float only when it fails, and not while a
//!   test or `je info` holds the float: the echo area says why then.

use std::path::PathBuf;
use std::sync::Arc;

use oso_core::buffer::BufferId;
use oso_core::complete::Candidate;
use oso_core::minibuffer::PromptId;

use super::super::App;
use super::prepare::{CONTESTS_LIMIT, ContestsJob, Listed, PREPARE_LIMIT, PrepareJob, typed_query};
use super::results::Chunk;
use super::testing::Stop;
use super::{Job, MAX_SAID};
use crate::commands::jejeje::{CONTEST_COMMAND, CONTESTS_LIST, JUDGES, JUDGES_LIST, QUERY_COMMAND};
use crate::git::printable;

/// `jejeje-prepare`'s state on the UI thread.
#[derive(Default)]
pub(super) struct Preparing {
    /// The number of the last fetch asked: an older one's answer is dropped.
    fetches: u64,
    /// The fetch under way: the buffer it was asked over, and its stop.
    fetching: Option<(BufferId, Arc<Stop>)>,
    /// The prompt open for the contest or the text, with the contests it lists.
    prompt: Option<Prompted>,
    /// The `je prepare` that runs, if one does: the buffer it was asked over, and its stop.
    running: Option<(BufferId, Arc<Stop>)>,
}

/// A contest prompt, or a text one with no contests, waiting for its answer.
struct Prompted {
    buffer: BufferId,
    prompt: PromptId,
    contests: Option<Listed>,
    /// The fetch whose rows it waits for, while it does.
    fetch: Option<u64>,
}

impl App {
    /// Where `je prepare` would run for `buffer`: its project, left out of `PATH` (with none, the
    /// directory itself), and the directory it stands in; else why not. Not a buffer that may
    /// hold secrets, whose keys a late prompt could catch, nor a terminal's, whose program's
    /// output (OSC 7) may say where it is (ADR 0141).
    fn prepare_place(&self, buffer: BufferId) -> Result<(Option<PathBuf>, PathBuf), String> {
        let Some(shown) = self.editor.buffer(buffer) else {
            return Err("The buffer prepared from is gone".to_owned());
        };
        if let Some(why) = shown.why_withheld() {
            let secret = "Not prepared from a buffer that may hold secrets";
            return Err(why.says(secret).to_owned());
        }
        if shown.is_terminal() {
            return Err("Not prepared from a terminal: run it from a file or a listing".to_owned());
        }
        let directory = self.editor.default_directory(buffer);
        let project = (shown.project())
            .and_then(|id| self.editor.project(id))
            .map(|project| project.root().to_path_buf())
            .or_else(|| Some(directory.clone()));
        Ok((project, directory))
    }

    /// Whether the person is still where a prepare over `buffer` was asked: its window selected,
    /// no prompt open and no keys in progress, such as digits a listing read as a prefix
    /// argument while the contests were on their way.
    fn still_asking_at(&self, buffer: BufferId) -> bool {
        self.editor.current().0.buffer() == buffer
            && self.editor.prompt().is_none()
            && !self.dispatcher.keys_in_progress()
    }

    /// Gives `jejeje-prepare`'s prompt its four judges: at each look for `je`, the first at start.
    pub(in crate::app) fn list_judges(&mut self) {
        let judges: Arc<[Candidate]> = (JUDGES.iter())
            .map(|judge| Candidate::new(*judge, "", ""))
            .collect();
        self.editor.set_listed(JUDGES_LIST, judges);
    }

    /// Lists `judge`'s contests on the thread, for the prompt opened over `buffer`.
    pub(super) fn fetch_contests(&mut self, buffer: BufferId, judge: &str) {
        let Some(&judge) = JUDGES.iter().find(|known| **known == judge) else {
            let shown = printable(judge, 64);
            return self.editor.message(format!("je knows no judge {shown}"));
        };
        if self.jejeje.preparing.running.is_some() {
            return self.editor.message("je prepare is running: wait for it");
        }
        let project = match self.prepare_place(buffer) {
            Ok((project, _)) => project,
            Err(e) => return self.editor.message(e),
        };
        let preparing = &mut self.jejeje.preparing;
        if let Some((_, old)) = preparing.fetching.take() {
            old.ask();
        }
        preparing.fetches += 1;
        let stop = Arc::new(Stop::default());
        preparing.fetching = Some((buffer, stop.clone()));
        let job = ContestsJob {
            number: preparing.fetches,
            configured: self.configuration.jejeje().je.clone(),
            project,
            judge,
            limit: CONTESTS_LIMIT,
            stop,
        };
        let number = preparing.fetches;
        self.editor.message(format!("Fetching {judge}'s contests…"));
        self.send_jejeje(Job::Contests(job));
        self.open_contests_at_once(buffer, judge, number);
    }

    /// Opens the contest prompt over `buffer` before the fetch `number` of `judge`'s contests
    /// has listed them, so that what is typed meanwhile goes in it.
    fn open_contests_at_once(&mut self, buffer: BufferId, judge: &str, number: u64) {
        if !self.still_asking_at(buffer) {
            return;
        }
        // An older fetch's contests, perhaps another judge's, are not offered.
        self.editor.set_listed(CONTESTS_LIST, Arc::from([]));
        let Some(prompt) = self.open_host_prompt(CONTEST_COMMAND) else {
            return;
        };
        self.editor.await_rows(prompt);
        self.editor
            .prompt_says(format!("Fetching {judge}'s contests…"));
        self.jejeje.preparing.prompt = Some(Prompted {
            buffer,
            prompt,
            contests: None,
            fetch: Some(number),
        });
    }

    /// The thread listed the contests of the fetch `number`, or said why none: their prompt,
    /// else the text one, if the person is still where they asked.
    pub(super) fn contests_listed(&mut self, number: u64, listed: Result<Listed, String>) {
        if number != self.jejeje.preparing.fetches {
            return;
        }
        let Some((buffer, _)) = self.jejeje.preparing.fetching.take() else {
            return;
        };
        let Err(listed) = self.fill_contest_prompt(number, listed) else {
            return;
        };
        let still_at = self.still_asking_at(buffer) && self.prepare_place(buffer).is_ok();
        let (command, contests) = match listed {
            Ok(contests) => {
                if !still_at {
                    return self.editor.message("The contests are read: ask again");
                }
                self.editor
                    .set_listed(CONTESTS_LIST, Arc::clone(&contests.rows));
                (CONTEST_COMMAND, Some(contests))
            }
            Err(why) => {
                // The echo area only: what `je` wrote stays out of `*Messages*` and the log.
                if !still_at {
                    return self.editor.echo(why);
                }
                self.editor.echo(format!("{why}: type what to prepare"));
                (QUERY_COMMAND, None)
            }
        };
        if let Some(prompt) = self.open_host_prompt(command) {
            self.jejeje.preparing.prompt = Some(Prompted {
                buffer,
                prompt,
                contests,
                fetch: None,
            });
        }
    }

    /// Gives the prompt that opened at once for the fetch `number` the contests it listed, or,
    /// when none came, any text as an answer; `listed` back if that prompt is no longer open.
    fn fill_contest_prompt(
        &mut self,
        number: u64,
        listed: Result<Listed, String>,
    ) -> Result<(), Result<Listed, String>> {
        let editor = &self.editor;
        let open = |id: PromptId| editor.prompts().iter().any(|prompt| prompt.id() == id);
        let Some(waiting) = (self.jejeje.preparing.prompt.as_mut())
            .filter(|wait| wait.fetch == Some(number) && open(wait.prompt))
        else {
            return Err(listed);
        };
        waiting.fetch = None;
        let prompt = waiting.prompt;
        let innermost = self.editor.prompt().map(oso_core::minibuffer::Prompt::id);
        match listed {
            Ok(contests) => {
                let rows = Arc::clone(&contests.rows);
                waiting.contests = Some(contests);
                self.editor.set_listed(CONTESTS_LIST, Arc::clone(&rows));
                self.editor.give_rows(prompt, rows, false);
            }
            Err(why) => {
                self.editor.give_rows(prompt, Arc::from([]), true);
                // Not in `*Messages*` or the log: what `je` wrote stays out of them.
                let said = format!("{why}: type what to prepare");
                if innermost == Some(prompt) {
                    self.editor.prompt_says(said);
                } else {
                    self.editor.echo(said);
                }
            }
        }
        self.request_redraw();
        Ok(())
    }

    /// Runs `je prepare` in `buffer`'s directory with the contest `answer` names, if its prompt
    /// listed it, else with `answer` as typed.
    pub(super) fn start_prepare(&mut self, buffer: BufferId, answer: &str) {
        let prompted = (self.jejeje.preparing.prompt.take()).filter(|wait| wait.buffer == buffer);
        let answer = answer.trim();
        let listed = (prompted.as_ref())
            .and_then(|wait| wait.contests.as_ref())
            .and_then(|contests| contests.query(answer));
        let query = match listed {
            Some(query) => query.to_owned(),
            None => match typed_query(answer) {
                Ok(query) => query,
                // The echo area only: it quotes what the person typed.
                Err(e) => return self.editor.echo(e),
            },
        };
        if self.jejeje.preparing.running.is_some() {
            return self.editor.message("je prepare is running: wait for it");
        }
        let (project, directory) = match self.prepare_place(buffer) {
            Ok(place) => place,
            Err(e) => return self.editor.message(e),
        };
        let stop = Arc::new(Stop::default());
        self.jejeje.preparing.running = Some((buffer, stop.clone()));
        // The echo area only: what the person typed, or a contest je named, stays out of
        // `*Messages*` and the log.
        self.editor
            .echo(format!("Preparing {}…", printable(&query, MAX_SAID)));
        let job = PrepareJob {
            configured: self.configuration.jejeje().je.clone(),
            project,
            directory,
            query,
            limit: PREPARE_LIMIT,
            stop,
        };
        self.send_jejeje(Job::Prepare(job));
    }

    /// `je prepare` ended: the echo area says how, and a failure's output shows in the float
    /// unless a test or `je info` holds it, or the person moved on: a float that opens takes
    /// the keys, and its `t` tests.
    pub(super) fn prepared(&mut self, said: String, failed: Option<Chunk>) {
        let asked = self
            .jejeje
            .preparing
            .running
            .take()
            .map(|(buffer, _)| buffer);
        if let Some(shown) = failed
            && asked.is_some_and(|buffer| self.still_asking_at(buffer))
            && self.jejeje.stop.is_none()
            && self.show_jejeje().is_some()
        {
            let run = self.jejeje.runs;
            self.show_jejeje_output(run, &shown);
            // Nothing runs in it: the float's stop is not this run's.
            self.jejeje.stop = None;
        }
        self.editor.echo(said);
    }

    /// After the requests: forgets the contest prompt if it closed without its answer, and
    /// stops the fetch it waited for.
    pub(super) fn forget_closed_contest_prompt(&mut self) {
        let editor = &self.editor;
        let open = |id: PromptId| editor.prompts().iter().any(|prompt| prompt.id() == id);
        let preparing = &mut self.jejeje.preparing;
        let closed = (preparing.prompt).take_if(|wait| !open(wait.prompt));
        if closed.is_some_and(|wait| wait.fetch == Some(preparing.fetches))
            && let Some((_, stop)) = preparing.fetching.take()
        {
            stop.ask();
        }
    }

    /// Ends the fetch and the `je prepare` under way, with their groups, at oso's exit.
    pub(super) fn leave_preparing(&mut self) -> Vec<Arc<Stop>> {
        let preparing = &mut self.jejeje.preparing;
        let fetch = preparing.fetching.take().map(|(_, stop)| stop);
        let running = preparing.running.take().map(|(_, stop)| stop);
        let stops: Vec<_> = fetch.into_iter().chain(running).collect();
        for stop in &stops {
            stop.ask();
        }
        stops
    }
}
