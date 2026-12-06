//! jejeje in the app (ADR 0191): looking for `je`, hiding jejeje's commands and menu while none
//! is found, and carrying out what its commands ask on a thread of its own, `oso-jejeje`.
//!
//! Must not depend on: how a frame is drawn.
//!
//! - `je` is looked for at start, at each look at `config.toml` that brings something new, and
//!   again by each command that runs it, always on the thread: `[jejeje] je` by absolute path,
//!   else `je` on `PATH`, leaving out the current directory and the buffer's project (`je`).
//! - Until a look finds one, `jejeje-*` and the `jejeje` menu are hidden, and `C-c j` unbound.
//! - `jejeje-browse-problem` reads `.je-meta.json` from the buffer's directory up (`meta`) and
//!   opens a judge's `https` page: in a build with the browser, in a new page buffer in the
//!   window that shows a judge's page ([`judge_site`]), else the other window, the selection
//!   staying, as a link `F` follows (ADR 0206); else through
//!   `open_link`. Any other `http(s)` address of plain characters goes to the echo area and the
//!   kill ring, and anything else to the echo area alone, as text.
//! - `jejeje-template` asks `je config template_dir`, makes the directory if it is not there,
//!   and opens the file of the buffer's file name there, else the directory's listing.
//! - `jejeje-submit` takes the buffer's text, reads `.je-meta.json` for the task's address,
//!   and hands the task's AtCoder submit page and the text to the browser (`submit`, and
//!   `browser::submit`, ADR 0227), which fills its form and leaves the submit button to the
//!   person. A build with no browser says so.
//! - `jejeje-version` shows `je -V`'s first line.
//! - `jejeje-prepare` lists the judge's contests with `je contests` for a prompt, else reads
//!   what to prepare as text, and runs `je prepare` in the buffer's directory, its output shown
//!   only if it fails (`preparing`).
//! - The thread runs one job at a time, in order; `je contests` and `je prepare` run on one of
//!   their own, `oso-jejeje-prepare`, so that a test does not wait for the network. What `je`
//!   wrote is shown as text, never run, and reaches no log. A judge's page the system's opener
//!   opens is in its spawn line, as every opened address is: plain characters on one of four
//!   hosts.

mod float;
mod je;
mod meta;
mod plan;
mod prepare;
mod preparing;
mod results;
mod stream;
pub(super) mod submit;
mod submitting;
mod testing;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use oso_core::editor::{JejejeRequest, ListingRequest};

use super::{App, UserEvent, Waker};
use crate::git::printable;

/// How long one run of `je` may take.
pub(super) const RUN_LIMIT: Duration = Duration::from_secs(10);
/// The most characters of an address or a path said in the echo area or put in the kill ring.
const MAX_SAID: usize = 2048;

/// jejeje's state in the app.
#[derive(Default)]
pub(super) struct Jejeje {
    /// The thread's jobs, once one was sent.
    jobs: Option<mpsc::Sender<Job>>,
    /// `oso-jejeje-prepare`'s jobs, once one was sent: `je contests` and `je prepare`, which
    /// take their time over the network, so that no test or look waits for them.
    prepare_jobs: Option<mpsc::Sender<Job>>,
    /// Whether the last look found `je`.
    found: bool,
    /// The number of the last look asked: an older one's answer is dropped.
    looks: u64,
    /// `*jejeje*`, once a test or `je info` showed.
    results: Option<oso_core::buffer::BufferId>,
    /// The number of the run `*jejeje*` shows: an older one's output is dropped.
    runs: u64,
    /// The stop of the test or `je info` that runs, if one does.
    stop: Option<std::sync::Arc<testing::Stop>>,
    /// The last test asked, for `t`: its buffer and the run command typed.
    last_test: Option<(oso_core::buffer::BufferId, Option<String>)>,
    /// `jejeje-prepare`'s fetch, prompt and run (`preparing`).
    preparing: preparing::Preparing,
    /// The number of the last submit asked: an older one's page is dropped.
    submits: u64,
    /// What the last submit asked takes to the page, while the thread reads its task.
    submitting: Option<Submitting>,
}

