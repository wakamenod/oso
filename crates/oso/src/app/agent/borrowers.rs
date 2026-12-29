//! Whom the person can lend something of theirs to (ADR 0206, B6c): every agent the channel let
//! in and every session that runs, in one order, and the prompt they choose from. What is lent,
//! a page, is its caller's.
//!
//! Must not depend on: what is lent, or the channel's sockets.
//!
//! - A session whose oso tools are not connected has its row too, with the reason. Choosing it
//!   lends nothing ([`not_connected`] says why): a loan is to a connection only.
//! - Nothing here lets an agent in, connects one or tells one anything.

use std::sync::Arc;

use oso_core::complete::Candidate;
use oso_core::editor::{CompletionStyle, Editor};
use oso_core::window::Window;

use crate::app::App;
use crate::channel::Connection;
use crate::channel::question;
use crate::sessions::hosted::Hosted;
use crate::sessions::worker::SessionKey;

/// One the person can choose to lend to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::app) struct Borrower {
    /// Its name, on one plain line and unlike the others'.
    pub(in crate::app) name: String,
    /// Where it is, and that its tools are not connected if so.
    note: String,
    to: To,
}

/// Who a row is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum To {
    Connected(Connection),
    /// A session that runs and whose oso tools are not connected.
    Session(SessionKey),
}

/// Where a row stands: the nearest to the person first.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Place {
    /// The session the person is at: the frame's tree's selected window shows it.
    At,
    /// Another window shows it.
    Shown,
    /// It is in the space in front.
    SpaceInFront,
    /// It is in another space, or in none.
    Elsewhere(Option<String>),
    /// An agent that is no session of oso's.
    Outside,
}

impl Place {
    /// The order of the groups: every session of another space is of one.
    const fn group(&self) -> u8 {
        match self {
            Self::At => 0,
            Self::Shown => 1,
            Self::SpaceInFront => 2,
            Self::Elsewhere(_) => 3,
            Self::Outside => 4,
        }
    }
}

/// The rows of `found`, each one's name, when it last changed and where it is: by its place, and
/// in one place the one that changed last first.
fn rows(mut found: Vec<(String, u64, Place, To)>) -> Vec<Borrower> {
    found.sort_by_key(|(_, changed, place, _)| (place.group(), std::cmp::Reverse(*changed)));
    let mut rows: Vec<Borrower> = Vec::new();
    for (name, _, place, to) in found {
        let mut name = plain(&name);
        if rows.iter().any(|row| row.name == name) {
            let number = match to {
                To::Connected(connection) => connection.number,
                To::Session(key) => key,
            };
            name = format!("{name} <{number}>");
        }
        let place = match place {
            Place::At | Place::Shown => Some("on the screen".to_owned()),
            Place::SpaceInFront => Some("this space".to_owned()),
            Place::Elsewhere(space) => space.map(|space| format!("space {}", plain(&space))),
            Place::Outside => Some("not one of oso's sessions".to_owned()),
        };
        let unconnected =
            matches!(to, To::Session(_)).then(|| "tools not connected yet".to_owned());
        let note: Vec<String> = unconnected.into_iter().chain(place).collect();
        rows.push(Borrower {
            name,
            note: note.join(" · "),
            to,
        });
    }
    rows
}

/// `text` on one plain line, as every name an agent or a session gave is shown.
fn plain(text: &str) -> String {
    crate::app::browser::names::one_line(text)
}

/// The windows of the frame that show something. A session's composer keeps a window of its own,
/// docked at its transcript, that has no room while the transcript is not on the screen.
fn in_sight(editor: &Editor) -> impl Iterator<Item = &Window> {
    (editor.frame().windows().iter())
        .filter(|(_, regions)| regions.text.rows > 0 && regions.text.columns > 0)
        .filter_map(|(id, _)| editor.window_by_id(*id))
}

/// Why nothing was lent to `name`, a session whose tools are not connected.
pub(in crate::app) fn not_connected(name: &str) -> String {
    format!(
        "Nothing was lent: {name} has not connected its tools yet. Ask it to look at oso's \
         browser pages, then lend again"
    )
}

impl App {
    /// Whom the person can lend to now, the nearest to them first. None while the channel is
    /// off, as no session can connect then.
    pub(in crate::app) fn borrowers(&self) -> Vec<Borrower> {
        if !self.agent_channel_on() {
            return Vec::new();
        }
        let sessions = (self.hosting.table.iter())
            .filter(|session| session.runs() || session.bridge.is_some())
            .map(|session| {
                (
                    question::session(&session.name),
                    session.changed,
                    self.place_of(session),
                    (self.let_in(session)).map_or(To::Session(session.key), To::Connected),
                )
            });
        let outside = (self.agents_named().into_iter())
            .filter(|(_, connection)| self.hosting.table.by_connection(*connection).is_none())
            .map(|(name, connection)| {
                (
                    name,
                    connection.number,
                    Place::Outside,
                    To::Connected(connection),
                )
            });
        rows(sessions.chain(outside).collect())
    }

    /// `session`'s connection, if it holds one that the channel let in.
    fn let_in(&self, session: &Hosted) -> Option<Connection> {
        (session.bridge).filter(|connection| self.agent.connected.contains(connection))
    }

