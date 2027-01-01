# Testing

## Principles

- Keep logic out of GPU and window code so that most behavior can be tested
  with plain `cargo test`.
- Prefer property-based tests (`proptest`) for positions, offsets and
  coordinate mappings, where boundary cases are easy to miss.
- `just ci` (check, lint, fmt-check, script-tests, test) must pass before every commit,
  except one that only adds or modifies `docs/**/*.md`: for that the commit hook
  runs `just ci-docs`, the checks that read documentation, without a build
  ([ADR 0342](adr/0342-a-docs-only-commit-runs-only-the-checks-that-read-docs.md)).
  `script-tests` runs the packaging scripts' tests on sample text
  (`packaging/macos/*-test.sh`), and `page-scripts`: node evaluates each of the
  scripts oso runs in a page (`crates/oso-browser/src/scripts/*.js`) and checks
  that its object has the members `members.txt` there names, each a function.
  `scripts.rs`'s tests check oso's calls against the same list. Without node
  the check only says so, except on CI, where it fails.
  `opencode-plugin` does the same for oso's plugin for opencode: node runs its
  hook with a stand-in for opencode, and checks which reads it makes a question and
  which requests about a script's calls it answers.
  oso's formatters for Rust's enums and for the items of Objective-C's lists in LLDB have
  their tests beside them (`crates/oso/src/app/debug/rust` and `objc`), on types and values
  made by hand, without LLDB.

## Test pyramid

Decided in [ADR 0037](adr/0037-test-pyramid.md). Lower layers have many fast
tests; higher layers have few.

```
              manual checks (IME, real keys, look on macOS)
            E2E over the control socket       few
          pixel tests (Metal, lavapipe)       few
        text-grid snapshots                   every visible feature
      command scenario tests                  every command
    unit, property, reference-model tests     most
  alongside: fuzzing, performance budgets, mutation testing, coverage
```

### Rules

- A bug fix adds a test at the lowest layer that reproduces the bug.
- Every command gets scenario tests (`add-command` skill).
- Every feature that changes what is drawn gets text-grid snapshots.
- Pixel tests and E2E tests cover seams between components and critical
  flows only, never logic a lower layer can test.
- Snapshot updates are reviewed like code.
- A behaviour taken from Emacs that is keys on a text is an Emacs probe, not a
  result pasted into an ADR or a comment ([ADR 0273](adr/0273-emacs-behaviour-recorded-once-and-replayed.md)).

### Emacs probes

What Emacs does with keys on a text is recorded once and replayed in
`just ci` ([ADR 0273](adr/0273-emacs-behaviour-recorded-once-and-replayed.md)).
The files are in `crates/oso/src/dispatch/emacs_probes/`:

- `probes.txt`: the probes. Each one has keys in Emacs notation, a text with
  `-!-` at point and optionally `-m-` at the mark, and the file name that picks
  the mode. The file's head says the format.
- `recorded.json`: what `emacs -Q --batch` did with each probe, stamped with
  Emacs's and Org's versions. `just emacs-probes` writes it with the local
  Emacs in a scratch home. Run it after adding or changing a probe, and commit
  the result.
- `divergences.txt`: one row per difference oso means to have,
  `PROBE ADR FIELD`. The field is `point`, `mark`, `region` or `text`.

`dispatch/emacs_probe_tests.rs` runs each probe through the `Dispatcher` and
fails:

- when a result differs from Emacs's and no row accepts the difference;
- when a row no longer holds: its probe matches Emacs again or is gone, or its
  ADR is missing;
- when the probes changed after the recording.

A difference no ADR accepts is a bug: fix it, and do not add a row for it.

### Text-grid snapshots

The screen is rendered as a grid of characters and compared as text with
`insta` ([ADR 0045](adr/0045-text-grid-snapshots.md)). They need no GPU, so
they run on every OS in `just ci`, and both people and agents can read the
diffs. An open prompt's float comes after the frame: where it is, then its cells, with its
ring as a box of `┌─┐` and the window's hollow cursor beneath it marked `o`
([ADR 0072](adr/0072-floating-windows-the-minibuffer-and-questions.md)). Beside a list with a
preview, each row goes on after `│` with the preview's row, its hollow cursor as `o`; below a
row, a line between `:` marks a candidate's matches with `*` and, in a project search's preview,
the row's match with `#` and the others in view with `~`, from `Editor::preview_cells`
([ADR 0114](adr/0114-projects-trust-finding-files-and-searching-a-project.md)). The completion
popup at point comes after that: `popup at row R, column C: rows x columns`, then its rows, the
selected one after `>`, what matched marked `*` below
([ADR 0138](adr/0138-language-servers.md), step 9). Decorations will show up once they exist.

```
keys: C-f
=                    =
│日本語 a\xFF        │
:<>^^<>  ~~~~        :
│                    │
"                    "
```

A frame is its regions from the top ([ADR 0057](adr/0057-frame-layout.md)). Each
row of the text area is a line between `│`, the window's status row's is between `=` and the
echo area's between `"`. Those two draw the spans the app draws. The status row comes first,
as the header the app has by default ([ADR 0300](adr/0300-a-pane-header-in-place-of-the-modeline.md));
it holds the modeline's spans in their order, not the header's pill and right group, which the
app's scene tests check. A scenario that asks for `window_line = "modeline"` has the row last.
Below a row that needs it, a line between `:` marks its cells:

| Mark | Meaning |
|---|---|
| `^` | the cursor box, over any other mark |
| `<>` | the two cells of a wide cluster |
| `~` | a cell of an escape (`^M`, `\xFF`) |
| `#` | a cell of a boxed character: invisible (`U+202E`), or past a display cluster's limits (`U+0301`) |
| `]` | a boxed character's last cell, so that two boxes side by side read as two ([ADR 0089](adr/0089-built-in-themes-switched-at-run-time.md)) |
| `w` | a whitespace mark's cells, `»`, `□` or `·`, while whitespace is shown ([ADR 0097](adr/0097-visual-aids.md)) |
| `m` | the wrap mark's cell, `↩` in the last column of a row that continues ([ADR 0100](adr/0100-soft-wrap.md)) |

Below the row with an input method's preedit, a line between `_` marks its
underline with `-`, and the segment being converted with `=`
([ADR 0069](adr/0069-macos-input-method.md)).

Below a row with a region, a line between `+` marks the cells it fills with `*`,
from `Editor::region_cells`, as the renderer fills them
([ADR 0071](adr/0071-mark-and-region.md)). The same line marks the current isearch match
with `#` and the other matches in view with `~`, from `Editor::search_cells`
([ADR 0082](adr/0082-isearch.md)), and the current line's band with `l`, trailing
whitespace with `t` and the cursor flash with `f`, from `Editor::current_line_cells`,
`Editor::trailing_cells` and `Editor::flash_cells`
([ADR 0097](adr/0097-visual-aids.md)). The flash shows at full strength when a step's last
key flashes, as `Editor::flashes` says after each key. The visual aids start off in every scenario, so a
snapshot shows only those it turns on. A review buffer's bands, from `Editor::review_cells`, are
`a` and `r` for added and removed lines, `A` and `R` for their refined words, `h` for file and
hunk headers and `c` for comment cards ([ADR 0122](adr/0122-agent-review.md)).

A jump's matches are `~` on the same line, and its labels, from `Editor::jump_cells`, are `J`
under each one's first key and `j` under the keys after it, over every other mark. A line
between `@` below gives the keys at their cells
([ADR 0116](adr/0116-migemo-and-jumps.md)). A jump's matches and labels show in every window.

With line numbers on, or a sign column, each of a window's rows begins with the gutter's text,
from `Editor::gutter_into`, then `┆`, and the lines of marks below it are shifted by as much
([ADR 0097](adr/0097-visual-aids.md)).

