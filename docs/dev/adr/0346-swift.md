# 0346. Swift

- Status: Accepted (the author, 2026-12-23), with the answers to Q1 to Q10 below; amended by
  0347 (`ty` is told of file changes too). Steps 1 to 5 built, and step 6 but for the
  first build (2026-12-23).
- Date: 2026-12-23

## Context

The author asked for a Swift grammar, with what the other languages have, and for Swift's language
server to work well. The projects in mind are SwiftUI apps for macOS and iOS, as Swift packages or
Xcode projects, and the iOS parts of Flutter apps.

A `.swift` file has a mode of its own today ([ADR 0138](0138-language-servers.md)), with comments,
pairs, motion by expressions and defuns by line. It has no colours and no indentation rules. Its
server, `sourcekit-lsp`, is in the built-in table with no settings.

What is said below was read in the sources of the grammar, the server (its public 6.5 branch) and
`xcode-build-server`. What is marked *tried* was run, on small packages written for it, with the
server of Xcode 27.3. That server differs from the public branch in places.

### The grammar

`tree-sitter-swift`, by essentially one author, active, with 46 open issues and pull requests.

| | |
|---|---|
| Version | `=0.7.4` (2026-10-04), the newest; sha256 `2688c065…9dd5dfd` |
| Licence | MIT, allowed by `deny.toml` |
| Builds | `parser.c` 23.1 MB, `scanner.c` 37 KB; `build.rs` runs `cc` only |
| ABI | 15, within tree-sitter 0.27.1's range |
| New in `Cargo.lock` | this crate alone |
| Size | 4.2 MB of object code, where Dart's is 1.5 MB |
| Speed | 2 MiB of Swift parsed in 0.13 s (*tried*, release build) |
| Errors | 32 of 402 files of the server's own source, 8%, have an error in their tree (*tried*) |

- **`parser.c` is what the repository's rules give.** Generated again from the tag `0.7.4` with
  tree-sitter's CLI 0.27.1, it differs in one line, a pragma for GCC. The other generated files are
  the same, and `scanner.c`, `build.rs` and `lib.rs` are byte for byte the repository's (*tried*).
- **The scanner has seven faults** (*tried*). The first and the fourth are fixed in the repository,
  in no release; the fifth and the sixth are reported there.
  1. Text that ends right after `#if` or `#endif` makes it read past the end of a string constant.
  2. An unclosed `/*` is read to the end of the text from each place: 2 KB of `/*` takes over 5 s.
  3. An empty saved state leaves the count of a raw string's `#` as it was.
  4. A count of 128 or more is read back wrong.
  5. A `/*` inside a string starts a comment, which can take in the code after the string.
  6. A raw string ends early at some characters outside ASCII, whose low byte is a quote's.
  7. An unclosed raw string, and a long run of `#`, are read again from each place too: 64 KiB of
     `##` takes 5.8 s.

### The server

- **`/usr/bin/sourcekit-lsp` is the system's own shim,** which starts the one of the Xcode or the
  Command Line Tools in use. `/usr/bin` is on every `PATH`, so nothing else needs to look for it. A
  toolchain earlier on `PATH` wins.
- **Which project a file is in,** the server finds itself, from the file's directory up to the
  workspace folder: `.bsp/*.json` or `buildServer.json`, then `Package.swift`, then
  `compile_commands.json`. oso's one server a project root is enough.
- **A Swift package works with no settings** (*tried*): diagnostics are pushed, and `M-.` goes to
  another module and into a generated `.swiftinterface`. The server builds the package's modules in
  the background, under `.build/`.
- **It reads no `.xcodeproj` and no `.xcworkspace`.** With nothing else there it gives syntax errors
  only. `xcode-build-server`, a program of others, serves it an Xcode project's compile flags, taken
  from the log of the project's last build. `xcode-build-server config` writes `buildServer.json`,
  which names it.
- **A saved file is not enough** (*tried*). With a function added to one module and saved
  (`didChange`, `didSave`), another module went on reporting it missing. After
  `workspace/didChangeWatchedFiles` the module was built again, and the error went at the next key.
  oso sends no such notification today.
