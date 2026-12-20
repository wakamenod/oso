//! What a page asks the person (ADR 0206, "Browsing", B4e): a JavaScript `alert`, `confirm` or
//! `prompt`, a site's or a proxy's user name and password, and a file to upload, each asked in
//! a prompt of oso's marked as the page's, and answered to the page. `state` decides; this
//! opens the prompts and answers CEF.
//!
//! Must not depend on: how a frame is drawn, or CEF's own types.
//!
//! - A page's question opens only while oso's window has the keyboard, that page is selected
//!   and has it, and no key sequence or composition is under way: ADR 0072's second exception.
//!   Otherwise it waits. The keys of its first moments and a held key's repeats are dropped,
//!   and a keyboard macro's replay never answers it.
//! - A question before a page is left or reloaded (`onbeforeunload`, ADR 0313) is a `y` or `n`
//!   naming the page's host; `n` or `C-g` stays. One that may not be asked, as the page asked
//!   too much this load or has a question waiting, leaves.
//! - A dialog names the site of the frame that asks, and the page's too when they differ. An
//!   authentication says "(not encrypted)" before anything the site wrote when the address
//!   that asks is `http:`. A chooser names no site, as CEF says none.
//! - A question that names a site is asked only where the site shows whole, on its float's chip
//!   or in its words; else it is answered no, and oso says why. A question before a page is left
//!   is asked all the same, `…` in the site's place.
//! - A file is uploaded only once the person said yes to its real path, after `files` checked
//!   it off the UI thread.
//! - A page whose chooser is open, waits or has a path checked is kept from the keyboard until
//!   the chooser ends (`keeps_keys_from`, which `input` asks): by its files, a no, its page's
//!   close, new document or lost renderer, or a prompt that cannot open. A check that takes too
//!   long asks for a path again, so none is kept for good.
//! - A chooser the person ends with no file says so in the echo area.
//! - An answer counts only from the question's own prompt.

pub(super) mod files;
mod label;
mod state;

use oso_browser::{Dialog, PageId};
use oso_core::editor::BrowserRequest;
use oso_core::minibuffer::{Kind as PromptKind, PromptId};

use super::super::App;
use super::Echo;
use super::names::{host_of, one_line};
use super::sites::Label;
use crate::commands::browser::answers::{ANSWER, CONFIRMED, FILE, PASSWORD};
use label::source;
pub(super) use state::Asked;
use state::{Arrival, Question, Questions, Stage, Then};

/// The question open, its prompt and when it opened.
pub(super) struct Open {
    question: Question<PageId>,
    prompt: PromptId,
    at: std::time::Instant,
}

/// The pages' questions, and the one open.
#[derive(Default)]
pub(super) struct PageQuestions {
    state: Questions<PageId>,
    open: Option<Open>,
}

impl PageQuestions {
    /// Whether `page` is kept from the keyboard, as its file chooser has not ended.
    pub(super) fn keeps_keys_from(&self, page: PageId) -> bool {
        let open = self.open.as_ref().map(|open| &open.question);
        self.state.choosing(page, open)
    }
}

/// A prompt opened, if it did, and where its label says a site.
type Opened = (Option<PromptId>, Vec<std::ops::Range<usize>>);

impl App {
    /// What CEF told of a page's question, routed here from the browser's events.
    pub(super) fn page_question_told(&mut self, event: oso_browser::Event) {
        use oso_browser::Event;
        match event {
            Event::Dialog {
                page,
                id,
                origin,
                dialog,
            } => self.page_asked(page, id, Asked::Dialog { dialog, origin }),
            Event::DialogsReset(page) => self.questions_dialogs_reset(page),
            Event::ChooserReset(page) => self.questions_chooser_reset(page),
            Event::Auth {
                page,
                id,
                origin,
                host,
                realm,
                proxy,
            } => {
                let asked = Asked::Auth {
                    origin,
                    host,
                    realm,
                    proxy,
                };
                self.page_asked(page, id, asked);
            }
            Event::FileChooser { page, id, multiple } => {
                self.page_asked(page, id, Asked::Files { multiple });
            }
            _ => {}
        }
    }

