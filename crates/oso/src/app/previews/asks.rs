//! The question before a project's first drawing (ADR 0360): may oso build it, and for SwiftUI
//! with which scheme.
//!
//! Must not depend on: processes or the file system: `swift` looks for the schemes on a thread.
//!
//! - The person agrees once for each project and run of oso, and nothing of it is kept on disk. In
//!   Swift, once for each folder with an Xcode project.
//! - One scheme with a file is named in a question. Of several the person picks one, which is the
//!   answer to both.
//! - A scheme that turns out to give no app with the preview is forgotten, so that `g` asks for
//!   another.
//! - The look for schemes takes a moment. If the person did something else meanwhile, no question
//!   opens under their keys: `g` asks again.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use oso_core::buffer::{BufferId, Mode};
use oso_core::complete::Candidate;
use oso_core::minibuffer::PromptId;
use oso_core::window::WindowId;

use super::draws::Running;
use super::picture::{As, On};
use super::swift::{self, Offers, Target};
use super::{Done, List, What};
use crate::app::App;
use crate::app::user_event::UserEvent;
use crate::commands::previews::{DRAW_COMMAND, SCHEME_COMMAND, SCHEMES_LIST};
use crate::git::{TrustedRoot, printable};

/// The most characters said of a project's or a scheme's name.
const MAX_NAME: usize = 60;

const NOT_A_SCHEME: &str =
    "Not a scheme's name: it is empty, starts with - or holds a control character";

const NOT_FOR_THE_IPHONE: &str =
    "The scheme does not build for the iPhone's simulator. i shows the Mac's look again.";
const FOR_NEITHER: &str = "The scheme builds neither for the Mac nor for the iPhone's simulator.\n\
                           g asks for another scheme.";

/// What the person agreed to.
struct Agreed {
    trust: TrustedRoot,
    /// What a Swift project is built with; none for Compose.
    target: Option<Arc<Target>>,
}

/// What an open question is about.
enum Question {
    Compose,
    Scheme(Target),
    Schemes(Offers),
}

struct Asked {
    prompt: PromptId,
    trust: TrustedRoot,
    /// The file whose list it was asked for.
    of: BufferId,
    question: Question,
}

/// A look for schemes that is under way.
struct Looks {
    number: u64,
    trust: TrustedRoot,
    of: BufferId,
    at: At,
}

/// Where the person is: the selected window, its buffer, that one's revision and the cursor.
pub(super) type At = (WindowId, BufferId, u64, usize);

/// What the person was asked, and said.
#[derive(Default)]
pub(super) struct Asks {
    agreed: Vec<Agreed>,
    asked: Option<Asked>,
    looks: Option<Looks>,
    next: u64,
    /// The last scheme gave no app with the preview, so the next look asks, whatever it finds.
    asks_again: bool,
}

/// What the look of this number found.
#[derive(Debug)]
pub(super) struct Looked {
    number: u64,
    found: Result<Offers, String>,
}

impl App {
    fn is_swift(&self, list: &List) -> bool {
        (self.editor.buffer(list.of)).is_some_and(|file| file.mode() == Mode::Swift)
    }

    /// Whether the person agreed that previews of `list` are drawn in the project of `trust`.
    pub(super) fn agreed(&self, list: &List, trust: &TrustedRoot) -> bool {
        let target = list.target.as_ref();
        self.is_swift(list) == target.is_some()
            && (self.previews.draws.asks.agreed.iter())
                .any(|one| one.trust.path() == trust.path() && one.target.as_ref() == target)
    }

    /// `preview-open` and `g`: draws the chosen preview, after the question if the project has no
    /// answer yet.
    pub(super) fn draw_or_ask(&mut self) {
        let Some(list) = &self.previews.list else {
            return;
        };
        let trust = match self.drawn_for(list) {
            Ok(trust) => trust,
            Err(why) => return self.editor.echo(why),
        };
        let (of, agreed, swift) = (list.of, self.agreed(list, &trust), self.is_swift(list));
        let draws = &mut self.previews.draws;
        draws.failures = 0;
        draws.edited = None;
        if agreed {
            draws.wanted = Some(Instant::now());
        } else if swift {
            self.look_for_schemes(trust, of);
        } else {
            let question = format!(
                "Draw {}'s previews? oso builds the project and runs its code. The tools may fetch \
                 some hundred MB from Google and the project's repositories",
                name_of(&trust)
            );
            self.ask_to_draw(question, trust, of, Question::Compose);
        }
    }

