//! The floor of a hosted session's log (ADR 0312): the line that wrote the message the turn under
//! way runs on, which the next owner reads the turn from.
//!
//! Must not depend on: the connection, threads or `app`; the reader says each line.
//!
//! - A message written while no turn runs starts one.
//! - One written into a turn (ADR 0303) that ends before it is read starts the next: its line is
//!   the floor then, and no floor set meanwhile passes it. One still unread as that next turn ends
//!   holds the floor back no longer, nor does one an interrupt dropped.

use std::sync::mpsc::Sender;

use oso_session_host::wire::ToHost;

use crate::sessions::driver::event::Event;

/// Has the host keep `floor` and every later line, if there is one.
pub(super) fn set_floor(floor: Option<u64>, pins: &Sender<Vec<u8>>) {
    if let Some(seq) = floor {
        let _ = pins.send(ToHost::Floor(seq).to_bytes());
    }
}

/// The floor, as the lines read so far say it.
#[derive(Debug)]
pub(super) struct Floor {
    between_turns: bool,
    unread: Vec<Unread>,
}

/// A message written into a turn and not read yet.
#[derive(Debug)]
struct Unread {
    id: String,
    seq: u64,
    /// The turn it was written into ended.
    next: bool,
}

impl Default for Floor {
    /// No turn runs before the first message.
    fn default() -> Self {
        Self {
            between_turns: true,
            unread: Vec::new(),
        }
    }
}

impl Floor {
    /// Line `seq` wrote a message, with id `steers` if into a turn. The floor to set, if any.
    pub(super) fn wrote(&mut self, seq: u64, steers: Option<&str>) -> Option<u64> {
        let oldest = self.unread.iter().map(|unread| unread.seq).min();
        if let Some(id) = steers {
            self.unread.push(Unread {
                id: id.to_owned(),
                seq,
                next: false,
            });
        }
        std::mem::take(&mut self.between_turns).then(|| oldest.map_or(seq, |old| old.min(seq)))
    }

    /// The CLI said `event`. The floor to set, if any.
    pub(super) fn said(&mut self, event: &Event) -> Option<u64> {
        let read = match event {
            Event::Ready { ready, .. } => self.read(&ready.took),
            Event::User { message, .. } if message.taken => self.read(message.uuid.as_slice()),
            Event::TurnEnded { turn, .. } => {
                self.read(&turn.took);
                self.between_turns = true;
                self.unread
                    .retain_mut(|unread| !std::mem::replace(&mut unread.next, true));
                None
            }
            event => {
                self.read(event.dropped());
                None
            }
        }?;
        std::mem::take(&mut self.between_turns).then_some(read)
    }

    /// The messages `ids` were read: the oldest one's line, if one was unread.
    fn read(&mut self, ids: &[String]) -> Option<u64> {
        let (read, unread) = (self.unread.drain(..)).partition(|it| ids.contains(&it.id));
        self.unread = unread;
        let read: Vec<Unread> = read;
        read.iter().map(|unread| unread.seq).min()
    }
}

#[cfg(test)]
mod tests {
    use super::Floor;
    use crate::sessions::driver::claude::wire;
    use crate::sessions::driver::event::Event;

    fn replayed(id: &str) -> Event {
        let line = serde_json::json!({
            "type": "user", "uuid": id, "isReplay": true,
            "message": { "role": "user", "content": "x" },
        });
        wire::parse(line.to_string().as_bytes())
    }

    fn ended() -> Event {
        wire::parse(br#"{"type":"result","subtype":"success"}"#)
    }

    #[test]
    fn a_turn_starts_at_the_message_written_between_turns() {
        let mut floor = Floor::default();
        assert_eq!(floor.wrote(3, None), Some(3));
        assert_eq!(floor.wrote(5, None), None, "a turn runs");
        assert_eq!(floor.said(&ended()), None);
        assert_eq!(floor.wrote(9, None), Some(9));
    }

    #[test]
    fn one_read_in_its_turn_moves_nothing() {
        let mut floor = Floor::default();
        assert_eq!(floor.wrote(3, None), Some(3));
        assert_eq!(floor.wrote(5, Some("a")), None);
        assert_eq!(floor.said(&replayed("a")), None);
        assert_eq!(floor.said(&ended()), None);
        assert_eq!(floor.wrote(9, None), Some(9));
    }

    #[test]
    fn one_left_unread_starts_the_next_turn_at_its_own_line() {
        let mut floor = Floor::default();
        floor.wrote(3, None);
        floor.wrote(5, Some("a"));
        floor.wrote(6, Some("b"));
        floor.said(&ended());
        assert_eq!(floor.said(&replayed("a")), Some(5));
        assert_eq!(floor.said(&replayed("b")), None, "the turn runs");
        assert_eq!(floor.wrote(9, Some("c")), None);
    }

    #[test]
    fn one_dropped_unread_holds_nothing_back() {
        let mut floor = Floor::default();
        floor.wrote(3, None);
        floor.wrote(5, Some("a"));
        let line = r#"{"type":"control_response","response":{"subtype":"success","request_id":"oso-1","response":{"still_queued":[],"cancelled":["a"]}}}"#;
        assert_eq!(floor.said(&wire::parse(line.as_bytes())), None);
        floor.said(&ended());
        assert_eq!(floor.wrote(9, None), Some(9));
    }

    #[test]
    fn no_message_written_meanwhile_passes_one_unread_but_for_long() {
        let mut floor = Floor::default();
        floor.wrote(3, None);
        floor.wrote(5, Some("a"));
        floor.said(&ended());
        assert_eq!(floor.wrote(9, None), Some(5));
        floor.said(&ended());
        assert_eq!(floor.wrote(12, None), Some(12));
    }
}