    /// A page asked `asked`, `id` the question's.
    pub(super) fn page_asked(&mut self, page: PageId, id: u32, asked: Asked) {
        let questions = &mut self.browser.questions;
        let open = questions.open.as_ref().map(|open| &open.question);
        match questions.state.arrive(page, id, asked.clone(), open) {
            Arrival::Waits => self.sync_questions(),
            // A question before leaving that may not be asked leaves, as the person chose to go:
            // `n` would keep them on a page that asked too much (ADR 0313).
            Arrival::No { .. }
                if matches!(
                    asked,
                    Asked::Dialog {
                        dialog: Dialog::Leave { .. },
                        ..
                    }
                ) =>
            {
                let engine = self.browser.engine.borrow();
                if let Some(cef) = &engine.cef {
                    cef.answer_dialog(id, true, None);
                }
            }
            Arrival::No { say } => {
                self.answer_no(&Question {
                    page,
                    id,
                    asked,
                    stage: Stage::Ask,
                    chosen: Vec::new(),
                });
                if say {
                    self.editor.echo("The page's further questions are refused");
                }
            }
        }
    }

    /// `page`'s main frame shows another address: its counts start again.
    pub(super) fn questions_page_moved(&mut self, page: PageId) {
        self.browser.questions.state.page_moved(page);
    }

    /// `page`'s dialogs no longer stand, as it navigated; CEF gave them back.
    pub(super) fn questions_dialogs_reset(&mut self, page: PageId) {
        let questions = &mut self.browser.questions;
        questions.state.dialogs_reset(page);
        let open_dialog = (questions.open.as_ref()).is_some_and(|open| {
            open.question.page == page && matches!(open.question.asked, Asked::Dialog { .. })
        });
        if open_dialog {
            self.close_open_question();
        }
    }

    /// `page`'s chooser no longer stands, as its document is gone; CEF gave it back.
    fn questions_chooser_reset(&mut self, page: PageId) {
        let questions = &mut self.browser.questions;
        questions.state.chooser_reset(page);
        let open_chooser = (questions.open.as_ref()).is_some_and(|open| {
            open.question.page == page && matches!(open.question.asked, Asked::Files { .. })
        });
        if open_chooser {
            self.close_open_question();
        }
    }

    /// `page` closed: its questions go; CEF gave them back.
    pub(super) fn questions_page_closed(&mut self, page: PageId) {
        self.browser.questions.state.page_closed(page);
        if (self.browser.questions.open.as_ref()).is_some_and(|open| open.question.page == page) {
            self.close_open_question();
        }
    }

    /// Forgets the open question; its prompt, if still open, answers nothing.
    fn close_open_question(&mut self) {
        self.browser.questions.open = None;
        self.dispatcher.set_page_question(None);
    }

    /// After each event: an open question whose prompt closed with no answer is dismissed;
    /// then, if none is open and the person may be asked, the selected page's question opens.
    pub(super) fn sync_questions(&mut self) {
        let closed = (self.browser.questions.open.as_ref())
            .is_some_and(|open| !self.editor.prompts().iter().any(|p| p.id() == open.prompt));
        if closed && let Some(open) = self.browser.questions.open.take() {
            self.dispatcher.set_page_question(None);
            let then = open.question.dismissed();
            self.question_then(then);
        }
        if self.browser.questions.open.is_some() || !self.may_ask_now() {
            return;
        }
        let Some(page) = self.page_in_front() else {
            return;
        };
        if let Some(question) = self.browser.questions.state.take_for(page) {
            self.open_question(question);
        }
    }

    /// Whether a page's question may open now: oso's window has the keyboard, and no prompt,
    /// key sequence or composition is under way, as for the install question.
    fn may_ask_now(&self) -> bool {
        self.terminals.focused
            && self.editor.prompt().is_none()
            && !self.dispatcher.keys_in_progress()
            && self.editor.preedit().is_none()
    }

