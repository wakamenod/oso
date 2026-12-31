# 0378. OCaml

- Status: Accepted (the author, 2026-12-30), with the answers below. Steps 1 to 4, 6 and 7 are built.
- Date: 2026-12-30

## Context

The author asked for OCaml: colours by tree-sitter, and a language server. A `.ml` file opened in Fundamental mode.

Some things in OCaml do not fit oso's rules as they are:

- **Comments nest and have only a block form,** `(* *)`, and a string in one is read as a string: `(* "*)" *)` is one comment. `(*)` starts a comment too: the operator is `( * )`.
- **A mark means more than one thing.** A `'` may stand around a character, end a name (`x'`) or start a type variable (`'a`). A string may be written `{id|…|id}`.
- **Words are brackets:** `begin`, `struct`, `sig` and `object` with `end`, and `do` with `done`.
- **`let` starts an item of a structure and also a part of an expression** (`let … in`).
- **An implementation and its interface are two files,** `tide.ml` and `tide.mli`, of nearly one language.

What is said here of the grammar and the server was read in their sources on 2026-12-30, before either was run.

- **`tree-sitter-ocaml` 0.26.0** (MIT) has a grammar for implementations and one for interfaces, which share a scanner written by hand.
- **`ocaml-lsp-server`** (ISC; its program is `ocamllsp`) is the language server. Each release is for one version of the compiler, so each opam switch has its own. It builds nothing, but it runs
  a project's own compile-time programs (ppx) from `_build` when it checks a file that uses one.

## Decision

- **`Mode::Ocaml`,** `OCaml` in the modeline, `ocaml` in the configuration, for `.ml`, `.mli` and `.ocamlinit`, and for a script whose first line runs `ocaml` or `ocamlrun`.
  `ocaml-mode` sets it by hand (reach `Look`). To a server an `.mli` file is `ocaml.interface`, and the others `ocaml`.
  - dune's and opam's files stay Fundamental until step 6, and `.mll` and `.mly` until step 7: they are other languages.
  - `.mlx`, `.re`, `.rei`, `.ocamlformat`, `.ocp-indent` and `.merlin` stay so.
- **Comments:** `M-;` writes `(*  *)` with the cursor between. On a region each line gets its own pair, as in CSS ([ADR 0224](0224-comment-commands.md)).
- **Pairs:** `(`, `[`, `{` and `"`, not `'` nor `` ` ``, which starts a variant (`` `Red ``). **`*` typed between a `(` and a `)` makes `(* | *)`,** in OCaml only,
  and not in a string.
