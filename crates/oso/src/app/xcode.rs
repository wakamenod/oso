//! `swift-bind-xcode` on the UI thread (ADR 0346, step 6): the Xcode project near a file is looked
//! for (`look`), the person chooses it and its scheme, `xcode-build-server` writes its
//! `buildServer.json` (`run`), and Swift's language server starts again.
//!
//! Must not depend on: processes or the file system, which `look` and `run` touch on threads of
//! their own; the window system or the drawing.
//!
//! - One project is bound at a time. `C-g` stops the look and the run, and closes a prompt, which
//!   ends the binding too.
//! - The trust is the project's as the command ran. Taken back, the binding ends.

pub(super) mod look;
mod run;

use std::path::Path;
use std::sync::Arc;

use oso_core::buffer::BufferId;
use oso_core::complete::Candidate;
use oso_core::editor::XcodeRequest;
use oso_core::minibuffer::{Prompt, PromptId};
use oso_platform::process::Executable;

use super::flutter::near::Near;
use super::{App, UserEvent};
use crate::commands::swift::{
    AGAIN_COMMAND, PROJECT_COMMAND, PROJECTS_LIST, SCHEME_COMMAND, SCHEMES_LIST,
};
use crate::git::{TrustedRoot, printable};
use look::{Found, MAX_SAID, Project};
use run::{Ended, Handle, LIMIT, Target};

/// Said when a prompt's command runs with nothing to choose for.
const NOTHING_WAITS: &str = "Bind an Xcode project with M-x swift-bind-xcode";

/// The project being bound, if one is.
#[derive(Default)]
pub(super) struct Xcode {
    /// The number of the last binding, which its threads' answers bring back.
    number: u64,
    binding: Option<Binding>,
}

struct Binding {
    number: u64,
    /// The buffer the command ran in.
    buffer: BufferId,
    trust: TrustedRoot,
    stage: Stage,
}

enum Stage {
    Looking,
    /// The prompt asks which of the projects found.
    Project(PromptId, Executable, Found),
    /// The prompt asks for the scheme: of the target, still empty.
    Scheme(PromptId, Executable, Target),
    /// The question asks whether to write the file again.
    Again(PromptId, Executable, Target),
    Runs(Arc<Handle>, Target),
}

/// What a binding's threads did.
#[derive(Debug)]
pub struct Done {
    number: u64,
    what: What,
}

#[derive(Debug)]
enum What {
    Looked(Result<(Executable, Found), String>),
    Ran {
        program: Executable,
        ended: Ended,
        /// The last lines it wrote.
        lines: Vec<String>,
    },
}

impl App {
    /// Carries out what `swift-bind-xcode`, its prompts and `C-g` asked.
    pub(super) fn xcode_asked(&mut self, request: XcodeRequest) {
        match request {
            XcodeRequest::Bind(buffer) => self.bind_xcode(buffer),
            XcodeRequest::Project(name) => self.take_xcode_project(&name),
            XcodeRequest::Scheme(name) => self.take_xcode_scheme(name),
            XcodeRequest::Again => self.bind_xcode_again(),
            XcodeRequest::Stop => self.stop_binding(),
        }
    }

    fn bind_xcode(&mut self, buffer: BufferId) {
        if let Some(Binding {
            stage: Stage::Runs(..),
            ..
        }) = self.xcode.binding
        {
            return (self.editor).echo("An Xcode project is still being bound: C-g stops it");
        }
        let shown = self.editor.buffer(buffer);
        let Some(project) = shown.and_then(|shown| shown.project()) else {
            return self.editor.message("Not in a project");
        };
        let Some(trust) = TrustedRoot::of(&self.editor, project) else {
            return (self.editor).message(
                "The project is not trusted: xcode-build-server is not started (M-x trust-project)",
            );
        };
        self.xcode.number += 1;
        let number = self.xcode.number;
        let near = Near::of(&self.editor, buffer);
        let root = trust.path().to_owned();
        let started = self.on_xcode_thread(number, move || What::Looked(look_for(&near, &root)));
        if started {
            self.xcode.binding = Some(Binding {
                number,
                buffer,
                trust,
                stage: Stage::Looking,
            });
        }
    }

    /// Runs `work` on a thread, which tells what it did; whether it started.
    fn on_xcode_thread(
        &mut self,
        number: u64,
        work: impl FnOnce() -> What + Send + 'static,
    ) -> bool {
        let waker = self.waker.clone();
        let started = std::thread::Builder::new()
            .name("oso-xcode".into())
            .spawn(move || {
                let what = work();
                let _ = waker.send(UserEvent::Xcode(Done { number, what }));
            });
        if let Err(e) = &started {
            (self.editor).error(format!("No thread to bind an Xcode project: {e}"));
        }
        started.is_ok()
    }

