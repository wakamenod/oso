# Agent rules

oso tells a hosted Claude Code session's state from its screen, through rules
([ADR 0121](adr/0121-agent-sessions-and-spaces.md)). The rules ship with oso
(`crates/oso/src/sessions/claude.toml`). When a new version of the TUI changes what it shows, fix
the rules the same day in your own file, `agent-rules/claude.toml` in oso's configuration
directory, beside `config.toml`. oso reads that file at start and again when it changes. It
never reads rules from a project, and it never fetches them.

## Finding what to change

1. Save the session's screen as text.
2. Run `M-x session-explain-file` on it. `*Session explain*` shows:
   - the state the rules give;
   - the rule that matched, whether it is bundled or local, and its priority;
   - the text of the region it matched;
   - if no rule matched, why not, and the screen's last 40 non-empty lines.
3. Write a rule that matches the new screen. Check it with the same command.

The recorded screens the bundled rules are tested against are in
`crates/oso/src/sessions/screens/`.

## The file

```toml
version = 1

[[rule]]
name = "permission"            # unique in the file
state = "needs_input"          # needs_input, working, idle or hold
reason = "permission"          # needs_input only: permission, question, plan, elicitation, dialog
priority = 940                 # higher first, from -100000 to 100000; 0 if left out
region = "after_last_rule"     # where the rule looks; see below
contains = ["esc to cancel"]   # every string appears; ASCII case is ignored
regex = ['(?s)a.*b']           # every pattern matches somewhere in the region
line_regex = ['^\s*❯ 1\. Yes'] # every pattern matches some line of the region
any = [{ contains = ["x"] }, { regex = ['y'] }]  # at least one table holds
all = [{ contains = ["z"] }]                     # every table holds
not = [{ contains = ["help"] }]                  # no table holds
recap = '(?i)^\s*(do you want to\b.*\?)\s*$'      # optional: the session's recap; see below
recap_region = "after_last_rule"                 # optional: where recap looks; the rule's region if left out
```

- The rules are tried from the highest priority down. Rules of the same priority keep the
  file's order, bundled rules before local ones. The first rule whose matchers all hold gives
  the state.
- Every rule needs a name, a state, a region and at least one matcher.
- `any`, `all` and `not` take a list of tables of the same matchers, nested up to 4 levels.
  They look at the rule's region.
- A string may be given in place of a list of one.
- Patterns use the `regex` crate's syntax. Write `(?i)` for case, `(?m)` for `^` and `$` at
  each line, and `(?s)` for `.` to match newlines.
- `contains` with a space in it and `line_regex` need their words on one row, and a narrow pane
  may wrap them. To find a sentence there too, use `regex` with `\s+` between the words, and hold
  it to its place: a footer to the end of the region (`\s*\z`), a question to the option below it.
  Write `\s` rather than `\b` there: on text that is not ASCII, `\b` is several times slower.
- **What still passes for a dialog:** text that quotes one below a `─` row of its own, with no
  prompt box under it. The bundled rules cannot tell it from the dialog, at any width. The TUI
  draws its prompt box while nothing waits, and nothing above that box is read as a dialog.
  The theme picker's rule needs no `─` row: it holds only on a screen with none.

### States

| `state` | Gives |
|---|---|
| `needs_input` | needs input, with its `reason`. Set it only for a dialog you know: an unknown prompt must stay idle. |
| `working` | working |
| `idle` | idle. With `visible = true`, the rule is a sure sign of it, and a turn ends at once. Without it, a turn ends after 3 looks 100 ms apart, or after 700 ms. |
| `hold` | the state stays as it was: for full-screen views, such as the transcript viewer, help or a picker. A turn under way still ends when the title, having spun before in this session, rests at `✳`. Rank hold rules below needs-input rules, so that a view never hides a dialog. |

No rule gives done, ready for review, failed or stopped:
- done and ready for review come from a turn's end: ready for review when the directory has
  changes since the session's baseline that are not merged (ADR 0121);
- failed and stopped come from the process.

When no rule matches, the session counts as idle. A session oso just started whose screen no
rule has matched for 20 s needs input, with the reason `startup`: oso sets that reason itself,
and no rule can name it (ADR 0121, "A start that shows no prompt, as amended"). If a new
startup dialog brings that state, write a rule for it.

### Regions

