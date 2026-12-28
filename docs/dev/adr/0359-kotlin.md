# 0359. Kotlin

- Status: Accepted (the author, 2026-12-25), with the answers to Q1 to Q3 below. The language server was
  decided after a try (the author, 2026-12-26), see "The server, decided". Steps 2 to 6
  are built.
- Date: 2026-12-25

## Context

The author asked on 2026-12-25 for Kotlin: a mode, colours by tree-sitter, indentation and a language
server. A `.kt` or `.kts` file opens in Fundamental today. [ADR 0356](0356-java.md) adds Java in the same
way and is the model for this one.

What is said below was read in the projects' sources, release notes and metadata on 2026-12-25. What is
marked *reported* was said by users or by authors of other clients. Nothing was run yet.

### The grammar

All candidates are MIT, need only `cc` and `tree-sitter-language`, and have an external scanner.

| Crate | Release | `parser.c` | ABI | Newer Kotlin |
|---|---|---|---|---|
| `tree-sitter-kotlin`, the original | 0.3.8, 2024-08-03 | | | Later work is in its repository alone |
| **`tree-sitter-kotlin-codanna`** | 0.4.0, 2026-11-22 | 35.3 MB | 14 | Context parameters, guards in `when`, `$$"…"` strings, explicit backing fields |
| `tree-sitter-kotlin-ng` | 1.1.0, 2025-01-09 | 22.4 MB | 14 | None of these in its rules; no change since |
| `tree-sitter-kotlin-sg` | 0.4.1, 2026-05-09 | 33.7 MB | 14 | An older copy of the original with fixes |

- **`tree-sitter-kotlin-codanna` 0.4.0 is the original's repository at commit `d6af96d2e`,** published by
  someone else. In the package, `grammar.js`, everything in `src/`, `build.rs`, the queries and the licence
  are byte for byte that commit's. The manifest, the README and one comment in `lib.rs` differ, all by the
  crate's name.
- **How well it reads Kotlin:** its tests take 436 files of the Kotlin compiler's own (2.4.21), and 19 of
  them give an error. Kotlin is at 2.5.0; what that adds was not compared.
- **Size:** its largest table alone is about 5.4 MB, so 6 to 7 MB is expected in the program. Swift's grammar
  added 4.2 MB.

### The server

`kotlin-lsp` of JetBrains is the only candidate. `kotlin-language-server` was deprecated by its author for it
in 2025, and JetBrains' server for Java and Kotlin together needs a paid subscription after 30 days.

It is Alpha, and partly closed source. It imports Gradle and Maven projects, Kotlin Multiplatform ones since
November 2026, and Android ones as an experiment. Importing runs the project's build, as for Java. Four
things do not fit oso's rules as they are:

- **Each build stops starting** some weeks after its release (*reported*).
- **Its Java process has a process group of its own** and goes on after the editor ended, holding gigabytes
  (*reported*). oso's signals go to the group it started, and would not reach it.
- **Its index,** about 1 GB for a project, is in the user's cache directory, wherever a client asks for it
  (*reported*). A second server on the same project fails on the index's lock (*reported*).
- **It watches the build files** and imports a saved one again by itself. For Java that waits for a command.

## Decision

### The mode

- **`Mode::Kotlin`,** `Kotlin` in the modeline, `kotlin` in the configuration and the protocol, for `.kt` and
  `.kts`, `build.gradle.kts` among them. `kotlin-mode` sets it by hand (reach `Look`). There is no new key.
  A `.gradle` file is Groovy, and has Groovy mode since [ADR 0363](0363-groovy.md).
- **Motion:** `sexp::Table::Kotlin`: `"`, `'` and `"""` strings, `//` and `/* */` comments. Defun heads by
  line where no tree is: types, objects, functions, constructors and `init`, with a body in braces, after
  `=`, or with none. `C-M-h` takes in the annotations above.
- **Pairs and comments** as in Java: `()`, `[]`, `{}`, `"` and `'`; `M-;` with `// `.
- **Its icon** is Devicon's `kotlin-plain`, under the rules of [ADR 0355](0355-marks-and-icons.md). The author
  chooses its colour from pictures in step 2.