    /// A binding's thread did something.
    pub(super) fn xcode_done(&mut self, done: Done) {
        let ours = |binding: &mut Binding| binding.number == done.number;
        // One stopped, or taken over by a newer, is not waited for.
        let Some(binding) = self.xcode.binding.take_if(ours) else {
            return;
        };
        match done.what {
            What::Looked(Ok((program, found))) => {
                self.choose_xcode_project(binding, program, found)
            }
            What::Looked(Err(why)) => self.editor.message(why),
            What::Ran {
                program,
                ended,
                lines,
            } => self.xcode_ran(binding, program, ended, &lines),
        }
        self.request_redraw();
    }

    /// The only project found is taken, and one of several asked for.
    fn choose_xcode_project(&mut self, binding: Binding, program: Executable, mut found: Found) {
        if found.projects.len() == 1 {
            let project = found.projects.remove(0);
            return self.choose_xcode_scheme(binding, program, found, project);
        }
        let rows = rows(found.projects.iter().map(|project| project.name.as_str()));
        self.editor.set_listed(PROJECTS_LIST, rows);
        if let Some(prompt) = self.open_host_prompt(PROJECT_COMMAND) {
            self.xcode.binding = Some(Binding {
                stage: Stage::Project(prompt, program, found),
                ..binding
            });
        }
    }

    fn take_xcode_project(&mut self, name: &str) {
        let waits = |binding: &mut Binding| matches!(binding.stage, Stage::Project(..));
        let Some(mut binding) = self.xcode.binding.take_if(waits) else {
            return self.editor.message(NOTHING_WAITS);
        };
        let stage = std::mem::replace(&mut binding.stage, Stage::Looking);
        let Stage::Project(_, program, mut found) = stage else {
            return;
        };
        let at = (found.projects.iter()).position(|project| project.name == name);
        match at {
            Some(at) => {
                let project = found.projects.remove(at);
                self.choose_xcode_scheme(binding, program, found, project);
            }
            None => self.editor.message(NOTHING_WAITS),
        }
    }

    fn choose_xcode_scheme(
        &mut self,
        binding: Binding,
        program: Executable,
        found: Found,
        project: Project,
    ) {
        if let Err(why) = look::check(&project.name) {
            return self.editor.message(why);
        }
        let rows = rows(project.schemes.iter().map(String::as_str));
        self.editor.set_listed(SCHEMES_LIST, Arc::clone(&rows));
        let Some(prompt) = self.open_host_prompt(SCHEME_COMMAND) else {
            return;
        };
        // A scheme with no file can be typed.
        self.editor.give_rows(prompt, rows, true);
        let target = Target {
            dir: found.dir,
            project,
            scheme: String::new(),
        };
        self.xcode.binding = Some(Binding {
            stage: Stage::Scheme(prompt, program, target),
            ..binding
        });
    }

    fn take_xcode_scheme(&mut self, scheme: String) {
        let waits = |binding: &mut Binding| matches!(binding.stage, Stage::Scheme(..));
        let Some(mut binding) = self.xcode.binding.take_if(waits) else {
            return self.editor.message(NOTHING_WAITS);
        };
        if let Err(why) = look::check(&scheme) {
            return self.editor.message(why);
        }
        let stage = std::mem::replace(&mut binding.stage, Stage::Looking);
        if let Stage::Scheme(_, program, target) = stage {
            self.run_xcode(binding, program, Target { scheme, ..target }, false);
        }
    }

    /// The question's `y`: writes the file again.
    fn bind_xcode_again(&mut self) {
        // Only the `y` of its own question, which has closed by now.
        let prompts = self.editor.prompts();
        let answered = |binding: &mut Binding| matches!(binding.stage, Stage::Again(question, ..) if !is_open(prompts, question));
        let Some(mut binding) = self.xcode.binding.take_if(answered) else {
            return;
        };
        let stage = std::mem::replace(&mut binding.stage, Stage::Looking);
        if let Stage::Again(_, program, target) = stage {
            self.run_xcode(binding, program, target, true);
        }
    }

    fn run_xcode(&mut self, binding: Binding, program: Executable, target: Target, again: bool) {
        let handle = Arc::new(Handle::default());
        let (trust, theirs, wanted) = (binding.trust.clone(), Arc::clone(&handle), target.clone());
        let started = self.on_xcode_thread(binding.number, move || {
            let (ended, lines) = run::run(&program, &wanted, &trust, (again, LIMIT), &theirs);
            What::Ran {
                program,
                ended,
                lines,
            }
        });
        if started {
            self.editor
                .echo(format!("Binding {}… C-g stops it", said_of(&target)));
            self.xcode.binding = Some(Binding {
                stage: Stage::Runs(handle, target),
                ..binding
            });
        }
    }

