//! What Org's src blocks cost the worker (ADR 0228, step 4): crafted bodies at the cap in
//! every grammar a block can name, many blocks at the cap in one view, and a key typed inside
//! one, against ADR 0111's slice and time limits. `measure` prints the numbers the cap was
//! chosen by; run it in a release build with `--ignored --nocapture`.
//!
//! Must not depend on: the worker; these call a document directly.

use std::time::{Duration, Instant};

use oso_core::org::MAX_SRC_BYTES;
use oso_core::rope::Rope;
use oso_core::syntax::Splice;

use super::super::tests::LONG;
use super::super::{Document, Failure, Highlighted, wall};
use crate::language::Language;
use crate::queries::{Kind, Queries};

/// The worker's slice (ADR 0111).
const SLICE: Duration = Duration::from_millis(20);

/// One word for each grammar a block can name.
const WORDS: [(&str, Language); 22] = [
    ("emacs-lisp", Language::Elisp),
    ("sh", Language::Bash),
    ("toml", Language::Toml),
    ("json", Language::Json),
    ("lua", Language::Lua),
    ("js", Language::JavaScript),
    ("ts", Language::TypeScript),
    ("tsx", Language::Tsx),
    ("yaml", Language::Yaml),
    ("html", Language::Html),
    ("css", Language::Css),
    ("c", Language::C),
    ("cpp", Language::Cpp),
    ("ruby", Language::Ruby),
    ("rust", Language::Rust),
    ("go", Language::Go),
    ("dart", Language::Dart),
    ("swift", Language::Swift),
    ("python", Language::Python),
    ("dockerfile", Language::Dockerfile),
    ("make", Language::Make),
    ("just", Language::Just),
];

/// What crafted bodies are made of: the openers of every grammar. None starts a line with a
/// heading's `* ` or a block's end, which would end the block.
const ATOMS: [&str; 52] = [
    "(",
    "[",
    "{",
    "\"",
    "'",
    "`",
    "/*",
    "<",
    "a<",
    "${",
    "$(",
    "#{\"",
    "%w(",
    "<<A ",
    "<<A\n",
    "do |x|",
    "case a in ",
    "$((",
    "[[ a =~ x(",
    "(defun ",
    "?\\",
    "#'(",
    ",@`",
    "]= ",
    "[==[",
    "[=",
    "--[[",
    "@ ",
    "::",
    "function(",
    "func(",
    "=>(",
    "${`",
    "<a>",
    "<script>",
    "<style>",
    "<!--",
    "k:\n ",
    "- ",
    "[{",
    "template<",
    "R\"(",
    "#if X\n",
    "#[",
    "x=",
    "\\",
    ": ",
    "&a ",
    "*a ",
    "|\n ",
    "? ",
    "\n",
];

/// A body of `atoms` repeated to `bytes`, cut at a character, ending with a line break; with a
/// line break every `wrap` bytes too, if any.
fn crafted(atoms: &[&str], bytes: usize, wrap: Option<usize>) -> String {
    let unit: String = atoms.concat();
    let mut body = unit.repeat(bytes / unit.len() + 1);
    let mut cut = bytes - 1;
    while !body.is_char_boundary(cut) {
        cut -= 1;
    }
    body.truncate(cut);
    if let Some(wrap) = wrap {
        let mut wrapped = String::with_capacity(body.len() + body.len() / wrap);
        let mut line = 0;
        for c in body.chars() {
            if line >= wrap && c != '\n' {
                wrapped.push('\n');
                line = 0;
            }
            line = if c == '\n' { 0 } else { line + c.len_utf8() };
            wrapped.push(c);
        }
        body = wrapped;
        body.truncate(cut);
        while !body.is_char_boundary(body.len()) {
            body.pop();
        }
    }
    // A body line that would end the block, or start a heading, is made harmless.
    let body = body.replace("\n* ", "\n.* ").replace("\n#+", "\n.#+");
    format!("{body}\n")
}