In a buffer a language server follows, the gutter's first cell is its sign column, with `E`,
`W` or `I` for a line's sign, from `Gutter::signs`. A line between `%` below a row marks with
`E`, `W` and `I` the cells of each severity's wavy line, the most severe where they meet, in
lower case where the text is faded too, and with `u` the cells only faded; a line between `$`
marks struck cells with `s`. Both come from `Editor::diagnostic_cells`, and the modeline has the
server's `lsp` and its counts ([ADR 0138](adr/0138-language-servers.md)).

A server's description at point comes after the echo area, below a line such as
`description at row 1, column 0: 13 x 50`, where its float is, each of its rows between `┊`,
as `Editor::hover_screen` gives them, wrapped to its width, with no cursor (ADR 0138, step 10).

With several tiled windows ([ADR 0112](adr/0112-window-splits.md)), each comes in the
tree's order after a line such as `WindowId(1) at row 6, column 0: 5 x 24, selected`, which
gives its first row, with its rows and its status row. A window with a divider at its right
ends each of those lines with `┃`. The status row of a window that is not selected is between
`-`, its cursor is `o`, and it has no region, band, flash or isearch match. Beneath a prompt
every status row is between
`-`, but the window the prompt came from keeps its region and band. A frame of one window has
no such line, so it reads as before.

`▌` and `▐` stand for a wide cluster that an edge of the window cuts in half.
Text that reads like an escape has no mark, which is how the two differ. `]`
shows where one box ends and the next begins, as the renderer's 1-pixel gap does. The
padding before the closing `│` shows the row's width whatever font the diff is
read in.

**To write one,** add a test to `crates/oso/src/dispatch/grid_tests.rs`. It
lives there because `oso` is a binary crate, so `tests/` cannot reach the
`Dispatcher`:

```rust
#[test]
fn page_keys_scroll_by_a_screen() {
    let text: String = (0..12).map(|i| format!("line {i:02}\n")).collect();
    // A name, the file's bytes, the window's rows and columns, gutter and text, and the keys of
    // each frame. "" is a frame with no new keys. Keys add up from frame to frame.
    check("page_scrolling", text, (5, 12), &["", "C-v", "M-v"]);
}
```

`check_frame` takes the rows and columns of the whole frame instead, for scenarios
about the frame itself. A step `run:` and a command's name, with a count after a space, such
as `run:enlarge-window 2`, runs that command as the control socket's `run-command` does, for
commands with no keys.

Use a small window, write control and invisible characters as escapes in the
test, and keep a scenario to one idea.

**To update them,** run `just snapshots`, read `git diff` as you would code,
and explain each change in the pull request. `just ci` never accepts a
snapshot: a new or changed one fails it, and so does a `*.snap.new` file that
a plain `cargo test` left behind. `just snapshots` clears those; delete one by
hand if its test is gone.

The grid draws through the code the renderer uses
(`DisplayCluster::for_each_run`, `Window::cursor_point`,
`motion::cursor_cells`, `frame::cursor_rect`). Anything drawn that a test cannot
see this way belongs
in the same code, not in the renderer. What happens after the cells, such as
glyph placement and colors, is left to unit tests of the quads and to pixel tests.

### Guard tests

Some tests check the repository rather than behavior:

- `crates/oso/tests/workspace_lints.rs`: every crate uses the workspace
  lints.
- `crates/oso/tests/architecture`: dependency direction, confined crates,
  file sizes, `static` items, module headers, conflict markers, and where the
  control directory may be made, listened on, cleaned or written to: only the
  dev tooling, until the agent channel's start command joins it
  ([ADR 0085](adr/0085-agent-channel-and-oso-mcp.md),
  [ADR 0038](adr/0038-architecture-guardrails.md),
  [ADR 0039](adr/0039-architecture-guardrail-mechanics.md),
  [ADR 0041](adr/0041-module-responsibility-headers.md),
  [ADR 0042](adr/0042-statics-snapshots-and-render-errors.md)).

Each check comes with a unit test on a fixture that shows it catches a
violation, so a broken parser cannot pass silently.

The conflict marker check reads every UTF-8 file in the repository and names each
marker by file and line. It cannot ask git what is tracked, so it keeps its own copy
of what `.gitignore` covers, other sessions' worktrees included. A file not yet added
counts too, such as an editor's backup of a conflicted file. Delete it: adding it to
`.gitignore` does not stop the check. A line of exactly seven `=` fails too, as a
conflict resolved by deleting only the outer markers leaves it behind. That also
fails a Markdown heading underlined at that length, so write headings with `#`. To
show a marker in a doc, indent it.

### Test quality

Three measures ([ADR 0037](adr/0037-test-pyramid.md),
[ADR 0050](adr/0050-test-quality-checks.md)). None of them fails the build for
what it finds.

**Mutation testing** (`just mutants`, weekly in `mutants.yml`) changes
`oso-core` one small edit at a time, such as `<` to `<=`, and runs its tests
against each. Each mutant ends in one of four lists:

| List | Meaning | What to do |
|---|---|---|
| `missed.txt` | the tests passed: nothing noticed the change | triage it |
| `caught.txt` | a test failed | nothing |
| `timeout.txt` | the tests did not finish in 30 s, usually an endless loop | nothing, unless a slower test makes it grow |
| `unviable.txt` | the change does not compile | nothing |

The lists are in `mutants.out/` after a local run, and in the workflow's
`mutants` artifact and job summary. The weekly design health issue shows the
counts and the first 100 missed, from the last run.

**To triage a surviving mutant,** read its line and ask whether any input could
tell the two versions apart:

1. **It can:** this is a gap in the tests. Add a test in `oso-core`, at the lowest
   layer, that fails with the mutant. `cargo mutants -p oso-core -f FILE --re
   'in FUNCTION'` checks it in seconds. A test in the tip crate does not count:
   the run tests `oso-core` alone, as the logic should be testable there.
2. **It cannot, in any input:** the mutant is equivalent. Add a pattern to
   `exclude_re` in `.cargo/mutants.toml`, starting at the mutation's column, and
   prove it in a comment: name what makes the two versions the same. `just
   mutants-exclusions` checks that each pattern matches the one mutant. If the
   proof shows that code is removable, remove it instead. If it comes down to
   "tests happen not to reach it", the mutant is not equivalent. A mutant that
   changes only speed is excluded if the cost stays within a chunk or a constant,
   and stays in the list if a test could pin it, such as a chunk count.
3. **Not worth a test yet:** leave it in the list. A surviving mutant fails
   nothing, and the list is a queue. It is worked through in the refactoring
   pull requests that the weekly report feeds, smallest functions first, and
   anything in the path of a real bug goes first.

**Coverage** (`just coverage`, `coverage.yml`) is in the job summary of each
push to `main` that changes more than docs, and of the nightly run: lines, functions and
regions per crate, then per file. Use it to find code no test reaches, not as a target. It measures `cargo test`
on Linux with the dev features, so:

- The window, the event loop and the GPU do not run: `crates/oso/src/app.rs`,
  `crates/oso/src/app/` and much of `oso-render` read at or near 0%. That is
  expected. The end-to-end tests and checks by hand cover them, and this does not
  count those.
- Code for other OSes, such as CoreText on macOS, is not compiled and so not
  counted at all.
- `crates/oso-core` is the number that means the most. It holds the logic, and
  everything in it can run here.