- **Moves by expression** know a character (`'('`, `'\''`) from a name's `'` and a type variable's, read `{id|…|id}` as one string, and take the words above for brackets.
  A part of a word is none, nor is a word in a comment or a string. No other language has this yet, not even Ruby for its `do` and `end`.
- **Moves by defun** stop at an item of a structure or a signature: `let`, `and`, `type`, `module`, `exception`, `external`, `class` and `val`. An `open` and an `include` are none, as imports are none in other languages.
  - A line at the line's start is an item's. One further in is if what holds it, told by the indentation, is a `struct` or a `sig`. A line that ends in `in` is none.
  - Each `and` is a defun of its own.
  - An item ends before the next, before what holds it ends, or after a `;;`. Its attributes below it (`[@@deriving …]`) are part of it. The comment just above goes with it, and one just below
    if a blank line follows that, as the documentation of a `val` may stand there.
  - Until a file is highlighted, the text of a comment or a string over several lines may be taken for code, and `C-M-h` leaves out a comment above that has several lines.
- **`C-c C-a` goes from `tide.ml` to `tide.mli` and back** (`ocaml-find-alternate-file`, reach `Person`), by the name alone, in the same directory. It asks no server and needs no trust. A file
  that is not there is not made: the echo area says so. The key is bound in OCaml buffers only.
- **Icon:** the language's logo, Devicon's `ocaml-plain`, in orange, as Rust, HTML and Swift have.
- **Two columns a level,** as `ocamlformat` writes. `[modes.ocaml]` and EditorConfig change it.
- **The body of a `match` arm goes four columns in from its `|`** when it starts on its own line (step 3).
- **Colours by both tree-sitter grammars, from a repaired copy in `patches/`** ([ADR 0157](0157-highlighting-html-css-json-and-yaml.md)), if they pass a trial. The copy bounds nested comments and keeps string
  names whole.
- **The server starts when a file is opened, in a trusted project alone,** as every server. `security.md` says what trust then allows.
  - **A trusted project's own switch comes first:** its `_opam/bin` is first in the `PATH` of this one server, as the server there is the one for the project's compiler. This
    amends [ADR 0047](0047-process-spawning-and-restart-handoff.md), whose rule keeps a project's directories out of every child's `PATH`.
- **Runs and tests** as [ADR 0361](0361-running-builds-and-tests.md) has them, for dune.

### Steps

1. The mode, names, comments, pairs, moves, `C-c C-a` and the icon.
2. Colours, the outline, and fences and Org blocks tagged `ocaml`.
3. `RET`, `TAB` and `DEL`.
4. The server.
5. Runs and tests.
6. A small mode for dune's files and opam's.
7. `.mll` and `.mly`.

## Answers

All by the author, 2026-12-30.

- **Colours:** both grammars, as a repaired copy, if the trial passes.
- **Under a `match` arm:** four columns.
- **Other files:** dune's and opam's, and also `.mll` and `.mly`, last.
- **The project's own switch:** yes, for this one server, in a trusted project.
- **The icon:** the logo in orange, as its own.
- **The trial's programs** may be fetched and built, in a scratch directory.

## Consequences

- Code in another style than `ocamlformat`'s moves when it is reindented, about one line in seven of the compiler's own. `C-M-\` and `[save] indent` are not for such a file.
- Until a file is highlighted whole, what is an item is told by the indentation, so in code that is not indented a `let … in` over several lines at the line's start is taken for an item.
- `Mode::Ocaml`, `sexp::Table::Ocaml`, `Icon::Ocaml`, `Language::Ocaml`, `Language::OcamlInterface`, `Language::for_file` and `indent::ocaml` join the public API.

## Step 2 as built (2026-12-30)

- **The grammars passed their trial.** Of the 3,915 files of OCaml 5.5.2 and dune 3.25.0, 22.7 MB, 3 were read with an error: two templates that a script fills in, and a test of dune's that is wrong
  on purpose. It was tried on macOS (arm64) alone.
- **oso builds them from its own copy** (`patches/tree-sitter-ocaml`), which bounds nested comments and keeps string names whole. The copy is the whole release, with a third grammar, for a type alone, that oso
  does not use and that is not in the program: 67 MB in a checkout, and 3.1 MB for a clone.
- **The program is 9.0 MB bigger:** 78.0 MB after 69.1 MB, a release build for macOS (arm64).
- **The file's name tells the grammar** (`Language::for_file`): the interface's for `.mli`, in any letter case, and the implementation's for all others and for text with no file. A file that is
  saved or moved to such a name is read anew.
- **Colours** as other languages have them: a name bound with parameters or to a `fun`, or a `val` of a function's type, is a function's, and other names, modules in a path and operators are plain. Attributes and extensions (`[@@deriving …]`,
  `let%test`) are macros' but for the code in them.
- **The outline** has the items of structures, signatures and objects, each `and` as one of its own, but no `open` or `include`, and nothing that a `let … in` defines. They are found
  by one walk down the tree, with no query: to look around a match takes steps from the root, and the time would grow by the square of the depth.
- **The moves by defun** go by the tree once a file is highlighted whole. The comment just below an item is still found by its lines, as the tree does not say whose it is.
- **In fences and Org blocks** `ocaml` and `ml` name the language, by the grammar of implementations.

## Step 3 as built (2026-12-31)

By rules of oso's own, as other languages have them ([ADR 0115](0115-indentation.md)). They read the text, not the tree, and ask no formatter.

- **An arm's body follows the arms already in its `match`** (the author, 2026-12-30): two columns in from the `|` where they have two. A new `match` gets four. With another level in `[modes.ocaml]` it is one level or two.
- **What a word opens** (`=`, `then`, `struct`, `do` and their kin) goes one level in from the start of its construct. What follows `in` goes under the `let`, and what follows `;` under the statement.
- **After `if … then … else` on one line,** an early way out, the next line keeps the column. After an `else` that starts its line it goes one level in.
- **After `>>= fun x ->` the column stays,** so that a chain does not walk to the right.
- **After what may be complete `RET` keeps the column,** as nothing in OCaml ends a statement for sure. Text after the cursor goes on with it, one level in.
- **`RET` puts right the line it leaves** if that starts with `|`, `;`, `end`, `done`, `in`, `do`, `then`, `else`, `with` or `and` ([ADR 0215](0215-indenting-ruby-c-c-plus-plus-and-bash.md)). Typing the word moves nothing; a typed `)`, `]` or `}` does.
- **`DEL` deletes** as everywhere: the rules give one place, not several as Haskell's do.
- **A line keeps its indentation** in a string, where a generated file says what its lines come from (`# 12 "parser.mly"`), and where more is open than the rules keep, until the next item at the line's start. A comment's
  lines move with the line it opens on.