### The grammar (Q2)

- **`tree-sitter-kotlin-codanna =0.4.0`.** Its size is measured before it goes in.
- **Its scanner is read and tried on crafted text first,** as every grammar's (ADR 0111). If it needs a
  change, oso keeps a copy in `patches/`, as for Swift.
- **Highlighting and definitions** by oso's own queries. The outline and imenu have types, objects,
  functions, constructors, and the properties of a class or a file.
- **Fences** tagged `kotlin`, `kt` and `kts`, and Org's blocks named `kotlin`.

### Indentation

- **Kotlin's official conventions:** four spaces, and one level for everything, where Java has two for what
  goes on: parameters, arguments, what follows `=`, a chain's `.` and `?.`, a condition's further lines and
  supertypes. A closer goes back to its statement's start. Nothing is lined up.
- **EditorConfig and `[modes.kotlin]` override it.**
- **`oso_core::indent::kotlin`,** hand-written as the others. Kotlin ends no statement with `;`, so a line's
  end or the next line's start says whether it goes on. A line in a raw string is kept.

### The server is open (Q1)

oso gets no built-in entry for Kotlin now. `kotlin-lsp` is tried first, in a scratch directory it cannot
write outside of, with its usage data off. The try answers the four points above, and also what it asks the
network for, whether it has terms to accept, how much memory it takes, and how jumps go between Java and
Kotlin. The author then decides, and this ADR gets an amendment. Until then a person can name a
server for the mode in the configuration, as for any mode.

## What is gated

| Gate | What | Step |
|---|---|---|
| New dependency | `Cargo.toml`, `Cargo.lock`, `deny.toml`; perhaps `patches/` | 3 |
| Third-party asset | `kotlin-plain.svg` | 2 |
| Public API snapshots | `oso-core`, `oso-render`, `oso-syntax` | 2 to 4 |

## Steps

Each is one pull request, with its docs. Sizes are lines added, guessed from Java's.

| # | What | Tests | Size |
|---|---|---|---|
| 1 | This ADR | | 250 |
| 2 | The mode, its icon and motion | Units; pictures of the colours | 420 |
| 3 | The grammar, both queries, fences and Org's blocks | Units on current Kotlin and crafted text; `syntax_perf` | 950 |
| 4 | Indentation | Units, the fixed-point test, `text_perf` | 1,500 |
| 5a | The server: how the session imports a project | The session against a fake server | 550 |
| 5b | Its entry, its directory, `kotlin-reload-project` | Units for the directory; flows with the fake server | 800 |
| 6 | Library classes | The session against a fake server; a flow with it | 450 |

3 and 4 follow 2 and can go side by side. 5 also waits for step 5 of ADR 0356, whose trust and data
directories it would use, and 6 for that ADR's step 7.

## Questions, answered

By the author, 2026-12-25, through the coordinator.

| Question | Chosen |
|---|---|
| Q1: when does the server come? | Colours and indentation now; the server is tried, then decided |
| Q2: 6 to 7 MB more for the grammar that knows today's Kotlin? | Yes, measured before it goes in |
| Q3: what may be downloaded for it? | The grammar, Kotlin sources to read with it, the icon's package, the server, Gradle and what a small project fetches; in scratch only |

## Changes to accepted ADRs

Each passage stays in its ADR as written; what holds now follows it. The status of each ADR named gains
`0359 (Kotlin)`.

- [ADR 0111](0111-tree-sitter-highlighting.md), [ADR 0115](0115-indentation.md),
  [ADR 0190](0190-emacs-motion-by-expressions-defuns-paragraphs-and-sentences.md) and
  [ADR 0355](0355-marks-and-icons.md): Kotlin's grammar, indentation, defuns and icon.

- [ADR 0138](0138-language-servers.md): the table gains `kotlin-lsp`, with one directory for a project.

## The server, decided

The author, 2026-12-26, after a try of `kotlin-lsp` 271.6135.0 in a sandbox: a built-in entry, whose import
runs **once by itself, at the first start in a trusted project, and later only by `kotlin-reload-project`**.
What follows was *tried* unless it says otherwise, on macOS, with small Gradle projects written for it and one
of 1,000 files.

