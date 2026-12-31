# 0349. Makefile, Dockerfile and Justfile

- Status: Accepted (the author, 2026-12-24), amended by 0383, with the answers to Q1 to Q10 below. Steps 2
  and 3 built (2026-12-24).
- Date: 2026-12-24

## Context

The author asked for Makefiles, Dockerfiles and Justfiles: a mode for each, highlighting, indentation
where it matters, and a language server where a good one exists. All three open in Fundamental mode
today.

**In a Makefile that is worse than plain text.** A recipe line must start with a TAB. In Fundamental
mode `TAB` inserts spaces, and `RET` after a recipe line indents with spaces unless EditorConfig asks
for tabs. `make` refuses both.

What is said below was read in the sources and documentation of the grammars and servers. What is
marked *tried* was run on 2026-12-24, outside the workspace, on files written for it and on oso's own
`Justfile`. The grammars were built with oso's copy of tree-sitter 0.27.1.

### The grammars

| | Dockerfile | Makefile | Justfile |
|---|---|---|---|
| Crate | `tree-sitter-containerfile =0.9.2` | `tree-sitter-make =1.1.1`, with upstream's later grammar | `codebook-tree-sitter-just =0.1.3` |
| Released | 2026-07-04 | 2024-12-21; the later grammar 2026-02-26 | 2026-07-07 |
| sha256 | `f4811d55…1627b65a2b` | `c5998dc7…c63810104` | `7ff91519…436b410c1` |
| Licence | MIT | MIT | MIT |
| `parser.c`, scanner | 0.50 MB, 25 KB | 0.95 MB, none | 0.84 MB, 17 KB |
| ABI | 15 | 15 | 15 |
| Object code (*tried*) | 105 KB | 147 KB | 120 KB |

- **No memory fault was found** in either scanner by reading, nor by random edits under address and
  undefined-behaviour checks (*tried*, 2,400 edits a file).
- **`tree-sitter-make` 1.1.1 misreads** brackets in `$(shell …)`, and the functions `let` and
  `intcmp` (*tried*). Upstream's main branch reads them, but dropped its Rust package, so no release
  brings them.
- **Both misread** `:::=`, `a: export X := 1`, `private override`, `.RECIPEPREFIX`, and a recipe line
  at the end of a file with no newline (*tried*). The last is what a person sees while typing one.
- **`codebook-tree-sitter-just` is little known,** with one author. Its parser, generated again from its
  rules, is the same byte for byte (*tried*). It reads oso's `Justfile` with no error, in 1.1 ms.
- **It has one slow case** (*tried*): an unclosed `{{` or `(` and then thousands of lines of one word
  cost the square of their number, 1 s for 4,000 and over 20 s for 32,000. The time goes in
  tree-sitter's error recovery. Ordinary recipes after such a bracket take 30 ms for 4,000 lines.

### The servers

| | Positions | Formats | Runs on | Network |
|---|---|---|---|---|
| `just-lsp` 0.13.1, CC0-1.0 | UTF-16 | by running `just --fmt` | itself | none |
| `docker-langserver` 0.15.0, MIT | UTF-16 | yes | Node | in one case |
| `docker-language-server` 0.20.2, Apache-2.0 | not read | not Dockerfiles | itself | yes |
| `make-ls` 0.1.27, MIT | UTF-8 | yes | itself | none found |
| another `make-ls`, 0.4.0, MIT | not read | no | Python | not read |

**`just-lsp`** (*tried*, with no network):

- It ran `just` once, to format, on a temporary file it writes beside the justfile and removes. With no
  `just` on `PATH` it gives no formatting.
- A backtick, a `shell()` and a recipe in the file never ran.
- **Its code actions run recipes.** It offers one for each recipe, with the recipe's name alone as the
  title, whose command is `just-lsp.run_recipe`. The trial sent none of these; what the server does
  with one was read in its source.
- It reads the files that `import` and `mod` name, outside the root too, and the first
  `just-lsp.toml` beside the justfile or above it, which holds rules and an indentation.

