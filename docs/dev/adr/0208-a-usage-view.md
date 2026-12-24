# 0208. A usage view

- Status: Accepted (the author, 2026-12-01); "Its looks": a window's pace, by "The pace, as
  amended" (the author, 2026-12-12); amended by 0326 (`UsageCritical` in the error's red); "What
  it shows": the keys, by "The keys, as amended" (the author, 2026-12-24)
- Date: 2026-12-01

## Context

The author checks their Claude Code plan's usage in their Emacs package ECC with `C-c c U`
(`ecc-usage`): each rate limit window as a bar with how much of it is used and when it resets,
the usage credits, what the session asked cost and its tokens by model, and what has been
spending the limits over the last day and week. ECC is GPL: its behaviour was read, and none of
its code is here.

ECC asks a running CLI over the control protocol with `get_usage`. The answer is the structured
form of the CLI's own `/usage` dialog: the windows read from claude.ai's usage endpoint, sorted
out in `rate_limits.limits`, the session's figures, and a scan of the transcripts on this machine
(`behaviors`), skipped with `skip_behaviors`. With no session running, ECC starts a CLI only to
ask, with no tool and no session kept, and stops it.

oso already asks `get_usage` once a native session's process starts ([ADR 0165](0165-native-claude-sessions-the-route.md),
part 3a), and reads only `five_hour`, `seven_day` and the cost, for the status line. ADR 0165's
port table names a usage float as tier 2 work. Measured on 2026-12-01 (CLI 2.1.332): a `claude
-p` with stream-json in and out, given `initialize` and `get_usage` on standard input and then
its end, answers both and ends in about 2 s, the breakdown included, with no prompt sent, so no
model is called.

## Decision

- **`claude-usage`** (`C-c a U`, ECC's letter, in the Agents menu's Session group, "plan usage";
  not `u`: a session's `C-c C-<letter>` runs the menu's head of that letter, and its `C-c C-u` is
  `universal-argument`) shows
  `*usage*` in a buffer float ([ADR 0193](0193-a-float-that-shows-a-buffer-and-a-date-prompt.md)),
  centred as jejeje's: at most 100 columns and 75% wide, 30 rows and 60% high. Its mode,
  `Usage`, binds `g` (`usage-refresh`, ask again) and `b` (`usage-toggle-breakdown`, the
  breakdown on or off, and ask again); `q` and `C-g` close it, as any buffer float. The three
  commands are `Person`: one may start a `claude`, which asks claude.ai.
- **What it shows**, each part only as the answer says it:
  - the plan's name, after "Claude Code usage";
  - each window of `rate_limits.limits`, titled from its kind (`session` "Current session",
    `weekly_all` "Current week (all models)", a model's scope "Current week (NAME)", any other
    kind its words), with its share used, a bar of 20 cells, and the time to its reset (`in 3d
    22h`). An answer without the array has its named windows read (`five_hour`, `seven_day`,
    `seven_day_opus`, `seven_day_sonnet`). Without plan limits (an API key, Bedrock, Vertex),
    one line says so;
  - the usage credits, from `spend`, else `extra_usage`, with why they are off;
  - the session asked, by its name: its cost, API and wall time, lines added and removed, and
    each model's input, output and cache tokens;
  - what spends the limits, over the last 24 hours and 7 days: requests and sessions, the
    behaviours' shares, and the agents, skills, plugins and MCP servers that spent most. It is
    said to be approximate: this machine's sessions only. Its recommendations and the message
    it offers to fix them are not shown: they are instructions for a session and name the
    person's paths;
  - the keys, last (moved to the float's keys' row, below).
- **The keys, as amended** (the author, 2026-12-24): the float's last row, inside its frame, names
  them (ADR 0315): `g ask again  b breakdown  q close`. The text's own last line, which said them a
  second time, is gone. In a float too narrow for all three, `b` leaves first and then `g`; `q close`
  stays, as on the list of pull requests. A frame too short for that row names none. `*usage*` is
  only ever in its float, so no other place needs them.
- **Its looks.** A bar's used part is `UsageBar` (a terminal's bright green), `UsageWarning`
  (the warning's amber) from 70% or when the CLI grades it a warning, `UsageCritical` (bright
  red) from 90% or when graded critical; the share in the same look past 70%. The free part,
  the reset times and oso's notes are `SessionQuiet`, the headings `SessionHeading`.
