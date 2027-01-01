# 0361. Running a project's builds and tests, and going to their errors

- Status: Accepted (the author, 2026-12-26)
- Date: 2026-12-26

## Context

The author asked on 2026-12-26 to run a project's tests and builds from oso and to go to the places of their errors, as
Emacs's `compile`, `recompile` and `next-error`, in every language oso knows.

`M-&` ([ADR 0261](0261-shell-command-and-async-shell-command.md)) already runs a command and streams its output, but no
place in it opens, and nothing finds a project's own command. [ADR 0343](0343-dart-and-flutter.md) decided this for
Flutter's tests alone, which are not built.

Tried on 2026-12-26, on small projects: `cargo test`, `go test` and `swift test` end with 0 when their filter matches no
test. A failure's text holds its file and line for each tool tried, but Go's and Swift Testing's name no directory.

## Decision

The author chose the recommended answer to each of the eight questions on 2026-12-26. Those are marked (A).

### Commands

- **`compile`** reads any command in a prompt and runs it in the project's root by the person's shell. **`recompile`** runs
  the last one again. **`run-test-at-point`, `run-test-file` and `run-test-all`** run tests. **`next-error`,
  `previous-error`, `first-error` and `run-list-errors`** go to the errors. **`kill-compilation`** stops the run, and
  **`run-show`** shows its buffer.
- All are `Person`.
- **Keys:** the menu *Run* on `C-c c`, `C-x p c` for `compile` and `` C-x ` `` for `next-error` (A). `M-g n` and `M-g p` go by
  what was used last (A). The menu was first to be on `C-c r`, which the author's own configuration binds to
  `review-layout`; asked again, they chose `C-c c` (the author, 2026-12-26).
- **One run a root,** a worktree being its own, and 4 in all. The same command again stops the one before; another asks.

### Which command

- **oso finds it by reading files alone,** on a worker, from a built-in table. No tool is asked.
- **A person's own entries are in `config.toml`,** `[run.tests.LANGUAGE]` and `[run.projects."ROOT"]`. Nothing in a
  repository is configuration.
- **It is an argument array, with no shell.** Its placeholders are filled in one pass.
- **`package.json`'s scripts** run by `npm`, `pnpm`, `yarn` or `bun`, as the lock file beside it says, and the row shows which
  (the author, 2026-12-27). The last three may fetch the version of themselves that a project names; that was not tried.
- **A run in which no test ran is said as such,** never as passed. A run that ended with other than 0 is never shown as
  passed.

### Trust and processes

- **What a person typed runs in any project,** as `M-&` does. **What oso found in files runs only in a trusted one,**
  looked at again just before the start.
- **The first time in each project, for each tool, the command is shown** and `RET` runs it (A).
- **Nothing runs by itself, but for one thing that the person turns on:** `run-on-save-mode` runs a project's last test command again at each
  save of the person's there, until they turn it off or oso ends (the author, 2026-12-29). It is off in every project, and nothing in a
  project or in `config.toml` turns it on.
- **With unsaved files** oso asks once whether to save them (A): one question for all of them, at each run that finds some (the
  author, 2026-12-27).
- The process, its environment, its end and the cleaning of its output are `M-&`'s. The output keeps its last 8 MiB. At most
  1,000 errors, 1,000 other places and 1,000 tests are kept apart from it.
- **The buffer is withheld from agents,** and no agent starts a run. They read one only as the person hands it over (step 12).

### Errors

- **Tools' text is read by rules,** on the run's thread; Go's and Dart's machine form is read instead. JUnit XML is not.
- **`next-error` goes only to regular files under the root.** `RET` on a place outside opens it as `C-x C-f` would, and says
  so.
- **A place in a buffer that was open moves with its edits.** A file changed on disk since is marked so.

### What the person sees

- **`*run: NAME*`** shows a typed command's output, and for tests the failures, with `o` for the output (A).
- **A place is blue and underlined,** in a face of its own, not in a link's teal (the author, 2026-12-27).
- **It opens** at once for a typed command, and at the first failure for tests (A).
- **The header has a chip** while a run goes on and after a failure until it was looked at, and a toast says the end (A).

### Steps

1. `compile`, `recompile`, `kill-compilation`, the run's buffer, the general rule for places, `next-error` and the others,
   and the menu.
2. A rule for each tool, bare names, files that changed, the list with a preview, `M-g n`, the chip and the toast.
3. Commands from the project's files, trust and unsaved files.
4. Tests of Rust and Go, with the view of the failures, and the first showing: only here does oso first choose a command
   that the person neither typed nor picked (the author, 2026-12-27).
5. Python, JavaScript, TypeScript and Ruby.
6. Dart and Flutter, in place of ADR 0343's step 9.
7. Swift, Haskell ([ADR 0375](0375-haskell.md)), Java and Kotlin.
8. `[run]` in `config.toml`, and what is kept over a restart.
9. ctest, Xcode by settings, and a run again on save, off.
10. OCaml ([ADR 0378](0378-ocaml.md)).
11. The recipe or the target at the cursor of a justfile or a makefile.
12. Handing a run to a session.

## Step 1, as built

Built on 2026-12-26.

- **A run is one of `M-&`'s commands** on its thread, in a buffer of its own mode. So `C-x k`, `C-x C-c` and `oso-restart` name
  and end it as they do an `M-&`.
- **Which run:** that of the buffer's root, else the one started last. A buffer in no project has its directory as its root.
- **An empty answer** to `compile` runs the root's last command, which the prompt shows dim. One that a secret was yanked
  into is not shown there; `recompile` still runs it.
- **The general rule** takes `PATH:LINE[:COLUMN]`. A place is a warning's or a note's when its line, or for `-->` the line that
  heads it, says so, else an error's. A time, an address and a count are none.
- **A path not absolute** is looked for in the run's directory, then in each above it up to the root.
- **In the run's buffer** `n` and `p` go by every line that names a place, a warning's too. `next-error` passes over warnings,
  notes and errors whose file is not in the project.
- **The file opens in another window** than the run's when there is one, and the run's window follows.
- The last command and `M-p`'s history are in memory alone, of at most 64 roots.

## Step 2a, as built: more of what tools write

Built on 2026-12-27, from what cargo, Python 3.15.2, Node 26.5.0, Ruby 2.6.10, Go 1.27.1, Java 26.0.1, rustc 1.96.0, and
Apple's make 3.81 and cc wrote on small projects.

- **A rule goes by the line,** not by the command: `just ci` runs many tools. Node's, Ruby's, Go's and Java's places are of
  the general rule already. Python's `File "PATH", line LINE` is new.
- **TypeScript's compiler** writes `src/a.ts(3,5): error TS2322: …` where its output is no terminal, as here. That is a rule of its own, added on 2026-12-31. The
  form was read in the source of 5.9.3 and of TypeScript 7; the compiler was not run.
- **The calls that led to one failure are one error.** `next-error` goes to the call nearest the failure whose file is in the
  project, so past a library's. **Python tells the failing call last,** the others first, so there the last such call is
  taken. In the run's buffer each call opens. At most 100 calls of a failure count, but all of Python's.
- **A Rust backtrace's calls are notes,** as the panic's own line names its place. So are the calls of a goroutine that did
  not fail, and C's `In file included from x.c:1:`.
- **The directory that `make` and `ninja` say they enter** is where a path is looked for first. Apple's make says it only
  with `-w`: without, a C compiler run below names `x.c` alone.
- **A name with no directory** that is in none of the directories looked in is looked for among the project's files, as
  `project-find-file` lists them and within its limits, off the UI thread, once a look at most. A newer look stops it. Go,
  Swift, Java and that C compiler write such names.
- **Several files of one name are never guessed among.** A prompt offers them, the nearest to the root first, and the one
  picked is taken for that name in that project from then on, in memory. If a key came meanwhile, the echo area says how many
  there are instead. The prompt keeps no history, and agents see that one is open and no more.
- **`C-u RET`** on such a name in the run's buffer offers the files again, and the new one takes the place of the one picked
  before. Left with `C-g`, it changes nothing (the author, 2026-12-27).

## Step 2c, as built: `M-g n` and `M-g p`

Built on 2026-12-27.

- **The four keys work everywhere,** also where no language server follows the buffer. They run `next-error-or-diagnostic` and
  `previous-error-or-diagnostic`, which are `Person`, as a run's errors are withheld from agents. An agent goes by the
  diagnostics with `lsp-next-diagnostic` and `lsp-previous-diagnostic`, as before.
- **A run leads the keys** once it ended by an error code or a signal and named an error. One that the person stopped does
  not, nor one none of whose errors is in the project. Each project has its own; the keys never go by another project's run.
- **The diagnostics lead again** once a run passes, once the person picks a diagnostic in `M-g d`'s list, and while a command
  runs, as the errors of the run before are gone from its buffer by then.
- `` C-x ` `` goes by the last run whatever leads.