| `region` | The text |
|---|---|
| `title` | the terminal's title |
| `progress` | OSC 9;4 progress, as `state` or `state;value` (`0` is cleared); empty if none was set |
| `bottom(N)` | the last N non-empty rows, N from 1 to 40 |
| `prompt_box` | the rows between the last two rules (rows of `─`, which may end with a session's name, `──── api-fix ─`): the prompt box, or a dialog's body |
| `after_last_rule` | the rows after the last rule: the footer, or a dialog with its footer; empty with no rule |
| `above_prompt_box` | the last row above the prompt box |

Rows are the last 40 non-empty rows of the live screen. oso never reads your scrolled view or
copy mode: while you have a session's terminal scrolled back, its terminal reads the live
screen's rows apart from your view, so the state still follows the session. Each row is cut at
1 KiB, and control characters become spaces.

### Recaps

`session-switch` shows each session's recap, and `*Spaces*` shows it under a session that
needs input or failed ([ADR 0131](adr/0131-an-orca-style-sessions-pane.md)).
- A session that needs input shows what the matched rule's `recap` finds: the dialog's question.
- A working session shows what the matched rule's `recap` finds, or else the first other working
  rule's whose recap finds something. The bundled rules give none, as the status line's word
  means nothing, so a working session shows its title; a local rule may still set one.
- Any other session, or one whose rule has no recap or finds nothing, shows the terminal's title.
- While a hold rule matches, the recap stays as it was.

`recap` is a pattern, matched against each line of `recap_region` (the rule's own region if
left out), from the bottom up. The lowest line it matches gives the recap: the pattern's first
group if it has one, else the whole match. If it matches no line, a narrow pane may have wrapped
the line: then it is matched against each line put together with the one to three below it, with
a space between, up to 512 bytes. So a pattern that names its first words finds a wrapped sentence.

A recap is one line of at most 80 characters, ending in `…` if cut; control and bidirectional
formatting characters are dropped, and runs of spaces become one.

A recap never decides whether a rule matches. A wrong `recap` or `recap_region` is skipped and
named in `*Messages*`, and its rule stays. A recap counts among the file's 256 patterns. Finding
it gets 5 ms of its own after the rules' verdict; past that, the recap stays as it was.

### Messages

When another session's `SendMessage` arrives, the TUI shows a line such as
`› Message from @api-fix: …`. A `[[message]]` table finds that line and its sender, so that
the receiving session's row in `*Spaces*` says "message from api-fix" until you see the
session, and `C-c a f` (`session-follow-message`) shows the sender:

```toml
[[message]]
name = "message-from"                                # unique among all the file's tables
region = "bottom(40)"                                # optional; bottom(40) if left out
pattern = '^\s*›\s*Message from @(?P<from>[^\s:]+)'  # needs a capture named from
```

- The pattern is matched against each line of the region. The capture `from` is the sender's
  name, cleaned as a recap is and cut at 64 bytes; an empty one is dropped.
- Only lines that were not on the previous look count, so a message stays found once, even as
  it scrolls up. One look finds at most 8 senders.
- A message table never decides a state. A wrong one, a pattern with no `from` capture
  included, is skipped and named in `*Messages*`; the state rules stay.
- It replaces and is disabled by name like a rule, `[[message]]` with `disable = true`.
- Finding senders shares the recap's 5 ms after the rules' verdict, checked before each line;
  past that, the lines are looked for again at the next look. Only the newest sender of a look
  is kept.
- The line is screen text, which any program in the terminal could print. A sender found only
  sets the row's note and the session `C-c a f` shows; it is never proof of who wrote.

### Replacing and disabling

- A rule in your file replaces the bundled rule of the same name.
- To remove a bundled rule, give only its name and `disable = true`:

```toml
[[rule]]
name = "title-spinner"
disable = true
```

### Limits and problems

A file holds at most:
- 256 KiB;
- 128 rules;
- 16 `[[message]]` tables;
- 256 patterns, message patterns included;
- 64 matchers in a rule.

Each pattern or string is at most 4 KiB, and each compiled pattern at most 128 KiB.

All the rules together get 5 ms for one look at a screen. A file can stay within the limits
and still be slow, for example with many patterns that run over every row. Past the deadline,
the state stays as it was, and the same screen is looked at again a little later, the wait
doubling each time, up to 5 s. After two late looks in a row, `*Messages*` names the slowest
rule, once for each time the rules load. `session-explain-file` shows the same.

A rule of your file that is the slowest of 3 late looks in a row is not used until the rules
load again, and `*Messages*` names it. Fix it, and save the file. A bundled rule is never
dropped.

The deadline is best-effort: it is the wall clock's, and the rules check it between matchers,
so a busy machine can pass it once, and one slow pattern can run past it.

oso says what is wrong in `*Messages*`, with the line:
- A syntax error, or a `version` other than 1, refuses the whole file, and the rules in force
  stay.
- Anything else wrong in a rule skips that rule: an unknown name, a bad value, a pattern that
  does not compile. A misspelt matcher must not leave a rule that matches more than you meant.
  A wrong `recap` skips only the recap.

oso does not read the file when anyone else can change it, a group included, or the
directories on the way to it. A problem in a file whose name, or where it leads, says it may
hold secrets gives its line and none of its text, as in `config.toml`.

A state never authorises anything: not a paste, not an answer, not an action of an agent.
