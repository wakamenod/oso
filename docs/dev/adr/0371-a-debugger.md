# 0371. A debugger: breakpoints, stepping, variables and the call stack

- Status: Accepted (the author, 2026-12-28)
- Date: 2026-12-28

## Context

The author asked on 2026-12-26 for a debugger in oso: breakpoints, stepping, variables and the call
stack, beside the code.

What exists:

- oso speaks to language servers in a crate of its own, `oso-lsp` ([ADR 0138](0138-language-servers.md)): a
  framed protocol over a child's standard streams, bounded, on threads of its own.
- oso runs builds and tests ([ADR 0361](0361-running-builds-and-tests.md)). It asks about unsaved files, looks at
  trust just before a start, and finds a line that a run named after the text has changed.
- The gutter has a sign column where a server follows the buffer.
- oso's own dev builds have line tables only ([ADR 0139](0139-line-tables-and-pruning-build-outputs.md)), so a debugger stops in them
  but shows no variables.

The Debug Adapter Protocol is an open protocol between an editor and a *debug adapter*, a program that drives a
debugger. Adapters exist for most languages that oso has a mode for. The one for Rust, C, C++,
Swift and Objective-C, `lldb-dap`, comes with Apple's developer tools and needs no install. An adapter runs code by
design: it starts the program, can work out expressions in it, and may ask the editor to start others.

## Decision

### What it is

- **oso speaks the Debug Adapter Protocol** to an adapter the person installed. It downloads and installs none.
- **The first milestone** debugs a program that the person names, with the command that builds it, in Rust, C, C++, Swift
  and Objective-C: stop at a breakpoint, step, read the stack and the variables, go on, end.
- A build that oso finds by itself, a test at the cursor, expressions, and the other languages follow, a step each.

### Starting

- **Only at the person's command, and only in a trusted project,** looked at again on the session's thread just before
  the start. Taking trust back ends the session. Nothing starts by itself.
- **No file of a project says what to debug or how.** Settings are the person's own.
- **A line that begins with `cargo run`** (the author, 2026-12-29) is understood where the program is asked for. oso runs `cargo build` with the same words
  itself, and debugs the program that cargo names, in the directory where a shell would run it. A word it does not know is refused, never
  dropped. A runner and variables in the project's settings of cargo are not used, and the output says so.
- **The prompt lists the project's Rust programs** as such lines, those of the buffer's own package first, only in a trusted project. oso reads the
  project's `Cargo.toml` files and the names of the files beside them; cargo is not run for it. No row is chosen until the person moves to it.
- The program's words are split without a shell, as in [ADR 0343](0343-dart-and-flutter.md), and the program is a
  regular file under the project's root, links followed.
- One session a root, two in all. A restart of oso cannot carry one: it is named and asked about, as a run is.

### What an adapter may do

- **oso says that it runs nothing for an adapter:** neither a command in a terminal nor a further session. Every
  request from an adapter is refused. A step that needs one changes this, in this ADR.
- **oso sends no expression by itself,** and none as a command for the debugger, which could be a shell's. The one thing it asks for by itself is a
  look at a value that the person asked for before (Values asked for by a key, below), which runs nothing of the program, but in Python (below).
- LLDB is told to take no script from a program's debug information. The person's own `~/.lldbinit` is read.
- **LLDB is told to show a value as its declared type** and not to look for its real one (the author, 2026-12-29). With that
  look, opening another thread's variables could leave the program hanging, as the third trial below says. A project's `real-types` turns the look on (Settings, below).
- What an adapter sends is outside text: bounded, cleaned as a run's output, and never logged. A path opens by
  itself only if it is a regular file under the root.

### Settings

`[debug]` stands in the person's `config.toml` alone; nothing in a repository is read for it. It applies from the next start of a program.

- **`lldb-dap`** names the adapter, absolute or `~/…`, in place of the one that oso finds. It lies outside the project, as does the directory that names it.
  If it cannot be taken, the program does not start and oso says why: it takes no other instead, also where the setting has a mistake.
- **`[debug.projects."ROOT"]`** is for one project and its worktrees, as `[run.projects]` is ([ADR 0361](0361-running-builds-and-tests.md)).
  - **`env`** names variables of oso's that the project's programs get, and **not those of `[run] env`** (the author, 2026-12-30): a variable is
    often a secret, and so it goes to the programs of one project. They go to the program and not to the adapter's own environment. The output says which went, and which oso does not have, and no value.
  - **`real-types = true`** has LLDB look for the real type of values, as it does by itself. As that can leave a program hanging, each start says so.
    It is for a project, not one switch for all, as the hang depends on the program.

### Breakpoints

- **A breakpoint is a line's.** It follows each edit, undo and reload. A line is known by its first character that is
  no blank, so a line break put before the code takes the breakpoint along.
- A line that was replaced goes to the nearest line that reads the same, else as far into the new text. A deleted
  one gives its breakpoint to the line that stands there.
- **The program has the text it was built from.** oso keeps that text of each open file with no unsaved edits, and
  finds a line in it and back by the edits made since. An adapter is sent the line as built, and a stop is shown on the
  line as it is now.
- **That text is used only once the file is known to have been it.** Agents and git write files that oso has not seen
  change yet. The host looks at each file off the UI thread, right before the build begins and right after it ends. Both
  looks must find the file that oso read or wrote, by its time, size and identity. Else the text is let go: the build may
  have read either text, also if oso read the file again or saved it meanwhile. Until both looks are in, no line is sent.
  A file already seen to have changed is not kept at all. The first look comes after the text is kept and before the
  build's process starts, the second after that process ended; a test holds that order.
- **The build before the start belongs to the first milestone** (the author, 2026-12-28), not to the Rust step alone: without
  the two looks no breakpoint could be sent. `debug` asks for it with the program, and the program starts only if it passed.
  oso looks at the program file before and after it. The texts are used if the build wrote the file, or if it is a file known
  from an earlier start and the sources with breakpoints are as they were then.
- **The output of that build always goes to another window than the code's** (the author, 2027-01-02). If there is no room for another, it does not show by itself, and the headers say how the build goes. Every other run keeps the rule of [ADR 0247](0247-help-in-another-window.md), by which the one window takes it if it showed it before.
- **Of a program that cargo built,** the path is known only after the build. So cargo's word that it compiled the program in this build stands
  for the look before it (the author, 2026-12-29). That the file is new proves nothing here, as cargo puts a copy in its place at every
  build. For the same reason a program that cargo did not compile is known from an earlier start by its path, time and size alone.
- **Else the person's word stands for the looks** (the author, 2026-12-28): oso asks once whether the program was built from the
  files as they are now, also when no build was given. With "no" the program
  starts too, and no breakpoint is sent, so both keys of this question run something ([ADR 0072](0072-floating-windows-the-minibuffer-and-questions.md)).
- **What is kept has bounds:** 8 MiB a file, 64 MiB and 1,024 files in all, and 4,096 separate edited places a file, as
  offsets with no text. A text goes when its file is loaded anew, may hold secrets, or passes the edits' bound.
- **No line is guessed for the adapter.** A breakpoint is sent only if its line is known in the text built: some of its
  text outlived every edit, one line was written over it in place, or one line alone reads the same near its place; and the
  way back from there leads to it again.
  Any other is shown as not placed, with why: the line is new or changed, too many edits, unsaved edits at the build, a
  file changed on disk before or during it, a file too large, no room, secrets, a file that was not open then, or a line that is not the
  one the breakpoint was set on (below). The next build places it, but for the last.
- All the breakpoints of a file are asked for at once and share one limit of what is read to find replaced lines. Past it
  a line counts as changed.
- **A file opened after the build** has no text built from, so its breakpoints are not placed before the next build, unless it had
  some then: oso read it before the build (below), and takes the text it loads if the file is still that one, by its time, size and identity.
- A stop on a line that is not known now is shown on the nearest, and said to be so.
- They are the person's, never the project's, and no file in a repository sets one.

