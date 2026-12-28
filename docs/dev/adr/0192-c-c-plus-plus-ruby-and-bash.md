# 0192. C, C++, Ruby and Bash

- Status: Accepted, amended by 0215, 0343 (a save may wait up to 1 s for its formatting) and 0364 (a `.h` file whose text is Objective-C's is in that mode)
- Date: 2026-11-29

## Context

[ADR 0111](0111-tree-sitter-highlighting.md) highlights with tree-sitter on worker threads,
within limits, never in a buffer that may hold secrets. [ADR 0147](0147-highlighting-go-typescript-and-javascript.md)
and [ADR 0157](0157-highlighting-html-css-json-and-yaml.md) added languages the same way, with
query parts that several grammars share and, for YAML, oso's copy of a grammar whose scanner
needed a fix. [ADR 0138](0138-language-servers.md) gives each mode one server from a built-in
table, started only in a trusted project. [ADR 0190](0190-emacs-motion-by-expressions-defuns-paragraphs-and-sentences.md)
gives each mode a sexp table and defun heads by line, and the worker's definitions queries.

The author asked on 2026-11-29 for C++, Ruby and Bash: highlighting with tree-sitter, and the
language servers clangd, a Ruby server and bash-language-server, with ShellCheck diagnostics and
shfmt where found. A `.c`, `.cpp`, `.rb` or `.sh` file opens in Fundamental mode today.

Two things the servers need are missing from ADR 0138:

- **Pull diagnostics.** oso takes the diagnostics a server publishes (`publishDiagnostics`).
  ruby-lsp sends its diagnostics only when asked (`textDocument/diagnostic`), so with it oso
  would show none. ADR 0138 lists pull diagnostics as a follow-up.
- **Formatting.** shfmt (through bash-language-server) and clang-format (through clangd) answer
  `textDocument/formatting`, which oso never sends. ADR 0138 lists format on save as a
  follow-up.

What does not change: the worker, its schedule and limits (2 MiB, 5 s for a first parse and 1 s
for a later one, 2 s of highlighting, 256 matches in progress, 1 KiB read by a predicate, 16 KiB
pieces, no line longer than 16 KiB), the eleven highlight classes, the secret rules, trust, and
ADR 0118's holds on what an agent's open or save starts.

### The dependencies

Researched on 2026-11-29: each `.crate` downloaded and read, and its C compiled alone with
`clang -O2 -std=c11` outside the workspace; nothing added or built in it. `cargo deny` and
`cargo audit` in a scratch copy of the workspace are left to the `add-dependency` step.

| Crate | Version | Licence | What it builds | Notes |
|---|---|---|---|---|
| `tree-sitter-c` | `=0.24.2` (2026-04-22) | MIT | `parser.c` 3.9 MB, no external scanner | tree-sitter org; ABI 15 |
| `tree-sitter-cpp` | `=0.23.4` (2024-11-11) | MIT | `parser.c` 17.3 MB, `scanner.c` 5 KB | tree-sitter org; ABI 14; generated from C's grammar; its scanner keeps a raw string's delimiter, at most 16 characters |
| `tree-sitter-ruby` | `=0.23.1` (2024-11-11) | MIT | `parser.c` 15.3 MB, `scanner.c` 37 KB | tree-sitter org; ABI 14; the scanner keeps stacks of literals and heredocs |
| `tree-sitter-bash` | `=0.25.1` (2025-12-02) | MIT | `parser.c` 9.9 MB, `scanner.c` 46 KB | tree-sitter org; ABI 15; the scanner keeps a stack of heredocs |

- **Four crates are new to `Cargo.lock`,** and nothing else is expected: each needs only `cc`
  and `tree-sitter-language`, locked at 1.2.63 and 0.1.9. ABI 14 and 15 are within tree-sitter
  0.27.1's range. RustSec lists nothing against them. Each is the newest release.
  `tree-sitter-cpp`'s and `tree-sitter-ruby`'s packages hold no `LICENSE` file; their metadata
  says MIT, and the repositories' files name the holders the queries credit.
- **`unsafe`:** one `LanguageFn::from_raw` per grammar. **`build.rs`:** `cc` compiles the C as
  C11, with `/utf-8` on MSVC; Ruby's and Bash's add `-Wno-unused-value`, and C's has a branch
  for `wasm32` that oso's targets never take.
- **Ruby's scanner needs a fix** that no release carries (Q10): it can write past what
  tree-sitter gives it to serialize heredocs into, and read back a long heredoc's word wrongly.
  Upstream fixed it on 2026-03-10 (commit `ad907a69`, `src/scanner.c` only) and has not
  released since 2024-11. Bash's scanner checks the room before each write, and C++'s holds at
  most 16 characters.
- **Cost:** each file compiles in under 0.8 s with `clang -O2`. The objects hold about 7.5 MB
  (C++ 3.43 MB, Ruby 2.11 MB, Bash 1.37 MB, C 0.63 MB; measured the same way, Go's is 0.23 MB,
  Rust's 1.13 MB, TypeScript's 1.43 MB), so the release binary grows from about 27.2 MB to about
  34.7 MB. About 46 MB more C is compiled once per clean build.
- **C++'s grammar was generated from an older C:** of C 0.24.2's node kinds, it lacks
  `macro_type_specifier`, `variadic_parameter` and the anonymous `auto`.
- **Windows:** `just clippy-windows`'s stub compiler serves any crate that builds C with `cc`.

### The servers

- **clangd** reads a compilation database (`compile_commands.json`, or `compile_flags.txt`)
  that it finds in each file's directories and their `build/`; without one it guesses flags, and
  a real project's includes are reported as not found. It runs a compiler only when told which
  with `--query-driver`. Its background index writes `.cache/clangd/index/` beside the
  database. macOS's Command Line Tools put `/usr/bin/clangd` on `PATH`.
- **ruby-lsp** (0.26.11, 2026-08, MIT; the server of VS Code's Ruby extension) parses with
  Prism. In a project with a Gemfile it writes `.ruby-lsp/` under the root (with its own
  `.gitignore`), runs `bundle install` and, at most daily, `bundle update` for its own gems
  there, which can reach rubygems.org, then runs again under `bundle exec`: it evaluates the
  project's Gemfile and loads the add-ons of the gems in its bundle. It needs Ruby 3.0 or later.
  Its diagnostics, RuboCop's when RuboCop is in the bundle, are pull only.
- **solargraph** (0.62.2, 2026-11, MIT) publishes diagnostics when told to, reads
  `.solargraph.yml`, whose `plugins` it loads, and is weaker on code without YARD types.
- **bash-language-server** (5.8.1, 2026-09, MIT, Node 20 or later) runs `shellcheck` and `shfmt`
  itself, by the paths its settings (`shellcheckPath`, `shfmt.path`, section `bashIde`) give,
  `"shellcheck"` and `"shfmt"` by default, found on its own `PATH`; an empty path turns one off.
  ShellCheck runs on each change, with a 10 s limit. Its only network feature, explainshell, is
  off unless an endpoint is set. ShellCheck refuses zsh.

## Decision

The author chose on 2026-11-29, through the coordinator, every recommendation below (Q1–Q14),
with one ADR for the four languages, indentation in a later ADR, and formatting in this one.
Each part names its question.

### Modes and file names (Q1–Q3, Q5)

- **`Mode` gains `C`, `Cpp`, `Ruby` and `Bash`,** named `C`, `C++`, `Ruby` and `Bash` in the
  modeline, `c`, `cpp`, `ruby` and `bash` in the configuration (`c++` is no bare TOML key), set
  by hand with `c-mode`, `cpp-mode`, `ruby-mode` and `bash-mode` (reach `Look`). By the file's
  name, ignoring ASCII case:
  - **C:** `.c`.
  - **C++:** `.cpp`, `.cc`, `.cxx`, `.c++`, `.hpp`, `.hh`, `.hxx`, `.h++`, `.inl`, `.ipp`,
    `.tpp`, `.cppm`, `.ixx`, and **`.h`** (Q2): C++'s grammar reads a C header well, while a
    C++ header read as C goes wrong at every `class` and `template`. `c-mode` switches a C
    header by hand.
  - **Ruby:** `.rb`, `.rake`, `.gemspec`, `.ru`, `.podspec`, `.jbuilder`, `.builder`, and the
    names `Gemfile`, `Rakefile`, `Guardfile`, `Podfile`, `Brewfile`, `Vagrantfile`, `Capfile`,
    `Fastfile`, `Dangerfile`, `Steepfile`, `.irbrc` and `.pryrc`. Not `Gemfile.lock`, `.erb` or
    `.rbs`, which are other languages.
  - **Bash:** `.sh`, `.bash`, `.command`, and the names `.bashrc`, `.bash_profile`,
    `.bash_login`, `.bash_logout`, `.bash_aliases`, `.profile` and `.envrc`; and zsh's
    (Q5): `.zsh`, `.zshrc`, `.zshenv`, `.zprofile`, `.zlogin` and `.zlogout`. Not `.bats` or
    `.fish`.
- **C comes along** (Q1): it costs 0.63 MB, C++'s query is built on a C part anyway, and clangd
  serves both.
- **A zsh file is in Bash mode with no server** (Q5): the built-in bash-language-server entry
  skips it, so its visit starts nothing and it is opened with no server. Its grammar is Bash's,
  which reads most of zsh.
- **Shebangs** (Q3), a later step: a file whose name has no extension and gives Fundamental
  (`bin/setup`, a git hook; the author's choice at step 6, so `notes.txt` and `x.py` keep
  Fundamental) takes its mode from the loaded text's first line, at most 128 bytes, when it is
  `#!` and an interpreter's path, or `/usr/bin/env` (with `-S` or not) and a name: `bash`,
  `sh`, `dash`, `ksh` and `zsh` are Bash (zsh with no server, as above), `ruby`, `jruby` and
  `truffleruby` Ruby, a version after the name allowed (`ruby3.3`, `bash5`). It is set when
  the file is loaded and judged ordinary; a buffer that may hold secrets keeps Fundamental, as
  its mode is visible to agents. Every place that asks which mode a file's buffer should have,
  such as opening the buffers that fit a server that starts, uses the same rule. A review's
  sides go by name only.
- **Indentation until rules come** (Q8): a line keeps the one before's, as in ADR 0138's modes,
  at two spaces in Ruby and Bash and four in C and C++, tabs eight wide, under EditorConfig.
  `[modes.c]`, `[modes.cpp]`, `[modes.ruby]` and `[modes.bash]` set them.
- **The protocol's language names:** `c`, `cpp`, `ruby` and `shellscript`.

### Grammars and queries (Q6, Q10)

- **The four crates, at the versions above,** each an exact version, each `build.rs` and
  scanner diff read before a bump (T2), listed in `deny.toml` as used only by `oso-syntax`.
- **`Language` gains `C`, `Cpp`, `Ruby` and `Bash`.**
- **oso's copy of tree-sitter-ruby** (Q10), as ADR 0157's of YAML: `patches/tree-sitter-ruby/`,
  the published `.crate` unpacked unchanged on its own commit, then upstream's change to
  `src/scanner.c` on the next, wired through `[patch.crates-io]`, every file in
  `patches/tree-sitter-ruby.sha256` under the guard test, and a section in `patches/README.md`.
  It is dropped at a release that carries the change.
- **oso's own queries,** written from each grammar's upstream query (MIT, credited in the
  file's header), cut to the eleven classes, only `#eq?`, `#match?` and `#any-of?`; upstream
  Ruby's `#is-not? local` goes. Nothing is captured inside a comment.
  - **Parts:** `queries/c` compiles against both grammars and leaves out the three kinds C++
    lacks; C's query is `c`, C++'s is `cpp` then `c`, the specific first.
  - **C and C++:** keywords and `this` are `Keyword`; primitive types, type names and `auto`
    `Type`; functions and methods, declared and called, and templates' names `Function`;
    numbers, `true`, `false`, `nullptr`, `NULL`, enumerators and all-caps names `Constant`;
    fields `Property`; strings, raw strings, characters and `<stdio.h>` `String`;
    preprocessor directives, a `#define`'s name and attributes (`[[nodiscard]]`) `Macro`, as
    Rust's attributes and macros are. Namespaces stay plain, as Go's packages do.
  - **Ruby:** keywords, `self` and `super` `Keyword`; constants `Type`, all-caps ones
    `Constant`; method names where defined, and calls with a receiver or arguments, `Function`;
    a bare identifier stays plain, as no locals query tells a call from a variable; symbols
    `Constant`, as Emacs's ruby-ts-mode draws them, and a hash's `key:` `Property`; `@x`, `@@x`
    and `$x` `Property`; `nil`, `true`, `false`, numbers and `__FILE__` `Constant`; strings,
    heredocs, regular expressions, `%w[]` and backtick commands `String`, the code in `#{…}`
    drawn as code; comments and `=begin` blocks `Comment`.
  - **Bash:** keywords `Keyword`; command names and defined functions `Function`; variable
    names (`$x`, `${x}`, `x=`) `Property`; strings, heredoc bodies and `$'…'` `String`, the code
    in `$(…)` and `${…}` drawn as code; numbers and file descriptors `Constant`; the `#!` line
    `Comment`. Options (`-f`) stay plain.
- **No injections** (Q6): a heredoc's or raw string's text stays a `String` whatever its name.
- **Fences:** `c` and `h` are C; `cpp`, `c++`, `cc`, `cxx` and `hpp` C++; `rb` and `ruby` Ruby;
  `sh`, `bash`, `shell`, `shellscript` and `zsh` Bash. Not `console`, which holds prompts and
  output. clangd's hover has `cpp` fences and ruby-lsp's `ruby`.
- **Definitions queries** (ADR 0190, step 7) for the four, from upstream's tags queries where
  there are some (C, C++, Ruby): functions, methods, classes, structs, namespaces and modules,
  enums; Bash's is oso's own, its functions.

### Motion (ADR 0190)

- **`sexp::Table` gains `C` (C and C++), `Ruby` and `Shell`:** C's `"` and `'` strings and
  `//` and `/* */` comments where no highlights are; Ruby's names ending in `?` or `!`, `@` and
  `$` before a name, `:` before a symbol, `#` comments; the shell's `-`, `$` and `.` within a
  word, `#` comments. `def … end` as one sexp in Ruby is left for later.
- **Defun heads by line:** in C and C++, a line at column 0 that starts with a name (or a
  destructor's `~`), as a function's, a type's or a variable's declaration does, but not one
  that starts with `namespace`, `extern`, `using`, `template`, `return`, `case`, `default` or
  `else`, nor a label, nor one ending with `,` or `\`, which a declaration or a macro goes on
  past; its defun ends as in the other languages of braces. A namespace's and a linkage
  block's contents are seldom indented, so those lines would hold every defun after them; a
  `template<…>` line goes with what it declares. In Ruby `def`, `class` and `module`, after
  `private` and its kin, at any indentation, ending before the next of the same or a higher
  level. In Bash `function NAME` and `NAME()`, at any indentation. The definitions' ranges win
  where the worker sends them.

### Servers (Q4, Q7, Q11)

The table gains three entries; each starts only in a trusted project, as every server does.

| Modes | Server | Found | Settings oso sends | `env` |
|---|---|---|---|---|
| C, C++ | `clangd` | `PATH` | none | `SDKROOT`, `DEVELOPER_DIR`, `CPATH`, `C_INCLUDE_PATH`, `CPLUS_INCLUDE_PATH`, `XDG_CACHE_HOME` |
| Ruby | `ruby-lsp` | `PATH` | none | below |
| Bash (not zsh's files) | `bash-language-server start` | `PATH` | section `bashIde`: `shellcheckPath`, `shfmt.path`, `explainshellEndpoint = ""` | none |

- **clangd** (Q7) runs with no arguments: no `--query-driver`, so it runs no compiler. When it
  starts, a look at metadata only finds whether `compile_commands.json`,
  `build/compile_commands.json` or `compile_flags.txt` is under the root; if none is, `*LSP*`
  and `*Messages*` say once a project `clangd: no compile_commands.json under ROOT; it guesses
  the flags`. oso never makes one: that is a build.
- **ruby-lsp** (Q4). Its `env`: `GEM_HOME`, `GEM_PATH`, `GEM_SPEC_CACHE`, `BUNDLE_PATH`,
  `BUNDLE_APP_CONFIG`, `BUNDLE_USER_HOME`, `BUNDLE_USER_CONFIG`, `BUNDLE_USER_CACHE`,
  `BUNDLE_WITH`, `BUNDLE_WITHOUT`, `RUBY_ROOT`, `RUBY_ENGINE`, `RUBY_VERSION`, `RBENV_ROOT`,
  `RBENV_VERSION`, `ASDF_DIR`, `ASDF_DATA_DIR`, `MISE_DATA_DIR`, `MISE_CONFIG_DIR`,
  `MISE_CACHE_DIR`, `MISE_STATE_DIR`, `XDG_DATA_HOME`, `XDG_CONFIG_HOME` and `XDG_CACHE_HOME`.
  Never `BUNDLE_GEMFILE`, with which ruby-lsp would not compose its own bundle; `RUBYOPT` and
  `RUBYLIB` only as the person adds them. solargraph is a person's entry:
  `[lsp.servers.solargraph] modes = ["ruby"]`, `command = ["solargraph", "stdio"]`.
- **bash-language-server's helpers** (Q11): on the server's thread, before it starts, oso finds
  `shellcheck` and `shfmt` as it finds every program (`PATH`, never the project, the current
  directory or a relative entry) and gives their absolute paths in the settings, or `""` for
  one not found, which `*LSP*` and `*Messages*` then say once a project (`shellcheck is not
  installed: no lint`). A path in the person's `options` wins, merged as ever. The entry names
  its helpers and the settings they fill; no other entry has any.
- **Trust covers what the servers do:** ruby-lsp's bundle runs the project's Gemfile and gems
  and can reach rubygems.org, as taplo can reach a schema (ADR 0138, step 5); clangd and
  ruby-lsp write `.cache/clangd/` and `.ruby-lsp/` into the project, as rust-analyzer writes
  `target/rust-analyzer`.

### Pull diagnostics (Q4)

- **`initialize` claims `textDocument.diagnostic`,** with no dynamic registration and no related
  documents, and `workspace.diagnostics.refreshSupport`.
- **A server that offers `diagnosticProvider` is asked** for a document's diagnostics after it is
  opened, after each change once the person pauses (as completion as you type waits), and after
  a save, one ask a document at a time: a newer ask cancels the older (`$/cancelRequest`). It
  sends the last `resultId`; `unchanged` keeps the report, `full` replaces it.
- **When it says `interFileDependencies`,** a save asks again for every document it follows.
  `workspace/diagnostic/refresh` asks again for all of them, at most 8 at once. A
  `ServerCancelled` answer that asks for a retry is asked again after the next pause.
- **A pulled report is a published report** to the rest of oso: the same bounds (ADR 0138,
  Bounds), mapped through the edits since the revision asked about, shown, listed, and read by
  agents the same way. A server that both publishes and answers keeps the two apart, and shows
  both.
- No workspace pull (`workspace/diagnostic`): only open documents are asked about.

### Formatting (Q12–Q14)

- **`lsp-format-buffer`** asks the buffer's server for `textDocument/formatting`, with
  `tabSize` and `insertSpaces` from the buffer's indentation, and applies the answer. It is
  `M-x` only, with no key (Q13), as `lsp-rename` (ADR 0138, step 14, Q2), since `C-c` and a
  letter are the person's. Reach `Person`: answering can make the server run a program (shfmt,
  clang-format, RuboCop), and agents format with their own tools.
- **Not on save** (Q14): a save never waits on a server. Format on save stays ADR 0138's
  follow-up, its own `Program` kind under ADR 0118.
- **The answer applies whole or not at all:** edits for that document only, against the revision
  asked about, inside the text, not overlapping, at most 65,536 edits and 16 MiB of new text. A
  buffer changed since the ask is not touched: `Buffer changed while formatting; format again`.
  It is one change for undo, every cursor and mark mapped through it, and the buffer is left
  unsaved, as Eglot leaves it.
- **It waits 30 s,** as a rename does; `C-g` stops it and tells the server. A server that does
  not offer `documentFormattingProvider` is said so: `clangd does not format`. With shfmt not
  found, bash-language-server says nothing, so the echo area says `shfmt is not installed`.
- **Only the whole buffer** (Q12). Range formatting (`lsp-format-region`) waits.
- A buffer that may hold secrets is never sent, as ever: `No server for a buffer that may hold
  secrets`.

### Tests and measuring

- For each grammar, as ADR 0147 and 0157: its captures, its query compiled with only the allowed
  predicates, comments as one run, line breaks plain, a parse, the property tests (an incremental
  parse is the same history fed one string; highlights in slices are highlights in one call)
  with a seed of each and atoms (`template<`, `#{`, `$(`, `<<A`), the random and crafted texts
  on a small stack, fences, definitions. Ruby's heredocs past 255 bytes and many open at once.
- `just perf` does not change; `syntax_perf` takes `c`, `cpp`, `ruby` and `bash`, and its
  numbers, real and crafted, go under As built.
- Servers: the entries, the helpers found and not found, zsh's files skipped, the database note;
  pull and formatting against fake servers, end to end.

### Steps

1. This ADR, and the modes: names, commands, `[modes.*]`, language names, sexp tables and defun
   heads by line, with no grammar yet.
2. Grammars, after step 1, each its own pull request, developed side by side and merged one at a
   time: (a) C and C++, (b) Ruby with oso's copy, (c) Bash.
3. clangd and bash-language-server, after step 1.
4. Pull diagnostics and ruby-lsp, after step 1.
5. Formatting, after step 1.
6. Shebangs, after step 3.

Steps 2, 3, 4 and 5 can run side by side.

### Public items

- `oso_core::buffer::Mode::{C, Cpp, Ruby, Bash}`.
- `Editor::set_mode_indents(&mut self, indents: [(Mode, Settings, Origins); 18])`, from 14.
- `oso_core::sexp::Table::{C, Ruby, Shell}`.
- `oso_core::editor::ServerRequest::Format(BufferId)` and `ServerRequest::CancelFormat`.
- `oso_syntax::Language::{C, Cpp, Ruby, Bash}`.
- `oso_lsp::server::AskKind::Format`; `oso_lsp::server::AskContext::Format { tab_size: u32,
  spaces: bool }`; `oso_lsp::server::Answered::Formatted(OpenEdit)`; and
  `oso_lsp::protocol::Formatting { offers: bool }` with
  `pub fn formatting(capabilities: &serde_json::Value) -> Formatting`, as `Renaming` and
  `renaming` are.
- Step 6: `Mode::for_interpreter(first_line: &[u8]) -> Option<Mode>`, and (the author's
  choice at step 6) `Buffer::file_mode(&self) -> Mode` and
  `Buffer::interpreter(&self) -> Option<&'static str>`.
- Pull diagnostics: none expected; the session pulls on its own thread and reports
  `Diagnosed::Open` as before. Any the step finds go to the author first.

## Changes to accepted ADRs

Each passage stays in its ADR as written; what holds now follows it. The status of each ADR named
gains `amended by 0192`.

- [ADR 0111](0111-tree-sitter-highlighting.md), Q7, "The mode comes from the file's name only
  … no shebang": a file whose name has no extension and gives Fundamental takes its mode from a
  shebang (step 6).
  Its fences' info strings: C, C++, Ruby and Bash too.
- [ADR 0147](0147-highlighting-go-typescript-and-javascript.md), Q3's shared parts: `c` too.
- [ADR 0157](0157-highlighting-html-css-json-and-yaml.md), Q10: oso keeps a second copy,
  tree-sitter-ruby's.
- [ADR 0138](0138-language-servers.md): its table gains clangd, ruby-lsp and
  bash-language-server; an entry may name helpers; "pull diagnostics" and the formatting part of
  "format on save" are no longer follow-ups; `Editor::set_mode_indents` takes 18 modes; its
  document language names gain `c`, `cpp`, `ruby` and `shellscript`; a mode's server may skip
  some of its files (zsh's).
- [ADR 0115](0115-indentation.md) and [ADR 0164](0164-indenting-the-web-languages-and-go.md):
  `[modes.c]`, `[modes.cpp]`, `[modes.ruby]` and `[modes.bash]`, at the defaults above.
- [ADR 0190](0190-emacs-motion-by-expressions-defuns-paragraphs-and-sentences.md): `Table`'s
  variants and the defun heads above, and four more definitions queries.

## Consequences

- C, C++, Ruby and Bash files are in colour, with their servers in trusted projects; so is their
  code in Markdown and in a server's hover.
- Every server that answers `textDocument/diagnostic` or `textDocument/formatting` gains by it,
  not only these three (gopls with gofumpt, rust-analyzer with rustfmt).
- The release binary grows by about 7.5 MB, a quarter, twice ADR 0147's; about 46 MB more C is
  compiled once per clean build.
- Four more grammars' C runs on untrusted files (ADR 0111 Q11). oso keeps a second third-party
  copy, until upstream releases Ruby's fix. tree-sitter-cpp and tree-sitter-ruby have had no
  release since 2024-11.
- clangd and ruby-lsp write into the project, and ruby-lsp's bundle can reach the network.
- Follow-ups: indentation for the four modes (its own ADR, C and C++ first); range formatting
  and format on save; Ruby's `def … end` as a sexp; a configured table of names to modes, for a
  C header.

## Alternatives considered

- **C++ only, `.c` Fundamental** (Q1): the C part is written anyway, and costs 0.63 MB.
- **`.h` as C,** as Emacs has it (Q2): C++ headers go wrong everywhere. **From the file's text,**
  as Emacs's `c-or-c++-mode`: against ADR 0111's rule, and a guess.
- **No shebangs** (Q3): `bin/setup` and git hooks would stay plain. **For every file:** a
  `.txt` with a `#!` line would change mode. **For every name that gives Fundamental** (step 6):
  the same for `.txt`, `.py` and any extension oso does not know.
- **solargraph** (Q4): publishes diagnostics, so no pull is needed, but it is weaker on untyped
  code, and its `.solargraph.yml` loads plugins. **ruby-lsp without diagnostics for now:** Ruby
  would show none.
- **zsh as Fundamental, or with bash-language-server** (Q5): no colour, or ShellCheck's refusal
  for every zsh file with a shebang.
- **Heredocs named after a language as that language** (Q6): SQL, the common name, has no
  grammar here.
- **Saying nothing without a compilation database** (Q7): clangd's wrong includes would read as
  oso's fault.
- **Four spaces everywhere** (Q8): against Ruby's and the shell's usual style.
- **Waiting for upstream's release** (Q10): no Ruby until an unknown date.
- **Letting bash-language-server find ShellCheck and shfmt** (Q11): silent when they are
  missing, and found by the server's own rules, not oso's.
- **A key for formatting, or format on save** (Q13, Q14): `C-c` and a letter are the person's;
  a save would wait on a server, and an agent's save would start a program.
- **One ADR per language:** three times the same dependency review, modes and server table.

## As built

### Step 1: the modes

- **`Mode::C`, `Mode::Cpp`, `Mode::Ruby` and `Mode::Bash`** (public), by the names and
  extensions above: the exact names in `RUBY_NAMES` and `SHELL_NAMES`, the extensions ignoring
  ASCII case, so `.C` is C. The command is `cpp-mode`, not Emacs's `c++-mode`: the registry
  takes only lower-case kebab-case names, and `cpp` is the configuration's name too. Each keeps the line before's indentation (`indent::fundamental`),
  at the defaults of Q8, and has its `[modes.<name>]` table, so `Editor::set_mode_indents`
  takes 18 modes. Each has its command, reach `Look`, and its protocol language name. No
  grammar yet: `Buffer::can_highlight` and `Language::of` leave them out, and the tip crate's
  test that the two agree covers them. No server entry yet.
- **`sexp::Table::C`, `Table::Ruby` and `Table::Shell`** (public), from `Table::of`. With no
  highlights, a line is lexed as: C's `"` and `'` strings with escapes, `//` and `/* */`;
  Ruby's `"`, `'` and `` ` `` strings with escapes and `#` comments; the shell's `"` and `` ` ``
  with escapes, `'` without, and `#` only where a word starts (at the line's start, or after a
  blank, `;`, `&`, `|`, `(` or `)`), so `$#` and `a#b` are code. Symbol characters: Ruby's
  `@`, `$`, `?` and `!`; the shell's `-`, `$` and `.`.
- **Defun heads by line,** as the Decision has them (`sexp/heads.rs`): C's rule needs the
  line's start at column 0, Ruby's ends by level (`Ends::Level`), and the shell's by braces.

### Step 2a: C and C++

- **`tree-sitter-c` 0.24.2 and `tree-sitter-cpp` 0.23.4,** exact, in `deny.toml` as used only by
  `oso-syntax`; `Cargo.lock` gains those two and nothing else. Their `build.rs` files and C++'s
  scanner are as the Context says.
- **`Language::C` and `Language::Cpp`** (public), `Mode::C` and `Mode::Cpp` highlightable
  unless the buffer may hold secrets, and both in `Language::ALL`.
- **The queries:** C's is `queries/c`, C++'s `queries/cpp` then `queries/c`. The preprocessor's
  directives and the names a `#define`, `#ifdef` or `#elifdef` names are `Macro`, before calls and
  constants, so `MAX` is a macro where defined and a function where called; an all-caps field
  is `Constant` too; `unsigned long` is one `Type`; a destructor's and an operator's whole name
  (`~Box`, `operator==`) is `Function`. A `#define`'s value is one token to both grammars, so it
  stays plain, and so does a `//` comment after it, which the grammars read as part of the
  value; a `/* */` comment there is a comment. The queries' test reads past quoted tokens now,
  since C's `"#include"` holds a `#`.
- **Definitions:** in C, a function where it is defined (behind one or two layers of
  declarator, as `*` makes), a struct, union or enum with its body, and a typedef, all `Type`
  but the functions. In C++ also: a function defined in a class, or by a qualified name, is a
  method, named in full (`app::Box::run`, `Box::operator==`), and so are destructors and
  operators; a class with its body is a type, a namespace a module (`a::b` whole). A template's
  defun starts after its `template<…>`, as JavaScript's starts after `export`; prototypes are
  none. A declarator's layers are matched by any node, not named, as each named nesting costs
  4–5 ms more to compile in C++'s grammar.
- **Fences:** `c` and `h` C, `cpp`, `c++`, `cc`, `cxx` and `hpp` C++, ignoring ASCII case.
- **A document's queries compile in more than one slice when they must** (`highlight.rs`,
  `prepare`): one after another at its first call, the next only while what is left of the slice
  is as long as the last compile took, so C++'s two share no slice. A call that leaves one
  waiting is `Paused`. Found by the performance review: before, both fell in one slice of
  about 57 ms.
- **Measured** with `syntax_perf`, release, on the author's Mac, with other sessions building
  (load about 4 to 7). Inputs: 2 MiB of curl's and zstd's C; of libc++'s headers (LLVM's
  style, from the SDK); of the other C++ in the crates oso depends on; and of the C headers of
  curl, zstd and zlib, which open in C++ mode:

  | Input, 2 MiB | Parse | Parse and highlight | In 20 ms slices | After one key | Peak memory |
  |---|---|---|---|---|---|
  | C, curl and zstd | 92–112 ms | 178–197 ms | 9, the longest 20.0 ms | 3.4 ms | 114 MB |
  | C++, libc++'s headers | 180–199 ms | 311–338 ms | 16–17, the longest 24–27 ms | 100–109 ms | 131 MB |
  | C++, other | 183–187 ms | 344–351 ms | 18–19, the longest 24–25 ms | 25–26 ms | 166 MB |
  | C headers, as C++ | 65–69 ms | 159–173 ms | 7–9, the longest 24–26 ms | 15–16 ms | 91 MB |
  | Rust (oso-core, for comparison) | 103–107 ms | 250–253 ms | 13–14, the longest 20.0 ms | 5.6–6.3 ms | 179 MB |

  In C++ the longest slice is each query's compile. "After one key" is in one call; in slices
  it takes 1 slice in C and in C headers, and 2 to 6 in C++, the longest 20–24 ms. C++'s cost
  is the grammar's incremental parse, not the queries: typed at nine places in libc++'s
  headers, 101–120 ms each, and C's grammar reads the same text, which it takes for broken C,
  in 400 ms. Typing steadily in such a header keeps one of the worker's two threads busy, and
  colour comes 100–200 ms after the keys.
- **Compiling the queries,** release, fresh each time, 5 runs: C's highlights 2.7–3.3 ms and
  definitions 2.4–2.9 ms; C++'s 17–26 ms and 23 ms (Rust's together 9–10 ms, TypeScript's
  17 ms). C++'s grammar is large: tree-sitter spends about 2.7 ms on any query for it. It
  happens once a session on each of the worker's threads; the first, which loads the grammar's
  tables, took 29 ms. A C++ fence compiles only the highlights.
- **Crafted texts** of 2 MiB in lines of 100 bytes, a few characters repeated (`(`, `{`, `a<`,
  `template<`, `#if X`, `/*`, `f(`, `"`, `R"(`, `[[`, `(T)`, `a[`, `[](){`): each parses within
  the first parse's 5 s (`f(` and `(T)` in 1.2–3.7 s) but C++'s `a<`, which reaches it; the
  highlighting then reaches its limits and stays plain, but for `"` and `[[` (1.1–1.6 s) and
  C++'s `R"(` (56 ms), which are highlighted, as Rust's grammar does on such texts.
- **Tests:** each grammar's captures, C read alike by both, comments as one run (after a
  directive too), line breaks plain, a parse of each, the definitions of each, fences, C++'s
  queries compiled in two short slices with what one call gives, and the two languages in the
  property tests (seeds and pieces appended: `template<`, `#if X`, `R"(`, `::`, a `cpp` fence)
  and the random and crafted texts (`template<`, `a<`, `#if X`, `R"(`, a `cpp` fence); in
  `oso-core`, that both modes can be highlighted and their secret buffers cannot.
- **Left as they are:**
  - Motion by expressions inside a `#define`'s value: the value is one token, plain in the
    highlights, so once the buffer is highlighted a bracket in a string, a character or a `//`
    comment there counts as code (`#define LP '('`), where step 1's lexing of the line had it
    right. In `open-questions.md`.
  - A call or a declaration qualified past two levels (`a::b::C::run`) leaves its name plain; a
    method returning a pointer is found behind one layer; `operator bool()` and an explicit
    specialization are no defuns. C's storage class `auto` is plain, as the shared part cannot
    name it.
  - C++'s scanner keeps a raw string's delimiter in `wchar_t`, 16 bits on Windows: there a
    delimiter with a character past U+FFFF never closes, and the rest of the file is a string.
    Colour only; upstream's.

### Step 2b: Ruby

- **tree-sitter-ruby 0.23.1 from oso's copy** in `patches/tree-sitter-ruby/`: the published
  `.crate` unpacked unchanged (its sha256 the one crates.io's index gives), then upstream's
  commit `ad907a69`, its change to `src/scanner.c` only, bounding what the scanner serializes;
  `[patch.crates-io]`, the workspace's `exclude`, `patches/tree-sitter-ruby.sha256` under the
  guard test, and a section in `patches/README.md`. RustSec lists nothing for it.
- **`Language::Ruby`** (public), `Buffer::can_highlight` takes `Mode::Ruby`, fences `rb` and
  `ruby`, and `syntax_perf` takes `ruby`.
- **The query,** as the Decision has it, and where it had to choose:
  - `private`, `protected`, `public`, `private_constant` and `module_function` are `Keyword`,
    with arguments too (`private def x`).
  - An all-caps constant needs two characters: `C` names a class, so it is a `Type`.
  - A string's, a regular expression's, a backtick command's and a word array's delimiters are
    `String` with their text, a delimited symbol's `Constant`, and an interpolation's `#{` and
    `}` plain, as JavaScript's `${` and `}` are. A word array is a run a word, so `C-M-f` takes
    `%w[a` as one sexp.
  - `alias`'s names are `Function`, as a method's are; `__FILE__`, `__LINE__` and
    `__ENCODING__`, which the grammar parses as names, `Constant`.
- **The definitions query,** from upstream's tags query: `def` and `def self.x` are methods,
  `class` a type and `module` a module; of `A::B` the name is `B`. A `class << self` is none of
  its own, and `alias` none.
- **Tests:** captures, the code in `#{…}` (strings, regular expressions, commands, symbols,
  heredocs), heredocs, a long heredoc word fresh and after edits inside it, comments as one
  run, line breaks plain, a parse, a fence, the definitions; the property tests gain a Ruby
  seed, a Markdown seed with Ruby fences and Ruby's pieces; the crafted tests gain `#{"`, `%w(`,
  `<<A ` and `do |x|`, and heredocs at every length around what the scanner keeps, one and two
  at once, a few and many open, and as many as a 16 KiB line opens.
- **Measured** with `syntax_perf`, release, on the author's Mac, with other sessions building.
  Input: 2 MiB of Rails' `activerecord/lib` and `actionpack/lib`:

  | Input, 2 MiB | Parse | Parse and highlight | In 20 ms slices | After one key | Peak memory |
  |---|---|---|---|---|---|
  | Ruby, Rails | 108 ms | 205 ms | 10, the longest 20.0 ms | 1.3 ms | 141 MB |
  | Rust (oso-core, for comparison) | 92 ms | 224 ms | 12, the longest 20.0 ms | 4.3 ms | 166 MB |

  "After one key" is in one call, and one slice. A string, a regular expression or a heredoc
  left open at the top of the same text costs 3–6 ms a key, a word array 134 ms. Crafted texts of
  2 MiB, a few characters repeated (`"#{`, `%w(`, `x do |y|`, `(`, `{`, long method chains,
  nested `module`, `class` and `def`, heredocs many to a line), are highlighted, or reach a
  first parse's 5 s or the highlighting limits and stay plain, as the same kinds of text do in
  Rust's grammar.

### Step 2c: Bash

- **tree-sitter-bash 0.25.1 from oso's copy** in `patches/tree-sitter-bash/`: the published
  `.crate` unpacked unchanged (its sha256 the one crates.io's index gives), then oso's change:
  two lines of `src/scanner.c`, where a brace range's digits are read, take `iswdigit`, a
  character class check that also takes code points above 255, as the scanner's other checks
  do; upstream has not made it. `[patch.crates-io]`, the workspace's `exclude`,
  `patches/tree-sitter-bash.sha256` under the guard test, and a section in `patches/README.md`.
  The whole scanner was read: when its stack of heredocs does not fit tree-sitter's buffer it
  serializes nothing, and the scanner starts again from an empty state.
- **`Language::Bash`** (public), for `Mode::Bash`, so zsh's files too; `Buffer::can_highlight`
  allows it.
- **oso's queries,** `queries/bash/highlights.scm` from upstream's, and
  `queries/bash/definitions.scm`, oso's own: a `function_definition`, in either form, whatever
  its body, is a function. Keywords are upstream's, the declaration commands (`declare`,
  `local`, `readonly`, `typeset`) and `unsetenv`, which the grammar reads as `unset`; `$1`,
  `$@` and `$?` are variables as `$x` is. A
  double-quoted string's `"` and text are `String`, so the code in its `$(…)`, `${…}` and `$x`
  is code, its words and `$` plain. A heredoc's body is a `String` throughout, with its
  commands and variables drawn over it: the grammar keeps the text before a body's first `$` in
  no node of its own. In arithmetic the grammar reads a hex number (`$(( 0x1f ))`) as a
  variable's name; a `#match?` makes it `Constant`, as no variable can be named so. Regular
  expressions after `=~` stay plain.
- **Fences** `sh`, `bash`, `shell`, `shellscript` and `zsh`, ignoring ASCII case.
- **Tests:** the captures, the code in strings and heredocs, options and words plain, comments
  as one run, line breaks plain, a zsh file, many heredocs on one line up to the 16 KiB line, a
  heredoc's word from 1 to 4,096 bytes (past what the scanner keeps), 2,000 heredocs one after
  another, deep `$(` nesting, `{` and `{1..` before characters past U+00FF in a file and in a
  fence, the parse, the fences and a long fence, the definitions; a seed
  of Bash and one of Markdown with `sh` and `zsh` fences, and the pieces `$(`, `<<A`, `A` and
  `bash` appended to the property tests; the atoms `$(`, `"$(`, `${`, `<<A`, `case a in `,
  `$((` and `[[ a =~ x(` appended to the crafted texts.
- **Measured** with `syntax_perf`, release, on the author's Mac under the load of other
  sessions' builds (load average 12–17, the example at `nice -n 19`), so the longest slices
  read high. Input: 2 MiB of the shell scripts of installed tools (902 files):

  | Input, 2 MiB | Parse | Parse and highlight | In 20 ms slices | After one key | Peak memory |
  |---|---|---|---|---|---|
  | Shell scripts | 115–116 ms | 203–214 ms | 11–12, the longest 20.0–20.3 ms | 150–157 ms (7–8 slices, the longest 34–42 ms) | 148 MB |

  **A key costs a whole parse in a large file:** tree-sitter-bash's incremental parse reuses
  little of a large tree. Parsed alone with tree-sitter, one key in the middle takes 0.16 ms in
  16 KiB of these scripts, 0.65 ms in 64 KiB, 13 ms in 256 KiB and 92 ms in 2 MiB, as much as
  a first parse, wherever it falls, and so do 2 MiB of one `echo a b` a line. A later parse's
  1 s limit holds it, in slices; shell scripts are seldom past a few tens of KiB.
- **Crafted texts of 2,000,000 bytes,** a few characters a line repeated (`$(`, `"$(`, `${`, `$((`, a
  backtick, `(`, `{`, `[[`, `<<A`, `case a in`, `if a; then`, `"`, heredocs of `$(`, an
  unclosed `(` after `=~`), are
  highlighted, or reach a first parse's 5 s or the highlighting limits and stay plain, as the
  same kinds of text do in Rust's grammar. Lines of 4,000 heredocs, and heredocs whose word is
  4 KiB long, parse in under 20 ms.
- **Compiling the queries,** release, fresh each time, 5 runs: the highlights 1.8–3.8 ms, the
  definitions 1.2–1.7 ms.
- **Left as they are:**
  - A key in a large script costs a whole parse, above. A document whose first parse took
    over 1 s, crafted text only, fails at its first key under a later parse's limit and stays
    plain. The slices after a key ran to 34–42 ms under load; how much of it is the parse,
    `changed_ranges` and freeing the old tree is not measured. A cap of Bash's own in
    `most_bytes`, or a look at why the grammar reuses so little, is for a later step.
  - Regular expressions after `=~` stay plain.
  - Each new test runs in 0.05 s or less in a debug build.

### Step 3: clangd and bash-language-server

- **Two built-in entries,** as the Decision's table has them: `clangd` for C and C++, run with
  no arguments, no section and no settings, its `env` the six names above; and
  `bash-language-server start` for Bash, section `bashIde`, settings
  `explainshellEndpoint = ""`, no `env`.
- **Helpers:** an entry names the programs its server runs itself (`config::Helper`: the
  program, a JSON pointer into the settings, and what goes without it), bash-language-server
  `shellcheck` at `/shellcheckPath` and `shfmt` at `/shfmt/path`. On the server's thread, after
  the trust check and the server's own program (`app/servers/find.rs`), each helper whose place
  the person's merged `options` do not name, or block with a value that is no table, is found as
  every program is (`Executable::from_path` without the project, the current directory or a
  relative entry; on Windows only an `.exe`), and its absolute path goes there, or `""`. A
  change of the person's to the entry, its command too, keeps its helpers, its skip and its
  flag files.
- **What the gate found goes to the run:** `oso_lsp::server::Found` gains `options`, this run's
  settings in place of `Start::options` (for `initializationOptions` and
  `workspace/configuration`), and `said`, lines for `*LSP*` that also reach the person, shown
  as a server's message is, after its name, but never held back by its interval:
  `bash-language-server: shellcheck is not installed: no lint`, `… shfmt is not
  installed: no formatting`, and `clangd: no compile_commands.json under ROOT; it guesses the
  flags`. The gates of every server share what each project was told, so a line is said once a
  project, not again at a crash's start or `lsp-restart`.
- **clangd's flags:** `fs::metadata` of `compile_commands.json`, `build/compile_commands.json`
  and `compile_flags.txt` under the root, through links (CMake's users link the build's
  database to the root); a directory of the name is none.
- **zsh's files** (`Skips::Zsh`, in `config/lsp.rs`): `.zsh` ignoring ASCII case, and `.zshrc`, `.zshenv`,
  `.zprofile`, `.zlogin` and `.zlogout` exactly, as `Mode::for_path` names them. `Lsp::for_file`
  gives a mode's server unless it skips the file, and `Entry::follows` tells whether it follows a
  buffer; the start at a visit, a document's open (and so `open_documents_of`'s at a start) and
  the documents a server keeps all ask it. Only the built-in entry skips: a person's entry for
  Bash follows zsh's files. The skip goes by the name alone: step 6, whose zsh shebang has no
  server either, makes `Entry::follows` and `Lsp::for_file` take the same rule as the mode,
  not only the path, at every place above and in `open_documents_of`'s filter.
- **Trust covers clangd's project files too:** a project's `.clangd` and compilation database
  set clangd's flags, and `.clangd` can name a remote index server, which a clangd built with
  remote index support reaches over the network, as taplo can reach a schema.
- **What clangd does, read from its source (nothing run):** with no database, a `.h` and a
  file with no extension get the fallback `clang -xobjective-c++-header FILE`, so a header is
  read as C++, as its mode is; `didOpen`'s `languageId` is not read. With a database, a header
  takes the flags of a source file near it. Every command's `-fplugin=`, `-Xclang -load` and
  plugin arguments are cleared before parsing (`disableUnsupportedOptions`), and the action is
  syntax only, so no plugin loads and no code is generated. A residual: on macOS, with
  `SDKROOT` unset, clangd runs `xcrun --find clang` and `xcrun --show-sdk-path` to find the
  toolchain: Apple's fixed tool, found on its own `PATH`, which leaves the project out, never
  the project's compiler. Its system-include extractor runs a driver only for a
  `--query-driver` pattern, and oso passes none.
- **Public API:** `oso_lsp::server::Found::{options, said}` (the author's choice, through the
  coordinator). The tip crate's `config::Helper`, `Skips`, `Entry::{helpers, skips,
  flags_from}`, `Entry::follows` and `Lsp::for_file` are not a library's. The built-in table
  moved to `config/lsp/builtin.rs`, and the gate with what each project was told to
  `app/servers/gate.rs`, to keep each file within its size.
- **Tests:** the two entries and that no other has helpers; zsh's files skipped by the built-in
  entry only, and kept by a change of the person's; the helpers found, not found, the person's
  path, an empty one and a value in the way; the flag files at the root, in `build/`, through a
  link, and a directory or a deeper one not counted; a line said once a project; a helper on
  `PATH` inside the project left out, with a directory of the test's own `PATH` taken as the
  project; in `oso-lsp`'s flow, a gate's settings answering `workspace/configuration` and its
  lines shown; end to end,
  `a_shell_script_starts_bash_language_server_with_its_helpers_and_zsh_s_files_none` (a zsh
  file visited first starts nothing and is never opened, ShellCheck's and shfmt's paths as
  found on the `PATH` the app has, or `""` said once and not again after `lsp-restart`) and
  `a_cpp_file_starts_clangd_and_no_database_is_said_once`. No test sets the app's `PATH`:
  `oso-platform::process` passes it to no child, so the flow expects what the same lookup finds
  on the runner's.

### Step 4: pull diagnostics and ruby-lsp

- **`initialize` claims** `textDocument.diagnostic` (no dynamic registration, no related
  documents) and `workspace.diagnostics.refreshSupport`. A `diagnosticProvider` given as
  options is read: `interFileDependencies`, and its `identifier`, given back with each pull
  (one longer than 1 KiB is none). `workspace/diagnostic/refresh` is answered `null`.
- **When a document is asked:** as its text goes to the server whole (its open, or a whole
  text after a change that could not be placed), once its edits rest 200 ms (`PULL_REST`, the
  wait of completion as you type), after a save (every document the server has, with
  `interFileDependencies`), and after a refresh. One pull a document is in flight: a newer one
  cancels the older (`$/cancelRequest`); at most 8 are in flight in all (`PULLS_MAX`), the rest
  waiting, earliest first, for an answer. A pull waits 30 s (`PULL_WAIT`), then is cancelled,
  and the next edit asks again. The bounds are crate-private constants in `limits`.
- **The answer:** `full` items are read by the same reader as `publishDiagnostics`' list, with
  its bounds; its `resultId` (at most 1 KiB, else none) goes back with the next pull while the
  report is kept. `unchanged` keeps the kept report, now as of the text asked about: placed
  there again, not mapped from the older text, and taken out of the store whole, with no copy;
  one of the text it is of already changes nothing. A `ServerCancelled` error with
  `retriggerRequest: true`, read from the message before it is told apart (an answer keeps only
  an error's code and message), asks again after the rest, the wait doubling for each such
  answer in a row up to 5 s (`PULL_RETRY_MAX`), and from the rest again after an edit or a
  report. Nothing is asked of a server being stopped.
- **Both models apart:** the session's store keeps each file's published and pulled reports
  apart, in the same bounds (10,000 reports, 64 MiB). A set for an open document is placed from
  the report that came, and from the other kind's kept one where that was placed, a report for
  no version at the version it was placed against when it came; each is mapped forward, and the
  two are one `Diagnosed::Open` set of at most 2000, the most severe kept. A versioned report
  lets go only the texts before both. An other report that no longer places (a whole text came
  between) is left out until its next. Code actions are given the diagnostics of both reports
  that are of the text asked about. A pulled report is judged as a published one is: outside the
  project, or for a name that may hold secrets, it is dropped and counted.
- **A document closed, or kept from the server,** has its pull cancelled, none follows, and its
  pulled report goes. A pulled report is kept by path, so one is read only for the one
  document at its path. An `unchanged` answer to a pull that gave no last result's id names no
  report and is not read; one whose report the store let go while it was asked asks for the
  whole report again.
- **Untested here:** the 30 s wait of a pull, which a test against the fake server would wait
  for; it is the overdue path every ask takes.
- **No public items:** the readers (`protocol/pulled.rs`) and the pulls (`session/pulls.rs`) are
  crate-private; `Outcome` is unchanged.
- **ruby-lsp** is the table's entry for Ruby: `["ruby-lsp"]` on `PATH`, no section and no
  settings, and the `env` the Decision lists, `BUNDLE_GEMFILE` not among them. `ruby-mode`'s
  documentation says its server follows it in a trusted project.
- **Tests:** the readers at and past their bounds, with a fuzz target; the store's two kinds; the
  two reports as one set, each placed from its own text, the texts kept for the other, the bound
  of one document; the pulls' rest, cap and cancels; against the fake server
  (`crates/oso/tests/lsp_server.rs`), a pull after the open, after the rest with the last
  result's id and after a save, `unchanged` and an empty `full`, a refresh past 8 documents, a
  server that does both, `ServerCancelled` with and without a retry, the bounds and the secret
  rule; the entry; and end to end, a `.rb` file's counts from a pull-only `ruby-lsp`, and the
  next pull after typing.

### Step 5: formatting

- **`lsp-format-buffer`** (`commands/format.rs`), `M-x` only, reach `Person`, in the
  agent's withheld list, never run by a save. It asks the host with
  `ServerRequest::Format(BufferId)` for the buffer shown; a buffer that may hold secrets is
  refused before any ask, and a read-only one by the host (`Buffer is read-only`).
- **The ask** is `AskKind::Format` with `AskContext::Format { tab_size, spaces }`: with spaces,
  `tabSize` is a level's columns; with tabs, the tab width, as Eglot sends `tab-width`. The
  session asks only a server whose `initialize` offered `documentFormattingProvider` (`true` or
  options; `protocol::formatting`); another is not asked, and the echo area says
  `clangd does not format`. A format with another context fails. It waits 30 s
  (`FORMAT_WAIT`).
- **The answer** (`protocol/formatting.rs`) is read with the workspace edit's reader, its bounds
  now its own: `null` is no edits; otherwise at most 65,536 edits and 16 MiB of new text, none
  with a control character but a tab or a line feed, or it is refused whole. The session places
  it in the text of the revision asked about, positions clamped into the text as every
  position is; a text that changed since refuses it. It reaches the UI as
  `Answered::Formatted(OpenEdit)`. `*LSP*` gets the count only: `OpenEdit`'s `Debug` gives the
  document, the revision and the count.
- **On the UI thread** (`app/servers/format.rs`), one format at a time, and an answer or a
  failure counts only if it is the format's own ask. It applies if the buffer is still at the
  revision asked about, through `Editor::apply_server_edit`: overlapping edits refuse it all,
  and it is one change for undo, every cursor and mark mapped, the buffer left unsaved
  (`NAME formatted the buffer: N edits, unsaved; C-x C-s saves`). A buffer changed meanwhile,
  whether the answer came or the session refused it, says `Buffer changed while formatting;
  format again`. No edits says `NAME: already formatted`. `C-g` while it waits sends
  `ServerRequest::CancelFormat` (the dispatcher hears `set_format_waits` as a format starts and
  ends), which cancels the ask and tells the server; a newer `lsp-format-buffer` does the same.
  An answer or a failure for a buffer killed meanwhile is dropped, with nothing said.
- **Not here: `shfmt is not installed`.** It needs step 3's lookup of bash-language-server's
  helpers, so step 3 adds it; until then an empty answer from a server without shfmt says
  `already formatted`.
- **The cost of the largest answer** (author's choice, 2026-11-29, kept at 65,536): applying it
  is on the UI thread. Measured in release on the author's Mac, one cursor, each line's
  indentation replaced: 1,000 edits 2.9 ms, 10,000 edits 31 ms, 65,536 edits 222 ms. Not
  measured: long lines (each edit re-reads its whole chunk of the line), soft-wrapped windows,
  which rewrap through every edit once each, several windows on the buffer, many cursors and
  many diagnostics. The time is linear in the edits but large for each, as each rebuilds its
  chunk of the rope; the edit list is freed on the UI thread. A formatter's usual answer is far
  smaller; a faster apply, one pass over the chunks the edits touch, is a follow-up.
- **Tests:** the capability, the parameters, the answer's bounds at and past each, and a fuzz
  of answers read whole within them or not at all (`protocol/formatting/tests.rs`); against the fake server, which now logs a format's options,
  the options sent and the edits placed in bytes in the server's order, a server that does not
  format not asked, a control character, 65,537 edits, a change while it answers and a cancel
  (`tests/lsp_server.rs`); the command, the secret buffer, `C-g` and the agent through the
  dispatcher (`dispatch/format_tests.rs`); and end to end, the format applied as one undo
  with the cursor on its character, the buffer typed into while the server answers, and `C-g`
  (`tests/e2e/lsp.rs`).

### Step 6: shebangs

- **The rule** (`buffer/mode/interpreter.rs`): `Mode::for_interpreter(first_line)` reads a
  line of at most 128 bytes that starts with `#!`, then blanks, then a word whose part after
  its last `/` is the interpreter. If that part is `env` (from any directory, `/usr/bin/env` or
  `/bin/env`), the next word names the interpreter, after a `-S` alone or glued to it
  (`-Sruby`); any other option of `env`'s, or a path there, gives nothing. A version after the
  name (`[0-9][0-9.]*`: `ruby3.3`, `bash5`, `zsh5.9`) is cut, names are compared exactly
  (`BASH` is none), and a carriage return at the end is left out. `bash`, `sh`, `dash`, `ksh`
  and `zsh` give Bash, `ruby`, `jruby` and `truffleruby` Ruby. The line is only read, never
  run.
