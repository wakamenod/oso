//! What `describe-function`, `where-is` and `apropos-command` say (ADR 0290): a command's
//! documentation and its keys, and the commands whose names match a pattern, read from the
//! registry and the keymaps active now, so a key the configuration binds or leaves undefined
//! shows as it works. A command the host hides is not there (ADR 0191).
//!
//! Must not depend on: `app` or winit.

use std::fmt::Write as _;

use oso_core::editor::Editor;

use super::super::Dispatcher;
use super::HELP;
use crate::commands::help::show_internal;

/// The internal buffer `apropos-command` lists its matches in.
const APROPOS: &str = "*Apropos*";

/// The column an `*Apropos*` row's keys start at, as Emacs's.
const NAME_WIDTH: usize = 30;

/// The most a pattern's regexp may compile to, so that no pattern costs much.
const REGEX_LIMIT: usize = 1 << 20;

/// What a pattern without a regexp's special characters, or with them, matches.
enum Pattern {
    /// Names with at least two of these words, or the one word if there is only one, as
    /// Emacs's `apropos-command` matches a word list.
    Words(Vec<String>),
    Regex(regex::Regex),
}

impl Pattern {
    /// The pattern `text` is, or why it is none.
    fn parse(text: &str) -> Result<Self, &'static str> {
        let special = |c: char| "^$*+?.[]\\(){}|".contains(c);
        if text.contains(special) {
            return (regex::RegexBuilder::new(text)
                .size_limit(REGEX_LIMIT)
                .build())
            .map(Pattern::Regex)
            .map_err(|_| "Invalid regexp");
        }
        let words: Vec<String> = text.split_whitespace().map(str::to_owned).collect();
        if words.is_empty() {
            return Err("No pattern to search for");
        }
        Ok(Pattern::Words(words))
    }

    fn matches(&self, name: &str) -> bool {
        match self {
            Pattern::Regex(regex) => regex.is_match(name),
            Pattern::Words(words) => {
                let found = words
                    .iter()
                    .filter(|word| name.contains(word.as_str()))
                    .count();
                found >= words.len().min(2)
            }
        }
    }
}

impl Dispatcher {
    /// Whether `name` is a command the host shows: registered, and not hidden (ADR 0191).
    pub(in crate::dispatch) fn shows_command(&self, editor: &Editor, name: &str) -> bool {
        self.registry.lookup(name).is_some() && !editor.hidden_commands().contains(&name)
    }

    /// The keys that run the command `name` here, the fewest first.
    fn keys_of(&self, editor: &Editor, name: &str) -> Vec<String> {
        let Some(id) = self.registry.lookup(name) else {
            return Vec::new();
        };
        self.keys_here(editor).remove(&id).unwrap_or_default()
    }

    /// `describe-function`: the command `name`, its keys and its documentation, in `*Help*`,
    /// selected, as helpful's `helpful-callable`, the author's `C-h f`, shows it (ADR 0247).
    pub(super) fn describe_function(&mut self, editor: &mut Editor, name: &str) {
        let Some(command) = (self.registry.lookup(name))
            .and_then(|id| self.registry.get(id))
            .filter(|_| self.shows_command(editor, name))
        else {
            editor.echo("No such command");
            return;
        };
        let keys = self.keys_of(editor, name);
        let bound = if keys.is_empty() {
            format!("It is not bound to any key here; M-x {name} runs it.")
        } else {
            format!("It is bound to {}.", listed(&keys))
        };
        let text = format!("{name} is a command.\n\n{bound}\n\n{}\n", command.doc);
        let help = (HELP, text.as_str());
        if show_internal(editor, &mut self.describe.buffer, help, false, true).is_some()
            && let Some(id) = self.describe.buffer
        {
            // A command's documentation is a paragraph a line, as Emacs fills it.
            editor.set_wraps(id, true);
        }
    }

    /// `where-is`: the keys that run the command `name` here, in the echo area, as Emacs says
    /// them.
    pub(super) fn say_where_is(&self, editor: &mut Editor, name: &str) {
        if !self.shows_command(editor, name) {
            editor.echo("No such command");
            return;
        }
        let keys = self.keys_of(editor, name);
        if keys.is_empty() {
            editor.echo(format!("{name} is not on any key"));
        } else {
            editor.echo(format!("{name} is on {}", keys.join(", ")));
        }
    }

    /// `apropos-command`: each command shown whose name `pattern` matches, with its keys here
    /// and its summary, in `*Apropos*`, not selected, as Emacs's `apropos-command` shows it.
    /// With none, the echo area says so.
    pub(super) fn apropos(&mut self, editor: &mut Editor, pattern: &str) {
        let parsed = match Pattern::parse(pattern) {
            Ok(parsed) => parsed,
            Err(why) => {
                editor.echo(why);
                return;
            }
        };
        let hidden = editor.hidden_commands();
        let mut found: Vec<_> = (self.registry.iter())
            .filter(|(_, command)| !hidden.contains(&command.name) && parsed.matches(command.name))
            .collect();
        if found.is_empty() {
            editor.echo("No apropos matches");
            return;
        }
        found.sort_by_key(|(_, command)| command.name);
        let mut keys = self.keys_here(editor);
        let mut text = String::from("Commands whose names match; C-h f describes one.\n\n");
        for (id, command) in found {
            let keys = keys.remove(&id);
            let keys = keys.map_or_else(|| "M-x ... RET".to_owned(), |keys| keys.join(", "));
            let _ = writeln!(text, "{:<NAME_WIDTH$}{keys}", format!("{} ", command.name));
            let _ = writeln!(text, "  {}", command.summary());
        }
        let shown = (APROPOS, text.as_str());
        if show_internal(editor, &mut self.describe.apropos, shown, false, false).is_some()
            && let Some(id) = self.describe.apropos
        {
            editor.set_wraps(id, true);
        }
    }
}

/// `keys` as Emacs's `describe-function` lists them: `A`, `A and B`, `A, B and C`.
fn listed(keys: &[String]) -> String {
    match keys {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::{Pattern, listed};

    #[test]
    fn a_word_is_a_substring_and_several_need_two_of_them() {
        let Ok(word) = Pattern::parse("file") else {
            panic!("a word is a pattern");
        };
        assert!(word.matches("find-file"));
        assert!(!word.matches("kill-line"));
        let Ok(words) = Pattern::parse("kill line region") else {
            panic!("words are a pattern");
        };
        assert!(words.matches("kill-line"));
        assert!(words.matches("kill-region"));
        assert!(!words.matches("kill-word"));
    }

    #[test]
    fn special_characters_make_a_regexp_and_a_bad_one_is_refused() {
        let Ok(regex) = Pattern::parse("^find-file$") else {
            panic!("a regexp is a pattern");
        };
        assert!(regex.matches("find-file"));
        assert!(!regex.matches("project-find-file"));
        assert!(Pattern::parse("find[").is_err());
        assert!(Pattern::parse("   ").is_err());
    }

    #[test]
    fn keys_are_listed_as_emacs_lists_them() {
        let keys = |list: &[&str]| list.iter().map(|&k| k.to_owned()).collect::<Vec<_>>();
        assert_eq!(listed(&keys(&["C-k"])), "C-k");
        assert_eq!(
            listed(&keys(&["C-k", "<deleteline>"])),
            "C-k and <deleteline>"
        );
        assert_eq!(listed(&keys(&["a", "b", "c"])), "a, b and c");
    }
}
