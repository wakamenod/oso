# 0347. Python

- Status: Accepted (the author, 2026-12-23), with the answers to Q1 to Q7 below. Steps 1
  to 4 built (2026-12-23), and step 5 (2026-12-24). Step 6's questions answered (the author,
  2026-12-24), and both its parts built.
- Date: 2026-12-23

## Context

The author asked for Python: a mode, a grammar with what the other languages have, indentation, and
a language server. A `.py` file opens in Fundamental mode today.

What is said below was read in the sources and documentation of the grammar and the servers. What is
marked *tried* was run, outside the workspace, on files written for it.

### The grammar

`tree-sitter-python`, of the tree-sitter organisation.

| | |
|---|---|
| Version | `=0.25.0` (2025-09-11), the newest; sha256 `6bf85fd3…cb74a1c` |
| Licence | MIT, allowed by `deny.toml`; the package holds the text |
| Builds | `parser.c` 3.4 MB, `scanner.c` 15 KB; `build.rs` runs `cc` only |
| ABI | 15, within tree-sitter 0.27.1's range |
| New in `Cargo.lock` | this crate alone |
| Size | 0.45 MB of object code, where Dart's is 1.5 MB |
| Errors | 63 of the 2,062 files of Python 3.15's own library have one in their tree (*tried*) |

- **`parser.c`, `scanner.c`, `grammar.js`, `build.rs` and `lib.rs` are byte for byte the
  repository's** at the commit the package names.
- **Of the 63 files, 59 use `lazy import`,** new in Python 3.15, which the grammar does not know.
  One of the other four is wrong on purpose.
