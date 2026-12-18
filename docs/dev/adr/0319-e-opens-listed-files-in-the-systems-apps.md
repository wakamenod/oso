# 0319. `E` in a listing opens files in the system's apps

- Status: Accepted (the author, 2026-12-15, through the orchestrator): Q1 (d), Q2 (a), Q3 (a),
  Q4 (a), Q5 (a) as reshaped by Q1 (d), Q6 (a), Q7 (a), Q8 (a) and (b), both in this PR
- Date: 2026-12-15 (refreshed against main on 2026-12-18)

## Context

A dired listing ([ADR 0134](0134-a-directory-editor.md)) opens a file in oso (`RET`, `o`,
`C-o`) and an HTML file in oso's browser (`W`, [ADR 0206](0206-a-browser-in-a-pane-through-cef.md),
"A listed file in a page: `W`"). Nothing in it hands a file to the app the system would pick:
a spreadsheet to its spreadsheet app, a video to its player, a folder to the system's file
manager. The author asked for it.

What exists:

- **ADR 0249** opens a PDF in the system's viewer from pdf-view-mode's `C-c C-o`, on Linux and
  Windows. Its opener, `oso_platform::process::open_file_in_viewer`, takes the path made
  canonical (a link followed to where it leads), refuses a path with a control character (and
  on Windows `"`, `,` and a UNC path), and opens only a regular file whose name ends in `.pdf`,
  because the system's opener picks the app by the name. The tool is `/usr/bin/open` on macOS,
  `xdg-open` from `PATH` elsewhere on Unix and `explorer.exe` in `SYSTEMROOT` on Windows; it is
  spawned as every child is, a program with its arguments and no shell, its input closed and
  its output dropped, and its argument is kept out of the spawn line. `C-c C-o` is `Person`.
  The host checks and spawns on a thread of its own and waits for the opener up to 2 s
  (`app/opener.rs`), then says `Opened NAME`, `Opening NAME` or why not.
- **The openers guard** (`crates/oso/tests/architecture/openers.rs`) lists each opener and the
  one file that may call it, once; a new opener needs an ADR.
- **`W`** checks the row from the listing's row table on the UI thread (header, `.`, `..`,
  directories, names and listings that may hold secrets), then on a thread of its own checks
  that the directory is still the one listed, follows the row through its links and checks the
  file's kind and name again.
- **What an operation acts on** (ADR 0134): the marked rows; with none, the rows of the
  window's cursors or a region; a count `N` takes the next `N` rows; `.` and `..` never.
- **Questions** ([ADR 0072](0072-floating-windows-the-minibuffer-and-questions.md)): a command leaves a question
  (`Editor::ask_with`) whose `y` runs a command of its own, which checks again before anything
  happens, as `D`'s and the overwrite question's do (`app/dired/ops.rs`).
- **`M-!` and `M-&`** ([ADR 0261](0261-shell-command-and-async-shell-command.md)) run a shell
  command the person types, from a listing's directory among others; they are global keys, not
  the listing's. No key of the listing's own starts a process yet.
- `E` is free in a listing.

The system's opener runs whatever app the file's type names, and some types are programs: a
`.app` or `.command` on macOS, a `.desktop` file or an executable script on Linux, `.exe`,
`.bat`, `.lnk` or `.url` on Windows. On macOS an executable file with no extension opens in a
terminal and runs. The hard rule that opening a file executes nothing holds for oso's own
opening; `E` is the person asking the system to open something, so what it may hand over is a
rule of its own, as ADR 0249's is.

## Decision

### The command

1. **`E` (`dired-do-open`)** in a listing opens what the operation rule picks: the marked rows,
   else the rows of the window's cursors (or a region's), a count `N` the next `N` rows. With
   no mark and point on `.` or `..`, it opens that directory (Q2). The header line says
   `No file on this line`.
2. **Reach `Person`** (Q4): it starts a process and hands a file to an app that may do what it
   likes with it. Agents never run it. `dired-do-open-confirmed`, which the question's `y`
   runs, is `Person` too. Both join the `PERSON` list in `crates/oso/src/commands/mod.rs`'s
   test.