### Breakpoints kept while oso or a file is closed

- **oso keeps them over a quit** in `breakpoints` in its state directory: for each file its path, when its breakpoints last changed, and of
  each **the line's number and a mark made from the line's text** (the author, 2026-12-30). The mark is a 32-bit number, no text. It is made
  one way for good, as a later oso reads it.
- **As a file loads with no edits known,** a breakpoint stands at its number if the line there has its mark, else on the one line within
  200 that has it. **If none has it, or several do, it stays at its number as a ring that does not stop** (the author, 2026-12-30), and
  keeps its old mark, so that the line is found when it is back, as after a branch was switched. `C-c b b` takes the ring away, and once
  more sets it on the line as it is now. A blank line, or one of more than 1,024 bytes, has no mark and is known by its number alone. A file read again while it is open follows the
  rule above for edits, as before.
- **Those of files that are not open stop the program too** (the author, 2026-12-30). oso reads these files just before the build, in a
  trusted project: regular files under the root, links followed, 8 MiB each and 64 MiB in all. It finds the lines as above, and looks at
  the files before and after the build as at the open ones. It keeps no text of them.
- **`d` in the list takes a breakpoint away** (the author, 2026-12-30), also one whose file is gone. oso forgets none by itself but past
  the bounds: 200 files, 1,000 breakpoints a file, 5,000 in all and 256 KiB. Then the file changed longest ago goes first.
- **The kept file** is `oso/breakpoints` in the per-user state directory, for the person alone: mode `0600`, in a directory of `0700`. Its
  first line says its form, `{"form":1}`, or `{"form":2}` if a breakpoint has a condition (below). Each line after it is one file's: `{"path":"/w/a.rs","at":1767080000000,"lines":[[3,2887713]]}`, with the time
  in milliseconds and each breakpoint as its line's number and its mark, `null` for a line that has none. It is written 1 s after a change, and at a quit or a restart.
  - **Damaged:** a line that holds no whole entry is left out, and the rest is used; the next write drops that line. With a first line that says no form, the file is read as empty,
    and the next write replaces it. Only how many lines were left out is logged.
  - **Not oso's own,** as a link, another user's, one with a second name or a larger one: neither read nor replaced. The log says so.
  - **Of a newer oso,** with a later form: neither read nor written, and the list says so. The form goes up whenever leaving a part out
    would change what a breakpoint does.
- Two oso wait for each other by a lock file, and a write keeps the newest of each file. A file whose last breakpoint was taken away
  stays for 30 days as an entry with none, so that another oso does not bring the old ones back.
- A file that the recent files would not keep ([ADR 0148](0148-recent-files.md)), as one that may hold secrets, is not kept: its breakpoints go when oso ends.
- An edit that is not saved as oso ends changes the mark of its line too. If it is dropped, that breakpoint can be a ring at the next start.

### Values asked for by a key

The author, 2026-12-31, chose the two keys, the rows, what goes by itself at a stop, and what a session gets.

- **`C-c b e` looks, and `C-c b x` works out.** The two are never mixed: `oso-dap` has these two ways to send a text and no third.
  - **A look** follows the way to a value that is there and runs nothing of the program, but in Python (below). Its text is what is selected, or the name under the cursor
    with the names, signs and indexes that lead to it, read from the line alone. With a call in it nothing is sent, and oso names the other key.
    If an adapter does not say that it can look (`supportsEvaluateForHovers`), the look is refused, and not worked out instead.
  - **An expression** is typed. It can call the program's functions and change what it holds, so after it oso asks anew for all that the window shows.
- **Both get a row below the variables,** under `Asked`, at most ten. `RET` opens it, `g` asks again, and `d` takes it away. With no such window on the screen, the answer shows in the echo area.
- **At the next stop, and in another call, a look is asked for again by itself.** An expression is not: its row stays, dim, with `before; g: again`.
- **One expression at a time.** Until it is worked out the program takes no step. After 5 s the row says that no answer came and that `C-c b k` ends the program, which works all the while. oso sets no limit, as nothing takes an expression back.
- A text is one line of at most 1,024 bytes with no control character. What was typed is kept in memory alone: it goes as oso ends, and no restart carries it.
- **`@variables` takes the looks along, and no expression,** as a typed text can hold a secret.
- **In Rust, LLDB takes `->` where the code goes through a reference with `.`.** So where it refuses a whole look, oso goes from the left, one part at a time, and tries `->` after `.`: at most eight parts with two questions each, all of them looks. The row has the text as
  the code does. In the second trial of 2026-12-31 LLDB took it through one reference and through two. Where it takes neither sign, the row says that the value is not known.
- **LLDB reads an expression in a Rust program as C++,** and the row of one that failed says so.

### Conditions

The author, 2026-12-31, chose how a line shows its condition, the key, and that conditions are kept.

- **`C-c b i` asks for the condition of the breakpoint on the cursor's line,** with the one that is there filled in. A line with none gets a breakpoint. An empty text takes the condition away and leaves the breakpoint. A condition has the bounds of an expression.
- **It shows dim behind its line, `if i == 5`,** cut with `›` where the window ends, and is left out where fewer than six cells are free. The dot stays as it is. The list shows it on a row of its own below the breakpoint's (the author, 2026-12-31, from a picture).
- **LLDB works it out each time the program passes,** with no key. That counts as typed (answer 6 below). It slows a line that is passed often: 4 to 8 ms a pass in trials of 2026-12-31. One that calls a function can hang the program.
- **A breakpoint is never sent without its condition.** If an adapter does not say that it can stop by one (`supportsConditionalBreakpoints`), the breakpoint is not sent, and is a ring that says why.
- **One that cannot be worked out stops the program,** at the first pass. The stop itself does not tell that from a condition that holds, so the window says it in two steps: at once `stopped  breakpoint  if nosuch == 1`, right in both cases, and once LLDB's words come
  `stopped  the condition could not be worked out`. The words count only in LLDB's own output, and only for the breakpoint that the program stands at. If a version of LLDB words it otherwise, the first form stays.
- **Kept with the breakpoint,** in the same private file. With a condition the file has form 2 and a line is `[3,2887713,"i == 5"]`; without one it has form 1 as before. An older oso neither reads nor writes form 2, so that it never stops at each pass instead.
  An entry with a damaged condition is left out whole.
- A condition goes along with its line as the breakpoint does. If two breakpoints come to be on one line, the condition of the one that was there stays.
- No agent sees a condition: not in the list, the echo area, a picture or the log. `@stack` and `@variables` do not take it along.

### Panics and exceptions

The author, 2026-12-31, asked for a stop on a panic or an exception, and chose which are on from the start, that a caught panic stops too, and the key.

- **A panic in Rust stops the program** from the start of oso on, also one that the program would catch, as in a `#[should_panic]` test, before anything is unwound, so that the calls and their values are still there. oso asks LLDB for a breakpoint on the function `rust_panic` of the standard library, which is there for debuggers. The panic's own message is in the output by then.
- **An exception in C++, Objective-C or Swift stops it where it is thrown,** if the person turned that on, and not from the start: many programs throw and catch as they work. One that nothing catches ends the program with a signal, and stops it as before.
- **oso stands at the first call of the project,** as at any stop, and the window says `stopped  a panic` or `stopped  an exception is thrown`.
- **`C-c b p` asks which kind to turn on or off,** for the programs that run too. The list of breakpoints says in its first line which are on. They are kept in memory alone.
- oso names no exception that the adapter does not offer (`exceptionBreakpointFilters`), and asks for no Rust panic unless the program is Rust's by the same rule as for its formatters. Where an adapter cannot do what is asked, the program's output says so.
- Neither has a text of the person's or the project's in it, and nothing of the program runs for it. Agents see nothing of it, as of any stop.
- LLDB tells a stop at a panic as one at a breakpoint. oso knows it by the number that LLDB gave that breakpoint.