- **The first arm or constructor with no `|`** goes two columns in from where the others have theirs, so that all their names line up.
- **Tried on real code,** by reindenting whole files. The plan's limit was that at most 5 lines in 100 move in code that `ocamlformat` wrote, with dune and the compiler's `lambda/` as samples.
  - dune 3.25.0: 1.1 of 175,729 lines in 100. `RET` alone puts 82 % of the lines where they stand; keeping the column gives 59 %.
  - `lambda/`: 10.9 in 100, over the limit. It was the wrong sample: its `.ocamlformat` has `disable=true`, and `.ocamlformat-enable` names `matching.ml` alone. That file: 4.0 in 100.
  - All of the compiler: 14.3 in 100. It is formatted by hand, in several styles.
  - A second run moves no line in any file.
- **What still moves,** by the most frequent causes in the compiler, no one of which makes up more than a sixth in `lambda/` or a tenth in all of it. Other styles, which no one rule can meet: four columns a level, the body
  of a `fun` most of all; `|` below the `let` of a `let f = function`, or further in than its `match`; `struct`'s and `object`'s contents at the line's start.
  Limits of the rules: arms of two and of four columns in one `match`, where all follow the first; the body of a `(fun x ->` that starts its line, three columns in from the bracket as in dune, where others write two; and
  the contents of `module M : sig`, which `ocamlformat` puts further in within a `.ml` file.

## Step 4: the server (2026-12-31)

- **oso has an entry for `ocamllsp`,** for `.ml` and `.mli` files. In a trusted project it is the one in `_opam/bin` in the root, else the one from `PATH`.
- **The one in `_opam/bin` starts with that directory first in its `PATH`,** and nothing else of the project. It finds `dune`, `ocamlformat` and `ocamlformat-rpc` by name, so without this it says "dune binary not found" and marks
  correct code as wrong. No caller can name a directory: it is always the one the program itself is in.
  - `_opam` and its `bin` must be directories in the root, this user's, that no one else can change, and `ocamllsp` must lead to a regular file inside the root. This is looked at before each start. If it fails, `*LSP*` says why, and the server from `PATH` starts with the `PATH` of
    any other. The other programs there are not looked at one by one.
  - An `_opam` that is a link out of the project, as `opam switch link` makes, is not used. On Windows none is, as oso reads no owners there. A worktree with no `_opam` is not given its main repository's.
- **`OPAM_SWITCH_PREFIX` is not set.** The plan the author agreed to on 2026-12-31 set it to the project's `_opam`. It was dropped after the trial: alone it did not help, and beside the `PATH` it changed nothing that was tried, on the server alone and not on builds.
  dune takes the folder of libraries from it; without it dune uses ocamlfind's, or the `lib` beside the compiler it finds in `PATH`, as its source says. The server asks dune only for what a build has written already, so nothing is lost where oso starts the server alone. `OCAMLLIB`, `OCAMLPATH` and
  `CAML_LD_LIBRARY_PATH` are not passed on, as before: with the first set to a wrong folder, the server could check no file outside a dune project.
- **Tried in a sandbox,** `ocamllsp` 1.28.1 with OCaml 5.5.2 and dune 3.25.0, on macOS (arm64) alone:
  - Opening a file runs `dune ocaml-merlin` and, where the project has them, its compile-time programs (ppx) from `_build`. The server built nothing, changed no file of the project and tried no network.
  - A small project takes 30 MB in all. A file of 8,456 lines takes 215 MB. Diagnostics come 0.3 to 0.4 s after an edit.
  - Before the first `dune build` the server marks each other module as unbound, and says to run it.
  - Two worktrees did not disturb each other, nor did a `dune build` beside the server.
