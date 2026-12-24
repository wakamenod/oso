//! Tests that a Markdown buffer's lines drawn at the scale are markdown-mode's level-1
//! headings outside fenced code, as a plain reading of its rules says, and stay so through
//! edits, each edit naming every line whose scale it changed past those it read.
//!
//! Must not depend on: `buffer`, `editor` or anything that runs.

use proptest::prelude::*;

use super::*;

fn index(text: &str) -> MarkdownHeadings {
    let mut headings = MarkdownHeadings::default();
    headings.set(&Rope::from(text), true);
    headings
}

/// The lines of `text` drawn at the scale, by number.
fn scaled(text: &str) -> Vec<usize> {
    let rope = Rope::from(text);
    let headings = index(text);
    headings
        .scaled_from(0)
        .map(|start| rope.offset_to_point(start).row)
        .collect()
}

#[test]
fn an_atx_level_one_heading_is_a_hash_and_a_blank_at_a_lines_start() {
    for heading in ["# a", "#\ta", "# ", "# a #", "# a\r", "# ```"] {
        assert_eq!(scaled(&format!("x\n{heading}\ny")), [1], "{heading:?}");
    }
    for text in ["#", "#a", " # a", "## a", "\t# a", "#\r", "a # b"] {
        assert!(scaled(&format!("x\n{text}\ny")).is_empty(), "{text:?}");
    }
}

#[test]
fn a_setext_heading_is_the_one_line_over_equals_alone() {
    assert_eq!(scaled("Title\n===\nbody"), [0]);
    assert_eq!(scaled("Title\n="), [0]);
    assert_eq!(scaled("a\r\n===\r\nb"), [0]);
    // Only the line right over it, as markdown-mode's regexp reads it.
    assert_eq!(scaled("a\nb\n===\n"), [1]);
    // Its text may start with a hash.
    assert_eq!(scaled("## a\n===\n"), [0]);
    for text in [
        "- a\n===", " a\n===", "\ta\n===", "a\n=== ", "a\n==x", "a\n ===", "a\n---", "\n===",
    ] {
        assert!(scaled(text).is_empty(), "{text:?}");
    }
}

#[test]
fn fenced_code_holds_no_heading_but_a_block_that_never_closes_holds_no_code() {
    assert_eq!(scaled("```\n# a\n```\n# b"), [3]);
    assert!(scaled("~~~\n# a\n~~~").is_empty());
    assert!(scaled("```sh\n# a\n```").is_empty());
    assert!(scaled("  ```\n# a\n  ```").is_empty());
    assert!(scaled("```\nT\n===\n```").is_empty());
    // A block that never closes, as markdown-mode has it.
    assert_eq!(scaled("```\n# a\n"), [1]);
    assert_eq!(scaled("```\n# a\n```\n```\n# b"), [4]);
    // A closing line is the marks alone, of the block's mark, as many or more.
    assert_eq!(scaled("```\n# a\n``` x\n# b\n```\n# c"), [5]);
    assert!(scaled("````\n# a\n```\n# b\n````").is_empty());
    assert_eq!(scaled("```\n# a\n~~~\n# b\n```\n# c"), [5]);
    assert_eq!(scaled("~~~~\n# a\n~~~\n# b\n~~~~\n# c"), [5]);
    // Backticks in the first word after the marks open no block.
    assert_eq!(scaled("```a`b\n# a\n```"), [1]);
    assert!(scaled("``` {a}\n# a\n```").is_empty());
    assert!(scaled("~~~ a`b\n# a\n~~~").is_empty());
}

#[test]
fn off_it_holds_nothing_and_finds_none() {
    let rope = Rope::from("# a\n");
    let mut headings = MarkdownHeadings::default();
    assert!(!headings.any());
    assert!(headings.set(&rope, true));
    assert!(!headings.set(&rope, true));
    assert!(headings.any() && headings.scaled_at(0));
    assert!(headings.set(&rope, false));
    assert!(!headings.scaled_at(0) && headings.runs().is_empty());
}