## Step 2d, as built: the list of a run's errors

Built on 2026-12-27.

- **`run-list-errors`** (`C-c c l`) lists the run's errors, one row for a failure, then its warnings, as `PATH:LINE: message`
  with the file beside, as `M-g d` does. `RET` goes there, and `next-error` goes on from it. Notes have no row, nor has what
  names no file of the project.
- **The message** is the rest of the place's line, else the line that heads it, or for a Python traceback the one that ends it.
- **A name that several files have gives a row for each.** Picking one there is not kept for the name.
- **A place belongs to its run.** Once the command runs again, a row picked, a file picked for a name, and a look that
  began before go nowhere, and the echo area says so.
- **It opens at once** and its rows come from the look's thread, at most 2,000 of them.
- **Agents are given nothing of it.** The list is the one that shows a server's places, which agents may read while it is open.
  Each kind of list says in `XrefKind::shown_as` what a reader is told, and a run's says nothing.

## Step 2b, as built: places that move

Built on 2026-12-27.

- **A run keeps the texts its line numbers mean,** of the open files of its root: each a clone of the buffer's text, which
  shares it. An edit does nothing to a place. When one is gone to or listed, the look's thread compares the text kept with
  the buffer's, by lines without the blanks around them, for at most 200 ms a file, and the place goes where its line went.
  The log of edits that `M-g d`'s rows follow is not used: it keeps 64 of them, and mending two errors by hand passes that.
- **A line that was replaced** goes as far into what replaced it, so that a line being mended is still the place. One that
  was deleted goes to the line that stands there now. The price: new lines typed directly above a line whose own words
  changed too are one part with it, and the place goes to the first of them, some lines too high.
- **When a text is kept:** as the run begins, for each file open with no unsaved edits, and as one is opened or read again
  later, unless it changed after the run named it. A file read again before the run named it takes the place of the text
  before, as the run may format files. Once the run ended, the 64 files that it named first stay, each of at most 8 MiB. All
  runs together keep at most 64 MiB, the ones started last first; past that a line is taken as written.
- **Never of a buffer that may hold secrets.** What was kept goes at once when a buffer is judged so, when it is killed, and
  when the run's own buffer is.
- **`changed since the run`** is said in the echo area, and on the row in the list before the message, when the line is only
  taken as written: a file in no such buffer was modified after oso read the line that names it, a buffer had unsaved edits
  as the run began, or the comparison took too long.
- **It counts from that line, not from the run's start,** as `just ci` may format files before it fails, and every place
  would say it. The price: a file changed between the tool's look at it and its message is not told.

## Step 2e, as built: how a run does, seen from elsewhere

Built on 2026-12-27, from pictures (the author, 2026-12-27).

- **While a run goes on,** the header of the selected window says `run 0:42`, in the green of what runs. oso wakes for it once
  a second, only then, and only while its window is in sight.
- **Once it wrote nothing for 5 minutes** the header says `run 12:42, no output for 5 min`, by the minute, until something comes
  (the author, 2027-01-01). One that hangs looked like one that works. The words are faint, from pictures (the author, 2027-01-01),
  as a build that is silent on purpose says it too. All that the command writes counts, also what oso reads and does not show, as Go's
  lines of JSON. Nothing is stopped and nothing pops up. A narrow header drops these words first, with the bar of an update.
- **Once it failed,** the header says `✗ 3 errors`, or `✗ failed` where it named none, in an error's red, until a window shows
  the run's output or a new run starts. One that ends with its output in view says nothing there, until something that oso
  shows by itself takes that window, as the log of a Flutter app's failed reload does (2027-01-01). Nor does one that passed,
  or that the person stopped. A narrow header drops the time before the position, and never the failure.
  A web page's header says the failure alone, with no time: its address is of more use (the author, 2026-12-27). The page's
  own words and its site give way for it, and only whether the page is secure outlasts it.
- **Which run:** the one that `` C-x ` `` goes by: that of the buffer's root, else the one started last.
- **The end is a notice** in the echo area, or a toast: it goes after 5 s in sight, or at the next key (ADR 0301). A notice says
  of no failure (ADR 0301); this one is the exception, as the header keeps the failure in view. A run
  that could not start or be read has nothing in a header, so its line stays until the next key.
- **Agents are told neither** by `state` or `screen`. A picture that an agent takes of oso's window may show what
  the header shows: a time or a count, with no output and no file name.

## Step 3a, as built: unsaved files

Built on 2026-12-27.

- **Before `compile` and `recompile` start,** oso looks for files of the root with unsaved edits. `Save src/a.rs before the
  run?`, or `Save 3 unsaved files before the run?`, takes `y`, which saves them all and then runs, `n`, which runs with what is
  on disk, and `C-g`, which runs nothing (the author, 2026-12-27). So `n` runs a command, with keys of the question's own
  (ADR 0072).
- **The files are those of the root's project.** A worktree or a submodule under it is a project of its own, so its files are
  not asked about. For a directory in no project they are those under it.
- **The saves are `C-x s`'s:** nothing is formatted, and none goes over a file that changed on disk. If one fails, nothing runs,
  and the echo area names the file. Those saved stay saved.
- **A save that goes on already,** as after `C-x C-s`, is waited for with no question.
- **A run that goes on for the root** is stopped only once the files are settled, so `C-g` at the question leaves it alone.
  `kill-compilation` lets go of a command that waits.

## Step 3b, as built: the commands that ran before

Built on 2026-12-27.

- **`compile`'s prompt lists the root's earlier commands,** the newest first, each once: at most 20 of a root, of at most 64
  roots, in memory alone. `M-p` still walks the commands of every root.
- **What is typed is the answer,** also while rows match it. A row runs only when nothing is typed, or once it is moved to.
- **An empty answer still runs the last command,** which is the first row. When the last one cannot be a row, the prompt has no
  rows and is as before, so that an empty answer never runs an older one in its place.
- **No row** is a command that a secret was yanked into, one of several lines, or one over 1 KiB. While a buffer that may hold
  secrets shows, the prompt has no rows, as no history is read then.

## Step 3c, as built: commands from the project's files

Built on 2026-12-28.

- **In a trusted project `compile`'s prompt also lists what the files offer,** below the commands that ran before: the recipes
  of a justfile that need no argument, a makefile's targets, `package.json`'s scripts, and the build and tests that a
  `Cargo.toml`, `go.mod`, `Package.swift`, `stack.yaml`, `cabal.project` or `.cabal` file means. Each row names its file. At most 200 rows, in the file's order, but
  `package.json`'s scripts by name.
- **In a project that is not trusted** the prompt says `M-x trust-project lists more` as it opens, until the next key. It reads no file to know
  whether there is more (2027-01-01).
- **The files** are those at the root, and before them those in the nearest directory above the buffer's file that offers
  something. They are read on a thread as the prompt opens. The rows come when they are read, and what was typed or moved to
  stays.
- **A row is just what runs:** one of `just`, `make`, `npm`, `pnpm`, `yarn`, `bun`, `cargo`, `go`, `swift`, `cabal` and `stack`, the one on
  `PATH` and never the project's, and its words, with no shell. Of a file below the root the row says `cd web && npm run test`,
  and the program runs in `web`.
- **With no earlier command no row is selected,** so an empty answer runs nothing that the person did not move to.
- **Only a row that is picked runs as a row.** The text of the answer is the person's own command, which their shell runs, also
  when it reads as a row: typed, brought by `M-p` or `TAB`, or edited, as with `C-u recompile`.
- **A command that ran before comes back as what it was.** `cd web && npm run test`, picked again below or run by `recompile`,
  starts `npm` in `web` with no shell, from whatever buffer. Typed or edited, a shell reads its `cd` and `&&`. With `C-u` a row
  runs in the buffer's directory, and one with a `cd` in that directory below it.
- **The file read is the one that its tool takes:** `make` takes the first of `GNUmakefile`, `makefile` and `Makefile` that is
  there, even one that it cannot read, and `just` refuses two in one directory. oso then lists nothing (seen with GNU Make 3.81
  and just 1.52.0).
- **The trust is looked at** as the files are read, as the rows come, as the command starts, and on the run's thread just before
  the program starts. `recompile` of a row asks it again. Taking the trust back stops a row's run, not a typed command's.
- **Left out,** as the rules are not sure of them: a target within a makefile's condition, all of a makefile that sets
  `.RECIPEPREFIX`, what an included file has, and names of other characters than letters, digits and `_ - . : / @`.

## Step 4a, as built: the tests in a file

Built on 2026-12-28. Nothing shows it yet.

- **What says that a function is a test is a mark beside the definitions,** found by the same query on the worker, as a Kotlin preview is
  ([ADR 0360](0360-previews-beside-the-code.md)): in Rust the attribute, which goes with the next function in its module, and in
  Go the function. `imenu`, the motions and an agent's outline see nothing new.
- **Rust:** a function with the attribute `test`, or one that ends in `::test`. It has the modules around it in its file. Its
  file's own module is not known here. One in a function or an `impl` is none, as the test harness runs none there.
- **Go:** `TestX` and `FuzzX` with their one parameter, and `ExampleX` with none, by the rule of Go's `testing` package.
- **Under a `cfg`** it is a test, on or off: whether it is built is the tool's to know. One that a macro makes is not seen.
- **Of a file** at most 10,000 are given. A name over 255 bytes, or in more than 32 modules, is left out, not cut.

## Step 4b, as built: the command that runs them

Built on 2026-12-28, from what cargo 1.96.0 and Go 1.27.1 did on small projects. Nothing runs it yet.

- **In Rust the file's path tells the program and the module,** in the directory of the nearest `Cargo.toml`: `--lib`,
  `--bins`, `--bin NAME`, `--test NAME`, `--example NAME` or `--bench NAME`. A module's file below `src/` may belong to
  `lib.rs` or `main.rs`, so it runs in both where both are there.
- **At point:** `cargo test --lib -- a::tests::adds --exact`. **A file:** `cargo test --lib -- a::`, which may also run tests
  whose path has those words elsewhere, as `ba::x`. A list of exact names would leave out the tests that a macro makes. What
  ran is to be named at the end, by step 4d.
- **Go:** `go test -json -run ^TestAdd$ ./sub` in the directory of the nearest `go.mod`. A file's tests are named one by one, and
  over 200 of them run the whole package.
- **What `run-test-all` runs is left to step 4d.**
- **Where the path does not tell, there is no command and a reason:** `tests/common/mod.rs`, which several programs may take
  in, a file outside these directories, and a name that the language does not allow. A `#[path]` is not seen, so its tests match
  nothing.