- **A worktree in `.claude/worktrees` of its main repository** is told to dune as its own root, by `DUNE_ROOT` (mended on 2026-12-31). As first built, the server did not work there: it said "No config found" for each file and marked other modules
  as unbound, also after a build. dune takes the outermost directory above with a `dune-workspace`, else with a `dune-project`, and passes over names that start with `.` or `_`, so the worktree was in no build.
  - It is given only where dune's root is above the project, such a name lies between the two, and the project has a `dune-project` or `dune-workspace` in its own root. In a worktree under other names dune builds it with the main tree, which works. The files are
    looked for by name before each start, and none is read.
  - In such a worktree a plain `dune build` fails, though the server advises it. `dune build --root .` works.
  - **Not covered:** a project whose `dune-project` lies deeper than its root, and one that tells dune by `(dirs …)` to pass over other names.
  - Tried in the sandbox, on the server alone: `DUNE_ROOT` mends it, for a project vendored in the worktree too. A `.` in place of the path does not do for that one, and one root for two projects side by side breaks both.
- **Where it hangs:**
  - **A compile-time program that never ends** stops all answers, and they do not come back when the text is right again. `lsp-restart` then helps, but only once the text is right. This was tried in oso too, on 2026-12-31.
  - **Formatting a large file** gets no answer if the project's `.ocamlformat` asks for another version of `ocamlformat` than is installed. oso gives up after 30 s, and hover works meanwhile. In a small file the server says what is wrong.

## Step 5a: builds (2026-12-31)

- **The switch's `dune` runs a trusted project's builds and tests,** with `_opam/bin` first in its `PATH`, as the server has it (the author, 2026-12-31). It is checked as `ocamllsp` is, right before each start. Still no caller can name a directory, and only these
  two programs are started so.
- Unlike the server's, a switch that fails a check has no other in its place. ADR 0361, steps 10a and 10b, has the rest.

## Step 6 as built: dune's files (2026-12-31)

- **`Mode::Dune`** is for `dune`, `dune-project`, `dune-workspace`, that with an ending of the project's own (`dune-workspace.dev`), `dune.inc` and `*.dune`. `dune-mode` sets it by hand (reach `Look`).
- **`oso_core::dune` reads it line by line,** as `oso_core::cabal` reads Cabal's files, with no grammar and no new dependency. The two grammars there are were a few weeks old. The colours, the outline and the
  indentation share the reader. It knows no list of stanzas or fields, as each version of dune has more, and says of none that it is unknown.
- **Colours:** a stanza's first word, the first word of a list in it, words that start with `:`, `%{…}` (in strings too), strings and comments. The first word of an inner list is a field, which oso's themes draw as text, as in the other languages (the author, 2026-12-31). `;` starts a comment, and there is no other.
- **A `(` at the line's start opens a stanza,** whatever is still open, so a bracket that is not closed spoils the colours and the outline of its own stanza alone. Indentation counts every bracket.
- **The outline names a stanza by its first word and the element after it,** as they stand (the author, 2026-12-31): `library (name tide)`, `rule (alias runtest)`, `lang dune 3.0`. A comment between the two is not shown.
- **A line in a list goes one column in from the innermost open bracket,** as `dune format` writes. There is no setting for it, as `dune format` has none: an `.editorconfig` that gives the project two columns does not
  change it, and the configuration's report says of an `indent-size` in `[modes.dune]` that there is none to set. A line that starts with `)` stands under its bracket, but the new line of a `RET` goes one column in also before the `)` of a typed pair. A string over lines keeps its indentation, and past the first 64 KiB a line keeps the column of the line before.
  - **Tried on dune 3.25.0,** by reindenting whole files. Without its tests: 128 files, of whose 1,557 lines in lists 25 move (1.6 %), all in 6 files that do not go one column in themselves. With its tests alone: 1,755 files, 146 of 6,095
    lines (2.4 %). A second run moves no line.
- **Its files have OCaml's icon** (the author, 2026-12-31).
- **A `dune` file in OCaml's syntax** (it starts with `(* -*- tuareg -*- *)`) opens in this mode too, and its colours are wrong. dune's documents advise against such files.
- `Mode::Dune`, `sexp::Table::Dune`, `indent::dune`, `oso_core::dune` and `Language::Dune` join the public API, and `dune` the layer of `cabal` in `guardrails/layers.txt`.

## Step 6 as built: opam's files (2026-12-31)