**The time budget** is 30 seconds for the whole test run on the author's Mac.
`just test` builds each of its two runs without running a test (`cargo test --no-run`), then
times them, so compiling does not count, and neither do coverage and benchmark runs. Outside CI the
two run at once, and what they say comes at the end, a failed one's last. On the author's Mac, in use,
they took 133 to 149 s on 2027-01-01, well past the budget, and 223 to 236 s one after the other.
`just test-time` runs `just test` and warns past the budget. On Linux, CI's `just ci` warns past
60 s, from the same number, without running the tests again. A warning there never fails
the build, and it is a reason to run `just test-time` on the Mac, which decides.
The second run leaves out `oso-core` and `oso-syntax`, whose test binaries features cannot
change, and on macOS the tests start the git that `/usr/bin/git`, xcrun's shim, would start
([ADR 0050](adr/0050-test-quality-checks.md)).

## Testability by layer

| Testability | Layer | Strategy |
|---|---|---|
| High | `oso-core`: buffers, selections, display model, registry, keymaps | inline unit tests and property tests |
| High | pure coordinate functions | unit tests |
| Medium | command scenarios: key sequences to state | tests in `crates/oso/src/dispatch.rs` with no window |
| Medium | what is drawn: key sequences to the cell grid | text-grid snapshots in `crates/oso/src/dispatch/grid_tests.rs` with no window |
| Medium | the running app | end-to-end tests over the dev control socket: `just e2e` in `crates/oso/tests/e2e` |
| Low | `oso-render` GPU code | logic split out and unit-tested; pixels checked by `just pixel-tests` |

## Test levels

### Level 1: logic tests, no GPU (always)

- Run in `cargo test` and `just ci`.
- Cover:
  - cursor and selection motion, including multiple cursors
  - scrolling rules as pure functions (`oso_core::window`)
  - streaming file decoding against a whole-file reference, with every
    split (`oso_core::decode`)
  - buffer edits on Japanese text and emoji
  - display-model mappings in both directions, with folds, inlays and wraps
  - keymap resolution and command dispatch
  - what a frame draws (`oso-render`'s `scene`): pane regions, draw order, what each
    layer holds, clipping, rows per pane and a full atlas, with a fake text system
    and a fake atlas
  - safe save on a scratch directory, with no window and no thread (`saver::run`):
    permissions, links, conflicts and that nothing is left beside the file. Modes that
    need another owner or group are pure functions, as tests cannot make those files
- Reach every command through the registry, as a user would. Key
  sequences run through the tip crate's `Dispatcher` with no window, for
  example `C-f C-f C-b` to a cursor position (`crates/oso/src/dispatch.rs`).

### Level 2: end-to-end tests over the control socket

`just e2e` starts real dev builds and drives them over the control socket
([ADR 0037](adr/0037-test-pyramid.md), layer 5;
[ADR 0049](adr/0049-end-to-end-test-harness.md)). `just e2e 20` repeats the
suite. On macOS it runs on oso's own window layer, and on Linux on winit
([ADR 0070](adr/0070-windowing-and-input-without-winit.md), stage 3). It runs on the author's Mac, on Linux CI with Xvfb and lavapipe, and on macOS
CI, and it is not part of `just ci`, because windows open and take the focus. Leave
the keyboard and mouse alone while it runs: real input reaches its windows too, and
what you type goes into their buffers, which can fail a flow. End an instance you started by
hand through its own exit (`oso ctl exit`), with no prompt or search open: one killed while one is
cannot give the person's input source back ([ADR 0158](adr/0158-japanese-in-prompts-and-review-drafts.md)).
A dev instance started by hand with `OSO_DEV_NO_ACTIVATE` set shows its window without taking
the keyboard from the app in front: it does not activate, and its window is ordered front
without becoming key. Its window shows as unfocused until the dev socket's `focus` gives it the focus
in-process. No release build reads or holds the name (`just release-safety`).

**On the Mac's CI the flows run in two programs at once** (`just e2e-two`,
[ADR 0381](adr/0381-a-hidden-second-end-to-end-run-on-the-mac.md)). The flows that
`crates/oso/tests/e2e/hidden_flows.txt` names run with `OSO_DEV_NO_WINDOW`: their oso never shows a window,
is told once that it has the focus, and counts a frame it built whole as shown. All others run with real
windows, as in `just e2e`, so a new flow needs nothing. Each line of the output says which program it is
from.

- Put a flow on the list only if it passes when oso has lost the focus and when its window is covered,
  and if it reads no pixels. The dev socket's `focus` plays the first. Nothing in the repository plays
  the second: check it in a scratch copy that is told `Occluded` once its window is up.
- Keep it off the list if it is about the window, the keyboard's way in, the input method or the screen.
- A listed name that no flow has fails `just ci` on macOS, as it would run nothing.
- oso refuses `OSO_DEV_NO_WINDOW` without the dev socket, and without an absolute `OSO_STATE_DIR` that is
  outside the default state directory.

On macOS, `just e2e`, `just e2e-remote`, `just perf` and `just perf-remote` first read how many
Mach ports WindowServer holds (`.github/scripts/window-server-ports.sh`) and open no window if
it is over 200,000. Runs leave ports behind, and at about 305,000 macOS kills WindowServer,
which ends every login on that Mac. Log every user out and in again, or restart the Mac, then
run it again. The count is printed before and after each run; if one run adds tens of thousands,
look for a new leak ([ADR 0049](adr/0049-end-to-end-test-harness.md)).

After every 100 instances the flows have started and ended, the run prints a line with the medians
of those 100: from the spawn until the socket answers, from the spawn until the window has its
surface, and from the flow's end until the instance is gone. `cargo test` does not hide it, so it
also shows in a run that passes or is stopped later; a run of fewer instances prints none. Compare
it with earlier runs on the same machine. If the times grow by seconds from run to run while Linux's
do not, the Mac is slow and not oso: restart it before runs take longer than their job may.

`just e2e-remote "TESTS" REF` runs chosen flows on the Mac in `OSO_PERF_HOST` instead, as
`just perf-remote` does, so that their windows and input source switches stay off the Mac
you work at. TESTS are one or more test names, space-separated, given to the test binary as
filters; each must select at least one flow: before anything is copied, the recipe lists
what each selects and stops on one that selects none, which a misspelt name would otherwise
turn into a passing run of no tests; REF, if given, is built from git alone, as
`perf-remote`'s base, and otherwise the working tree is. It builds the flows, `oso`, `fake-lsp-server` and `fake-typewhisper` here,
in `target/e2e-remote`, apart from `target/debug`, so builds and commits may go on during a
run. It copies them to a new directory of the ssh user's `~/oso-e2e`, runs them there with
`--ignored --test-threads=1`, and a `HOME`, `OSO_STATE_DIR` and `TMPDIR` inside that
directory, and removes it afterwards, also when the connection drops. The output streams
back and is kept in `target/e2e-remote/runs/`, and the recipe exits with the flows' status.
The flows find the copies through `OSO_E2E_BIN_DIR`, which must name an absolute directory;
unset, they run what cargo built where it built it.

The host needs the ssh user logged in to a GUI session, as for `perf-remote`: a process
started over ssh opens windows in that user's session. It never runs as, or touches, the
user of the self-hosted CI runner ([ci-runner.md](ci-runner.md)). Before it starts, it waits
while that Mac's e2e runner has a job (while `actions-runner`'s worker runs; the second
runner, `actions-runner-2`, opens no windows), while a `perf run`
is running, or while another `e2e-remote` holds `~/oso-e2e/lock`, for at most 40 minutes. A
job that starts during a run cannot be held off, so the run says when one did, and a failure
then may come from it. The flows that send Apple events through `osascript` may need that
user's Automation permission on the host.