/// What a submit takes to the page: the buffer's text when it was asked, and the buffer's
/// file's extension. `Debug` prints how long the text is, never what it is.
pub(in crate::app) struct Submitting {
    pub(in crate::app) number: u64,
    pub(in crate::app) code: String,
    pub(in crate::app) extension: Option<String>,
}

impl std::fmt::Debug for Submitting {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Submitting")
            .field("number", &self.number)
            .field("code", &self.code.len())
            .field("extension", &self.extension)
            .finish_non_exhaustive()
    }
}

impl Jejeje {
    /// Whether the last look found `je`.
    pub(super) fn found(&self) -> bool {
        self.found
    }
}

/// What the thread is asked.
enum Job {
    /// Look for `je`.
    Look {
        number: u64,
        configured: Option<PathBuf>,
    },
    /// Carry out a command's request.
    Run(Run),
    /// Build a solution and run `je test` on it.
    Test(testing::TestJob),
    /// Run `je info`.
    Info(testing::InfoJob),
    /// List a judge's contests.
    Contests(prepare::ContestsJob),
    /// Run `je prepare`.
    Prepare(prepare::PrepareJob),
}

/// A command's request, with what the thread needs of its buffer.
struct Run {
    kind: Kind,
    /// `[jejeje] je`.
    configured: Option<PathBuf>,
    /// The buffer's project, left out of `PATH`.
    project: Option<PathBuf>,
    /// The directory the buffer stands in.
    directory: PathBuf,
    /// The name of the buffer's file, if it has one.
    file_name: Option<OsString>,
}

#[derive(Clone, Copy)]
enum Kind {
    BrowseProblem,
    /// The submit page of the task, for the submit of this number.
    Submit(u64),
    Template,
    Version,
}

/// What the thread found.
#[derive(Debug)]
pub enum Done {
    /// The look of this number found `je`, or not.
    Looked { number: u64, found: bool },
    /// To say in the echo area.
    Said(String),
    /// An address not opened: put in the kill ring, and `said`.
    Copied { text: String, said: String },
    /// A judge's page to open in the browser, and the task the directory names when the
    /// contest has none of it, so that its page is the contest's.
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    Browse {
        url: String,
        missing_task: Option<String>,
    },
    /// The submit page of the task, for the submit of this number.
    SubmitPage {
        number: u64,
        page: submit::SubmitPage,
    },
    /// The template's file to visit, else its directory to list, and whether it was made.
    Template {
        file: Option<PathBuf>,
        directory: PathBuf,
        made: bool,
    },
    /// What the run of this number wrote next, for `*jejeje*`.
    Output { run: u64, chunk: results::Chunk },
    /// The run of this number ended, and what the echo area says, if anything.
    Ended { run: u64, said: String },
    /// The fetch of this number listed these contests, or why none.
    Contests {
        number: u64,
        listed: Result<prepare::Listed, String>,
    },
    /// `je prepare` ended: what the echo area says, and on a failure what it wrote, to show.
    Prepared {
        said: String,
        failed: Option<results::Chunk>,
    },
}

impl App {
    /// Asks the thread to look for `je` again, with the `[jejeje]` in force: at start and when
    /// the configuration brought something new (ADR 0191).
    pub(super) fn look_for_je(&mut self) {
        self.list_judges();
        self.jejeje.looks += 1;
        let job = Job::Look {
            number: self.jejeje.looks,
            configured: self.configuration.jejeje().je.clone(),
        };
        self.send_jejeje(job);
    }