- **`Mode::Opam`** is for `opam` and `*.opam`, also with `.template` or `.locked` after that. `opam-mode` sets it by hand (reach `Look`).
- **`oso_core::opam` reads it line by line,** as dune's files, by what opam's own lexer takes. It knows no list of fields, and says of none that it is unknown.
- **Colours:** a section's word (`url`), fields, `true` and `false`, `%{…}%` in strings, strings and comments. Fields are drawn as text, as in dune's files (the author, 2026-12-31). Other words and signs of a filter are plain.
- **Comments:** `#` to the line's end, which `M-;` writes, and `(* … *)` over lines, which nests. The reader counts how many are open, and keeps no more of them.
- **The outline has the top fields and the sections** (the author, 2026-12-31): `depends` as a `field`, and `url` or `extra-source "x.patch"` as a `block`. Most files have one section, or none. A section's own fields are not listed, wherever they stand.
- **A field or a section at the line's start is a top one,** whatever is still open, so a bracket that is not closed spoils its own field alone. Only a field right in a section may stand there too, as 1,250 of opam's packages' do.
- **A line in brackets goes two columns in from the line that opened the innermost one,** and a closing bracket stands with that line; `[modes.opam]` has the size. A value that starts below its field, or goes on after a sign,
  goes two columns in from the field. `RET` between `[` and `]` opens a line between. A string or a comment over lines keeps its indentation, and past the first 64 KiB a line keeps the column of the line before.
  - **Tried on opam's package files,** 20,220 of them, by reindenting them whole: of 452,405 lines in brackets and values 10,730 move (2.4 %), in 3,418 files. A second run moves no line.
- **Its files have OCaml's icon** (the author, 2026-12-31).
- `Mode::Opam`, `sexp::Table::Opam`, `indent::opam`, `oso_core::opam`, `Language::Opam` and `DefunKind::Field` join the public API, and `opam` the layer of `cabal` in `guardrails/layers.txt`.

## Step 7 as built: `.mll` and `.mly` (2027-01-01)

- **`Mode::Ocamllex` is for `.mll` and `Mode::Menhir` for `.mly`,** also one written for ocamlyacc. `ocamllex-mode` and `menhir-mode` set them by hand (reach `Look`).
- **`oso_core::lexyacc` reads a file in one pass,** each byte once: the pieces of OCaml in the braces, between `%{` and `%}` and behind the second `%%`; the words of the file's own language; and its rules. A brace in a comment, a string
  or a character closes nothing. A piece that nothing closes holds the rest of the file.
- **Each piece is read alone by OCaml's grammar, as it is painted,** and its tree is not kept. Read as one text, as the code of a literate Haskell file is, up to 5 % of the code was in errors, as one action ran on into the next,
  and an edit in OCaml's own parser (139 kB, 889 pieces) cost 13 ms and more. Read alone, five files had none. A piece past 64 KiB, or with more than 1,000 words such as `$1`, stays plain.
- **The `$` of `$1` and `$startpos` is left out of what the grammar reads,** as it is no OCaml: what stays is a number or a name in its place. The whole word is drawn as a macro (the author, 2027-01-01, by pictures of both files).
- **The outline** has the rules as `fn`, and the patterns that a lexer's `let` names as `const`.
- **No indentation** (the author, 2027-01-01): `RET` keeps the column of the line above, and `TAB` goes to the next tab stop.
- `M-;` writes `(* *)`. No server: `ocamllsp` is not started for them.
- `Mode::Ocamllex`, `Mode::Menhir`, `sexp::Table::Lexyacc`, `oso_core::lexyacc`, `Language::Ocamllex` and `Language::Menhir` join the public API, and `lexyacc` the layer of `opam` in `guardrails/layers.txt`.

## Changes to accepted ADRs

- **[ADR 0190](0190-emacs-motion-by-expressions-defuns-paragraphs-and-sentences.md),** motion by expressions: a group is what brackets hold. In OCaml it is also what the words above hold.
- **[ADR 0218](0218-brackets-and-quotes-typed-in-pairs.md),** what pairs: in OCaml `*` between an empty pair of parentheses makes a comment. It goes off with `electric-pair-mode`, as the rest does.
- **[ADR 0047](0047-process-spawning-and-restart-handoff.md),** a child's `PATH` (the author, 2026-12-31): it leaves the project out, but for one child. The `ocamllsp` of a trusted project's own switch starts with its own directory, `_opam/bin`, first in its `PATH`,
  as those of another switch are for another compiler. No other program gets this.

## Alternatives considered

- **One grammar for both files:** the one for implementations reads most of an interface, but takes `include S with type t := t`, which is ordinary there, for an error.
- **A reader of oso's own for the colours,** as Groovy has. It is what is left if the grammars fail.
- **Two modes, one for interfaces:** all that differs is the grammar and the name a server is told, and the file's name gives both.
- **Asking the server for the other file:** it can, but the name tells it, with no server and no trust.
