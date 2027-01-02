//! A `{` typed first on its line in C#, whose usual style has it there (ADR 0390).
//!
//! Must not depend on: `command` or `keymap`.

use super::{Budget, blanks_before, margin, reindenting};
use crate::buffer::{EditError, Mode};
use crate::editor::Editor;
use crate::indent::{Answer, Line};
use crate::motion::WalkBudget;
use crate::sexp::{self, Literal, Syntax, Table};

impl Editor {
    /// After a typed `{`: with `electric-indent-mode` on, in C#, gives each cursor's line whose first non-blank is the `{`
    /// just before the cursor the place of a new line that starts with one, under the statement or value it belongs to. So
    /// it is not kept where `RET` put the line, one level in, as the distance of a written line is. In a string or a
    /// comment it stays. The typing command calls it, so the change undoes with the typing.
    pub fn indent_typed_opener(&mut self) -> Result<(), EditError> {
        let (window, buffer) = self.current();
        let Some(rules) =
            reindenting(buffer).filter(|_| self.electric_indent && buffer.mode() == Mode::CSharp)
        else {
            return Ok(());
        };
        let rope = buffer.text();
        let display = buffer.display();
        let syntax = Syntax::new(&display, buffer.highlights(), Table::of(buffer.mode()));
        let mut walk = WalkBudget::for_cursors(window.selections.len());
        let mut openers: Vec<(usize, usize)> = (window.selections.iter())
            .filter_map(|selection| {
                let at = selection.cursor.checked_sub(1)?;
                let row = rope.offset_to_point(at).row;
                let start = margin(buffer.mode(), rope, row);
                let first = rope.byte_at(at) == Some(b'{')
                    && at >= start
                    && blanks_before(rope, at, start) == at - start;
                let mut comment =
                    || sexp::literal_at(&syntax, at, &mut walk) == Some(Literal::Comment);
                (first && !comment()).then_some((row, at))
            })
            .collect();
        openers.dedup();
        // The line as it stands says whether it is in a string, where nothing moves.
        let lines: Vec<Line> = (openers.iter())
            .flat_map(|&(row, at)| [Line::Row(row), Line::New(at)])
            .collect();
        let answers = rules(rope, buffer.indent_settings(), &lines, &mut Budget::new());
        let columns: Vec<(usize, usize)> = (openers.iter().zip(answers.chunks(2)))
            .filter_map(|(&(row, _), answers)| match answers {
                [Answer::Column(_), Answer::Column(column)] => Some((row, *column)),
                _ => None,
            })
            .collect();
        self.set_columns(&columns)
    }
}