| Flow | The seam it checks |
|---|---|
| keys and commands | socket to UI thread to window: `send-keys`, `run-command`, the cursor, scrolling, the visible text, `oso ctl --pid` and its exit status |
| screenshot | window to renderer to PNG: the window's size, the cursor moves by a row of cells, and text pixels (see below) |
| invalid bytes | file to loader to buffer: read-only, with `invalid_bytes` |
| secret files | path judgment to every way out: `get-state` with no positions and nothing an edit or a save changes, `get-text`, `screenshot`, `check-handover` and `export-state` refused for one reason, `take-timings`, `*Messages*`, the echo area and the log, also through a symlink and after a motion and an edit, and `show-buffer` allows them again |
| modeline and echo area | a key that changes only the echo area to a frame; the bidi warning; `*Messages*` holds no restart, and takes no typing |
| restart handoff | `export-state` in one process to `import-state` in another, without cargo; a wrong version leaves the new one clean |
| unsaved text | an edit changes the generation, which a guarded `exit` then refuses, and no `check-handover` or `export-state` quotes it; an ordinary `exit` still goes; an edit queued behind an agreed exit is refused |
| carried text | unsaved text, its region and its kill go across in pieces to a new instance, which saves them to the file; a buffer over 1 MiB goes in many pieces; an unsaved `.env` holds the restart by name; `dev-message` reaches the echo area and `*Messages*` (`handover.rs`) |
| exit | `C-x C-c` and `exit` end with status 0 and remove the socket |
| save | keys to a file read from outside, with nothing left beside it, and a restart then carries nothing and reads the file again |
| emergency save | a panic outside a command, a caught one, an end nobody agreed to, a confirmed exit and, on macOS, a real request to quit (on oso's own layer a quit Apple event with a logout reason), to copies read from outside: the text exactly, the modes, no secret buffer, and no text in the log |
| exit guard | `C-x C-c` asks with unsaved text, and `y` ends the process and leaves the file as it was; after a save it asks nothing, and a save that fails after a confirmed exit keeps the instance and the text. On oso's own macOS layer a person's quit, as another app sends it, asks the same question, `n` stays and `y` goes with nothing written (ADR 0084). What makes it ask again is tested through the `Dispatcher` |
| prompts | `M-g g` reads a line in a float and goes there, `C-g` runs nothing, `M-g M-g` shows `line:column` behind the float with nothing moved, says `Enter a number.` and goes there on `RET` (ADR 0233), the IME off in a prompt and on after it, the exit question on `n` and `y`, a passphrase withheld from `get-state`, screenshots and the log, and a restart held while a prompt is open (ADR 0072) |
| buffer lines | `M-s l` lists a file's lines from the cursor's on `oso-lines`, typing narrows them, the preview shows the buffer, `RET` goes to the match with the place before as the mark, `C-g` leaves the cursor, and beside a buffer that may hold secrets `get-state` shows nothing of the prompt and the log nothing of the secret (`lines.rs`, ADR 0154); `M-s o` there lists a file opened through a link, and its changes reach that file (`results.rs`, ADR 0368) |
| projects | `C-x p f` walks a scratch project on the walker's thread and `RET` visits a file; `C-u` lists only directories, then one as a project; `M-s r` searches it with no split, and `C-M-n` draws each row behind the float, an open buffer at its place or the file's lines read, never a file that may hold secrets (ADR 0233); `trust-project`'s `y` writes `trusted-projects` beside the `--config` file, a new instance reads it back, and `untrust-project` removes the line, with the modeline's `restricted` following; `C-c p p` lists the projects under `[projects] search-path`, the current one last, and `RET` opens dired at the root (`projects.rs`, ADR 0114, ADR 0197) |
| undo | over 100,000 lines `!` replaced, keys typed after `C-z` wait and run after it, `get-state`'s `undoing` and the echo area say how far, a restart waits for it, `C-g` cancels an undo and a redo and drops the keys, and an agent's `undo` replies when it ends or the person cancels it (`undo.rs`, `agent.rs`, ADR 0119) |
| jumps | `M-j` reads a string and its labels show after `[jump] timeout`, with `get-state`'s `jump` following its stage; a label moves the cursor, also into another window, which it selects; `M-g f` labels line starts; around a secret buffer `jump` is only `{"active": true}` and the log holds nothing of it (`jump.rs`, ADR 0116) |
| Flutter | the fake `flutter` in a made-up SDK behind a `.fvm` link: a device chosen, kept over a restart, and forgotten for good; an emulator started and made the device; an app run on the device chosen, its log shown with no debugger's token, one a project, ended by `flutter-quit` and by `C-x C-c`, which names it; a reload done, and a restart that fails, which shows the log, whose place opens the file; arguments kept, whose run's log an agent reads, and a value among them, which is not kept on disk and whose run's log it does not read; the menu hidden until a package is visited, and `flutter pub get`, whose words show only when it fails, and to no agent; the daemon ends with oso (`flutter.rs`, ADR 0343) |
| devices | a made-up `simctl` and the fake device helper: a live picture drawn, in two windows by one helper, turned, hidden with its helper gone, shown again and off; a part that is missing leaves stills with its reason said once, until `g`; with no helper, stills and no words; the mouse, the wheel, `h` and `l` touch a live device, one that takes no touch says so, and a finger comes up at a lost focus, a prompt, another window, a turn, a hidden device and an exit, and never reaches the helper after one that died (`device.rs`, ADR 0357); an agent's look at a lent device (`device_look.rs`), and its taps, scrolls and texts, which wait for the person, need a window and end with the loan (`device_act.rs`); an Android emulator lent to an agent, which sees its picture and does only what names no element (`device_emulator_lent.rs`, ADR 0380) |
| language servers | the fake server through oso's session threads: a start on a visit, edits reaching its copy, crashes, diagnostics counted, listed and gone to, definitions and references, their lists drawing a row behind the float on `C-M-n` (ADR 0233), completion, the description at point, code actions picked and applied, a rename shown and applied or dropped, Dart's server from a made-up SDK behind a `.fvm` link and none for a link that leads elsewhere (ADR 0343), Python's from the project's `.venv`, and a worktree given its main repository's, and two servers for one buffer, with one set of diagnostics, one list of actions that a slow one does not hold up and `C-g` stops, and formatting by the second (`python.rs`, ADR 0347), SQL's told each file's dialect and again when it changes, and a program that ends at once said (`sql.rs`, ADR 0348), and an agent's `diagnostics` and `state` counts over the channel (`lsp.rs`, ADR 0138); `M-s o` in the list of references lists them in a buffer, where a change to one outside the root is refused, and in the list of diagnostics with their messages, where `g` lists them again after a change; an apply is taken back, but for a file edited since (`results.rs`, ADR 0368) |
| cleanup | a failing test leaves no process, socket or scratch directory, and another instance's buffers stay; where `CI` is set, so does the rest of its state |

**What it asserts differs by OS.** Linux has no text backend
([ADR 0036](adr/0036-text-system-and-glyph-atlas.md)). Its screenshots show the
background and the cursor box, so a flow checks the cursor on a file of empty
lines, which looks the same everywhere, and text pixels only on macOS. Linux
having no text pixels is asserted too, so the line changes when it gets a backend.

**Pixel checks must be able to fail.** A difference the flows know of is pinned to its one
failure, as above, rather than skipped. A picture's colour is matched with `png::near` and
`PICTURE_LEVELS`, a tolerance measured and written beside it; the helpers in `png.rs` have
tests, run by `just ci`, that show they see a pixel one level past it and refuse a file they
cannot read. A failed flow copies its last screenshots to `$OSO_E2E_ARTIFACTS/<test>/`, which
`e2e.yml` sets and uploads on failure; set it locally to keep them.

**To add a flow,** add an ignored test under `crates/oso/tests/e2e/`, and only
if a component boundary or a critical flow has no test yet. Motion, widths,
decoding and the grid belong in the layers below. Use `Scratch` for files, with
fake secrets only, and `App`, which addresses its own instance by process ID and
stops it even when the test panics. Begin with `App::wait_until_ready`. Creating the
surface can hold the UI thread for longer than the server waits, so until a state has
shown the surface, and only until then, it tries again after a request with no reply.
From then on no reply fails the flow, in that call too, so that a freeze does not go
unnoticed. Wait with `App::wait_for`, never a sleep:
`send-keys` and `run-command` have finished when they return, and anything else
is polled through `get-state`. Failure messages name what was expected and never
quote buffer text, so use `assert_visible_row`, and do not `assert_eq!` on a state
that holds text.

**Flows with native sessions** run them through their hosts on macOS, as `[sessions] host` is
on unless set (ADR 0312, step 7b). The flow types that may start one (`sessions/native`'s and
`worktrees`' `Flow`, and the dictation flow's composer) each have a runtime directory of their
own (`session_hosts::Runtime`), a short scratch `XDG_RUNTIME_DIR`, so that their instances' and
hosts' sockets are never the person's. An instance whose flow gave it no runtime directory and
that has a host as its child when it ends fails its flow, and the host is sent `SIGTERM`,
checked by its start time. The flows of what a restart does to a session with no host (ADR
0165 part 4c, ADR 0281's carry, the restart's wait for a turn, and the reconnection and the
turns shown after a resume, and a card that holds a restart) set `host = false`, saying why; only
they start with `OSO_DEV_NO_NATIVE_PIPES`, as a hosted session's restart would end it too.

**Hosted flows** (`sessions/native/hosted_*`, macOS only, step 7a) are those of the hosts
themselves. `App::crash` kills only the harness's own child, with `SIGKILL`; at the end, the
runtime directory sends `SIGTERM` only to the hosts in it that a look proves run the host built
beside the oso under test, checked by their start time, and leaves any other. A flow whose oso
restarts finds the new instance in that directory (`App::started_by_a_restart_of` or
`App::started_by_a_restart_in`) and ends it by its start time, only while that still matches.
Their stand-in `claude` says again each message it takes, with the transcript's uuid, as the CLI
does. `just e2e` builds the host beside oso.

**What is still manual,** through the `verify-in-app` skill or by hand: resizing
the window, a real mouse wheel and trackpad (the `wheel` method stands in for them),
real mouse buttons and the click that brings the window to the front (the `mouse` method
stands in for the buttons),
real OS key events, the window's close button, leaving while a save runs, IME, and
`oso dev`'s build loop, with Ctrl-C and closing the terminal.

**Layers in real pixels.** No feature draws a pane above another yet, so no flow can see
it. `just pixel-tests` runs five ignored tests in `oso-render`'s `paint`, which draw panes
on a real GPU with a block for a glyph and read the pixels: an opaque pane hides the text
under it, a pane's text goes over its background, both layers draw their own ranges, a
glyph stops at its pane's edges, and the frame's top row keeps its band. They are ignored
because `cargo test` must not need a GPU. `e2e.yml` runs them on Linux with lavapipe and on
macOS, on `main` and on a branch when started by hand. The glyphs come from a fake text system, so they assert the same on both, and a
failure on Linux is real. There are no stored images to compare. Once M2-16 draws floats,
a flow can take over.

**Themes** ([ADR 0089](adr/0089-built-in-themes-switched-at-run-time.md)): a unit test checks
the contrast of every face's pairs in every theme, with no GPU. A pixel test keeps the text
gamma curve. `OSO_THEME_SAMPLES=<dir> cargo test -p oso-render -- --ignored theme_samples` draws
two sample frames of every face in each theme off screen, with the OS's font, and writes their
RGBA pixels and a table of each pair's contrast, for choosing colours.

The socket's methods, for flows and for agents following `verify-in-app`, over
the dev control socket ([ADR 0023](adr/0023-control-socket-protocol-and-restart.md),
[ADR 0032](adr/0032-control-socket-transport.md)):

- `send-keys` sends input in Emacs notation, through the same path as keys from
  the window ([ADR 0033](adr/0033-key-presses-and-notation.md)).
- `run-command` runs a registered command by name, with a numeric argument of at
  most 10,000 if it takes one, or else a prefix argument the keys left. Command errors
  and panics come back as error responses.
- `get-state` reads the state as JSON: every buffer (name, path, whether it may
  hold secrets, read-only reason, whether it is modified or being saved, line ending,
  BOM, invalid-byte count, loading progress, size, whether highlighting has reported),
  every window with its selections, the selected window's
  buffer, cursor and scroll position, its visible text, the keys of a pending
  prefix, what the modeline and the echo area say, and the surface size. The visible
  text stops at 128 KiB and says so with `truncated`. A secret buffer has no text, no
  cursor, no scroll position and no selections, and no size while it has edits
  ([ADR 0058](adr/0058-word-motion-prefix-argument-and-secret-positions.md)). While one is
  shown, `modeline` and `echo` are left out
  ([ADR 0063](adr/0063-modeline-echo-area-and-internal-buffers.md)).
- `get-state`'s `window_input` says whether the window system ever brought the instance a key,
  text, a click or a turn of the wheel, never what or how much. A flow's input goes through the dev
  socket, so the harness fails a flow at once when it is true: `a key from outside the test
  reached the window`. As a password may have been typed, that flow then shows neither its log nor
  its screenshots. What `post-native-keys` and `post-native-click` post comes the same way,
  and counts.
- `get-state` also gives `kill_ring`: the number of entries and the newest one's pieces,
  at most 16 of 1 KiB each, leaving out entries killed from a buffer that may hold secrets,
  and null while one is shown; and `clipboard.waiting`, while a yank waits for the
  clipboard ([ADR 0074](adr/0074-the-kill-ring-and-the-clipboard.md)).
- `clipboard` reads the clipboard in memory, or with `text` (and `concealed`) sets it as
  another app would. It works only in an instance started with `--clipboard memory`, which
  the harness always passes, so no flow touches the person's clipboard. Text marked
  concealed reads as null. With `image` (`png`, `jpeg`, `gif`, `webp` or `tiff`) and `bytes`,
  an array of byte values, it puts an image there in place of the text
  ([ADR 0142](adr/0142-attaching-the-clipboard-s-image-to-a-session.md)). An image kept for a
  session must be a real one: oso walks it to take its metadata out and refuses what it cannot
  walk ([ADR 0264](adr/0264-stripping-metadata-from-the-clipboard-s-image.md)), so flows use
  the e2e harness's `png::TINY`.
- `wheel` scrolls as the mouse wheel (`lines`) or the trackpad (`pixels`) would, each
  `[x, y]`, with the pointer `at` a pixel (`x`, `y`) or the middle of a cell (`row`,
  `column`), or nowhere. It says which window it scrolled, by id, and whether its view
  moved, null for a buffer that may hold secrets ([ADR 0112](adr/0112-window-splits.md)).
- `mouse` presses or releases a button (`"press"` or `"release"`: `"left"`, `"middle"` or
  `"right"`) or moves the pointer (`"move": true`), `at` a pixel or a cell as for `wheel`,
  with `"shift": true` and `"command": true` or not (Command for a terminal's links, ADR
  0120, "OSC 52 writes and links, as amended"). A terminal's state in `get-state` says its program's `mouse`
  mode ([ADR 0120](adr/0120-the-terminal.md), step 4b-2).
- `focus` with `focused` gives the window the keyboard's focus, or takes it away, as the
  window system would. Xvfb on CI has no window manager, and may say oso's window lost the
  focus and never give it back; a session counts as seen only in a focused window
  ([ADR 0121](adr/0121-agent-sessions-and-spaces.md)). `get-state`'s `sessions.focused`
  says what oso believes.
- `window-focus` is the window system's focus event itself, with what follows it: open files
  and the configuration are looked at again, adoptable sessions listed, and the binary looked
  at for a change ([ADR 0133](adr/0133-keeping-terminals-over-an-update.md), step 4). `focus`
  sets only whether the window has the keys, so flows that send it do none of that work.
- `input-source` with `japanese` says that the person types with a Japanese input mode, or not, as the
  window system would, for a native session's request
  ([ADR 0182](adr/0182-a-native-sessions-requests-in-its-conversation.md)). From then on what the window
  system says of it does not count there, so that a flow does not change with the machine's keyboard,
  which stays as it is. Every flow that shows a call says one or the other (`request::Keyboard`).
- `get-text` reads whole rows, up to 512 KiB and 10,000 rows, and fails clearly
  past that. Its rows are rows of text: unlike `get-state`'s `start_row` and `scroll.top`, they
  do not count the rows of blocks below lines ([ADR 0250](adr/0250-the-blockmap.md)).
- `show-buffer` shows a buffer by id, until `switch-to-buffer` arrives in M2.
- `fold` hides `start..end` of the selected window's buffer, or each pair of `ranges`, behind
  `placeholder` (`...` if none is given), and `unfold` shows the outermost folds that meet
  `start..end` ([ADR 0229](adr/0229-folding.md)); neither takes a buffer that may hold
  secrets. `get-state`'s `folds` lists the outermost folds in the window's view, by offsets,
  buffer lines and placeholder, at most 256 of them; it is null for such a buffer. The agent
  channel has neither.
- `set-blocks` puts blocks of whole blank rows below buffer lines of the selected window's
  buffer, as a mode will put pictures there ([ADR 0250](adr/0250-the-blockmap.md)): `blocks`
  holds pairs of a line and its rows, each keyed by its line, in place of the blocks below
  lines `start..end`. It takes no buffer that may hold secrets. `get-state`'s visible rows give
  each block once, `{ "block": rows }`, between the rows of text, as the agent channel's state
  does, and a screenshot shows its rows blank. The agent channel does not have the request.
- `dev-panic` panics on the UI thread outside the command boundary, and `dev-end-unasked` ends the event loop with nobody having agreed to it. The command `dev-panic`
  panics under the boundary. Each panic's message quotes the buffer's text, to show that it goes nowhere
  ([ADR 0062](adr/0062-emergency-save-and-the-panic-hook.md)). `--emergency-dir DIR`, as a dev build's first argument, sends the copies elsewhere, and the harness always passes it.
- The harness passes `--no-config`, so no flow reads the person's configuration file, or
  `--config FILE`, a dev build's, after `--emergency-dir` and `--clipboard`, for the flows of the
  configuration itself ([ADR 0108](adr/0108-the-user-configuration-file.md)). `just perf` gives
  each instance an empty configuration directory of its own through `XDG_CONFIG_HOME`, or one
  holding the file `OSO_PERF_CONFIG` names.
- Secret-pattern buffers give no text, no screenshot and no positions
  ([ADR 0044](adr/0044-control-socket-trust-and-secret-buffers.md),
  [ADR 0051](adr/0051-m2-plan-decisions.md)). While one is shown, `get-state` gives no
  `modified`, `saving` or size of such buffers, and no restart is handed over. Keys in progress,
  a composition and prompts open then stay out of `get-state` and `screenshot` until they end
  ([ADR 0079](adr/0079-state-and-restarts-around-a-secret-buffer.md)). Any file
  counts as secret until its path is resolved, so wait for `loading` to become
  null before reading it.
- `export-state` and `import-state` hand the state to a new instance, `export-text`
  and `import-text` move the texts it carries in between, and `exit` stops one.
  `just dev` (`oso dev`) drives them on each source change, and says what it has to
  say with `dev-message` ([ADR 0047](adr/0047-process-spawning-and-restart-handoff.md),
  [ADR 0090](adr/0090-oso-dev-carries-unsaved-text.md)).
- `check-handover` reports the generation, or why a restart would lose text, and
  `exit` with a `generation` exits only if that is still current. Without one, `exit`
  goes whatever the buffers hold, which is what flows and agents want
  ([ADR 0055](adr/0055-oso-dev-never-loses-unsaved-text.md)).
- `oso [FILE]` and `open-file` open a file, so test files (generated in a scratch
  directory, never committed) can be driven this way.
- `take-timings` reads key latency, startup and load times for benchmarks. Each key's
  latency, and where it went (`key_spans_us`: handled, waiting for the frame, taking in the
  loads, preparing, waiting for a drawable, presenting), is a sample handed over once, as is
  `dropped_keys`; the next call has only newer ones. `frames` counts since the start, so
  only its difference says how many were drawn between two calls. `frame_work` has, for each
  frame presented, what the renderer did for it: the scene's build in microseconds, the rows
  it shaped, the rows it drew as shaped before, the rows it took from the store of rows shown
  before ([ADR 0274](adr/0274-a-store-of-rows-shown-before.md)), the glyphs it rasterized and
  the bytes it wrote to the GPU, handed over once as the key samples are. It records no
  key if a secret-pattern buffer is shown just before or after it or when its frame is
  presented, and no frames while one is shown, but the first frame. A file counts as secret
  until it is judged ([ADR 0060](adr/0060-timings-while-a-secret-buffer-is-shown.md)). The load
  times are of the first file judged ordinary, and its first screen counts only if no such
  buffer is shown then ([ADR 0078](adr/0078-load-times-and-log-lines-around-a-secret-buffer.md)).
- `screenshot` writes a PNG of the current frame and returns its path: opaque and undimmed,
  whatever the window's focus. With `{"as_presented": true}` it is the frame as the window
  presents it, translucent and its text dimmed while unfocused (ADR 0260). Its translucent
  pixels are premultiplied, as the window server takes them, so a viewer shows them darker than
  the window does; opaque pixels, text among them, are exact.

The transport and protocol themselves are tested without a window or GPU
(`oso-platform` control tests, the server tests in the tip crate), and so are
process spawning, the state format, the order of a restart and the source
watcher, so CI runs them on Linux and macOS. Windows is not supported yet
(ADR 0032).

The agent channel's flows (`tests/e2e/agent.rs`, ADR 0085, and the language servers' one in
`lsp.rs`, through `agent::let_in`) talk to the channel's own socket as an agent would, with the dev socket's keys standing in for the person's. The one for
`oso mcp` gives the bridge its requests in a file, with the dev-only `oso mcp --requests FILE`:
a child that `oso_platform::process` starts gets a closed stdin, by design. So the path where
stdin stays open while the person decides is tested only in the bridge's unit tests.

