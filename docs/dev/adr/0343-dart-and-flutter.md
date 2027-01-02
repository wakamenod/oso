# 0343. Dart and Flutter

- Status: Accepted (the author, 2026-12-23), amended by 0379, 0384 (no format on save in CSV mode) and 0394 (nor in a file that a program waits for), with the answers to Q1 to Q10 below. Steps 1
  to 6 built (2026-12-23). Amended by 0380 (who starts an emulator, 2026-12-30).
- Date: 2026-12-23

## Context

The author asked for Dart and Flutter in four parts:

1. a Dart mode: highlighting, indentation, imenu, comments and brackets;
2. Dart's language server, and `dart format` on save;
3. `flutter run` with hot reload, hot restart and quit inside oso, and an optional reload on save;
4. `flutter test`, jumping from a result to its place, and choosing a device or an emulator.

A `.dart` file opens in Fundamental mode today. Parts 1 and most of 2 follow what
[ADR 0192](0192-c-c-plus-plus-ruby-and-bash.md) and
[ADR 0215](0215-indenting-ruby-c-c-plus-plus-and-bash.md) did for four languages. Three things
are new:

- **Format on save.** ADR 0192 (Q14) decided that a save never waits on a server, and left format
  on save as a follow-up. [ADR 0118](0118-what-an-agents-open-or-save-starts.md) already says how
  an agent's save treats one.
- **A program that oso talks to for as long as it runs,** neither a language server nor a session.
  [ADR 0191](0191-local-tools-and-services.md) (`je`) and
  [ADR 0261](0261-shell-command-and-async-shell-command.md) (`M-&`) run programs with their
  standard input closed.
- **Finding a Flutter SDK.** `dart` and `flutter` are often not on `PATH`: a version manager keeps
  several SDKs, and links the project's one at `.fvm/flutter_sdk`.

What does not change: the UI thread never waits, opening a file or a project runs nothing, only
`oso-platform::process` spawns, oso has no network code, and nothing in a repository is
configuration.

What is said below of Dart and Flutter was read from their documentation and source (Flutter
3.50.4, Dart 3.14.4). Nothing was run. What must be measured is marked so.

### The grammar

`tree-sitter-dart`, read as published; its C not compiled yet.

| | |
|---|---|
| Version | `=0.3.0` (2026-10-25), the newest; sha256 `973ff905…8b63eb` |
| Licence | MIT, allowed by `deny.toml` |
| Builds | `parser.c` 9.5 MB, `scanner.c` 13 KB; `build.rs` runs `cc` as C11, `-utf-8` on MSVC |
| ABI | 15, within tree-sitter 0.27.1's range |
| New in `Cargo.lock` | this crate alone; it needs `cc` and `tree-sitter-language`, both locked |
| `unsafe` | one `LanguageFn::from_raw` |
| Covers | Dart through 3.13: records, patterns, class modifiers, extension types, dot shorthands |

- **Its `parser.c` and `scanner.c` are byte for byte the repository's** at the commit the package
  names.