    /// Carries out what commands asked of jejeje since the last event.
    pub(super) fn sync_jejeje(&mut self) {
        for request in self.editor.take_jejeje_requests() {
            let (kind, buffer) = match request {
                JejejeRequest::BrowseProblem { buffer } => (Kind::BrowseProblem, buffer),
                JejejeRequest::Template { buffer } => (Kind::Template, buffer),
                JejejeRequest::Version { buffer } => (Kind::Version, buffer),
                JejejeRequest::Test { buffer, command } => {
                    self.start_test(buffer, command);
                    continue;
                }
                JejejeRequest::TestAgain => {
                    self.test_again();
                    continue;
                }
                JejejeRequest::Info { buffer } => {
                    self.start_info(buffer);
                    continue;
                }
                JejejeRequest::Contests { buffer, judge } => {
                    self.fetch_contests(buffer, &judge);
                    continue;
                }
                JejejeRequest::Prepare { buffer, query } => {
                    self.start_prepare(buffer, &query);
                    continue;
                }
                JejejeRequest::SubmitLanguage { language } => {
                    self.submit_language_picked(&language);
                    continue;
                }
                JejejeRequest::Submit { buffer } => match self.take_for_submit(buffer) {
                    Some(number) => (Kind::Submit(number), buffer),
                    None => continue,
                },
            };
            let Some(shown) = self.editor.buffer(buffer) else {
                continue;
            };
            let file_name = (shown.path()).and_then(|path| path.file_name().map(Into::into));
            let project = (shown.project())
                .and_then(|id| self.editor.project(id))
                .map(|project| project.root().to_path_buf());
            let run = Run {
                kind,
                configured: self.configuration.jejeje().je.clone(),
                project,
                directory: self.editor.default_directory(buffer),
                file_name,
            };
            self.send_jejeje(Job::Run(run));
        }
        self.forget_closed_contest_prompt();
    }

    /// Carries out what the thread found.
    pub(super) fn jejeje_done(&mut self, done: Done) {
        match done {
            Done::Looked { number, found } => {
                if number == self.jejeje.looks && found != self.jejeje.found {
                    log::info!("jejeje: je {}", if found { "found" } else { "not found" });
                    self.jejeje.found = found;
                    self.refresh_hidden();
                }
            }
            // The echo area only: what `je` wrote, or an address `.je-meta.json` gave, stays
            // out of `*Messages*` and the log (ADR 0191).
            Done::Said(said) => self.editor.echo(said),
            Done::Copied { text, said } => {
                self.editor.kill_new(&text, false);
                self.editor.echo(said);
            }
            #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
            Done::Browse { url, missing_task } => {
                // As a link `F` follows: the problem beside the solution, which stays
                // selected, but at the right of a lone window wide enough; a site for Brave
                // opens there, and the first page starts CEF.
                if self.open_problem_page(url)
                    && let Some(task) = missing_task
                {
                    self.editor
                        .echo(format!("No task {task} in the contest; opening its page"));
                }
            }
            Done::SubmitPage { number, page } => {
                let wanted =
                    (self.jejeje.submitting.take()).filter(|wanted| wanted.number == number);
                if let Some(wanted) = wanted {
                    self.submit_to(wanted, page);
                }
            }
            Done::Template {
                file,
                directory,
                made,
            } => {
                if made {
                    let shown = printable(&directory.to_string_lossy(), MAX_SAID);
                    // A path `je` gave: the echo area only.
                    self.editor
                        .echo(format!("Made je's template directory {shown}"));
                }
                // Served now, as no command follows to serve them: the next key would.
                match file {
                    Some(file) => {
                        self.editor.request_visit(file, oso_core::load::UNASKED);
                        self.serve_files();
                    }
                    None => {
                        self.editor.request_listing(ListingRequest::Open {
                            directory,
                            point: None,
                        });
                        self.serve_listings();
                    }
                }
            }
            Done::Output { run, chunk } => self.show_jejeje_output(run, &chunk),
            Done::Ended { run, said } => self.jejeje_ended(run, said),
            Done::Contests { number, listed } => self.contests_listed(number, listed),
            Done::Prepared { said, failed } => self.prepared(said, failed),
        }
        self.request_redraw();
    }