    fn ask_to_draw(&mut self, text: String, trust: TrustedRoot, of: BufferId, question: Question) {
        match self.editor.ask(text, DRAW_COMMAND) {
            Ok(prompt) => {
                self.previews.draws.asks.asked = Some(Asked {
                    prompt,
                    trust,
                    of,
                    question,
                });
            }
            Err(e) => self.editor.error(format!("Cannot ask: {e}")),
        }
    }

    /// Where the person is, `None` in a prompt.
    pub(super) fn person_at(&self) -> Option<At> {
        let (window, shown) = self.editor.tiled();
        let (buffer, cursor) = (window.buffer(), window.selections.primary().cursor);
        // oso itself writes the list, and puts its cursor on the chosen row.
        let of_the_list = (self.previews.list.as_ref()).is_some_and(|list| list.buffer == buffer);
        let at = match of_the_list {
            true => (window.id(), buffer, 0, 0),
            false => (window.id(), buffer, shown.revision(), cursor),
        };
        self.editor.prompt().is_none().then_some(at)
    }

    /// Looks on a thread for what the Swift file `of` can be built with.
    fn look_for_schemes(&mut self, trust: TrustedRoot, of: BufferId) {
        let file: Option<PathBuf> = (self.editor.buffer(of))
            .and_then(|file| file.path())
            .map(ToOwned::to_owned);
        let (Some(file), Some(at)) = (file, self.person_at()) else {
            return;
        };
        let asks = &mut self.previews.draws.asks;
        let number = asks.next;
        asks.next += 1;
        let (root, waker) = (trust.path().to_owned(), self.waker.clone());
        let look = move || {
            let found = swift::offers(&file, &root);
            let looked = Looked { number, found };
            let _ = waker.send(UserEvent::Preview(Done(What::Looked(looked))));
        };
        match (std::thread::Builder::new().name("oso-preview-look".into())).spawn(look) {
            Ok(_) => {
                asks.looks = Some(Looks {
                    number,
                    trust,
                    of,
                    at,
                });
            }
            Err(e) => (self.editor).error(format!("The schemes were not looked for: {e}")),
        }
    }

    /// A look for schemes ended: draws if the person has agreed, else asks.
    pub(super) fn preview_looked(&mut self, looked: Looked) {
        let asks = &mut self.previews.draws.asks;
        let ours = |looks: &mut Looks| looks.number == looked.number;
        let Some(Looks { trust, of, at, .. }) = asks.looks.take_if(ours) else {
            return;
        };
        self.request_redraw();
        let Some(list) = (self.previews.list.as_mut()).filter(|list| list.of == of) else {
            return;
        };
        let offers = match looked.found {
            Ok(offers) => offers,
            Err(why) => {
                self.editor.echo(format!("Not drawn: {why}"));
                list.why_not = Some(why);
                return self.note_previews(false);
            }
        };
        list.why_not = None;
        let list = &self.previews.list;
        let trusted = (list.as_ref()).is_some_and(|list| self.drawn_for(list).is_ok());
        if !trusted {
            return self.note_previews(false);
        }
        let asks = &mut self.previews.draws.asks;
        let same = |one: &&Agreed| {
            let dir = one.target.as_ref().map(|target| &target.dir);
            one.trust.path() == trust.path() && dir == Some(&offers.first().dir)
        };
        if let Some(target) = asks.agreed.iter().find(same).and_then(|a| a.target.clone()) {
            return self.draw_with(of, target);
        }
        if self.person_at() != Some(at) {
            return self
                .editor
                .echo("Not drawn yet: in the list, g asks for the scheme");
        }
        if offers.sure && !self.previews.draws.asks.asks_again {
            let target = offers.first().clone();
            let question = format!(
                "Draw {}'s previews? oso builds its scheme {} and runs its code. Xcode may fetch \
                 the packages it names",
                name_of(&trust),
                printable(&target.scheme, MAX_NAME)
            );
            return self.ask_to_draw(question, trust, of, Question::Scheme(target));
        }
        let rows: Arc<[Candidate]> = (offers.rows())
            .map(|(row, project)| Candidate::new(row, "", project))
            .collect();
        self.editor.set_listed(SCHEMES_LIST, rows);
        if let Some(prompt) = self.open_host_prompt(SCHEME_COMMAND) {
            self.previews.draws.asks.asked = Some(Asked {
                prompt,
                trust,
                of,
                question: Question::Schemes(offers),
            });
        }
    }