### Values at the lines' ends

The author, 2026-12-31, chose from pictures which lines show values, that a condition stands before them, that they are on from the start, and the key.

- **While the program stands, the variables of the call looked at stand dim behind lines,** `sum = 42`: each behind the line that declares it, and those that the line where the program stands names, behind that line. Lines further down show none, as in C and C++ a variable not set yet holds anything.
- **`C-c b h` turns them off and on,** for as long as oso runs. They are on as it starts.
- A condition stands first, then the values, each cut at the window's edge with `›`. A value has at most 24 cells. One that changed since the last stop has the window's yellow `*` before its name. One with no text of its own, as a struct has, is left out.
- **They are the values that the window has.** No expression is sent for them, and nothing of the program runs. As the program goes on, they go.
- **LLDB is asked for the line that declares a variable,** by `locations`, which reads debug information. It lists a variable that an inner one hides too, and the name on a line is the one declared last at or before it. A variable of a block that has ended is not listed, so a line between that names one could get another's value: a reason to leave those lines out.
  A trial of 2026-12-31 (below) showed each of this in C++ and in Rust.

### Agents

- Every command is `Person`. The debugger's buffers are withheld from agents as they are made.
- `state` and `screen` tell no breakpoint, stop or value. A picture for an agent leaves out the marks
  and what stands behind lines, a condition and values alike.
- An agent can still see which file is in view and where its cursor is.
- **The person hands a stop to an agent** (the author, 2026-12-29), by the names `@stack` and `@variables` in the composer,
  in the way of [ADR 0373](0373-references-in-a-composers-message.md): what goes is told before the send, a value by its name.
  Variables may hold secrets, and what goes reaches the model's maker. Agents still see nothing by themselves and do not step. That is thought of
  only if this is not enough.

### Where the code goes

- **A new crate, `oso-dap`:** the messages, their bounds, and the session's threads. It uses `oso-core`, `oso-platform`
  and `oso-lsp`'s framing and JSON reading, and so stands above `oso-lsp`. It has no `unsafe` and no new dependency.
- **A new private module in `oso-core`, `breakpoint`,** beside `diagnostic`.
- The commands, the keys and the window are in `oso`.

### Threads and the end

- A session has a thread of its own for its state, one that writes, one that reads, and one for the error stream. The
  UI thread sends what a key asks and takes ready rows.
- **The end:** the adapter is asked to end the program; then its input closes and its group gets `SIGTERM`, then
  `SIGKILL`. What it left running is ended too, once oso has proved that it is the adapter's.
- **A quit of oso ends a session the same way** (the author, 2026-12-29) and waits for it at most 1 s, for all sessions together.
  What is left then is signalled, with no more waiting. With no session the exit waits for nothing.

### The author's answers, 2026-12-28

The author, 2026-12-28, took the proposal for each of the nine questions.

1. **The keys:** a menu on `C-c b` that stays open for steps. Neither Emacs's `C-x C-a` keys nor `<f9>` to `<f12>` are bound.
2. **The stack and the variables** stand in one window beside the code, the stack above.
3. **The marks:** a dot in the sign column for a breakpoint, and a band and an arrow on the stopped line.
4. **A stop while the person looks elsewhere** gives a toast, and words in the header until they look. oso does not go there by itself.
5. **Breakpoints are kept when oso ends,** in a private file of oso's, by path and line, with no text of the file.
6. **Expressions are worked out only by a key,** never as the cursor rests. A breakpoint's condition counts as typed.
7. **A Rust project that builds with line tables only** is built with full debug information for the debugger, by a variable
   for that build alone.
8. **An adapter that does not speak over standard streams** gets a private Unix socket of oso's.
9. **Agents** see and do nothing at first.

**What is seen while one steps** (the author, 2026-12-28, from pictures):

- The arrow of a stopped line is red if the line has a breakpoint, and yellow otherwise. The sign column stays one cell wide. The two
  colours are far apart in lightness in every theme.
- The menu becomes one line at the bottom once a step was asked for, and `?` makes it whole.
- The program's output opens by itself only when the program failed. **Of a program in a terminal it opens only if the debugger itself failed, beside the code** (the author, 2027-01-02): what such a program said stands in its terminal.
- While the program runs, the header says for how long, and there is no band and no arrow. In the file where it stands, the header says
  `stopped`. Elsewhere a message says that it stopped and where, and the header keeps the place.
- A breakpoint that was not placed is a ring, and why shows in the echo area once the cursor rests on its line.

**What the first part does beside these** (the author, 2026-12-29):

- A stop in the code one looks at gives no message, unless the program failed or the line moved since the build.
- A breakpoint that the debugger put on another line is a ring too, and that line is said. The ring is as large as the dot, and thin.
- "Far apart in lightness" is at least 25 in CIE L*, which a test holds.
- The band has the colour of the current hunk's.
- The menu's line ends in `? all`. Where it is too narrow for all its keys, the last ones are left out first, and `? all` stays.

**The window** (the author, 2026-12-29, from pictures):

- It opens by itself at the first stop of a start. Closed by `q`, it stays closed until `C-c b v` or the next start.
- It takes no window that shows a session, a terminal or a page. If every other window shows one, it does not open by itself, and
  `C-c b v` puts it below the code.
- The line of a caller that the person went up to has a grey band and no arrow. The yellow band stays where the program stands.
- Neighbouring calls outside the project are one row, which `RET` opens.
- A value that changed since the last stop has a yellow `*` before its name.
- While the program runs, the rows of the last stop stay, dim, until the next one.
- Values that are late never leave those of another call in their place: the window names the call looked at and says `asking…`. In a trial of
  2026-12-29 with Apple's `lldb-dap`, another thread's values were not there after 0.7 s.

**Rust's enums** (the author, 2026-12-28, after the trial below): a small formatter of oso's own shows them, and says "not known"
wherever it is not sure of the variant. Until a trial has tested it, Rust's values are shown by the toolchain's formatters without
the one for enums, so an enum shows its variants as raw parts, with none marked as the real one.

**It is used since the trial of 2026-12-29** (below), beside the toolchain's own formatters:

- For a `cargo run`, and for a program below a `Cargo.toml` of the project, oso asks the `rustc` on `PATH` where its toolchain is, once the build
  is done. LLDB then loads that toolchain's formatters, and after them oso's own, which takes the place of theirs for enums. If a toolchain
  comes that has no such place, no Rust formatter is used at all.
- Without a toolchain, or with one inside the project, the program is debugged without them, and its output says so and why.
- What LLDB repeats of a file of commands is left out of the output. What a command answered stays.
- **oso's file gives the enums their text itself** (the author, 2026-12-30). It does so for each type that has the shape LLDB gives a Rust enum, and for a pointer to one, as `&Shape` and `Box<Shape>` are. The toolchain's formatters give it only
  once LLDB asks for an enum's parts, which it does not with `target.prefer-dynamic-value no-dynamic-values`. A type of another shape shows as without it.
