//! What a native session's keys find at point (ADR 0165, ADR 0130's design): the call of an
//! open row of several that a line is in, where `n`/`p` and `]`/`[` go, a folded turn's line
//! among those (ADR 0200), the Markdown `w` copies, and the whole result `RET` shows in
//! `*result: NAME*`.
//!
//! Must not depend on: the editor or the UI; the host says which row point is in, with
//! `Placed`.

use std::fmt::Write as _;
use std::ops::Range;
use std::path::Path;

use super::placed::Placed;
use super::render::{one_line, target};
use super::rows::{Kind, Row, Tool};
use crate::sessions::driver::event::MAX_TEXT;

/// What a move goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wanted {
    /// A message of the person's, the brief an agent started the session with, or a message from
    /// another session (ADR 0200).
    Prompt,
    /// A row of tool calls.
    Tools,
}

impl Wanted {
    fn is(self, row: &Row) -> bool {
        match self {
            Self::Prompt => matches!(
                row.kind,
                Kind::Prompt(_) | Kind::Brief { .. } | Kind::Peer { .. } | Kind::Wake { .. }
            ),
            Self::Tools => matches!(row.kind, Kind::Tools(_)),
        }
    }
}

/// Where row `row`'s first line that shows something starts: past its gap.
pub fn first_line(rows: &[Row], placed: &Placed, row: usize) -> usize {
    placed.start(row) + usize::from(rows.get(row).is_some_and(|row| row.gap))
}

/// Where point goes `count` stops of `wanted` on from byte `offset`, back if negative: a row's
/// first line, and for `]`/`[` a folded turn's line (ADR 0200), which `worked` says the start of
/// by the row it ends. `None` if there are not so many. Backwards, the start of a row of `wanted`
/// that point is inside, past its first line, counts first, as `p` goes to the start of the
/// message point is in; the blank line before a row is before it. O(the rows walked).
pub fn step(
    rows: &[Row],
    placed: &Placed,
    (offset, count): (usize, isize),
    wanted: Wanted,
    worked: impl Fn(usize) -> Option<usize>,
) -> Option<usize> {
    let left = count.unsigned_abs().max(1);
    let stops = |row: usize| {
        let shown = &rows[row];
        let first = (!shown.hidden && wanted.is(shown)).then(|| first_line(rows, placed, row));
        let folded = shown.worked.as_ref().is_some_and(|turn| turn.folded());
        let line = (wanted == Wanted::Tools && folded)
            .then(|| worked(row))
            .flatten();
        first.into_iter().chain(line)
    };
    let here = placed.row_at(offset).unwrap_or(rows.len()).min(rows.len());
    if count >= 0 {
        let mut found = (here..rows.len())
            .flat_map(stops)
            .filter(|stop| *stop > offset);
        return found.nth(left - 1);
    }
    let before = (here + 1).min(rows.len());
    let mut found = (0..before)
        .rev()
        .flat_map(|row| stops(row).rev())
        .filter(|stop| *stop < offset);
    found.nth(left - 1)
}

/// The call of an open row of several whose lines hold byte `within` of the row, `calls` being
/// where [`Rendered::calls`](super::render::Rendered::calls) put each; `None` on the row's own line.
pub fn slot(calls: &[(usize, Range<usize>)], within: usize) -> Option<usize> {
    calls
        .iter()
        .find(|(_, range)| range.contains(&within))
        .map(|(slot, _)| *slot)
}

/// The call `RET` shows of `row`: the one at `slot`, or the row's only one.
pub fn call(row: &Row, slot: Option<usize>) -> Option<&Tool> {
    let Kind::Tools(tools) = &row.kind else {
        return None;
    };
    match (tools.as_slice(), slot) {
        ([tool], _) => Some(tool),
        (_, Some(slot)) => tools.get(slot),
        _ => None,
    }
}

/// What `w` copies of `row`: a reply's text, as it came.
pub fn markdown(row: &Row) -> Option<&str> {
    match &row.kind {
        Kind::Reply { text, .. } if !text.is_empty() => Some(text),
        _ => None,
    }
}