- **The scanner has two faults that matter here** (*tried*):
  1. It can write one byte past tree-sitter's buffer when it saves its state. A file of 600 nested
     `if`s with a string inside ends the process, in a release build too. A fix is proposed in the
     repository, and is in no release.
  2. It reads a run of comment lines, or of lines that are only a `\`, again from each of them.
     128 KiB of comments after a statement takes over 1 s.
- **A third is left as it is:** in a bracket, a line indented less than its block can end the block.
  Wrong colours only.

### The servers

| | Positions | Finds the environment | Formats | Runs on |
|---|---|---|---|---|
| `ty` 1.5.0, MIT | UTF-8 | `.venv` in the root | no | itself |
| `basedpyright` 1.40.2 | UTF-16 | `.venv` in the root | no | Node |
| `pyright` 1.1.414, MIT | UTF-16 | when told where | no | Node |
| `python-lsp-server` 1.15.0, MIT | UTF-16 | not looked at | by plugins | Python |
| `ruff` 0.17.8, MIT | UTF-8 | needs none | yes | itself |

`ruff` lints and formats, and knows no types. oso works with either encoding
([ADR 0138](0138-language-servers.md), Q11).

**`ty server` with what oso says of itself** (*tried*, 1.5.0):

- It takes UTF-8, answers when asked for diagnostics, and says that one file's depend on others.
- **It runs no Python.** It reads a `.venv` that holds no interpreter, and with none it started
  neither `python3` nor `python`. `M-.` goes into the environment's packages.
- **It looks for `.venv` in the root alone,** not in a package below it.
- **`VIRTUAL_ENV` wins over the project's `.venv`,** and one that leads nowhere is an error. An
  environment that the project names in its own ty settings wins over `VIRTUAL_ENV`.
- **`configuration.environment.python`, in the settings a client sends, wins over the project's.**
- **A file changed on disk is not seen,** nor a new one, until `workspace/didChangeWatchedFiles`
  names it; `didSave` is not enough. Text changed in an open document is seen at once.
- **It runs `uv` when the project's own ty settings say so,** and not otherwise: `uv workspace
  metadata`, or for a script that lists its dependencies `uv workspace metadata --sync --script`.
  With `TY_UV=off` it ran nothing.

**`ruff server`** (*tried*, 0.17.8) takes UTF-8, answers when asked for diagnostics, formats, and
offers fixes. It wrote nothing in the project.

## Decision

The author answered seven questions on 2026-12-23, through the coordinator. Each part names its
question (Q), and the answers are under [Questions, answered](#questions-answered).

### The mode

- **`Mode::Python`,** `Python` in the modeline, `python` in the configuration and the protocol, for
  `.py`, `.pyi` and `.pyw`, and for the interpreters `python` and `python3`, a version after them or
  not. `python-mode` sets it by hand (reach `Look`). It is the one new command, and there is no new
  key.
- **Motion:** `sexp::Table::Python`: `'`, `"`, `'''` and `"""` strings with their prefixes, and `#`
  comments. Defun heads by line where no tree is: `def`, `async def` and `class`, at any
  indentation; one ends before the next line of code indented no deeper.
- **Comments and brackets** as in Ruby: `M-;` with `# `, and the electric pairs with `'`.
- **`[modes.python]`** and EditorConfig override four spaces a level.

### The grammar, from oso's copy

- **`tree-sitter-python =0.25.0`, built from `patches/tree-sitter-python`.** The package as
  published is one commit, and oso's change to `src/scanner.c` the next:
  - it saves an indentation only where both its bytes fit;
  - it looks at most 4 KiB ahead over comments and `\` lines. Past that it decides nothing, and is
    asked again after the next comment.
- **What the change costs:** a block with more than 4 KiB of comments after it may hold some of
  them. *Tried* on the library: 2,060 of 2,062 trees are the same, and the other two files have such
  comments. The file that ended the process gets a tree with an error, and 128 KiB of comments
  takes 0.1 s.
- **Highlighting** by oso's own query, written from the grammar's node types, in the classes the
  other languages use. No query of the package is copied. The code in an f-string's `{…}` is drawn
  as code. `match`, `case` and `type` are keywords only where the grammar says so.
- **A definitions query** for the outline and `C-M-a`, `C-M-e` and `C-M-h`: functions, methods and
  classes. `C-M-h` takes in the decorators above.
- **Fences and Org's blocks** named `python`, `py` or `python3` are highlighted. Not `pycon`, which
  holds prompts and output.

### Indentation (Q5, Q6, Q7)

Hand-written rules in `oso_core::indent::python`, as every mode's ([ADR 0115](0115-indentation.md),
Q1). In Python the indentation is the program's structure, so the rules offer a place and never
correct one.

- **A new line** goes one level in after a `:` that opens a block, and one level out after `return`,
  `pass`, `break`, `continue` or `raise`. Otherwise it goes where the statement before it starts.
- **In a bracket:** one that ends its line takes what it holds one level in, a `def`'s parameters
  too (Q5), and its closer goes back to its statement. One with more after it lines the rest up with
  what comes first.
- **After a `\`:** one level past the statement.
- **Kept:** a line inside a string.
- **`else`, `elif`, `except`, `finally` and `case`:** `RET` reindents the line it leaves, as with
  Ruby's `end` ([ADR 0215](0215-indenting-ruby-c-c-plus-plus-and-bash.md), Q3). A line that already
  lines up with a block that can take it stays. Otherwise it goes to the nearest one that can.
- **`TAB`** (Q6) goes to the deepest level the line could have. Each `TAB` after it goes one level
  out, and from column 0 to the deepest again, as in YAML. In a bracket or a string there is one
  place, and no cycle.
- **`DEL`** (Q7) in a line's indentation goes back to the level before, in Python only (and in Haskell
  since [ADR 0375](0375-haskell.md), step 3). In the text,
  with a count or with a region shown, it is as everywhere. At several cursors each goes by its own
  line.
- **`C-M-\` and `[save] indent` never move a line that starts a statement:** that could change what
  the program does. They set the lines that go on with one.

### The server (Q1, Q3, Q4)

A built-in entry, `ty`, for `Mode::Python`: `ty server`, started only in a trusted project, and
stopped and bounded as every server is.

- **Found** (Q3) as the first of:
  1. `.venv/bin/ty` in the root, the version the project pins, under the checks of ADR 0138's
     [A server inside the project](0138-language-servers.md#a-server-inside-the-project);
  2. `ty` on `PATH`;
  3. `~/.local/bin/ty`, where `uv tool install` puts it, for an oso started from the Finder.

  oso installs none.
- **Settings:** none.
- **`VIRTUAL_ENV` is never passed on from oso's own environment.** An oso started in a shell with
  one active would give it to every project.
- **A worktree with no `.venv`** (Q4) uses its main repository's: oso starts `ty` with `VIRTUAL_ENV`
  naming it. It is not the setting, which would win over an environment the project names itself.
  - The main repository is found, and must be trusted, as for Dart's SDK
    ([ADR 0343](0343-dart-and-flutter.md)).
  - `.venv` must be a directory there, not a link out of it, this user's, that no one else can
    change. That is told by metadata alone.
  - Only its packages are read. Its `ty` is not run: the worktree's own, or `PATH`'s, is.
  - `*LSP*` says which environment was given.
- **An environment made or changed later** is taken up by `lsp-restart`.
- **File changes:** the entry asks for `workspace/didChangeWatchedFiles`, once
  [ADR 0346](0346-swift.md)'s step 4 has built it.
- **`basedpyright`** or another server is the person's entry:
  `[lsp.servers.basedpyright] modes = ["python"]`,
  `command = ["basedpyright-langserver", "--stdio"]`.

### A second server, `ruff` (Q2)

The last step. ADR 0138 gives a mode one server; this lets a built-in entry stand beside another.

- **`ruff server`** starts in the same projects and by the same rules as `ty`, found in the same
  three places. Not there, `*LSP*` alone says so.
- **It lints, fixes and formats.** The diagnostics of both servers show, each with its source. The
  code actions of both are in one list. `lsp-format-buffer` asks `ruff`. Everything else asks `ty`.
- **Format on save stays off.** `[save] format = ["dart", "python"]` turns it on.
- **How an entry says that it stands beside another,** and what the modeline shows for two, are
  settled in that step, in this ADR.

### Safety

[security.md](../security.md) will say, with the step that makes each so:

- **Trusting a Python project lets it choose a program:** its `.venv/bin/ty`, and later
  `.venv/bin/ruff`.
- **A trusted project's ty settings can make `ty` run `uv`,** from `PATH`. That can fetch packages
  and build them, which runs their code. It is as with ruby-lsp and a project's gems
  ([ADR 0192](0192-c-c-plus-plus-ruby-and-bash.md)). `ty` starts no Python itself.

## What is gated

| Gate | What | Step |
|---|---|---|
| New dependency | `Cargo.toml`, `Cargo.lock`, `deny.toml`, `patches/tree-sitter-python` | 3 |
| Process spawning | `ty` and its environment; `ruff` | 5, 6 |
| Trust model | `security.md` | 5, 6 |
| Public API snapshots | `oso-core`, `oso-syntax` | 2 to 4 |
| `crates/oso/tests/` | Flows with the fake server | 5, 6 |

## Steps

Each is one pull request, with its docs. Sizes are lines added without the copied crate, guessed
from Dart's steps.

| # | What | Size |
|---|---|---|
| 1 | This ADR | 300 |
| 2 | The mode | 450 |
| 3 | The grammar with the scanner fixed, both queries, fences and Org's blocks | 900 |
| 4 | Indentation, `TAB` and `DEL` | 2,000 |
| 5 | `ty`'s entry, and a worktree's environment | 450 |
| 6a | Two servers for one buffer, with no entry that uses it | 1,200 |
| 6b | `ruff`'s entry | 400 |

3, 4 and 5 follow 2, in any order; 3 comes after Swift's grammar, which changes the same files. 6
follows 5.

## Questions, answered

Each by the author, 2026-12-23, through the coordinator.

| Question | Chosen |
|---|---|
| Q1: which server by default? | `ty` |
| Q2: `ruff` beside it, to lint and format? | Yes, as the last step |
| Q3: a trusted project's own `.venv/bin/ty` first? | Yes, with ADR 0138's checks |
| Q4: a worktree with no `.venv`? | It uses the main repository's |
| Q5: a `def`'s parameters on lines of their own? | One level in |
| Q6: `TAB` again and again? | It cycles through the levels |
| Q7: `DEL` in the indentation? | One level out, in Python only |

Not chosen: `basedpyright` (Q1), older and better known, but it needs Node; two levels for a `def`'s
parameters, as Emacs's python-mode has it (Q5).

### Step 6's

Each by the author, 2026-12-24, through the coordinator.

| Question | Chosen |
|---|---|
| What does the modeline show for two servers? | One `lsp`, in the worse state of the two |
| Does a person's own entry for Python replace both? | `ty` only; `ruff` stays unless `enabled = false` |
| May a person's own entry stand beside another? | Not for now |
| What formats when `ruff` is not installed or is off? | The mode's own server |
| When does the list of code actions open? | Once both answered, or 1 s after the first |
| Does `ruff` get `XDG_CONFIG_HOME`? | Yes, as `ty` does |
| Does `C-g` stop the wait for code actions? | Yes, with one server too |

## Changes to accepted ADRs

Each passage stays in its ADR as written; what holds now follows it. The status of each ADR named
gains `amended by 0347`.

- [ADR 0138](0138-language-servers.md): the table gains `ty`, found in a project's `.venv/bin` and
  in `~/.local/bin` too. "A mode has at most one server" holds until step 6, which lets `ruff` stand
  beside `ty`.
- [ADR 0346](0346-swift.md), File changes: `ty`'s entry asks for them too.
- [ADR 0111](0111-tree-sitter-highlighting.md), [ADR 0115](0115-indentation.md) and
  [ADR 0190](0190-emacs-motion-by-expressions-defuns-paragraphs-and-sentences.md): Python's grammar,
  indentation, with `TAB` and `DEL`, and defuns.

## Consequences

- Python files are in colour, indented, and served in trusted projects once `ty` is installed.
- The binary grows by about 0.5 MB, to be measured in step 3.
- **`ty` is young:** 1.0 came out on 2026-12-01, and a minor release may report new errors in the
  same code. A project that pins it in `.venv` keeps its version.
- **Environments elsewhere,** as Poetry keeps them by default, and a package's own `.venv` below the
  root, are not found: their imports show as missing until the project's ty settings name one.
- In a worktree, the main repository's packages may differ from what the worktree's branch asks for.
- Files that use `lazy import` may have wrong colours around it until the grammar knows it.
- One more grammar is a copy to look after, until a release carries both fixes.

## Alternatives considered

- **The grammar as published:** a crafted file would end oso.
- **`configuration.environment.python` for a worktree:** it wins over the project's own choice.
- **`TY_UV=off` always:** it would take away what a trusted project asked for, and ruby-lsp and
  rust-analyzer run as much.
- **Asking `python` where its packages are:** one more program to run, and `ty` finds them.
- **Reindenting whole blocks with `C-M-\`:** no rule can tell which block a line was meant for.

## As built

### Step 2: the mode

- **`Mode::Python` and `sexp::Table::Python`** (both public), with the names, extensions and
  interpreters above. A version after the interpreter's name is cut, as for the others.
- **A defun's end is a rule of its own,** `Ends::Indented`: past the last line of the block, before
  the first line that starts a statement no deeper than the head. A line inside brackets or after a
  `\` starts none. A comment ends nothing, and is the block's only if it is deeper than the head,
  so one above the next function is that function's.
- **`C-M-h` takes in the decorators just above by their lines,** without waiting for step 3.
- **By lines, a string over several is not seen:** a `def` inside a docstring is taken as a defun,
  and a docstring's line at the margin ends one. So it is in a buffer that is not highlighted, and
  until a file is highlighted whole.
- **Lines keep the indentation of the line before** until step 4.

### Step 3: the grammar

- **`tree-sitter-python =0.25.0`,** `Language::Python` (public), built from oso's copy in
  `patches/tree-sitter-python`: the published package with the two changes above, and nothing else.
  `cargo deny` passes, and RustSec, checked by hand, has nothing about it. It adds 0.45 MB to the
  release binary (49.46 MB to 49.91 MB, on macOS).
- **Tests hold both changes:** with the scanner as published, one ends the process and the other
  reads 32 KiB of comments 8,000 times.
- **`queries/python/highlights.scm`:** a capitalised name is a type, one called too (`Path("a")`),
  and an all-caps one a constant. A name written as a type is one (`x: int`), attributes and
  argument names are properties, and a decorator's `@` and name a macro's. `self`, parameters,
  variables and built-in functions that are not called are plain.
- **`queries/python/definitions.scm`:** a function right in a class's body is a method, and one
  inside an `if` there, or in a function, a function. A definition starts at its `async`, `def` or
  `class`.
- **`C-M-h` takes in a decorator over several lines too,** by its lines: up from one that ends with
  `)`, at most 100 of them, to its `@`, with no definition or blank line between.
- **What it costs** (`syntax_perf`, a release build on a busy machine, 12 MiB of the library
  against as much of oso's Rust): 1.1 s to parse and highlight against 1.7 s, and 0.06 s after a
  key in the middle against 0.04 s. The first screen has its colour after 0.02 s, as Rust's.

### Step 4: indentation, `TAB` and `DEL`

- **`oso_core::indent::python`** (public), and `Editor::deletes_to_level` (public) for `DEL`.
- **No key keeps a state for the next,** as in YAML: `TAB` takes a line that is at a level to the
  next one out, the first time too, and one that is at none to the deepest.
- **The levels are the text's own:** the columns of the blocks around, not multiples of the setting.
- **A new line after a comment** goes to the comment's column, if a statement could be there and
  the one before opens no block.
- **`RET` before a line's text keeps the line's column,** so that a blank line put in above a
  statement never takes it into the block before.
- **`TAB` on `else` or its kin** goes only through the blocks that can take it, if there are any.
- **`DEL` from a bracket's place** goes back to its statement's level, then out.
- **A bracket left open ends before a word that only starts a statement,** such as `def` or
  `return`, so that one being typed does not take in the lines below it.
- **In an Org block, `TAB` goes to the deepest level and does not cycle:** Org puts the line at the
  block's base first.
- **An f-string is read as any other string.** A bracket or a `#` in a string of its own quotes
  inside its `{}`, which Python takes since 3.12, is taken for code.
- **Checked against Python's own tokenizer** over the 2,058 files of Python 3.15's library read: of
  612,677 lines that start a statement, 6 would move, all in its tests of such f-strings.

### Step 5: `ty`'s entry, and a worktree's environment

- **The entry** is `ty server`, found in the three places above. It is told of files changed on disk.
  From oso's environment it takes `XDG_CONFIG_HOME` too, where the person's own ty settings may be.
- **A program inside the project** names its directory now (`InProject::dir`): `node_modules/.bin` for
  TypeScript, `.venv/bin` for `ty`. The checks are the same.
- **`oso-lsp`'s `server::Found` gains `set`** (public): variables the gate gives a run, over those of
  oso's environment. The log names them and leaves out their values.
- **The main repository's `.venv`** (`servers/find/venv.rs`) is given when nothing at all is at the
  worktree's `.venv`; a link that leads nowhere counts as something. It is looked for again at each
  start, with the projects trusted at the last start that was not after a crash, as for Dart's SDK.
- **It must hold a `pyvenv.cfg` too** (*tried*): given a `.venv` without one, `ty` goes on, but tells
  the person that it failed to load the project.
- **`*LSP*` says** which environment was given, or why one that is there was not.
- **`VIRTUAL_ENV` in the person's `[lsp.servers.ty] env`** is their choice: oso then sets none itself.
- **A `command` of the person's** for `ty` replaces where it is looked for, and a worktree is still
  given the environment.
- **When the main repository's environment holds the project itself,** installed to be edited in
  place, the worktree's own code still comes first (*tried*, with a `src` directory and without). A
  second package of the repository, installed so, would be read from the main repository.
- **`M-.` from a worktree into such a package** visits a file of the main repository, a project of its
  own, so that project's server starts too, with its own `.venv/bin/ty` first.
- **Tried in the app** with `ty` 1.5.0 on a small project written for it and a worktree of it: the type
  error shows in both, and `M-.` goes into the environment's package. `uv` was not run, and looked at
  once a run, `ty` had no child process and no socket.
- **On Windows** no `.venv/bin/ty` runs and no environment is given, as no owner is read there
  ([ADR 0138](0138-language-servers.md), Windows).

### Step 6a: two servers for one buffer

- **`Entry::beside`,** which only a built-in entry can have, says that it stands beside its modes' own
  server. A mode has at most one of each kind, and an entry of the person's replaces only one of its
  own kind. No entry has it until step 6b.
- **Both servers of a buffer** are started by a visit, told of its text and its saves, and started,
  restarted and stopped by `lsp-start`, `lsp-restart` and `lsp-shutdown` (`servers/starting.rs`).
- **A file outside the project** that a jump leads to joins the server that gave the place, and no
  other: the packages `M-.` goes into are not linted.
- **A buffer keeps one set of diagnostics,** in one order, and each knows its server
  (`Diagnostic::server`, public, in place of `Diagnostics::server`). A report replaces its own
  server's alone. When one server lets a buffer go, its diagnostics go and the other's stay.
- **The modeline's mark** is the worse of the two: stopped, starting, working, ready. A server that is
  not installed marks nothing.
- **The code actions' time** starts with the first answer that holds some. After an answer of none, or a
  failure, there is no list to open yet, so the other server is waited for as one alone is: at most
  10 s, the request's own time (ADR 0138, step 13, Q7), and not once its run ends. If it gives none
  either, the echo area says so. An edit, a move of the cursor, another window or a prompt drops the
  list. `C-g` alone does not, until step 6b. The mode's own server's actions come first,
  whichever answered first.
- **Formatting,** by hand and on save, asks the server beside the mode's own, and the mode's own when
  that one is off, not installed or could not start. One that is starting, or that stopped after its
  crashes, is named, and no other is asked.
- **Everything else** asks the mode's own server, or the one beside it when that alone runs.

### Step 6b: `ruff` beside `ty`

- **The entry** (`config/lsp/builtin.rs`) stands beside `ty`: the project's `.venv/bin/ruff`, then
  `PATH`'s, then `~/.local/bin/ruff`, each run as `ruff server`, with `XDG_CONFIG_HOME`. In a worktree
  the main repository's `ruff` is not used: it lints with no packages, so it needs no environment.
- **Not installed, or not able to start,** it is said in `*LSP*` alone, as every server beside a
  mode's own.
- **It is told of files changed on disk.** *Tried* with 0.17.8: a `ruff.toml` or `pyproject.toml`
  that was changed, made or removed did nothing until told, and nothing at a save of another file.
  Once told, it asked for the diagnostics to be pulled again, with the new settings. One that does not
  parse is said by a message, and what the project set no longer holds until it does.
  oso tells what the person saves and what changes under an open buffer, so another change needs
  `lsp-restart`.
- **Its quick fixes need the diagnostics given back** with their `data`, about 330 bytes each when
  *tried*, well under the 4 KiB kept (ADR 0138). It offers each fix, one that turns the rule off for
  the line, and two for the whole file, which it resolves once picked.
- **An error in the syntax** shows from both servers. Neither is left out: with one of them off or
  not installed, the other's is the only one.
- **`C-g` stops the wait for code actions** (`ServerRequest::CancelCodeActions`): no list opens, and
  each server that did not answer is told. Once an edit, a move or a prompt dropped the list, it does
  nothing more.
- *Tried* in oso with `ty` 1.5.0 and `ruff` 0.17.8, on a made-up project with no network: both
  started from its `.venv`, and their diagnostics were counted together. A quick fix and "Fix all"
  applied and undid, the buffer was formatted, and a rule ignored in `pyproject.toml` went once that
  was saved. Neither server was seen to start a process or open a socket.
- **What it can run** (0.17.8, read in its source): no setting that a project can write names a
  command, a program or a plugin. The server can have `uv` format, by a setting of the editor's: only
  the person's `[lsp.servers.ruff.options]` can turn it on, as the entry sends none. The rest of the
  server's source was not read.
- **Not tried:** that ruff reads the person's own settings through `XDG_CONFIG_HOME`.