- **What opens is raw for an enum:** it opens to `$variants$`. The setting stays, as without it a program hung (below). A list opened to raw parts too, a `Vec` to `buf` and `len`, until the next decision.
- **`RET` on a list looks at it by its name** (the author, 2026-12-31), in every language, and shows the parts of that look, which are the list's items. The look is LLDB's `hover`, as for `C-c b e`, which ran nothing of a program in the trial of looks (below).
  - Only a value whose own text counts its items is looked at, as `size=3` or `3 values`. All else opens as before, and so does a list if the look gives nothing.
  - Where one name hides another, a look finds the inner variable alone, so neither list of that name is looked at.
  - **In Objective-C an item has the type `id`, "some object",** and the setting has LLDB show no real types. So oso's own formatter gives it its text (the author, 2026-12-31), on a Mac and in a program that is none of Rust's.
    It asks LLDB for the class of that one value and gives the text that LLDB has for it, as `@"two"`, else the class's name. A variable of the type `id` gets it too, and a dictionary's item shows its key and its value. What is no object of Objective-C by its declared type is never asked for its class.
    LLDB asks for an object's class itself for the text of the list's own row, so this is no new way into the program, but it is taken for each item shown.
    - **Only a program that loads `libobjc` gets it,** as its own file says, so that no other waits for LLDB's Python. One that gets Objective-C through a library of its own alone does not, and shows addresses.
    - **It stands among LLDB's own texts for Objective-C.** In an earlier place, where a first version stood in a trial on 2027-01-01, LLDB takes it for the real class too: it was called from inside itself hundreds of times, and a class's name showed in place of the text.
    - **Seen in a second trial on 2027-01-01** with the `lldb-dap` of Xcode 27.3, by oso's own keys and by a script, seven starts of two small programs of our own. Every item of two arrays, a dictionary and a set had its text, and was an address alone without the formatter: `(int)1`, `@"two"`, `(double)2.5`, `YES`, `@"2 elements"`, `NSNull`, an object of our own class its name `Cart`, a dictionary's item `@"tea": (int)7`.
      No class was looked up again and again. LLDB ran the same functions of its own with the formatter and without it. The program's three waiting threads went on to the end in each start, in both trials. A C++ type that is called `id` too stayed an address. The first values took no longer than without it.
      Not tried: other versions of LLDB, a list of very many items, and an `id` that the program has not set yet.
- **A list's row has its first items** (the author, 2026-12-30), `size=3  [1, 2, 3]`, as it could not open to them then: in LLDB's source a listed variable is marked as one without formatters' parts, and what opens below it takes that over.
  oso's file gives this text to a `Vec`, a `VecDeque`, a slice and an array, and to a pointer to one.
  - At most 8 items, 24 characters of one and 80 of all; `…` stands for the rest. The items are read one by one where they lie, so a long list costs what a short one does.
  - Items without a text of their own, as structs are, are left out: `size=3`. Lists show in lists once, `[[1, 2], [3]]`, and deeper as `[…]`. Bytes show as numbers. A map keeps its size alone.
  - **A length is checked before anything is read,** a string's too: it is not above the capacity, the bytes can exist, and the first and the last item can be read. Else the value is `not known`.
    A variable not set yet can pass that by chance.
  - An enum's text stops at the seventh enum inside one another, as a chain has no end of its own.
  - **A real run on 2026-12-30** with a small Rust program, Rust 1.96.0 and the `lldb-dap` of Xcode 27.3 (LLDB 2103.0.37.1), showed each of these rows as written here, a list of a million items too. A `Vec` and a `String`
    not set yet were `not known`, and showed their values once they were set. The slowest answer with values took 0.06 s. Other versions were not tried.
- **An `OsString`, a `PathBuf` and a `&Path`** show as a `String` does, with the same check of the length. A second real run on 2026-12-30, with the same Rust and Xcode, showed each with a text, empty, with 5,000 bytes and with a byte that is not UTF-8, and `not known` for a length that cannot be. One that was not set yet showed a lone `"`.
- **A zero byte in a string or a path shows as `\0`** (the author, 2026-12-30), in a list's row too, so that no text ends there unseen. A backslash and a `0` in the text read the same. A real run on 2026-12-31 showed it in each of these kinds.
- **A Rust call shows by its name in the code,** `shop::main` and `shop::main::{{closure}}`, without the hash that `rustc` adds. oso still tells calls apart by the whole name.

**The test at the cursor** (step 3; the author, 2026-12-30, for the last four points), in Rust alone:

- `debug-test-at-point`, `C-c b t`, takes the test that `run-test-at-point` would run (ADR 0361) and makes a line of it, `cargo test --lib -- a::tests::adds --exact --include-ignored`. `debug` takes
  such a line typed too. `cargo test --no-run` builds it, and the one program of tests that cargo names runs that test alone, one thread at a time.
- Where a file below `src/` can be in the library or in `src/main.rs`, the one that declares its module is taken. If both do or neither does, it is the library, and the output says so.
- The program gets `CARGO_MANIFEST_DIR`, as cargo gives it. So does the program of a `cargo run`.
- It stops at breakpoints alone, and with none set oso says so.
- A test marked `#[ignore]` runs, as the person asked for it.
- The line shows before it runs the first time in a project. That is once for running tests with cargo and debugging them together.

The text for `security.md`, each start of a process, and the file for breakpoints go to the author when they are written.

### Steps

1. The messages (`oso-dap`), breakpoints that follow edits, the session's threads against a stand-in adapter, the marks and
   the list, the start with the build the person names and the steps, then the window: first the calls, then the variables. Together
   these are the first milestone. After it, the names by which the person hands a stop to an agent.
2. Rust: the build and the program found by oso, and its values shown well.
3. A test at the cursor, over ADR 0361's.
4. Kept breakpoints and the settings. Done (2026-12-30).
5. Expressions and conditions. Done (2026-12-31).
6. Values at the lines' ends. Done (2026-12-31). Then a stop on a panic or an exception (the author, 2026-12-31). Done (2026-12-31).
7. Go, Python, a program in a terminal of oso's, JavaScript and TypeScript, Dart and Flutter, Swift's tests, Ruby,
   attaching to a process, Java and Kotlin.

### An adapter that connects to oso

Delve, Go's debugger, speaks over a socket alone. It can be told to connect to its client, so oso listens for it, and it opens no port for oso. The way in was built before Go.

- **The socket is `<pid>-debug-<n>.sock`,** mode `0600`, in the private directory of oso's other sockets (ADR 0032); `n` is the session's number. It is there from just before the adapter starts until the adapter has
  connected, and for 60 s at most. `oso-dap`'s `session/calling.rs` is the one new place that may listen in that directory (`crates/oso/tests/architecture/listening.rs`).
- **The check counts, not the path.** The adapter gets the path as an argument, which every program of the user can read in the system's list. So as soon as a connection is taken, oso asks the system who is at the other
  end: it must run as the same user, and be the adapter that oso started or a process below it, as a wrapper script may stand between. One that is gone by then is refused. oso has not reaped the adapter at that time, so
  its number is no other process's.
- **A foreign connection is closed unread, and oso waits on.** It has to: an oso that removes old files knocks on every socket there. After each knock comes a pause of 10 ms, and the 60 s run on whatever comes.
- **Once the adapter is in, nobody listens** and the file is gone. After a crash of oso in that moment the file stays until an oso next removes old files.
- **What the adapter writes to its own streams** is shown as the program's output, as the program has the same streams, and the last lines of its error stream are kept as before.
- **On Windows, and where the system does not name the process at the other end,** such an adapter does not start, and oso says so. No port is opened instead.
- **A path too long for a socket,** some 104 bytes, is said with its length, and that a shorter `TMPDIR` helps.

### Go, by delve

- **A Go program is named as in a shell** (the author, 2026-12-31): `go run ./cmd/shop --port 80`, as a Rust one is with `cargo run`. `cd DIRECTORY &&` may stand before it.
- **oso builds, delve does not.** `go build -o FILE '-gcflags=all=-N -l' -buildvcs=false` runs as a run of oso's, as cargo's build does, so its errors can be gone to and `k` ends it. Delve gets the finished program (`mode: exec`). Nothing is
  optimized away, as when delve builds one itself. `go build` would also start git in the project to stamp the program with its version, and fail where git does. `go run` stamps none, so oso's build does not either.
- **The program goes into oso's own directory,** `debug/go/<pid>-<n>/`, and not into the project. It is private and checked as every such directory of oso's. It goes with its session, and one left by a crash goes at the next start of a Go
  program, if its process is gone. Only files in a directory of exactly that name are removed, no directory in it.
- **Flags before the package:** `-race`, `-tags` with letters, digits, `_` and `.`, and `-mod=mod`, `readonly` or `vendor`. Any other is refused by name, as `-exec`, `-toolexec` and `-ldflags` can name programs to run, and `-overlay` and `-modfile`
  other files. The package is `.` or one below, or the files of one directory. One of another module would be fetched, so it is refused.