**`docker-langserver`** (*tried*, with no network):

- It never starts a process, so it never talks to a Docker daemon.
- **Completion with the cursor in the tag of a `FROM` asks Docker Hub** for the image's tags, on a
  continued line too. For `private.example/team/app:v1` it asks for `team/app`. No setting turns that
  off. No other request of oso's, at any place in the test file, tried the network.

**`docker-language-server`** checks a Dockerfile with `docker buildx build --call=check`, asks Docker's
services about images, and sends telemetry unless told not to.

## Decision

The author answered ten questions on 2026-12-24, through the coordinator. Each part names its
question (Q), and the answers are under [Questions, answered](#questions-answered).

### The modes

| Mode | Configuration and protocol | Files | Interpreter |
|---|---|---|---|
| `Mode::Makefile` | `makefile` | `Makefile`, `makefile`, `GNUmakefile`, `*.mk`, `*.mak`, `Makefile.am`, `Makefile.in`, `Makefile.inc` | `make` |
| `Mode::Dockerfile` | `dockerfile` | `Dockerfile`, `Containerfile`, `*.dockerfile`, `*.containerfile`, `Dockerfile.*`, `Containerfile.*` | none |
| `Mode::Just` | `just` | `justfile` and `.justfile` in any case, `*.just` | `just` |

- **`Dockerfile.*` is a rule on the start of a name,** the first in oso. It holds unless the ending is
  one oso knows, as in `Dockerfile.md`, or is `dockerignore`.
- **`makefile-mode`, `dockerfile-mode` and `just-mode`** set them by hand (reach `Look`). There is no
  new key.
- **Comments** with `# `. Strings and brackets move as in the shell.
- **Defuns** by line where no tree is: a rule, a `FROM`, a recipe.

### The grammars (Q2, Q3)

- **`tree-sitter-containerfile` and `codebook-tree-sitter-just` as published.**
- **`tree-sitter-make` from `patches/tree-sitter-make`:** 1.1.1 as published on one commit, and on the
  next upstream's grammar and parser at `70613f3d`. The parser is generated again to check it.
- **A recipe line being typed at the end of a file has its colours.** Step 4 settles how.
- **The slow case of Just's grammar is held by the parse limits** of
  [ADR 0111](0111-tree-sitter-highlighting.md): off the UI thread, and stopped after 5 s, or 1 s after
  an edit. Such a file stays plain. A test holds that.
- **Highlighting** by oso's own queries, written from the node types, in the classes the other
  languages use. **Definitions queries** find Make's targets and `define`s, a Dockerfile's stages and a
  Justfile's recipes.
- **Fences and Org's blocks** named `make` or `makefile`; `dockerfile`, `docker` or `containerfile`;
  `just` or `justfile` are highlighted.

### Shell code (Q1)

Recipes and `RUN` lines are highlighted as Bash, by oso's own rules, as a `<script>` in HTML is
([ADR 0157](0157-highlighting-html-css-json-and-yaml.md)), and with the same limit of 16 KiB for each
piece.

- **Dockerfile:** `RUN`, `CMD` and `ENTRYPOINT` in shell form, and a heredoc that is the whole command
  of a `RUN`, which Docker runs as a script. One that starts with `#!` is in its interpreter's
  language if oso has it, and is plain if not. Any other heredoc is a string. Comment lines between
  continued lines are left out.
- **Make:** each recipe line with the lines it continues on, and `$(shell …)`. `$$x` is read as `$x`.
- **Just:** each line likewise. A recipe that starts with `#!` is read whole, in its interpreter's
  language if oso has it, and is plain if not.
- **`$(CC)` and `{{name}}` keep their own colours.** The first letter of the name stays in what Bash
  reads, so that the word after it is not taken for the command. A whole name may be a word of the
  shell's, as in `$(if …)`.
- **Each piece is parsed on its own:** an open quote in one does not spoil the next.
- `SHELL` and `set shell` are not looked at. Shell code in a fence stays plain.

### Indentation (Q4, Q5, Q6)

Hand-written rules in `oso_core::indent`, as every mode's ([ADR 0115](0115-indentation.md), Q1).

**A Makefile's recipe line** follows a rule's line, with only recipe lines, blank lines, comments or
conditionals between. oso never turns its TAB into spaces, and never starts one without it, whatever
`[modes.makefile]` or EditorConfig says.

- **`RET` after a rule's line** starts a recipe line with one TAB (Q4). Not after `.PHONY:` and its
  kin, nor after `target: VAR = x`.
- **`RET` after a recipe line** starts another. After a `\`, it copies the indentation of the line
  before as it is.
- **`RET` on a line that holds only the TAB** takes it away and starts the new line at column 0: the
  way out of a recipe (Q4).
- **`TAB` on a recipe line with its TAB** changes nothing (Q5). With spaces before it, or nothing, the
  line gets its TAB in their place.
- **`M-i`** inserts a TAB in this mode, not spaces.
- **`C-M-\` and `[save] indent`** put a TAB in place of a recipe line's leading spaces, and touch
  nothing after a TAB.
- **`C-x TAB`** moves what follows the first TAB.
- **Left as they are:** a `define`'s body, and a directive or an assignment with spaces before it.
- **A file that sets `.RECIPEPREFIX`** within 64 KiB above keeps every line as it is.
- **Yanked text** is not changed.

**A Justfile:**

- `RET` after a recipe's header goes one level in, four spaces. In a body it copies the line before's
  own spaces or TABs, as `just` refuses a recipe that mixes them.
- `TAB` takes a line to its body's indentation, and leaves a deeper one. A line with text at column 0 goes
  in only directly under the header, while the recipe has no body, as it may be the next recipe's header;
  a blank line under a recipe goes in too (the author, 2026-12-24).
- `C-M-\` and `[save] indent` move only lines in brackets: a recipe's line moved in or out would change
  what the file means (the author, 2026-12-24).
- In brackets, one level in. In a string or a backtick block, kept.

**A Dockerfile:**

- After a line that ends in `\`, or in what `# escape=` names, four spaces (Q6). Later lines take the
  line before's, and the next instruction is at column 0.
- `C-M-\` moves an instruction to column 0 and a continued line at column 0 to one level. A deeper line
  and a heredoc's text are kept.

### The servers (Q7, Q8, Q9)

Two built-in entries, started only in a trusted project, and stopped and bounded as every server is
([ADR 0138](0138-language-servers.md)). oso installs neither, and looks for neither inside the
project.

- **`just-lsp`** (Q7), on `PATH`, then in `~/.cargo/bin`. It is told of files changed on disk.
  - **Its code actions that run a recipe are listed, and ask first,** as below.
- **`docker-langserver --stdio`** (Q8), on `PATH`.
  - **oso never asks it for completion inside a `FROM` instruction,** as typed or by a command: from the
    word `FROM`, in any case, to the end of the instruction over its continued lines. What is lost is
    tag names and `--platform`. A test holds it.
- **No server for Makefiles** (Q9). Two programs are called `make-ls`, so an entry found on `PATH` could
  start either, and both are young. A person can add one:
  `[lsp.servers.make-ls] modes = ["makefile"]`, `command = ["make-ls"]`.

### Running a recipe (Q7)

`lsp-code-actions` in a justfile lists each recipe among the server's actions. Picking one runs
nothing yet: oso asks, and only `y` runs it. **oso then runs `just` itself, and never sends the server
its command:** the server would hand back the output as edits to a `just-recipe:` address, which oso
refuses, as it does every edit to what is no file.

**The question** is `Run recipe build in justfile? It runs this project's code (y or n)`.

- The recipe and the file are those in the command's arguments, which are what will run, not the
  action's title. oso refuses arguments that do not read so, a name that is none `just` allows, and a
  file outside the project.
- **With unsaved changes** it says `as last saved`, as `just` reads the file and not the buffer.
- **`n`, `C-g` or anything else that closes it** runs nothing.
- **It is the person's alone:** the commands are `Person`, the new one that `y` runs too, so an agent can
  neither pick the action nor answer.
- **The rule goes by the command's name,** `just-lsp.run_recipe`, whichever entry started the server, so
  a person's own entry for it asks too.
- **A recipe that the server says has a required parameter** is not run, and oso says so.

**What runs** is `just --justfile <file> <recipe>`, by the ways of `M-&`
([ADR 0261](0261-shell-command-and-async-shell-command.md)), but with no shell between: each argument is
passed as it is. It is the project's own code: the recipe, those it depends on, and the backticks and
`shell()` they need.

- **Only in a trusted project,** looked at again when `y` is pressed.
- **`just`** is found on `PATH`, never in the project. With none, oso says so and runs nothing.
- **The directory** is the justfile's.
- **The environment** is what `M-&` gives, which is not the whole of oso's:
  - `PATH`, without the project's directories and relative ones;
  - `HOME`, `USER`, `LOGNAME`, `TMPDIR` and `LANG`;
  - `SSH_AUTH_SOCK`, and the names in `[terminal] env`;
  - `SHELL`, the terminal's shell, and `TERM=dumb`, so that programs write no colours.

  `just` adds what the justfile sets or loads, a `.env` file too.
- **Standard input is closed.** A recipe that asks something gets no answer.
- **It has a session and a process group of its own,** with no terminal.
- **The log** has the number of arguments, not the recipe's name.
- **Unix only,** as `M-&` is. On Windows oso says so and runs nothing.

**The output** streams into `*Async Shell Command*`, shown in another window, within ADR 0261's limits
and withheld from agents as there. If a command runs in that buffer, the recipe gets the next free one
with no second question. At most 8 run at once, `M-&`'s counted.

**What ends it:**

- **`C-c C-c`** in the buffer sends `SIGINT` to its group.
- **`C-x k`** on the buffer asks first, as it runs a program. Then the group gets `SIGTERM`, and `SIGKILL`
  5 s later.
- **`C-x C-c` and `oso-restart`** name it and ask. Then the group gets `SIGTERM`, and `SIGKILL` at once.
- **Not `lsp-shutdown` or `lsp-restart`:** it is oso's child, not the server's.
- A program that a recipe moves to a session of its own is not reached, as with `M-&`.

Tests hold that picking the action runs nothing, that `n` and `C-g` run nothing, that `y` runs it once
with the arguments the question named, that a project no longer trusted runs nothing, and that the
server is never sent the command.

### Formatting (Q7, Q10)

`lsp-format-buffer` asks the two servers. Neither mode joins `[save] format`. Nothing formats a
Makefile, and oso does not run `just --fmt` itself.

### Safety

[security.md](../security.md) will say, with the step that makes each so:

- **In a trusted project `just-lsp` starts,** reads the files a justfile imports, wherever they are, and
  runs `just` from `PATH` to format. No recipe, backtick or `shell()` runs by itself.
- **oso runs a recipe, which is the project's code,** in a trusted project only, after the person picked
  it and answered `y`. It runs in the justfile's directory, with `M-&`'s environment.
- **In a trusted project `docker-langserver` starts.** It runs nothing, and by the rule about `FROM` no
  image's name leaves the machine.

## What is gated

| Gate | What | Step |
|---|---|---|
| New dependencies | `Cargo.toml`, `Cargo.lock`, `deny.toml`; `patches/tree-sitter-make` | 3 to 5 |
| Process spawning | `just-lsp` and `docker-langserver`; `just`, which oso starts itself to run a recipe | 7, 8; 7 |
| Trust model | `security.md` | 3 to 5, 7, 8 |
| Public API snapshots | `oso-core`; `oso-syntax`; `oso-lsp` | 2, 6, 7; 3 to 5; 7, perhaps 8 |
| `crates/oso/tests/` | Flows with the fake server and a fake `just`; the list of `Person` commands | 7, 8; 7 |

## Steps

Each is one pull request, with its docs. Sizes are lines added without copied code, guessed from
Python's and Dart's steps.

| # | What | Size |
|---|---|---|
| 1 | This ADR | 330 |
| 2 | The three modes, and a recipe's TAB kept by `RET`, `TAB`, `M-i` and `C-x TAB` | 900 |
| 3 | Dockerfile's grammar and queries, fences, and `RUN` as Bash | 750 |
| 4 | Make's grammar and queries, and recipes as Bash | 750 |
| 5 | Just's grammar and queries, and recipes as Bash or their interpreter's language | 700 |
| 6 | Indentation | 1,400 |
| 7 | `just-lsp`'s entry, and running a recipe after a question | 700 |
| 8 | `docker-langserver`'s entry, and the rule about `FROM` | 400 |

3, 4 and 5 follow 2, one at a time, as they change the same files. 6, 7 and 8 need only 2.

## Questions, answered

Each by the author, 2026-12-24, through the coordinator.

| Question | Chosen |
|---|---|
| Q1: colour the shell code in recipes and `RUN`? | Yes, as Bash |
| Q2: which Just grammar? | `codebook-tree-sitter-just`, if the trial agreed |
| Q3: which Make grammar? | oso's copy, with upstream's unreleased fixes |
| Q4: `RET` after `target: deps`? | A line with a TAB; `RET` again leaves the recipe |
| Q5: `TAB` on a recipe line that has its TAB? | It changes nothing |
| Q6: a Dockerfile's continued lines? | Four spaces |
| Q7: `just-lsp` built in? | Yes, in trusted projects; formatting by `lsp-format-buffer` only. Its actions that run a recipe are listed and ask first; oso then runs `just` and shows its output |
| Q8: a Dockerfile server? | `docker-langserver`, never asked for completion inside `FROM` |
| Q9: a Makefile server? | None |
| Q10: format on save? | No |

Not chosen: `tree-sitter-just` from a patched copy (Q2), better known but behind today's `just`; `TAB`
that takes a recipe's TAB away and brings it back (Q5), as one key press would break a recipe; tag names
from Docker Hub (Q8).

## Changes to accepted ADRs

Each passage stays in its ADR as written; what holds now follows it. The status of each ADR named
gains `amended by 0349`.

- [ADR 0138](0138-language-servers.md): the table gains `just-lsp` and `docker-langserver`. A command
  that a server declared is sent to it when the person picks its action; now `just-lsp.run_recipe` never
  is: oso asks, and runs `just` itself. An entry can also name places where completion is not asked for.
- [ADR 0261](0261-shell-command-and-async-shell-command.md): the output buffers of `M-&` also take a
  recipe's, a program that oso starts with no shell.
- [ADR 0157](0157-highlighting-html-css-json-and-yaml.md): three more languages hold others.
- [ADR 0111](0111-tree-sitter-highlighting.md), [ADR 0115](0115-indentation.md) and
  [ADR 0190](0190-emacs-motion-by-expressions-defuns-paragraphs-and-sentences.md): the three grammars,
  their indentation with `RET`, `TAB`, `M-i` and `C-x TAB` in a Makefile, and their defuns.

## Consequences

- The three kinds of file are in colour with their shell code, and a Makefile typed in oso works.
- The binary grows by about 0.4 MB, to be measured in steps 3 to 5.
- Recipes for another shell are coloured as Bash, wrongly in places.
- Two of the grammars have one main author each. Make's is a copy to look after, until a release
  carries its fixes.
- Completion gives no image tags.
- A recipe can be run from the list of actions, and its output read in a buffer. One that needs a terminal,
  arguments or an answer is run in a terminal.
- Formatting a justfile makes a file appear beside it for a moment.
- `just`'s own style may change between its versions, so the same justfile may be formatted
  differently.

## Alternatives considered

- **Three ADRs:** the modes, the shell code and the indentation share their rules and files.
- **`tree-sitter-dockerfile`:** its last release is from 2024, and an empty `ARG FOO=` spoils the rest of
  the file.
- **`tree-sitter-just` as published:** it asks for its own tree-sitter 0.25, which cannot be linked beside
  oso's.
- **`tree-sitter-make` 1.1.1 as published:** wrong colours around brackets, in ordinary Makefiles.
- **`docker-language-server`:** it needs a Docker builder, uses the network, and a Dockerfile's
  `# syntax=` line can name an image that the builder fetches and runs.
- **Running a recipe as soon as its action is picked:** its title is the recipe's name alone, so picking
  `clean` would not look like running it.
- **Letting the server run it:** its output would not be seen, and `C-c C-c` could not stop it.
- **Taking the server's edits into a buffer of oso's:** an exception in the code that guards edits.
- **Leaving those actions out:** the author chose to have them, behind a question.
- **Running `just --fmt` from oso:** one more program to start, for what the server gives.

## As built

### Step 2: the modes, and a recipe's TAB

- **`Mode::Makefile`, `Mode::Dockerfile` and `Mode::Just`,** and a `sexp::Table` of the same name for
  each (all public), lexed as the shell's.
- **What a line is** is told by `indent::makefile`, which reads forward from at most 64 KiB above, in one
  pass for all the cursors, within a command's budget. Past the budget, `RET` copies the line's
  indentation and `TAB` changes nothing.
- **A line with spaces before it, in a recipe,** is a recipe line that lacks its TAB, unless it is a
  directive, a comment or an assignment to one word: `curl https://…` is one, though it holds a `:`.
- **A call at the line's start,** as `$(eval …)`, ends a recipe.
- **`TAB` on a line joined to a recipe's by a `\`** adds a TAB only where nothing is before the text, as
  the shell reads the spaces there.
- **`RET` after a recipe line** copies what follows its TAB too. After joined lines, that is their first
  line's.
- **`C-x TAB` keeps the first TAB of any line that starts with one,** in a recipe or not. A line that
  starts with none gets only spaces, even where the setting asks for tabs, as a TAB would make it a
  recipe's. `C-u N C-M-\` does the same.
- **A rule's and a recipe's defun ends as Python's,** before the next line at column 0 that is no
  comment. So a conditional at column 0 inside a recipe ends it, until step 4's tree. A stage ends before
  the next `FROM`.
- **`C-M-\` and `[save] indent`** still do nothing in the three modes, and `TAB` in a Dockerfile and a
  Justfile goes to the next tab stop: step 6.

### Step 3: the Dockerfile's grammar

- **`tree-sitter-containerfile =0.9.2`,** `Language::Dockerfile` (public), as published. `cargo deny`
  and `cargo audit` pass.
- **`queries/dockerfile/highlights.scm`:** instructions are keywords, an image is a type, its tag and
  digest constants, a stage's name a function, and the names given values and variables properties.
  Options such as `--from`, paths and unquoted values are plain.
- **The heredoc rule under "Shell code" was changed** from "the heredocs of a `RUN`", as
  `RUN cat <<EOF > app.conf` holds a file's text, not commands. The body of `RUN bash <<EOF` is a
  string too.
- **`document/shell.rs` says what Bash reads.** Blank lines between joined lines are left out as the
  comments are, as Docker leaves them out. The 16 KiB limit is for the whole instruction, its heredocs
  too.
- **`queries/dockerfile/definitions.scm`:** the tree has a node for a `FROM` line, and none for a stage.
  Where each stage ends is worked out once all is highlighted, as the lines give it: before the next
  `FROM`, the blank lines and the comment above it. `imenu` and the agents' `outline`
  ([ADR 0350](0350-code-outlines-and-symbol-places-for-agents.md)) list the stages as modules.
- **One crafted text costs the square of its length:** `<<\` at the end of each line, as a heredoc's name
  is read to the end from each. The parse limits stop it, as in Just's grammar, and the file stays plain:
  after 5 s in all, with no slice over 1 s for 11 MiB. A test holds that.

### Step 4: Make's grammar

- **`tree-sitter-make =1.1.1` from `patches/tree-sitter-make`,** `Language::Make` (public), in two pull
  requests, so that `git log` shows the package as published and upstream's later grammar apart. The
  package holds no `LICENSE`, so upstream's was added. The parser generated again from upstream's
  `grammar.json` is the same, but for the version number in it.
- **A last line with no line break has its colours:** Make's parser is always given one line break more
  than the text holds. It is there whatever the text ends with, so that edits still map.
- **The words about `$(CC)` under "Shell code" were changed:** Bash reads the first letter of the name,
  not the whole name.
- **`document/shell/recipe.rs` says what Bash reads.** A `$(shell …)` inside a recipe is Bash's own
  `$(…)`, read with the text around it. The value of `!=` is Bash too. The `@`, `-` and `+` before a
  recipe line are plain.
- **A recipe line of more than 1,024 parts,** as one with a thousand variables, has Make's colours alone,
  as one over 16 KiB has.
- **`queries/make/highlights.scm`:** directives and make's own targets, as `.PHONY`, are keywords, targets
  and the functions called are functions, and variables are properties. Prerequisites and values are
  plain, and so is a `define`'s body.
- **`queries/make/definitions.scm`:** the rules, named by all their targets, and the `define`s, as macros.
  A rule whose targets all are make's own is none, but for `.DEFAULT`. A rule ends with the last thing of
  its recipe, so a conditional inside a recipe no longer ends it. The grammar puts every conditional after
  a recipe in the rule: one that holds rules or assignments is left out.
- **An ordinary Makefile takes about 0.3 s for each MB** in a release build, as each recipe line is a parse
  of its own. So one of more than about 6 MB stops at highlighting's limit of 2 s, and is plain.

### Step 5: Just's grammar

- **`codebook-tree-sitter-just =0.1.3` as published,** `Language::Just` (public). It adds no other package.
- **`document/shell/just.rs` says what Bash reads.** The grammar has a node for each line, so the lines
  joined by a `\` are gathered there. A line that another goes on in keeps the `-` or `@` it starts with.
- **A backtick's command is Bash too,** which "Shell code" does not name.
- **Of `{{…}}` Bash reads the first letter or digit in it,** as an interpolation may hold any expression.
- **A recipe that starts with `#!`** is read without its indentation and its blank lines. One in a language
  oso does not parse has no colours but those of its interpolations and its `#!` line. The attribute
  `[script]` is not looked at.
- **The limits are Make's:** 16 KiB and 1,024 parts, for joined lines, for a whole `#!` recipe and for a
  backtick. When an edit cuts joined lines past the limit in two, those after it stay plain until they are
  edited.
- **The slow case needs more than "The grammars" says:** a closed part before the bracket, as in
  `f'{{a}}{{a`. A test holds that the parse limits stop it, and that the file stays plain.
- **Many interpolations on one recipe line** cost the square of the line's length, as the scanner asks for its
  column. A file with a line over 16 KiB is not highlighted, which bounds it.
- **`queries/just/definitions.scm`:** the recipes. One starts after its attributes and ends with its last
  line.
- **An ordinary Justfile takes about 0.25 s for each MB** in a release build, so one of more than about 8 MB
  stops at highlighting's limit of 2 s, and is plain.

### Step 6: indentation

In two pull requests: Makefiles and Dockerfiles, then Justfiles.

- **A Makefile's `C-M-\` and `[save] indent`** change only a recipe line that starts with a space, whose
  spaces become one TAB. A line at column 0 stays, as it may be meant to be outside the recipe, and so do
  blank lines. Of lines joined by a `\`, only the first changes. A line that `make` reads itself with spaces
  before it stays too, as a TAB would change what it means: one that starts with a call of a function, as
  `$(error …)`, a variable alone on its line, and any line with a rule's `:`, a shell command's too. `TAB`
  still gives each of them its TAB. `indent::makefile` tells these lines in one pass over the region.
- **A Dockerfile's rules** are `indent::dockerfile` (public), read from the file's start, where `# escape=`
  stands. Past 64 KiB from it, `TAB` leaves a line as it is and `RET` copies the line before's indentation.
- **`TAB` in a Dockerfile** does to its line what `C-M-\` does, which "Indentation" does not name.
- **`RET` in a heredoc's text** copies the line before's indentation. A comment, or a blank line, between
  continued lines ends nothing, as Docker reads them.
- **A heredoc** is one that `RUN`, `COPY` or `ADD` opens, after `ONBUILD` too. Past 16 of them at once, or a
  name of 64 bytes, existing lines are left as they are.
- **Reindenting 29,000 lines** took 30 to 50 ms in a release build, about as long as in Rust.
- **A Justfile's rules** are `indent::just` (public), read from the file's start, as a string may hold any
  line. Past 64 KiB from it, `TAB` leaves a line as it is and `RET` copies the line's own indentation.
- **A recipe's indentation** is its first line's, as written. One of more than 256 bytes is not copied.
- **`RET` in a recipe** copies the indentation of the line it leaves, so on an empty line it starts at
  column 0. After a statement that goes on with a `\`, the new line is one level in.
- **`TAB` on any other line** of a Justfile changes nothing, where it went to the next tab stop.
- **`RET` between `()`, `[]` or `{}`** opens an indented line and puts the closer on its own.

### Step 7: `just-lsp`, and running a recipe

In two pull requests: the refusal to send the command, then the entry, the question and the run.

- **No server is sent `just-lsp.run_recipe`,** a person's own entry for it too. The session refuses it as the
  last step before the command would be written to the server, so no mistake in the app can send it.
- **Which recipe it names** is read by `protocol::Recipe` (`oso-lsp`, public): exactly a name, a file's URI and
  whether a parameter must be given, as `just-lsp` 0.13.1 writes them. A name that `just` does not allow is
  refused, so none can read as an option. An action that has an edit too runs no recipe.
- **A recipe runs only from its own file's buffer.** Its file must be the one of the buffer the actions were
  asked for, which is stricter than "Running a recipe" says.
- **The question** waits in the app. `y` runs `lsp-run-recipe` (`ServerRequest::RunRecipe`, `Person`), which
  does nothing when none waits.
- **The trust** is looked at as the question opens, at `y`, and by the thread just before `just` starts, which
  also checks that the root is still the directory trusted.
- **Taking the trust back ends a recipe that runs,** as `C-x k` in its buffer does, and as it ends the
  project's servers and Flutter runs. An `M-&` goes on, as before: the person typed that command.
- **A recipe marked `[confirm]` does not run from oso** (the author, 2026-12-25). `just` asks a question of its
  own there, and oso closes standard input on purpose. The refusal is `just`'s own behaviour, seen with
  1.52.0: it neither waited nor ran the recipe, but ended with code 1 after `error: recipe NAME was not
  confirmed`, which the output buffer shows. oso does not pass `--yes`, as its question does not show what
  `just` would ask.
- **The file may change between the question and `y`,** by another program: `just` reads what is on disk as
  it starts (the author, 2026-12-25).
- **With no shell found,** no recipe runs, as `SHELL` would have nothing to name.
- **The flows use stand-ins** for `just-lsp` and `just`. The real `just-lsp` was not run with this code.

### Step 8: the Dockerfile's server

In two pull requests: the rule about `FROM`, then the entry for `docker-langserver`.

- **The entry** is `docker-langserver --stdio`, on `PATH` alone, with the base variables alone and no settings.
  It is not told of files changed on disk.
- **The rule holds for every server asked in a Dockerfile** (the author, 2026-12-25), so that a person's own
  entry for the same program has it too. It goes by the buffer's mode, not by the entry.
- **It stands in the one function that every ask goes through,** so typing, a trigger character, an incomplete
  list and `completion-at-point` all meet it.
- **It errs toward not asking.** oso reads up from the cursor over the lines that may join its line, by a `\` or
  a backtick whatever `# escape=` says, and over blank lines and comments between. If one of them may start
  a `FROM`, after `ONBUILD` too, or the instruction starts more than 64 KiB back, no server is asked. So a line of
  a heredoc that starts with `FROM` gets no completion either.
- **`completion-at-point` there says why** in the echo area. As the person types, nothing is said.
- **The flow uses a stand-in.** The real `docker-langserver` was not run with this code.