    /// Opens `question`'s prompt for its stage; if it cannot open, the question waits again, but
    /// a chooser, which keeps its page from the keyboard, goes on as one dismissed.
    fn open_question(&mut self, question: Question<PageId>) {
        let page_host = self.page_host(question.page);
        let (prompt, sites) = match (&question.asked, &question.stage) {
            (Asked::Dialog { dialog, origin }, _) => self.open_dialog(dialog, origin, &page_host),
            (
                Asked::Auth {
                    origin,
                    host,
                    realm,
                    proxy,
                },
                stage,
            ) => {
                let asker = host_of(&format!("https://{host}/")).unwrap_or_else(|| "a host".into());
                let plain = !*proxy
                    && origin
                        .get(..5)
                        .is_some_and(|s| s.eq_ignore_ascii_case("http:"));
                if let Stage::Password { .. } = stage {
                    let label = label::password(&asker, plain);
                    self.read_for_question(PASSWORD, label, PromptKind::Passphrase)
                } else {
                    let label = label::user_name(*proxy, &asker, plain, &one_line(realm));
                    self.read_for_question(ANSWER, label, PromptKind::Text { history: None })
                }
            }
            (Asked::Files { .. }, Stage::Upload { path }) => {
                let path = one_line(&path.to_string_lossy());
                self.confirm_for_question(label::upload(&path, &page_host))
            }
            (Asked::Files { .. }, Stage::Another) => {
                self.confirm_for_question(label::another(&page_host))
            }
            (Asked::Files { .. }, _) => {
                let label = label::choose(&page_host);
                (self.read_file_for_question(label.text), label.sites)
            }
        };
        match prompt {
            Some(prompt) => {
                // The float names the page on a chip, in place of the label's start (ADR 0315).
                let (chip, said) = match &question.asked {
                    Asked::Dialog { origin, .. } => (
                        source(origin, &page_host),
                        label::says(origin, &page_host).text,
                    ),
                    _ => (format!("Page {page_host}"), String::new()),
                };
                self.editor.set_prompt_source(prompt, &chip, &said);
                self.editor.set_prompt_sites(prompt, &sites);
                // A question before leaving is the person's own doing, and a chosen file goes
                // nowhere before the question that names the site: `…` does there.
                let may_hide = matches!(
                    (&question.asked, &question.stage),
                    (
                        Asked::Dialog {
                            dialog: Dialog::Leave { .. },
                            ..
                        },
                        _
                    ) | (Asked::Files { .. }, Stage::Ask)
                );
                if !may_hide && !self.editor.prompt_sites_shown(prompt) {
                    return self.no_room_to_ask(question, prompt, &chip);
                }
                self.browser.questions.state.shown(question.page);
                self.dispatcher.set_page_question(Some(prompt));
                self.browser.questions.open = Some(Open {
                    question,
                    prompt,
                    at: std::time::Instant::now(),
                });
            }
            None if matches!(question.asked, Asked::Files { .. }) => {
                self.question_then(question.dismissed());
            }
            None => self.browser.questions.state.wait_first(question),
        }
        self.request_redraw();
    }

    /// `question`, whose `prompt` just opened, would not show its site whole: the prompt closes,
    /// and the question goes on as one dismissed. `who` asked is said where it surely fits.
    fn no_room_to_ask(&mut self, question: Question<PageId>, prompt: PromptId, who: &str) {
        while self.editor.prompt().is_some_and(|p| p.id() == prompt) {
            self.editor.quit();
        }
        let says = self.browser.questions.state.no_room(&question);
        self.question_then(question.dismissed());
        // After what the question comes to, as why says more than that no file was given.
        if says {
            self.editor.echo(label::no_room(who, self.notice_room()));
        }
    }

    /// Says that `page`'s chooser ended with no file, as the page may show nothing of it; out of
    /// what the channel reads for a page withheld from agents.
    fn say_no_file(&mut self, page: PageId) {
        let withheld = (self.browser.engine.borrow().pages.iter())
            .any(|shown| shown.id == Some(page) && shown.withheld);
        let echo = if withheld {
            Echo::Withheld
        } else {
            Echo::Shown
        };
        let said = label::no_file(&self.page_host(page));
        self.echo_as(echo, self.noticed(&said));
    }

    /// Opens a dialog's prompt, its label starting with what [`label::says`] makes of the frame at
    /// `origin` on the page at `page_host`; a question before leaving names the page's host
    /// alone (ADR 0313). Returns where the label says a site too.
    fn open_dialog(&mut self, dialog: &Dialog, origin: &str, page_host: &str) -> Opened {
        let says = label::says(origin, page_host);
        match dialog {
            Dialog::Leave { reload } => self.confirm_for_question(label::leave(*reload, page_host)),
            Dialog::Confirm { message } => self.confirm_for_question(says.say(&one_line(message))),
            Dialog::Alert { message } => {
                let label = says.say(&one_line(message)).say(" (RET) ");
                self.read_for_question(ANSWER, label, PromptKind::Text { history: None })
            }
            Dialog::Prompt { message, default } => {
                let label = says.say(&one_line(message)).say(" ");
                let kind = PromptKind::Text { history: None };
                let (prompt, sites) = self.read_for_question(ANSWER, label, kind);
                if let Some(prompt) = prompt {
                    // It opens holding the page's default, as a browser's does, so an empty
                    // answer is the page's to have (ADR 0315, step 6).
                    self.editor.fill_prompt(prompt, one_line(default));
                }
                (prompt, sites)
            }
        }
    }

    /// Asks `question`, answered `y` or `n`.
    fn confirm_for_question(&mut self, question: Label) -> Opened {
        let prompt = self.editor.ask(question.text, CONFIRMED).ok();
        (prompt, question.sites)
    }