- **The test at the cursor** goes as in Rust: its line, `go test -run '^TestAdd$' ./cart`, shows the first time in a project and can be typed too. `go test -c -o FILE` builds it, and the program runs with `-test.v` in the directory of its package, as
  `go test` has it. How it did is read from Go's own words, or from the code it ended with where what the test printed hides them. `-run` and `-v` may stand there too, also after the package, and `-args` before the program's own. Several packages are refused.
- **What Go's own settings say holds,** as with cargo's: `go env -w` writes the person's own file, which the project cannot. The shell's `GOFLAGS` does not reach the build, unless the person names it in `[terminal] env`. A build may fetch
  modules, and a newer Go that `go.mod` asks for, as in the terminal.
- **It stops at a panic from the start** (the author, 2026-12-31), and `C-c b p` turns that off. Only one that ends the program counts, as delve has no filter for one that the program recovers from. Fatal errors of the runtime count too, as where
  every goroutine waits. The window shows the panic's words, which Go prints only as the program goes on. Delve stops at both unless it is told not to, so oso tells it at each start.
- **A look at a value has rules of its own here.** By its source delve calls a function for a text that begins with `call`, in a look too, and takes one that begins with `dlv` as a command to itself. So a look with either is not
  sent, nor one with a `(` after a name, a `]`, a `)` or a `}`, or with a comment, which could hide one. A text with `dlv` goes in no way at all. Delve's own names for the parts of a value, `(*cart).items` and `shape.(data)`, go.
  Delve itself also refuses a call that has no `call` before it, as the trial showed, which is a second fence. `C-c b x` may call functions, as before.
- **On a Mac delve opens a port of its own,** on 127.0.0.1, as each program starts: it runs Apple's `debugserver`, which connects back to it there, and closes the port at the first connection. That is between those two. oso opens none, and
  neither sees nor checks that connection.
- **Delve makes a settings file of its own** in the person's home, `~/.dlv/config.yml` on a Mac, if there is none. oso does not keep it from that: with `XDG_CONFIG_HOME` set it would move one that is there. It also counts its use in the directory of Go's telemetry in the home, as `go` itself does. By Go's rules nothing of that is sent
  unless the person turned it on.
- **Where delve is:** `[debug] dlv`, else `PATH` without the project, else Go's directory for programs. oso installs none.
- **Delve names no thread for a fatal error,** as the protocol allows. Then oso takes the one that the adapter marks in its list, else the first. Where an adapter gives no calls at all, the window says all the same that the program stands, and why.
- **Tried with delve 1.28.0 and Go 1.27.1 on a Mac** (2027-01-01, twelve starts). Seen: values and their parts, a look at `form.(data).side`, a function called by `C-c b x` with `call` and refused without, a stop at the panic that ends the program with its words and none at one that it recovers from, a deadlock with its words and its line,
  another goroutine's calls, a running program stopped by `z` and going on by `c`, and the end by `k`. When oso itself was killed, delve,
  `debugserver` and the program ended by themselves within half a second, and the next start removed the directory. The test that passes and the one that fails were told so. Delve listed 1,019 of 1,500 goroutines. No password was asked for.
  At first oso showed nothing at the deadlock, as delve names no thread for it. That was mended, and a second run the same day showed it. On Linux only stand-ins ran.

### Python, by debugpy

- **A Python program is named as in a shell:** `python main.py --port 80` or `python -m shop`, also as `python3` and with `cd DIRECTORY &&` before it. Nothing is built, and no command is asked for. Files that are not saved are asked about first, as before a run.
- **The project's own Python runs it,** found as for its tests ([ADR 0361](0361-running-builds-and-tests.md)): its `.venv`, for a worktree with none the main repository's, else `python3` on `PATH`. One in `.venv` that fails a check is a reason why nothing starts, and no other takes its place.
- **Python's own flags:** `-X dev`, `-W` with a filter, `-B`, `-O`, `-OO`, `-u` and `-b`. Any other is refused by name: `-c` holds a program, `-i` waits for keys. The file is a `.py` below the root, links followed, and a module a dotted name.
- **debugpy speaks over its standard streams,** as LLDB's adapter does, so oso opens nothing for it. It opens ports of its own on 127.0.0.1, in which oso has no part.
- **Showing values runs code of the program** (the author, 2027-01-01), as with every debugger of Python's. debugpy is in the program itself and asks its Python: a value of a class shows by its `__repr__`, at each stop, and opening one reads its attributes and so runs its properties. The user's page says so. Numbers, texts and
  lists of them run nothing.
- **A look is a way of names, fields and indexes and nothing else** (the author, 2027-01-01: no call). debugpy would work out any text, and a call can hide in one, as in `f"{f()}"`. So oso says what may go and not what may not. A field can still be a property. `C-c b x` may call, as before.
- **It stops from the start at an exception that nothing catches** (the author, 2027-01-01), and `C-c b p` turns that off. The window shows its class and its text, `KeyError: 'tea'`. It does not stop at one that is only raised, as Python raises many as it works.
- **The variables of `[debug.projects] env` go with the adapter's environment** (the author, 2027-01-01), which the program gets, and in no message. So the adapter has them too.
- **Two time limits of debugpy's own are set** by variables that it alone reads. Without the first, opening a value that takes over 3 s lets the program's other threads run on while it seems to stand; oso turns that off. An expression by `C-c b x` is broken off after 10 s, where Python can be.
- **Programs that it starts are not debugged** and run as ever: oso takes no further session.
- **Where debugpy is:** `[debug] debugpy`, the program `debugpy-adapter`, else `PATH` without the project, else `~/.local/bin`. One in the project's own environment is not taken, as no adapter is a file of a project. The program's Python needs no debugpy. oso installs none.
- **Values stand behind the line where the program stands alone,** as debugpy does not say where a name is set.
- **The test at the cursor** goes as in Rust and Go: its line, `python -m pytest -s tests/test_cart.py::test_adds` or `python -m unittest -v tests.test_cart.Cart.test_adds`, as `C-c c t` has it, shows the first time in a project and can be typed too. `-s` has pytest pass on at once what the test prints. Nothing is built.
  How it did is read from the tool's own words. What runs the tests catches every exception, so here the program also stops at one that the project's own code lets go (the author, 2027-01-01). debugpy calls that filter `userUnhandled`. It writes a remark of its own behind the class and the call's name there, which oso leaves out, as it pushed the exception's text out of view.
  In the trial below a test that passes, one that fails and one that expects an exception went as they should with pytest 9.2.0, and one that fails with unittest.
  **A test that is skipped or expected to fail says so by an exception,** and the program goes on at it with no key (the author, 2027-01-01), by the class's whole name: pytest's `Skipped` and `XFailed`, unittest's `SkipTest`. debugpy has no setting for that, and gives the name without its module, so a class of the project's own with such a name is passed by too.
  Only in a test at the cursor, and never at a breakpoint or while a pause by `z` is waited for. Of the three only `Skipped` was seen with the real one, before oso went on at it.