/// Whether each line of `text` is drawn at the scale, read plainly from markdown-mode's rules:
/// each line on its own, then the fences from the first line on, a block that never closes
/// holding no code.
fn reference(text: &str) -> Vec<bool> {
    let lines: Vec<&str> = text
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect();
    let fence = |line: &str| {
        let line = line.trim_start_matches([' ', '\t']);
        let mark = line.chars().next().filter(|&c| c == '`' || c == '~')?;
        let marks = line.chars().take_while(|&c| c == mark).count();
        let rest = &line[marks..];
        let word = rest.trim_start_matches([' ', '\t']);
        let word = word
            .strip_prefix('{')
            .unwrap_or(word)
            .trim_start_matches([' ', '\t']);
        let word = word.split([' ', '\t']).next().unwrap_or("");
        let opens = mark == '~' || !word.contains('`');
        (marks >= 3).then_some((mark, marks, opens, rest.is_empty()))
    };
    let mut code = vec![false; lines.len()];
    let mut open: Option<(char, usize, usize)> = None;
    for (row, line) in lines.iter().enumerate() {
        let Some((mark, marks, opens, closes)) = fence(line) else {
            continue;
        };
        match open {
            None if opens => open = Some((mark, marks, row)),
            Some((at_mark, least, from)) if closes && mark == at_mark && marks >= least => {
                code[from + 1..row].fill(true);
                open = None;
            }
            _ => {}
        }
    }
    let underline = |line: &str| !line.is_empty() && line.bytes().all(|byte| byte == b'=');
    (0..lines.len())
        .map(|row| {
            let line = lines[row];
            let atx = line.starts_with("# ") || line.starts_with("#\t");
            let text = line
                .bytes()
                .next()
                .is_some_and(|byte| !matches!(byte, b' ' | b'\t' | b'-' | b'\r'));
            let under = lines.get(row + 1).is_some_and(|next| underline(next));
            fence(line).is_none() && (atx || (text && under)) && !code[row]
        })
        .collect()
}

/// The fenced blocks of `text`, the lines of each, read line by line; none for a block that
/// never closes.
fn reference_blocks(text: &str) -> Vec<Range<usize>> {
    let rope = Rope::from(text);
    let (mut state, mut open, mut blocks) = (FenceState::default(), 0, Vec::new());
    let mut at = 0;
    for (row, line) in text.split('\n').enumerate() {
        let head = line.strip_suffix('\r').unwrap_or(line);
        let head = head.trim_start_matches([' ', '\t']).as_bytes();
        let more = head.len() > FenceState::HEAD;
        let after = state.after(&head[..head.len().min(FenceState::HEAD)], more);
        let end = (at + line.len() + 1).min(rope.len());
        match (state.is_open(), after.is_open()) {
            (false, true) => open = rope.line_start(row),
            (true, false) => blocks.push(open..end),
            _ => {}
        }
        (state, at) = (after, end);
    }
    blocks
}

#[test]
fn a_fenced_block_is_its_lines_from_fence_to_fence_and_one_that_never_closes_is_none() {
    let blocks = |text: &str| -> Vec<(usize, usize)> {
        let blocks = index(text).blocks_in(0..text.len());
        blocks
            .iter()
            .map(|block| (block.start, block.end))
            .collect()
    };
    assert_eq!(blocks("a\n```\n# b\nc\n```\nd\n"), [(2, 16)]);
    // Two that touch stay two, and the last needs no line break.
    assert_eq!(blocks("```\n```\n~~~\nx\n~~~"), [(0, 8), (8, 17)]);
    assert!(blocks("a\n```\nb\n").is_empty());
    assert_eq!(blocks("```\na\n```\n```\nb\n"), [(0, 10)]);
    assert!(MarkdownHeadings::default().blocks_in(0..9).is_empty());
}

/// Whether each line is drawn at the scale, as the index says.
fn lines_scaled(rope: &Rope, headings: &MarkdownHeadings) -> Vec<bool> {
    (0..rope.line_count())
        .map(|row| headings.scaled_at(rope.line_start(row)))
        .collect()
}

