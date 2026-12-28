//! Tests of Bash (ADR 0192): its captures, the code in strings and heredocs, options left plain,
//! comments as one run, zsh's files, heredocs many at once or with long words, and its fences.
//! The crafted nesting of every grammar is `crafted`'s.
//!
//! Must not depend on: the worker; these call a document directly.

use oso_core::syntax::Highlight::{self, Comment, Constant, Function, Keyword, Property, String};

use super::fence::MAX_FENCE_BYTES;
use super::highlight_tests::{highlighted, runs};
use super::long_line::MAX_LINE_BYTES;
use super::{Document, Highlighted, wall};
use crate::language::Language;
use crate::queries::Queries;

type Runs = Vec<(std::string::String, Highlight)>;

fn has(runs: &Runs, text: &str, highlight: Highlight) -> bool {
    runs.iter().any(|(run, h)| run == text && *h == highlight)
}

#[track_caller]
fn assert_runs(runs: &Runs, expected: &[(&str, Highlight)]) {
    for (part, highlight) in expected {
        assert!(
            has(runs, part, *highlight),
            "{part:?} as {highlight:?} in {runs:?}"
        );
    }
}

/// The class of each byte of the first `part` of `text`, as `document` has it.
fn classes(document: &Document, text: &str, part: &str) -> Vec<Option<Highlight>> {
    let at = text.find(part).expect("a part of the text");
    (at..at + part.len())
        .map(|byte| document.highlights().at(byte))
        .collect()
}

/// The first `part` of `text` is plain throughout.
#[track_caller]
fn assert_plain(document: &Document, text: &str, part: &str) {
    let classes = classes(document, text, part);
    assert!(classes.iter().all(Option::is_none), "{part:?}: {classes:?}");
}

const SCRIPT: &str = "#!/usr/bin/env bash\n\
                      # Build it.\n\
                      set -euo pipefail\n\
                      export PATH=\"$HOME/bin:$PATH\"\n\
                      readonly LIMIT=10\n\
                      declare -a list=(a b)\n\
                      build() {\n  local target=$1\n  \
                      if [[ -f $target ]]; then\n    make \"${target}\" 2>/dev/null\n  \
                      elif [ \"$target\" = x ]; then\n    return 1\n  else\n    :\n  fi\n}\n\
                      function clean {\n  unset target\n}\n\
                      for f in *.c; do echo $'tab\\t' 'raw $x'; done\n\
                      while read -r line; do printf '%s\\n' \"$line\"; done < in.txt\n\
                      case $1 in\n  a|b) build a ;;\n  *) clean ;;\nesac\n\
                      n=$(( 1 + 0x1f ))\n\
                      exec 3>&1\n";

#[test]
fn bash_captures() {
    let document = highlighted(Language::Bash, SCRIPT);
    let runs = runs(&document);
    assert_runs(
        &runs,
        &[
            ("#!/usr/bin/env bash", Comment),
            ("# Build it.", Comment),
            ("set", Function),
            ("export", Keyword),
            ("PATH", Property),
            ("HOME", Property),
            ("readonly", Keyword),
            ("LIMIT", Property),
            ("10", Constant),
            ("declare", Keyword),
            ("list", Property),
            ("build", Function),
            ("local", Keyword),
            ("target", Property),
            ("1", Property),
            ("if", Keyword),
            ("then", Keyword),
            ("make", Function),
            ("2", Constant),
            ("elif", Keyword),
            ("return", Function),
            ("else", Keyword),
            ("fi", Keyword),
            ("function", Keyword),
            ("clean", Function),
            ("unset", Keyword),
            ("for", Keyword),
            ("in", Keyword),
            ("do", Keyword),
            ("echo", Function),
            ("$'tab\\t'", String),
            ("'raw $x'", String),
            ("done", Keyword),
            ("while", Keyword),
            ("read", Function),
            ("'%s\\n'", String),
            ("case", Keyword),
            ("esac", Keyword),
            ("n", Property),
            ("0x1f", Constant),
            ("exec", Function),
            ("3", Constant),
        ],
    );
    // Options, words and operators stay plain.
    for part in [
        "-euo",
        "pipefail",
        "-f ",
        "-r",
        "*.c",
        "/dev/null",
        "in.txt",
        "a|b)",
    ] {
        assert_plain(&document, SCRIPT, part);
    }
}