- **`uv run` and `poetry run`** are typed as in a shell too (the author, 2027-01-01): `uv run main.py`, `uv run python main.py`, `uv run -m shop`, `uv run pytest …`, and with `poetry run` those with `python` or `pytest`.
  - **The tool makes the environment ready and says its Python, and then debugpy starts the program with that one.** The tool does not start it, as it would stand between the two, and debugpy would have to be in the project's environment. oso runs the tool with the person's own flags and, in the program's place, a line by which Python says where it is. It is a run as a build is: seen, ended by `k`, only in a trusted project, and nothing starts if it fails.
  - **So uv does each time what `uv run` does** (the author, 2027-01-01): it may fetch packages or a Python, change `uv.lock` and the environment, and run what packages run as they are built. oso adds no `--locked`. Poetry installs nothing.
  - **A file with its own list of packages,** `# /// script`, has an environment of its own (the author, 2027-01-01): oso runs `uv sync --script FILE --inexact` and then `uv python find --script FILE`. As in uv only `uv run FILE` does so; with a `python` before the file, and in Poetry, the list is not used, and the output says so.
  - Of uv's flags `--locked`, `--frozen`, `--no-sync`, `--offline`, `--no-dev`, `--all-extras`, `--all-groups`, `--no-python-downloads`, `--extra`, `--group` and `--package` go on. Any other is refused by name, as it can name another program, file, place or server, and so is a command of the project's, as in `uv run serve`.
  - The program gets `VIRTUAL_ENV` and the environment's programs first in its `PATH`, in the message that starts it. The adapter does not, as it is no part of that environment.
  - Both are looked for on `PATH` without the project, and then in `~/.local/bin`: for zsh uv's own installer names that place in `.zshrc` alone, which the login shell of an app that the Dock starts does not read.
  - **Tried with uv 0.11.21, Python 3.14.6 and debugpy 1.8.23 on a Mac** (2027-01-01), with a small project of our own and without a network. uv alone: the path is the last line and nothing follows it, `uv run FILE` takes the very Python that `uv python find --script` names, and a missing package, a missing Python or an old lock with `--locked` ends it with its own words.
    By oso's own keys: a program of the project, a file with its own list, and that file by `uv run python` each stopped at their exception in the right environment, and an old lock started nothing. Nothing was left running.
    Not tried: a fetch from the network, packages that are built, Linux and other versions.
  - **Python 3.15.2 was tried once more on its own** (2027-01-01), as uv takes the newest Python by itself: a stop at a breakpoint, a dictionary and an object that showed and opened, the stop at the exception that nothing catches, and the end by the key. Tests, steps and several threads were not tried with it, and debugpy's adapter itself ran with 3.14.6.
  - **Not tried with a real Poetry** (the author, 2027-01-01). This is from its source, and seen with a stand-in only.
- **Tried with debugpy 1.8.23 and Python 3.14.6 on a Mac** (2027-01-01), by oso's own keys with small programs of our own. Seen: the flags and arguments as typed; values, their parts and another thread's calls; a stop in `-m shop` and by `z`; the stop at the `KeyError` that nothing catches, and none at one that is caught; a variable of `env`, whose value stood in no message and not in oso's log.
  - **Code that ran to show values:** at one stop, with its values opened and a few looks and expressions, a class's `__repr__` ran 4 times and its property 8 times.
  - No look with a call went out. An expression that takes for ever was broken off after 10 s.
  - **A `__repr__` that never ends** left oso's keys working. `C-c b k` ended the program then after 10 s, as debugpy did not answer and oso waits before it ends both itself.
  - Nothing was left running after `C-c b k`, nor after oso itself was killed.
  - Not tried: Linux, other versions, and programs that start others.

### A program in a terminal

A program under the debugger has no input, and what it prints comes as messages. One that asks a question, reads single keys or draws on the screen needs a terminal. What follows was decided by the author on 2027-01-01, but for how the program is
started, which the trials of that day decided. **Built for LLDB's languages on macOS, and for Python.** What follows is LLDB's where it speaks of an attach or of signals; Python's part is at the end.

- **`C-c b D` always starts the program in a terminal.** It asks as `C-c b d` does. oso remembers the line for its project until oso ends, so `C-c b d` starts it there again and says so. `C-u C-c b d` starts it without one, and then that is remembered.
- **oso starts the program itself, and the adapter attaches to it.** The program is oso's own child in the terminal, left halted by the system before its first instruction. The adapter gets its number, places the breakpoints and sets it going, so it stops before `main` too, and at no stop of oso's.
  The adapter asks oso for nothing, and what an adapter may do stays as it is.
- **The author's first answer of that day was another:** to let an adapter ask for one command, by which it starts its own helper in the terminal. It was built, and replaced on the same day: Xcode's `lldb-dap` could not attach to its own helper. Most likely macOS lets no debugger attach to that program of Apple's.
- **The program's number stays its own:** oso does not ask for its end before the adapter has answered, so the system gives the number to no other process. For a session that never lets go this has a bound, 60 s after the program's end.
- **It stands where the output stands,** beside the code, as `*debug terminal: PROJECT*`. The person goes there as to any window. At a stop the keyboard comes back to the code, as the next keys are the debugger's.
  The debugger's window opens at the first stop here too, below the code, where `C-c b v` puts it beside a terminal. It takes the place of no terminal, this one neither.
- **A program is told its terminal's new size only when that does no harm.** macOS tells it by a signal, and with a debugger there that did two things in the trials of 2027-01-01 and 02:
  - **A program with no handler for it lost its input:** the system breaks off a read of a traced program at any signal that it does not handle, also at one that it would ignore. C's library takes that for the end. So such a program is not told until it has a handler, which is looked at four times a second, or until another
    group has the terminal's foreground, such as an editor that a shell started, as the signal goes there then. Until it is told it has the size of before, also if it asks for it. One that runs a child in its own group is not told either, and nor is the child.
  - **A program that stood at a breakpoint stood there once more after `c`,** as its handler runs first and comes back to the same place. So none is told while it stands, and for 0.3 s after it goes on.
  - What oso draws follows the window at once all the same: a line that is too long wraps, as with any program that does not listen.
- **At `^C` LLDB stops the program, and the program never gets it** (the author, 2027-01-01). In raw mode it is a key as any other. So a program's own answer to `^C` cannot be tried there.
  By an issue of LLVM's ([31497](https://github.com/llvm/llvm-project/issues/31497), closed as nothing that a debugger can control) a stop by `^C` or by `C-c b z` also breaks off a read of a program with no handler, so one that waits for a line then can take it for the end of its input.
- **The last screen stays** until the next start in the project takes its place. Closing the terminal ends the program.
- **Agents never read it,** and `terminal-allow-agent-read` says no there: what it shows belongs to a program under the debugger.
- **It belongs to the session.** A restart of oso does not carry it, and the question before an exit names the program once. The session ends the program as what the adapter started: it is hung up, asked, and then killed.
- **A Python program is the adapter's to start, as without a terminal** (the author, 2027-01-02). oso opens a terminal with nothing in it. debugpy's option `debugLauncherPython` names what runs its launcher, and there oso names a small file of its own. The adapter starts that file with its launcher's path and words.
  The file begins a session of its own, makes oso's terminal its controlling one, and becomes the project's Python, which runs the launcher. So keys, `^C` and a new size reach the program as in any terminal, and the adapter asks oso for nothing.
  - **The file is a shell script with a few lines of Python in it,** as the adapter must be able to start it. Another option, `debugLauncherPath`, replaces the launcher's own path, so a file named there could not know where the launcher is.
  - It is written anew for each start, in a private directory of oso's, where nothing may be yet. Just before the adapter starts it must still be as written, no link and with no second name. It goes as soon as the adapter says that the program runs, and its directory with the session.
  - It gets the real Python and the terminal's name as two variables, and takes both out before anything else runs. So the program has neither.
  - With `redirectOutput` off the program writes to the terminal and not by way of the adapter, so it sees a terminal there.
  - A Python that is a script before the real one, as some version managers put there, works too. If the lines cannot have the terminal they run nothing, and a Python older than 3.4 ends too, as it does not know `-I`. What they say then stands in the terminal, as the file sends its errors there: by debugpy's source its adapter drops them. The adapter gives up only after 60 s, saying that its launcher did not connect.
  - **At `^C` the program gets it,** as Python has it (the author, 2027-01-02). If nothing catches it, Python ends the program with its traceback, and the debugger does not stop there.
  - **Once its terminal is closed the program is gone at once,** but debugpy answers no more. So the session is over only after 10 s: oso waits 5 s for the answer and 5 s for debugpy's own end, and then ends it.
  - **Tried by oso itself with debugpy 1.8.23 and Python 3.14.6** on macOS on 2027-01-02, by its own keys, seven starts of small programs: typed lines, which went on after a breakpoint and after a new size; single keys and a whole screen; `^C` with and without an answer to it; an exception that nothing catches; a program that starts another; and each end. Nothing printed came by the
    adapter, and it asked oso for nothing. Nothing was left, and with oso killed all was gone within 0.3 s. Not tried: Linux, `uv run`, `poetry run`, a module, and pyenv, of whose kind only a script before the real Python was run.