/// An Org text of one block of `word` holding `body`, a little under `cap` bytes from its first
/// line's start to its last line's end.
fn one_block(word: &str, body: &str, cap: usize) -> String {
    let head = format!("#+begin_src {word}\n");
    let end = "#+end_src";
    // Room for a few keys, which past the cap would leave it plain.
    let room = cap - head.len() - end.len() - 64;
    let mut body = body.to_owned();
    if body.len() > room {
        let mut cut = room - 1;
        while !body.is_char_boundary(cut) {
            cut -= 1;
        }
        body.truncate(cut);
        body.push('\n');
    }
    format!("{head}{body}{end}\n")
}

/// How a text went in the worker's slices: how it ended, in how many calls, the longest call,
/// and the time in all.
struct Run {
    done: Highlighted,
    calls: usize,
    longest: Duration,
    total: Duration,
}

/// Highlights `document` to its end in slices of `slice`, the window showing `first`.
fn in_slices(
    document: &mut Document,
    queries: &mut Queries,
    first: &[std::ops::Range<usize>],
    slice: Duration,
) -> Run {
    let (mut calls, mut longest) = (0, Duration::ZERO);
    let started = Instant::now();
    let done = loop {
        calls += 1;
        let call = Instant::now();
        let done = document.highlight(queries, first, slice, wall);
        longest = longest.max(call.elapsed());
        match done {
            Highlighted::Paused if calls < 100_000 => {}
            done => break done,
        }
    };
    Run {
        done,
        calls,
        longest,
        total: started.elapsed(),
    }
}

/// Queries with every grammar's highlights compiled, so that no measure counts compiling.
fn compiled() -> Queries {
    let mut queries = Queries::new();
    for (_, language) in WORDS {
        assert!(queries.prepare(Kind::Highlights(language)), "{language:?}");
    }
    queries
}

/// The stack the crafted texts are highlighted on: an eighth of the worker's, as for
/// `crafted.rs`'s.
const STACK: usize = 1 << 20;

/// The openers whose bodies cost most in the measures, across the grammars: deep nesting of
/// each kind of bracket, and the worst pairs found.
const WORST: [&str; 6] = ["[", "(", "{", "[{? ", "$(`", "<!--<"];

/// `text` highlighted to its end in the worker's slices on a thread with a stack of
/// [`STACK`]: it ends, as done or too slow, within the limits, its highlights cover it, and no
/// line break is highlighted.
fn within_the_limits(text: String) -> Result<(), String> {
    std::thread::Builder::new()
        .stack_size(STACK)
        .spawn(move || {
            // Lines of any length, to reach the grammar: a text with a line past 16 KiB is
            // otherwise not highlighted at all.
            let mut document = Document::with_long_lines(Language::Org, Rope::from(text.as_str()));
            let mut queries = Queries::new();
            let whole = 0..text.len();
            let run = in_slices(
                &mut document,
                &mut queries,
                std::slice::from_ref(&whole),
                SLICE,
            );
            let head = &text[..text.find('\n').unwrap_or(0)];
            if !matches!(
                run.done,
                Highlighted::Done | Highlighted::Failed(Failure::TooSlow)
            ) {
                return Err(format!("{head}: {:?}", run.done));
            }
            // The total limit, with room for a debug build; and no one call holds the worker
            // for long, as one does when the slices no longer cut a parse or a query.
            let longest = Duration::from_secs(if cfg!(debug_assertions) { 5 } else { 1 });
            if run.total > Duration::from_secs(10) || run.longest > longest {
                return Err(format!(
                    "{head}: {:?}, longest {:?}",
                    run.total, run.longest
                ));
            }
            let highlights = document.highlights();
            if highlights.len() != text.len() {
                return Err(format!("{head}: {} of {}", highlights.len(), text.len()));
            }
            match text
                .match_indices('\n')
                .find(|(at, _)| highlights.at(*at).is_some())
            {
                Some((at, _)) => Err(format!("{head}: line break at {at} highlighted")),
                None => Ok(()),
            }
        })
        .map_err(|error| error.to_string())?
        .join()
        .map_err(|_| "panicked".to_owned())?
}