    /// Sends `job` to the thread, starting it if it is not there.
    fn send_jejeje(&mut self, job: Job) {
        let preparing = matches!(job, Job::Contests(_) | Job::Prepare(_));
        let (sender, name) = if preparing {
            (&mut self.jejeje.prepare_jobs, "oso-jejeje-prepare")
        } else {
            (&mut self.jejeje.jobs, "oso-jejeje")
        };
        let job = match sender {
            Some(jobs) => match jobs.send(job) {
                Ok(()) => return,
                Err(mpsc::SendError(job)) => job,
            },
            None => job,
        };
        let (jobs, taken) = mpsc::channel();
        let waker = self.waker.clone();
        let started = thread::Builder::new()
            .name(name.into())
            .spawn(move || work(&taken, &waker));
        if let Err(e) = started {
            log::error!("cannot start {name}: {e}");
            return self.editor.message("jejeje could not start its thread");
        }
        let _ = jobs.send(job);
        *sender = Some(jobs);
    }
}

/// The thread: each job in turn, until the app drops its end.
fn work(jobs: &mpsc::Receiver<Job>, waker: &Waker) {
    for job in jobs {
        let mut gone = false;
        let mut send = |done| gone |= !waker.send(UserEvent::Jejeje(done));
        let done = match job {
            Job::Test(job) => {
                testing::test(&job, &mut send);
                if gone {
                    return;
                }
                continue;
            }
            Job::Info(job) => {
                testing::info(&job, &mut send);
                if gone {
                    return;
                }
                continue;
            }
            Job::Contests(job) => {
                prepare::contests(&job, &mut send);
                if gone {
                    return;
                }
                continue;
            }
            Job::Prepare(job) => {
                prepare::prepare(&job, &mut send);
                if gone {
                    return;
                }
                continue;
            }
            Job::Look { number, configured } => Done::Looked {
                number,
                found: je::find(configured.as_deref(), None).is_ok(),
            },
            Job::Run(run) => match run.kind {
                Kind::BrowseProblem => browse_problem(&run),
                Kind::Submit(number) => submit::submit_page(&run, number),
                Kind::Template => template(&run),
                Kind::Version => version(&run),
            },
        };
        if !waker.send(UserEvent::Jejeje(done)) {
            return;
        }
    }
}

/// `je -V`'s first line.
fn version(run: &Run) -> Done {
    let ran = je::find(run.configured.as_deref(), run.project.as_deref())
        .and_then(|je| je::run(&je, &["-V"], run.project.as_deref(), RUN_LIMIT));
    Done::Said(match ran {
        Ok(out) if je::first_line(&out).is_empty() => "je -V said nothing".to_owned(),
        Ok(out) => je::first_line(&out),
        Err(e) => e,
    })
}