### Level 3: snapshot tests (after text rendering lands)

- Render headlessly and compare PNGs with a tolerance.
- macOS runs locally on Metal. Linux CI uses Mesa's software Vulkan driver
  (lavapipe), since oso has no GL backend.
- Golden images are used only once the UI is stable enough that false alarms
  stay rare.

## Performance tests

`just perf` builds an optimized binary with the dev feature and runs the
harness in `crates/oso/examples/perf`, which drives the app over the control
socket. Windows open and take the focus, and a hidden window fails the run.
Files are generated in a temporary directory and never committed. It writes
JSON to `target/perf/perf.json`; `just perf OUT --quick` is for trying it out.

`just perf-remote BASE PAIRS FEATURES BASE_FEATURES` runs the same harness on another
Mac, named by the ssh host in `OSO_PERF_HOST`. It builds BASE (by default `origin/main`)
and the working tree here, both with FEATURES (by default `dev`), or the base with
BASE_FEATURES if given, as a base from before ADR 0070's stage 3 needs `dev,native-window`
for oso's own macOS window layer, copies the two binaries and the harness there, and runs them in
alternating pairs, the base first, under `caffeinate -d`. The results and logs come
back to `target/perf/remote/`, each pair is compared as `just perf-compare` does, and
each run says how much the host swapped meanwhile. Nothing runs there but the
benchmark, so builds and tests may go on here during it. The host needs a logged-in
session with a display kept awake, and runs what is built here, so it has the same
OS and architecture. Nothing is built or installed there.