/// Crafted bodies at the cap in every grammar a block can name, on one line and in lines of
/// 4 KiB, highlight or fail as too slow within ADR 0111's limits, on a small stack.
#[test]
fn crafted_bodies_at_the_cap_stay_within_the_limits() {
    for (word, _) in WORDS {
        for atom in WORST {
            for wrap in [None, Some(4 << 10)] {
                let body = crafted(&[atom], MAX_SRC_BYTES, wrap);
                let text = one_block(word, &body, MAX_SRC_BYTES);
                within_the_limits(text).unwrap();
            }
        }
    }
}

/// Many tiny blocks, of every language in turn, as many as a piece holds hundreds of: each is
/// parsed on its own, and the pieces still shrink when they are slow.
#[test]
fn many_tiny_blocks_stay_within_the_limits() {
    let text: String = WORDS
        .iter()
        .cycle()
        .take((256 << 10) / 30)
        .map(|(word, _)| block_of(word, "x\n"))
        .collect();
    within_the_limits(text).unwrap();
}

fn block_of(word: &str, body: &str) -> String {
    format!("#+begin_src {word}\n{body}#+end_src\n")
}

/// Many blocks at the cap in one view: plain code, and crafted bodies in every grammar.
#[test]
fn many_blocks_at_the_cap_stay_within_the_limits() {
    let rust = PLAIN[0].1;
    let plain = one_block(
        "rust",
        &rust.repeat(MAX_SRC_BYTES / rust.len()),
        MAX_SRC_BYTES,
    );
    within_the_limits(plain.repeat(16)).unwrap();
    let crafted: String = WORDS
        .iter()
        .map(|(word, _)| {
            let body = crafted(&["[{"], MAX_SRC_BYTES, Some(4 << 10));
            one_block(word, &body, MAX_SRC_BYTES)
        })
        .collect();
    within_the_limits(crafted).unwrap();
}

/// A key typed in the middle of `document`'s text, then highlighted again in slices.
fn key(document: &mut Document, queries: &mut Queries, text: &str) -> Run {
    let mut at = text.len() / 2;
    while !text.is_char_boundary(at) {
        at += 1;
    }
    let after = format!("{}x{}", &text[..at], &text[at..]);
    let splice = Splice {
        start: at,
        old_len: 0,
        new_len: 1,
    };
    document.edit(&[splice], &Rope::from(after.as_str()));
    let whole = 0..after.len();
    in_slices(document, queries, std::slice::from_ref(&whole), SLICE)
}

/// `text` highlighted in slices, from a document that allows lines of any length if
/// `long_lines`, and a key typed in it if that ended.
fn sliced(queries: &mut Queries, text: &str, long_lines: bool) -> (Run, Option<Run>) {
    let mut document = if long_lines {
        Document::with_long_lines(Language::Org, Rope::from(text))
    } else {
        Document::new(Language::Org, Rope::from(text))
    };
    let whole = 0..text.len();
    let first = in_slices(&mut document, queries, std::slice::from_ref(&whole), SLICE);
    let typed = (first.done == Highlighted::Done).then(|| key(&mut document, queries, text));
    (first, typed)
}

fn outcome(done: Highlighted) -> &'static str {
    match done {
        Highlighted::Done => "Done",
        Highlighted::Failed(Failure::TooSlow) => "TooSlow",
        Highlighted::Failed(Failure::LongLine) => "LongLine",
        Highlighted::Failed(_) => "Failed",
        Highlighted::Paused => "Paused",
    }
}

fn ms(duration: Duration) -> String {
    format!("{:.1}", duration.as_secs_f64() * 1000.0)
}

fn row(run: &Run) -> String {
    format!(
        "{} | {} | {} | {}",
        outcome(run.done),
        run.calls,
        ms(run.longest),
        ms(run.total)
    )
}

/// The words `MEASURE_WORDS` names, comma-separated, or all of them.
fn measured_words() -> Vec<&'static str> {
    let wanted = std::env::var("MEASURE_WORDS").ok();
    WORDS
        .iter()
        .map(|(word, _)| *word)
        .filter(|word| {
            wanted
                .as_deref()
                .is_none_or(|wanted| wanted.split(',').any(|w| w == *word))
        })
        .collect()
}