/// `je config template_dir`, made if it is not there, and the file of the buffer's name there.
fn template(run: &Run) -> Done {
    let said = je::find(run.configured.as_deref(), run.project.as_deref()).and_then(|je| {
        je::run(
            &je,
            &["config", "template_dir"],
            run.project.as_deref(),
            RUN_LIMIT,
        )
    });
    let directory = match said
        .and_then(|said| je::template_dir(&said, oso_platform::privacy::home().as_deref()))
    {
        Ok(directory) => directory,
        Err(e) => return Done::Said(e),
    };
    let shown = || printable(&directory.to_string_lossy(), MAX_SAID);
    let made = match std::fs::metadata(&directory) {
        Ok(metadata) if metadata.is_dir() => false,
        Ok(_) => return Done::Said(format!("je's template_dir {} is not a directory", shown())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => match make_directory(&directory) {
            Ok(()) => true,
            Err(e) => return Done::Said(format!("Cannot make {}: {e}", shown())),
        },
        Err(e) => return Done::Said(format!("Cannot look at {}: {e}", shown())),
    };
    let file = (run.file_name.as_ref())
        .map(|name| directory.join(name))
        .filter(|file| std::fs::metadata(file).is_ok_and(|metadata| metadata.is_file()));
    Done::Template {
        file,
        directory,
        made,
    }
}

/// Makes `directory` and what is missing above it, for this user alone.
fn make_directory(directory: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(directory)
}

/// A judge's page that `.je-meta.json` names, to open.
#[derive(Debug, PartialEq, Eq)]
struct Judge {
    /// The page, which [`meta::judge_page`] let through.
    url: String,
    /// The task the directory names, written out, when the contest has none of it and the page
    /// is the contest's.
    missing_task: Option<String>,
}

/// The problem's page from `.je-meta.json`, if it is a judge's; else what to say or copy.
fn problem_page(run: &Run) -> Result<Judge, Done> {
    let shown_dir = || printable(&run.directory.to_string_lossy(), MAX_SAID);
    let (_, bytes) = match meta::find(&run.directory) {
        Ok(Some(found)) => found,
        Ok(None) => {
            return Err(Done::Said(format!(
                "No {} in {} or a directory above it",
                meta::META,
                shown_dir()
            )));
        }
        Err(e) => return Err(Done::Said(e)),
    };
    let parsed = meta::parse(&bytes).map_err(Done::Said)?;
    let task = meta::task_id(&run.directory).unwrap_or_default();
    let Some(page) = meta::page(&parsed, &task) else {
        return Err(Done::Said(format!("{} names no page", meta::META)));
    };
    let url = printable(&page.url, MAX_SAID);
    if !meta::judge_page(&page.url) {
        if !meta::copied_address(&page.url) {
            return Err(Done::Said(format!(
                "{} names something that is not an address; not opened: {url}",
                meta::META
            )));
        }
        let said = format!("Not a judge's https page, so not opened; copied {url}");
        return Err(Done::Copied { text: url, said });
    }
    Ok(Judge {
        url: page.url,
        missing_task: (!page.task).then(|| printable(&task, 64)),
    })
}

/// The problem's page from `.je-meta.json`: a judge's goes to oso's browser, on the UI thread;
/// any other address is copied or said.
#[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
fn browse_problem(run: &Run) -> Done {
    match problem_page(run) {
        Ok(Judge { url, missing_task }) => Done::Browse { url, missing_task },
        Err(done) => done,
    }
}

/// The problem's page from `.je-meta.json`: a judge's opens with the system's opener; any
/// other address is copied or said.
#[cfg(not(all(feature = "browser", target_os = "macos", target_arch = "aarch64")))]
fn browse_problem(run: &Run) -> Done {
    match problem_page(run) {
        Ok(Judge { url, missing_task }) => {
            let opened = open(&url, run.project.as_deref());
            Done::Said(match missing_task {
                None => opened,
                Some(task) => format!("No task {task} in the contest; {opened}"),
            })
        }
        Err(done) => done,
    }
}

/// Whether `address`, the address a page shows, is a judge's site: `https://`, one of the four
/// judges' hosts as written, then nothing, a path, a query or a fragment; in a dev build, also
/// at the stand-in origin of `submit`. The browser puts a judge's next page in the window that
/// shows such a page (ADR 0191).
#[cfg_attr(
    not(any(
        test,
        all(feature = "browser", target_os = "macos", target_arch = "aarch64")
    )),
    expect(
        dead_code,
        reason = "only a build with the browser opens a judge's page in a window"
    )
)]
pub(in crate::app) fn judge_site(address: &str) -> bool {
    let ends = |rest: &str| rest.is_empty() || rest.starts_with(['/', '?', '#']);
    let judge = (address.strip_prefix("https://")).is_some_and(|rest| {
        (meta::JUDGES.iter()).any(|judge| rest.strip_prefix(judge).is_some_and(ends))
    });
    judge || (address.strip_prefix(submit::origin().as_str())).is_some_and(ends)
}

/// Opens `url`, a judge's page, with the system's opener; what that came to.
#[cfg(not(all(feature = "browser", target_os = "macos", target_arch = "aarch64")))]
fn open(url: &str, project: Option<&Path>) -> String {
    super::opener::opened(oso_platform::process::open_link(url, project), url)
}

#[cfg(test)]
mod tests;