/// A string's text is a string, and the code in its `$(…)`, `${…}` and `$x` is code: the
/// command's words, a variable's `$`, braces and operators plain (ADR 0192).
#[test]
fn the_code_in_a_string_is_code() {
    let text = "echo \"a $(ls -l dir) ${name:-none} $x b\"\n";
    let document = highlighted(Language::Bash, text);
    assert_runs(
        &runs(&document),
        &[
            ("\"a ", String),
            ("ls", Function),
            ("name", Property),
            ("x", Property),
            (" b\"", String),
        ],
    );
    for part in ["-l dir", "$(", "${", ":-", "none"] {
        assert_plain(&document, text, part);
    }
}

/// A heredoc's body and its words are strings, and the commands and variables in its code are
/// drawn over it unless its word is quoted, which leaves it all text (ADR 0192). The grammar
/// keeps the text before a body's first `$` in no node, so the body is a string throughout.
#[test]
fn heredocs_are_strings_with_code_in_them() {
    let text = "cat <<EOF > out\nHello $USER, $(date +%Y)\nEOF\n\
                cat <<'RAW'\nkeep $USER $(date)\nRAW\n\
                \tcat <<-END\n\tindented ${x}\n\tEND\n";
    let document = highlighted(Language::Bash, text);
    assert_runs(
        &runs(&document),
        &[
            ("EOF", String),
            ("USER", Property),
            ("date", Function),
            ("'RAW'", String),
            ("x", Property),
        ],
    );
    assert_eq!(
        classes(&document, text, "Hello "),
        vec![Some(String); "Hello ".len()]
    );
    // The quoted word's body is text throughout, its line breaks plain.
    let raw = "keep $USER $(date)";
    assert_eq!(classes(&document, text, raw), vec![Some(String); raw.len()]);
    assert_eq!(
        classes(&document, text, "+%Y"),
        vec![Some(String); "+%Y".len()]
    );
}

/// A comment is one run, whatever it holds (ADR 0111); `#` inside a word, or after `$`, is no
/// comment.
#[test]
fn a_trailing_comment_is_one_run() {
    let text = "f 1 # TODO: \"s\" 2 $x $(g) if -f\necho a#b ${#list[@]} $#\n";
    let document = highlighted(Language::Bash, text);
    let runs = runs(&document);
    assert_runs(&runs, &[("# TODO: \"s\" 2 $x $(g) if -f", Comment)]);
    assert!(
        runs.iter().filter(|(_, h)| *h == Comment).count() == 1,
        "{runs:?}"
    );
    assert_plain(&document, text, "a#b");
}

#[test]
fn line_breaks_in_strings_and_heredocs_are_never_highlighted() {
    let text = "s=\"a\nb $(c\nd)\"\nr='x\ny'\ncat <<E\none\ntwo\nE\n";
    let document = highlighted(Language::Bash, text);
    for (at, _) in text.match_indices('\n') {
        assert_eq!(document.highlights().at(at), None, "at {at}");
    }
    assert!(!runs(&document).is_empty());
}

/// zsh's files are in Bash mode with Bash's grammar (ADR 0192, Q5): what zsh shares with Bash
/// is drawn, and what it does not still highlights to the end.
#[test]
fn a_zsh_file_highlights_with_bashs_grammar() {
    let text = "# ~/.zshrc\nsetopt AUTO_CD\nalias ll='ls -l'\n\
                autoload -Uz compinit && compinit\n\
                export EDITOR=oso\n\
                precmd() { print -P \"%~ ${vcs_info_msg_0_}\" }\n\
                for f in ${(s.:.)PATH}; do echo $f; done\n\
                typeset -A map; map[a]=1\n";
    let document = highlighted(Language::Bash, text);
    assert_runs(
        &runs(&document),
        &[
            ("# ~/.zshrc", Comment),
            ("setopt", Function),
            ("alias", Function),
            ("'ls -l'", String),
            ("export", Keyword),
            ("EDITOR", Property),
            ("precmd", Function),
            ("typeset", Keyword),
        ],
    );
    assert_eq!(document.highlights().len(), text.len());
}