    /// The question's `y`, or the `scheme` that was picked.
    pub(super) fn agree_to_draw(&mut self, scheme: Option<&str>) {
        // Only of its own question, which has closed by now.
        let prompts = self.editor.prompts();
        let answered = |asked: &mut Asked| {
            let picks = matches!(asked.question, Question::Schemes(_));
            picks == scheme.is_some() && !prompts.iter().any(|p| p.id() == asked.prompt)
        };
        let asks = &mut self.previews.draws.asks;
        let Some(asked) = asks.asked.take_if(answered) else {
            return;
        };
        let target = match (asked.question, scheme) {
            (Question::Compose, _) => None,
            (Question::Scheme(target), _) => Some(target),
            (Question::Schemes(offers), scheme) => match offers.named(scheme.unwrap_or_default()) {
                Some(target) => Some(target),
                None => return self.editor.echo(NOT_A_SCHEME),
            },
        };
        let target = target.map(Arc::new);
        asks.asks_again = false;
        asks.agreed.push(Agreed {
            trust: asked.trust,
            target: target.clone(),
        });
        match target {
            Some(target) => self.draw_with(asked.of, target),
            None => self.previews.draws.wanted = Some(Instant::now()),
        }
    }

    /// Draws the list of the file `of`, if it is that one's still, with `target`.
    fn draw_with(&mut self, of: BufferId, target: Arc<Target>) {
        if let Some(list) = (self.previews.list.as_mut()).filter(|list| list.of == of) {
            if self.previews.draws.iphone_only.contains(&target) {
                list.on = On::IPhone;
            }
            list.target = Some(target);
            self.previews.draws.wanted = Some(Instant::now());
        }
    }

    /// The scheme of `running` does not build for what it was to be drawn on. One that is not for the Mac is
    /// drawn on the iPhone by itself (the author, 2026-12-29).
    pub(super) fn not_built_for(&mut self, running: Running) {
        let Some(target) = running.target.clone() else {
            return;
        };
        let is_only = self.previews.draws.iphone_only.contains(&target);
        let (drawn_as, why) = match running.drawn_as.on {
            On::Mac => {
                self.stopped_drawing(&running);
                self.previews.draws.iphone_only.push(Arc::clone(&target));
                let list = self.previews.list.as_mut();
                if let Some(list) = list.filter(|list| list.target.as_ref() == Some(&target)) {
                    list.on = On::IPhone;
                    self.previews.draws.wanted = Some(Instant::now());
                }
                return;
            }
            On::IPhone if is_only => {
                self.forget_scheme(Some(&target));
                self.previews.draws.iphone_only.retain(|of| *of != target);
                if let Some(list) = &mut self.previews.list {
                    list.on = On::Mac;
                }
                (As::MAC, FOR_NEITHER)
            }
            On::IPhone => (running.drawn_as, NOT_FOR_THE_IPHONE),
        };
        self.none_drawn((drawn_as, running.keys), why);
    }

    /// `target`'s scheme gave no app with the preview: `g` asks for another.
    pub(super) fn forget_scheme(&mut self, target: Option<&Arc<Target>>) {
        // The list may be another file's by now.
        if let Some(list) = &mut self.previews.list {
            list.target.take_if(|own| Some(&*own) == target);
        }
        let asks = &mut self.previews.draws.asks;
        asks.asks_again = true;
        asks.agreed
            .retain(|one| one.target.is_none() || one.target.as_ref() != target);
    }
}

impl Asks {
    /// After an event: lets go of a question that closed with no answer, and of what was agreed
    /// for a project that is `gone`: no longer trusted.
    pub(super) fn sync(
        &mut self,
        is_open: impl Fn(PromptId) -> bool,
        gone: impl Fn(&TrustedRoot) -> bool,
    ) {
        self.asked.take_if(|asked| !is_open(asked.prompt));
        self.agreed.retain(|one| !gone(&one.trust));
    }

    /// Lets go of a look for schemes.
    pub(super) fn stop(&mut self) {
        self.looks = None;
    }
}

/// The name of the project of `trust`.
fn name_of(trust: &TrustedRoot) -> String {
    let name = trust.path().file_name().unwrap_or_default();
    printable(&name.to_string_lossy(), MAX_NAME)
}