- **Every name is a word of its own,** after `--`, `--test`, `-run` or the like, so none is ever an option.

## Step 4c, as built: what the tests did

Built on 2026-12-28, from what cargo 1.96.0 and Go 1.27.1 wrote on small projects. Nothing reads a run yet.

- **From each run** come the counts of passed, failed and ignored, the first 1,000 failures, and the name of the test if one alone
  ran. A failure has its program or package, its name, at most 4 KiB of its words, and its place.
- **cargo's text is read,** as the stable test harness has no JSON: the `test result:` lines give the counts, and the blocks
  `---- NAME stdout ----` the failures. A test that gave an `Err` has words and no place.
- **Go's JSON is read a line at a time,** and only the text in it is to be shown. Its control characters are escaped in the
  JSON, so that text is cleaned again after it is read.
- **In Go a test with tests in it is counted by those,** unless it failed and none of them did. A package that failed with no test
  that did, as one that calls `os.Exit`, is a failure by its own name.
- **A test can write lines that look like a result.** So how the program ended comes first: step 4d never shows a run that
  failed as passed.

## Step 4d, as built: running them

Built on 2026-12-28.

- **`run-test-at-point`, `run-test-file` and `run-test-all`** are on `t`, `f` and `a` of the menu *Run*. All are `Person`, and run
  only in a trusted project, by step 3c's rules for a row: a program and its words, no shell, the trust looked at just before.
- **The first time for each project and tool** `compile`'s prompt shows the command, alone and selected: `RET` runs it, and what is
  typed in its place is the person's own command. That is kept until oso ends. With `C-u` it always shows. A command that has no room
  beside what is said of it, such as `may get packages`, shows whole on several lines with that below it (the author, 2026-12-31). Where the
  list's twelve rows, or those of a low window, are too few for that, the command is cut first, with `…`.
- **With the cursor in no test** the one above it runs. With none above, the project's last test command runs again.
- **All, in Rust,** is `cargo test --workspace --no-fail-fast`, in Go `go test -json ./...`, from any file: the nearest `Cargo.toml` or
  `go.mod` above it says which.
- **An ignored test does not run,** at the cursor too.
- **The end says what ran:** `a::tests::adds passed` for one alone, else `2 failed, 14 passed, 1 ignored`, or `No test ran: 1 ignored`. How the
  program ended comes first. Where it failed and no failure was read, as when it does not build, the end is said as any command's,
  with its errors. A Go package that was not built is said so.
- **A test program that ended early is no pass:** `1 program ended early, 14 passed`, and the header says `✗ failed`, also where the
  tool ends with 0, as cargo does after `exit(0)` in a test. Of cargo's text it is a `running 2 tests` with no `test result:` before
  the next program or the end. A harness of the project's own that writes no such line is not judged, and a test can write one itself.
- **Go's output shows as text, not as JSON,** and a file that it names without a directory is looked for in the package's own first.
- **The window** opens at the start, as a typed command's. Opening it at the first failure comes with the view of the failures.

## Step 4e, as built: the tests that failed

Built on 2026-12-28, from pictures (the author, 2026-12-28).

- **`*tests: NAME*` takes the output's place** in its window as a run of tests ends, with the command, how the tests did and how long
  they took, then each that failed: its name, its place and why, 8 lines at most (the author, 2026-12-28). It is a buffer beside
  `*run: NAME*`, withheld from agents too. A window in which the person moved in the output keeps it. Where oso moved it, as it
  went to an error while the tests ran, the list comes all the same, at that error's test (the author, 2026-12-31).
- **A failure opens it** if neither is in view and the person is in the run's project; else the header says `✗ 2 failed`, until
  one of them is looked at. **Tests that all passed** open no window, and one that is open stays, and says so (the author,
  2026-12-28). Where no result was told, as when the tests did not build, the output stays.
- **Going to another test moves the code window** to its place, and the view stays selected (the author, 2026-12-28): with `n`, `p`
  or any other move, but not by going to the view. It opens only a regular file under the root, and none where several have the name.
  `q` puts the code back where it was, unless the person went to that window since. `M-,` after `RET` goes there too.
- **`o`** (`run-toggle-output`) shows the whole output at that test, and `o` again the tests. `C-c c v` shows the tests, if there are any.
- **A program that ended early** is among them, with how it ended if cargo says so, and how many of its tests told a result:
  `tests/whole.rs  ended early`, `signal: 6, SIGABRT: process abort signal`, `2 tests were to run, 0 told a result`. A `src/lib.rs` or
  `src/main.rs` is named with its crate, by the program's name, as a workspace has several.
- **Its limits:** 1,000 failures. A test that gives an `Err` tells no place, so it has its program's name in place of one.

## Step 5a, as built: the tests in files of Python, Ruby, JavaScript and TypeScript

Built on 2026-12-28. Nothing runs them yet.

- **Marks beside the definitions,** as Rust's and Go's: `imenu`, the motions and an agent's outline see nothing new.
- **Python:** a function whose name starts with `test`, with the classes around it, from its decorators on. **Ruby:** a method
  whose name starts with `test_`. One in another function is none.
- **A call can be a test by itself,** with the calls around it that hold tests: `it`, `test`, `specify` and `example` with a block in
  Ruby, in `describe` or `context`; `it` and `test`, also with `.only`, `.skip` and the like, in `describe` or `suite` in JavaScript and TypeScript.
- **A name is what its literal says,** or a Ruby constant's. One that is made as the test runs, as `"each #{n}"` or those of `it.each`,
  is known to be there without a name: were it left out, the test above it would run in its place.
- **Not seen:** a name in a variable with a function in another, tests that a method of the project's own makes, and those in a `.vue` file.

## Step 5b, as built: Python's tests

Built on 2026-12-28. The author, 2026-12-28: a run may use `.venv/bin/python` of a trusted project, and a worktree without one its main
repository's. `security.md` says what is checked of it, and what that does not stop.

- **`pytest` where the environment has it,** as a file in its `site-packages` tells, else `unittest -v`. Nothing is run to find out.
  Where a `pytest.ini`, a `conftest.py` or `[tool.pytest` in `pyproject.toml` names it and it is missing, oso says so: `unittest` would find other tests.