/// Many heredocs opened on one line, up to the line's limit: past what fits tree-sitter's
/// buffer the scanner serializes nothing, and the text still parses and highlights.
#[test]
fn many_heredocs_on_one_line_parse() {
    let mut line = "cat".to_owned();
    while line.len() + 4 < MAX_LINE_BYTES {
        line.push_str(" <<A");
    }
    let text = format!("{line}\nbody $x\nA\necho done\n");
    let document = highlighted(Language::Bash, &text);
    assert_eq!(document.highlights().len(), text.len());
    let runs = runs(&document);
    assert!(has(&runs, "cat", Function), "{runs:?}");
}

/// A heredoc's word past what tree-sitter's buffer can hold, so the scanner keeps none of it
/// between tokens, and words of every length up to it.
#[test]
fn a_heredocs_long_word_parses() {
    for len in [1, 200, 255, 256, 1000, 1024, 1100, 4096] {
        let word = "W".repeat(len);
        let text = format!("cat <<{word}\nbody $x\n{word}\necho done\n");
        let document = highlighted(Language::Bash, &text);
        assert_eq!(document.highlights().len(), text.len(), "{len}");
        let runs = runs(&document);
        assert!(has(&runs, "cat", Function), "{len}: {runs:?}");
        assert!(has(&runs, "x", Property), "{len}: {runs:?}");
    }
}

/// Heredocs opened and closed one after another, each with code in it: every one ends, and the
/// command after the last is drawn.
#[test]
fn heredocs_one_after_another_each_end() {
    let unit = "cat <<E\n$(f) ${y}\nE\n";
    let text = format!("{}echo end\n", unit.repeat(2_000));
    let document = highlighted(Language::Bash, &text);
    let at = text.rfind("echo").unwrap();
    assert_eq!(document.highlights().at(at), Some(Function));
}

#[test]
fn shell_fences_take_bashs_grammar() {
    for tag in ["sh", "bash", "shell", "shellscript", "zsh", "SH", "Bash"] {
        let text = format!("Text.\n\n```{tag}\nls -l $HOME # c\n```\n");
        let runs = runs(&highlighted(Language::Markdown, &text));
        assert_runs(
            &runs,
            &[("ls", Function), ("HOME", Property), ("# c", Comment)],
        );
    }
    // A console's prompts and output are no script.
    let text = "```console\n$ ls -l # c\n```\n";
    let document = highlighted(Language::Markdown, text);
    assert_plain(&document, text, "ls -l # c");
}

/// A brace's text may hold any character: `{` and `{1..` before characters past U+00FF parse
/// and highlight, in a file and in a fence, and the commands after them are still commands.
#[test]
fn braces_before_any_character_parse() {
    for c in ['\u{100}', '\u{FFFF}', '\u{10000}', '\u{10FFFD}', '٣'] {
        let script = format!("echo {{{c}\necho {{1..{c}}}\necho {{a,{c}}} {{1..2}}\nls\n");
        let fenced = format!("Text.\n\n```sh\n{script}```\n");
        for (language, text) in [(Language::Bash, &script), (Language::Markdown, &fenced)] {
            let found = runs(&highlighted(language, text));
            assert_runs(&found, &[("echo", Function), ("ls", Function)]);
        }
    }
}

/// A shell fence is parsed only under the fence cap, as every fence (ADR 0111).
#[test]
fn a_long_shell_fence_stays_plain() {
    let body = "echo $x\n".repeat(MAX_FENCE_BYTES / 8 + 1);
    let text = format!("```sh\n{body}```\n");
    let document = highlighted(Language::Markdown, &text);
    assert_plain(&document, &text, "echo $x");
}

/// Deep `$(` nesting parses and highlights in the worker's slices, well within the limits
/// (ADR 0111). A machine under load may hold one try up past them, but not every one of five.
#[test]
fn deep_command_substitutions_are_bounded() {
    let text = format!("{}x{}\n", "$(".repeat(4_000), ")".repeat(4_000));
    let mut queries = Queries::new();
    let slice = std::time::Duration::from_millis(20);
    let in_time = (0..5).any(|_| {
        let mut document = Document::with_long_lines(Language::Bash, text.as_str().into());
        let done = (0..10_000)
            .map(|_| document.highlight(&mut queries, &[], slice, wall))
            .find(|done| *done != Highlighted::Paused);
        assert_eq!(document.highlights().len(), text.len());
        done == Some(Highlighted::Done)
    });
    assert!(in_time, "past the limits in every try");
}