- **The server asks whether to trust a workspace** that has `.sourcekit-lsp/` or `.bsp/` (*tried*).
  oso answers `null`, and the server then passes them over.
  - `--bypass-workspace-trust`, or `bypassWorkspaceTrust` in `initializationOptions`, takes them
    with no question. Both did the same.
  - A flag the server does not know ends it at once, so the flag would break an older toolchain. The
    server's documentation says that options it does not know are ignored.
  - `buildServer.json` is not part of that question: its program ran without one.

## Decision

The author answered ten questions on 2026-12-23, through the coordinator. Each part names its
question (Q), and the answers are under [Questions, answered](#questions-answered).

### The grammar, from oso's copy (Q1, Q2)

- **`tree-sitter-swift =0.7.4`, built from `patches/tree-sitter-swift`,** with the seven faults of
  the scanner fixed. Every other file is as published. `patches/README.md` lists oso's changes, and
  the pull request's text shows them as a diff against the published `scanner.c`.
- **What the copy leaves:** a comment closed inside a string, after a blank, as in `" /* x */"`,
  still reads as a comment. The scanner cannot tell a string's text there from the code after a
  keyword such as `func`. The colours are wrong in that string only.
- **Highlighting** by oso's own query, written from the grammar's node types, in the classes the
  other languages use. No query of the package is copied.
- **A definitions query** for the outline and `C-M-a`, `C-M-e` and `C-M-h`: types, protocols,
  extensions, functions, initializers, subscripts and macros.
- **` ```swift ` fences and Org's `swift` blocks** are highlighted.
- **`.swiftinterface` files are Swift's too,** so what `M-.` opens is in colour.
- **Folding is not part of this:** oso folds no code by a grammar yet.

### A better grammar, in the same copy (Q1)

The author asked why the grammar errs so often, and whether it can be made better now. So the
colours come first, with the grammar as it is, and later steps improve it.

- **The measure is the error rate:** the share of files whose tree has an `ERROR` or a missing node,
  and the share of bytes inside them, over a large set of public Swift code that compiles.
- **The set** is a list of public repositories, each at a fixed commit, kept in the repository as
  the list alone. The code is fetched by hand to a directory outside, and only read.
- **Each step** fixes rules in `grammar.js`, generates `parser.c` again, and records the error rate,
  the size of the binary and the parse time, before and after. A step that makes one of them worse
  says so, and the author decides.
- **First** `#if` between the `case`s of a `switch` and between members, and functions with no body
  (`@NSManaged func`). Then whatever costs the most files.
- **The repository's own tests pass** at each step but where a rule is changed on purpose, and each
  rule fixed has a test here.
- **`grammar.js` is not in the package,** so the copy takes it from the repository at the package's
  commit. `patches/README.md` names the generator's version and the command, so that anyone can
  generate the same `parser.c`.

### Indentation

Hand-written rules in `oso_core::indent::swift`, as every mode's
([ADR 0115](0115-indentation.md), Q1). Four spaces a level, or what `[modes.swift]` or EditorConfig
says. Trailing closures take their body one level in, a line that starts with `.` goes one level in
from the expression it continues, and `case` stays at its `switch`'s column.

### The server's entry (Q4)

- **Found on `PATH`,** as today. oso does not run `xcrun`. When the program found is the system's
  shim and neither an Xcode nor the Command Line Tools is there, by metadata alone, oso says that
  `sourcekit-lsp` is not installed and starts nothing: the shim could open an installer's window.
- **`env`:** `DEVELOPER_DIR`, `SDKROOT`, `TOOLCHAINS`, `SOURCEKIT_TOOLCHAIN_PATH` and
  `XDG_CONFIG_HOME`.
- **`bypassWorkspaceTrust = true`** goes in its `initializationOptions`, in place of the flag
  `--bypass-workspace-trust`, so that an older server still starts. oso starts a server only for a
  project the person trusted, so the server's own question would ask the same thing again.
  `[lsp.servers.sourcekit-lsp.options]` can set it to `false`.
- **An Xcode project with nothing that serves it** is said once a project, as clangd's missing flags
  are: `App.xcodeproj: sourcekit-lsp reads no Xcode project; M-x swift-bind-xcode`.

### File changes (Q5)

- **oso tells the server of a file changed on disk:** each file oso saves, and each change its
  watcher already sees under an open buffer. It goes to a server whose entry asks for it,
  sourcekit-lsp alone for now (`ty` too since [ADR 0347](0347-python.md)'s step 5), and only for a file under the server's root whose name may not hold
  secrets.
- **After it, oso asks nothing.** The errors of another open file go at its next key.
- **A file oso does not have open is not seen,** such as a new one a session writes. `lsp-restart`
  reads the project again. Watching a whole project is a decision of its own.

### Binding an Xcode project (Q3, Q7 to Q10)

- **`swift-bind-xcode`** (Q7), `M-x` only, reach `Person`, in a trusted project, checked again just
  before each program starts. The entry's message names it once a project.
- **What is bound** is the nearest directory with an `.xcworkspace` or an `.xcodeproj`, from the
  buffer's file up to the root: in a Flutter app, `ios/`. A workspace comes before a project, as
  package managers for Xcode make one that holds the project. With several of a kind, a prompt lists
  them.
- **The scheme** (Q8) is chosen by the person in a prompt, over the names of the scheme files there.
  oso lists file names only. A name with no file, as one Xcode makes by itself, can be typed.
- **The program** is `xcode-build-server` on `PATH`, never one in the project. Not there, oso says
  so and that it is a program of others to install. oso installs nothing.
- **It runs with no shell,** in that directory: `xcode-build-server config -workspace NAME -scheme
  NAME`, or `-project`. It has a process group of its own, `C-g` stops it, and it has 2 minutes.
  What it writes goes to `*LSP*`, bounded.
- **A name with a `'`, a control character or a `-` first is refused.** Release 1.3.0 of the program
  puts the names it is given in a shell's command, between single quotes.
- **It asks Xcode's `xcodebuild` for the build's settings,** which can fetch the project's packages
  over the network. That is why no visit to a file starts it.
- **It writes `buildServer.json` in that directory.** Where one is there already, oso asks first. A
  link by that name is refused: release 1.3.0 writes the file itself, so it would write where the
  link leads. Anything at `buildServer.json.tmp` is refused too: the program's source after that
  release writes there first, then renames.
- **The file holds this computer's paths** (Q9). oso says so once it is written, and leaves it to
  the person whether git ignores it.
- **Then the server starts again.**

### The first build (Q10)

The flags come from the log of the project's last build, so a project never built has none.

- **With no log, oso offers to build:** the echo area asks `App has no build log. Run xcodebuild
  build? It may take long and use the network`, `y` or `n`. On `n` it says to build once in Xcode.
  With a log there, it asks nothing.
- **Whether there is a log** is told by metadata alone: `Logs/Build/LogStoreManifest.plist` in the
  build directory that `buildServer.json` names. oso reads that file as outside text, to at most
  64 KiB.
- **What runs** is `xcodebuild`, found on `PATH` as every program is, with no shell, in the
  project's directory: `-workspace` or `-project`, `-scheme`, `-resultBundlePath` and `build`. The
  names were checked as above. The result bundle goes to a private directory of oso's, removed
  after: without one, `xcodebuild` leaves no log that `xcode-build-server` reads, as its
  documentation says.
- **Which destination it builds for** is settled in step 6, by trying: an iOS scheme should build
  for the simulator, which needs no signing.
- **A build runs the project's code,** its scripts and plugins: only in a trusted project, only at
  the person's `y`, and never an agent's.
- **It runs in a process group of its own,** one a project root. Keys go on meanwhile, and the
  header says `building`. `C-u M-x swift-bind-xcode` stops it, and so do untrusting the project and
  leaving oso: `SIGTERM` to the group, then `SIGKILL` after 5 s. It has no time limit.
- **What it writes** goes to `*xcodebuild: APP*`, in memory only and capped as `M-&`'s output is. It
  is shown when the build fails, and withheld from agents, as a build's words can hold a key.
- **Once it ends well,** the server starts again.

### Format on save (Q6)

Off. `[save] format = ["dart", "swift"]` turns it on ([ADR 0343](0343-dart-and-flutter.md)), and
`lsp-format-buffer` works at any time.

### Safety

[security.md](../security.md) will say, with the step that makes each so:

- **Trusting a Swift project runs its code.** The server builds a package in the background, which
  runs its `Package.swift` and its plugins, and may fetch its dependencies.
- **What `bypassWorkspaceTrust` lets a trusted project do:**
  - `.bsp/*.json` names any program, by path, and the server runs it as this user;
  - `.sourcekit-lsp/config.json` sets where the server builds and what flags the compiler gets, and
    can turn off the sandbox SwiftPM runs a package's manifest and plugins in.
- **`buildServer.json` names a program as `.bsp/` does,** with or without that setting. So does the
  one `swift-bind-xcode` writes: whoever can change it chooses what runs at the next start.
- **An agent that can write in a trusted project can write these files.** That is so of a build
  script too. No command that starts the program is an agent's.

## What is gated

| Gate | What | Step |
|---|---|---|
| New dependency | `Cargo.toml`, `Cargo.lock`, `deny.toml`, `patches/tree-sitter-swift` | 2, 7 |
| Process spawning | The server's variables and settings; `xcode-build-server`; `xcodebuild` | 3, 6 |
| File writing | `buildServer.json` in the project, by the program oso starts; a private directory for the build's result | 6 |
| Trust model | `security.md` | 3, 6 |
| Public API snapshots | `oso-syntax`, `oso-core`, `oso-lsp` | 2, 4, 5 |
| `crates/oso/tests/` | Flows with the fake server and a fake `xcode-build-server` | 3 to 6 |

## Steps

Each is one pull request, with its docs. Sizes are lines added without the copied crate, guessed
from Dart's steps.

| # | What | Size |
|---|---|---|
| 1 | This ADR | 330 |
| 2 | The grammar with the scanner fixed, both queries, fences, `.swiftinterface` | 900 |
| 3 | The server's entry: variables, `bypassWorkspaceTrust`, the two messages | 400 |
| 4 | `didChangeWatchedFiles` | 700 |
| 5 | Indentation | 2,000 |
| 6 | `swift-bind-xcode`, then the first build, in two pull requests | 1,800 |
| 7 | A better grammar: the list and the measure first, then rules, in several pull requests | 300, then 200 each |

- **Order:** 2 and 3 side by side; 4 and 6 after 3; 5 and 7 after 2. Step 3's message names the
  command only once step 6 is in.
- **Step 4 settled** what a change to `Package.swift` needs: to be told of that file alone, as its
  "As built" says. An earlier try, in which the server had not taken up a new module 16 s later, was
  not borne out.

## Questions, answered

Each by the author, 2026-12-23, through the coordinator.

| Question | Chosen |
|---|---|
| Q1: 4 MB for a grammar that errs in 8% of files? | Yes, for the colours now; then the grammar is improved in oso's copy, measured by its error rate |
| Q2: a copy, or wait for a release? | The copy, with the seven faults fixed |
| Q3: does oso run `xcode-build-server`? | Yes |
| Q4: take the project's server settings with no question? | Yes, in a project trusted in oso |
| Q5: which file changes are told? | oso's own saves, and those it sees in open buffers |
| Q6: format on save? | Off by default |
| Q7: when does the binding run? | By `M-x swift-bind-xcode`, which a message names once a project |
| Q8: who picks the scheme? | The person, in a prompt |
| Q9: does oso keep `buildServer.json` out of git? | No: it says that the file holds this computer's paths |
| Q10: does oso build the project? | With no build log, it offers `xcodebuild build`, and asks first |

Not chosen: waiting for a release (Q2); a question, or the binding itself, at the first visit (Q7);
the scheme built last, whose name the program would take from the project into its shell's command,
where oso cannot check it (Q8); an entry in `.git/info/exclude` (Q9); leaving the first build to
Xcode (Q10).

## Changes to accepted ADRs

Each passage stays in its ADR as written; what holds now follows it. The status of each ADR named
gains `amended by 0346`.

- [ADR 0138](0138-language-servers.md): the table's `sourcekit-lsp` gains settings and variables; a
  server may be told of files changed on disk; `swift-bind-xcode` runs programs for a server.
- [ADR 0111](0111-tree-sitter-highlighting.md), [ADR 0115](0115-indentation.md) and
  [ADR 0190](0190-emacs-motion-by-expressions-defuns-paragraphs-and-sentences.md): Swift's grammar,
  indentation and defuns.

## Consequences

- Swift files are in colour, indented, and served in trusted projects. An Xcode project needs one
  command and one build, which oso can run.
- The binary grows by about a tenth, to be measured in step 2.
- Until step 7, about one file in twelve has a place whose colours may be wrong.
- **oso keeps a grammar of its own for Swift.** Each release of the package must be merged with
  oso's rules by hand, more so with each rule fixed. No fix is offered to the repository for now
  (the author, 2026-12-23).
- 23 MB of generated C joins the repository, and about as much again each time it is generated.
- A trusted project's own files choose programs the server runs, with no second question.
- LaTeX is the one mode of ADR 0138 left without a grammar.

## Alternatives considered

- **Another grammar:** none was found on crates.io.
- **Waiting for a better grammar before any colours:** the faults show in one file in twelve; no
  colours show in all.
- **`xcrun --find sourcekit-lsp`:** one more process at each start, for the program the shim starts
  anyway.
- **The flag `--bypass-workspace-trust`:** it ends a server that does not know it.
- **Reading `.xcodeproj` in oso:** a large format with no specification, and the compiler's flags
  are not in it.

## As built

### Step 2: the grammar

- **`tree-sitter-swift =0.7.4`,** `Language::Swift` (public), built from oso's copy in
  `patches/tree-sitter-swift`: the published package, and then `src/scanner.c` with the seven faults
  fixed. `patches/README.md` lists the changes. `cargo deny` passes, and RustSec, checked by hand,
  has nothing about it. It adds 4.23 MB
  to the release binary (45.19 MB to 49.42 MB, on macOS).
- **The fixes** (release build, 64 KiB of each, to parse):

  | | As published | oso's copy |
  |---|---|---|
  | `/*` | gave up at 4 s | 0.2 ms |
  | lines of `#"` | 2.9 s | 33 ms |
  | `##` | 5.8 s | 40 ms |

  A run of `#` is still counted again from each of its characters, up to 255 of them; a test bounds
  what the others are read to 8 times their length. AddressSanitizer finds nothing in the changed
  scanner on text that ends in `#if` or `#endif`.
- **What it costs:** of 535 files of the server's own repository, 49 have an error before and after.
  Six trees changed, where text in a string was read as a comment. A comment inside a string's text,
  or after a keyword such as `func`, is a comment only if it closes within 1,024 characters.
- **`queries/swift/highlights.scm`,** written from the grammar's node types. A capitalised name is a
  type, one called too (`Text("a")`) and an imported module's; an all-caps one a constant, and so are
  an enum's cases where they are declared. A type's own properties, members after a `.` and argument
  labels are properties. `@` and an attribute's name, `#` and a macro's, and `#if` are macros.
  Parameters and variables are plain.
- **The grammar reads `a + f(1)` as a call of the sum, and `a[0]` as a call.** The query colours `f` as
  a function and leaves `a` plain. `defer` and `fallthrough` are names to the grammar, and keywords by
  the query.
- **`queries/swift/definitions.scm`** finds types, actors, protocols, extensions by the type they
  extend, type aliases, functions at any depth, initializers, `deinit`, subscripts, computed
  properties and macros. Stored properties are no definitions.
- **Attributes are in a definition's node,** so the defun starts after them, on the line its head is
  on, as Dart's does. `C-M-h` takes in the lines just above that hold attributes alone.
- **The lines of ADR 0190 stay** for a buffer with no tree.
- **Fences** tagged `swift`, Org's `swift` blocks and `.swiftinterface` files are Swift's.
- **Ordinary code costs more than Rust's** (`syntax_perf`, a release build on a busy machine, 12 MiB of
  the server's own sources against as much of oso's): 2.1 s to parse and highlight against 1.4 s, in
  slices of 20 ms, and 0.08 to 0.16 s after a key in the middle against 0.04 s. The highlight query
  takes 67 ms to compile, once a session, so the first Swift file's first screen has its colour after
  0.12 s, against 0.03 s.
- **For step 7,** seen on the way: a block comment before code on its line, after a statement
  (`f()` and then `/* a */ g()`), and a `;` after a function's `}`, are errors.

### Step 3: the server's entry

- **The entry** has the five variables and `bypassWorkspaceTrust = true` in its settings, which
  `[lsp.servers.sourcekit-lsp.options]` can set to `false`. It has no flag. The spawn is as every
  server's: the base variables and these, in the project's root, in a process group of its own.
- **The shim** (`servers/find/xcode.rs`): before each start, when the program found is
  `/usr/bin/sourcekit-lsp` on macOS, the toolchain it would take must be a directory:
  `DEVELOPER_DIR`'s; else the one `/var/db/xcode_select_link` leads to; else, with none chosen,
  `/Applications/Xcode.app`'s or the Command Line Tools'. If not, nothing starts, and oso says
  `sourcekit-lsp is not installed (neither Xcode nor the Command Line Tools is there)`. A person's
  own `command` with that path is judged the same.
- **The Xcode project** is looked for from the file's directory up to the root, by names, and the
  nearest is said once a project: `App.xcodeproj: sourcekit-lsp reads no Xcode project without a
  buildServer.json`. Nothing is said when one of those directories has a `buildServer.json`, a
  `.bsp/*.json`, a `Package.swift` or a `compile_commands.json`. Step 6 added
  `: M-x swift-bind-xcode makes one` to the message.
- **`security.md`** says what [Safety](#safety) lists, but for what step 6's commands add.
- **Tried in the app** with Xcode's server and a small package of two modules: a type error shows
  within about 5 seconds of the start, `M-.` goes to the other module, and the package's
  `.sourcekit-lsp/config.json` is taken with no question. **Unexplained**: the first of six runs, with
  the package in the system's temporary directory, showed no diagnostics in about 50 seconds. The
  other five were elsewhere, and had SwiftPM's home redirected too, so what made the difference is not
  known.

### Step 4: files changed on disk

- **`oso-lsp` gains** `Server::files_changed`, with `FileChange` and `FileChangeKind`, and
  `limits::FILE_CHANGES_MAX`: 256 files at once, the rest let go with a line in `*LSP*`. The session
  thread sends `workspace/didChangeWatchedFiles` for those inside the root whose name may not hold
  secrets. Changes that come while the server initializes are told once it is ready; with none
  running nothing is kept, as the next run reads the files as they are. oso claims no file watching
  in `initialize`: sourcekit-lsp takes the notification without.
- **The entry's `watches`** says that a server is told; sourcekit-lsp's alone has it, until `ty`'s.
- **A save** (`app/servers/watched.rs`) tells the servers whose root holds the file, whether or not
  they follow its mode: as made, when the buffer had no file or was written to another, else as
  changed.
- **An agent's save waits for the person's next save there**, as `didSave` does
  ([ADR 0118](0118-what-an-agents-open-or-save-starts.md)): the server may build and run the
  project's code once told. It is the same start, so the modeline and the agent's reply say it.
- **The watcher's looks** tell what changed under an open buffer since it was read or last told:
  changed, gone, or there again; each once, and those of one look together. Edits not saved, or a
  prompt that holds back the reload, do not hold this back. A buffer only the agent opened, or one
  that may hold secrets, is not told of.
- **A change another program makes under an open buffer waits for no one**, an agent's session
  included: such a program could run the project's code itself.
- **`Package.swift` needs nothing more** (*tried* with Xcode's server, four times side by side). A
  module was added on disk and imported 6 s later. Told only that `Package.swift` changed, the server
  began to build the module within a second and knew it at the import; the same when it was also told
  of the module's new file, and when `Package.swift` was open. Told nothing, it still said
  `No such module` 19 s after the change.

### Step 5: indentation

- **`oso_core::indent::swift`** (public) replaces `indent::fundamental` in `Mode::Swift`. It is a
  lexer of its own over the shared pass of ADR 0115, line by line and with no tree. `TAB`, `RET`
  (between brackets too), `C-M-\`, a typed closer, `M-;` on a blank line and `[save] indent` use it.
- **The target is `swift-format`,** as Xcode 27.3 has it (6.4.4), at four spaces. Its default
  indents what is between `#if` and `#endif` by a level; oso does not (the author, 2026-12-23).
- **Brackets.** What one holds goes one level past the line it opens on, and its closer back there.
  A `(` or `[` with an element after it on its line takes the next lines' elements under that one
  (the author, 2026-12-23). A `<` is a bracket where it ends its line.
- **Where a statement ends.** Swift needs no `;` there. A line goes on with the one before if that
  ended with an operator, a `,`, or a word that needs more, or if it starts with an operator, a `.`,
  `as`, `is`, `where` or `throws`. It goes one level in, once for the whole statement; but one of
  the conditions between an `if`'s or `guard`'s `,`s, on a line of its own, goes on from there.
- **Chains.** The Decision says that a `.` line goes one level in from the expression it continues.
  After a line that starts with a closer it goes under the closer instead, so a view's modifiers
  stay under its `}`, as `swift-format` writes them (the author, 2026-12-23). The first line after
  an operator's line goes one level past that line. A chain's line commented out, as
  `// .bold()`, stays in the chain.
- **`RET` after a chain's line stays in the chain,** as another modifier often follows; after a
  blank line, or before text that starts a statement, it goes back (the author, 2026-12-23).
- **Heads.** The `{` of an `if`, `guard`, `func` or type, its `else`, `catch` and `where`, and its
  body count from the statement's first line. `case` and the `#if` around it stay at the `switch`'s
  column.
- **Strings.** A line inside `"""` keeps its indentation. A new one takes that of the line before,
  or a level in after the opening quotes; the closing quotes' indentation is taken off every line,
  so this adds nothing to the text.
- **Bounds:** 256 brackets are kept. The anchors are `}` and the words that start a declaration, at
  column 0.
- **Cost** (`text_perf`, 2 MiB): `RET` takes 2.5 µs at one cursor (p50), and 0.74 ms at most (p99)
  on crafted text. As in Dart, 1,000 cursors spread over the file run out of what a command may
  read.
- **Left to the person,** as a pass forward cannot tell them: a comment before a `case` sits with
  the lines of the case above, and one before a line that goes on with the statement; `#if` between
  the lines of a case sits with the `case`s, and one in a chain with the statement; an operand split
  before a looser operator on a later line; the first lines of a closure's parameters split over
  lines.
- **Checked** against the public source of `sourcekit-lsp` (branch `release/6.5.x`), read as data
  and indented by `swift-format` at two spaces; the rules were tuned on it, so it is no independent
  check. 46 of 127,891 lines would move. 39 are comments, 28 of them before a `case` and the rest
  before a line that goes on; 5 are directives, between the lines of a case; the other two are a `?`
  after an operand split inside parentheses, and a closure's parameter. There is no Swift in this
  repository for `indent::fixed_point` to read, so the tables are the fixed point: each line is
  asked with the others and alone.

### Step 6a: binding an Xcode project

- **Four commands,** all `Person`: `swift-bind-xcode`; `swift-use-xcode-project` and
  `swift-use-xcode-scheme`, its prompts; and `swift-bind-xcode-again`, the `y` of its question. No
  prompt takes what may be secret.
- **Order:** the trust; then, on a thread, the program on `PATH` and the nearest directory with a
  project; the project's prompt, if there are several; the scheme's; the run. Without the program,
  oso says so before it asks anything.
- **The look** reads names alone, up to 10,000 a directory. A link is no project. An `.xcodeproj`
  holds a workspace of its own, which is passed over. A workspace's schemes are its own and those of
  the projects beside it, shared ones and each person's.
- **The run** gets the base variables, `DEVELOPER_DIR` and `TOOLCHAINS`, and no `SSH_AUTH_SOCK`. The
  trust is checked last, just before the start. What is at `buildServer.json` and
  `buildServer.json.tmp` is looked at just before, not held: a program that can write in the project
  at that moment could put a link there, as it could run anything a build runs.
- **Its end:** `C-g`, 2 minutes, untrusting the project or leaving oso. `SIGTERM` goes to the group,
  then `SIGKILL` 5 s later, or at once as oso leaves. One project is bound at a time.
- **What it wrote** goes to `*LSP*` as it ends, its last 64 KiB. The program hides the errors of
  `xcodebuild`, so a scheme that is not there shows as a failure to read its answer.
- **Tried** with release 1.3.0 and Xcode 27.3 on a small project written for it: the program took
  the names as said here and wrote the file, and one macOS build with `-resultBundlePath` left the
  `LogStoreManifest.plist` that the first build looks for. oso itself was tested with a fake program.
