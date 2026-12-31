//! `flutter pub get`, on the UI thread (ADR 0343): one a project root, its output's buffer, shown
//! only when it fails, and its end.
//!
//! Must not depend on: processes or the file system; the daemon's thread finds the package, and
//! `run`'s starts, reads and stops the tool.
//!
//! - What it writes goes to `*flutter pub get: PACKAGE*`, which no agent reads, as `M-&`'s: it may
//!   name a private host. The echo area says only how it ended.
//! - It ends when its project is no longer trusted, with `C-u flutter-pub-get`, and with oso:
//!   `SIGTERM` to its group at once, and `SIGKILL` 5 s later, but for oso's exit, which waits for
//!   nothing.

use std::time::Instant;

use oso_core::buffer::{BufferId, Mode};

use super::daemon::{Job, Place};
use super::near::Near;
use super::run::{self, Ended, Handle, Ran, Start, Times, What};
use crate::app::{App, UserEvent};
use crate::git::{TrustedRoot, printable};

/// The most that run at once.
const MAX_GETS: usize = 4;
/// The most characters said of a directory.
const MAX_SAID: usize = 1000;

#[derive(Default)]
pub(super) struct Gets {
    next: u64,
    gets: Vec<Get>,
}

struct Get {
    number: u64,
    trust: TrustedRoot,
    stage: Stage,
}

enum Stage {
    /// The daemon's thread looks for the package of this buffer.
    Placing {
        job: u64,
        buffer: BufferId,
    },
    Runs(Running),
}

struct Running {
    package: String,
    handle: Handle,
    output: BufferId,
    begun: Instant,
}

/// What the `pub get` of this number did.
#[derive(Debug)]
pub(crate) struct GetEvent {
    number: u64,
    what: Ran,
}

impl App {
    /// `flutter-pub-get` for the package of `buffer`, or with `stop` the end of its project's.
    pub(super) fn flutter_pub_get(&mut self, buffer: BufferId, stop: bool) {
        if stop {
            return self.stop_pub_get(buffer);
        }
        let Some(trust) = self.flutter_project(buffer) else {
            return;
        };
        let gets = &self.flutter.gets.gets;
        if gets.iter().any(|get| get.trust.path() == trust.path()) {
            return (self.editor)
                .echo("flutter pub get still runs here: C-u M-x flutter-pub-get ends it");
        }
        if gets.len() >= MAX_GETS {
            return (self.editor).echo(format!("{MAX_GETS} flutter pub get run already"));
        }
        let near = Near::of(&self.editor, buffer);
        let root = trust.path().to_owned();
        let Some(job) = self.send_flutter(|number| Job::Place { number, root, near }) else {
            return;
        };
        let gets = &mut self.flutter.gets;
        gets.next += 1;
        gets.gets.push(Get {
            number: gets.next,
            trust,
            stage: Stage::Placing { job, buffer },
        });
        self.editor.echo("flutter pub get…");
    }

    fn stop_pub_get(&mut self, buffer: BufferId) {
        let root = self.flutter_root(buffer);
        let gets = &mut self.flutter.gets.gets;
        let at = (gets.iter()).position(|get| Some(get.trust.path()) == root.as_deref());
        let Some(at) = at else {
            return self.editor.echo("No flutter pub get runs here");
        };
        match &gets[at].stage {
            // Its end says so.
            Stage::Runs(running) => running.handle.stop(),
            Stage::Placing { .. } => {
                gets.remove(at);
                self.editor.echo("flutter pub get is not started");
            }
        }
    }

    /// The package of the job `number` is found, or not.
    pub(super) fn pub_get_placed(&mut self, number: u64, place: &Result<Place, String>) {
        let gets = &mut self.flutter.gets.gets;
        let at = (gets.iter())
            .position(|get| matches!(get.stage, Stage::Placing { job, .. } if job == number));
        let Some(at) = at else {
            return;
        };
        let get = gets.remove(at);
        match place {
            Ok(place) => self.start_pub_get(get, place),
            Err(why) => self.editor.message(why.clone()),
        }
    }