/// Prints, for each grammar, its worst crafted body at 64 and 32 KiB in the worker's slices,
/// on the worker's 8 MiB stack, the worst being the one whose longest call is longest; plain
/// code at the cap with a key typed in it; and many blocks at the cap in one view.
#[test]
#[ignore = "a measure, for a release build"]
fn measure() {
    std::thread::Builder::new()
        .stack_size(std::env::var("MEASURE_STACK").map_or(8, |mib| mib.parse().unwrap()) << 20)
        .spawn(measure_on_the_workers_stack)
        .unwrap()
        .join()
        .unwrap();
}

fn measure_on_the_workers_stack() {
    let mut queries = compiled();
    let words = measured_words();
    let worst = match std::env::var("MEASURE_PLAIN_ONLY") {
        Ok(_) => Vec::new(),
        Err(_) => measure_crafted(&mut queries, &words),
    };
    measure_plain(&mut queries, &words);
    measure_many(&mut queries, &worst);
}

/// The sizes measured: the cap first chosen, and the one chosen.
const CAPS: [usize; 2] = [64 << 10, 32 << 10];

/// Prints a line of the measure, to be read.
#[expect(
    clippy::disallowed_macros,
    reason = "the measure is printed to be read"
)]
fn say(line: &str) {
    println!("{line}");
}