### What the try answered

- **The server does not outlive oso.** It was gone within 2.6 s, 5 of 5 times, when the client or the server
  was killed, also while it imported. After a normal end it took up to 8.1 s, as it writes its index.
- **Gradle's own process can.** An import starts a Gradle daemon in a process group of its own. A server ended
  by a signal just after an import left it, with 540 MB. By Gradle's default it ends after 3 idle hours.
- **It imports at each start, and again after each saved build file,** unless told to use no build tool.
- **It keeps what an import taught it,** with the import off again, over a restart, and also when a signal
  ended it.
- **It asked for no terms.** With `--data-sharing=none` its one request of its own was to jetbrains.com. It was
  blocked, and all went on working.
- **A second server on one project starts and refuses all work,** wherever `--system-path` points.
- **Memory:** 0.6 to 2.4 GB for the server, and about 1 GB for the Gradle daemon beside it.

### The import

- **It is off at each start:** `initializationOptions` has `buildTools` with `""` for the root, over a value
  of the person's own.
- **An import is a request of the server's own,** `intellij/reloadWorkspace`, with the entry's settings and no
  `buildTools` of oso's. It is answered as the import ends. The same request with the import off follows.
  Between the two a saved build file would run the build once more.
- **The first one is that same request,** sent as soon as the server is ready. The project is marked just
  before, so that its build runs unasked once, whatever becomes of it: an import that fails, or a server that
  crashes, is said, and does not run the build again by itself. If the mark cannot be written, nothing is
  imported.
- **One at a time:** two asked at once ran the build twice, so oso refuses the second.
- **An import may take 30 minutes,** as a first one downloads. Then oso says so and turns the import off.
- **A changed build file** is seen by oso, as the server says nothing of it: a file told to the server whose
  name is `pom.xml` or `gradle.properties`, or ends with `.gradle`, `.gradle.kts` or `.versions.toml`.
- **The build's output** goes to `*LSP*`.

### The entry

- **`kotlin_lsp()` in `config/lsp/builtin.rs`:** `kotlin-lsp --stdio --data-sharing=none`, from `PATH`, the name
  Homebrew gives it. oso installs nothing.
- **Passed on** are `GRADLE_USER_HOME`, `GRADLE_HOME` and `XDG_CACHE_HOME`. `JAVA_HOME` is not: the server
  runs on a Java of its own and finds one for the builds itself, when tried the one installed on the system.
- **Its directory** is `kotlin-lsp/<hash>` in oso's state directory, by `servers/data.rs`, as Java's is: the same
  name, `root` file, lock and removal. oso adds `--system-path` with it, unless the command has one. The
  directory is made then too, for the lock and the mark.
- **One place for a project,** where Java's has four, as a second server refuses all work. A start waits up to
  15 s for it, on the server's thread and with no other lock held, as the server before may still write its
  index. Then `*LSP*` says that another oso's server uses the project. `lsp-shutdown`, a trust taken back and a
  quit end the wait: they are looked for every 0.1 s, and once more after the directory was had.
- **The mark** is a file `imported` in that directory. It goes with the directory, once the project is gone. If
  it cannot be looked at, the project counts as imported.
- **The index** stays in the user's cache folder. oso neither moves nor removes it, as other programs may use it.
- **`kotlin-reload-project`** (reach `Person`) works from any buffer of the project. In a project of both
  languages it reaches Kotlin's server alone, and `java-reload-project` Java's; a saved build file is said for
  each.

### Not in it

- **A Gradle daemon that ends sooner,** as Java's entry has: no setting for it was found.
- **A worktree that starts from the main checkout's index:** it worked, with no build run, but not while the main
  checkout's server runs.
- **Maven, Android and a person's own large project** were not tried.

## Step 6: library classes

As Java's ([ADR 0356](0356-java.md), step 7), but where this says otherwise. All was tried on the server of the
try, 271.6135.0:

- **How the server names one:** `jar:///….jar!/…`, or `jrt:///…!/…` for a class of the Java it found. oso sends
  back only an address of these two forms, with a `!/`, and only one this server's session gave. It reads none as
  a path, logs none, and `oso-lsp` lets none out.
- **Its text** comes from the server's command `decompile`, if the server declared it, with the language it is in.
  A Kotlin project leads to classes of both languages, so the buffer has the colours of that language, and none
  for another one.
- **The text is the library's source** where there is one: the import fetched the sources of Kotlin's library, and a
  Java brings its own in `src.zip`. Some starts after the import still gave what the server makes of the compiled
  class: declarations with no bodies, as its first lines say. The largest file of Kotlin's library, `_Arrays.kt`,
  has 985,220 bytes, within the bound of 1 MiB.
- **In a compiled class the server answers only while that is open to it;** in a source it always does. So oso
  opens each to it, by the server's own address and never as a file, just before an ask, and closes it when no ask
  about it waits any more, however that ended. So no class stays open when its buffer goes. An ask took a few
  milliseconds so, the first in a class up to half a second. A class is none of the documents that oso follows: no
  change, save or diagnostics.
- **What works in a class:** descriptions in all. In Kotlin's, `M-.` goes on, and `M-?` finds the project's uses of a
  class but not of a function. In Java's, the server gives no definition but the name's own, and no uses.
- **References and implementations leave libraries out,** as Java's do, before the bound of 1,000 places counts.
  No setting is needed: `Comparable` had 45 implementations, 44 in libraries, in 0.3 s.
- **Agents do not read them,** by the same mark as Java's (the author's choice there, 2026-12-25).
- **A description's links to classes are their words alone.** The server writes them as `command:` links with the
  address in it. oso runs no such command, so `oso-lsp` drops the address of every `command:`, `jar:`, `jrt:` and
  `jdt:` link, whichever server wrote it.

## As built

### Step 2: the mode and its icon

- **Its icon is violet,** its logo's colour, as YAML's and Emacs Lisp's: the author, 2026-12-25, from pictures.
- **By lines, a constructor after a modifier or an annotation is missed,** and a function with its body after
  `=` can end too late. A buffer highlighted whole has both right.
- **Lines keep the indentation of the line before** until step 4.

### Step 3: the grammar

- **`tree-sitter-kotlin-codanna` adds about 6.1 MB to the program,** measured from its C compiled alone.
- **569 files of Kotlin's standard library and of its coroutines:** one has an error.
- **It goes in as it is, though its scanner reads some text with the square of its length** (the author,
  2026-12-25). It is an exception: oso's practice is a changed copy in `patches/` for such a scanner. The
  shapes, with how many characters it reads for each one of the text, at 4, 8, 16 and 32 KiB:

  | Text | Read for each character |
  |---|---|
  | `$`, repeated | 2,050, 4,098, 8,194, 16,386 |
  | `a()`, a new line, `@B(return@`, repeated | 147, 293, 586, 1,171 |
  | `a`, then lines of `/**/` to the end | 2, 2, 2, 3,277: by where the text is cut; JavaScript's grammar has the same |

  8 KiB of `$` still gets its colours, and so does 1 MiB of it in lines of 8 KiB. 256 KiB of the second is
  stopped by the parser's limit. None of the files above has such text.
- **The parser itself is slow on some odd text,** which no change to the scanner would mend. In thousand
  million instructions, for 2 KiB: `+;` repeated takes more than 40, and 0.33 in Java's grammar, 0.35 in
  JavaScript's and 2.7 in Python's. `!}` takes more than 40 in Java's too, and 39 in JavaScript's.
- **A big file can go over a time limit, by what is in it.** The standard library's `_Arrays.kt`, 985 KB, has its
  colours in about 0.2 s. Its functions repeated to 2 MiB take 0.33 s, and to 12 MiB 1.3 s. The 569 files
  joined, 6.1 MB, take 1.4 s. The 2 MiB took 3.3 s, and 4 MiB stayed plain, before two changes
  ([ADR 0111](0111-tree-sitter-highlighting.md), the amendments of 2026-12-25 and 2026-12-26).