3. **At most 10 rows at once** (Q3). More is refused before anything is read:
   `E opens at most 10 files at once; 14 are marked`.
4. **One at a time:** an `E` while the last one's thread still runs, or while its question is
   open, says `E is still opening files`.

### What it opens (Q1 (d), Q2 (a))

Each row is followed through its links to where it leads, and what it leads to is sorted into
one of three: it opens at once, it opens after a question, or it is refused.

**Opens at once (the listed types).** A regular file whose name ends in one of these, ASCII
case aside:

- documents: `pdf`, `txt`, `md`, `csv`, `rtf`, `epub`, `odt`, `ods`, `odp`, `doc`, `docx`,
  `xls`, `xlsx`, `ppt`, `pptx`, `pages`, `numbers`, `key`;
- pictures: `png`, `jpg`, `jpeg`, `gif`, `webp`, `heic`, `heif`, `tif`, `tiff`, `bmp`;
- sound and video: `mp3`, `m4a`, `aac`, `wav`, `flac`, `ogg`, `opus`, `mp4`, `m4v`, `mov`,
  `mkv`, `webm`, `avi`.

A directory whose name has no extension, or ends in one of the document extensions above
(`pages`, `numbers` and `key` documents are directories on macOS), opens in the system's file
manager.

**Opens after a question.** Any other regular file that no hard refusal below stops: an
unlisted extension (`zip`, `html`, `svg`, `docm`, `psd`, `sketch`, …) or no extension. Nothing
opens until the person answers; the listed rows of the same `E` wait for the answer too.

- One row: `Open setup.xyz in the system's app? oso does not know .xyz as a document, picture,
  sound or video, and its app may run code from it. (y or n)`; with no extension, `… oso does
  not know a file with no extension as …`.
- Several: `Open 3 files of types oso does not know (a.zip, b.html, notes)? Their apps may run
  code from them. (y or n)`, naming the first three, as `D`'s question names its rows.
- `y` runs `dired-do-open-confirmed`, which opens every row of the `E` that is not refused:
  the listed ones and the ones asked about. `n` or `C-g` opens nothing and says `Opened
  nothing`.
- Before it opens anything, `y` checks again on the thread: the directory must still be the one
  listed and each row must still lead to the same canonical path and sort the same way. If a
  row now needs asking about that the question did not name, it asks again; if one is now
  refused, it is refused.

**Refused outright, even after `y`.** These are never asked about, and the echo area says why:

1. **A name of a program or launcher, on any system**, ASCII case aside: `app`, `command`,
   `tool`, `terminal`, `workflow`, `action`, `fileloc`, `webloc`, `inetloc`, `pkg`, `mpkg`,
   `scpt`, `scptd`, `applescript`, `prefpane`, `kext`, `desktop`, `appimage`, `run`, `deb`,
   `rpm`, `jar`, `exe`, `com`, `bat`, `cmd`, `scr`, `pif`, `lnk`, `url`, `hta`, `js`, `jse`,
   `vbs`, `vbe`, `wsf`, `wsh`, `ps1`, `msi`, `msp`, `msc`, `msix`, `appx`, `cpl`, `reg`,
   `inf`, `scf`, `chm`, `application`, `appref-ms`, `settingcontent-ms`, `library-ms`,
   `search-ms`, `diagcab`: `E does not open a program or launcher: NAME`.
2. **A regular file with an execute bit, on macOS and Linux, unless its name is a listed
   type on macOS:** `E does not open an executable file: NAME`. On macOS the system opens an
   executable file with no listed type in a terminal; on Linux `xdg-open` may judge a file by
   its content, so there no execute bit passes, whatever the name.
3. **A directory that may be an app:** on macOS, one whose name has an extension that is not
   a listed document's, or one that holds a `Contents` entry; on every system, one whose name
   is a program's above: `E does not open what may be an app: NAME`.