- **Only for names with no extension** (the author's choice, through the coordinator): the
  file's name must have no extension (`Path::extension` is none, so `.hooks` counts) and give
  Fundamental.
- **Read once, when the text is all in:** `Buffer::apply_load` with a load's last snapshot
  reads the first line (at most 129 bytes, through the rope's chunks, so its cost is the same
  for any text), if the buffer visits such a file and is judged `Ordinary` by then, and keeps
  the interpreter it names. `Buffer::interpreter` gives it while that holds of the name and the
  buffer is still `Ordinary` (unjudged, unresolved, a secret name and a secret yanked in all
  give none); `Buffer::file_mode` is the name's mode, or the kept interpreter's. An edit of the
  first line since, which an agent can make, changes neither: only a write under a new name
  reads it again.
- **Where it is asked:**
  - `Editor::loaded`, which the host calls with every snapshot of a load, gives a buffer that
    is still Fundamental its `file_mode` with the mode's indentation
    (`Editor::take_file_mode`). The tab width stays the one the file is shown with, as when a
    mode is set by hand. A reload, after a revert or a change on disk, keeps the mode.
  - A buffer carried over a restart arrives unjudged, so nothing is read: it comes back by its
    name, as a mode set by hand does, since its text is unsaved and an agent may have written
    its first line.
  - `C-x C-w` (`Editor::written_elsewhere`) reads the line again after judging the new name,
    so a script written to a name with no mode keeps its shebang's mode unless the new name may
    hold secrets.
  - `open_documents_of` opens the buffers whose mode is `file_mode`.
  - `Skips::Zsh` also covers a buffer whose `interpreter` is `zsh`. `Entry::follows` and
    `Lsp::for_file` take it beside the mode and the path, as a function called only by a skip
    the name has not decided, so a server that skips nothing never asks. They are asked at the
    start at a visit, at a document's open, and for the documents a server keeps (after every
    event).
  - A review's sides still go by name only.