    /// Opens a prompt of `kind` that says `label`, whose answer runs `command`.
    fn read_for_question(&mut self, command: &str, label: Label, kind: PromptKind) -> Opened {
        let prompt = (self.dispatcher).read_for_host(&mut self.editor, command, |editor| {
            editor.open_prompt(label.text, kind)
        });
        (prompt, label.sites)
    }

    /// Opens a prompt for a file's path, completing as `C-x C-f` does, from the home directory;
    /// `RET` gives what is typed unless the person moved to a row.
    fn read_file_for_question(&mut self, label: String) -> Option<PromptId> {
        let home = self.editor.home().map(std::path::Path::to_path_buf)?;
        (self.dispatcher).read_for_host(&mut self.editor, FILE, |editor| {
            let prompt = editor.open_file_prompt(&label, "", "~/", home)?;
            editor.prefer_typed_input();
            Ok(prompt)
        })
    }

    /// The person answered: only an answer from the open question's own prompt counts.
    pub(super) fn question_answered(&mut self, request: BrowserRequest) {
        let BrowserRequest::PageAnswer { ok, text } = request else {
            return;
        };
        let own = (self.browser.questions.open.as_ref())
            .is_some_and(|open| !self.editor.prompts().iter().any(|p| p.id() == open.prompt));
        let Some(open) = self.browser.questions.open.take().filter(|_| own) else {
            return self.editor.echo("Nothing was asked");
        };
        self.dispatcher.set_page_question(None);
        let question = open.question;
        if !ok {
            return self.question_then(question.dismissed());
        }
        let engine = self.browser.engine.borrow();
        let Some(cef) = &engine.cef else {
            return;
        };
        match (&question.asked, &question.stage) {
            (Asked::Dialog { dialog, .. }, _) => {
                let text =
                    matches!(dialog, Dialog::Prompt { .. }).then(|| text.unwrap_or_default());
                cef.answer_dialog(question.id, true, text.as_deref());
                drop(engine);
                self.browser.questions.state.count(&question);
            }
            (Asked::Auth { .. }, Stage::Password { user }) => {
                cef.answer_auth(question.id, Some((user, &text.unwrap_or_default())));
                drop(engine);
                self.browser.questions.state.count(&question);
            }
            (Asked::Files { .. }, Stage::Ask) => {
                drop(engine);
                let typed = text.unwrap_or_default();
                let due = std::time::Instant::now() + files::CHECK_WAIT;
                let check = self.browser.questions.state.check(question, due);
                files::check_off_thread(&self.waker, check, typed);
            }
            _ => {
                drop(engine);
                let then = question.answered(text);
                self.question_then(then);
            }
        }
        self.request_redraw();
    }

    /// Carries out what a question comes to: its next prompt waits first, or it is answered.
    fn question_then(&mut self, then: Then<PageId>) {
        match then {
            Then::Next(question) => self.browser.questions.state.wait_first(question),
            Then::No(question) => {
                self.answer_no(&question);
                if matches!(question.asked, Asked::Files { .. }) {
                    self.say_no_file(question.page);
                }
                self.browser.questions.state.count(&question);
            }
            Then::Files(question) => {
                let engine = self.browser.engine.borrow();
                if let Some(cef) = &engine.cef {
                    cef.choose_files(question.id, &question.chosen);
                }
            }
        }
        self.request_redraw();
    }

    /// Answers `question` no: a dialog dismissed, an authentication or a chooser cancelled.
    fn answer_no(&self, question: &Question<PageId>) {
        let engine = self.browser.engine.borrow();
        let Some(cef) = &engine.cef else {
            return;
        };
        match question.asked {
            Asked::Dialog { .. } => cef.answer_dialog(question.id, false, None),
            Asked::Auth { .. } => cef.answer_auth(question.id, None),
            Asked::Files { .. } => cef.choose_files(question.id, &[]),
        }
    }

    /// Whether a key, or text, is dropped as a page's question just opened, or as a held
    /// key's repeat while it is open.
    pub(in crate::app) fn page_question_drops(&self, repeat: bool) -> bool {
        let Some(open) = &self.browser.questions.open else {
            return false;
        };
        let shown = self.editor.prompt().is_some_and(|p| p.id() == open.prompt);
        let now = std::time::Instant::now();
        shown && crate::app::browser_update::drops(open.at, now, repeat)
    }

    /// The host of the address `page` shows, in ASCII, or `the page`.
    fn page_host(&self, page: PageId) -> String {
        let engine = self.browser.engine.borrow();
        (engine.pages.iter())
            .find(|shown| shown.id == Some(page))
            .and_then(|shown| host_of(shown.address()))
            .unwrap_or_else(|| "the page".into())
    }
}
