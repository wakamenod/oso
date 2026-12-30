# 0191. Local tools and services

- Status: Accepted, amended by 0198 (the openers' callers, 2026-11-29), 0206 (B4f, Brave's
  opener, 2026-12-01), 0227 (jejeje's submit, 2026-12-04) and 0380 (the device helper's own
  transport, 2026-12-30)
- Date: 2026-11-29

## Context

On 2026-11-29 the author chose to port two of their Emacs packages into oso as built-in Rust
commands, since oso has no scripting ([ADR 0001](0001-no-user-scripting.md)):

- **jejeje.el** drives `je`, a competitive programming CLI: it fetches a contest's samples
  (`je prepare`), runs a solution against them (`je test --command …`), shows the contest
  (`je info`, `.je-meta.json`), opens the problem's page, the template directory
  (`je config template_dir`) and the version (`je -V`).
- **enghi.el** is the client of enghi, a local wiki and GTD server with a JSON API on
  `127.0.0.1` (port 7777 by default). enghi has no CLI for pages or captures, only that API.
  What the author uses every day is two of its commands: a capture of one line to the Inbox,
  which `claude -p` then tidies in the background, and the task list, a float over the frame
  that shows the GTD lists and changes a task's status with one key. For a task's details they
  open its page in the browser.

The author cut everything web: no web view, no form injection for submitting, no browser
focus channel, no dashboard. What is left needs three things settled before either port
starts: how oso talks to a local HTTP service, how it runs a person's CLI tools, and what text
may go to such a service or to Claude.

The forces:

- **oso has no network code** ([ADR 0010](0010-process-and-network-policy.md)), and `deny.toml`
  bans the HTTP crates by name, `ureq` among them. [ADR 0175](0175-dictation-through-typewhisper.md)
  already calls a loopback HTTP API, TypeWhisper's, as runs of curl through
  `oso-platform::process`, with the address and the body on curl's standard input.
- The UI thread never waits on I/O or processes. Opening a file or project runs nothing.
- Every process goes through `oso-platform::process`, resolved from user configuration or from
  `PATH` without the project's directories ([ADR 0137](0137-starting-processes-with-posix-spawn.md)).
- The system's opener takes only `https` addresses (ADR 0127, step 5a, Q5).
- A buffer that may hold secrets gives none of its text away
  ([ADR 0028](0028-secrets-handling.md), [ADR 0044](0044-control-socket-trust-and-secret-buffers.md)).
- `claude -p` already runs isolated for a space's names and a dictation's fix
  (`sessions::oneshot`).
- Neither feature may show or do anything for a person who has not set it up.

