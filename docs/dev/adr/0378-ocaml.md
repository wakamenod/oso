# 0378. OCaml

- Status: Accepted (the author, 2026-12-30), with the answers below. Step 1 is built.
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
- **Moves by defun** stop at an item of a structure or a signature: `let`, `and`, `type`, `module`, `exception`, `external`, `class`, `val`, `open` and `include`.
  - A line at the line's start is an item's. One further in is if what holds it, told by the indentation, is a `struct` or a `sig`. A line that ends in `in` is none.
  - Each `and` is a defun of its own.
  - An item ends before the next, before what holds it ends, or after a `;;`. Its attributes below it (`[@@deriving …]`) are part of it. The comment just above goes with it, and one just below
    if a blank line follows that, as the documentation of a `val` may stand there.
  - Until step 2, the text of a comment or a string over several lines may be taken for code, and `C-M-h` leaves out a comment above that has several lines.
- **`C-c C-a` goes from `tide.ml` to `tide.mli` and back** (`ocaml-find-alternate-file`, reach `Person`), by the name alone, in the same directory. It asks no server and needs no trust. A file
  that is not there is not made: the echo area says so. The key is bound in OCaml buffers only.
- **Icon:** the language's logo, Devicon's `ocaml-plain`, in orange, as Rust, HTML and Swift have.
- **Two columns a level,** as `ocamlformat` writes. `[modes.ocaml]` and EditorConfig change it.
- **The body of a `match` arm goes four columns in from its `|`** when it starts on its own line (step 3).
- **Colours by both tree-sitter grammars, from a repaired copy in `patches/`** ([ADR 0157](0157-highlighting-html-css-json-and-yaml.md)), if they pass a trial. The copy bounds nested comments and keeps string
  names whole.
- **The server starts when a file is opened, in a trusted project alone,** as every server. Whether oso has an entry for it is decided after a trial. That step says in `security.md` what trust then allows.
  - **A trusted project's own switch comes first:** its `_opam/bin` is first in the `PATH` of this one server, as the server there is the one for the project's compiler. That step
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

- The mode has no colours, no outline and no indentation rules until the next steps: a new line keeps the indentation of the one before.
- What is an item is told by the indentation, so in code that is not indented a `let … in` over several lines at the line's start is taken for an item.
- `Mode::Ocaml`, `sexp::Table::Ocaml` and `Icon::Ocaml` join the public API.

## Changes to accepted ADRs

- **[ADR 0190](0190-emacs-motion-by-expressions-defuns-paragraphs-and-sentences.md),** motion by expressions: a group is what brackets hold. In OCaml it is also what the words above hold.
- **[ADR 0218](0218-brackets-and-quotes-typed-in-pairs.md),** what pairs: in OCaml `*` between an empty pair of parentheses makes a comment. It goes off with `electric-pair-mode`, as the rest does.

Step 4 changes [ADR 0047](0047-process-spawning-and-restart-handoff.md), and is not built.

## Alternatives considered

- **One grammar for both files:** the one for implementations reads most of an interface, but takes `include S with type t := t`, which is ordinary there, for an error.
- **A reader of oso's own for the colours,** as Groovy has. It is what is left if the grammars fail.
- **Two modes, one for interfaces:** all that differs is the grammar and the name a server is told, and the file's name gives both.
- **Asking the server for the other file:** it can, but the name tells it, with no server and no trust.