- **A residual:** `fundamental-mode` run by hand while a file loads is Fundamental all the
  same, so the shebang's mode is taken over it at the load's end.
- **Public API:** `Mode::for_interpreter(first_line: &[u8]) -> Option<Mode>`,
  `Buffer::file_mode(&self) -> Mode` and `Buffer::interpreter(&self) -> Option<&'static str>`
  (the last two the author's choice, through the coordinator).
- **Tests:** the rule's table, with versions, `env -S`, blanks, a carriage return, names oso
  does not know, and the 128-byte bound; reading the first line, a character across the
  129th byte too; `file_mode` and `interpreter` by name, with an extension, unjudged, unresolved, by secret name
  and with a secret yanked in; a load's end setting the mode with its indentation, but not
  while loading, unjudged, secret or with a mode set meanwhile, and an edit of the line after
  the load changing nothing (`editor/indent/settings/tests.rs`); `C-x C-w` to a name with no
  mode, a named mode and a secret name; the zsh skip by a loaded buffer's shebang for the
  built-in entry only, its first line not read where the name decides or nothing is skipped;
  and end to end, `a_script_s_shebang_gives_its_mode_and_the_server_that_follows_it` (a zsh
  script is Bash, highlighted and starts nothing; an `env -S bash` script starts
  bash-language-server and is opened again after `lsp-restart`; a `ruby3.3` script is Ruby;
  the zsh script is never opened).