    fn xcode_ran(&mut self, binding: Binding, program: Executable, ended: Ended, lines: &[String]) {
        let Stage::Runs(_, target) = &binding.stage else {
            return;
        };
        if ended == Ended::There {
            let question = "buildServer.json is there already. Write it again?";
            match self.editor.ask(question, AGAIN_COMMAND) {
                Ok(prompt) => {
                    let stage = Stage::Again(prompt, program, target.clone());
                    self.xcode.binding = Some(Binding { stage, ..binding });
                }
                Err(e) => self.editor.error(format!("Cannot ask: {e}")),
            }
            return;
        }
        let project = printable(&target.project.name, MAX_SAID);
        self.editor.server_log(
            &format!("xcode-build-server {project}"),
            lines.iter().map(String::as_str),
            oso_lsp::limits::LOG_BYTES_MAX,
        );
        let said = said_at_end(&said_of(target), &ended);
        if ended == Ended::Bound {
            self.restart_xcode_server(binding.buffer, binding.trust.path());
        }
        self.editor.message(said);
    }

    /// `C-g`: a run says once it has ended.
    fn stop_binding(&mut self) {
        match &self.xcode.binding {
            Some(Binding {
                stage: Stage::Runs(handle, _),
                ..
            }) => handle.stop(),
            Some(_) => self.xcode.binding = None,
            None => {}
        }
    }

    /// After an event: ends the binding whose project is no longer trusted or whose prompt closed
    /// with no answer, and says whether `C-g` has one to stop.
    pub(super) fn sync_xcode(&mut self) {
        if let Some(binding) = &self.xcode.binding {
            let prompts = self.editor.prompts();
            let trusted = binding.trust.project_trusted(&self.editor);
            if !trusted {
                binding.trust.revoke();
            }
            let goes_on = match &binding.stage {
                Stage::Looking => trusted,
                // It stops by its trust, and says so.
                Stage::Runs(..) => true,
                Stage::Project(prompt, ..)
                | Stage::Scheme(prompt, ..)
                | Stage::Again(prompt, ..) => trusted && is_open(prompts, *prompt),
            };
            if !goes_on {
                self.xcode.binding = None;
            }
        }
        let waits = (self.xcode.binding.as_ref())
            .is_some_and(|binding| matches!(binding.stage, Stage::Looking | Stage::Runs(..)));
        self.dispatcher.set_binding_waits(waits);
    }

    /// Ends the run at oso's exit, waiting for nothing.
    pub(super) fn leave_xcode(&mut self) {
        if let Some(binding) = self.xcode.binding.take()
            && let Stage::Runs(handle, _) = binding.stage
        {
            handle.end();
        }
    }
}

/// The program, then the project near the buffer.
fn look_for(near: &Near, root: &Path) -> Result<(Executable, Found), String> {
    let program = run::find(root)?;
    let found = look::look(&near.directory(root), root)?;
    Ok((program, found))
}

fn is_open(prompts: &[Prompt], id: PromptId) -> bool {
    prompts.iter().any(|prompt| prompt.id() == id)
}

fn rows<'a>(names: impl Iterator<Item = &'a str>) -> Arc<[Candidate]> {
    names.map(|name| Candidate::new(name, "", "")).collect()
}

/// `target` as a person reads it.
fn said_of(target: &Target) -> String {
    format!(
        "{} ({})",
        printable(&target.project.name, MAX_SAID),
        printable(&target.scheme, MAX_SAID)
    )
}

/// What is said of the binding of `target` that ended so.
fn said_at_end(target: &str, ended: &Ended) -> String {
    match ended {
        Ended::Bound => format!(
            "{target} is bound. Its buildServer.json holds this computer's paths: you may want git to ignore it"
        ),
        Ended::There => format!("{target}: buildServer.json is there already"),
        Ended::NotStarted(why) => format!("{target} is not bound: {why}"),
        Ended::Stopped => format!("{target} is not bound: stopped"),
        Ended::TimedOut => {
            format!(
                "{target} is not bound: xcode-build-server took over 2 minutes (*LSP* has what it said)"
            )
        }
        Ended::Failed(how) => format!(
            "{target} is not bound: xcode-build-server failed, {how} (*LSP* has what it said)"
        ),
    }
}
