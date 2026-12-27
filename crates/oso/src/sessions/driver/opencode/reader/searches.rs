//! Which commands end with 1 to say that they found nothing, or that something differs, and did not fail.
//!
//! Must not depend on: files, processes or the UI; a plain function over a command's text.
//!
//! - It decides how a call's row looks, and nothing else: no permission is judged by it.
//! - Claude Code calls such an end no error, so a session on opencode shows it alike. [`NAMES`] holds only
//!   the commands seen to be treated so, with version 2.1.358 (2026-12-27).
//! - As there, the last command of the line decides, after a `;`, a `|`, a `&&` or a `||`. After a `&&` the status may be
//!   an earlier command's, which this does not tell apart.
//! - **In doubt it is an error:** another name, one with a path, a variable or a word before it, a
//!   substitution, a group, a comment, more than one line, or a quote with no end.

/// The commands, each by its first words.
const NAMES: [&[&str]; 8] = [
    &["grep"],
    &["rg"],
    &["git", "grep"],
    &["git", "diff"],
    &["diff"],
    &["find"],
    &["test"],
    &["["],
];

/// Whether an exit status of 1 of `command`, as a shell reads it, says only that nothing was found or that
/// something differs.
pub(super) fn finds_nothing_with_1(command: &str) -> bool {
    let Some(last) = last_command(command) else {
        return false;
    };
    let words: Vec<&str> = last.split_ascii_whitespace().take(2).collect();
    NAMES.iter().any(|name| words.starts_with(name))
}

/// The text of the last command of the line `command`; `None` where that is in doubt.
fn last_command(command: &str) -> Option<&str> {
    let command = command.trim();
    let (mut start, mut quote, mut before) = (0, None, ' ');
    let mut chars = command.char_indices().peekable();
    while let Some((at, char)) = chars.next() {
        let next = chars.peek().map(|(_, next)| *next);
        match (quote, char) {
            (_, '\n' | '\r') => return None,
            (Some('\''), _) if char != '\'' => {}
            (_, '\\') => {
                // What it escapes, but for a line's end.
                chars.next_if(|(_, next)| !matches!(next, '\n' | '\r'))?;
            }
            (_, '`') => return None,
            (_, '$') if matches!(next, Some('(' | '{')) => return None,
            (None, '$') if next == Some('\'') => return None,
            (Some(open), _) if char == open => quote = None,
            (Some(_), _) => {}
            (None, '\'' | '"') => quote = Some(char),
            (None, '(' | ')' | '{' | '}') => return None,
            (None, '#') if before.is_ascii_whitespace() => return None,
            // A redirection's `&`, as in `2>&1`, ends no command.
            (None, '&') if matches!(before, '>' | '<') || next == Some('>') => {}
            (None, ';' | '|' | '&') => start = at + 1,
            (None, _) => {}
        }
        before = char;
    }
    quote.is_none().then(|| &command[start..])
}

#[cfg(test)]
mod tests {
    use super::finds_nothing_with_1;

    #[test]
    fn a_search_or_a_comparison_that_comes_last_says_no_more_than_that() {
        for command in [
            "grep -c x AGENTS.md",
            " rg x ",
            "git grep x -- a.md",
            "git diff --quiet HEAD~1 HEAD",
            "diff a b >/dev/null",
            "find /none -name x",
            "test -d /none",
            "[ 1 = 2 ]",
            "cat a | grep x",
            "ls a && grep x a",
            "false || grep x a",
            "ls; grep x a",
            // What is quoted or escaped is no part of the line's form.
            "grep 'a; b | c && d $(e) # \\' f",
            r#"grep -E "a|b\"; false$" f"#,
            r"grep a\;b f",
            "grep x a 2>&1",
            "grep x a &>/dev/null",
            "grep $WORD a#b",
        ] {
            assert!(finds_nothing_with_1(command), "{command}");
        }
    }

    #[test]
    fn any_other_command_and_any_doubt_is_an_error() {
        for command in [
            "",
            "false",
            "just ci",
            "bash -c 'grep x a'",
            "grep x a; false",
            "grep x a | wc -l",
            "grep x a || just ci",
            "command grep x a",
            "/usr/bin/grep x a",
            "\"grep\" x a",
            "\\grep x a",
            "$GREP x a",
            "LANG=C grep x a",
            "! grep x a",
            "grepx a",
            "git status",
            "git -C a diff",
            // In doubt.
            "grep x a;",
            "grep x $(false)",
            "grep x \"$(false)\"",
            "grep x \"${A}\"",
            "grep x `false`",
            "grep x $'a'",
            "(grep x a)",
            "{ grep x a; }",
            "false # ; grep x a",
            "false\ngrep x a",
            "grep x a\nfalse",
            "grep x \\\na",
            "grep 'x a",
            "grep \"x a",
            "grep x \\",
        ] {
            assert!(!finds_nothing_with_1(command), "{command}");
        }
    }
}