| Metric | What it measures | Runs |
|---|---|---|
| `startup_ms` | just before the process starts, to its first presented frame | 9, plus a first launch reported alone |
| `key_p50_ms`, `key_p99_ms` | key received to first frame presented, on a screen of mixed text | 5, 400 keys each |
| `type_p50_ms`, `type_p99_ms`, `del_p99_ms` | the same while typing there (ASCII, Japanese, an emoji and line breaks), and while `DEL` removes it | 5, 400 keys each |
| `ime_preedit_p99_ms` | an input method's preedit report to the frame that draws it, there, through the dev socket's stand-in, as a word grows, converts and clears; gated as typing (ADR 0069, ADR 0123) | 5, 400 reports each |
| `prompt_type_p99_ms` | digits typed into `goto-line`'s open prompt to the frames that draw them, there; gated as typing (ADR 0072, ADR 0123) | 5, 400 keys each |
| `mx_type_p99_ms` | a letter and `DEL` typed in turn into `M-x` listing every command, to the frames that draw them; gated as typing (ADR 0076, ADR 0123) | 5, 400 keys each |
| `mx_open_p99_ms`, `mx_opening_type_p99_ms` | `M-x` to its first frame, reported only; then letters and `DEL` typed at the pace of key repeat from that frame on, while the float opens, to the frames that draw them, gated as typing (ADR 0299, ADR 0123) | 5, 50 openings of 5 keys each |
| `composer_showing_type_p99_ms` | letters and `DEL` typed at the pace of key repeat into a native session's composer from the key on that shows it again, to the frames that draw them, gated as typing (ADR 0308, ADR 0123). That key itself is not timed, as the app shows the composer only after it handled the key. A build that does not hide the composer measures none | 5, 17 showings of 6 keys each |
| `file_prompt_type_p99_ms` | a letter, `.`, `*`, a digit and four `DEL` typed in turn into `C-x C-f` over a directory of 100,000 empty files whose names mix ASCII, accented and Japanese letters, to the frames that draw them, while a worker builds and matches the list; making the files takes about 4 s and removing them about 4 s, once per run of the benchmark; gated as typing (ADR 0096, ADR 0123) | 5, 400 keys each |
| `dired_first_rows_ms`, `dired_list_ms`, `dired_relist_type_p99_ms` | `C-x C-j` in a directory of 100,000 empty files to the first rows of its listing, and to every row, polled every 5 ms; then typing in the file's window while a new file has the watcher list the directory again, to the frames that draw it; making the files takes about 4 s once per run of the benchmark; reported only (ADR 0134) | 5, 400 keys each |
| `git_status_open_ms`, `git_status_refresh_type_p99_ms` | `C-x g` in a trusted repository of 10,000 files, each changed, to a status that lists every one, polled every 5 ms; then `g` and typing in the other window while the status is read again, to the frames that draw it; making the repository takes a few seconds once per run of the benchmark; reported only (ADR 0127) | 5, 400 keys each |
| `win4_key_p99_ms`, `win4_type_p99_ms` | the same keys and typing with four windows: the file in the left one, typed in, and on the right the file again, a 1 MB line wrapped and `*Messages*`; gated as the keys and typing with one window (ADR 0112, ADR 0123) | 5, 400 keys each |
| `win16_key_p99_ms`, `win16_type_p99_ms`, `win16_other_p99_ms` | then with sixteen windows on the file, four columns of four, and the `o` of `C-x o` round them, paced after the prefix's frame as any key, in the same process; gated as the keys and typing with one window, `C-x o` as a key (ADR 0112, ADR 0123) | 5, 200 keys each, and 96 for `C-x o` |
| `syntax_type_p99_ms`, `syntax_prepare_p99_ms` | typing in the middle of a large Rust file once highlighting has reported, to the frames that draw it, and those frames' preparation; the same with `global-font-lock-mode` off, as `syntax_off_*`, is reported only (ADR 0111) | 5, 400 keys each |
| `indent_ret_p99_ms` | `RET` in the same file, each new line indented by Rust's rules, to the frame that draws it; gated as typing (ADR 0115, ADR 0123) | 5, 400 keys each |
| `fold_keys_p99_ms`, `fold_type_p99_ms`, `fold_wrap_keys_p99_ms`, `fold_wrap_type_p99_ms`, `fold_all_ms`, `fold_unfold_ms`, `fold_wrap_all_ms`, `fold_wrap_unfold_ms` | a file of 100,000 headings, each body folded through `fold` in batches of 20,000: keys that scroll and step over the folds, then typing at the start of the middle heading, to the frames that draw them, without wrap and then wrapped, each in a new process; the keys and typing are held to the 8 ms budget on a real GPU and otherwise reported only until six runs on `main` set their thresholds, and the time to fold the buffer and to show it all again, from the requests to their answers, is reported only (ADR 0229) | 5, 200 keys each |
| `lsp_type_median_ms`, `lsp_type_p99_ms`, `lsp_diag_type_p99_ms`, `lsp_diag_cursors_type_p99_ms`, `lsp_report_type_p99_ms`, `lsp_complete_ms`, `lsp_narrow_p99_ms`, `lsp_hint_type_p99_ms`, `lsp_hint_keys_p99_ms` | typing in the middle of a 2000-line Rust file of a trusted project with the dev-only fake server as rust-analyzer: with the server attached, with 2000 diagnostics at one cursor and then at 1000 from `edit-lines`, and with a new 2000-entry report after each change, to the frames that draw it; then `C-M-i` to a popup of 5000 items, polled every 2 ms, and typing that narrows it; then typing and moving with an inlay hint on each line, the server answering for the whole file each time (ADR 0369); Unix only, and skipped without a fake server built beside oso; reported only (ADR 0138) | 2, 200 keys each; the hints 1, 100 keys each |
| `cjk_page_first_*`, `cjk_page_back_*`, and `cjk_page_mixed_first_*`, `cjk_page_mixed_back_*`: `p99_ms`, `scene_ms`, `rows_shaped`, `rows_reused`, `rows_restored`, `glyphs`, `kib` | `C-v` through a file of 6000 lines of 60 characters, one page every 250 ms. The plain names are Japanese prose: hiragana, katakana and the 2965 kanji of JIS X 0208's first level, which one Japanese font draws. `mixed` is ideographs drawn evenly from 4000 from U+4E00. About half have no Japanese form, so on a Mac set to Japanese the font changes every two characters or so, as in Chinese text: the costliest case for shaping. Each is paged through never shown before, then again from `M-<`: the key p99, and per page from `take-timings`' `frame_work` the scene's build, the rows shaped, reused and restored from the store of rows shown before (ADR 0274), the glyphs rasterized and the KiB written to the GPU; `perf run --only cjk_page` runs it alone; reported only | 2 for each text, 50 pages each way |
| `open_first_screen_ms`, `open_full_load_ms` | opening 100 MB with the window up, to a complete screen and to all of it loaded | 5 |
| `big_*`, `line_*` | a 1 GB file and a 10 MB line: keys during and after loading, an unbound key's trip through the UI thread, typing and `DEL` in the middle of the file and near the end of the line, and edits without a window | 3, 160 keys each |
| `dev_build_ms` | `just build-time`: one changed file in the tip crate, an incremental dev build | 5 |