/// What `*result: NAME*` shows of `tool`: its line, then its whole result or change, as it
/// came. `None` while it has none.
pub fn whole(tool: &Tool, directory: &Path) -> Option<String> {
    let result = tool.result.as_ref()?;
    let mut out = one_line(&tool.name);
    let target = target(tool, directory);
    if !target.is_empty() {
        out.push(' ');
        out.push_str(&target);
    }
    if result.error {
        out.push_str(" · error");
    }
    out.push_str("\n\n");
    for hunk in &result.patch {
        let _ = writeln!(
            out,
            "@@ -{},{} +{},{} @@",
            hunk.old_start, hunk.old_lines, hunk.new_start, hunk.new_lines
        );
        for line in &hunk.lines {
            out.push_str(line);
            out.push('\n');
        }
    }
    if result.patch.is_empty() {
        out.push_str(&result.text);
        if !result.text.ends_with('\n') {
            out.push('\n');
        }
    }
    if result.cut {
        let _ = writeln!(out, "… cut at {} MiB as it came", MAX_TEXT >> 20);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::super::placed::Placed;
    use super::super::rows::{Kind, Row, Tool, ToolState, TurnPictures, Worked};
    use super::{Wanted, call, first_line, markdown, slot, step, whole};
    use crate::sessions::driver::claude::wire::tools::kind;
    use crate::sessions::driver::event::call::{Hunk, ToolInput, ToolResult};
    use crate::sessions::native::render::render;

    fn row(kind: Kind) -> Row {
        Row {
            kind,
            depth: 0,
            folded: false,
            gap: false,
            hidden: false,
            worked: None,
            unread: None,
        }
    }

    fn tool(name: &str, text: &str) -> Tool {
        Tool {
            id: name.to_owned(),
            parent: None,
            name: name.to_owned(),
            server: None,
            kind: kind(name),
            input: ToolInput::default(),
            streamed: 0,
            state: ToolState::Done,
            plan: None,
            approved: None,
            allowed: None,
            answered: None,
            result: Some(ToolResult {
                tool_use_id: name.to_owned(),
                error: false,
                end: crate::sessions::driver::event::command::End::NoError,
                text: text.to_owned(),
                cut: false,
                lines: text.lines().count(),
                patch: Vec::new(),
                changed: (0, 0),
                images: Default::default(),
            }),
            progress: None,
            folded: true,
            apart: false,
            waiting: false,
            all_images: false,
        }
    }

    /// A prompt, a reply, a call, a prompt, two calls in a row, a result.
    fn rows() -> Vec<Row> {
        vec![
            row(Kind::Prompt("one".to_owned())),
            row(Kind::Note("a".to_owned())),
            row(Kind::Tools(vec![tool("Bash", "x")])),
            row(Kind::Prompt("two".to_owned())),
            row(Kind::Tools(vec![tool("Read", "a"), tool("Read", "b")])),
            row(Kind::Result(Box::default())),
        ]
    }

    /// Where each of `rows` is, drawn one after another.
    fn placed(rows: &[Row]) -> Placed {
        let mut placed = Placed::default();
        let mut at = 0;
        for (row, shown) in rows.iter().enumerate() {
            let length = render(shown, Path::new("/w"), 80).text.len();
            placed.put(row, at..at, length);
            at += length;
        }
        placed
    }

    /// Where `wanted` goes `count` on from `offset`, among `rows` with no folded turn.
    fn go(rows: &[Row], offset: usize, count: isize, wanted: Wanted) -> Option<usize> {
        step(rows, &placed(rows), (offset, count), wanted, |_| None)
    }

    #[test]
    fn n_and_p_go_from_prompt_to_prompt() {
        let rows = rows();
        let placed = placed(&rows);
        let on = |row| first_line(&rows, &placed, row);
        assert_eq!(go(&rows, on(0), 1, Wanted::Prompt), Some(on(3)));
        assert_eq!(go(&rows, on(1), 1, Wanted::Prompt), Some(on(3)));
        assert_eq!(go(&rows, on(0), 2, Wanted::Prompt), None);
        assert_eq!(go(&rows, on(3), -1, Wanted::Prompt), Some(on(0)));
        // Inside a prompt, past its start, `p` goes to its start first.
        assert_eq!(go(&rows, on(3) + 2, -1, Wanted::Prompt), Some(on(3)));
        let end = placed.end();
        assert_eq!(go(&rows, end, -2, Wanted::Prompt), Some(on(0)));
        assert_eq!(go(&rows, end, 1, Wanted::Prompt), None);
    }

    #[test]
    fn n_and_p_stop_at_a_message_from_another_session() {
        let mut rows = rows();
        rows[1] = row(Kind::Peer {
            from: Some("p".to_owned()),
            body: "Look.".to_owned(),
        });
        let placed = placed(&rows);
        let on = |row| first_line(&rows, &placed, row);
        assert_eq!(go(&rows, on(0), 1, Wanted::Prompt), Some(on(1)));
        assert_eq!(go(&rows, on(3), -1, Wanted::Prompt), Some(on(1)));
        assert_eq!(go(&rows, on(1), 1, Wanted::Tools), Some(on(2)));
    }

    #[test]
    fn a_blank_line_before_a_row_is_before_it() {
        let mut rows = rows();
        for at in [1, 3] {
            rows[at].gap = true;
        }
        let placed = placed(&rows);
        let blank = placed.start(3);
        assert_eq!(first_line(&rows, &placed, 3), blank + 1);
        assert_eq!(first_line(&rows, &placed, 2), placed.start(2));
        // From the blank line, the message under it is the next, and the one above the last.
        let on = |row| first_line(&rows, &placed, row);
        assert_eq!(go(&rows, blank, 1, Wanted::Prompt), Some(on(3)));
        assert_eq!(go(&rows, blank, -1, Wanted::Prompt), Some(on(0)));
        assert_eq!(go(&rows, blank, -1, Wanted::Tools), Some(on(2)));
    }

    #[test]
    fn brackets_go_from_tool_row_to_tool_row() {
        let rows = rows();
        let placed = placed(&rows);
        let on = |row| first_line(&rows, &placed, row);
        assert_eq!(go(&rows, on(0), 1, Wanted::Tools), Some(on(2)));
        assert_eq!(go(&rows, on(0), 2, Wanted::Tools), Some(on(4)));
        assert_eq!(go(&rows, on(5), -1, Wanted::Tools), Some(on(4)));
        assert_eq!(go(&rows, on(2), -1, Wanted::Tools), None);
    }

    #[test]
    fn brackets_stop_on_a_folded_turn_s_line_and_skip_its_rows() {
        let mut rows = rows();
        // The first turn folds its note and its call: its line ends the first prompt's row.
        for at in [1, 2] {
            rows[at].hidden = true;
        }
        rows[0].worked = Some(Box::new(Worked {
            rows: 1..3,
            replies: Vec::new(),
            open: false,
            millis: None,
            when: None,
            calls: 1,
            tools: vec![("Bash".to_owned(), 1)],
            pictures: TurnPictures::default(),
        }));
        let placed = placed(&rows);
        let line = placed.start(1)
            - render(&rows[0], Path::new("/w"), 80)
                .text
                .lines()
                .last()
                .unwrap()
                .len()
            - 1;
        let on = |row| first_line(&rows, &placed, row);
        let go = |offset, count, wanted| {
            step(&rows, &placed, (offset, count), wanted, |row| {
                (row == 0).then_some(line)
            })
        };
        assert_eq!(go(on(0), 1, Wanted::Tools), Some(line));
        assert_eq!(go(line, 1, Wanted::Tools), Some(on(4)));
        assert_eq!(go(on(4), -1, Wanted::Tools), Some(line));
        assert_eq!(go(line, -1, Wanted::Tools), None);
        // Messages are as they were, the line inside the first's row.
        assert_eq!(go(line, -1, Wanted::Prompt), Some(on(0)));
        assert_eq!(go(line, 1, Wanted::Prompt), Some(on(3)));
        // Open, its rows are stops again and its line is not.
        rows[0].worked.as_mut().unwrap().open = true;
        for at in [1, 2] {
            rows[at].hidden = false;
        }
        let placed = self::placed(&rows);
        let on = |row| first_line(&rows, &placed, row);
        let go = |offset, count| step(&rows, &placed, (offset, count), Wanted::Tools, |_| Some(1));
        assert_eq!(go(on(0), 1), Some(on(2)));
    }

    #[test]
    fn a_line_of_an_open_row_names_its_call() {
        let rows = rows();
        let rendered = render(&rows[4], Path::new("/w"), 80);
        let first = rendered.text.find('\n').unwrap();
        assert_eq!(slot(&rendered.calls, 0), None);
        assert_eq!(slot(&rendered.calls, first + 1), Some(0));
        assert_eq!(slot(&rendered.calls, rendered.text.len() - 1), Some(1));
        assert_eq!(call(&rows[4], None), None);
        let text = |tool: &Tool| tool.result.as_ref().map(|result| result.text.clone());
        assert_eq!(call(&rows[4], Some(1)).and_then(text), Some("b".to_owned()));
        assert_eq!(call(&rows[2], None).map(|t| t.name.as_str()), Some("Bash"));
        assert_eq!(call(&rows[0], None), None);
    }

    #[test]
    fn w_copies_a_reply_as_it_came() {
        let reply = |text: &str| {
            row(Kind::Reply {
                text: text.to_owned(),
                streaming: false,
                cut: false,
            })
        };
        assert_eq!(markdown(&reply("# a\n`b`")), Some("# a\n`b`"));
        assert_eq!(markdown(&reply("")), None);
        assert_eq!(markdown(&rows()[0]), None);
    }

    #[test]
    fn ret_shows_a_result_whole_or_its_change() {
        let mut long = tool("Bash", &"line\n".repeat(500));
        let shown = whole(&long, Path::new("/w")).unwrap();
        assert_eq!(shown.lines().count(), 502);
        assert!(shown.starts_with("Bash\n\nline\n"), "{shown}");
        long.result.as_mut().unwrap().patch = vec![Hunk {
            old_start: 1,
            old_lines: 1,
            new_start: 1,
            new_lines: 1,
            lines: vec!["-a".to_owned(), "+b".to_owned()],
        }];
        let shown = whole(&long, Path::new("/w")).unwrap();
        assert_eq!(shown, "Bash\n\n@@ -1,1 +1,1 @@\n-a\n+b\n");
        long.name = "Read\n\n@@ -1 +1 @@".to_owned();
        let header = whole(&long, Path::new("/w")).unwrap();
        assert!(
            header.starts_with("Read  @@ -1 +1 @@\n\n@@ -1,1"),
            "{header}"
        );
        long.result = None;
        assert_eq!(whole(&long, Path::new("/w")), None);
    }
}