    fn place_of(&self, session: &Hosted) -> Place {
        if self.shown_session() == Some(session.key) {
            return Place::At;
        }
        let shown = in_sight(&self.editor).any(|window| {
            session.buffer == Some(window.buffer())
                || self.native_shown_in(window) == Some(session.key)
        });
        if shown {
            return Place::Shown;
        }
        let space = self.space_of_session(session);
        if space.is_some() && space == self.watch.spaces().current() {
            return Place::SpaceInFront;
        }
        Place::Elsewhere(space.map(|at| self.space_label(at)))
    }

    /// The connection `borrower` holds now, if it holds one: a session may have connected since
    /// its row was made.
    pub(in crate::app) fn borrower_connection(&self, borrower: &Borrower) -> Option<Connection> {
        match borrower.to {
            To::Connected(connection) => Some(connection),
            To::Session(key) => self.hosting.table.get(key).and_then(|s| self.let_in(s)),
        }
    }

    /// Reads which of `borrowers` to lend to: `prompt` is what the person reads, and `answer`
    /// the command that takes the name of the row chosen.
    pub(in crate::app) fn choose_borrower(
        &mut self,
        prompt: &str,
        answer: &'static str,
        borrowers: &[Borrower],
    ) {
        let items: Arc<[Candidate]> = (borrowers.iter())
            .map(|row| Candidate::new(row.name.as_str(), "", row.note.as_str()))
            .collect();
        let style = CompletionStyle {
            given_order: true,
            ..CompletionStyle::default()
        };
        self.dispatcher
            .read_for_host(&mut self.editor, answer, |editor| {
                editor.open_completion_as(prompt, "", items, style)
            });
    }
}

#[cfg(test)]
mod tests {
    use oso_core::buffer::{Buffer, Mode};
    use oso_core::editor::Editor;
    use oso_core::frame::{FrameSize, Way};
    use oso_core::window::DockSlot;

    use super::{Place, To, in_sight, not_connected, rows};
    use crate::channel::Connection;

    fn connected(number: u64) -> To {
        To::Connected(Connection { run: 1, number })
    }

    /// The rows' names and notes, in order.
    fn said(found: Vec<(&str, u64, Place, To)>) -> Vec<(String, String)> {
        let found = (found.into_iter())
            .map(|(name, changed, place, to)| (name.to_owned(), changed, place, to))
            .collect();
        (rows(found).into_iter())
            .map(|row| (row.name, row.note))
            .collect()
    }

    fn row(name: &str, note: &str) -> (String, String) {
        (name.to_owned(), note.to_owned())
    }

    #[test]
    fn the_nearest_to_the_person_comes_first_and_the_reason_is_said() {
        let elsewhere = |space: &str| Place::Elsewhere(Some(space.to_owned()));
        let rows = said(vec![
            ("\"claude\" (pid 812)", 99, Place::Outside, connected(9)),
            ("session docs", 5, elsewhere("docs"), connected(1)),
            ("session apart", 6, Place::Elsewhere(None), connected(2)),
            ("session old", 1, Place::SpaceInFront, To::Session(3)),
            ("session new", 2, Place::SpaceInFront, connected(4)),
            ("session beside", 0, Place::Shown, connected(5)),
            ("session here", 0, Place::At, To::Session(6)),
        ]);
        assert_eq!(
            rows,
            [
                row("session here", "tools not connected yet · on the screen"),
                row("session beside", "on the screen"),
                row("session new", "this space"),
                row("session old", "tools not connected yet · this space"),
                row("session apart", ""),
                row("session docs", "space docs"),
                row("\"claude\" (pid 812)", "not one of oso's sessions"),
            ]
        );
    }

    #[test]
    fn a_name_is_plain_and_unlike_the_others() {
        let rows = said(vec![
            ("session a", 2, Place::Shown, connected(1)),
            ("session a", 1, Place::Shown, To::Session(7)),
            ("a\nb", 0, Place::Outside, connected(3)),
        ]);
        assert_eq!(rows[0].0, "session a");
        assert_eq!(rows[1].0, "session a <7>");
        assert!(!rows[2].0.contains('\n'), "{:?}", rows[2].0);
    }

    #[test]
    fn a_composer_kept_for_a_transcript_not_shown_is_not_on_the_screen() {
        let mut editor = Editor::with_buffer(Buffer::from_text("notes.md", ""));
        editor.set_frame_size(FrameSize {
            rows: 40,
            columns: 120,
        });
        let transcript = editor.add_native_session_buffer("*claude: s*");
        let composer = editor.add_internal_buffer("*compose: s*".to_owned(), Mode::Composer);
        let other = editor.add_native_session_buffer("*claude: t*");
        let beside = editor.split_window(Way::Across, true).unwrap();
        editor.select_window(beside);
        editor.show(transcript);
        editor.set_dock(transcript, DockSlot::Composer, Some(composer));
        let seen = |editor: &Editor, buffer| in_sight(editor).any(|w| w.buffer() == buffer);
        assert!(seen(&editor, transcript) && seen(&editor, composer));
        editor.show(other);
        assert!(seen(&editor, other));
        assert!(!seen(&editor, transcript) && !seen(&editor, composer));
        assert!(
            editor.windows().any(|window| window.buffer() == composer),
            "its window is kept"
        );
    }

    #[test]
    fn a_session_not_connected_is_told_what_to_do() {
        assert_eq!(
            not_connected("session shop"),
            "Nothing was lent: session shop has not connected its tools yet. Ask it to look at \
             oso's browser pages, then lend again"
        );
    }
}
