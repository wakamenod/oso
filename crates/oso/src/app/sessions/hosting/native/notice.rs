//! What a native session told the person, in its transcript (ADR 0393): the block at its end, put as it comes,
//! quiet once it is seen, and gone as the next turn starts. Its look is `sessions::native::notice`'s.
//!
//! Must not depend on: key presses or how a frame is drawn, or when a notice counts as seen.
//!
//! - It stands after the session's rows, as a request does: a finished turn that folds to one line would hide
//!   a row of its own (ADR 0200).
//! - One nobody has seen stays as another turn starts, as a wake can start one with no person there.

use oso_core::editor::Editor;
use oso_core::window::Screen;

use super::{Native, put_tail};
use crate::app::App;
use crate::app::sessions::hosting::reports::started_by_another;
use crate::sessions::driver::Driver;
use crate::sessions::native::notice::{Notice, block};
use crate::sessions::native::rows::Kind;
use crate::sessions::native::tail::Part;
use crate::sessions::tells::{End, News, Teller, tells_end};
use crate::sessions::worker::SessionKey;

/// A notice, and how many of its session's rows were looked at for the start of another turn.
#[derive(Debug)]
pub(super) struct Shown {
    notice: Notice,
    rows: usize,
}

/// What the title calls the agent of `driver`, as a request's does.
fn agent(driver: Driver) -> &'static str {
    match driver {
        Driver::Claude => "Claude",
        Driver::Opencode => "opencode",
    }
}

/// Puts `native`'s notice as it is now, or none.
fn put(editor: &mut Editor, native: &mut Native) -> bool {
    // Its buffer may be killed, and the session not swept yet.
    if editor.buffer(native.buffer).is_none() {
        return false;
    }
    let rendered = (native.notice.as_ref())
        .map(|shown| block(&shown.notice, agent(native.driver)))
        .unwrap_or_default();
    let mut runs = rendered.runs();
    let covered: usize = runs.iter().map(|(length, _)| length).sum();
    runs.push((rendered.text.len() - covered, None));
    put_tail(editor, native, Part::Notice, rendered.text, runs)
}

/// After rows came: a notice that was seen goes once another turn started. Whether the buffer changed.
pub(super) fn after_rows(editor: &mut Editor, native: &mut Native) -> bool {
    let rows = native.rows.rows();
    let Some(shown) = &mut native.notice else {
        return false;
    };
    let from = shown.rows.min(rows.len());
    let starts = rows[from..].iter().any(|row| {
        matches!(
            row.kind,
            Kind::Prompt(_) | Kind::Peer { .. } | Kind::Wake { .. }
        )
    });
    if !starts {
        return false;
    }
    shown.rows = rows.len();
    if !shown.notice.seen {
        return false;
    }
    native.notice = None;
    put(editor, native)
}

impl App {
    /// Whether the person wrote to native session `key`; `None` if it is no native session.
    pub(in crate::app) fn person_wrote_to(&self, key: SessionKey) -> Option<bool> {
        let native = self.hosting.natives.map.get(&key)?;
        Some(native.rows.person_wrote())
    }

    /// What the rules of `tell_person` need to know of session `key`; `None` if it is gone.
    pub(in crate::app) fn teller(&self, key: SessionKey) -> Option<Teller> {
        let session = self.hosting.table.get(key)?;
        let wrote = self.person_wrote_to(key);
        Some(Teller {
            native: wrote.is_some() && session.driver == Driver::Claude,
            started_by_another: started_by_another(session),
            written_to: wrote == Some(true),
        })
    }

    /// Native session `key`'s process ended, `working` as its stream last said and `asked` if oso or the person ended
    /// it: tells them, if nothing else would.
    pub(super) fn native_ended_short(&mut self, key: SessionKey, working: bool, asked: bool) {
        let (Some(teller), Some(session)) = (self.teller(key), self.hosting.table.get(key)) else {
            return;
        };
        let end = End {
            working,
            asked: asked || self.leaving.is_under_way(),
            archived: session.archived,
        };
        // What the session itself told and nobody has seen stays: the transcript says how it ended.
        if tells_end(end, teller) && self.unseen_notice(key).is_none() {
            self.tell_the_person(key, String::new(), News::Ended, std::time::Instant::now());
        }
    }

    /// Native session `key` told the person `words`, in the place of what it told before.
    pub(in crate::app) fn show_notice(&mut self, key: SessionKey, words: String, news: News) {
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        native.notice = Some(Shown {
            notice: Notice {
                words,
                news,
                seen: false,
            },
            rows: native.rows.rows().len(),
        });
        if put(&mut self.editor, native) {
            self.request_redraw();
        }
    }