- **Ordinary Kotlin is stopped from between 8 and 9 MB,** by the 2 s for highlighting. The 569 files take 1.4 s,
  0.4 s of it to parse: about twice oso's own Rust for the same size, of which 12 MB still passes.
- **What a person sees of it:** 8 KiB of `+;` in a Kotlin file stops its highlighting after 5 s, or 1 s when it
  is pasted, with "Highlighting stopped in A.kt: it took too long". The file stays plain, typing stays free, no
  edit tries again, and other buffers keep their colours. In a Markdown fence it stopped the whole document's
  highlighting at once, as Java's did; since 2026-12-26 that fence alone stays plain (ADR 0111, "Amendment
  (2026-12-26)").
- **A string is one whole to the query, less the code in it.** The grammar hides the quotes, so a capture
  `@plain` leaves a part of a wider one plain: `${…}` and what follows a `$`.
- **The outline has the properties of a file and of a class,** so the motion by defuns stops at them too in a
  buffer highlighted whole, and not in one without a tree. A parameter that declares one is not in it.
  It calls a `var` `var`, and a `val` and a `const val` `const`. Rust's `static mut` and
  Emacs Lisp's `defvar`, `defvar-local`, `defcustom` and `defvar-keymap` are `var` too (the author, 2026-12-28).

### Step 4: indentation

- **`oso_core::indent::kotlin`, its lexer in `indent/kotlin/scan.rs`.** What an annotation on its own line is of
  goes to the annotation's column.
- **A line in a `/* */` comment that does not start with `*` keeps its place,** where the other languages'
  rules give it the line before's. The coroutines' sources draw state machines in comments.
- **Checked on the 569 files of step 3:** 502 stay as they are written, and 308 of 144,414 lines with text
  would move. The kinds:

  | Lines | Kind | Example |
  |---|---|---|
  | 99 | Two levels or more for what goes on, an older style | `"… a best-effort migration. " +`, then its next string at 12 for 8 |
  | 67 | A class's `constructor`, supertypes or `where` on the next line: written at the class's column, or its parameters three levels in | `internal constructor(` at 0 for 4, below `public open class ULongProgression` |
  | 47 | `//` comments, most of them code taken out at column 0 | `//    } else {` at 0 for 4 |
  | 35 | An annotation on its own line above a `get`, and what follows it | `@JvmName("getJavaClass")` at 4 for 0 |
  | 33 | A comment's `*` lines right under its `/*` | ` * leaked to user code` at 8 for 9 |
  | 14 | Less than one level | a string at 4 for 8, below `message =` |
  | 13 | Columns that are no level | `initialValueSelector =` at 11 for 8, under the first argument |

- **The annotation above a `get` is a limit of the rules,** which read nothing below the line they place. By the
  annotation alone, the next declaration is as likely. The others are the files' own style against the
  conventions.

## Consequences

- Kotlin files are in colour, indented, and served in trusted projects once `kotlin-lsp` is installed.
- **Memory:** 1 to 2.5 GB for each worktree with an open Kotlin buffer, and a Gradle daemon besides for a time.
- **The server is Alpha, partly closed source, and reported to stop working** some weeks after each release.
- **The program is expected to grow** by more than for any other grammar so far.
- **Some valid code gives an error in the tree,** and may lose colour near it.
- **The crate's publisher is not the grammar's author.** Each bump compares the package with the original's
  repository, file by file. If the original makes a release again, oso can take that.

## Alternatives considered

- **`tree-sitter-kotlin-ng`:** smaller, perhaps 4 MB, but guards, context parameters and `$$` strings give errors.
- **A copy of the original's repository in `patches/`:** 35 MB of generated C in oso's repository, for the same
  files as the package.
- **`willbooster-tree-sitter-kotlin`:** much smaller, but it needs a changed tree-sitter of its own and does not
  support parsing again after an edit.
- **A built-in server at once:** it would leave gigabytes running if the reports hold.
- **An import at each start,** as Java's: the server does without one, and each runs the build.
- **The first import only by command:** nothing would run unasked, but answers about libraries would be missing
  until then.