- **The directory** is the nearest with a file that begins a Python project, such as `pyproject.toml`, else the root.
- **Which Python** is found as the command is made, and again right before each start. If it is another one then, nothing runs.
- **A failure's place** is the line in the test itself, not in a helper that it called. `next-error` still goes to the call that failed.
- **Ended early:** a run that began and told no counts, as after `os._exit(0)`, though it ended with 0.
- **A test without a known name** (step 5a) runs nothing at the cursor, in any language. oso says so, once it runs that language's tests.

## Step 5c, as built: Ruby's tests

Built on 2026-12-28. `rspec`, `ruby` and `rake` from `PATH`, by `bundle exec` where a `Gemfile.lock` is beside.

- **rspec** runs a `_spec.rb` file, unless its `Gemfile.lock` has no `rspec-core`. An example is picked by its line, `spec/a_spec.rb:5`.
- **minitest and test-unit:** `ruby -Ilib -Itest FILE`, and for a method `-n ATest#test_a`, as another class of the file may have one of that
  name. `it "adds"` and `test "adds"` are picked by a pattern of the whole name; one of the same name in another `describe` of the file runs too.
- **All of them:** `rspec`, or `rake test`. With no `Rakefile`, oso says so.
- **Ended early:** minitest's run that began and told no counts. rspec writes nothing at all where an example calls `exit!(0)`: `No test ran`.
- **The cursor before the first letter of a test's own line** is on that test, in every language; it was on the one above.
- **Not run:** `bin/rails test`, and a class whose tests stand in no file of tests.

## Step 5d, as built: Node's own runner

Built on 2026-12-28, for `.js`, `.cjs`, `.mjs`, `.ts`, `.cts` and `.mts` files. `node` from `PATH`, where the nearest `package.json` is.

- **The command:** `node --test --test-reporter=spec "--test-name-pattern=^outer adds$" a.test.js`; the file without the pattern, and all of
  them without the file.
- **The `test` script tells the runner.** It must be `node --test`, with files after it at most. With more in it, or with a `pretest`
  beside it, oso does not know it and names `C-c c c`.
