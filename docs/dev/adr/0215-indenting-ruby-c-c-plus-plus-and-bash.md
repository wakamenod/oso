# 0215. Indenting Ruby, C, C++ and Bash

- Status: Accepted
- Date: 2026-12-03

## Context

[ADR 0192](0192-c-c-plus-plus-ruby-and-bash.md) gave C, C++, Ruby and Bash modes, highlighting
and language servers, and left their indentation for an ADR of its own (its Q8): a line keeps
the one before's, `TAB` moves to the next tab stop, and `C-M-\` says "No indentation rules in
this mode". The author writes competitive programming solutions in C++, Ruby and shell, and
reported that Ruby does not indent.

[ADR 0115](0115-indentation.md) indents on the UI thread, at the key, by rules per mode in
`oso_core::indent`: pure functions over the rope with lexers of their own, within a bounded
reach, with no tree (its Q1). [ADR 0164](0164-indenting-the-web-languages-and-go.md) added the
languages of brackets and tags the same way.

## Decision

The author chose on 2026-12-03, through the coordinator, the recommendation of Q1, Q2, Q3 and
Q5; the coordinator chose Q4's recommendation.

| Question | Chosen |
|---|---|
| Q1: which languages, in what order? | All four: Ruby, then C and C++, then Bash, a change each |
| Q2: C and C++'s style? | K&R braces, block indent as Stroustrup's, two spaces by default |
| Q3: `end`, `fi` and their kin typed at a body's indentation? | `RET` reindents the line it leaves |
| Q4: Ruby's lines that go on with a statement? | Lined up as Emacs's ruby-mode does |
| Q5: a C++ namespace's body? | One level in, as cc-mode does |

Each language gets rules of its own over ADR 0115's shared pass, as Rust's, with a lexer that
reads strings, comments and heredocs, and an answer past the reach as ADR 0164's Q6 has it.
The target is what Emacs's own mode writes with its defaults; where they part is listed below.

### Ruby (Q4), as ruby-mode

`oso_core::indent::ruby`, indented as GNU Emacs's ruby-mode does with its defaults
(`ruby-indent-level` 2, SMIE):

- **Blocks:** `def`, `class`, `module`, `do`, `begin`, `case`, and `if`, `unless`, `while`,
  `until` and `for` where an operand can start (not the modifier `x if y`) open a block that
  `end` closes. A block's body goes one level past where it starts, and its `end`, `else`,
  `elsif`, `when`, `in` (in a `case`), `rescue` and `ensure` back there. `def`, `class` and
  `module` start at their statement (`private def f`); `if`, `unless`, `while`, `until`,
  `case` and `begin` written as a value at the keyword (`x = if a` puts the body two past
  `if`); `do` and a block's `{` at their statement, or in a condition at the condition.
  A loop's `do` (`while a do`, on the condition's line or a line it goes on to) opens nothing.
  An endless method (`def f(x) = x`) opens nothing.
- **Brackets:** a `(`, `[` or hash `{` that ends its line takes its elements one level past
  its line (or past the condition or command it follows, as `if foo(` and `puts foo(`), and
  its closer back there; one with more after it lines its elements up with the first and its
  closer with itself.