- **Not yet:** Linux for LLDB's languages, where a program is halted in another way; Go. Each is looked at anew. Tests stay without a terminal, as their words are read.
- **Tried by a script on 2027-01-01,** eleven starts of Xcode's `lldb-dap` with small programs of our own, oso having no part: breakpoints before anything runs and during a read, lines and single keys, the size and a new one, oso's formatter for Objective-C, the stop at an exception, a program
  that allows no debugger, and each end. A terminal's device as the program's input, LLDB starting it, took lines and keys too, but neither `^C` nor a new size reached the program.
- **Tried by oso itself with Xcode's `lldb-dap`** on 2027-01-01 and 02, by its own keys, eight starts of small programs: one in Rust with its values, the stop at a panic and 200,000 lines at once; one in C that draws on the whole screen; one that reads lines, which read on after a breakpoint and after a new size; one that allows no
  debugger. `^C` brings the keyboard to the code. Nothing was left after the program's own end, `C-c b k`, its terminal's end and oso's. Two faults of oso's with the size showed on the way and are mended above. A pause by `C-c b z` while a program waited did end its input. With oso killed the adapter and the program had ended by themselves about 20 s later.

## Consequences

- A debugger runs a project's code with the person's rights, an agent's code too, as a run does. `security.md` says so.
- macOS may ask for an administrator's password the first time in a login session. oso can neither answer nor hide it.
- An installed oso cannot be debugged ([ADR 0205](0205-developer-id-signing-and-notarization.md)); a dev build can.
- A line cut and put back elsewhere does not take its breakpoint along, and an undone deletion leaves it on the line below.
- **A trial on 2026-12-28,** one run of each case, with `lldb-dap` of Xcode's LLDB 2103.0.37.1 and Rust 1.96.0, on an Apple silicon Mac:
  - C and Swift showed their variables well. Rust's `String`, `Vec`, `HashMap` and `Option<Box<T>>` did with the toolchain's own formatters,
    and not without them.
  - **Those formatters showed some Rust enums as another variant,** as LLDB cuts the numbers that tell the variants apart. No value of an
    enum is shown through them; the Rust step says what is shown instead.
  - After a disconnect, a closed input, `SIGTERM` and `SIGKILL`, neither the program nor `debugserver` was left. The programs were small
    and started no others, so oso still looks for what is left.
  - macOS asked for a password, as its developer mode was off.
  - A line can hold two places to stop, as a Swift line with a closure does, so a step may stay on the line.
- **A second trial, on 2026-12-29,** by oso itself with a small C program: steps, the program's own end and `debug-quit` left nothing.
  A quit of oso, which then signalled the adapter, `debugserver` and the program at once, left the program's entry, dead
  but never waited for, twice in two cases. At a breakpoint the program also died of the breakpoint, with a crash report. That the
  debugger was gone before it let go of the program is read from oso's code, not proven, so a quit now asks first.
- **A third trial, on 2026-12-29,** by oso itself with a C program in which three threads wait for a signal: nine starts, on the same Mac.
  - With another thread's variables asked for as oso did until then, the program hung after `continue` in 3 of 3 starts: two of the threads never
    got the signal, which had been sent. With the question kept from LLDB, it hung in 0 of 3. With the question asked and
    `target.prefer-dynamic-value no-dynamic-values` set, it hung in 0 of 3, and the thread's variables showed as well.
  - The likely reason is that LLDB lets the program run for a moment to learn a value's real type. The number of signals that LLDB counted fits that, but
    it was not seen directly. Other programs were not tried.
  - What the setting costs in C++, Objective-C and Swift, the trial of values behind lines says (2026-12-31, below).
- **A trial of oso's formatter for enums, on 2026-12-29,** with a Rust program of 50 values, Rust 1.96.0 and Xcode's `lldb-dap`, on the same Mac: 49 were
  right, none was wrong, and one was "not known": a variant numbered -1 in an enum of `repr(i32)`, which LLDB names by another number than it holds. With the
  one for enums left out, every enum was "(an enum)". A `u8` in an enum shows as a character, `First('\x01')`. Other versions were not tried.
- **A trial on 2026-12-30,** by oso itself with a small Rust program, was the first of the formatters together with that setting: all six enums showed as raw values,
  `shop::Answer @ 0x…`, and a `Vec` opened to its raw parts. A `String` and a `Vec`'s length showed well. In LLDB's public source the setting also turns off the parts that formatters
  give to the variables of a call. That fits what was seen.
- **A second trial on 2026-12-30** tried the text that oso's file gives itself, with Rust 1.96.0 and Xcode's `lldb-dap`, on the same Mac. In oso's own window and in a program of
  57 values no variant was wrong and none was raw. The variant numbered -1 was "not known", as before. `&Shape` and `Box<Shape>` showed the text of the enum after their address.
  - Without the setting a `Vec` opened to its items and an enum to its variant's parts. 20 starts of a Rust program with seven waiting threads did not hang then, and neither did 3 with
    it. **That does not show that Rust can do without the setting:** the C program that hung before was to hang in this trial too, and did not, as the trial never asked for its waiting threads.
- **LLDB answers the first `threads` with a list from before the program ran on.** Until 2026-12-30 oso asked first at the first stop, so that stop showed one thread, in every
  recorded start with more. oso now asks once right behind `configurationDone` and uses that list only to pause before any stop. A start by oso itself of a small C
  program with four threads showed all four at the first stop, with Xcode's `lldb-dap`, on 2026-12-30. Other versions were not tried.
- **A trial of the settings on 2026-12-31,** by oso itself with two small C programs and one in Rust, one start each, with Rust 1.96.0 and Xcode's `lldb-dap` (LLDB 2103.0.37.1), named by the setting:
  - The named adapter ran, and the one that oso would have found did not. The variable of `env` was in the message that starts the program and in no argument or variable of the adapter. Both C programs
    said that they had its value. With `real-types` LLDB was not told to keep to declared types, and the output held the warning; without it, it was the other way round.
  - A breakpoint kept over oso's end, in a file that got a line on top meanwhile, stopped at the line of its text.
  - **The Rust program never came to say that it had the variable:** its breakpoint's line held a closure and so two places to stop, and the trial went on from the first alone. At the second, LLDB showed
    the value in the program. So its end by itself was not seen either.
  - Not tried: an `lldb-dap` other than Xcode's, C++ and Swift, and what `real-types` gains or whether it is safe.
- An exit during a debugging session can take a second longer.
- A file written with the same time, size and identity as before is taken for the same, as a save takes it.
- **A trial on 2026-12-31** of texts sent to LLDB, 23 starts of small programs of our own in C and Rust, with Rust 1.96.0 and Xcode's `lldb-dap` (LLDB 2103.0.37.1), on the same Mac. oso itself was not part of it.
  - A look ran nothing: the programs' own counts of calls stayed at 0, and each text with a call was refused. It read names, fields and indexes, and in C a field through a pointer. In Rust `lent.count` was refused where `lent` is a reference.
  - Worked out, all 12 texts were right in C, calls among them. In Rust sums, comparisons and a plain function were; methods, and a string compared with a text, were not.
  - Conditions, in C and in Rust: a plain one took 4 to 5 ms a pass and one that calls a function 6 to 8 ms, each over 778 passes and with the start in it. One that could not be worked out stopped the program at the first pass, with LLDB's words behind the stop.
  - 0 of 10 programs with waiting threads hung after an expression that calls a function, and 0 of 3 without one. That is too few to rule it out, and other programs were not tried.