- **Where the script names files,** one test and one file run. All of them do not, as oso would run others than the script does.
- **A path is escaped or runs nothing,** and so does a test's name (`docs/dev/security.md`). A path's `\` is a separator on Windows, and
  a sign that runs nothing elsewhere.
- **No test ran:** Node tells a file with no test that ran as a test that passed. oso counts it as none. A test that calls
  `process.exit(0)` looks the same.
- **A failure's place** is said from the run's directory, and gone to by the whole path that Node's call has. The reader of places takes such
  a call whole, whatever signs its path holds, also as a `file:` address. An address with a host is no place, and nor is Node's own code.
- **Limits:** a test whose own name is the whole name asked for runs too. A test made inside another by `t.test` cannot be picked: the
  one around it runs.
- **A hostile test can write what the runner writes.** What it wrote before the runner's last counts is dropped. A test's failure can still
  hold false words and a false place, and a program that goes on writing after the counts can add rows or change the counts. How `node`
  ended comes first: a run that failed is never shown as passed.

## Step 5e, as built: vitest and jest

Built on 2026-12-29, for the files of step 5d and `.jsx` and `.tsx`. The author, 2026-12-28: a run may use `node_modules/.bin/vitest` and
`node_modules/.bin/jest` of a trusted project. `security.md` says what is checked of them, and what that does not stop.

- **The `test` script tells which:** `vitest`, `vitest run`, `vitest --run` or `jest`, and nothing more. oso adds `run`, as vitest would watch.
- **The program** is the nearest from the `package.json` up to the root, as a script of the package would find it. With none, oso says so.
- **vitest:** `vitest run --reporter=default a.test.js -t "^outer(?: >)? adds$"`; vitest 5 joins the names with ` > `, an older one with a blank.
  **It takes a file by a part of its path,** so `sub/a.test.js` runs with `a.test.js`. The end then says `3 files ran`.
- **jest:** `jest --runTestsByPath a.test.js -t "^outer adds$"`. It does not tell `Adds` from `adds`, so both run.
- **A failure's place** is the first call in the test's own file. jest writes a path wrong after a directory such as `(g)`, and oso mends it.
  A file that was not loaded has no place, as the calls told are in the tool itself.
- **Ended early:** jest, where a test calls `process.exit(0)`. vitest tells that as a failure.
- **The one test asked for is named at the end,** as `sums adds passed`, also for pytest, Ruby and Node, which do not tell its name.

## Step 6a, as built: the tests in a Dart file

Built on 2026-12-29. Nothing runs them yet, and in a Dart file the keys for tests do what they did.

- **Marks beside the definitions,** as for JavaScript: a call of `test` or `testWidgets`, with the calls of `group` around it.
- **A name is what its literal says,** also a raw one, one in three quotes on one line, and several side by side.
- **One that oso does not read has no name,** and is known to be there: with `$name` or `${…}` in it, with an escape such as `\n`, over
  lines in three quotes, or no literal at all.
- **Not seen:** a computed name with a function named elsewhere, a call through an import's prefix, as `t.test`, and tests that another function makes.

## Step 6b, as built: the tests of a plain Dart package

Built on 2026-12-29 from the tool's source, and tried the same day with Dart 3.13.2 and `test` 1.31.1, in a sandbox with no network, on
a copy of the SDK. The author, 2026-12-29: the
test at the cursor runs by its whole name; files in `integration_test/` run nothing; and the tool gets packages itself, which the first
prompt says. The first two are not what ADR 0343 planned.

- **The program** is the SDK's own `dart`, found as Dart's server is, and looked for again right before the start. If it is at another
  path by then, nothing runs. The prompt shows its path, and beside it `pubspec.yaml, may get packages`.
- **The command** runs in the nearest directory with a `pubspec.yaml`: `dart test --reporter=json '--name=^outer adds$' test/a_test.dart`.
  Two tests of one whole name both run.
- **A Flutter package** is one whose `pubspec.yaml` has `sdk: flutter` for a dependency, read by lines. Its tests came
  with step 6c. For a file in `integration_test/` of any package oso runs nothing, and names `C-c c c`.
- **A path** has a command only if it holds letters, digits, blanks and `_ - . ~ + @ , = ( )`: the tool reads it as an address.
- **The output shown** is the text in the events, with a line `error in NAME` before each error, which oso adds.
- **How a test ended counts,** not that an error was told: one tried again may pass. An error after a test had passed makes it a failed one.
- **A run passed only if** the tool said so in its last event and ended with 0. Without that event it is `ended early`. Code 79 is `No test ran`.
- **A failure's place** is the first call in the test's own file, else where the test begins, which oso adds as a line `(the test)`.
- **What the trial showed** is as the source said, but for one thing: Dart widens the first blank in a line of a trace to set the calls
  below each other, also one in a file's name, and tells no line for a test of such a file. So a failure in `a b_test.dart` went nowhere.
  oso puts the name right, only where it is the test's own file. `[ ] { } & ; ! : *` in a path work, and oso still refuses them.
- **Not done:** a call in `package:NAME/…` is no place to go to, and nothing runs on Windows.

## Step 6c, as built: the tests of a Flutter package

Built on 2026-12-29 from the tool's source, then tried the same day with a copy of Flutter 3.47.2, in a sandbox with no network.

- **The program** is `bin/flutter` of the same SDK, found and looked for again as Dart's. It is a script: after an upgrade of the SDK it
  first builds its own tool, over the network, as it does for `flutter run`.
- **The command** is `flutter --suppress-analytics --no-version-check test --machine '--name=^outer adds(?: \(variant: .*\))?$' FILE`: a
  widget test that runs in variants has the variant after its name, so all of them run.
- **Its variables** are Dart's, `FLUTTER_STORAGE_BASE_URL`, and those that `[flutter] env` names. Those that `flutter run` gets for Android,
  Java, Ruby and Xcode are not given: these tests build no app.
- **The output** is read as Dart's. The line in which Flutter tells of the program that runs the tests is not shown.
- **A failed widget test** has an error with no words and no place of its own: Flutter printed both before it. They are its words, and the
  first call in the test's own file there is its place. What a test prints itself is no place.
- **The trial** agreed with the source but for one thing: before the first error of a file that does not compile, Flutter puts words of its
  own on the same line. oso sets them on a line apart, so the first error is gone to and not the second.
- **Asked to end, `flutter` ends with 0,** with a last event that says the run did not go well (`"success":false`). Its programs had all
  ended 5 s later.
- **That event of `dart test` and `flutter test` alone counts so:** with it a run failed, whatever its code. It never makes a failed run a
  passed one: a run passed only if the program ended with 0 too, and no failure was read.
- **What rests on the source alone:** what it gets over the network, and that it builds its own tool after an upgrade.

## Step 7a, as built: the tests in a Swift file

Built on 2026-12-29.

- **A test is** a function that `@Test` is on, or XCTest's: a method with no parameters whose name starts with `test`, in a class that
  is of another or in an extension. Whether that other is `XCTestCase` is not known from one file.
- **An extension holds tests,** unlike a Rust `impl`: they have the name of the type that it extends.

## Step 7b, as built: the tests of a Swift package

Built on 2026-12-29 from a trial of Swift 6.4.4 on a Mac, in a sandbox with no network, and from SwiftPM's source.

- **The command** is `swift test` in the directory of the nearest `Package.swift`. At the cursor it has
  `--filter '^PTests\.NewTests/adds(\(|$)'`: XCTest's name ends there, and Swift Testing's goes on with `(`. **A file** runs its types whole.
- **The target** is the directory below `Tests/`. The manifest is not read, so a test of a target with a path of its own is not found, and
  the end says `No test ran`.
- **The output** is that of both libraries, one after the other. Each tells its own counts, and oso adds them up. Swift Testing names a
  file with no directory, which is then looked for as Go's is.
- **A crash** is told with the module and the file. That is looked for below `Tests/`, or below `Sources/` where the module's name does not end in
  `Tests`. A file deeper in its target is not found so.
- **A stop** sends `SIGINT` in place of `SIGTERM`, and waits 30 s: `swift test` runs the tests in a process group of their own, and ends
  them only then. A second stop, or the end of oso, may leave a test that hangs, and so may a stop of a `swift test` that the person
  typed or that a recipe runs.
- **Not tried:** the pattern above as a whole, though each part follows from what was tried; the form of a compile error with swift's default
  way to build, as the sandbox let only the older one through; Linux, whose form was read in the library's source; and a `swift` that
  another program starts, as a version manager's does.

## Step 7c, as built: Haskell's tests

Built on 2026-12-30 from a trial of cabal-install 3.16.1.0, Stack 3.11.1, hspec 2.11, tasty 1.5 and HUnit 1.6 with GHC 9.12.4 on a Mac, in a
sandbox with no network.

- **A test is** a call of hspec's (`it`, `specify`, `prop` and their `x` and `f` forms) or tasty's (`testCase`, `testProperty` and others) with its name
  first; `describe`, `context` and `testGroup` hold some. A name is read if its literal has no escape but `\"` and `\\`.
- **The command** runs where the nearest `stack.yaml` or `cabal.project` is, else where the nearest `.cabal` file is. With both files, Stack
  runs (the author, 2026-12-29).
- **A file runs its whole test suite,** as neither tool takes a file. The suite is the one whose `hs-source-dirs` holds the file and, where several do, whose
  `main-is` or `other-modules` names it. If that does not leave one, oso says so and runs nothing.
- **At the cursor** hspec gets `--match "/add/adds two/"`, and tasty `-p '$NF == "adds two" && $(NF-1) == "add"'`. Both find it below any
  other group, as the module's own is not in the file, so a test with the same names below another group runs too. A suite of HUnit alone, or of
  hspec and tasty both, has no such words: oso says so. Cabal fills in names such as `$os` in what it hands on, so a name with a `$` before a letter
  runs nothing at the cursor.
- **All** has `--keep-going`, as both tools stop at the first suite that fails.
- **The output** tells the library by its form, and the counts of several suites are added up. A suite that tells no counts is one test, passed or failed. One
  that told a test and no counts ended early, also with 0.
- **Paths are from the package's directory,** which no line tells. The name of the package is told, and its directory is looked up in the
  `packages` of `cabal.project` or `stack.yaml`. Only `DIR`, `DIR/*` and a `.cabal` file's own path are read there.
- **A `package.yaml` is not read.** Stack makes the `.cabal` file from it as it builds. Until that is there, the test at the cursor and a file's
  tests run nothing, and oso says that no `.cabal` file tells the suite. All tests run, and a failure's path is taken from the project's
  directory, which is wrong for a package below it until the next run.
- **Not tried:** hspec's own finder of files (`hspec-discover`), Stack with the libraries themselves, whose last line a program of our own wrote,
  what either tool gets over the network, Linux and Windows.

## Step 7c, second part, as built: the tests in a Java or Kotlin file

Built on 2026-12-30.

- **A test is** a method or function in a class that has `@Test`, `@ParameterizedTest`, `@RepeatedTest`, `@TestFactory` or
  `@TestTemplate`, by its short name or its whole one. JUnit's, TestNG's and `kotlin.test`'s are so called. An annotation of the project's own that stands
  for one of these is not known from the file.
- **Not one:** a method of an interface, which runs as those of the classes that take it in, and a Kotlin function in no class, which JUnit
  does not run.
- **Its name** in Kotlin is what stands between the backquotes.
- **`[run]` uses them too:** `{test}` is `SumsTest$Inner.adds`, with no package. In Swift it is now
  `Sums/adds`, as in `swift test`.

## Step 7d, as built: the tests of a Gradle project

Built on 2026-12-30 from trials of Gradle 9.9.4 with JUnit 5 and Kotlin 2.5.0 on a Mac, in a sandbox with no network.

- **The program** is the project's own `gradlew`, the nearest above the file, else `gradle` from `PATH` (the author, 2026-12-29). `gradlew`
  passes the check that `.venv/bin/python` passes, and one that does not is a reason: no `gradle` runs in its place. The first prompt says that it
  may download the Gradle that `gradle-wrapper.properties` names.
- **The command** is `test --rerun --tests p.OneTest.adds`, in the directory of the part that the file is in: from the top, Gradle ends at the first
  part without that test. A file runs by its classes, and all of the tests by `test --rerun --continue` where the nearest settings file is.
  `--rerun` is Gradle 7.6's; without it a test that passed does not run again.
- **The package** is the one that the file declares on disk, as Kotlin may leave a part of it out of the path.
- **Only files in `src/test/`:** which task runs others is in the build's code alone.
- **oso's own script** (the author, 2026-12-29), handed over by `--init-script`, has Gradle write each test's end, the whole reason of a failure, and
  the counts of each part. Without it Gradle tells no reason and not how many passed. It is `runs/oso.gradle` in oso's state directory, is looked at
  before each run, and stays there. What writes such a file for opencode ([ADR 0341](0341-agent-drivers-per-session.md)) writes this one too, so it is
  a module of its own now, `own_file`, below `sessions` and `app` in `guardrails/layers.txt`.
- **Gradle's background process** ends after 10 idle minutes (the author, 2026-12-29) if this run started it. One that is there already is used as it is.
- **The end alone is not enough:** a test that calls `System.exit(0)` is `SKIPPED`, as one that is switched off, and Gradle ends with 0. But
  Gradle calls a class and a test program so only if they never told their end (the sources of 6.9, 7.6 and 9.9). oso's script says it, and the run is
  no good one: `1 program ended early, 5 passed, 1 ignored`, where the ignored one is the test that did not finish. If Gradle was told of
  a failed test in that program before, it calls the program failed (by its source): the run is said as failed, and not that it ended early.
- **A failure told just before such an end may be missing** from Gradle's words, as seen once with 9.9.4: a test failed, the next one ended the
  program, and Gradle said `SKIPPED` of the first and `BUILD SUCCESSFUL`. That the program ended early is then the only sign.
- **A failure's place** is the first call in the test's own class. Java names the file alone, so oso looks for it in the directory of the class's
  package, `p/OneTest.java`, in every run's output. Kotlin's files count with less of that directory too.
- **Errors that Gradle says again** below `* What went wrong:` are notes, so that each counts once.
- **Not tried:** TestNG, a Gradle older than 9.9.4, and Kotlin's compiler in a background process of its own.
- **Not done:** Android's and Kotlin Multiplatform's test tasks, which have other names; Windows, where `gradlew` is another file.

## Step 7e, as built: the tests of a Maven project

Built on 2026-12-30 from a trial of Maven 3.10.3, its test plugin 3.7.0 and JUnit 5 on a Mac, in a sandbox with no network.

- **The program** is the project's own `mvnw`, the nearest above the file, else `mvn` from `PATH` (the author, 2026-12-29), by the rules for
  `gradlew`. Where a directory has a build of both tools, Gradle's runs; else the nearest one does.
- **The command** is `-B test -Dtest=p.OneTest#adds`, from the top of the build. For a file in a part of it, `-pl a -am` builds that part and those
  it needs: from the part's own directory Maven takes the others as they were installed last. The top is found by the parts that each
  `pom.xml` names. A file runs by its classes, and all of the tests by `-B test --fail-at-end`.
- **A test's name** may have plain blanks within it, as Kotlin's do (tried). With another sign than those, letters, digits, `_` and `$` it runs
  nothing at the cursor, as `#`, `,`, `+` and `*` have a meaning for Maven.
- **The end alone is not enough:** with no such test in a class that is there, Maven ends with 0. oso says `No test ran`.
- **A test's program that ends early** is told by its class, as cargo's is.
- **Places:** Maven's errors are `/w/BadTest.java:[4,31]`, and of Kotlin's compiler `file:///w/BadTest.kt:5:14`; every run's output is now read
  for both. What it says again as it ends is a note.
- **`mvnw` and `mvn` are shell scripts.** oso hands them each word as one argument, and they pass it on whole (tried with `mvn` of 3.10.3
  and `mvnw` of 3.3.4 and 3.4.0; by the source of `mvn` of 3.6.3 and 3.9.9).
- **`--fail-at-end`** goes on after a part that failed, where Maven would end there. It leaves out a part that needs one that failed (tried). `-am` with a test's name needs
  `-Dsurefire.failIfNoSpecifiedTests=false`: without it the run fails in the first part that has no such test (tried).
- **Not tried:** an `mvnw` that downloads its Maven from the network, TestNG, Maven 4, and Kotlin's compiler in a background process of its own.
- **Not done:** the tests of Maven's plugin for whole systems, in classes such as `OrderIT`, run only if asked for by their file or name; Windows.

## Step 8a, as built: the person's own commands

Built on 2026-12-29. What `oso-restart` hands over is a step of its own.

- **`[run.tests.LANGUAGE]`** has `at-point`, `file` and `all`, each a program and its words. One takes the place of oso's own command; what
  is not named stays oso's. The language is any mode of oso's but Fundamental, so one that oso knows no tool for gets a command too.
- **`[run.projects."ROOT"]`** has the same for one project, and goes before the language's. A worktree has those of its main repository, if
  the person trusts that and it records the worktree back. Its `compile` is a command as the person types it: a row of `compile`'s
  prompt, first or below what ran before, and their shell runs it. An empty answer takes it only where nothing ran before.
- **`{file}` is the path from the root, `{test}` the test's name** with the modules, classes or calls around it in the file. They are read
  once, with the file, and what is put in is never read again. A command with another `{name}` is told and left out. So is an `at-point`
  with no `{test}` or a `file` with no `{file}`, which would run other tests than those asked for.
- **No option by accident:** a path that begins with `-`, `@` or `+` gets `./` before it. A test's name that begins so at the start of a word
  runs nothing.
- **It runs at the root,** with no shell and only in a trusted project, and shows the first time. It shows again once it is written
  differently in `config.toml`.
- **The program is a name on `PATH` or an absolute path,** never one in the project (the author, 2026-12-29). `./gradlew` comes with Gradle.
- **`reads = "pytest"`** says which tool writes the output: `cargo`, `unittest`, `pytest`, `rspec` or `minitest`. Without it oso
  finds the places of errors and says how the program ended, but counts no tests. It never guesses by the program's name (the author,
  2026-12-29). Go, Node, vitest, jest and Dart are asked for a form of their own, so they have no name here yet.