The floats both features show (a test run's results, the task list) and the calendar the task
list's `s` asks a date in are editor UI, and are decided in ADR 0193.

## Decision

### Loopback HTTP goes through curl

- **A call to a local service is a run of curl**, as ADR 0175's are. ADR 0010 and `deny.toml`
  stay as they are.
- **The transport moves out of `dictation::api` into a module of its own**, `loopback`, which
  dictation and enghi share. It keeps ADR 0175's rules:
  - curl's arguments are only `-q --config -`; the address, the headers, any token and the
    body are in the configuration on its standard input;
  - the host is `127.0.0.1`, fixed in the module; only the port comes from configuration;
  - `noproxy = "*"`, `proto = "=http"`, `max-redirs = 0`, `globoff`, `http1.1`, a `max-time`
    and a `max-filesize` for each call, the status written after the body;
  - only `oso-platform::process`'s base variables, no terminal, a session of its own.
- **A body over a pipe's size is written from a thread of its own** while the answer is read,
  so a large body blocks neither curl nor the caller. A body is JSON that oso wrote,
  re-escaped for curl's quoting.
- **A path's segments and a query's values are percent-encoded** by the module; a path the
  module is given must start with `/` and hold no `?`, `#`, space or control.
- **Every call runs on a thread of the feature's**, never on the UI thread, one call at a time
  for each feature.

### enghi's address

- **`[enghi] url`** takes only `http://127.0.0.1:PORT`, with an optional trailing `/`. Any
  other host, `localhost` and `[::1]` included, any other scheme, a user part, a path or a
  query is refused with its line.
- **With no `[enghi] url`, enghi's commands are not there** (below), and oso calls nothing.

### Opening enghi's pages in the browser

- **The one `http` address oso opens is the configured enghi origin**: `http://127.0.0.1:PORT`
  with `[enghi] url`'s port, and a path oso builds. Every other address stays `https` only.
- `oso-platform::process` gains a second entry beside `open_link`, which takes the port and the
  path, never a whole address, and writes the address itself. The path is one of enghi's
  routes, built by oso from a number or a percent-encoded name the server gave: the GTD top
  (`/gtd`), a task's page (`/gtd/clarify/ID`), a project's (`/gtd/project/ID`) or a wiki page
  (`/wiki/SLUG`).
- **What opens it:** `RET` on a task or a project in the task list, a task filed as a page
  with `f` (its new page), and `enghi-browse-gtd` (the GTD top).
- A task's own URL, from its data, opens only if it is `https`, as any address does.

### A person's CLI tools

- **jejeje is there when `je` is found**: `[jejeje] je` by absolute path, else `je` from `PATH`
  without the current directory. oso looks once at start and again at each reload of
  `config.toml`, on a thread; each command looks again, without the project's directories,
  when it runs. No `[jejeje]` table is needed.
- **oso never downloads, installs or updates `je`**, as jejeje.el does; it only runs the one
  installed.
- **A run command comes from `config.toml` or oso's own defaults only**:
  `[jejeje.run.<extension>]`, with `compile` and `run` as argument arrays, and `{file}`,
  `{dir}`, `{stem}` and `{out}` as the only placeholders. oso has defaults for C++, C, Python,
  Rust, Go, JavaScript and Ruby, which a table replaces. No shell runs them. Nothing in a
  project (no `.dir-locals.el` equivalent, no `.je-meta.json` field) names a program. A program
  in the array is resolved by oso, as `je` is, and passed to `je test` by absolute path, so
  `je`'s own `PATH` lookup does not choose it. A path with a space is refused, as `je` splits
  its command on spaces.
- **What a tool writes is shown, never run**: its output is cut (1 MiB a run), its controls,
  invisible and bidi characters shown as text, and kept out of the log, as a language server's
  text is ([ADR 0138](0138-language-servers.md)). `NO_COLOR=1` is set, so no escapes come.
- **A problem's page opens only on the four judges' `https` hosts**, through `open_link`; any
  other address from `.je-meta.json` is shown and put in the kill ring.
- **`jejeje-template`** reads `je config template_dir`, and opens the file of the current
  file's name there, else the directory's listing ([ADR 0134](0134-a-directory-editor.md)). A
  directory that is not there is made first, as jejeje.el does, and the echo area says so.
- **`jejeje-version`** shows `je -V`'s first line in the echo area.

### Claude

- **A capture's tidy is a `sessions::oneshot` run**, with the run's isolation unchanged: no
  tool, no MCP server, no project setting, a new private directory, the input on standard input
  as one JSON object the system prompt calls data. It runs with `haiku` unless `[enghi]
  tidy_model` says, and is on unless `[enghi] tidy = false`. Its directory joins `oneshot`'s
  list, so the sessions list leaves it out, and an exit or a restart stops it.
- **What comes back is checked before it is sent on**: a title and a note within their caps,
  their controls dropped, and a URL kept only if it is `http(s)` and appears in the captured
  line as it was typed. The update carries the version the capture returned, so an item changed
  meanwhile is left alone.

### Secrets and text from outside

- **No text of a buffer that may hold secrets goes to enghi, to a tool, or to Claude.** A
  command that would send a region or a line of one is refused, and a prompt opened around
  such a buffer offers no default from it.
- **A capture typed while a buffer that may hold secrets is shown goes to enghi but is not
  tidied**, as a dictation into such a buffer gets no fix (ADR 0175).
- **What enghi or a tool answers is the person's data, shown as outside text**: cleaned as
  above, capped per answer (1 MiB, 1000 tasks a list), and never written to the log, which
  records only a call's route and status.

### Reach and visibility

- **Every command of both features is `Person`** ([ADR 0085](0085-agent-channel-and-oso-mcp.md)):
  each spawns a process. No tool of the agent channel or of `oso mcp` reaches them.
- **Until it is set up, a feature is invisible and inert**: its commands are registered, but
  `M-x`, `where-is` and the key list leave them out, its keys and its menu are unbound, and
  nothing of it runs. The editor keeps the names to leave out, which the host sets from what it
  found.
- **Keys, once set up:** jejeje's menu on `C-c j` (`p` prepare, `t` test, `i` info, `w` the
  problem's page, `T` template, `V` version). enghi has two keys and no menu: `C-c n c`
  captures and `C-c n p` opens the task list.

## Steps

Each step is a pull request or a few, and fills in its "as built" here.

1. This ADR.
2. **`loopback`**: dictation's transport moved out and made general, with no change in what
   dictation does.
   *As built:* `crates/oso/src/loopback.rs` holds `Port`, `Bearer` (dictation's token type,
   whose 16 to 256 length stays TypeWhisper's own check), `Method`, `Call` (`new` checks the
   path, `query` and `encode_segment` percent-encode every byte but `A-Z a-z 0-9 - . _ ~`,
   `json` takes a `serde_json::Value`), `Answer`, `Failure`, `Transport`, `Curl`, `config`,
   `arguments` and `cleaned`. A configuration over 4 KiB is written on `oso-loopback-write`
   while `oso-loopback-read` reads the answer, and whole before `call_and_go` returns; one over
   4 MiB is refused. The limits come before the address, `max-time` is rounded up to whole
   seconds and never 0, and a `Call`'s `Debug` withholds its query and body. `dictation::api` keeps TypeWhisper's calls and a
   `TypeWhisper` seam over them, which its tests fake, and `loopback::Curl` fills.
3. **jejeje**: the setup, `info`, the problem's page, `template`, `version` and the menu
   (`C-c j`); `test`, its results in a float (ADR 0193); `prepare`.
4. **enghi, first milestone**: the setup and the opening of its pages; capture and tidy
   (`C-c n c`); the task list in a float (ADR 0193, `C-c n p`) with its one-key actions, the
   ones that ask questions, and `s` with the calendar.
5. **enghi, later**: pages in a buffer saved with `C-c C-c`, the server's version in a second
   buffer on a conflict, carried over `oso-restart`; search as you type, each kind of result
   opening; the work log, with code links to the remote's GitHub page, else the path and line;
   editing projects. No uploads, no capture of a region.

## The visibility gate, as built

Built before steps 3 and 4, with stand-in names, as neither feature has a command yet:

- **`Editor::set_hidden_commands(Arc<[&'static str]>)`** keeps the names of the commands and
  menus to leave out, and `Editor::hidden_commands()` gives them back; the author approved both.
  The host sets them through one call that also forgets the keys drawn hints name. A dev build's
  end-to-end flow names stand-ins in `OSO_DEV_HIDDEN_COMMANDS`, read at the first look at
  `config.toml`, and `get-state` reports them as `hidden_commands`.
- **A default key is bound only while its command or menu is not hidden.** At the next input
  after the names change, the dispatcher builds the global keymap again from the default keys
  without those of hidden names, so a prefix that binds nothing else, as `C-c n` will, is
  undefined. Each feature's table goes in with the others, and its keys follow the names.
- **`M-x` and `open-menu` do not list them; `where-is` names no key of a hidden command, nor
  one through a hidden menu.** The key list ([ADR 0117](0117-menus.md), step 6) is not built
  yet: it reads the global keymap, which binds no key of a hidden name.
- **A key that still comes to one is undefined:** one the user binds to it in `config.toml`, or
  one pending as it was hidden, says "That key is undefined", as a key to a menu no longer
  defined does, and `describe-key` says the keys are undefined. Nothing else runs one either: a
  menu's head or a macro is refused with "not set up", and the dev socket's `run-command` and
  the agent channel refuse it as no command of that name, and `commands` leaves it out.

## jejeje's base (step 3, J1), as built

- **Commands:** `jejeje-browse-problem`, `jejeje-template` and `jejeje-version`, `Person`,
  ask the host through `oso_core::editor::JejejeRequest` (`Editor::request_jejeje`,
  `Editor::take_jejeje_requests`), each naming the buffer it ran in; the author approved the
  three. The host (`app/jejeje.rs`) reads from the buffer its directory, its file's name and its
  project's root, and hands them to its thread, `oso-jejeje`, which runs one job at a time.
- **Finding `je`** (`app/jejeje/je.rs`): a look at start (as soon as there is no file, else at
  the first look at it) and at each look at `config.toml` that brings something new, and again
  by each command, with the buffer's project left out of `PATH`. On Windows only an `.exe`.
  `jejeje-*` and the `jejeje` menu are hidden from the start until a look finds `je`, beside a
  dev build's stand-ins (`App::refresh_hidden`).
- **Runs:** `je -V` and `je config template_dir`, through the git runner's bounded reads: the
  base variables and `NO_COLOR=1`, input closed, the home directory as the working directory
  (not oso's own, which may be a project's), a session of its own, 10 s, at most 1 MiB of
  output, standard error's start in a failure. The echo area shows the first line, written out
  as git's run text is (`git::printable`).
- **`.je-meta.json`** (`app/jejeje/meta.rs`): from the buffer's directory up, a regular file
  of this user's, opened without waiting and not through a link at its name (a project's link
  could lead to a file outside it), at most 256 KiB; `url` and each task's `id` and `url` are
  read. The task is the directory's name, told apart from case; without it, the contest's page.
  A judge's page is `https://` and one of the four hosts as written, no user part or port, and
  only `open_link`'s plain characters. Another `http(s)` address of those characters goes to
  the kill ring and the echo area; anything else to the echo area alone, written out, so that
  what is pasted from the kill ring is never a command.