4. **A pipe, socket or device:** `E opens only files and directories: NAME`.
5. **A path the opener cannot be given safely** (ADR 0249's rules and this ADR's): one that
   is not UTF-8 or holds a control character; on Windows `"`, `,` or a UNC path; on Linux one
   of `` $ ` \ " ' ``: `E cannot hand this path to the system's opener: NAME`.

Refused rows are named in the result; the rest of the `E` goes on (asked about, or opened).

### How it opens (Q5 (a), reshaped by Q1 (d))

5. **In `oso_platform::process`, beside ADR 0249's opener:**
   - `judge_external(path) -> io::Result<External>` reads nothing but the path's canonical
     form and metadata, applies the hard refusals, and gives an `External`: the canonical path,
     whether it is a file or a directory, and whether its type is listed. Its fields are
     private, so only `judge_external` makes one. It starts no process.
   - `open_external(&External, project) -> io::Result<Child>` makes the path canonical again,
     checks that it is still the judged path with the same kind, metadata kind and verdict, and
     starts the opener on it. It is the one new opener; an unlisted `External` reaches it only
     after the person's `y`, which the openers guard cannot see but the one caller keeps.

   Both take ADR 0249's path rules (canonical, absolute, UTF-8, no control character; on
   Windows no `"` or `,`, the `\\?\` prefix taken off a drive's path, no UNC path). As
   `xdg-open` is a shell script that has mishandled quoting before, on Linux the path must also
   hold none of `` $ ` \ " ' ``. The path starts with `/` (or a drive), so no opener can take it
   as an option.
6. **The tool** is ADR 0249's: `/usr/bin/open` on macOS, `xdg-open` from `PATH` without the
   listing's project on it, `explorer.exe` in `SYSTEMROOT`. On Linux it inherits ADR 0127's
   desktop variables but `BROWSER`, which `xdg-open` substitutes a file's path into on a
   desktop it does not know.
7. **One opener per row,** on every system, so each row reports for itself. Its argument is
   kept out of the spawn line; the echo area's message and the question name the row's name,
   never its directory, and are not logged.
8. **`open_file_in_viewer` and `C-c C-o`** keep ADR 0249's rules, with Q8's two fixes:
   - (a) it passes the PDF buffer's project root (`Editor::project` of the buffer's
     `project()`, as a terminal finds its own), so `xdg-open` is looked for on a `PATH` without
     it; a buffer in no project passes none, as now;
   - (b) on Windows `app/opener.rs` takes `explorer.exe`'s exit status as unknown, since it is
     reported to exit with 1 when it opened the file: it says `Opening NAME`, never
     `The system's opener failed`. This holds for `E` too.

### Where it runs