- **A second trial on 2026-12-31,** of oso itself by its own keys, with one small program in C++ and one in Rust, both our own, and the same LLDB and Rust on the same Mac. The adapter was started three times.
  - The looks ran nothing: each program counted its own calls, and the count at its end was 1, from the one expression, after 94 looks in C++ and 109 in Rust. Among them was a name behind an `operator->` and one behind a `Deref`, which are functions: LLDB refused both.
  - `lent.count` and `deep.cart.count` in Rust, through one reference and two, were right and stood as written. `texts::rings()`, a function by its path, was worked out, and its row was dim after a step. A method that is not there was `not known`, with LLDB's reason.
  - From a stop until all was there took 4 ms without looks and 5 ms with ten in C++, 6 ms and 14 ms in Rust, each the median of six steps.
  - **An expression that never ends was given up by LLDB itself after 0.7 s,** with the program put back as it was, by its words. So what the window says of a long one, and `C-c b k` while it runs, were shown with a stand-in only.
    The third trial says more of it.
  - Not tried: Swift and Objective-C, other versions, and an optimised build.
- **A third trial on 2026-12-31,** of conditions and long expressions, by oso's own keys with one small C++ program of our own, and the same LLDB on the same Mac. The adapter was started five times.
  - The program stopped at the wanted passes of a line and at no other: 500, 1,500, 1,520, 1,521, and in another start 0 and 3. The condition was changed at a stop each time, and taken away once.
  - A plain condition took 4.0 ms a pass, over 1,000 passes. One that calls a function called it once a pass, and took 15 ms over only 20 passes, with what comes once in it.
  - One that could not be worked out stopped the program at the first pass. LLDB's words came right behind the stop, and the window said `the condition could not be worked out`.
  - **LLDB gave up every long expression after 0.74 s:** one of 1.5 s with one thread, the same with a second thread that waits, and one without an end. It said `interrupted: breakpoint 1.1` each time. The program took a step after the two of 1.5 s; after the third none was asked for. oso sent nothing meanwhile. Why is not known.
    The first trial does not speak against it, as this text once said: its function of 1.5 s was one single sleep, and the starts that called it five times took only 0.6 s a call longer than those with a quick one. A sleep that LLDB cut short would do that; it was not looked at.
  - So an expression that runs longer than that was seen in no trial, and the row after 5 s and `C-c b k` meanwhile are still shown with a stand-in only.
  - Not tried: a condition in Rust by oso's own keys, one that takes long, and a long expression where the program stands after a step.
- **A trial of values behind lines on 2026-12-31,** by oso's own keys with one program in C++ and one in Rust, both small and our own, and the same LLDB and Rust on the same Mac. The adapter was started twice.
  - At all ten stops each variable that was set had its value and its declaring line. In C++ a `sum` in an inner block and the `sum` it hides, and in Rust two `let part` of one block, each stood at their own lines, and the line where the program stood had the inner one, or the later one.
  - A `part` in a loop that had ended was not listed. One not set yet was, in C++, with a value by chance, and showed at no line.
  - All of it was there 5 to 31 ms after a stop. Also in a file that was closed as the program stopped in it.
- **What the setting costs was tried in the same run,** by a script that started the adapter once with it and once without it for each of three small programs of our own.
  - **C++ and Objective-C:** a pointer to a base type shows that type's parts, not those of the type it really is, and an `id` none. A `std::vector`, an `NSArray` and an `NSDictionary` say how many items they have, and open to raw parts and not to the items.
  - **Swift:** the same, and in a function for any type the values show as an address alone. An `Any` and a value known by a protocol show raw parts. A `String`, an `Array` and an optional show well in their row.
  - Not tried: whether these programs, or others in these languages, would hang without the setting. They had no waiting threads.
- **In that run LLDB stopped a Rust program at each of four panics** by a breakpoint on `rust_panic`: one that is caught, one of the library's own, one that is resumed, and the last. The first three calls or more were the library's, and the message was printed before, but for the resumed one, which has none.
  It stopped in C++, Objective-C and Swift where an exception was thrown, by the filter it offers for each.
- **A trial of the stops at a panic and an exception on 2026-12-31,** by oso's own keys, with one small program in Rust and one in C++, both our own with three threads that wait, and the same LLDB on the same Mac.
  - The window said `stopped  a panic` at a panic that is caught and at the last one, each at our own line, with the library's calls before it in one row. It said `stopped  an exception is thrown` at a throw in C++, once `C-c b p` had turned that on. A waiting thread's variables were looked at, and both programs went on to their ends with all their threads.
  - In Objective-C, Swift and C no breakpoint for a panic was asked for.
  - The exceptions of Objective-C and the errors of Swift were seen in oso on 2027-01-01, by its own keys: each stopped the program on the line that throws, and the window said "an exception is thrown".
- **In the same trial `RET` opened lists by a look at their names,** with a program each in C++, Rust, Objective-C and Swift.
  - All 16 lists tried in C++, Rust and Swift opened to their items, those in a struct too. In a C++ map and a Swift dictionary an item's row shows only its type, or its type and address.
  - All four in Objective-C opened to as many items as they have. The items of an `NSArray`, an `NSMutableArray` and an `NSSet` showed as addresses, and that of an `NSDictionary` as `__lldb_autogen_nspair`.
  - A C++ list whose name an inner one hides opened to raw parts, as decided.
  - Only looks were sent, and no expression. Each was answered within 4 ms. After them, and once a waiting thread's variables were shown, all four programs, and one in C, went on to their ends.
  - **LLDB may run something of its own in an Objective-C program as its values first show.** It counted 18 stops there, and 15 in C and in Swift with as many breakpoints reached, and that first showing took a second. The trial before had such a surplus too, without any look. So it does not come from `RET` on a list. What it is was not looked at.
    **A trial of 2027-01-01 with LLDB's own log shows that it does:** it runs functions of its own in the program to learn its classes (`__lldb_apple_objc_v2_get_dynamic_class_info3`, and one for the system's), as the text of an Objective-C list shows, with oso's setting too. None of the program's own code was named. In seven starts the program's waiting threads all went on to the end.
  - **Without the setting** a script started the C program three times and the Swift one five times, and none hung. As the C program did not hang either, this does not show that Swift can do without the setting.
- **While macOS asks for the password, LLDB says nothing.** In a first try after a restart of the Mac the window stood unseen for more than two minutes, and in that time LLDB neither started the program nor said why.

## Alternatives considered

- **Driving each debugger by its own command line.** Each has its own output to read, and that changes with versions.
- **A debugger of oso's own.** Far more code, with rights oso does not have or want.
- **The protocol inside `oso-lsp`.** No new crate, but a name that says something else, and one crate with two protocols.
- **The protocol in `oso`.** The tip crate would grow by thousands of lines, and its build with it.
- **Reading a project's own list of what to debug.** Handy where one exists, but a repository would then say what starts.
- **Comparing the two texts by lines** to find a line as built, as a run's places are found. It takes a thread and a time
  limit, and the edits are known already. A run still compares, as it also meets files that were not open.
- **Sending the nearest line** when the line itself is not known. The program would stop where the person did not ask.
- **Emacs's own keys, or function keys.** Each step is two chords, or needs `fn` on a laptop.
- **The window below the code, or none.** Fewer lines of code in view, or a stack that is not.
- **Going to the stopped line by itself.** The screen would change while the person reads or types.
- **Values as the cursor rests.** An expression can call a function of the program, so a look could run code.
- **A system program between oso and a socket.** One more process, and nobody checks who is at the other end.
- **The stack for agents.** Names of files and functions go out, and it is one more permission to keep.
- **A breakpoint kept as an offset.** Simple, but a file read again is one edit, which would move every breakpoint in it.