- **`[run] env`** names more variables that every run gets, also one that the person typed (the author, 2026-12-29).

## Step 8c, as built: what `oso-restart` hands over

Built on 2026-12-30.

- **It goes:** the last 20 commands of each of the last 64 projects, the last command and where it ran, the last test, and which test
  commands the person has seen. So `recompile` works after a restart and no test command shows again (the author, 2026-12-29). This
  amends "that is kept until oso ends" of step 4 and "in memory alone" of steps 1 and 3b: it is still in memory alone.
- **Debugging a test of cargo's** is agreed to together with running them (ADR 0371, step 3), so its line does not show again either. The test
  debugged last does not go: with no test at the cursor or above it, the debugger says that there is none.
- **It stays behind:** what a run wrote, its errors, the results of tests, and the file picked for a name with no directory. A run that
  goes on ends with the restart, which names it first.
- **How a command runs goes with it.** A command that a project's file offers, or one for tests, is a program and its words, and
  goes as such (`carry/runs.rs`). One that does not read whole, has a key that the new oso does not know, or names a program that oso itself
  would not make, is dropped with its text. A new kind of program is added on both sides (`program/carried.rs`,
  `offered/carried.rs`): each row checks that its program is listed there, so the tests of a new tool fail until it is.
- **If the last command does not go,** as one with a secret, `recompile` asks for one. It never runs the one before in its place.
- **No version bump** (ADR 0133, "Versions"): an older oso ignores the field, and each test command shows again.
- **It never refuses the restart.** The field takes at most 128 KiB; the projects that ran something longest ago are left out first.
- **Not over `oso dev`'s handoff:** only the instance that started the new one hands these over.

## Step 9a, as built: the tests of a CMake project

Built on 2026-12-30 from a trial of CMake with its makefiles on a Mac, in a sandbox with no network.

- **The command** is `cmake --build build`, then `ctest --test-dir build --output-on-failure` only if the build ended with 0, as one run
  (the author, 2026-12-29). `ctest` alone runs what was built last, and passes on code that no longer compiles (tried).
- **It is the first run of two programs.** Both show in the prompt, their output is one, and the project's trust is looked at before each.
- **Where:** beside the nearest `build/CMakeCache.txt`. oso reads there which directory the build is for, and runs nothing for another's: a
  build copied into a worktree still names the other tree as its source. oso never sets a project up.
- **All of the tests alone,** by `C-c c a`: a test's name is only in CMake's files.
- **A failure's place** is the first that the test's program wrote. macOS's `assert` says `file x.c, line 3.`, which every run's output is
  now read for.
- **No test found** ends with 0 in `ctest`; oso says `No test ran`.
- **Not tried:** a test that is skipped, disabled or out of time, whose words are from CMake's source; Ninja; Linux; and what a build fetches.
- **Not done:** one of several configurations. A build in another directory than `build/` came later, below. `--test-dir` needs CMake 3.20: an
  older `ctest` finds no test.

### Builds in other directories

Built on 2026-12-31. A trial of CMake with its makefiles on a Mac, in a sandbox with no network, then changed it in one place: a cache
that does not say where it was set up is refused.

- **A build is a directory with a `CMakeCache.txt`,** whatever its name: directly in the project's directory, in its `build/` or in its
  `out/build/`. No deeper, as a build holds builds of its own for what it fetched. The nearest directory above the file with any build
  decides, also if oso would run none of them: the tests of a project around it would say nothing of this one.
- **With several, the person picks one** (the author, 2026-12-30). The first prompt lists them. The selected one shows its whole command and its kind,
  as `Debug`, or `no kind`; of the others the kind shows where there is room (the author, 2026-12-31). `build/` comes first, then the
  one set up last. A good `build/` does not run by itself where others are beside it.
- **The pick holds until oso ends,** also when another build is set up later, and `oso-restart` hands it over. `C-u C-c c a` lists them again, with the
  picked one first. If the picked one is gone, oso asks again. Where there was only one, nobody chose, so oso asks once there is a second.
- **A command shows until it was taken for that very build.** To have run `build/` once says nothing of `out/`.
- **Left out:** a build set up for a directory outside the project or, by its cache, in another place, as a copy and a renamed one are;
  one of several configurations; and a name with other signs than letters, digits and `_ - . : / @`. If only such are there, oso says why.
- **Why a copy is left out:** CMake says `CMake Error` for it, as binaries may be "created in the wrong place", but builds all the same
  and ends with 0, and its tests pass. A renamed build fails (both tried). Every cache of the trial says its place, as the path that CMake was
  given, so with the links in it; oso compares the real paths.
- **Limits:** 10,000 names in each place, 64 caches, 1 MiB of each. Past the first two the list says `more builds are not listed`.
- **The kind is a file's text:** it shows only if it is up to 20 letters or digits.
- **No version bump:** a row for `build/` is handed over as before. One for another build has a key that an older oso does not know, so that one
  drops the command and never tests `build/` in its place.