    fn start_pub_get(&mut self, get: Get, place: &Place) {
        let Get {
            number,
            trust,
            stage: Stage::Placing { buffer, .. },
        } = get
        else {
            return;
        };
        let directory = trust.path().join(&place.package.path);
        let said = printable(&directory.to_string_lossy(), MAX_SAID);
        let start = Start {
            project: self.flutter_program(buffer, &trust),
            directory,
            what: What::PubGet,
        };
        let waker = self.waker.clone();
        let started = run::start(start, Times::default(), move |what| {
            let event = GetEvent { number, what };
            let _ = waker.send(UserEvent::Flutter(super::Done::Got(event)));
        });
        match started {
            Ok(handle) => {
                let output = self.pub_get_output(&place.name);
                (self.editor).append_shell_output(output, &format!("flutter pub get in {said}\n"));
                self.flutter.gets.gets.push(Get {
                    number,
                    trust,
                    stage: Stage::Runs(Running {
                        package: place.name.clone(),
                        handle,
                        output,
                        begun: Instant::now(),
                    }),
                });
            }
            Err(e) => (self.editor).error(format!("flutter pub get could not start: {e}")),
        }
    }

    /// The buffer for the output of the package `name`, emptied: the one there, unless another
    /// project's still writes in it.
    fn pub_get_output(&mut self, name: &str) -> BufferId {
        let plain = format!("*flutter pub get: {name}*");
        let mut name = plain.clone();
        for n in 2.. {
            let there = self.editor.shell_output_named(&name);
            let written = |id: BufferId| {
                (self.flutter.gets.gets.iter())
                    .any(|get| matches!(&get.stage, Stage::Runs(running) if running.output == id))
            };
            if !there.is_some_and(written) {
                break;
            }
            name = format!("{plain}<{n}>");
        }
        let there = self.editor.shell_output_named(&name);
        let id = there.unwrap_or_else(|| self.editor.add_shell_output_buffer(name));
        self.editor.set_internal_text(id, "");
        id
    }

    /// A `pub get` did something.
    pub(super) fn flutter_got(&mut self, event: GetEvent) {
        let gets = &mut self.flutter.gets.gets;
        let Some(at) = gets.iter().position(|get| get.number == event.number) else {
            return;
        };
        let Stage::Runs(running) = &gets[at].stage else {
            return;
        };
        match event.what {
            Ran::Text(piece) => {
                running.handle.taken();
                (self.editor).append_shell_output(running.output, &piece.text);
            }
            Ran::Ended(ended) => {
                let said = said_at_end(&running.package, &ended, running.begun);
                let output = running.output;
                gets.remove(at);
                (self.editor).append_shell_output(output, &format!("{said}\n"));
                if matches!(ended, Ended::NotStarted(_) | Ended::Failed(_)) {
                    // Never in the selected window; not where no other may show it.
                    let _ = self.editor.display_buffer_beside(output, shows_output);
                }
                self.editor.echo(said);
            }
            Ran::From(_) | Ran::Begun { .. } | Ran::Started | Ran::Reloaded { .. } => {}
        }
        self.request_redraw();
    }

    /// After an event: ends those whose project is no longer trusted.
    pub(super) fn sync_gets(&mut self) {
        let editor = &self.editor;
        self.flutter.gets.gets.retain(|get| {
            if get.trust.revoked() || get.trust.project_trusted(editor) {
                return true;
            }
            get.trust.revoke();
            match &get.stage {
                Stage::Placing { .. } => false,
                Stage::Runs(running) => {
                    running.handle.stop();
                    true
                }
            }
        });
    }

    /// Ends every one at oso's exit, waiting for nothing.
    pub(super) fn leave_gets(&mut self) {
        for get in std::mem::take(&mut self.flutter.gets.gets) {
            if let Stage::Runs(running) = get.stage {
                running.handle.leave();
                running.handle.end(Instant::now());
            }
        }
    }
}

/// Whether the output may go in `window` in place of what it shows: another command's, or help.
fn shows_output(editor: &oso_core::editor::Editor, window: &oso_core::window::Window) -> bool {
    (editor.buffer(window.buffer())).is_some_and(|buffer| {
        matches!(
            buffer.mode(),
            Mode::ShellOutput | Mode::FlutterLog | Mode::Help
        )
    })
}

/// What is said of the one for `package`, begun at `begun`, that ended so: none of its output.
fn said_at_end(package: &str, ended: &Ended, begun: Instant) -> String {
    match ended {
        Ended::NotStarted(why) => format!("{package}: flutter pub get did not start: {why}"),
        Ended::Stopped => format!("{package}: flutter pub get stopped"),
        Ended::Done => {
            let took = begun.elapsed().as_secs_f64();
            format!("{package}: flutter pub get done in {took:.1} s")
        }
        Ended::Failed(how) => format!("{package}: flutter pub get failed ({how})"),
    }
}