/// Each grammar's worst crafted body at each size, with the atoms of each at 64 KiB.
fn measure_crafted(
    queries: &mut Queries,
    words: &[&'static str],
) -> Vec<(&'static str, Vec<&'static str>)> {
    say("Crafted bodies, in 20 ms slices: outcome | calls | longest call ms | total ms");
    say("");
    say("| grammar | KiB | worst atoms | one line | lines of 4 KiB |");
    say("|---|---|---|---|---|");
    let mut worst_all = Vec::new();
    for &word in words {
        for cap in CAPS {
            let run = |queries: &mut Queries, atoms: &[&str]| {
                let text = one_block(word, &crafted(atoms, cap, None), cap);
                sliced(queries, &text, true).0
            };
            // Every atom alone, then pairs of the five worst.
            let mut found: Vec<(Run, Vec<&str>)> = ATOMS
                .iter()
                .map(|&atom| (run(queries, &[atom]), vec![atom]))
                .collect();
            found.sort_by_key(|(run, _)| std::cmp::Reverse(run.longest));
            let top: Vec<&str> = found.iter().take(5).map(|(_, atoms)| atoms[0]).collect();
            for &a in &top {
                for &b in &top {
                    if a != b {
                        found.push((run(queries, &[a, b]), vec![a, b]));
                    }
                }
            }
            found.sort_by_key(|(run, _)| std::cmp::Reverse(run.longest));
            let (worst, atoms) = &found[0];
            let too_slow = found
                .iter()
                .filter(|(run, _)| run.done != Highlighted::Done)
                .count();
            let wrapped = one_block(word, &crafted(atoms, cap, Some(4 << 10)), cap);
            let (lines, _) = sliced(queries, &wrapped, false);
            say(&format!(
                "| {word} | {} | {:?} ({too_slow} of {} not Done) | {} | {} |",
                cap >> 10,
                atoms.concat(),
                found.len(),
                row(worst),
                row(&lines),
            ));
            if cap == CAPS[0] {
                worst_all.push((word, atoms.clone()));
            }
        }
    }
    worst_all
}

/// Plain code at each size: the least of five calls, then in slices with a key typed in it.
fn measure_plain(queries: &mut Queries, words: &[&str]) {
    say("");
    say("Plain code at the cap: one call ms; then in slices, and a key typed in its middle");
    say("");
    say("| grammar | KiB | one call ms | slices | key |");
    say("|---|---|---|---|---|");
    for (word, line) in PLAIN {
        if !words.contains(&word) {
            continue;
        }
        for cap in CAPS {
            let text = one_block(word, &line.repeat(cap / line.len()), cap);
            // The least of five, as other work on the machine only adds to it.
            let one = (0..5)
                .map(|_| {
                    let mut document = Document::new(Language::Org, Rope::from(text.as_str()));
                    let started = Instant::now();
                    let _ = document.highlight(queries, &[], LONG, wall);
                    started.elapsed()
                })
                .min()
                .unwrap_or_default();
            let (first, typed) = sliced(queries, &text, false);
            say(&format!(
                "| {word} | {} | {} | {} | {} |",
                cap >> 10,
                ms(one),
                row(&first),
                typed.as_ref().map_or("-".to_owned(), row),
            ));
        }
    }
}

/// Sixteen blocks of plain Rust at each size in one view, and each grammar's worst body.
fn measure_many(queries: &mut Queries, worst: &[(&str, Vec<&str>)]) {
    say("");
    say("Many blocks at the cap in one view, in slices");
    say("");
    say("| text | blocks | first | key |");
    say("|---|---|---|---|");
    for cap in CAPS {
        let rust = PLAIN[0].1;
        let plain = one_block("rust", &rust.repeat(cap / rust.len()), cap);
        let crafted_all: String = worst
            .iter()
            .map(|(word, atoms)| one_block(word, &crafted(atoms, cap, Some(4 << 10)), cap))
            .collect();
        for (name, text) in [
            ("plain Rust", plain.repeat(16)),
            ("each grammar's worst, 4 KiB lines", crafted_all),
        ] {
            let blocks = text.matches("#+begin_src").count();
            let (first, typed) = sliced(queries, &text, false);
            say(&format!(
                "| {name}, {} KiB | {blocks} | {} | {} |",
                cap >> 10,
                row(&first),
                typed.as_ref().map_or("-".to_owned(), row),
            ));
        }
    }
}

/// A typical line of each grammar.
const PLAIN: [(&str, &str); 22] = [
    (
        "rust",
        "    let value = compute(&input, 42).unwrap_or_default(); // note\n",
    ),
    (
        "emacs-lisp",
        "(use-package foo :ensure t :config (setq foo-bar 42)) ; note\n",
    ),
    (
        "sh",
        "if [ -f \"$HOME/.x\" ]; then echo \"${name:-x}\" | grep -q y; fi # c\n",
    ),
    (
        "toml",
        "key = { version = \"1.2.3\", features = [\"a\", \"b\"] } # c\n",
    ),
    (
        "json",
        "  {\"name\": \"value\", \"n\": 42, \"ok\": true, \"list\": [1, 2]},\n",
    ),
    ("lua", "local x = vim.fn.expand(\"%:p\") -- note about it\n"),
    (
        "dart",
        "    final value = compute(input, count: 42) ?? fallback; // note\n",
    ),
    (
        "swift",
        "    let value = compute(input, count: 42) ?? fallback // note\n",
    ),
    ("python", "value = f(a, count=42) or b  # note\n"),
    ("dockerfile", "RUN compute --count=42 input && b # note\n"),
    ("make", "VALUE := $(call compute,42,$(INPUT)) # note\n"),
    ("just", "value := compute('42', input) / 'b' # note\n"),
    ("js", "const value = items.map((x) => x * 2); // note it\n"),
    (
        "ts",
        "const value: Map<string, number> = new Map(); // note\n",
    ),
    (
        "tsx",
        "const el = <Item key={id} value={x as number} />; // c\n",
    ),
    ("yaml", "  - name: value # comment\n    key: [a, b, c]\n"),
    (
        "html",
        "<div class=\"row\"><a href=\"/x\">link</a></div> <!-- c -->\n",
    ),
    (
        "css",
        ".row > a:hover { color: #fff; margin: 0 4px; } /* c */\n",
    ),
    ("c", "static int value = compute(&input, 42); /* note */\n"),
    (
        "cpp",
        "std::vector<int> value = compute<int>(input, 42); // c\n",
    ),
    (
        "ruby",
        "value = items.map { |x| x * 2 }.select(&:even?) # c\n",
    ),
    ("go", "\tvalue, err := compute(input, 42) // note\n"),
];