- **A statement that goes on** (the code line before ended with an operator, `,` or `\`):
  its line lines up with the statement's value, past its `=`, a condition's keyword or a
  command's name (`attr_reader :a,` then `:b` under `:a`); with none, one level past the
  statement after an operator, at the statement after a `,`. A chain's `.call` and a
  ternary's branches go one level past the value. A string joined with `\` lines up with the
  string before it. In a bracket, such a line lines up with the elements.
- **Kept:** a line inside a string, a `%` literal (`%w[...]`), a regular expression, a
  heredoc's body or terminator (`<<~A`, `<<-A`, `<<A`, quoted, several on a line), an
  `=begin` comment, and after `__END__`.
- **The lexer** tells a regular expression from a division, a `?a` character from a ternary,
  a `%` literal from a remainder and a heredoc from `<<` by what comes before (an operand, or
  a command's name then a space), and a keyword from a method name (`x.class`), a symbol
  (`:end`) or a hash's key (`if:`). A regular expression where only an operand can start may go
  on past its line, as one with the `x` flag does.
- **Anchors:** `def`, `class`, `module`, `require`, `require_relative` and `end` at column 0.

Where oso parts from ruby-mode, mostly where Emacs is inconsistent:

- A comment line goes where a code line there would; ruby-mode lines a comment up with the
  code line after it, so one just before `else`, `rescue` or `end` differs.
- `for x in y do` opens one block; ruby-mode reads its `do` as a block's and indents the body
  past it.
- After a `rescue` modifier (`x = y rescue nil`), and after `alias a= b=`, the next line starts
  afresh; ruby-mode goes on with the statement.
- An `if` written as an argument (`puts(if a`) has its body one level past `if`.
- Not followed: ternaries nested over lines stack in ruby-mode and not here; a `\` after a
  method's name (`foo.bar \` then its arguments) goes on as any statement here; `and` and
  `or` at a line's end line the next up with the condition here.

### C and C++ (Q2, Q5), as cc-mode

`oso_core::indent::c` and `cpp`, a dialect of ADR 0164's `nesting` lexer (as built, rules of
their own: see "Step 2, as built"), at two spaces by default (Q2):

- Braces by block indent, K&R: a block's `{` at its statement, never half a level in as GNU
  style writes; a braceless body of `if`, `for`, `while`, `else` or `do` one level in, once.
- `case` and `default:` with their `switch`, statements one level past; `public:`,
  `private:` and `protected:` with their `class` or `struct`; a namespace's body one level in
  (Q5); a lambda's body one level past its line.
- An argument list that goes on lines up with its first argument after `(`; one whose `(` ends
  its line one level past its line. A statement that goes on one level past its first line,
  once. The line after `template <...>` starts afresh.
- A preprocessor line at column 0, and the lines a `\` continues keep their indentation.
- The lexer reads strings, characters, `//` and `/* */`, C++'s raw strings (`R"x(...)x"`) and
  digit separators (`1'000'000'007`).

### Bash, as sh-mode

`oso_core::indent::bash`, at two spaces, as ADR 0192 has it (sh-mode's default is four):

- `if`, `then`, `elif`, `else` and `fi`; `for`, `while`, `until` and `select` with `do` and
  `done`; `case`, its patterns one level in and their commands and `;;` two; a function's
  `{`, a group's `{`, a subshell's `(` and `$(` over lines.
- A line after one that ends with `\`, `&&`, `||` or `|` one level in, once (as built,
  as sh-mode lines them up: see "Step 3, as built").
- Kept: a heredoc's body (`<<EOF`, `<<-EOF`, quoted), and a string over lines. `#` starts a
  comment only at a word's start; a keyword counts only where a command starts.

### Keys (Q3)

- **`TAB` and `indent-region`** reindent by these rules, as in Rust; a typed `}`, `)` or `]`
  first on its line reindents it; `RET` between `{|}`, `(|)` or `[|]` opens a line between.
- **`RET` reindents the line it leaves (Q3)** when the text on it before the cursor starts with
  a closing word, so `end` typed at the body's indentation goes back to its block, as Emacs's
  `electric-indent-mode` reindents it: in Ruby `end`, `else`, `elsif`, `when`, `in`,
  `rescue` and `ensure`; in Bash `fi`, `done`, `esac`, `else`, `elif`, `then`, `do` and
  `;;`. Only with `electric-indent-mode` on; a line the rules keep (a heredoc's) stays. It is
  part of `RET`'s undo step, and its line is read within the budget of `RET`'s new lines,
  one command's.

### Defaults (Q2)

Two spaces in Ruby and Bash, as ADR 0192 has them; two spaces in C and C++ (from step 2).
`[modes.<mode>]` and EditorConfig override them as before.

## Changes to accepted ADRs

Each passage stays in its ADR as written; what holds now follows it. The status of each ADR
named gains `amended by 0215`.

- [ADR 0115](0115-indentation.md), "`RET` (Q3) ... The line left is not reindented": in Ruby,
  and in Bash from step 3, a line left that starts with a closing word is (Q3).
- [ADR 0164](0164-indenting-the-web-languages-and-go.md), "Past the reach (Q6)", "In these
  languages": and in Ruby, C, C++ and Bash as each step lands, by their openers and closing
  words.
- [ADR 0192](0192-c-c-plus-plus-ruby-and-bash.md), "Indentation until rules come (Q8): a
  line keeps the one before's, as in ADR 0138's modes, at two spaces in Ruby and Bash and four
  in C and C++": each language has the rules above as its step lands, and C and C++ default
  to two spaces from step 2.

## Consequences

- Ruby, C++ and shell indent as the author's Emacs did, and `C-M-\` reindents them.
- Three more lexers of hand-written rules to keep. Ruby's grammar is hard to read without a
  parser; a construct the rules do not know (a heredoc inside an interpolation, a `/` after a
  local variable and a space, read as a regular expression as Ruby warns) indents by the
  bracket and block rules and stays as typed when it is not reindented.
- A file written by another style keeps it until reindented: `TAB` on a line answers the
  rules' column.
- An anchor is found by its line alone, as ADR 0115's are in Rust: a heredoc's body, an
  `=begin` comment or text after `__END__` with `def` or `end` at column 0 is read as code
  when the pass starts there, so `TAB` or `RET` on a line below it in the same body may
  reindent it. The change shows and is undone as any edit.
- Where what is inside a heredoc is unsure, the rules move no line that could end one
  (Ruby and Bash). A pass that starts at an anchor past the buffer's start has not seen
  what came before it, so a line there that is one word, other than a keyword or reserved
  word, keeps its indentation: `TAB` on it from there does nothing, and `indent-region`
  from the buffer's start reindents it as ever. Past 16 heredocs waited for at once, or a
  terminator longer than the 64 bytes kept, every line after keeps its indentation until
  the pass starts afresh.
- A heredoc's body starts and ends where Bash and Ruby read it. In Bash: one named in a
  command substitution in a `"` or `` ` `` string's text; a body that starts after the line
  a `\` joins to the line naming it; a body's line that a `\` joins to the next, under an
  unquoted terminator; a terminator compared as written, a `\r` and all. In Ruby: a bare
  terminator in lower case; one named in an interpolation; a body that starts on the next
  line though a string goes on past it. Where the lexer would have to read more than it
  keeps to tell, as past 32 command substitutions open in a string or a string in one that
  goes on past its line, every line after keeps its indentation until the pass starts afresh.

## Alternatives considered

- **A tree-based indenter** (`indents.scm` over the worker's tree): ADR 0115 Q1 ruled it out;
  the grammars' C runs on the worker only.
- **Ruby only, or Ruby and C++** (Q1): the author writes shell too.
- **C and C++ at four spaces, or GNU style** (Q2): cc-mode's default is GNU, which no file of
  the author's uses; the author's C++ is two spaces, K&R.
- **Reindenting on the closing word's last letter**, as ruby-mode's
  `electric-indent-functions` (Q3): typing `ending` would move the line back and forth.
  Reindenting on both was the third option.
- **One level in for every line that goes on** (Q4): RuboCop's `indented` style, not
  ruby-mode's.
- **A namespace's body at column 0** (Q5): clang-format's default, not cc-mode's.

## Steps

1. Ruby: the rules, `RET`'s reindenting of the line it leaves, and the editor's keys.
2. C and C++: the `nesting` dialect (as built, rules of their own), and the two-space
   default.
3. Bash: the rules, and its closing words for `RET`. Its default stays two spaces (ADR 0192).

## Step 1, as built

- **Where the code lives:** `oso_core::indent::ruby` (the rules: blocks, brackets, the
  statement at hand and how a line starts), `indent/ruby/scan.rs` (reading a line), and
  `scan/words.rs` and `scan/literals.rs` (its keywords and its literals). New
  public item: `indent::ruby`. `Mode::indent_rules` names it for Ruby; the editor's
  `reindenting` takes Ruby, `RET` opens a line between Ruby's brackets, and
  `Editor::newline` reindents a line left that starts with a closing word before its breaks
  (`indent::ruby_starts_with_closing_word`, crate-private).
- **Tests:** a fixture of Ruby as Emacs 32's ruby-mode indents it reindents to itself, and so
  does it with every line flush left (`indent/ruby_tests/emacs.rb`); the differences above;
  new lines; kept lines; heredocs; literals; methods; a loop's `do`; tabs; the answer past the
  reach; crafted lines; the keys in the editor (`TAB`, `indent-region`, `RET` after `end`,
  `else` and `when` and its undo, `RET` between brackets, typed closers); Ruby's tokens in the
  random-text property tests.
- **Checked against Emacs:** reindented from flush left, 177 files of Ruby's standard library
  (35,660 lines) differ from ruby-mode in 572 lines, all of them the differences above or
  lines where ruby-mode itself goes wrong (it loses its place after `alias a= b=`, `def a= v`
  or `$~`, and puts `begin` after `a, b =` with the statement but after `a =` a level in);
  the author's own Ruby (3,840 files, 18,373 lines) in 3 lines of one file, an `if` written
  as an argument.
- **Measured** with `cargo run --release -p oso-core --example text_perf -- indent`, on the
  author's Mac, 2 MiB of Ruby as ruby-mode writes it: `RET` at one cursor p50 / p99 / max
  1.8 / 3.6 / 8.1 µs, at 1000 cursors 1.8 ms, every line 17 ms (126,702 lines). Crafted, one
  `RET`, p50: 2 MiB of `do |x|` lines 29 µs; a 64 KiB line of `puts /a` 149 µs, of `/[/,`
  353 µs, of `+` 247 µs, of `a ` 763 µs, of `<<~A` 562 µs, of `end` under 300 open `(`
  132 µs.

## Step 2, as built

- **Rules of their own, not a `nesting` dialect:** cc-mode's bodies without braces, an
  `else` that goes with the innermost `if` it belongs to, a `do`'s `while`, labels, a
  constructor's initializers and a statement that goes on need state per statement, which
  ADR 0164's lexer does not keep. C and C++ share one lexer, `C<CPP>`; C++ adds raw
  strings, access labels, namespaces, `class`, templates and lambdas. Bodies without braces
  nest, as cc-mode's do: `for (...) if (a) b;` puts `b` two levels in, not "once".
- **Where the code lives:** `oso_core::indent::c` (statements, brackets and bodies kept open),
  `indent/c/answer.rs` (where a line goes), `c/scan.rs` (reading a line's tokens and the heads
  of statements), `c/scan/literals.rs` (strings, raw strings, comments and lines a `\` goes
  on to), `c/braces.rs` (what a `{` opens and its `}` ends) and `c/line.rs` (labels, and the
  answer past the reach). New public items: `indent::c` and `indent::cpp`.
  `Mode::indent_rules` names them for C and C++ (a `.h` file is C++, as ADR 0192 has it);
  the editor's `reindenting` takes them, and `RET` opens a line between their brackets.
- **Shared with the other modes:** `pass::Columns`, the columns of a line's bytes, moves from
  Ruby's lexer to `indent/pass/columns.rs`. `Head` tells whether a line starts at its column
  0 (`is_flush`), so a comment there stays, as cc-mode leaves it; and it holds 64 bytes of a
  line, not 16, so a `goto`'s label with a long name is told by its `:`. Every mode reads the
  longer head: measured before and after on the same build, the rows of the other modes stay
  within noise, and those that reindent every line of a file (every line, `indent-region`)
  take 1–8% longer. What the answer past the reach reads of a new line stays 80 bytes, so
  a fallback draws on the reserve as before.
- **Anchors, as in Rust and Ruby:** a line at column 0 that starts with `}` or a word a
  declaration starts with (`int`, `static`, `void` and their kin) is an anchor by its line
  alone. Inside a raw string, a `/* */` comment or a macro's lines that `\` goes on to, such
  a line is read as code when the pass starts there, so `TAB` on a line below it in the same
  string may reindent that line; `indent-region` from above the string keeps it.
- **What cc-mode does that the decision did not name**, found by indenting probe files in
  Emacs 32: a `)` on its own line goes one level past its opener's line, as the arguments
  do; a `{` on its own line goes with its statement after a control's head, but one level in
  for a member function in a class and for a brace list after `=` in a function; a brace
  list in brackets closes a level past its line for each bracket; a line starting with `,`
  among a constructor's initializers lines up with the `:`; a `goto`'s label goes with its
  block's `}`; `case 2: {` closes at the `case`; a `/* */` comment's lines go under the line
  before when it started with stars, its first under the `*` of `/*`, text under the text
  after `/*`, and a closing `*/` after text under the `/`; but a line there that does not start with
  `*` goes as far as the line the comment opens on, as in every mode (ADR 0115; the author,
  2026-12-26), where cc-mode lines it up, and only a new one goes so; an ideographic space is a space.
  A compound literal's `(T) {` opens a list, not a lambda: a lambda's parameters follow `]`.
  Qt's `signals:` and `private slots:` are access labels too.
- **Where the rules part from Emacs on purpose:** after a macro's call with no `;`, the
  next line starts a statement, where cc-mode reads it as going on and indents everything
  after it one level further; an old-style C function's parameter declarations go with its
  head, not one level in; the lines a `\` goes on to keep their indentation, and their `\`
  stays where it is, where cc-mode moves it to a column; a `//` comment line that goes on
  from a comment at the end of the line before goes where code would, where cc-mode keeps it
  under that comment when it is already there.
- **Tests:** fixtures of C++ and C as Emacs 32's cc-mode indents them in the Stroustrup
  style at two spaces reindent to themselves, and so do they with every line flush left
  (`indent/c_tests/emacs.cpp`, `emacs.c`); the differences above; new lines; kept lines;
  comments; braces, `extern` and compound literals; tabs; the answer past the reach; template
  brackets past the depth kept; the deepest column; crafted lines;
  the keys in the editor (`TAB`, `indent-region`, `RET` after openers and between brackets,
  typed closers, the two-space default); C++'s tokens in the random-text property tests.
- **Checked against Emacs:** reindented as is and from flush left, 255 files of C and C++
  vendored by crates this repository builds (62,612 lines; c-mode for `.c`, c++-mode for the
  rest) differ from cc-mode in 380 lines of 21 files: 306 after macros' calls with no `;`,
  60 old-style parameter declarations, 7 in one file's conditions whose lines start with
  `) && (`, 5 comments that go on from a line's end, one argument whose line starts with a
  `/* */` comment and one line after an inline assembler block. The author's own C++ (3,098
  files, 61,678 lines) differs in 4 lines of one file, unfinished code with no `;`.
- **Measured** with `cargo run --release -p oso-core --example text_perf -- indent`, on the
  author's Mac, 2 MiB of C++ as cc-mode writes it: `RET` at one cursor p50 / p99 / max
  1.1 / 3.2 / 29 µs, at 1000 cursors 1.2 ms, every line 19 ms (156,047 lines). Crafted, one
  `RET`, p50: 2 MiB of `f() {` lines 47 µs and of `if (a)` lines 48 µs; a 64 KiB line of `(`
  372 µs, of `if (a) b; else` 296 µs, of `R"a(` 37 µs.

## Step 3, as built

- **Rules of their own:** `oso_core::indent::bash`, a lexer of its own, as Ruby's: sh-mode's
  layout hangs on which word starts a command, a case's patterns, the line a block's first
  word is on and the operators a statement goes on after, which ADR 0164's lexer does not
  keep. Zsh's files, which ADR 0192 gives Bash's mode, take the same rules.
- **Where the code lives:** `indent/bash.rs` (blocks and brackets kept open, where a line
  goes), `bash/scan.rs` (reading a line's tokens: words, operators and brackets),
  `bash/scan/words.rs` (reserved words where a command starts, and a case's patterns),
  `bash/scan/literals.rs` (quotes, `$'`, `$(`, `$((` and `${`, heredocs' terminators and
  redirections), `bash/bodies.rs` (where heredocs' bodies start and end) and `bash/line.rs`
  (reserved words read from a line alone: anchors, the answer past the reach, and `RET`'s
  closing words, which the editor reads through the crate's
  `indent::bash_starts_with_closing_word`).
  New public item: `indent::bash`. `Mode::indent_rules` names it for Bash; the editor's
  `reindenting` takes it, `RET` opens a line between `{|}` and `(|)`, and `RET` reindents a
  line it leaves that starts with `fi`, `done`, `esac`, `then`, `elif`, `else`, `do` or `;;`.
- **What sh-mode does, found by indenting probe files in Emacs 32** (the author's Emacs maps
  shell scripts to `bash-ts-mode`, which indents with sh-mode's rules): a line after `\`
  lines up with the command's first argument (`cmd --a \` puts `--b` under `--a`), or with
  none, goes one level past the command; a line after `&&`, `||` or `|` goes one level past
  its statement, one more each time the operator at a line's end changes, but from `|` to
  `&&` or `||`, while one that starts with an operator stays with the lines before it; in a
  condition of `if`, `while` or `until` such a line goes two levels past the word, or one
  past its test's `[` or `[[`; a body with more after `then`, `do`, `else`, a pattern's `)`
  or `{` on its line lines up with it, and that `{`'s `}` goes under the `{`; a block after
  `;` on a line starts where its word is (`x=1; if a; then`); lists in `=( )`, `$(( ))` and
  `${ }`, and a `$( )` or `( )` with more after its opener, line up with the first after
  the opener; a `\` after `;` or `then` goes on with nothing.
- **Where the rules part from Emacs on purpose:** a `$(`'s `)` on its own line goes back to
  the line the `$(` is on, where sh-mode puts it under one of the line's words, which one
  changing with the line; a `for`'s words after `\`, and a command after assignments
  (`CC=cc \`), go one level past the line, where sh-mode lines them up with a word it
  chooses by rules it does not keep the same; a `\` at the end of a comment goes on with
  nothing, as Bash reads it, where sh-mode reads the next line as going on.
- **Anchors:** a line at column 0 that starts a function (`f() {`, `function f`) or closes a
  block at the top (`}`, `fi`, `done`, `esac`) is an anchor by its line alone. In a
  heredoc's body or a quoted string, such a line is read as code when the pass starts there,
  as Ruby's and C's anchors are; a line of one word that is not a reserved word then keeps
  its indentation, as in Ruby (see Consequences).
- **Bounds:** blocks and brackets past ADR 0115's depth are counted, not kept, and no word
  read past it changes a frame kept; at most 16 heredocs are waited for at once and 64 bytes
  of a terminator kept. Past either, or after a terminator that goes on past its line, the
  lexer cannot tell where a body ends, and every line after it keeps its indentation until
  the pass starts afresh. Each frame kept holds
  where the innermost frame of each kind is, so a closing word, `;;`, `}` and `<` find their
  frame without a search through the stack: one such token after 256 frames costs what it
  costs after one.
- **Tests:** a script as Emacs 32's sh-mode indents it at two spaces reindents to itself,
  and so does it with every line flush left (`indent/bash_tests/emacs.sh`); the differences
  above; new lines; operators and backslashes; bodies that line up with their opener's line;
  strings, heredocs and comments; tabs; the answer past the reach; brackets past the depth
  kept; the deepest column; crafted lines; the keys in the editor (`TAB`, `indent-region`,
  `RET`'s closing words, `RET` between brackets, typed closers); Bash's tokens in the
  random-text property tests.
- **Checked against Emacs:** reindented as is and from flush left, 104 shell scripts vendored
  by crates this repository builds and this repository's own (8,702 lines) differ from
  sh-mode in 28 lines of 11 files: 8 in `for`'s word lists, 8 after assignments before a
  command, 8 in one project's pipelines on a `then`'s line, and 4 alone (a `;;` after a
  command whose quotes hold `\(`, a comment's `\`, a subshell's `) \`, a tab kept at the
  same column). The author's own scripts (26 files, 61 lines) do not differ.
- **Measured** with `cargo run --release -p oso-core --example text_perf -- indent`, on the
  author's Mac, 2 MiB of Bash as sh-mode writes it: `RET` at one cursor p50 / p99 / max
  1.0 / 2.2 / 12 µs, at 1000 cursors 0.9 ms, every line 11 ms (128,536 lines). Crafted, one
  `RET`, p50: 2 MiB of `f() {` lines 0.5 µs and of `if a; then` lines 42 µs; a 64 KiB line
  of `$(` 189 µs, of `a &&` 167 µs, of `<<a` 106 µs, and after 256 open frames of `;;`
  177 µs and of `};` 234 µs.