- **The pace, as amended** (the author, 2026-12-12): a window of a length oso knows, `session`'s
  five hours and a week's seven days (`weekly_*`, or a model's), whose reset is given within
  that length, has a tick, `┃` in `SessionHeading`, on its bar's cell of the share of its time
  gone by, in place of that cell's block; on a dim line of its own under the bar, from the bar's
  column, `14% over pace`, `45% under pace`, or `on pace` within 5 points, so that the bar's line
  fits a float of 75 columns (the author's (a) of 2026-12-12):

  ```
    Current week (all models)   54%  ████████┃██░░░░░░░░░  resets in 3d 23h
                                     11% over pace
  ```

  A window of another kind, or with no reset, has neither.
- **Who is asked:** the native session of the window the float came from (its transcript or
  composer), else the running one with the lowest key; each on tier 2 with its stream there.
  The request is `get_usage`, with `skip_behaviors` while the breakdown is off, under its own id
  through the control layer; it waits 15 s. Its answer's windows and cost go to that session's
  status line too.
- **With no native session running, a probe:** a `claude` started for the question alone,
  through `sessions::oneshot` as a space's naming is: `--print --safe-mode --tools=
  --strict-mcp-config --setting-sources=user --disable-slash-commands
  --no-session-persistence`, stream-json in and out, Remote Control off, in a new private
  directory under the state directory's `usage-probe`, which the sessions list leaves out. Its
  input is oso's two lines, `initialize` and `get_usage`, and then its end; no model is named
  and no prompt is sent. It is killed past 15 s, and stopped at an exit or a restart's handoff.
  Its answer is the line that answers oso's `get_usage`, read as a native session's are, at
  most 4 MiB of output read. The float says no session was asked.
- **One question at a time.** Another while one waits says so in the echo area; `b`'s is asked
  once the answer waited for comes, and the echo area says so. An answer is
  drawn when it comes, whether the float is open or not. With none, the float says why while it
  showed no answer yet; else the echo area says it and the last answer stays.
- **What reads as itself.** Every text drawn is the CLI's, from claude.ai or this machine's
  transcripts, held as the status line's are (part 3a): a kind, a key, a plan or a reason a word,
  a model's or a scope's name a label, a model's id an id. One that is not is left out, with its
  row where it names one (a window keeps its row, titled "Limit"). A share or a cost out of
  reason is none. At most 16 windows, 16 models and 8 shares of a kind are kept.
- **Where it lives:** `sessions::native::wire::usage_report` reads the answer;
  `sessions::usage_view` draws the text, `sessions::usage_probe` asks the probe;
  `app/sessions/hosting/native/usage_view.rs` keeps the float, the question and the probe's
  thread, `oso-usage-probe`; `commands::usage` and `bindings::usage` are the commands and keys.
  In `oso-core`, `Mode::Usage`, three `Highlight`s and three `SessionRequest`s; in `oso-render`,
  three faces.

## Changes to accepted ADRs

- **ADR 0165, the port table's "Usage float" row:** tier 2's `get_usage` is asked at the
  person's `claude-usage` too, with the whole answer drawn in `*usage*`; tier 1 has no float.
  With no session running, a probe asks.
- **ADR 0165, part 3a, "`get_usage`":** "asked once a process" holds for the status line's own;
  `*usage*`'s is asked besides, under its own id, and its answer's windows and cost are noted on
  the line too.
- **ADR 0165, part 3a, the window** (2026-12-12): the status line's share takes this view's
  looks, from 70% and 90%, and its reset is said, by 0165's "The window's looks and reset, as
  amended".

## Consequences

- The author sees their plan's usage in oso as in ECC, live from claude.ai, without leaving a
  session.
- With no session running, `C-c a U` runs the person's `claude` and claude.ai is asked; no
  token is spent. It needs oso's state directory and the shell a session would use.
- The breakdown costs the CLI a read of a week's transcripts: `b` turns it off for the rest of
  the instance.
- The view does not follow the stream: `rate_limit_event` names one window as a fraction, and a
  live bar would differ from the rest. `g` asks again.

## Alternatives considered

- **A buffer in a window, ECC's default.** The author chose the float, as ECC's posframe.
- **The last known values with their age, with no probe.** Without a session they would be none,
  or hours old; the author chose the probe.
- **The selected session only.** It leaves nothing to show from a file's buffer.
- **Following `rate_limit_event` while the float shows.** One window as a fraction, its kind
  named apart from `limits`' kinds; on open and `g` was chosen.
- **Reading the code-named windows beside `limits`** (`nimbus_quill`, ...). They say nothing oso
  can name, and the CLI sorts the ones that apply into `limits` already.