- **`jejeje-template`:** the value after `=` on `je config template_dir`'s first line, or the
  line, `~/` taken as home; an absolute path of printable characters only. A missing directory
  is made (0700 on Unix) and the echo area says so; then the file of the buffer's file name
  there, if it is a regular file, else the directory's listing.
- **`[jejeje]`** (`config/jejeje.rs`): `je`, `tle` (0.1 to 60 s, 2 unless set) and
  `[jejeje.run.<extension>]` with `compile` and `run`, parsed now for `jejeje-test` (J2):
  extensions of lower-case letters and digits, at most 64 tables; words with no control, only
  the four placeholders in braces, the program a plain name, an absolute path or `{out}`, and no
  space in `run`. oso's own: `cpp`, `cc`, `cxx` (g++), `c` (gcc), `rs` (rustc), `go` (go build),
  `py` (python3), `js` (node), `rb` (ruby).
- **Trust:** jejeje's commands run in any project, trusted or not, `je test` and `je prepare`
  to come too: the author's exception to "an external tool runs only in a trusted project",
  2026-11-29, as `je` gets only oso's fixed arguments, the project is left out of `PATH`, its
  working directory is the home directory, and only the four judges' pages open.
- **The menu** on `C-c j` has `w`, `T` and `V`; `p`, `t` and `i` come with their commands
  (J2, J3), as the built-in menus leave out a head whose command is not there.
- **`w` in oso's browser** (2026-12-02, the author's ask): in a build with the browser (ADR
  0206), a judge's page that passes the check above goes from jejeje's thread to the UI thread
  (`Done::Browse`) and opens as a link `F` follows: a new page buffer in the person's context, in
  the other window, the solution's window staying selected, so that the problem shows beside the
  code. A site on `[browser] brave_sites` opens in Brave, and the first page starts CEF, as for
  `browser-open`. A build without the browser keeps `open_link`. The other addresses are copied
  or shown as before.
- **At the right of a lone window** (2026-12-02, the author's ask, the orchestrator's choice of
  the narrow case): when the frame has one window, the problem's is split off at its right, as
  `C-x 3` splits, if that window is at least 80 columns wide, two halves of 40; a narrower one,
  or one too small to split at the right, is split below as before. An other window already
  there is taken as it is, unless a judge's page shows in a window (below). Docked windows do
  not count (2026-12-05, a fix: ADR 0206): a transcript with its composer is a lone window. A
  link `F` follows still splits a lone window below (`App::open_problem_page`, `other_or_split`
  in `app/browser/other.rs`).
- **The judge's window again** (2026-12-06, the author's ask): when a window other than the
  selected one already shows a page on one of the four judges' hosts, a new problem's page goes
  to that window, the first in `C-x o`'s order. No window is split, the other windows keep what
  they show, and the selection stays. The page it covers stays in the buffer list, as a second
  `w` in a frame of two windows already left it. Docked windows and an agent's own page (ADR
  0206, B6a) do not count. With no such window, the rules above apply. The host is that of the
  address the page shows now, not a list of the pages `w` opened, so a page carried over by
  `oso-restart` still counts. `jejeje-submit`'s submit page (ADR 0227) opens the same way
  (`App::open_judge_page`, `judge_window` in `app/browser/other.rs`).

## jejeje-test and jejeje-info (step 3, J2), as built

Approved on 2026-11-29, through the orchestrator, with the public items
`Editor::append_internal_text`, `JejejeRequest::Test { buffer, command }`, `TestAgain` and
`Info { buffer }` (the enum no longer `Copy`), `Mode::Jejeje`, and the highlights and faces
`JejejeAc`, `JejejeWa`, `JejejeTle`, `JejejeRe`, `JejejeSkip` and `JejejeDetail`:

- **Commands:** `jejeje-test` (`TextOnPrefix`: with `C-u` the run command is read, an empty
  answer keeping the file's), `jejeje-test-again` (`t` in the float: the last test with the
  same command, else the buffer beneath) and `jejeje-info`, all `Person` and hidden with the
  rest until `je` is found; the menu gains `t` and `i`. A buffer that may hold secrets is not
  tested, and a run command a secret was yanked into is refused.