- Key latency is measured inside the app and ends when the frame is presented
  ([ADR 0025](adr/0025-latency-measurement.md)). The display's refresh and the
  compositor come after that, and real photon latency is checked by hand.
- Typing is measured from key to frame ([ADR 0056](adr/0056-typing.md)). A run fails
  unless each key drew a frame and the text grew by what the keys type. The unbound
  key's trip stays as an alarm for a UI thread that freezes, and the cost of an edit in
  the core structures as a view of that one part.
- `just perf-compare BASE NEW` applies the thresholds. CI catches large
  regressions. Its runners have no hardware GPU, so the budgets are read by hand
  on the author's Mac, where `just perf` lists them beside the results
  ([ADR 0046](adr/0046-performance-regression-checks.md),
  [ADR 0024](adr/0024-dev-build-profile.md)). On a Mac with a real GPU, as
  `just perf-remote` runs on, a result is held to tighter thresholds of its own, and
  every key's latency fails over its 8 ms budget
  ([ADR 0123](adr/0123-thresholds-for-the-report-only-metrics.md)). The worst key, the
  medians, keys while a big file loads, launches beside `startup_ms` and the edits
  without a window stay reported only.
- Key latency ends when `present` returns, so it leaves out the GPU's work as
  well as the display and the compositor.