/// Lines of headings, fences of both marks and lengths, underlines and text.
fn markdown_text() -> impl Strategy<Value = String> {
    let line = prop_oneof![
        Just("# H".to_owned()),
        Just("#a".to_owned()),
        Just("text".to_owned()),
        Just("- item".to_owned()),
        Just("===".to_owned()),
        Just("```".to_owned()),
        Just("````".to_owned()),
        Just("```sh".to_owned()),
        Just("~~~".to_owned()),
        Just("~~~~ x".to_owned()),
        Just("  ```".to_owned()),
        Just(String::new()),
    ];
    proptest::collection::vec(line, 0..20).prop_map(|lines| lines.join("\n"))
}

proptest! {
    /// The lines drawn at the scale are those a plain reading of markdown-mode's rules gives.
    #[test]
    fn the_scaled_lines_are_markdown_modes_level_one_headings(text in markdown_text()) {
        let rope = Rope::from(text.as_str());
        prop_assert_eq!(lines_scaled(&rope, &index(&text)), reference(&text));
    }

    /// The blocks that meet a range of lines are those a line by line reading gives, each to its
    /// end or past the range.
    #[test]
    fn the_blocks_that_meet_a_range_are_those_read_line_by_line(
        text in markdown_text(),
        from in any::<prop::sample::Index>(),
        lines in 1..6usize,
    ) {
        let rope = Rope::from(text.as_str());
        let row = from.index(rope.line_count());
        let start = rope.line_start(row);
        let last = row + lines;
        let end = if last < rope.line_count() { rope.line_start(last) } else { rope.len() };
        let found = index(&text).blocks_in(start..end);
        let whole: Vec<_> = reference_blocks(&text)
            .into_iter()
            .filter(|block| block.start < end && block.end > start)
            .collect();
        prop_assert_eq!(found.len(), whole.len(), "{:?} {:?} {:?}", start..end, found, whole);
        for (found, whole) in found.iter().zip(&whole) {
            prop_assert_eq!(found.start, whole.start);
            prop_assert!(found.end == whole.end || (end..whole.end).contains(&found.end));
        }
    }

    /// After any edits, the runs are those of a fresh pass, and every line whose scale changed
    /// is one the edit touched or one it names.
    #[test]
    fn edits_keep_the_runs_and_name_the_lines_they_rescale(
        text in markdown_text(),
        edits in proptest::collection::vec(
            (any::<prop::sample::Index>(), 0..6usize, "[ #`~=a\n-]{0,5}"),
            1..8,
        ),
    ) {
        let mut rope = Rope::from(text.as_str());
        let mut headings = index(&text);
        for (at, delete, insert) in edits {
            let start = rope.clip_offset(at.index(rope.len() + 1), Bias::Left);
            let end = rope.clip_offset((start + delete).min(rope.len()), Bias::Left);
            let old_rope = rope.clone();
            let old = headings.clone();
            rope.replace(start..end, &insert);
            // The edit itself, not the chunks the rope rebuilt, so that lines past it stay
            // unread.
            let edit = RopeEdit { old: start..end, new: start..start + insert.len() };
            let rescaled = headings.sync(&rope, &edit);
            let fresh = index(&rope.to_string());
            prop_assert_eq!(headings.runs(), fresh.runs());
            // The lines the windows wrap again with the edit.
            let touched = covered(&rope, &edit.new);
            let grown = edit.new.len() as isize - edit.old.len() as isize;
            for row in 0..rope.line_count() {
                let line = rope.line_start(row);
                if touched.contains(&line) {
                    continue;
                }
                let was = match line >= edit.new.end {
                    true => (line as isize - grown) as usize,
                    false => line,
                };
                if old_rope.offset_to_point(was).column != 0 {
                    // A deletion took this line's start: its rows start over.
                    continue;
                }
                if old.scaled_at(was) != headings.scaled_at(line) {
                    prop_assert!(
                        rescaled.iter().any(|range| range.contains(&line)),
                        "line {} of {:?} not named in {:?}", row, rope.to_string(), rescaled
                    );
                }
            }
        }
    }
}