- **Not tried:** which tree's code a copied build compiles; Ninja; Linux; and a build that fetches what it needs.

## Step 9b, as built: the tests of an Xcode project

Built on 2026-12-31 from two trials of Xcode 27.3 on a Mac, with a small project of bundles of tests and no app, in a sandbox with no network.

- **The person writes the whole command** in `[run.projects."ROOT"]` or `[run.tests.swift]`, with the scheme and the device, and
  `reads = "xcodebuild"` says whose output it is (the author, 2026-12-31). oso reads neither the project nor its schemes. It starts no `xcodebuild` by itself.
- **With no command nothing runs,** and the echo area says where it goes. That holds where the nearest `.xcodeproj` or `.xcworkspace` is, up to the root, and no
  package of Swift's or of another tool's comes first.
- **`{test}` is `Sums/testAdds`,** and for the newer library `Sums/adds()`: without the brackets `xcodebuild` runs no test, and ends with 0 (tried). oso knows that library
  by `@Test`, which is now a part of its test: with the cursor on it the test above ran.
- **A test with arguments runs nothing by itself,** and oso says why. How Xcode names one, such as `each(_:)`, was not tried, and a name that is wrong would run no
  test and end well. The same holds for a name in backquotes.
- **The lines are those of `swift test`** (step 7), so the same reader has them. **`xcodebuild` ends with 65** for a failed test, a crash, code that does not compile and a scheme
  that is not there, so the lines say which it was.
- **A crash is a failure,** though `xcodebuild` then starts the other tests again and its last counts have none.
- **`No test ran`** is said where it ends with 0 and ran none, as with a name that no test has, though it writes `TEST SUCCEEDED`. Where the tests could not begin, no count is said.
- **Not tried:** an app's own tests, a simulator, a phone, and a test plan.

## Step 9c, as built: the tests again on save

Built on 2026-12-31. The design was shown to the author, who agreed to it that day.

- **`run-on-save-mode`** (`C-c c s`) turns it on for the project of the buffer, and off again. That needs a trusted project where a test command
  ran since oso started; one that `oso-restart` handed over is not enough.
- **What runs** is the project's last test command, as it ran before. A command that was typed, a recipe or a debugger's build never is.
- **A save that counts** is one that the person started and that wrote the file. The saves on the way out of oso do not, nor those to another
  file, nor a file that a tool changed on disk. So tests that write files make no loop.
- **Several saves are one run,** which waits until no save of the project goes on. During a run of tests a save stops it, and one more starts.
- **Another command that goes on is left alone:** the save runs nothing, and the echo area says so.
- **With another file unsaved nothing runs,** and the echo area names the file: the tests would mix new and old code (the author, 2026-12-31).
  It is no question, which would take the keys that the person is typing.
- **An agent's save waits in its buffer** as the kind `test-run` of [ADR 0118](0118-what-an-agents-open-or-save-starts.md), and the person's next
  save there runs the tests.
- **The header says `tests on save`** while it is on, also when nothing runs (the author, 2026-12-31). The word never drops from a narrow header:
  a person who does not see it would not know that a save runs code.
- **Trust taken back turns it off,** and trust given again does not turn it on. `oso-restart` does not hand it over.

## Step 10a, as built: an OCaml project's builds

Built on 2026-12-31 from trials of dune 3.25.0 and OCaml 5.5.2 on a Mac, in a sandbox with no network, and from dune's source.

- **`compile`'s prompt lists `dune build --root .` and `dune test --root .`** in a trusted project, for the outermost directory above the file with a `dune-workspace`, else with a `dune-project`, but none above the project's root.
- **`--root .` is always there.** dune itself takes the outermost directory up to `/`. In a worktree inside its main repository that is the main one, which it would build and test in the worktree's place.
- **The `dune` is that of the project's own switch,** `_opam/bin/dune`, with `_opam/bin` first in its `PATH`, by ADR 0378's checks (the author, 2026-12-31). If something is at `_opam` and fails a check, nothing runs and oso
  says why, as another compiler's tests can say what is not so. With nothing there it is `PATH`'s.
- **`dune` gets `XDG_CACHE_HOME` and `XDG_CONFIG_HOME`** besides what any command gets, as its cache and the person's settings are there.
- **The compiler's errors:** `File "a.ml", line 3, characters 8-13:`, or `lines 3-5`, whose first line counts. A line below the code it shows says `Error`, `Warning` or `Alert`; the last two are warnings. The places of `Expected declaration` and the like are
  notes. Nothing in the code shown is a place.
- **A place in a `dune` file with no such word** is a note. dune names there the rule of a test that failed, above what the test wrote.
- **As oso quits, dune gets `SIGTERM` alone,** with no `SIGKILL` right behind it. It starts each test in a process group of its own, and on `SIGTERM` it ended them within 0.2 s, also one that ignored the signal. With `SIGKILL` at once such a
  test went on (both tried). A stop by the person waits 5 s before `SIGKILL`, as for any command.
- **What can stay:** a dune that takes no notice of `SIGTERM` as oso quits, with its tests; and a test that hangs, where a second stop kills dune before dune ended it.
- **Not tried:** Linux and Windows, and a dune that fetches packages.
- **A place whose word comes in a later piece of the output** stays an error's. The compiler writes both at once.
- **dune's `Entering directory`** tells where its paths are from, as `make`'s does.

## Step 10b, as built: an OCaml project's tests

Built on 2026-12-31 from trials of dune 3.25.0, alcotest 1.10.2, OUnit2 2.2.7 and ppx_inline_test 0.17.1 on a Mac, in a sandbox with no network, and from their sources.

- **All tests** are `dune test --root . --force`, by the `dune` and in the directory of step 10a. **`--force`** (the author, 2026-12-31): dune does not run a test that passed again where nothing changed, and then says nothing.
- **A file's tests** have its path after that, `test/a.ml`: the program that the file is of, or all the inline tests of its library. dune takes a file since 3.22. Where neither the switch nor the `(lang dune …)` of `dune-project` tells that it is new enough, the file's
  directory runs.
- **At the cursor the file's tests run,** as dune takes no single one (the author, 2026-12-31), but for alcotest's (step 10c).
- **A test is** `test_case "adds" …` of alcotest, `"adds" >:: …` of OUnit2 and `let%test`, `let%test_unit` and `let%expect_test`, with the groups around it. They are marks as Haskell's are. A test in a list that a function makes is not seen.
- **dune says nothing of what passes.** The counts are those that a library tells: alcotest's and OUnit2's always, those of inline tests only where one failed. Where nothing told any and dune ended with 0, oso says `The tests passed, and told no counts`, also of a project
  with no tests, and beside a `dune build --watch`, which runs the tests in this one's place.
- **A program of no library** that failed is one failure, by the name that stands in the `dune` file.
- **Ended early:** a run of alcotest's that told no last line, though dune ended with 0. One with alcotest's own `compact` output, which tells none where all pass, is taken for one too.
- **A changed output** is one failure for a file, at the first line that changes. Its words name `dune promote`, which the person types, as it writes source files (the author, 2026-12-31).
- **alcotest's place** is where its `check` is called, if that has no `~pos`: in a helper, the helper's line.
- **By value, dune gets** `ALCOTEST_SHOW_ERRORS=true`, as alcotest else shows the first failure alone, and `ALCOTEST_COLUMNS=120`, as it cuts a long name at the 80 columns of no terminal.
- **`run-on-save-mode`** (step 9c) runs these too, with the checks of the switch at each start.
- **Not tried:** Linux and Windows, a dune older than 3.25, and the tests of a JavaScript build.

## Step 10c, as built: one of alcotest's tests

Built on 2026-12-31 from the trials of step 10b, and from alcotest's and dune's sources.

- **At the cursor one test of alcotest's runs alone** (the author, 2026-12-31), by `dune exec --root . ./test/a.exe -- test '^add$' 1`: the group by a pattern of its very name, and the test by its number there, as alcotest takes no name.
- **Only where the number is sure:** the group is a list that is written out, each element up to the test a call of `test_case`, with one `;` between two of them and nothing else but blanks, comments, brackets and an opened module.
- **Only where the program is sure:** the `dune` file beside it names it in one `test` or `tests`, with no other field than those that tell how it is built. With `deps`, `action` or `enabled_if`, `dune test` would do more than `dune exec`: a test that reads a file
  beside it failed so (tried).