- **The scanner was read whole.** Its state is a flag and a column: it writes at most 5 bytes of
  tree-sitter's buffer, and reads them back only when all are there. It needs no copy of oso's
  for that, unlike YAML's and Ruby's. Its cost needs one: see [Step 2](#step-2-the-grammar) as built.
- **Its cost is lookahead.** After a `>` that may close type arguments, it reads past blanks and
  comments to the next token. An unclosed `/*` after many such `>` is read to the end each time.
  The first parse's 5 s limit holds it; the crafted tests get this text.
- **Maintenance:** the crate's name passed in 2026-03 from an older grammar to a new one. It has
  essentially one author, about 150 commits since then, no open issue and a small following. If it
  stops, the grammar goes on working for the Dart it knows.
- **Size:** about 1 to 1.5 MB of the release binary, guessed from Bash's 9.9 MB `parser.c`
  (1.37 MB). To be measured.
- **Another grammar on crates.io** was first published this autumn with few downloads. The older
  versions of this crate (0.0.x) predate Dart 3.
- `cargo deny` and `cargo audit` are left to the `add-dependency` step.

### The language server

- `dart language-server` speaks the protocol on its standard streams. It finds each package
  (`pubspec.yaml`, `analysis_options.yaml`) under the workspace folder itself, so oso's one server
  a project root serves a repository of several packages. No root detection by `pubspec.yaml` is
  needed.
- It publishes diagnostics, and offers completion, definition, hover, references, implementation,
  rename, code actions and formatting. Every one is a request oso already sends.
- Its settings are of two kinds: `initializationOptions` (`onlyAnalyzeProjectsWithOpenFiles`,
  `suggestFromUnimportedLibraries`, …) and the section `dart` of `workspace/configuration`. The
  defaults suit oso but for snippets, which oso does not claim.
- **Formatting** follows `formatter.page_width` in the project's `analysis_options.yaml`, not the
  request's `tabSize`. It answers `null` for a file with syntax errors, and an error for a file not
  on disk yet.
- Without a resolved package (`flutter pub get` never ran), every import is reported as missing.

### What a Flutter SDK's programs do

- **`bin/flutter` and `bin/dart` are shell scripts.** On a first run or after an SDK upgrade they
  take a lock, download the Dart SDK and rebuild the tool. Then they `exec` the real program, so
  the process id stays. They need `git` on `PATH`.
- **The Dart SDK inside** is `bin/cache/dart-sdk/bin/dart`, a native program with no such step.
- `flutter run` and `flutter test` resolve packages first, which can reach the network.

### `flutter run`: the machine protocol or the terminal

| | `flutter run --machine` | `flutter run` in a terminal |
|---|---|---|
| Talk | One JSON array a line, both ways | Keys `r`, `R`, `q`, and text to read |
| Reload | `app.restart` with an `appId`, answered with a code and a message | A key; the outcome is a line of prose |
| Starting | `app.start`, `app.progress`, `app.started` | Prose and a spinner |
| Reload on save | `reason: "save"`, `debounce: true`; asked during the first compile, it waits | A key sent into a terminal whose state is unknown |
| Logs and errors | `app.log`, with an `error` flag | Mixed with the tool's own words |
| Choosing a device | Must be given if there are several | Asks in the terminal |
| Lost | The tool's other keys (`p`, `w`, `o`, …), some reachable by `app.callServiceExtension` | Nothing |

`flutter daemon` speaks the same protocol, and adds devices (`device.getDevices`, `device.added`),
and emulators (`emulator.getEmulators`, `emulator.launch`). `flutter emulators` has no `--machine`.

### `flutter test --machine`

It is the `test` package's JSON reporter, one object a line, kept compatible by semantic
versioning: `testStart` with the test's file, line and column (`root_url` and `root_line` for a
widget test, whose own `url` is Flutter's), `error` with a message and a stack trace, `testDone`,
`print` and `done`. A test is chosen by line: `flutter test test/a_test.dart?line=12`. It works in
a plain Dart package that depends on `test`.

## Decision

The author answered the draft's ten questions on 2026-12-23, through the coordinator. Each part
names its question (Q), and the answers are under [Questions, answered](#questions-answered).

### The mode

- **`Mode::Dart`,** `Dart` in the modeline, `dart` in the configuration and the protocol, for
  `.dart` and the interpreter `dart`; `dart-mode` sets it by hand (reach `Look`).
- **Highlighting** by oso's own query, written from the grammar's node types, in the eleven
  classes, with only `#eq?`, `#match?` and `#any-of?`. Keywords, built-in types, class names,
  functions and constructors, named arguments and fields (`Property`), annotations (`Macro`),
  numbers and `true`, `false`, `null` (`Constant`), strings with the code in `${…}` drawn as code,
  and `//`, `///` and nested `/* */`. A ` ```dart ` fence too.
- **imenu and defuns** by a definitions query: classes, mixins, enums, extensions, extension
  types, typedefs, functions, methods, getters, setters and constructors.
- **Motion:** `sexp::Table::Dart`: `$` in names, `'`, `"`, `'''`, `"""` and `r'…'` strings, nested
  block comments; defun heads by line where no tree is.
- **Comments and brackets** as in Rust: `M-;` with `// `, and the electric pairs with `'`.
- **Indentation** by hand-written rules in `oso_core::indent::dart`, as every mode's
  ([ADR 0115](0115-indentation.md), Q1), not by a tree query. The target is what `dart format`
  writes: two spaces a level; a `(`, `[` or `{` that ends its line takes its elements one level
  in; a statement that goes on, four; a cascade's `..`, two; `case` one level in its `switch` and
  its body one more; strings over lines kept. `[modes.dart]` and EditorConfig override two spaces.

### Which SDK (Q1)

One finder serves the language server, runs, tests and devices. It runs on the worker's thread,
after the trust check, and takes the first of:

1. **`[flutter] sdk`,** an absolute path or `~/…`, in the person's configuration.
2. **`.fvm/flutter_sdk`,** in the package's directory or one above it, up to the project's root.
   In a worktree with none, the same place in the main repository, as the link is not committed.
3. **`flutter` on `PATH`,** its links followed to the SDK; then `dart` on `PATH`, for the server
   and for tests of plain Dart.
4. **The version manager's default:** `default` in `$FVM_CACHE_PATH`, or in `~/fvm`.

- **The link is judged by metadata alone,** as a server inside the project is (ADR 0138), but it
  leads outside the project. So it must lead to a directory under the version manager's
  `versions` directory (`$FVM_CACHE_PATH/versions` or `~/fvm/versions`), this user's, that no one
  else can change, nor the way to it. A repository that commits a link to elsewhere gets no SDK,
  and `*Messages*` says why. An SDK kept elsewhere is named in `[flutter] sdk`.
- **oso reads no version from the project** (`.fvmrc`), and never runs the version manager: it can
  ask questions and install an SDK. With a pin and no link, the line says so: `no .fvm/flutter_sdk:
  run fvm use in a terminal`.
- **What runs is the SDK's own program by absolute path:** `bin/cache/dart-sdk/bin/dart` for the
  server, `bin/flutter` for the rest. With no `dart-sdk` there, the server does not start, and says
  to run `flutter` once: opening a file never starts a download.

### The language server

A new built-in entry, `dart`, for `Mode::Dart`: `dart language-server --client-id oso
--client-version VERSION`, started, stopped and bounded as every server is.

- **Settings:** section `dart` with `completeFunctionCalls` and `enableSnippets` false, as oso shows
  neither. (`inlayHints` was false too, until oso showed them:
  [ADR 0369](0369-inlay-hints.md).)
  As amended by [ADR 0379](0379-snippets-in-completion.md) (the author, 2026-12-31): both are true, so that a call goes in with its
  arguments and the list has the server's templates.
- **`env`:** `FLUTTER_ROOT`, `PUB_CACHE`, `PUB_HOSTED_URL`, `FLUTTER_STORAGE_BASE_URL`,
  `XDG_CONFIG_HOME`.
- **`M-x lsp-format-buffer` is `dart format`** from then on, with no more work.
- **`M-.` into the SDK or a package** opens the file with the same server, as ADR 0138's Q8 has it.
- Dart's own requests (closing labels, outlines, `super`) are not part of this.

### Format on save (Q2, Q3)

- **`[save] format`,** a list of modes, `["dart"]` by default (Q3); `[]` turns it off. It works for
  any mode whose server formats.
- **A save by the person asks the server, and waits for it at most 1 s, off the UI thread:** the
  save is queued, keys go on, and the echo area says `Formatting…` after 200 ms. The answer applies
  under ADR 0192's rules; then come the cleanup, the final newline and the write, in one undo step.
- **The save always happens.** On no server, no answer in 1 s, an error, a syntax error or an edit
  made meanwhile, the text is written as it is, and the echo area says so: `Saved, not formatted:
  syntax errors`. `C-g` while it waits saves at once.
- **`[save] indent` does nothing in a buffer that was formatted.**
- **Not** at `C-x s`, at quitting, at an emergency save, or in a buffer that may hold secrets.
- **An agent's save** writes at once and marks the buffer `waits: format`: a new kind
  `Start::Format`, `Runs::Program` (ADR 0118).

### `flutter run` (Q4 to Q8)

- **`flutter run --machine` is the base.** oso gets states and errors as data, where a terminal
  gives keys and prose. Whoever wants the terminal has `C-x p m`.
- **`flutter-run`** starts `bin/flutter --suppress-analytics --no-version-check run --machine -d
  DEVICE` in the package's directory: the nearest one with a `pubspec.yaml`, from the buffer's file
  up to the project's root. `C-u` reads more arguments first (`--flavor dev -t lib/main_dev.dart`),
  split on blanks outside quotes, with no shell, and kept for the package (Q8, below). A run with
  kept arguments says so in the echo area: `flutter run on iPhone 16, with kept arguments`.
- **Only in a trusted project,** by the person's command, checked again on the thread before the
  spawn.
- **Hot reload, hot restart and quit** are `app.restart`, `app.restart` with `fullRestart`, and
  `app.stop`. A reload's answer is said in the echo area with its time.
- **The buffer, `*flutter: PACKAGE*`** (Q5), internal and read-only, is made at the start and not
  shown. `C-c f l` shows it, and so does an error, in another window, never selecting it: a run
  that does not start or ends in failure, a failed reload or restart, and the first error the app
  logs since the start or the last reload, so that a stream of errors does not bring back a window
  the person closed.
- **It holds** the tool's words, the app's logs, and errors in the error face, cleaned and capped
  as `M-&`'s output is (the last 8 MiB). `RET` on a place under the root, such as
  `package:app/main.dart:34:12` or a `file:` one, opens it; `n` and `p` go by such places. `r` and
  `R` reload and restart there, and `q` closes the window, never the app.
- **The pane header** of the project's Dart buffers says the run's state: `flutter: building`,
  `flutter: iPhone 16`, `flutter: reload failed`.
- **One run a project root,** at most 4 in all. A worktree is its own root.
- **Its end:** `app.stop`, then after 5 s `SIGTERM` to the group, and `SIGKILL` 5 s later. It is
  named by `C-x C-c`, `oso-restart` and `oso dev`'s handoff as an `M-&` is, and cannot be carried,
  as it is on pipes. If oso dies, its input closes, and the tool shuts down.

### Keys (Q4)

A menu, *Flutter*, on `C-c f`, which is free. As jejeje's, it is unbound and its commands hidden
until there is something to run: a trusted project with a `pubspec.yaml` was visited.

| Key | Command | Key | Command |
|---|---|---|---|
| `f` | `flutter-run` | `l` | `flutter-show-log` |
| `r` | `flutter-hot-reload` | `s` | `flutter-toggle-reload-on-save` |
| `R` | `flutter-hot-restart` | `d` | `flutter-select-device` |
| `k` | `flutter-quit` | `g` | `flutter-pub-get` |

The plan had five more for tests, `t`, `p`, `T`, `a` and `v`. They were not built: `C-c c` runs Flutter's tests, as every language's
([ADR 0361](0361-running-builds-and-tests.md), step 6).

`flutter-forget` (below) is `M-x` only.

### Reload on save (Q6, Q7)

- **`[flutter] reload-on-save`,** on by default, acts only while an app runs in debug mode. After
  the person's save of a `.dart` file of the run's package is written, oso sends `app.restart` with
  `reason: "save"` and `debounce: true`, so saving many files reloads once.
- **An agent's save through oso** holds it: `waits: reload`, a new kind `Start::HotReload`,
  `Runs::Program`. A file changed on disk, as a session's own edits are, reloads nothing: `C-c f r`
  does.

### Devices and emulators (Q8)

- **`flutter-select-device`** completes over the devices, then the emulators not running, each with
  its platform. It opens at once with the last list, and rows come as they are found. An emulator
  chosen is started, and becomes the device once it is up. On macOS each iOS simulator has a row by its
  name, in place of Flutter's one row for them all, and oso turns it on in the device pane ([ADR
  0357](0357-a-device-pane.md), step 6; the author, 2026-12-29). An Android emulator that oso knows is started there too, on macOS, and
  has one row by its name ([ADR 0380](0380-an-android-emulator-in-the-device-pane.md), step 6).
- **It asks `flutter daemon`,** started by the first choice, and stopped after 10 minutes with no
  question, at quitting and at untrusting. It is `flutter run --machine`'s protocol, so one module
  reads both.
- **A run's device** is the one kept for the package, else `[flutter] device`, else the simulator that
  is on in the device pane (ADR 0357, step 6; the author, 2026-12-29), else the only one there is. With
  several, or when the one named is not there, the choice opens. A simulator that is only off is turned
  on instead.

### What is kept for each project (Q8)

- **The settings** are `[flutter]`'s `sdk`, `device`, `reload-on-save` and `env`, in the person's
  configuration.
- **oso keeps two things itself:** the device last chosen (its id and name) and the extra arguments
  last given, for each package.
- **Where:** `flutter/projects` in oso's per-user state directory, never in the project. An entry
  goes by the main repository's root and the package's path in it, so a repository's worktrees
  share it.
- **How,** as the completion popup's history ([ADR 0295](0295-completion-history.md), The file):
  private (`0600`, in a private directory), JSON a line under a version line, read and replaced
  whole on a thread of its own, merged under a lock, and left alone if it cannot be read. It is
  read at the first Flutter command, never at a start or at opening a project. At most 200
  packages, the least recently used dropped first, 4 KiB of arguments each, 1 MiB in all.
- **Not kept:** arguments with a `--dart-define` that gives a value, as it may be a key, or into
  which a secret was yanked. They last until oso quits, and the echo area says `Arguments not
  kept: they may hold a secret`. `--dart-define-from-file` holds only a path, and is kept.
- **Read back as data:** arguments go to `flutter` as separate words, never to a shell, and only
  for a trusted project, at the person's command.
- **Agents** never open, change or save the file, as ADR 0295's: planted arguments would run.
- **Cleared by `M-x flutter-forget`,** `Person`: the selected buffer's package, or with `C-u` every
  one, from memory and the file, and for other running instances too. The file keeps when each was
  cleared, as ADR 0295's does.

### Tests

**Replaced by [ADR 0361](0361-running-builds-and-tests.md), step 6** (the author, 2026-12-29): the test at point is picked by its whole
name, not by its line; files in `integration_test/` run nothing, and oso names `C-c c c`; the view and the keys are that ADR's. What
follows is the plan as it was.

- **`flutter test --machine`** in the package's directory, with a file, `FILE?line=N`, or nothing.
  At point, `N` is the nearest line above that starts with `test(`, `testWidgets(` or `group(`.
  With a Dart SDK alone, `dart test --reporter json`.
- **`*flutter test: PACKAGE*`** shows the counts as they change, then each failure: its name, its
  message, and its place. Passed tests are only counted. `RET` goes to the first frame of the trace
  under the root, else to the test; `n` and `p` go by failures, `a` runs again. The echo area says
  the end: `✓ 42 passed` or `3 of 42 failed`. Like a run's buffer, it is shown at the first
  failure or by `C-c f v`, not at the start.
- One run of tests a project; a new one stops the old. `integration_test/` files run on the chosen
  device.

### Safety

- **Every command here is `Person`:** each starts a process or asks a running one to run the
  project's code. No agent tool reaches them.
- **The processes** go through `oso_platform::process`, each in a group of its own, its arguments
  out of the log (`--dart-define` may hold a key), with the base variables and: `FLUTTER_ROOT`,
  `PUB_CACHE`, `PUB_HOSTED_URL`, `FLUTTER_STORAGE_BASE_URL`, `ANDROID_HOME`, `ANDROID_SDK_ROOT`,
  `JAVA_HOME`, `GRADLE_USER_HOME`, `CHROME_EXECUTABLE`, `DEVELOPER_DIR`, `GEM_HOME`, `GEM_PATH`,
  `SSH_AUTH_SOCK`, and the names of `[flutter] env`.
- **What they write is outside text:** a line at most 4 MiB, JSON 128 deep, 16 pieces waiting,
  controls and bidi characters written out. A line that is no array in brackets is the tool's
  words, never a message.
- **Neither buffer reaches oso's log or the disk.** What agents may read is below.
- **A place is opened** only when it is under the root or the SDK, as text to visit.
- **`flutter-pub-get`,** and the resolving that runs and tests do, reach the network, by the
  person's command. Opening a project resolves nothing.
- **Unix first.** On Windows the server runs, as `dart.exe` is a program; `flutter.bat` is not
  started (ADR 0138, Windows), and the commands say so.

### What agents may read (Q9)

- **Agents read `*flutter: PACKAGE*` and `*flutter test: PACKAGE*`** as any buffer, by `text`, the
  state and pictures. A session can then see why a build, a reload or a test failed. They still
  run none of the commands.
- **The secret check applies, and does little here.** oso judges a buffer by its file's name and by
  what was yanked into it ([ADR 0044](0044-control-socket-trust-and-secret-buffers.md)); it never
  looks for secrets in text. These buffers have no file, so the check passes them, whatever the app
  prints.
- **So the buffer is withheld from agents, whole and for as long as it lives,** when oso has a
  reason to expect a secret: the run's or the test's arguments give a `--dart-define` a value, name
  a file whose name may hold secrets (`--dart-define-from-file=.env`), or had a secret yanked in.
  The pane header then says `private`.
- **oso never writes there** the arguments, nor the debugger's addresses (`app.debugPort`,
  `app.devTools`, `app.dtd`). In any line, a loopback address keeps its host and port and loses its
  path, where the debugger's token is.
- **No guess at tokens by their shape:** it would miss most, and look like a promise.

### Where the code goes

No new crate, crate edge or layer. `oso-core`: the mode, `indent::dart`, `sexp::Table::Dart`,
`editor::FlutterRequest`, `Start::{Format, HotReload}`. `oso-syntax`: the grammar and two queries.
`oso-lsp`: nothing expected. The tip crate: `app/flutter/` (`find`, `wire`, `run`, `devices`,
`tests`, `kept`), `commands/flutter.rs`, `bindings/flutter.rs`, `config/flutter.rs`, and
`app/servers/format.rs` for saves.

## What is gated

| Gate | What | Step |
|---|---|---|
| New dependency | `tree-sitter-dart = "=0.3.0"`: `Cargo.toml`, `Cargo.lock`, `deny.toml` | 2 |
| Process spawning | The SDK finder and the server; `flutter daemon`, `run`, `test`, `pub get` | 4, 6, 7, 9 |
| Trust model | A program outside the project, found by a link inside it; `security.md` | 4 |
| What a save starts | Format on save, reload on save | 5, 8 |
| File writing | `flutter/projects` in the state directory; the list of files agents never open | 6 |
| The agent channel | A run's log and test results are readable; `security.md` | 7, 9 |
| Protected files | `guardrails/public-api/*` (1 to 9); `crates/oso/tests/` (4 to 9); `crates/oso/Cargo.toml` and `Justfile` for `fake-flutter` (6) | |
| Perhaps `packaging/` | A run on a physical iPhone drives Xcode by Apple events, in oso's name: whether the app needs a usage text or an entitlement is to be tried in step 7 | 7 |

## Steps

Each is one pull request, with its docs. Sizes are lines added, tests and docs included, guessed
from the same steps of ADR 0192, 0215, 0191 and 0261.

| # | What | Size | Tests |
|---|---|---|---|
| 1 | The mode, sexp table, heads by line, comments, pairs, `[modes.dart]` | 500 | Unit: names, shebang, motion, comments |
| 2 | The grammar and both queries, fences. The dependency in a commit of its own, after the author sees the exact `Cargo.toml` and `Cargo.lock` diff, `cargo deny`, `cargo audit` and the size | 700 | Unit: captures, definitions, fences; property and crafted texts (`$`+`{`, `'''`, `a<b>/*`); `syntax_perf` numbers |
| 3 | Indentation | 2,000 | Unit: tables of formatted Dart, the fixed-point test; one flow for `TAB` and `RET` |
| 4 | The SDK finder, `[flutter] sdk`, the `dart` server entry | 1,000 | Unit: each place, bad links, worktrees; one flow with the fake server behind a `.fvm` link |
| 5 | Format on save | 1,200 | Unit: the order with the cleanup, undo, time out, edit meanwhile, agent's mark; flows: formats and saves, a slow server, `waits: format` |
| 6 | The protocol, `fake-flutter`, `flutter daemon`, devices and emulators, what is kept, `flutter-forget` | 2,500 | Unit: lines, bounds, bad JSON, the kept file, its merge and clear, arguments not kept; property tests of the reader; flows: a choice kept over a restart, and forgotten |
| 7 | `flutter-run`, its buffer and places, the menu, reload, restart, quit, `pub get`, quitting oso | 2,200 | Unit: states, stops, places, when it is shown, withheld and addresses cut; flows: run, reload, a failed reload shows the buffer, an agent reads it and not a `--dart-define` run's, quit, `C-x C-c` |
| 8 | Reload on save | 500 | Unit: which saves; flows: a save reloads once, an agent's waits |
| 9 | Tests: file, project, at point, again, and the jump | 1,600 | Unit: the reporter's events, frames, the line at point; flows: a failure and `RET`, a new run stops the old |

- **Order:** 1 first; then 2, 3 and 4 side by side; 5 and 6 after 4; 7 after 6; 8 and 9 after 7.
  Dart is good to write in after 4.
- **Every step with a flow needs the window slot.** 1 and 2 need none but a look at the app.
- **Flows use `fake-flutter`,** a dev-only program as `fake-je` is. No test runs a real SDK. Steps
  4, 7 and 9 are tried once by hand with the author's SDK, with their leave.

## Questions, answered

Each by the author, 2026-12-23, through the coordinator.

| Question | Chosen |
|---|---|
| Q1: which SDK? | The setting, the `.fvm` link (only into the version manager's `versions` directory, its owner and permissions checked), `PATH`, then the version manager's default |
| Q2: what does a save do while it formats? | It waits up to 1 s, then writes the text formatted or as it is; amends ADR 0192 |
| Q3: where is format on save on? | For Dart by default: `[save] format = ["dart"]` |
| Q4: the keys? | The menu on `C-c f`, with `k` to quit the app |
| Q5: where does a run's output show? | In `*flutter: PACKAGE*`, shown only on an error or by `C-c f l` |
| Q6: reload on save by default? | On, while an app runs |
| Q7: do a session's edits on disk reload? | No: `C-c f r` |
| Q8: names and memory of settings? | `[flutter]` as proposed; the chosen device and the extra arguments are also kept on disk for each project |
| Q9: may agents read a run's log and test results? | Yes, as `text` reads a buffer |
| Q10: the dependency? | `tree-sitter-dart =0.3.0`; `cargo deny`, `cargo audit`, the size and the exact diff in its pull request |

Not chosen: `PATH` alone, or a link leading anywhere (Q1); a second write after formatting (Q2); a
key in Dart buffers only (Q4); the log in a window from the start, or in a float (Q5); a reload for
every change on disk (Q7); memory until oso quits (Q8); both buffers withheld (Q9).

## Changes to accepted ADRs

Each passage stays in its ADR as written; what holds now follows it. The status of each ADR named
gains `amended by 0343`.

- [ADR 0192](0192-c-c-plus-plus-ruby-and-bash.md), Q14, "a save never waits on a server": the
  person's save in a mode of `[save] format` waits at most 1 s, and is written whatever comes.
- [ADR 0138](0138-language-servers.md): the table gains `dart`; "The program must stay inside the
  root" has one exception, the link to an SDK.
- [ADR 0118](0118-what-an-agents-open-or-save-starts.md): two more kinds, `format` and
  `hot-reload`.
- [ADR 0216](0216-reindent-on-save.md): no reindent on save where the server formatted.
- [ADR 0111](0111-tree-sitter-highlighting.md), [ADR 0115](0115-indentation.md) and
  [ADR 0190](0190-emacs-motion-by-expressions-defuns-paragraphs-and-sentences.md): Dart's grammar,
  indentation, sexp table and heads.

`security.md` says that formatting is "never run by a save", and that a program inside a project
must lie under its root. Steps 5 and 4 change those lines; steps 6, 7 and 9 add what is kept on
disk and what agents read. `M-&`'s buffers stay withheld (ADR 0261).

## Consequences

- Dart files are in colour, indented and served in trusted projects. An app reloads on a save,
  with errors a key away from their place.
- Format on save comes to every server that formats, for whoever lists its mode.
- A save in Dart can be up to 1 s late when the server is busy, as while it first reads a project.
- A new file's first save is not formatted, as the server wants the file on disk.
- oso follows a protocol of Flutter's tool. It has grown by additions and carries a version; a
  break would stop part 3, not the editor.
- One more grammar's C runs on untrusted files, from one maintainer.
- A run ends when oso restarts.
- **A token an app or a test prints is there for agents to read,** and so may reach a model's
  provider. What oso withholds covers the secrets it is told of on the command line, not what the
  app reads or receives by itself. An app that logs its requests is the likely case.
- **What an app prints is outside text that an agent may read:** a server's answer in a log can try
  to instruct it, as a web page can. The agent's own permission rules are what holds there.
- A device's name and id and a run's arguments are on disk in clear text, for this user alone.
- Later: debugging, DevTools, widget outlines, profile and release runs, coverage, snippets.

## Alternatives considered

- **`flutter run` in a terminal, with keys sent to it:** nothing to parse and every key of the
  tool, but whether a reload worked would be read from prose, and a key could reach a question the
  tool asks.
- **The debug adapter (`flutter debug-adapter`):** the way to breakpoints, but oso has no debugger,
  and it would be a second protocol for the same reload.
- **`flutter devices --machine` for each choice:** no daemon to keep, but the tool starts anew each
  time, and it neither lists nor starts emulators.
- **`dart format` as a process on save:** a second formatter beside the server, a start for each
  save, and one more program.
- **Running through the version manager** (`fvm flutter …`): it finds the version itself, but may
  ask or install, and sits between oso and the process it must stop.
- **Keeping the device and arguments in the project:** it would be shared by worktrees and by
  commits, and a repository could then choose what a run is given.
- **Two ADRs, Dart and Flutter:** the SDK finder and the save's order serve both.

## As built

### Step 1: the mode

- **`Mode::Dart`** (public): `.dart`, ignoring ASCII case, and the interpreter `dart`, a version
  after it allowed. `dart-mode` sets it, with reach `Look`. `[modes.dart]` sets its indentation, two
  spaces by default, so `Editor::set_mode_indents` takes 19 modes. The language id is `dart`; there
  is no server entry yet. No grammar yet either: `Buffer::can_highlight` and `Language::of` leave
  it out. Lines keep the indentation of the one before (`indent::fundamental`) until step 3.
- **Comments and pairs:** `M-;` writes `//`; `"` and `'` pair, and `` ` `` does not.
- **`sexp::Table::Dart`** (public): `$` is a symbol character. Without highlights each line is read
  from its own start: `"` and `'` strings with escapes, `//`, and `/* */` on one line. So a `'''`
  or `"""` string over lines is not seen, `r'\'` is read with its backslash as an escape, a quote
  inside a string's `${…}` ends the string, and a nested block comment ends at its first `*/`. Step
  2's highlights settle these.
- **Defun heads by line** (`sexp/heads.rs`), at any indentation, each ending after its braces:
  - a type: `class`, `mixin`, `enum`, `extension` (`extension type` too) or `typedef`, with a name
    after it, or `<` for an extension with no name, after any of `abstract`, `base`, `final`,
    `interface`, `sealed` and `mixin`;
  - a function, method, constructor or getter: a line that ends with `{`, starts with a name, and
    has closed parentheses before the `{`, or no parentheses and the word `get`.
- **Not heads:** a line that starts with a statement's word (`if`, `for`, `while`, `switch`, `do`,
  `try`, `catch`, `on`, `else`, `finally`, `return`, `case`, `default`, `await`, `yield`, `throw`);
  a callback in a call, whose `(` is still open; a named argument (`builder: (context) {`); and a
  line with `=` outside brackets (`final f = () {`, `=> switch (a) {`), but for an `operator`'s and
  a constructor's initializers.
- **Missed until step 2's tree finds them:** functions with a `=>` body, with their whole body on
  the head's line (`void a() {}`) or with a head over several lines, and those after an annotation
  on the same line or with a record as their return type.

### Step 2: the grammar

- **`tree-sitter-dart =0.3.0`,** `Language::Dart` (public), built from oso's copy in
  `patches/tree-sitter-dart`, as the last points say. The sha256 is the one above and the index's,
  `cargo deny` passes, and RustSec, checked by hand, has nothing about it. It adds 1.49 MB
  to the release binary (43.31 MB to 44.80 MB, on macOS).
- **`queries/dart/highlights.scm`,** written from the grammar's node types. A capitalised name is a
  type, one called too (`Text('a')`), and an all-caps one a constant. A constructor's own name
  (`.square`), functions, getters and setters are functions; fields, named arguments and labels
  properties; `@` and an annotation's name, not its arguments, a macro; `#sym` a constant. An
  import's prefix, parameters and variables are plain, and so is a type in lower case that is not
  built in.
- **Words that are keywords in some places only** (`type`, `on`, `show`, `get`, …, 33 of them): the
  grammar puts the keyword's token inside a name's identifier, so each is a keyword only in the
  nodes that make it one. A test names them all as variables and fields.
- **Strings:** the text and the quotes are strings; `$name` and `${…}` are code, and a raw string is
  one string. This settles what step 1's lines misread in strings and nested comments, once a
  buffer is highlighted.
- **`queries/dart/definitions.scm`** finds what step 1 missed: `=>` bodies, a body on the head's
  line, heads over several lines, members without a body, records as return types, local functions.
  A named constructor is `Point.origin`: a match may hold several `@name`s, and the name runs from
  the first to the last. An extension is an `impl`, by its name or the type it extends. Fields and
  variables are no definitions.
- **Annotations are in a definition's node,** so `document/defuns` starts a Dart definition after
  them, on the line its head is on, as the lines do. `C-M-h` takes in the annotations on the lines
  just above, one line each.
- **The lines of step 1 stay** for a buffer with no tree: before the first report, past the size
  limit, or when it may hold secrets.
- **Fences** tagged `dart`, and Org's `dart` src blocks, are highlighted, and edited in Dart mode.
- **The scanner as published costs more on crafted text than [The grammar](#the-grammar) says.** In
  error recovery it read from each place to the end of the line for a string's end, and it read each
  unclosed `/*` to the end of the text. The choice was to take it so, with the first parse's 5 s
  limit to end it, or to change it in a copy. **The copy was the author's choice** (the author,
  2026-12-23).
- **The copy changes two things** in `src/scanner.c`, as Lua's does (ADR 0228): an unclosed `/*` runs
  to the end of the text as a comment, as Dart reads it, and in error recovery the scanner looks for
  no string's text. No crafted text is now read more than about twice (a test counts the bytes):

  | 16 KiB of (release build, to highlight) | As published | oso's copy | Rust's grammar |
  |---|---|---|---|
  | `@` on one line | 321 ms, read 8,159 times | 17 ms | 11 ms |
  | `/*` on one line | 288 ms, read 8,161 times | 5 ms | 2 ms |
  | `` ` `` on one line | 335 ms, in one slice | 5 ms | 2 ms |
  | 256 KiB of `/*` lines | plain, past the 5 s limit | 9 ms | not measured |

- **What the copy costs is colour in broken code.** A valid text's tree is as before (a test, and
  five of Flutter's own files). Where error recovery skips a string, its words are read as code, so
  an `if` in it is a keyword's colour; as published, the string was plain. Strings on the lines
  after, and most beside an error, are strings in both.
- **Ordinary code costs about what Rust's does** (`syntax_perf`, a release build, 12 MiB of
  Flutter's own sources against as much of oso's): 1.1 s to parse and highlight against 1.3 s, and
  0.10 s after a key in the middle against 0.03 s, in slices of 20 ms. Dart's queries take several
  times as long to compile as Rust's, once a session, so the first Dart file's first screen has its
  colour after 0.07 s, against 0.02 s.

### Step 3: indentation

- **`oso_core::indent::dart`** (public) replaces `indent::fundamental` in `Mode::Dart`, so the last
  sentence of step 1's first point no longer holds. It is a lexer of its own over the shared pass
  of ADR 0115, line by line and with no tree. `TAB`, `RET` (between brackets too), `C-M-\`, a
  typed closer, `M-;` on a blank line and `[save] indent` use it.
- **The target is `dart format` since language version 3.8.** 3.7 laid conditionals and the values
  after `=` out otherwise. A level is `indent_size`; "two levels" below is the formatter's four
  spaces.
- **Brackets.** One that ends its line takes what it holds one level in. One that does not leaves a
  block or list opened after it where its own line is: `f(() {`. A `{` or `[` that ends a line
  after a `,` in a split parameter list opens the optional ones, which stay with the others. A `<`
  is a bracket unless it has a space before it, after an operand.
- **A statement that goes on is laid out by how tightly its operators bind.** Each bracket keeps
  the levels open in its statement: a looser operator ends the tighter ones, the operands of one
  sit together, and one inside another goes two levels further. After a `=`, `=>` or `name:` that
  ends its line, the operands line up with the first one. `?` and `:` sit together, and what they
  hold counts from past them. A `.` goes two levels in, a `..` one.
- **Switches.** `case` one level in and its lines one more. In a switch expression, `||` patterns
  sit together, and a body after `=>` goes one level past its pattern; a `when` goes two.
- **Constructors and classes.** The `:` goes one level in, and later initializers line up with the
  first, also after `}) :`. Clauses go two levels in, and their lists two more. A body's `{` goes
  back to the first line whatever came between.
- **Strings.** A line inside `'''` or `"""` keeps its indentation. The code in `${…}` is read as
  code. A string after a string goes two levels in, but lines up after a `=` and where it is a
  call's first string.
- **Bounds:** 256 brackets and 256 levels are kept. The anchors are `}`, `@` and the words that
  start a declaration, at column 0.
- **Cost** (`text_perf`, 2 MiB): `RET` takes 4.8 µs at one cursor (p50), and 4.1 ms at most (p99) on
  crafted text. At 1,000 cursors spread over the file, a command runs out of what it may read
  (ADR 0115), and the last ones copy the line before; the Ruby and C++ samples stay inside it, as
  their anchors are nearer each other than a Dart class's.
- **Left to the person,** as a pass forward cannot tell them:
  - an operand or a chain's first call split before a looser operator or a later line that starts
    with `.` (`f(\n…\n)` then `.b()`); `dart format` moves the earlier lines in;
  - a group split inside another operator's operand, and a `case` whose pattern is split before
    its `when`;
  - a comment before a `case` sits with the lines of the case above, and one before the first
    `..` or `:` two levels in;
  - a call's first string split over lines when another string comes later in the call.
- **Checked** against formatted Dart from outside this repository, read as data: 12 of about 29,800
  lines of an ordinary package would move: six in a `case` split before its `when`, two comments
  before a `case`, and four lines inside block comments. The tests' Dart is written for them. There is no Dart in this repository for
  `indent::fixed_point` to read, so the tables are the fixed point: each line is asked with the
  others and alone.

### Step 4: the SDK finder and the server

- **The finder** is `app/flutter/find.rs`. The server's gate runs it before each start and
  restart, on the server's thread, after the trust check; it follows links and reads metadata, and
  runs nothing. The entry `dart` says so by `in_sdk`, which holds `[flutter] sdk`, so that a change
  of it is a change of the entry. A `command` of the person's in `[lsp.servers.dart]` replaces the
  finder.
- **The package** is the nearest directory with a `pubspec.yaml`, at the file's directory or above
  it, up to the root; with none, only the root is looked in. The server is one a root, so the
  file whose visit started it says which package's link counts.
- **The first place there decides.** A `[flutter] sdk` that is not there, a link that fails a check
  and an SDK with no `dart-sdk` each give no server, and no later place is tried.
- **The link's checks:** `versions` and the link's target are compared with their links followed;
  the target, the `dart` in it, and every directory and link on the way must pass ADR 0108's
  check, so a group that may write one of them refuses it too.
- **The main repository** is the one project detection finds afresh: a root in the record of
  trusted projects, which records the worktree back (ADR 0114).
- **Chosen while building** (the author, 2026-12-23):
  - A pin (`.fvmrc` or `.fvm/fvm_config.json`, seen by its name and never read) with no link does
    not stop the search: `PATH` and the default are tried, and the line about `fvm use` is said
    once a project, with the SDK used until then.
  - A version manager's directory inside the project, or inside the worktree's main repository, is
    refused, and so is its default: the repository could fill it.
  - On Windows the link is passed over with a line in `*LSP*`, as no owner is read there (ADR 0138,
    Windows); the other places are looked in.
  - `flutter` or `dart` on `PATH` counts only when it is in an SDK: beside `packages/flutter_tools`,
    or for a plain Dart SDK `lib/core`. A version manager's own script is passed over with a line in
    `*LSP*`, as it could install an SDK. `dart` in a Flutter SDK's `bin` leads to that SDK's real
    program.
- **The flow** does not set `PATH`, which no child may be given: each of its projects has a link,
  which decides before `PATH` is looked at, and its home and `$FVM_CACHE_PATH` are its own.
- **Not tried with a real SDK yet:** that waits for the author.

### Step 5: format on save

- **The wait** is oso-core's (`editor/save/format.rs`): the person's save of the selected window's
  buffer queues `ServerRequest::FormatForSave` and counts as saving until the host calls
  `Editor::save_formatted`, so a second save, a kill and a restart are refused as during a write.
  The host's half is `app/servers/format/on_save.rs`: one deadline in the event loop, no thread.
- **The order:** the server's edits, the reindent if there were none to be had, the cleanup, the
  final newline, the write, then `didSave`. One undo step, apart from the typing before it; a
  cleanup on its own thread joins it by the undo mark the reindent uses.
- **"Already formatted" counts as formatted,** so `[save] indent` does nothing there either.
- **Chosen while building** (the author, 2026-12-23): an edit made during the wait ends it, and is
  written with the text, unformatted, as the cleanup's wait already did.
- **`null` is told from no edits:** `oso-lsp` gained `Answered::NotFormatted`, as Dart's server
  answers `null` for a file with syntax errors. Of another server the echo area says
  `NAME gave no formatting`; `lsp-format-buffer` still says `already formatted` of both.
- **The reason is said after the write,** in place of `Wrote FILE`. A write that failed, or that
  the disk did not confirm, keeps its own message.
- **Leaving oso and the end of the session** end the wait too. While an undo goes on in steps
  (ADR 0119) the save waits for its end, past the second if need be, so that no text between two
  steps is written.
- **`waits: format`** is set only where the save would also have been told to a server that has the
  file open. A person's save there formats even an unmodified buffer. An older build that takes
  over in a restart reads the kind as every kind that runs a program, so no version changed.
- **Not tried with a real SDK yet:** that waits for the author.

### Step 6: `flutter daemon`, devices, and what is kept

- **The protocol** is read in `app/flutter/wire.rs` and `talk.rs`. A line that starts with `[{` and
  ends with `}]` is a message; any other is the tool's own words, and is passed over. A line longer
  than 4 MiB is dropped to its end and counted in the log. At most 32 requests wait for an answer,
  and at most 256 devices and 256 emulators are kept, with ids and names of a bounded length.
- **One daemon serves every trusted project with the same SDK** (the author, 2026-12-23). It runs
  in the SDK's directory, not in a project. Another SDK or a change of `[flutter] env` ends it and
  starts another, and so does taking back the trust of a project it served.
- **What starts** is the SDK's own `bin/flutter`, found as step 4 finds `dart`, with
  `--suppress-analytics --no-version-check daemon`. Its three streams are pipes. The trust is checked
  just before the start.
- **It is stopped** by closing its input, at which it ends by itself, then by `SIGTERM` after 5 s,
  then by `SIGKILL` 5 s later. **The signals go to the daemon alone, not to its group** (the author,
  2026-12-23), as an Android emulator it started is its child, and is to stay open. oso's exit sends
  `SIGTERM`, closes the input and waits for nothing.
- **`M-x flutter-select-device`** opens the prompt at once with the rows last seen; its label says
  which device is kept, `Device (now iPhone 16): ` (the author, 2026-12-23). Rows that would read the
  same have their ids. An emulator chosen is waited for for 3 minutes, asking again every 5 s, and
  then becomes the device. A simulator is turned on by oso instead (ADR 0357, step 6), and so is
  an Android emulator that oso knows (ADR 0380, step 6). `d` on `C-c f` comes with the menu, in step 7.
- **`flutter/projects`** starts with a line of the version and the time of the last clear of every
  package, then has one line of JSON a package, the last used first: 200 packages, 1 MiB, `0600`. A
  write reads the file again and merges it, under a lock, the later change of a device or of the
  arguments winning. A clear is kept as its time, so that another instance does not write back what
  was forgotten. A file that cannot be read, or of another version, is never replaced.
- **The arguments' store is built and tested here,** and the first command that takes arguments
  comes in step 7 (the author, 2026-12-23). Kept in memory only, beside `--dart-define` with a value:
  `--web-define` and `--web-header`, whose values can be keys as well. `--dart-define-from-file`
  names a file, and is kept.
- **`C-u M-x flutter-forget`** clears every package without a question (the author, 2026-12-23).
- **Windows:** `flutter` is a script there, which oso does not start (ADR 0138); the prompt says so.
- **`fake-flutter`** is a binary of dev builds only, as the fake `je` is. No test runs a real SDK.
- **Tried with a real SDK** for iOS simulators alone (2026-12-29 and 2026-12-31; ADR 0357, step 6).

### Step 7: running an app

Built in five parts, a pull request each: the shared start (7a), run and quit (7b), reload, restart
and errors (7c), arguments and what agents read (7d), the menu and `pub get` (7e).

- **7a:** `app/flutter/tool.rs` starts the SDK's `flutter` for the daemon and for runs, and
  `pipes.rs` reads what it writes.
- **7b:** `flutter-run`, `flutter-quit` and `flutter-show-log`, with no key yet; `[flutter] device`,
  an id or a name; `Mode::FlutterLog` (public).
  - **The device:** `flutter-run` always asks the daemon, and starts as soon as the device wanted is
    listed. The choice opens once every device and emulator is told and that one is not there, unless
    it is a simulator, which is turned on first (ADR 0357, step 6). It
    opens only while the person is still in the buffer they asked from, with no prompt open and no
    key sequence under way; else the echo area says to choose. A device chosen there is kept, and
    the app runs on it.
  - **The stop** (the author, 2026-12-23): the signals go to the run's whole group, unlike the
    daemon's, as what the tool started builds the app or is the app. An app that runs gets
    `app.stop`, then `SIGTERM` after 5 s, then `SIGKILL` 5 s later. Before `app.started` its input is
    closed and `SIGTERM` sent at once, then `SIGKILL` after 5 s. At oso's exit all are asked to stop
    and their input closed, are waited for at most 300 ms together, and then get `SIGTERM`, and no
    `SIGKILL`. `C-x k` on the log asks, then ends the run; so does untrusting the project, without
    a question. When the tool ends, all it wrote is read, however busy the computer is. What
    something it started, which holds its output, still writes is read for 200 ms.
  - **`flutter-run` while the app runs** only says so and names what ends it (the author,
    2026-12-23).
  - **The log** is cleaned as `M-&`'s output is: controls and bidi characters are taken out. A
    message oso does not know is passed over.
  - **Tried once with a real SDK** on an iOS simulator (2026-12-31; ADR 0357, step 6): run and quit
    worked. The reload of 7c is still untried.
- **7c:** `flutter-hot-reload`, `flutter-hot-restart` and, in the log, `flutter-visit-place`,
  `flutter-next-place` and `flutter-previous-place`; `FlutterState` (public).
  - **One reload at a time,** and none before `app.started`, while the app stops, or when `app.start`
    says that the device takes none. The answer is told after the text that came before it.
  - **An error** is what the tool marks as one, and an app's line with `EXCEPTION CAUGHT BY` or
    `Unhandled Exception:`, as a device's own log comes with no mark. The tool's error stream is
    drawn plain: it holds warnings too.
  - **The header** also says `flutter: stopping`. `reload failed` stays until a reload or a restart is
    done. Agents are not told of any of it.
  - **A place** is `package:`, `file:` or a path from the package's directory, as compilers write
    it. It opens in the log's window, with `M-,` back to the log, and only a file under the
    project's root or the run's SDK: one in the package cache does not open.
  - **`n` and `p`** look at most 1 MiB of lines through for one press, then say so.
- **7d:** `C-u flutter-run` reads the arguments, and agents read the log.
  - **The prompt** opens once the package is found and what is kept is read, holding the arguments
    kept, and only while the person is still where they asked. An empty line keeps none. It has no
    history, as the arguments may hold a key.
  - **The words** are parted by blanks; quotes and backslashes keep a blank in one, and nothing else
    in the line means anything. `-d` and `--device-id` are refused: the choice of the device is
    oso's. A line refused comes back in the prompt, which says why (the author, 2026-12-23).
  - **Kept in memory only,** the arguments are used until oso quits, and the echo area says `with
    arguments` in place of `with kept arguments`. Those a secret was yanked into still count as
    secret when the prompt holds them again.
  - **The channel** lists these logs in `state` and gives them by `text`, though they are internal
    buffers, which it otherwise leaves out.
  - **The log withheld** stays so for later runs that write in it, until it is killed. Its header says
    `private`, and the echo area's line of a failure there is withheld too. A `--dart-define-from-file`
    is judged by its name alone, not by where a link leads or by what the file holds.
- **7e:** the menu, and `flutter-pub-get`.
  - **The menu** has the keys whose commands exist: `f`, `r`, `R`, `k`, `l`, `d` and `g`. The others
    come with theirs. Until a package is found every Flutter command is hidden, `flutter-forget` too.
  - **A package is looked for** off the UI thread where the selected buffer's file is, up to the
    project's root, once a directory, and only in a trusted project. The directories are looked at again
    once the window was left. Once one is found, the commands stay for as long as oso runs, though the
    trust be taken back; each checks it.
  - **`flutter pub get`** runs in the package's directory, one a project root and 4 in all. It takes
    no input. `C-u` ends it, as do taking back the trust and oso's exit: `SIGTERM` to its group at once,
    then `SIGKILL` after 5 s, or at the exit nothing more.
  - **Its output** goes to `*flutter pub get: PACKAGE*`, in memory only, which shows only when it fails,
    without being selected (the author, 2026-12-23). The echo area says how it ended, and none of its
    words. **Agents never read it,** as they never read `M-&`'s (the author, 2026-12-23): it may name a
    private host.
  - **It is not named** by `C-x C-c`, as an app is: a `pub get` cut short is run again.

### Step 8: reload on save

- **Which saves:** the person's, that wrote a `.dart` file under the directory of the app's package, by where
  its path leads, in the project the app runs for. Not a write to another file, nor a save on the way out of
  oso. A local package elsewhere that the app depends on reloads nothing: `C-c f r` does.
- **oso joins the saves,** where the text above leaves that to the tool: one reload at a time, as in 7c, asked
  for once no save of the project goes on, and at most one more after it, however many saves came. A save
  during a reload would be lost otherwise. The message still has `reason: "save"` and `debounce: true`.
- **During the first build** oso holds the reload, where the text above lets the tool do so, and asks for one at
  `app.started`. The build may have read the file before the save.
- **Debug mode** is `mode` in `app.start`, or none given, and `supportsRestart` not false. The mode's place there
  was read in the source of Flutter 3.47.2.
- **The log's window** (the author, 2026-12-31): a save's reload that fails shows it only if the one before it did
  not fail. The header and the echo area say each failure, and one by hand always shows it.
- **What fails never takes the selected window** (2026-12-31), as the person may type there: not a reload, nor a run or a
  `pub get`. Where no other window can show the log, the header and the echo area alone say it. `display-buffer`'s rule
  ([ADR 0247](0247-help-in-another-window.md)) takes the selected window if it showed the log before and no other did.
- **`flutter-toggle-reload-on-save`** is for every project, until oso ends or the setting changes in `config.toml`
  (the author, 2026-12-31). A restart does not hand it over.
- **`waits: reload`** goes at any reload or restart of the app, by hand too, as it takes the files from the disk,
  and at the app's end (ADR 0118).
- **With the tests at each save on too** ([ADR 0361](0361-running-builds-and-tests.md), step 9c), one save asks for both once
  no save of the project goes on: for the reload first, then the tests start, and neither waits for the other. With another file
  unsaved the app still reloads, with what is on disk, and the tests do not run. **One line says both** (the author, 2026-12-31):
  `Reloaded app in 320 ms. Tests not run: lib/b.dart is not saved`, or after a failed reload its failure first. In a narrow window
  the file loses its directories first. If there is still no room, only why the tests did not run is said, or only the
  failure. The header says `flutter: iPhone 17  tests on save  run 0:42`, and keeps each failure: `flutter: reload failed
  tests on save  ✗ 2 failed`, whichever fails first (2027-01-01): where the log takes the window of the tests' output, the
  header says their failure again.
- **What an agent wrote on disk** runs in the app at the person's next save there: accepted (the author,
  2026-12-31), and in `security.md`.
- **A refusal of the tool's** is said by its first line that is not blank, whether it comes as an error or as an
  answer with a code. The rest of an error was said before, its line breaks as `\u{a}`.
- **Code that does not compile** is said by the first error that the tool wrote since the reload was asked for:
  `app: reload failed: lib/main.dart:77:15: Expected an identifier, but got ';'.` Its answer says only `DevFS synchronization
  failed`. The place opens from the log, not by `M-g n`, which goes by the errors of a project's runs (ADR 0361).
- **Tried once with the real SDK** (Flutter 3.47.2, an iPhone simulator, 2026-12-31), without the last mend of the log's window:
  - A save reloaded the app 0.4 s after the keys, two files saved at once were one reload, and the app kept its state. After code
    that does not compile the app ran on, and the mended save reloaded it.
  - With the tests at each save on, the reload came 0.3 s after the keys, while `flutter test` still ran. The tests passed, and wrote nothing
    of a lock that they waited for.
  - **Not known:** whether the tests passed as they ran alone before that, as the trial's script did not read it; and what a
    `flutter test` does that is started during a first build.