9. **On the UI thread** the command asks the host with `ListingRequest::OpenExternally { buffer,
   lines }`; the confirmed command with `ListingRequest::OpenExternallyConfirmed { buffer }`.
   (`ListingRequest::Open` is taken: it is `C-x d`'s.) The host checks the
   rows from the row table (header, count, `.` and `..`, one `E` at a time) at once.
10. **On a thread of its own, `oso-open-external`,** the host checks that the directory is still
    the one listed (device and inode, as `W` and the operations do), joins each row's name to
    it and judges it. With an unlisted row among them, it hands back the question and keeps the
    judged rows for the confirmed command; else it opens each in turn. It then waits for all the
    openers it started within one 2 s deadline, reaping any still running on `oso-opener-reap`,
    and hands the echo area one line:
    - `Opened report.pdf`, `Opening report.pdf` (still running at the deadline), `Opened 3
      files`;
    - `Opened 2 of 3; E does not open a program or launcher: setup.command`, naming the first
      that was refused or failed and why;
    - `The system's opener failed (exit status: 1) for clip.mkv` when the opener exits
      non-zero (no app for it, among others), off Windows.
11. **A listing or a name that may hold secrets** (Q6) opens as any other: the person asked,
    at the keyboard, and nothing of the file reaches oso, the log or agents, as ADR 0249 has it.
12. **A restart** carries nothing of `E`: an open question is dropped, as every question is.

### The openers guard

13. `crates/oso/tests/architecture/openers.rs` gains `open_external`, called once, only from
    `crates/oso/src/app/dired/open.rs`. `judge_external` starts nothing and is not guarded.

### Code

- `oso-core`: `ListingRequest::OpenExternally` and `ListingRequest::OpenExternallyConfirmed`
  (public API).
- `oso-platform`: `judge_external`, `open_external`, `External` and their rules in
  `process/opener.rs` (public API); `open_file_in_viewer` takes the project (Q8 (a), public
  API). No new module, trait, crate or crate edge; no dependency.
- `oso`: `commands/dired/ops.rs` (the commands and the key), `app/dired/open.rs` (the checks,
  the thread, the question, the message), `app/opener.rs` (Q8 (b)), `app/images/viewer.rs`
  (Q8 (a)). Each file stays under 600 lines.

## Changes to accepted ADRs

- **ADR 0134, "Keys":** the table gains `| E | dired-do-open | the system's app for each row;
  listed types at once, others after a question, programs and launchers never; at most 10 |`.
  "Projects, trust and processes" ("No operation of step 1 starts a process") gains: `E` is
  the first of the listing's own keys that starts a process, for the person only, through
  `oso-platform::process`; `M-!` and `M-&` (ADR 0261) are global. Its status becomes
  `Accepted, amended by 0141, 0171, 0245, 0252, 0284 and 0319`.
- **ADR 0249, decisions 3, 4 and 6, and the opener's rule "A file opens only as a PDF
  document":** a file or a directory also opens through `open_external`, from `E` only, by
  this ADR's rules; `open_file_in_viewer` leaves the PDF's project off `PATH`; on Windows the
  echo area does not take `explorer.exe`'s exit status as failure. Its status becomes
  `Accepted, amended by 0319`.

## Consequences

- A document, picture, recording or folder in a listing opens in the person's own app with one
  key, on every system; any other file after one question that says its app may run code.
- A program, a launcher or an executable file never opens with `E`, even when the person wants
  it to; the system's file manager still does it.
- Between the judgement and the app reading the file, someone who can write the directory
  could swap it; `open_external` judges it again just before the spawn, and the app still goes
  by the name judged. ADR 0249 has the same window.
- A question is easy to answer `y` to without reading. The hard refusals are what stands
  between `E` and a program, so they do not depend on it.
- No e2e flow can check that a row opens, as none may start a desktop app (Q7).
- Public API changes in `oso-core` and `oso-platform`; the openers guard, a protected test,
  changes.

## Tests

- **`oso-platform` unit tests** (in `process/opener.rs`, as ADR 0249's): each listed extension
  in any case is judged listed; `a.zip`, `a.html`, `a.docm` and a name with no extension are
  judged unlisted; each program and launcher name, `a.pdf.command` among them, is refused; a
  link named `.pdf` to a `.command` is refused and one to a `.txt` is listed; a directory with
  no extension or a document extension is listed, a `.app` directory and (on macOS) one holding
  `Contents` are refused; an executable file with no extension is refused, an executable `.pdf`
  is listed on macOS and refused on Linux; on Linux a path with `$` or a quote is refused;
  `open_external` refuses an `External` whose file was swapped since its judgement; the spawn
  line logs no argument; `BROWSER` is not inherited. The tests check the rules only and never
  spawn an opener on a path they accept.
- **Command tests** (`commands/dired/tests.rs`): `E` is bound to `dired-do-open`; both commands
  are `Person`; `E` asks for the marked rows, else point's, else `N` rows with a count; outside
  a listing it says so.
- **Host tests** (`app/dired/tests.rs`), with the opener replaced by a recorder: the header
  line, more than 10 rows, a second `E` while one runs; a listed row opens without a question;
  an unlisted one asks with the text above, `y` opens it and the listed rows, `n` opens none; a
  row changed between the question and `y` asks again or is refused; a refused row is named and
  the rest open; a directory changed since it was listed is refused.
- **`app/opener.rs`:** on Windows a non-zero exit of `explorer.exe` says `Opening NAME`; off
  Windows it still says the opener failed. Tested on what `opened` is told, with a stand-in
  child, never `explorer.exe` itself.
- **`app/images/viewer.rs`:** the project root it passes, from a buffer in a project and one
  in none.
- **Guards:** the openers guard's own tests gain a caller of `open_external` in the wrong file.
- **e2e:** none (Q7).
- **Windows:** `just clippy-windows`. Q8 (b) rests on reports, not a Windows run.

## Docs

- `docs/dev/ui.md`, the directory editor's keys: `E`, what opens at once, the question, and
  the hard refusals.
- `docs/dev/security.md`: the openers' bullet gains `judge_external` and `open_external`, their
  rules, the question, and that only `E` calls them; the PDF bullet gains the project left off
  `PATH`.
- `docs/dev/architecture.md`, the directory editor's threads: `oso-open-external`.
- `process/opener.rs`'s, `app/opener.rs`'s and `openers.rs`'s module comments.
- ADR 0134's and ADR 0249's status lines, as above.

## Alternatives considered

- **Open any file at once.** Rejected (Q1 (c)): one key on a marked `.command` or a
  `report.pdf.command` would run a program, and the rule that opening a file runs nothing
  would hold only in name.
- **Only a list of refused types, the rest at once.** Rejected (Q1 (b)): every system adds
  launchers, and a list that misses one runs it. Here the refused list stands behind a
  question, not alone.
- **Only the listed types, the rest refused.** Rejected (Q1 (a)): the author wants other types
  to open after a question.
- **Widen `open_file_in_viewer` to take a list of extensions.** Rejected (Q5 (c)): its rule is
  the PDF's.
- **One `open` with every path on macOS.** Rejected: the rows would fail or open together, and
  Linux and Windows need one opener per path anyway.
- **On the `oso-files` thread.** Rejected: opening would wait behind a long copy, and it
  writes nothing.

## Questions

As asked, the recommended option first.

1. **What may `E` open?**
   (a) The listed types, refused otherwise.
   (b) Anything but a list of refused types (programs, launchers, installers).
   (c) Anything.
   (d) (a), and a type not on the list after a question that names it and says it may run a
   program; programs and launchers refused outright.
2. **Directories.**
   (a) A directory with no extension or a document's opens in the system's file manager; on
   macOS one with another extension or a `Contents` entry is refused; with no mark, `.` and
   `..` open too (the listed directory itself).
   (b) As (a), but `.` and `..` never, as ADR 0134's operations.
   (c) No directories.
3. **How many at once?** (a) At most 10; more is refused. (b) Up to 10 at once; more after a
   question that names the count, up to 100. (c) No limit.
4. **Reach.** (a) `Person`. (b) `Change`, so an agent may run it too.
5. **Where the rules live.** (a) New openers in `oso_platform::process::opener`, each called
   only from `app/dired/open.rs`. (b) One opener for files and directories. (c)
   `open_file_in_viewer` widened to take the allowed extensions from its caller.
6. **Files that may hold secrets.** (a) Open, as ADR 0249 opens a PDF. (b) Refuse, as `W` does.
7. **An e2e flow.** (a) None, as ADR 0249. (b) A flow for refusals decided before the worker.
8. **ADR 0249's opener.** (a) Leave the PDF's project off `PATH` for `xdg-open`. (b) On Windows,
   take `explorer.exe`'s exit status as unknown.

## The author's choices

Given on 2026-12-15, through the orchestrator:

- **Q1 (d):** the listed types open at once; any other type after a y/n question that names the
  file and says why it asks. The author asked for the question's text and the refusals that
  stand even after `y` to be spelled out; they are in "What it opens".
- **Q2 (a), Q3 (a), Q4 (a), Q6 (a), Q7 (a).**
- **Q5 (a),** reshaped by Q1 (d): as a file may now open listed or after a question, the two
  openers `open_document` and `open_folder` of the draft became one judgement,
  `judge_external`, and one opener, `open_external`, with one caller.
- **Q8 (a) and (b),** both fixed in this ADR's PR.