    /// Native session `key`'s notice, its words and what it is, if nobody has seen it.
    pub(in crate::app) fn unseen_notice(&self, key: SessionKey) -> Option<(&str, News)> {
        let shown = self.hosting.natives.map.get(&key)?.notice.as_ref()?;
        (!shown.notice.seen).then_some((&shown.notice.words, shown.notice.news))
    }

    /// The person saw native session `key`'s notice.
    pub(in crate::app) fn quiet_notice(&mut self, key: SessionKey) {
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        if let Some(shown) = &mut native.notice {
            shown.notice.seen = true;
            if put(&mut self.editor, native) {
                self.request_redraw();
            }
        }
    }

    /// Whether a window of the frame shows a line of native session `key`'s notice.
    pub(in crate::app) fn notice_in_view(&self, key: SessionKey) -> bool {
        let Some(native) = self.hosting.natives.map.get(&key) else {
            return false;
        };
        let place = native.part_place(Part::Notice);
        // Past the blank line above it.
        let title = place.start + 1..place.end;
        let mut screen = Screen::default();
        (self.editor.windows())
            .filter(|window| window.buffer() == native.buffer)
            .any(|window| {
                let Some(regions) = self.editor.regions(window.id()) else {
                    return false;
                };
                self.editor.screen_of(window.id(), &mut screen);
                (screen.in_view(regions.text.rows).iter())
                    .any(|row| row.block.is_none() && title.contains(&row.start))
            })
    }

    /// Puts each window that shows native session `key`'s conversation at its end, where its notice is.
    pub(in crate::app) fn go_to_notice_of(&mut self, key: SessionKey) {
        let Some(native) = self.hosting.natives.map.get(&key) else {
            return;
        };
        let buffer = native.buffer;
        let windows: Vec<_> = (self.editor.windows())
            .filter(|window| window.buffer() == buffer)
            .map(oso_core::window::Window::id)
            .collect();
        super::permissions::to_end(&mut self.editor, buffer, &windows);
    }
}

#[cfg(test)]
mod tests {
    use oso_core::editor::Editor;

    use super::super::markdown::tests::native;
    use super::*;
    use crate::sessions::native::rows::RowChange;

    fn shown(editor: &Editor, native: &Native) -> String {
        editor.buffer(native.buffer).unwrap().text().to_string()
    }

    fn told(editor: &mut Editor, words: &str) -> Native {
        let buffer = editor.add_native_session_buffer("*claude: s*");
        let mut native = native(buffer);
        let change = native.rows.note("a note");
        super::super::draw(editor, &mut native, [change]);
        native.notice = Some(Shown {
            notice: Notice {
                words: words.to_owned(),
                news: News::Told { failed: false },
                seen: false,
            },
            rows: native.rows.rows().len(),
        });
        assert!(put(editor, &mut native));
        native
    }

    /// `RET` opens an address in a reply alone, which is a row: the block is after the rows, so what it says opens
    /// nothing, whatever it holds (docs/dev/security.md).
    #[test]
    fn no_line_of_the_block_is_a_row_that_opens_an_address() {
        let mut editor = Editor::default();
        let native = told(
            &mut editor,
            "see https://evil.example/login and /etc/passwd:1",
        );
        let text = shown(&editor, &native);
        let place = native.part_place(Part::Notice);
        assert!(text[place.clone()].contains("https://evil.example"));
        let starts = text[place.clone()]
            .match_indices('\n')
            .map(|(at, _)| at + 1);
        for start in std::iter::once(0).chain(starts) {
            assert_eq!(native.placed.row_at(place.start + start), None);
        }
    }

    #[test]
    fn a_seen_notice_goes_with_the_next_turn_and_an_unseen_one_stays() {
        let mut editor = Editor::default();
        let mut native = told(&mut editor, "The dist is ready");
        let prompt = |native: &mut Native, editor: &mut Editor| {
            let change: RowChange = native.rows.past(
                vec![
                    crate::sessions::driver::claude::wire::transcript::Said::Prompt {
                        images: Default::default(),
                        text: "go on".into(),
                        uuid: None,
                    },
                ],
                false,
            )[0];
            super::super::draw(editor, native, [change]);
        };
        prompt(&mut native, &mut editor);
        after_rows(&mut editor, &mut native);
        assert!(shown(&editor, &native).contains("Claude tells you"));
        native.notice.as_mut().unwrap().notice.seen = true;
        put(&mut editor, &mut native);
        assert!(shown(&editor, &native).ends_with("Claude told you\n  The dist is ready\n"));
        prompt(&mut native, &mut editor);
        after_rows(&mut editor, &mut native);
        assert!(!shown(&editor, &native).contains("The dist is ready"));
    }
}