- **Else the whole file runs,** as in step 10b.
- **The name that alcotest tells is held against the one asked for.** If another test ran, or none, oso says `Not the test asked for` and never that it passed.
- **It starts in dune's root,** not in the test's directory in `_build` as `dune test` does. A test that opens a file by a path of its own, with no `deps`, can so end in another way.
- **As oso quits it gets `SIGTERM` and `SIGKILL`** as any command, as `dune exec` starts it in dune's own process group. With the first alone, a program that ignores it stayed (tried).

## Step 11, as built: the recipe or the target at the cursor

Built on 2027-01-01. The author chose on that day that the key runs what is at the cursor, and that each recipe shows its command the first time and then runs at once.

- **In a justfile or a makefile `run-test-at-point` runs the recipe or the target at the cursor,** as the row that `compile`'s prompt has for it: `just ci`,
  `make all`, below the root `cd web && just page`. It never becomes the project's last test command.
- **At the cursor** is on its first line, in its commands, and on the comments and attributes right above it. Anywhere else nothing runs, and the
  echo area says so. A test above the cursor runs from below it, but a `deploy` should not. Of a rule with several targets it is the one that the
  cursor is on, else the first.
- **Only what the list has runs.** At a recipe that is private, for another system or needs an argument the echo area says which. A makefile's
  pattern, a target made of a variable and one within a condition are nothing at the cursor.
- **Only from the file that the tool takes** in that directory: not from one that a justfile imports, nor from an `.mk` file.
- **Each shows its command the first time,** also after the same tool ran another. One that ran from the list was seen. With `C-u` it always shows. That is
  kept until oso ends, and `oso-restart` does not hand it over, so each shows once more.
- **It differs from ADR 0349,** where a recipe that `just`'s server offers asks each time. That stays.
- **What is at the cursor is read in the buffer.** The question about unsaved files (step 3a) comes before the run, as `just` and `make` read the disk.
- **`run-test-file` and `run-test-all`** do there what they did.

## Step 12, as built: handing a run to a session

Built on 2027-01-01, from pictures. The author chose on that day that the person hands a run over with a key and that agents get no tool for it, the look and
the words, the keys, and that a session in a terminal is refused.

- **`run-send`** is on `m` in `*run: NAME*` and `*tests: NAME*`, and on `C-c c m`. It asks which session gets the last run of the buffer's project, with
  `session-send`'s list, and shows that session with the cursor in its composer. Nothing is sent, and the draft there stays.
- **The run goes with the person's next message, once,** as the output of a command from the composer does
  ([ADR 0374](0374-a-shell-command-from-the-composer.md), section 4): `d` takes it out, `+` puts it in, one that may hold a secret waits for `+`, and it goes
  back to waiting with a message that did not go. Its row in the conversation has `run` in place of the `!`, and the composer's row says
  `the run of cargo test goes with it`.
- **What goes:** after tests the counts and those that failed, as `*tests: NAME*` has them; after another run that failed its errors, each with its place, at
  most 200; all that it wrote if there is neither, as of one that did well, or with `C-u`. Of a long text the first 4 KiB and the last 20 KiB, as there.
- **The row shows the first 12 lines** of that, not the last, as the counts come first. `RET` on it shows the run, until another one began or its buffer was killed.
- **The message says that it was a command for a project,** how it ended and, if the session is in another directory, where it ran: the paths are from there.
- **Refused before a session is asked for:** with no run yet, while the run goes on, and where a secret was yanked into its command. Refused after:
  a session in a terminal, another run that began meanwhile, and a run that waits there already.
- **Over `oso-restart`** a run that waits goes as an output does. The run itself is not handed over, so it cannot be sent again there.
- **The check for a secret misses some,** and does not know the values of the variables that `[run] env` names.

## Before the project is known, as built

Built on 2027-01-01 (the author, 2027-01-01). A file just opened is in no project until oso's thread has looked. A prompt opened in that moment named the file's
directory and kept saying so, though the command then ran in the project; an answer given in it ran in the file's directory; and a test said that the project is
not trusted. On a local disk the moment is short, so this was seldom met: as oso starts, on a busy Mac or with a slow disk.

- **In the menus on `C-c c` and `C-c b` a key waits for the project,** and what is typed after it, as in the review menu
  ([ADR 0117](0117-menus.md)). The echo area says `Finding the file's project…`. `C-g` drops them and leaves the menu open.
- **A prompt of `compile` or `debug` that opened otherwise,** as by `C-x p c`, puts itself right once the project is known: where it runs, the commands that ran
  before, the last one for an empty answer, and what the project's files offer. What was typed or moved to stays.
- **A command that is for the file's project waits for it,** also an answer given too early, so it runs in the place that the prompt names once it is right. It runs only if the person is
  still in that file: else the echo area says `Not run, as you went on; ask again`. `C-g` drops it.
- **In no project** all of it goes on as soon as that is known, in the file's directory.
- **The record of trusted projects** is read as oso starts, and until then every project counts as not trusted. All of this waits for that too, with the same words, and in
  a worktree until its main repository was checked. Nothing runs before.
- **Trust is asked as before,** once the project is known. Nothing runs that did not run before.

### Every command that looks at the trust waits so

Built on 2027-01-02 (the author, 2027-01-01). Until the record of trusted projects was read, git's status, a graph, an annotation, a review, a pull request,
`flutter-run`, a preview, `swift-bind-xcode` and the worktree commands said in a trusted project that it was not trusted, and did nothing later. A new session, a
fork and an adoption started in a terminal where they should have been native.

- **The dispatcher holds such a command before it opens any prompt,** with the words, the keys after it and the `C-g` of above, and runs it once the file's project
  and the record are known. If the person went to another window or file meanwhile, it does not run and says so.
- **What was held runs as if typed one by one,** here and in the menus: oso does what the command asked before the next key runs, which may be for the window
  that the command opens. If a question opens, the keys typed before it are dropped. A window that comes later, as from a thread, is not waited for, as with
  keys typed then.
- **Which commands:** those in `commands/needs_trust.rs`. A command that needs no trust is not there and never waits. A test runs every command in a trusted and
  in an untrusted project and fails if one that looks at the trust is missing there, or one is there that does not.
- **The review menu's keys** wait for the record too, not for the repository alone ([ADR 0117](0117-menus.md)).
- **A fork and an adoption** wait as the other starts do, within their five seconds ([ADR 0165](0165-native-claude-sessions-the-route.md), part 4a).
- **An agent's call** to a session tool is refused at once, as before, but is told that oso still reads which projects are trusted, and to ask again.
- **Waiting trusts nothing.** Each command looks at the trust itself when it runs, and a record that cannot be read trusts nothing.

## Changes to accepted ADRs

Each holds from the step that builds it.

- **ADR 0076** (step 4d): in the first prompt for a project's tests, and in that for debugging one (ADR 0371), the selected row may
  take several lines, not one alone (the author, 2026-12-31).
- **ADR 0117** (before the project is known): the menus on `C-c c` and `C-c b` hold keys as the review menu does, and all three wait for the record of trusted
  projects.
- **ADR 0118** (step 9c): one more kind of what a save starts, the tests, which run a program.
- **ADR 0138** (step 2): `M-g n` and `M-g p` go by a failed run's errors until it passes or `M-g d` is used (A).
- **ADR 0374** (step 12): what waits for the next message in a composer is a command's output from there, or a run that the person handed over.
- **ADR 0343, step 9** (step 6): Flutter's tests are run and shown by this feature, and its Q9 no longer lets agents read
  their results (A). The test at the cursor runs by its whole name, not by its line, and files in `integration_test/` run nothing, not
  on the chosen device (the author, 2026-12-29).

## Consequences

- A person's key runs what an agent wrote, with the person's rights. Trust covers it, as it covers language servers.
- A tool that changes its words loses its places until a rule is mended. Its output still shows.
- Xcode's and Android's tests need a setting.
- **A run of cargo's does not wait for rust-analyzer's check, nor the check for the run,** as the server builds in a folder of its own
  ([ADR 0138](0138-language-servers.md)). Tried on 2027-01-01 on a Mac with both of Rust 1.96.0, from a cold and a warm build: with that setting none waited, and
  without it each waited until the other was done. A person who turns `cargo.targetDir` off gets that wait back. The lock of Cargo's package
  cache, which both share, was not tried.

## Alternatives considered

- **Machine forms for every tool:** the test harness of stable Rust has none, and the text holds the places.
- **A project's own settings file:** a repository would then choose what runs.
- **Asking the tools which tests exist:** exact, but it builds and runs the project's code to answer.
- **A terminal for each run:** colours and prompts would work, but its places and results could not be read as text.
