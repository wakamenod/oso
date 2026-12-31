//! What a person is told of a copy's row: why it cannot be recovered, and what a recovery did (ADR 0064).
//!
//! Must not depend on: `editor`, `app`, `dispatch` or winit; it reads a row and gives text.

use crate::emergency::copies::{Row, RowState};

/// Why `row` cannot go in a buffer, if it cannot.
pub(super) fn no_recovery(row: &Row) -> Option<String> {
    let name = &row.name;
    match row.state {
        RowState::Unchanged | RowState::Changed | RowState::Gone => None,
        RowState::NoFile if row.target.is_some() => None,
        RowState::NoFile => Some(format!("No empty buffer named {name} is here to put it in")),
        RowState::NotOpen => Some(format!("Open {} first, with oso PATH", row.shown)),
        RowState::LeadsElsewhere => Some(format!(
            "{} now leads somewhere other than where this copy belongs",
            row.shown
        )),
        RowState::Recovered => Some(format!("{name} already holds this text")),
        RowState::Damaged => Some("This copy has been changed since it was written".to_owned()),
        RowState::Unknown | RowState::LeftBySave => {
            Some("Nothing says where this text belongs".to_owned())
        }
    }
}

/// What a recovery says, which is more where saving does something a person should know.
pub(super) fn recovered_message(row: &Row, comes_back_private: bool) -> String {
    let name = &row.name;
    match row.state {
        _ if comes_back_private => format!(
            "Recovered {name}. Its file is not there, and C-x C-s makes it with mode 0600. C-z undoes this"
        ),
        RowState::Changed => format!(
            "Recovered {name}. The file changed since this copy was made, so C-x C-s replaces what is there now. C-z undoes this"
        ),
        _ => format!("Recovered {name}. C-x C-s saves it, and C-z undoes this"),
    }
}
