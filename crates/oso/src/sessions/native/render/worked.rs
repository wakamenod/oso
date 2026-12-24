//! A finished turn's one line (ADR 0200, ADR 0327):
//! `▸ Worked 2 min 14 s · 18:15 · 7 tools (Bash 3, SendMessage 2, …)`, how long it took and when it
//! ended, `▾` once the person opened it, at the end of the row before the turn's rows.
//!
//! Must not depend on: the theme, the UI or files; a plain function over what the turn counted.
//!
//! - The line is oso's alone, all faint (ADR 0354): its mark in the first column, then oso's words, the
//!   tools' names with their control characters as spaces, each cut as a row's target is.
//! - The tools named are as many as fit in the window's width, the most called first, then
//!   `…`; so the row is drawn again when the width changes.

use oso_core::minibuffer::cells_of;

use super::{Face, Rendered, one_line, took};
use crate::sessions::native::rows::Worked;

/// Puts `worked`'s line at the end of `out`, after a blank line unless `after_blank`, for a
/// window `width` cells wide.
pub(super) fn worked_line(out: &mut Rendered, worked: &Worked, after_blank: bool, width: usize) {
    if !after_blank {
        out.put("\n", None);
    }
    let mut line = String::from(if worked.open {
        "▾ Worked"
    } else {
        "▸ Worked"
    });
    if let Some(millis) = worked.millis {
        line.push(' ');
        line.push_str(&took(millis));
    }
    if let Some(when) = worked.when {
        line.push_str(&format!(" · {}", when.said()));
    }
    if worked.calls > 0 {
        let noun = if worked.calls == 1 { "tool" } else { "tools" };
        line.push_str(&format!(" · {} {noun}", worked.calls));
        line.push_str(&named(&worked.tools, width.saturating_sub(cells_of(&line))));
        out.fitted = true;
    }
    out.put(&line, Some(Face::Faint));
    out.put("\n", None);
}

/// ` (Bash 3, Read 2)`, the tools with how many calls of each, as many as fit in `room` cells,
/// then `…`: nothing when none does, and all of them when `room` is none, as at no width.
fn named(tools: &[(String, usize)], room: usize) -> String {
    let items: Vec<String> = (tools.iter())
        .map(|(name, count)| format!("{} {count}", one_line(name)))
        .collect();
    if items.is_empty() {
        return String::new();
    }
    let all = format!(" ({})", items.join(", "));
    if room == 0 || cells_of(&all) <= room {
        return all;
    }
    // Room for ` (`, `, …` and `)`.
    let mut shown = String::from(" (");
    for item in &items {
        let sep = if shown.len() > 2 { ", " } else { "" };
        let more = cells_of(&shown) + cells_of(sep) + cells_of(item) + cells_of(", …)");
        if more > room {
            break;
        }
        shown.push_str(sep);
        shown.push_str(item);
    }
    if shown.len() == 2 {
        return String::new();
    }
    shown.push_str(", …)");
    shown
}

#[cfg(test)]
mod tests {
    use super::{Rendered, Worked, worked_line};
    use crate::sessions::native::rows::TurnPictures;

    fn line(worked: &Worked, width: usize) -> String {
        let mut out = Rendered::default();
        worked_line(&mut out, worked, true, width);
        out.text
    }

    fn worked(tools: &[(&str, usize)], millis: Option<u64>) -> Worked {
        Worked {
            rows: 0..1,
            replies: Vec::new(),
            open: false,
            millis,
            when: None,
            calls: tools.iter().map(|(_, count)| count).sum(),
            tools: (tools.iter())
                .map(|(name, count)| ((*name).to_owned(), *count))
                .collect(),
            pictures: TurnPictures::default(),
        }
    }

    #[test]
    fn a_turn_s_line_says_how_long_it_took_and_its_calls_by_tool() {
        let tools = [
            ("Bash", 3),
            ("SendMessage", 2),
            ("AskUserQuestion", 1),
            ("worktree_remove", 1),
        ];
        let shown = worked(&tools, Some(134_000));
        assert_eq!(
            line(&shown, 120),
            "▸ Worked 2 min 14 s · 7 tools (Bash 3, SendMessage 2, AskUserQuestion 1, worktree_remove 1)\n"
        );
        assert_eq!(
            line(&shown, 50),
            "▸ Worked 2 min 14 s · 7 tools (Bash 3, …)\n"
        );
        assert_eq!(line(&shown, 30), "▸ Worked 2 min 14 s · 7 tools\n");
        assert_eq!(
            line(&worked(&[("Read", 1)], None), 80),
            "▸ Worked · 1 tool (Read 1)\n"
        );
        assert_eq!(line(&worked(&[], Some(4200)), 80), "▸ Worked 4.2 s\n");
        let mut open = worked(&[], None);
        open.open = true;
        assert_eq!(line(&open, 80), "▾ Worked\n");
    }

    #[test]
    fn a_tool_s_name_is_shown_on_one_line() {
        let shown = worked(&[("a\nb\u{1b}", 1)], None);
        assert_eq!(line(&shown, 80), "▸ Worked · 1 tool (a b  1)\n");
    }
}