- On GitHub's macOS runner, `perf.yml` turns off the kernel's timer coalescing
  (`kern.timer.coalescing_enabled=0`) before the benchmarks. Without that, the harness's
  paced sleeps took about three times as long as asked, and the job ran past its timeout
  ([ADR 0166](adr/0166-macos-ci-on-a-self-hosted-mac-and-fewer-jobs-per-pull-request.md)).
- `crates/oso-core/examples/text_perf.rs` remains for looking closely at the
  rope and the display model. `-- cursors` runs only typing and undo at 1, 100 and 1000
  cursors, bare, with marks and over regions (ADR 0091).

## Fuzzing

`cargo-fuzz` targets cover file loading and decoding, the display model under
random edits, highlighting and terminal escape-sequence handling. Agents can
run them for long periods. Crates without a cargo-fuzz harness fuzz through proptest: the
agent sessions' rules engine (`sessions::fuzz_tests`), a native session's requests
(`sessions::native::request::fuzz_tests` of calls and `request::questions::fuzz_tests` of
questions and their choices, and the transcript's end with both,
`permissions::request::tail_tests`, ADR 0182) and each module of `oso-lsp`
(`<module>::tests::fuzz`, ADR 0138) and of `oso-dap` (ADR 0371), whose `session::course::tests::any` also puts them in any order. Each runs in `just ci` with proptest's default cases;
`PROPTEST_CASES=200000 cargo test -p <crate> --release <path>` runs one for long.

## CI

GitHub Actions (`.github/workflows/ci.yml`) runs on every push to `main`, and on a branch
only when started by hand (`gh workflow run ci.yml --ref <branch>`). Pull requests run no CI
but `adr-cited`: a pull request merges once its local checks pass (`just ci` by the commit
hook, `just clippy-windows`, `just public-api-check`, the e2e flows it needs), and what
`main`'s run then finds is fixed forward
([ADR 0188](adr/0188-no-ci-on-pull-requests-and-mains-runs-never-cancelled.md)). See
[ADR 0021](adr/0021-development-tooling.md) and
[ADR 0166](adr/0166-macos-ci-on-a-self-hosted-mac-and-fewer-jobs-per-pull-request.md).
Its macOS jobs run on a self-hosted Mac, set up as in [ci-runner.md](ci-runner.md).

No push to `main` cancels another's run of `ci.yml`: each commit runs every job and ends with a
`ci-ok` of its own, which fails if a job of `ci.yml` failed or was cancelled and counts a
skipped one as passed. On a push to `main`, `ci.yml`'s `just ci` is Linux's and Windows', and
its e2e Linux's only. The Mac's `just ci (macos)` runs in "CI on macOS" (`ci-macos.yml`) and its
`just e2e (macos)` in "E2E on macOS" (`e2e-macos.yml`), each for the newest push only, outside
`ci-ok`, so a failure there names the merges since its last passing run (ADR 0188, "Mac e2e on
the newest push" and "Mac just ci on the newest push").

On pull requests:

- the structure workflow (`structure.yml`): a structural change needs an
  ADR cited in the pull request description. It reads the description, so it cannot run
  on `main`, and the merge need not wait for it.

On pushes to `main`, in `ci.yml`, and on a branch when started by hand:

- `just ci` on Linux, macOS and Windows. `lint` and `test` cover the dev features
  too (`--all-features`). On macOS it also runs `just public-api-macos-check` for
  `oso-platform`'s macOS API, with the native window
  layer ([ADR 0070](adr/0070-windowing-and-input-without-winit.md)), and `oso-browser`'s, whose
  browser is on macOS only ([ADR 0206](adr/0206-a-browser-in-a-pane-through-cef.md)).
  Windows runs it as two jobs at once, `just ci dev` and `just test plain`, which together run
  the same checks (ADR 0188, "Windows' just ci in two parts").
- `just release-safety` on Linux, and on macOS in a job of its own, `release-safety (macos)`:
  release builds contain no dev-only features, crates or code
  ([ADR 0032](adr/0032-control-socket-transport.md))
- `cargo-deny` and `cargo-audit`
- a gitleaks scan of the full history; the commit hook scans each commit before it
- `just markers` on Linux: no conflict marker in any tracked file, without a build, as
  the architecture test checks within `just ci`
- `just public-api-check` on Linux: the public API matches
  `guardrails/public-api` ([ADR 0038](adr/0038-architecture-guardrails.md))
- on Linux, a warning from `just ci` when the test runs grow past 60 s
- `just e2e` and `just pixel-tests` (`e2e.yml`) on Linux with Xvfb and lavapipe, and on
  macOS, the one runner that checks text pixels
  ([ADR 0049](adr/0049-end-to-end-test-harness.md), [ADR 0174](adr/0174-fast-checks-on-pull-requests.md)).
  `gh workflow run e2e.yml --ref <branch>` runs them alone on a branch.

On pushes to `main`, nightly at 17:00 UTC (`perf.yml` at 03:00 UTC), and when started by hand,
not on pull requests.
On `main` none cancels a running run. Each push runs `e2e-wayland.yml`, beside the others.
`perf.yml`, coverage and CodeQL run one at a time and measure only the newest waiting commit:
a newer push replaces a waiting run (ADR 0188 and ADR 0046, as amended).

- the performance workflow (`perf.yml`): the benchmarks on Linux and macOS and the build
  time on all three, on GitHub's runners. Results go to the job summary and to JSON
  artifacts, compared with the last result of a push to `main`
  ([ADR 0046](adr/0046-performance-regression-checks.md)). A regression fails the run and
  opens or updates the issue "Performance regression on main"; a push's result becomes the
  baseline all the same. The nightly run measures a head of `main` whose push run did not
  finish every job, as when it was replaced or a macOS job got no runner. `gh workflow run perf.yml --ref <branch>` measures a branch; a change to the
  input, render or load paths is measured that way or with `just perf-remote`
  ([ADR 0081](adr/0081-macos-benchmarks-off-pull-requests.md))
- the coverage workflow (`coverage.yml`), in the job summary; it cannot fail the build
- the end-to-end flows under headless Weston (`e2e-wayland.yml`), which gate nothing yet
  ([ADR 0070](adr/0070-windowing-and-input-without-winit.md))
- CodeQL code scanning (`codeql.yml`), `Analyze (rust)` and `Analyze (actions)`. It
  replaces the repository's default setup, which is off.

Weekly:

- the design health report (`design-health.yml`) as a GitHub issue
- mutation testing of `oso-core` (`mutants.yml`), read by the design
  health report ([ADR 0050](adr/0050-test-quality-checks.md))
- `oso-syntax`'s property tests with 4096 cases (`syntax-properties.yml`): random
  edits, resumed slices and crafted nesting for every grammar; `just ci` runs them with few
  ([ADR 0111](adr/0111-tree-sitter-highlighting.md))

Planned:

- snapshot tests on Linux with lavapipe, once they exist