- **The command** is `[jejeje.run.EXTENSION]` (the file's extension, lower case), else oso's
  own. A typed one is split on whitespace and checked as a table's `run`, and replaces `run`
  only: the extension's `compile` still runs first. The programs are found by oso, as `je` is,
  leaving out the project, or the file's directory with none, and `run`'s program is given to
  `je` by absolute path; a word of `run` with a space once the placeholders are filled in is
  refused (`je` splits on whitespace and starts the program itself, no shell). The placeholders
  are filled in one pass over each word as written, and a path with a brace is refused, so that
  no file's name is read as a placeholder. `{out}` is `oso/jejeje/STEM-HASH` under the cache
  directory, made for this user alone when the command names it; `{dir}` is the file's
  directory.
- **Runs** (`app/jejeje/testing.rs`, `stream.rs`): the compile (60 s), then `je test --command
  RUN --tle SECONDS` (10 s, and each `test/*.in`'s time limit and 1 s more, counting at most
  1000), or `je info` (10 s), each in the file's directory, as `je` reads `test/` and
  `.je-meta.json` from its own; the base variables, `NO_COLOR=1` and `GOTOOLCHAIN=local`, input
  closed, a session of its own, and no arguments in the spawn's log line but `je info`'s. Past
  its limit, at a new test or `je info`, and at oso's exit (waiting 300 ms), the whole process
  group gets `SIGKILL` (`Child::signal_group`), and so does what a run left in its group once
  it exits, before it is reaped: J1's runs end only `je`. After a stop or a limit, output is
  read for at most 2 s more. The file is tested as saved; the float says so when its buffer has
  changes.
- **Output:** read on the thread through a queue of 16 pieces of 64 KiB, so that a run that
  writes faster waits on its pipe, and handed to the UI in whole lines, at most 64 KiB every
  50 ms, with their highlights made on the thread. `append_internal_text` adds them at the end
  of `*jejeje*`, splicing only there, so a chunk costs what it adds; a chunk of at most 16 KiB
  spends the wraps' budget on its own rows, a longer one on the rows in view at the new end.
  Standard error follows standard output. `NO_COLOR=1` is set, but
  `je test` colours its verdicts whatever it says (owo-colors' direct calls), so SGR sequences
  are taken out; every other control, invisible and bidi character is written out
  (`git::printable`). 1 MiB a run is shown, counted as shown and shared by the compile and the
  test, then a line that says it was cut; a line is at most 2000 characters. The rest is read away for the summary and never kept. `AC`, `WA`, `TLE`,
  `RE` and `SKIP` are painted after a sample's `LABEL: `, as jejeje.el's font lock does; "All N
  tests passed!" as `AC`, "N / M passed" as `WA`, and oso's own lines and a wrong answer's
  labels quietly.
- **The float:** centred, at most 100 columns and 75%, 30 rows and 60% (ADR 0193), opened empty
  so that it follows what comes. A new run empties it, and an older run's output is dropped. The
  echo area alone, not `*Messages*` or the log, says the summary ("✓ All N tests passed!",
  "P / N passed"), or why the compile or `je` failed with the first line of its standard error,
  or that it was stopped past its limit.
- **`fake-je`** (`crates/oso/tests/fake_je/`), a dev-only binary that `just release-safety`
  keeps out of release builds, answers `-V`, `config template_dir`, `info` and `test` as `je`
  does, with its colours, and floods or hangs on cue, for the end-to-end flows.

## jejeje-prepare (step 3, J3), as built

Approved on 2026-11-29 by the author, through the orchestrator, with the public items
`JejejeRequest::Contests { buffer, judge }` and `Prepare { buffer, query }`:

- **Commands:** `jejeje-prepare` (`p` on the menu) reads the judge, `atcoder`, `codeforces`,
  `yukicoder` or `aoj` in jejeje.el's order, over a list the host gives at each look for `je`.
  `jejeje-prepare-contest` completes over the contests listed, each row `NAME  [ID]` as
  jejeje.el shows it, the name cut at 100 characters, so a word of either picks it;
  `jejeje-prepare-query` reads text. The host opens one of them once the contests are read,
  only while the buffer asked over is still the selected window's and no prompt is open, and
  an answer counts only for that buffer, as a branch's prompt's does (ADR 0127). All are
  `Person` and hidden with the rest until `je` is found; an answer a secret was yanked into is
  refused. Nothing is prepared from a buffer that may hold secrets, whose keys a late prompt
  could catch, nor from a terminal, whose program's output (OSC 7) may say where it is
  (ADR 0141).
- **A thread of their own,** `oso-jejeje-prepare`, runs `je contests` and `je prepare`, so that
  a test or a look never waits for the network, nor they for a test. A job stopped before its
  turn starts nothing.
- **`je contests --limit 20000 JUDGE`** runs from the home directory as J1's runs do, 30 s, and
  ends with its group as J2's runs do. Its output is cleaned and capped as `*jejeje*`'s, but at
  4 MiB, not a run's 1 MiB (2000 characters a line), collected whole with no tick between
  pieces, and read as `<id> — <name> (<url>)` lines, the last bracket the address: an id of
  ASCII letters, digits, `_`, `-` and `.` with no `..`, a name, an `http(s)` address with no
  space or `)`, each id once, at most 20,000. Any other line is left out. The rows are made on
  the thread. When it fails or lists none, the echo area says why and the text prompt opens.
- **20,000 contests** (2026-12-11, the author's ask): the cap was 5000, and AtCoder's Daily
  Training and AWC contests, about 5,300 of its 6,800, filled the 5000 newest, so nothing before
  March 2024 was listed. It is 20,000 now, and the output's room went from 1 MiB to 4 MiB with
  it, as a line is about 118 bytes and 1 MiB held about 8,900. A list past 5000 is matched on
  the completion worker, not the UI thread (ADR 0096).
- **What `je prepare` is given:** a contest's address if it is a judge's `https` page (J1's
  check), else its id; typed text, one trimmed line of printable characters, at most 2048. It
  comes after `--`, so that `-V` or `--help` is a query, not an option. The spawn's log line
  leaves the arguments out, and the echo area alone, not `*Messages*` or the log, says it.
- **`je prepare -- QUERY`** runs in the buffer's directory, where it makes the contest's, as
  jejeje.el runs it, with its project left out of `PATH` (with none, that directory), 120 s,
  its group ended past it and at oso's exit. One runs at a time. On success, the echo area
  says what was prepared where; on a failure, the echo area says why with standard error's
  first line, and its output, at most 64 KiB cleaned as `*jejeje*`'s, shows in the float, but
  only while the person is still where they asked and no test or `je info` holds the float: a
  float that opens takes the keys, and its `t` tests.
- **J1's answers** (`je -V`'s line, an address of `.je-meta.json` not opened, the template
  directory made) are now said in the echo area alone, as J2's are, and no longer reach
  `*Messages*` or the log.
- **`fake-je`** also answers `contests` (made-up contests; `aoj` fails as a fetch that reaches
  no judge) and `prepare` (a contest's directory with `.je-meta.json` and one sample; `broken`
  fails).
- **Keys typed while the contests are on their way** (2026-12-17, a bug the author found):
  digits typed in a directory listing were a prefix argument, as the listing's digits are, and
  the contest prompt that opened over it read more digits into the prefix and gave the next key
  its count. A prompt the host opens late, this one and every other (`run_from_host`,
  `read_for_host`), now opens nothing while keys are in progress: a prefix key, or a prefix
  argument the next command would take. jejeje then says the contests are read and to ask
  again, as when the person moved on.
- **The contest prompt opens at once** (2026-12-17, the author's choice), in place of "the host
  opens one of them once the contests are read": `Contest:` opens as soon as the judge is read,
  its rows on their way. It says "Fetching JUDGE's contests…", its count shows `…`, and what is
  typed meanwhile goes in it. The rows fill it once `je contests` answers, matched against what
  is typed, on the completion worker past 5000 (ADR 0096). `RET` and `TAB` wait for them, held
  as for a worker's match, and `C-g` drops the held key first; the control socket's are not
  held. When the fetch fails or lists none, the same prompt says why and takes any text, which
  goes to `je prepare` as the text prompt's does. Closed before the rows come, it stops the
  fetch. Only when it cannot open at once does a prompt open once the contests are read, as
  before, the text prompt among them. The public items: `Editor::await_rows`,
  `Editor::give_rows` and `Editor::rows_awaited`, which `files_pending` counts, so the control
  socket's state says the prompt is pending.

## enghi's base (step 4, E1), as built

- **`[enghi]`** (`config/enghi.rs`): `url`, only `http://127.0.0.1:PORT` with an optional `/`,
  the port's digits with no sign or leading zero, 1 to 65535; `curl` by absolute path, else the
  system's (`/usr/bin/curl`, or `curl.exe` in Windows's own directory); `timeout`, 1 to 60
  seconds, 10 unless set, as enghi.el's; `tidy` and `tidy_model`, parsed now for the capture
  (E2). Anything else is refused with its line.
- **Commands:** `enghi-status` and `enghi-browse-gtd`, `Person`, with no key; they ask the host
  through `oso_core::editor::EnghiRequest` (`Editor::request_enghi`,
  `Editor::take_enghi_requests`), which name no buffer. The author approved the three, and
  `enghi-browse-gtd` in this step. Both are hidden from the start and at each look at
  `config.toml` that leaves `[enghi] url` out (`App::refresh_hidden`).
- **The calls** (`app/enghi/api.rs`): status, the six task lists (`limit=1000`, `next_actions` for
  Next), a task's capture and change, the active projects, a project's creation and change,
  the stalled projects, contexts, tags, settings, a completion (or skip), a filing as a page
  and a start (a `start` log). Every write carries a JSON body, `{}` if nothing else, so it
  has the `Content-Type` enghi asks of one; a change carries the version it was read at. No
  token. `loopback::Method` gains `Patch` for enghi's changes. Only the status is called in
  this step; the capture (E2) and the task list (E3) call the rest.
- **The answers:** a `2xx` is read as JSON; a `409` `version_conflict` means changed
  meanwhile; any other status is a refusal with enghi's `message`, trimmed, written out and cut
  to 120 characters. Each text of a task, a project, a context, a tag, a page or a paused task
  is written out (`git::printable`) and cut (500 characters a title, 4000 a note, 2048 an
  address, 200 anything else); a list takes at most 1000 items and leaves out what is not one;
  an id is a positive whole number; a filed page's slug, 1 to 512 bytes and never empty, `.`
  or `..`, is kept as given for its route only. The log records a call's route, without its
  ids or query, and its status or the kind of failure.
- **The thread:** `oso-enghi` (`app/enghi.rs`) runs one job at a time, in order, with the
  `[enghi]` in force when the command ran, and answers through `UserEvent::Enghi`. curl is
  checked to be an executable file there, at each call.
- **The pages** (`app/enghi/route.rs`): `/gtd`, `/gtd/clarify/ID`, `/gtd/project/ID` and
  `/wiki/SLUG`, an id as its number and a slug percent-encoded as one segment, at most 512
  bytes. `oso_platform::process::open_loopback_link(port, path, project)`, approved by the
  author, refuses port 0 and any path that is not `/`-led segments of `A-Z a-z 0-9 - . _ ~`
  and `%XX` (no `%2e`), none empty, `.` or `..`, the address at most 2048 bytes, and writes
  `http://127.0.0.1:PORT` and the path itself; it shares the opener's start with `open_link`,
  but its spawn line logs only that one argument went, not the address.
  The wait for the opener, which jejeje had, is `app/opener.rs` for both.
- **`fake-enghi`** (`tests/fake_enghi/`), a dev-only binary that `just release-safety` keeps out
  of release builds, checks `Host`, `Sec-Fetch-Site`, `Origin` and a write's `Content-Type` as
  enghi's `secure` does, and answers from a script. The end-to-end flow (`e2e/enghi.rs`) runs
  `enghi-status` against it; no test calls the person's enghi or opens a page.

## enghi's capture (step 4, E2), as built

- **`enghi-capture`** on `C-c n c` (`bindings/enghi.rs`), `Person`, reads one line in a
  `Capture: ` prompt (history `enghi-capture`) and asks the host through
  `EnghiRequest::Capture { text, tidy }`, whose `Debug` leaves the text out; the author
  approved both, with `EnghiRequest` no longer `Copy`. The line is trimmed; an empty one, one
  over 1000 characters and one a secret was yanked into (`answer_secret`) are refused before
  anything is sent. It is hidden with `enghi-*`, so `C-c n` is undefined until enghi is set up.
- **Around a secret:** `Invocation::answer_around_secret` and `Ctx::answer_around_secret()`,
  approved by the author, say a buffer that may hold secrets was shown at the prompt's opening
  or at any time before its answer (`Prompt::around_secret`, or `shows_secret()` as it
  answered), carried in `Outcome::Answered`; set for a command that reads one answer. Such a
  capture is asked with `tidy: false`, and goes to enghi untidied.
- **The capture** is `POST /api/tasks` with the line as its title, on `oso-enghi` at once; the
  task it answers gives the id and the version. The echo area says "Captured to enghi's Inbox",
  with why there is no tidy, never the line.
- **The tidy** (`app/enghi/tidy.rs`) is `enghi-tidy.el`'s prompt and schema with the input as
  `{"captured": LINE}`, on an `oso-enghi-tidy` thread of its own through `sessions::oneshot`,
  in `oneshot::ENGHI_TIDY` (`enghi-tidy`), killed at 120 s, at most four at once; an exit or a
  restart's handoff kills them (`leave_enghi_tidies`, beside the dictation's fixes). Its
  `[enghi] tidy` and `tidy_model` are those in force when the command ran.
- **The answer's checks:** a title (at most 200 characters) and a note (at most 2000) trimmed,
  their controls (but a note's line breaks), invisible and bidi characters and noncharacters
  dropped, a tab as a space; an empty title is no answer. An address is any `http://` or
  `https://`, in any case, to the first space, control, non-ASCII character or one of
  ``<>"'`{}|\^``, and that again without its trailing `.,;:!?)]}`; the `url` is kept only if it
  is, trimmed, one of the typed line's, exactly. A title or a note naming an address the line
  does not hold refuses the whole answer, and so does one whose address is glued to a
  character past ASCII (a full stop of another script, a full-width letter, which a browser's
  reading of a host folds to ASCII) unless the line holds that whole run, up to a space, a
  control or a delimiter. One that changes nothing is not sent.
- **The change** is `PATCH /api/tasks/ID` with the title, the note with `Captured as: LINE` after
  it, as `enghi-tidy.el` keeps it, the address if any, and the version the capture returned; a
  `409` `version_conflict` says "changed meanwhile, so its tidy was left out". It goes back
  through `oso-enghi`, so enghi still gets one call at a time, and to where the capture went:
  the port, curl and timeout in force when the command ran, whatever `[enghi]` says by then. A
  capture enghi answers with no version is not tidied. Its title is shown in the echo area
  alone (`echo_withheld_text`); a refusal of the capture or of its change says its status
  only, as enghi's message could repeat the line or the tidy's words.
- **`fake-enghi`** learns `version` on an answer: a request whose body carries another version,
  or none, gets a `409` `version_conflict`. The end-to-end flow captures against it with a
  stand-in `claude` from `[sessions] claude`: the tidy at the version, the conflict, and no
  tidy beside a `.env`.

## The task list (step 4, E3), as built

- **`C-c n p`** runs `enghi-task-list`, bound only while enghi is set up. It asks for the
  eight lists (`app/enghi/fetch.rs`: the six task lists at `limit=1000`, the active projects,
  the stalled ones) and, once they come, shows `*enghi*` (`Mode::Enghi`) in a buffer float at
  the completion float's place, 28 rows ([ADR 0193](0193-a-float-that-shows-a-buffer-and-a-date-prompt.md)).
  Lists that fail to come open nothing, and the echo area says why. A list's tasks keep no
  note, which the list never shows. Each list is one answer, so the loopback's 1 MiB a call
  bounds it before the 1000 items do: a list over 1 MiB fails the load, and says so.
- **Its look** is enghi.el's posframe (`app/enghi/draw.rs`): the last action's result, a tab
  line with each list's count, at most 15 rows with `↑`/`↓ N more`, a rule, the key table of
  the list shown and a line of the keys of every list. Its height is fixed: a missing line is
  blank, the key table takes the room of the larger of the tasks' and the projects', and a
  float with fewer rows shows fewer task rows. A row is `›` for the chosen one, `▶` for a task
  being worked on, its title cut to the float's columns by cells (48 at most), and a side
  column of 20: an Inbox task's age, whom a waiting one waits for, a scheduled one's date,
  else its project or its area; a project's `no next`, else its area. The Inbox is oldest
  first. Only the rows shown are written.
- **Its keys** (`*enghi*`'s mode, over the float's `q` and `C-g`): `j`/`C-n`/`<down>` and
  `k`/`C-p`/`<up>` choose a row, `TAB` and `S-TAB` go through the seven lists, each keeping its
  row, `g` reloads. On a task: `m` Someday (a change at the version read), `d` done, `S` skip
  (only a task that repeats); on a project, `d` done (at the version read). `o` opens the row's
  own address through `open_link_unlogged`, which takes only `https`; `RET` its page through
  `Route`. A change's result shows as soon as its call returns, and the lists come again after
  it, the row kept; until they do another change waits, and moving does not. The eight calls
  run one after another, a curl run each (about 11 ms here). The commands are
  `enghi-task-list` and `enghi-list-*`, each asking the host with `EnghiRequest::TaskList(TaskListAct)`; the author approved them,
  `Mode::Enghi`, `TaskListAct`, `Highlight::EnghiCurrent` (the chosen row, drawn as a
  completion's chosen candidate; the rest reuse `*Spaces*`' and a card's highlights) and
  `oso_platform::process::open_link_unlogged`.
- **The openers' callers** are kept by a guard (`crates/oso/tests/architecture/openers.rs`,
  the author's choice): `open_loopback_link` only from `app/enghi.rs`'s `open`, which takes a
  `Route`, and `open_link_unlogged` only from `app/enghi/task_list.rs`'s `open_url`, once each.
  ADR 0198 added a native session's reply, and ADR 0206 (B4f) `open_in_brave`, only from
  `app/browser/brave.rs`.
- **In the app:** `app/enghi/task_list.rs` carries out each key's step and takes what the
  thread brings, between `tasks` and `oso-enghi`.
- **The float** hides behind a prompt or a question and comes back as it was: lists that come
  meanwhile are written, and the cursor goes back to the chosen row once it shows. Once it
  closes, the list ends, `*enghi*` goes, and the lists are freed on `oso-enghi`.
- **What is logged:** a call's route and status, as before. What the list says outside its
  float (an action's result once it closed, an opened address, why the lists did not come)
  goes to the echo area withheld from the agent channel, the dev socket, the log and
  `*Messages*`, as the float's text is. `enghi-status` and the capture's plain lines are now
  said unlogged.
- **Rows:** a reload keeps each list's chosen row on its task or project, wherever it went, or
  if it went on the row that took its place. A change waits while any job that brings lists is
  under way, a reopen's included, and a row read with no version is not changed.

## The task list's keys that ask (step 4, E4), as built

Approved on 2026-11-29, through the orchestrator, with the public items
`TaskListAct::ToNext`, `Later`, `Waiting`, `Rename`, `Drop`, `File`, `ToProject`, `Start`,
`AddNext` and `Confirmed`, and `EnghiRequest::ListAnswer`, whose `Debug` leaves the text out:

- **The keys**, as enghi.el's `enghi-task-list`'s, on a task: `n` Next (its project, then its
  context while contexts are on), `l` Later (its project, which it needs), `w` Waiting (whom it
  waits for, the task's own offered), `t` Rename, `x` Drop (after `y`), `f` File (the page's
  title, then its tags between commas, none needed), `p` a project of its own (its title and
  outcome, then the task's words as its next action, then its context), `.` Start (a next
  action at once, as Next lists it, a scheduled task whose day has come among them; another
  moves to Next first, asking as `n` does). On a project: `a` a next action (its words, then
  its context), `t` Rename and `x` Drop. `s` and a project's `m`, which read a date, come with
  the calendar (E5). The key table shows them in enghi.el's columns, which keeps the float at
  15 task rows.
- **A chain the host walks** (`app/enghi/asking.rs`), as commands cannot wait for keys: the
  host opens each prompt through `Dispatcher::read_for_host`, which labels it and runs
  `enghi-list-answer` with its answer, and asks a question whose `y` runs
  `enghi-list-confirmed`. An answer is taken only once the prompt the list opened has closed;
  one that closes with none (`C-g`, `n`; `n` since E5 by `enghi-list-declined`) ends the action, and the result line says
  "Cancelled". While one asks, the keys that act on a row or reload wait; moving does not.
- **The prompts:** a project from the active ones in a completion that keeps the list's order,
  the task's own first (added if it is no longer active), else `(none)` where it may be none; a
  name that is none of them asks `Create project "NAME"?`, then its outcome. A context from the
  contexts not archived, the task's first, else `(none)`, which clears it. A candidate stands
  for one project or context: a name that is empty, reads `(none)` or is another's too is
  shown with its id, and the answer is looked up among what the prompt offered. Whether
  contexts are on, and which there are, is asked of enghi (`/api/settings`, then
  `/api/contexts` if on) as the first of `n`, `.`, `p` or `a` starts, before its first prompt,
  and kept for the list until `g`; the list's eight calls are unchanged. That first prompt
  opens only while the list still shows, selected, with no prompt, search, jump, replace,
  menu, keys in progress, held input or macro over it, as no prompt opens from a background
  event over what the person does now; else the action is cancelled.
  The text prompts hold what the row has, as enghi.el's `read-string` does, and each keeps a
  history of its own.
- **Nothing is sent until the last answer** (`app/enghi/changes.rs`): one job, after which the
  lists come again, the row kept. A project named on the way is made then, first, so a prompt
  cancelled makes nothing; enghi.el's `n` makes it before the context's question. A change of
  the row carries the version it was read at as its key was pressed; the task `a` captures is
  moved at the version its capture returned, and stays in the Inbox if it has none. A project
  made on the way is not changed after it is made. A filing and a start carry none: enghi's
  API takes none for them.
- **What is said** follows enghi.el's words ("→ Next: T (P)", "Renamed: T", "→ Project: P
  (next: A)", "+ Next: A (P)", "▶ Started: T (⏸ Paused: …)"), in the result line, or the
  echo area withheld once the list closed. An empty title, whom a task waits for, a project
  `l` needs and an unchanged title stop the action and say why. A project made before a
  change that failed is said.
- **`f`** opens the new page in the browser through `Route::Wiki`, as this ADR's decision says;
  enghi.el's task list does not. The tags are a text prompt, as oso has no completion of
  several answers, so the tags' call went.
- **Answers:** one holding what was yanked from a buffer that may hold secrets, or over 1000
  characters, is not sent. The agent channel sees only each prompt's kind; the dev socket, in
  dev builds, shows a prompt's label, answer and candidates, as for any prompt.
- **In the app:** the thread's loop moved to `app/enghi/jobs.rs`, and the prompts' candidates to
  `app/enghi/asking/offers.rs`.

## The task list's dates (step 4, E5), as built

Approved on 2026-11-29, through the orchestrator, with the public items
`TaskListAct::Schedule` and `TaskListAct::Declined` (`enghi-list-declined`), and, in
`oso-core`, `Kind::Question`'s `no` and `Editor::ask_with_no`; a project's `m` is
`TaskListAct::Someday`, which a task's `m` already was:

- **`s`** on a task, as enghi.el's `enghi--task-schedule` (`app/enghi/asking/dates.rs`): the
  date prompt ([ADR 0193](0193-a-float-that-shows-a-buffer-and-a-date-prompt.md)), `Date: `,
  opened on the task's own day, else today; then `Repeat: `, a pick that takes any rule,
  enghi checking it, whose first candidate, the default, is the task's own rule, then `Does not
  repeat`, then the presets that fit the day with enghi.el's notes (`+1d` every day, `+1w`,
  `weekly:fri` every Fri, `+1m`, `monthly:4`, `+1y`, `yearly:12-04` on this date every year); a
  rule that is none of them is noted `current rule`. With a rule, `Stop repeating on a date?`,
  and on `y` `Last date: ` on the task's last day, else today. One `PATCH` then carries `state`
  `scheduled`, the day, the rule and its end, empty texts clearing them as enghi.el's do, at
  the version read: "→ Scheduled: T (DAY, RULE until END)".
- **A project's `m`**, as `enghi--triage-project-someday`: `Set a review date?`, and on `y`
  `Review on: ` on the project's own review date, else today. Its `PATCH` carries `status`
  `someday`, and `review_on` if one was given: with none, the date it had stays, as enghi.el
  sends none. "→ Someday: P (review: DAY)". A task's `m` changes it at once, as before.
- **`n` is an answer** to these two questions, as `y-or-n-p`'s: no end, or no review date. The
  task list asks each of its questions with `Editor::ask_with_no`, whose `n` runs
  `enghi-list-declined` as `y` runs `enghi-list-confirmed`; to its other questions (`x`, a
  project to make) `n` still ends the action, "Cancelled". `C-g` cancels any of them. Every
  other question of oso keeps `n` running nothing, which a guard keeps, the author's choice:
  `ask_with_no` is called only from `app/enghi/task_list.rs`, once, and no question is built
  by hand with a `no` other than `None` but in the builder and `oso-core`'s tests
  (`crates/oso/tests/architecture/questions.rs`, as the openers' guard). The author extended
  it on 2026-12-06 to wdired's two questions, each asked once, as Emacs's `y-or-n-p`
  ([ADR 0134](0134-a-directory-editor.md), "Editing names"), and on 2026-12-12 to the question
  of a `space-new` that duplicates another space, whose `n` enters that space
  ([ADR 0275](0275-finishing-a-space-landed-work-leftovers-and-one-question.md), step 7b), asked
  once from `app/sessions/spaces/duplicate.rs`.
- **A date answered** is taken only as `YYYY-MM-DD` in the years 0001 to 9999, which the prompt
  gives; anything else stops the action, "Not a date". A day enghi gave that is none, a year
  0000 among them, opens the calendar on today, and the date prompt gives no year past those
  even for nothing typed on its default (ADR 0193). The repeat's pick offers the task's own
  rule only as enghi gave it: one cut or written out (not plain ASCII) is left out, so `RET`
  never sends back what enghi did not hold.
- **The key table** has `s Scheduled` in `Move to` and `m Someday` in `Status`, as enghi.el's
  columns; its six rows make the float 29 rows high, so it keeps its 15 task rows.
- A task reads `recurrence_ends_on` and a project `review_on`, cut as any field; nothing of them
  is logged. The end-to-end flow (`e2e/enghi_dates.rs`) runs both against `fake-enghi`.

## The author's choices

On 2026-11-29, through the orchestrator: curl over a new HTTP crate; hidden until set up;
jejeje set up by `je` alone; `je` never downloaded; argument arrays with defaults, no shell;
the test results in a centred float; `template` and `version` kept; the four judges' hosts
only; `127.0.0.1` only; `tidy` on with `haiku`; `https` only, but for the configured enghi
origin. Then: a missing template directory is made, then opened; `je` is looked for at start
and at each reload; enghi has only `C-c n c` and `C-c n p`, no menu; the browser opens from
`RET` in the task list, from `f`, and for the GTD top.

For E4, on 2026-11-29, through the orchestrator: `f`'s tags typed between commas; `f` opens
its new page; a project named on the way made with the change, at the end; contexts asked of
enghi as an action starts, not with every reload; the dev socket shows the prompts as it shows
any; a filing and a start carry no version, as enghi's API takes none; a project's `m` with the
calendar (E5); an action's first prompt opens only while the list still shows.

For E5, on 2026-11-29, through the orchestrator: `n` to a question an answer where enghi.el's
`y-or-n-p` takes it as one, through a question that names a command for `n`; `C-g` still
cancels; a project's `m` on `TaskListAct::Someday`; the repeat's candidates as enghi.el's.

## Changes to accepted ADRs

- **[ADR 0127](0127-source-control-and-github.md), "Opening (Q5)":** "`oso_platform::process::open_link`,
  the system's opener …, takes only an `https` address". `open_link` stays as it is. A second
  entry beside it opens `http://127.0.0.1:PORT` with the port of `[enghi] url` and a path of
  enghi's routes that oso builds, and nothing else (above).

- **[ADR 0072](0072-floating-windows-the-minibuffer-and-questions.md), "`n` runs nothing":** a
  question may name a command that `n` runs, confirmed, as `y` runs its own
  (`Editor::ask_with_no`, E5); a question that names none runs nothing on `n`, as before.

## Consequences

- The one rule that keeps sockets out of oso holds, and the two loopback users share one
  audited transport.
- Each call costs a process start, a few milliseconds.
- curl must be installed: `/usr/bin/curl` on macOS and most Linux systems, `curl.exe` on
  Windows 10 and later, or `[enghi] curl`.
- `je` installed while oso runs shows up at the next reload of `config.toml` or start.
- `docs/dev/security.md` gains each rule as its step is built.

## Alternatives considered

- **`ureq` without TLS:** one process fewer per call, but it reverses ADR 0010's mechanical
  ban for a single local server, and adds `ureq`, `ureq-proto`, `http`, `httparse`, `utf-8` and
  `base64`, none of which `Cargo.lock` holds.
- **An HTTP client of oso's own over `std::net`:** no dependency, but socket and parsing code
  in oso, which is what ADR 0010 keeps out.
- **A CLI for enghi:** enghi has none for pages or captures, and writing one is outside oso.
- **Opening any `http` address on the loopback:** a task's or a file's URL could then reach
  any local service through the browser; only the configured origin and routes oso builds are
  needed.
