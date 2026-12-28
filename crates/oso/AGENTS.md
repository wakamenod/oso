# oso

The tip crate and binary: commands, default key bindings, the event loop and
the glue between the library crates (ADR 0004). It changes most
often, so it must rebuild within 2 s.

- May depend on every library crate; nothing depends on it. It is the only
  crate that may use winit, and only `src/app/shell.rs` names it: the rest works
  on the events, keys and window calls that file gives (ADR 0070). On macOS,
  `src/app/native.rs` gives the same names over `oso_platform::window`'s own layer
  instead, and neither `shell.rs` nor winit is built.
- Commands are plain functions registered with a docstring and argument
  spec (`add-command` skill). They keep no state of their own. Each feature has
  a module in `src/commands/` and, if it has default keys, one of the same name
  in `src/bindings/`.
- `src/app.rs` holds the app's state and what its concerns share, and `src/app/`
  the concerns: `shell` runs winit, or `native` oso's own layer (ADR 0070), `events` routes, `input`, `ime`, `draw`, `configuration`,
  `loads`, `reloads`, `saves`, `idle_quit`, `copies`, `clipboard`, `searches`, `migemo`, `dictation` (ADR 0175), `jejeje` (`je`, `.je-meta.json`, and `je test`'s float, ADR 0191; the submit's buffer and task page, `jejeje/submit.rs` and `jejeje/submitting.rs`, ADR 0227), `flutter` (the SDK, `flutter daemon` on `oso-flutter`, the device's prompt, an app run on `oso-flutter-run`, a place its log names looked for on `oso-flutter-place`, and what is kept for each package on `oso-flutter-kept`, ADR 0343), `enghi` (its calls, its pages, a capture's tidy and the task list with its keys that ask, ADR 0191), `opener` (waiting for the system's opener), `slices`, `walks`, `project_lists` (the projects `C-c p p` lists, ADR 0197), `greps`, `wraps`, `images` (image-mode's views, and `oso-view-open`, which finds the view helper beside oso and opens each picture's file for it, ADR 0231; the PDFs' saved places, `oso/pdf-places`, read on `oso-pdf-places-read` and written on `oso-pdf-places`, step 5c-2), `flash`, `jumps`, `reviews`, `dired`, `vcs`, `shell_command` (`M-!` and `M-&`, each command on `oso-shell` over `git::Long`, `shell_command/run.rs`, its output shown by `shell_command/text.rs`'s rules, ADR 0261), `runs` (a project's builds and tests on that thread, the places they name read by `runs/read.rs` and their files looked for on `oso-run-place`, ADR 0361), `terminals`, `recent_files` (the recent files' record, ADR 0148), `utc_offset` (the local offset a date prompt's today needs, ADR 0193), `org` (Org's tangle: its thread `org/work.rs`, `oso-tangle`, the question and the window listing its targets `org/question.rs`, the record of the files that tangle unasked `org/remembered.rs`, on `oso-tangle-files`, and `*Tangle*` with the echo `org/report.rs`, ADR 0228), `browser_update` (the CEF updater's thread and what it says, with the `browser` feature, ADR 0206, and `browser_update/extensions.rs`, the extensions' half, B5a), `browser` (CEF's start, pump, pages and end, `browser/start.rs`, `browser/pages.rs` (the page buffers, B2, and `pages/notes.rs`, their modeline's line), `browser/ending.rs`, `browser/address.rs` (the address prompt and what is made of what was typed, B4a), `browser/history.rs` (the history, on `oso-browser-history`), `browser/hints.rs` (link hints over CDP, B4b), `browser/text.rs` (a page as text, read on `oso-page-text`, B4c), `browser/find.rs` (a find in a page, its prompt and its script's calls), `browser/world.rs` (the calls to a page's isolated world they and the agent's reads and acts share, and what they read of its answers), `browser/submit.rs` (jejeje's submit: the page's load, its languages, the prompt and the fill in the page's own world, ADR 0227), `browser/extensions.rs` (the extensions loaded, `browser-extension`'s prompt, and what an extension's own window would have opened, B5a, B5b), `browser/probe.rs` (the dev-only probe extension, B5b), `browser/refusals.rs`, `browser/downloads.rs` (on `oso-download-name`) and `browser/profile.rs` (B4d), `browser/questions.rs` with `questions/state.rs` and `questions/files.rs` (what a page asks, a file checked on `oso-page-file`, B4e), `browser/popups.rs` (a page's new windows, B4e-2), `browser/brave.rs` (the sites for Brave and `&`, on `oso-brave`, B4f), `browser/other.rs` (the other window, and a window split off the selected one for a page, ADR 0198) and `browser/names.rs` (a site's host and title as oso shows them, and its site and path in a page's modeline), ADR 0206),
  `starts` (what opening and saving start, and what waits for the person, ADR 0118) and
  `held_starts` (the starts that wait for the configuration's first look, ADR 0173, and native
  resumes, forks and adoptions for the record of trusted projects, ADR 0165 parts 4a and 4e,
  and in a space's directory for its gate, ADR 0176) do the
  work, `control`
  answers the dev socket, and `handover` exports and imports the state of a restart, `oso dev`'s
  or `oso-restart`'s, the import in `handover/import.rs`; its terminals go in `terminals/carry.rs` (the instance going) and
  `terminals/adopt.rs` (the one coming) (ADR 0120, step 11). `restart` starts `oso-restart`
  and answers its threads, and says when a new binary is in place (ADR 0133); `restart/wait.rs`
  holds it while native sessions are busy, as `sessions/hosting/native/holds.rs` judges them
  (ADR 0165, part 4b); `restart/agent.rs` is an agent's restart, the session tool `restart`'s
  refusals, look and wait (ADR 0230); `sessions/hosting/native/restarting.rs` stops them before the restart
  and resumes them in the new instance, or here if it stays (part 4c), and
  `sessions/hosting/native/resumed.rs` says how each resume went; `windows.rs` there shows each
  transcript again in the windows that showed it (part 4c-2).
- `src/carry.rs` and `src/carry/` are the state a restart carries and both its transports'
  shared parts: the state's format, its texts in pieces, the terminals' entries, the
  descriptors (`fds`), the requests (`op`) and the native sessions it resumes (`natives`,
  ADR 0165, part 4c) and the windows that showed them (`native_windows`, part 4c-2). `oso dev`'s supervisor asks them over the dev
  socket; `oso-restart`'s thread (`going`) plays the supervisor over a socket pair with the
  instance it starts (`pair`), whose own thread (`coming`) answers, after the binary's check
  (`binary`). `exit_record` times a restart's exit and keeps its record for the new instance (ADR 0296). `notice`'s thread looks at the binary again on focus. A dev build's
  `OSO_DEV_RESTART_FAIL` stops such a restart short, for end-to-end flows.
- `src/launch.rs` takes the login shell's environment when oso starts as `oso.app`, before any
  thread, and does nothing otherwise (ADR 0187). Nothing from the configuration, a project or an
  agent may reach its command.
- `src/emergency.rs` and `src/emergency/` hold the panic hook and the emergency copies
  (ADR 0062), and recovering them (ADR 0064). Their writer sits above `saver`, and nothing
  there may hold text in a message or a log. A path in a `.meta` is never used to touch a file.
  `busy` marks how long the UI thread has been handling an event, and the last command it ran
  there, and logs a stall of 250 ms or more as it ends (ADR 0279). `watchdog` writes the copies
  when that mark has stood for 5 s, and removes them once the UI thread is back. `record` keeps
  a crash record of a panic that ends the process, or of a hang, with no text, and announces it
  once at the next start.
- `src/config/` reads the user configuration file and turns its text into the user keymap and
  settings (ADR 0108, ADR 0110), and reads and writes the record of trusted projects beside it
  (`config/trust.rs`, ADR 0114). `config/checked.rs` reads each such file, and one the
  configuration names (migemo's dictionary, ADR 0116), with ADR 0108's checks. Its parsing does
  no I/O. Only it and `sessions::rules`, which
  parses the agent rules files (ADR 0121), use `toml`, which review keeps: no guard test checks
  it.
- `src/terminal.rs` and `src/terminal/` host terminals (ADR 0120): which keys go to a program
  (`route`), what a terminal starts (`shell`), the screen the UI keeps (`grid`, `colors`), the
  mouse's selection on it (`selection`), the start thread (`hosted`) and the local directory a
  program says it is in (`directory`, ADR 0141). A hosted session's
  terminal finds its shell with `hosted::find_shell` and is put in its buffer by
  `app/terminals/start.rs`, as a terminal's. `oso-term` owns the PTY, the engine and the
  policy; the dispatcher holds each terminal's key-reading state (`dispatch/terminal.rs`), and
  `app/terminals.rs` carries out what commands and keys ask, with `app/terminals/`: `input`
  (keys, text, pastes, and the wheel over the scrollback), `mouse` (clicks, drags and their
  reports), `wheel` (the wheel's reports and mode 1007's arrows), `snapshots` (what each
  terminal's thread sent) and `float` (the floating terminal, ADR 0202: in the buffer float or a
  window below the tiled area, and `C-~`'s `cd`). Terminal text never reaches a
  log or the disk, and reaches the agent channel only as the rows of a terminal the person
  let agents read (`terminal-allow-agent-read`), never while its program reads a password.
- `src/app/servers.rs` runs language servers (ADR 0138): one per project root and entry, each
  on `oso-lsp`'s threads, started from an open (`app/starts.rs`), the `lsp-*` commands
  (`commands/lsp.rs`), trust and the configuration (`config/lsp.rs`, `[lsp]`, and
  `config/lsp/builtin.rs`, the built-in table). Its `Gate` (`servers/gate.rs`) checks
  `git::TrustedRoot`, finds the program and the programs the server runs itself, and looks for
  the files it takes its flags from (`servers/find.rs`), on the server's thread. A server's diagnostics go into its buffers, and the message at point
  waits 300 ms there (`servers/diagnostics.rs`); its reports of files no buffer holds are kept
  there for `M-g d` and the agent channel's `diagnostics`, in one order
  (`channel::diagnostics::ordered`); `M-g d`'s rows are built on `oso-diagnostics` (`servers/diagnostics/rows.rs`). An answer's several places, and `M-?`'s references, are listed (`servers/xrefs.rs`), their rows built on `oso-xrefs` (`servers/xrefs/rows.rs`), each file's lines read by `grep/preview/lines.rs`. The person's `M-.` goes on from an interface's method to its implementation (`servers/onward.rs`), the places looked at on `oso-onward` (`servers/onward/look.rs`, ADR 0365). `C-M-i`'s answer opens the completion popup (`servers/complete.rs`, which also asks as the person types, after a trigger character or three identifier characters at rest, and resolves the selected item; the asks themselves and who made them are `servers/asks.rs`'), whose keys are `commands/popup.rs` and `bindings/popup.rs` in the transient layer `dispatch/transient.rs` closes, drawn by `app/draw/float/popup.rs`. A server's description at point (`C-c C-d`) goes to its float from `servers/hover.rs`, drawn by `draw/float/hover.rs`. `C-c C-r`'s code actions are listed and
  their edits applied from `servers/actions.rs`, files no buffer holds opened after the person's
  yes and a command's `workspace/applyEdit` applied from `servers/applying.rs` (step 13), and a
  rename's place checked, its name read and its edits shown in `*lsp-rename*`, built off the UI
  thread, before `y` applies them there (`servers/rename.rs`, `servers/rename/preview.rs`,
  `commands/rename.rs`, step 14), its keys in the same transient place. `M-x lsp-format-buffer`
  asks the buffer's server to format it and applies the answer as one change, or says the buffer
  changed meanwhile (`servers/format.rs`, `commands/format.rs`, ADR 0192 step 5), and the person's
  save in a mode of `[save] format` waits at most 1 s for the same (`servers/format/on_save.rs`,
  ADR 0343 step 5); `C-g` stops
  it through the same transient place. The fake server the tests run against is the dev-only binary
  `fake-lsp-server` (`tests/fake_lsp_server/`), which `just release-safety` keeps out of
  release builds, as it does `fake-debug-adapter` (`tests/fake_debug_adapter/`), which answers a
  debugging session's tests and debugs nothing (ADR 0371), `fake-typewhisper` (`tests/fake_typewhisper/`), the loopback
  TypeWhisper dictation's flows run against (ADR 0175), `fake-enghi` (`tests/fake_enghi/`),
  which checks `Host` and `Content-Type` as enghi does and a change's version (ADR 0191), `fake-je`
  (`tests/fake_je/`), the `je` jejeje's test flows run against (ADR 0191), `fake-flutter`
  (`tests/fake_flutter/`), the `flutter` Flutter's flows run against (ADR 0343), and
  `fake-acp-agent` (`tests/fake_acp_agent/`), the ACP agent opencode's flows will run against
  (ADR 0341, step 5; `tests/acp_agent.rs`).
- `src/loopback.rs` is the one way oso calls an HTTP service on `127.0.0.1` (ADR 0191): a run
  of curl through `oso_platform::process`, its rules fixed in the module (the host, no proxy,
  `http` only, no redirect, the limits, everything on standard input), with the path checked
  and its segments and query percent-encoded. Dictation's TypeWhisper calls go through it, and
  enghi's (`app/enghi/api.rs`: the calls and what an answer is taken to say;
  `app/enghi/route.rs`: the pages oso opens, through `open_loopback_link`), which
  `app/enghi.rs` makes on `oso-enghi`; a feature's thread makes the calls, never the UI thread.
- `src/sessions.rs` and `src/sessions/` are agent sessions (ADR 0121): the rules that read a
  hosted session's state from its screen, the tracker, the `oso-sessions` worker, and worktree
  sessions (`sessions/worktree/`), whose git and `gh` jobs run on `oso-sessions-git`, beside the
  worker; a removal's `git worktree remove` runs on `oso-sessions-remove`, with no time limit.
  The pull requests a space's worktrees opened (`spaces/pulls`, ADR 0243) are kept in
  `space-pulls` by the worker and fed from those jobs' `gh` reads by
  `app/sessions/watch/pane/pulls.rs`. Their patterns use `regex`, compiled with size limits; the screen is untrusted text.
  Hosted sessions get ready and start their terminal on `oso-session-start` (`start`), with a
  command line built by pure functions (`command`, `launch`, and `settings` for its
  `--settings`); Claude Code's registry
  (`registry`) and oso's record (`record`) are read off the UI thread, and a bridge's claim is
  judged by one pure function (`bridge`). `session-adopt` reads Claude Code's transcripts
  (`transcripts`) only for ids, names, times and directories, on its own
  `oso-session-adopt-list` thread (`adopt`), and the names of hosted sessions, for the float
  `claude` opens, only from their own transcripts, on `oso-session-titles` (`titles`, ADR 0333).
  A session started outside oso that asks to move
  into a space (`moving`, ADR 0151) is found from the registry on `oso-session-move`, and its
  process and its registry entry are watched on `oso-session-move-wait`; once its turn
  ended, its bridge stops its own parent (`channel/mcp/moving.rs`, step 2). An agent's
  `session_archive` reads a running session's own registry entry on `oso-session-idle`
  (`registry_look`, ADR 0179) before it stops it, and `space_close` the entries of a space's
  running sessions (ADR 0219). A new space's names are asked of the person's `claude`, with no tool, on `oso-space-naming` (`spaces/summary`, ADR 0159), the plan's usage, with no prompt, on `oso-usage-probe` (`usage_probe`, drawn by `usage_view` in `*usage*`, ADR 0208), and a dictation's fix on `oso-dictation-fix` (`app/dictation/fix.rs`, ADR 0175; what fixes and the person's rewrites teach is kept on `oso-dictation-learn`, `app/dictation/learning.rs`, step 3, which adds what was learned often enough to TypeWhisper's dictionary, `dictation/dictionary`, `app/dictation/promoting.rs`, step 4; `oso-dictation-log` reads the log, `app/dictation/log_view.rs`), both through `oneshot`, which owns the options that keep such a run to itself, its private directory and its stop. `session-search` reads what was said in
  them, prompts and replies only, held in memory on `oso-history` (`history`, ADR 0145); no
  agent gets it, and none of it is logged. The only other reader of what was said is a native
  session's start, for its earlier turns (`past`, ADR 0165, part 5a). The clipboard's images a session is given
  (`images`, ADR 0142) are stripped of their metadata (`images/strip`, ADR 0264), written, converted by `sips` and removed on one `oso-images` thread,
  never the worker's. A native session's stream (ADR 0165) is read, folded into rows and
  rendered by pure functions (`native`), as the events every driver gives (`Event` in `driver/event.rs`, over `event/`, ADR 0341), what only Claude says in its `Claude`;
  the files outside `driver/claude` that may still name it are listed in `tests/architecture/claude_names.rs`, a list that only shrinks;
  a call drawn by its kind, not its name, but where a kind is too coarse;
  questions and a plan told from a call's request by their kind, but by exact names in the orchestrator's rules;
  only `driver/claude/wire.rs` and its modules touch its JSON,
  a request's parts among them (`wire/request.rs`, shown by `native/request.rs`: its block, its
  line and what of it was read, ADR 0182, its changes compared by `review::diff`; a call's
  questions' input read whole by `wire/questions.rs`, the block of all of them made by
  `request/questions.rs` (`Asking`), over `Block::questions`, their picks kept by
  `request/picks.rs` and their float's text written by `request/float.rs`, ADR 0310),
  the control layer's requests and answers included (`wire/control.rs`), the slash
  commands listed (`wire/slash.rs`) and what the status line reads of the answers
  (`wire/status_line.rs`, part 3a), what the stream says of Remote Control (`wire/remote.rs`,
  whose state is `sessions/native/remote.rs`, ADR 0181; `app/.../native/remote.rs` turns it on and
  off, and `start/connect` judges such a start, and reads the repository for its question on
  `oso-remote-look`) and a transcript's lines
  (`wire/transcript.rs`, part 5a), and its
  fixtures are recordings scrubbed of ids, paths and the person's setup. Its `claude -p` is
  started on the start thread, read on `oso-native-read`, `oso-native-batch` and
  `oso-native-err`, and written to on `oso-native-write` (`stream`);
  `app/sessions/hosting/native.rs` draws its rows on the UI thread, row by row, what a batch of
  its events says and comes to told by `native/folding.rs` with no `App` (ADR 0341, step 2a), in the buffer
  `native/buffer.rs` makes, its tool rows' look `sessions/native/render/tools.rs`, its turns' results
  kept at the right edge, and its replies' tables (`sessions/native/shown/table.rs`) for the window's width, by `native/widths.rs`, what stands after its rows one tail of parts (`sessions/native/tail.rs`, ADR 0182), and its bands and chips drawn by `app/draw/transcript.rs`. Only
  oso's marks stand in a row's first two columns. Its composer and
  queue are `app/sessions/hosting/native/composer.rs`, over the queue's rules in
  `sessions/native/queue.rs`, what holds the queue logged by `composer/queue_log.rs`, what oso composed put in or sent there `composer/composed.rs`
  (part 2f), what its placeholder says, the suggestion among it, `composer/placeholder.rs`, drawn by `app/draw/tiled/placeholder.rs`, its float over its host between the rules of `app/draw/tiled/composer.rs` (ADR 0170, ADR 0308), the row under its text (its session's footer and what its send key does) and its send's mark `composer/said.rs` there, over what a send would do, `sessions/native/sends.rs` (ADR 0305), which `composer/says.rs` keeps for each session, the pill a hidden draft leaves `composer/pill.rs` there, and its hiding and the pill's click `composer/hidden.rs`, what the person sent of it `native/prompt_history.rs`, kept on `oso-prompts` by `sessions/prompt_history` and walked and listed in `composer/past.rs`, its footer's words `sessions/native/footer.rs`, drawn by `app/draw/tiled/footer.rs` while the composer does not float, escaped by `sessions/send/escape.rs` as every send is, its interrupt `native/interrupting.rs`, over the control layer's
  rules in `sessions/native/control.rs` and the interrupt's in `sessions/native/interrupt.rs`,
  its slash commands `native/slash.rs`, over `sessions/native/slash.rs`, its status line
  `native/status.rs`, over `sessions/native/status.rs` and `get_usage`'s `sessions/native/usage.rs`
  (part 3a), its prompt suggestion and recap `native/suggesting.rs`, over
  `sessions/native/suggest.rs` (part 3f), its permission mode `native/mode.rs`, over
  `sessions/native/mode.rs` and the one mode type oso sends, `channel/protocol/mode.rs`
  (part 3b), its model and effort level as `/model` and `/effort` chose them
  `sessions/native/choice.rs`, kept beside its mode, with their argument's completion listed
  by `native/slash.rs` and opened by `dispatch/slash.rs` (part 3c), and its resume, a
  native fork and a native adoption `native/resume.rs`, an orchestrator's resume with a
  repository added `native/adding.rs`, offered by `app/sessions/spaces/offers.rs` (ADR 0176,
  part O-2), under the trust `sessions/start/trust.rs` judges, from what
  `app/sessions/hosting/trust.rs` gives it, and by the record, or for a
  worktree's resume its claim by `project::detect_root`, on the start thread (what sessions' tools
  run under, once started, `app/sessions/hosting/session_trusts.rs` judges; what counts as an
  open buffer of a project is `app/sessions/hosting/open_projects.rs`'s)
  (ADR 0165, step 2), or in an issue space's own directory under the space's gate
  `sessions/start/space_gate.rs`, from what `app/sessions/spaces/native.rs` judges (ADR 0176);
  its whole replies are highlighted as Markdown on the syntax threads, as
  documents no buffer owns, by `app/sessions/hosting/native/markdown.rs`, and their runs put
  on each reply's row by `sessions/native/markdown.rs` (part 2g) over what `sessions/native/shown.rs` draws of
  its Markdown; its to-do strip is
  `native/todo.rs`, over `sessions/native/todo.rs` and `driver/claude/wire/todo.rs` (part 3e); its switch to
  the TUI, `session-switch-mode`, is `app/sessions/hosting/switch.rs`, over the rules in
  `sessions/native/switch.rs`, its side and its transcript set aside meanwhile `native/switching.rs`,
  and back from the TUI `switch/back.rs`, its start waiting for the TUI's `claude` to be gone
  (`sessions/start/gone.rs`)
  (part 4d); its earlier turns, read from Claude Code's transcript on `oso-native-past`, which
  the start thread waits for, by `sessions/past.rs`, chosen by `sessions/native/past.rs`, read by `driver/claude/wire/transcript.rs` and
  drawn by `native/past.rs` (part 5a); `RET` on an address or a path a reply writes is found by
  `sessions/native/links.rs` and opened by `native/visit.rs`, which looks at the disk on
  `oso-transcript-look` (`visit/find.rs`, the project's files over `src/walk.rs`), offers
  several in a prompt (`visit/choose.rs`) and starts the opener on `oso-transcript-link`, or
  with the browser opens an address in a page beside the transcript (ADR 0198); `sessions/native/marks.rs` reads what opens by its shape, for that key and for the
  mark `render` and `markdown` draw it with (ADR 0207). `app/sessions.rs` and
  `app/sessions/` carry out what the worker, the jobs and the start thread find.
- `src/review.rs` runs git and diffs for an agent review on `oso-review` (ADR 0122), only for
  a trusted project's root, and git only through `oso_platform::process`, with `src/git.rs`'s
  runner, `TrustedRoot` and secret-name check. `review/refine.rs` refines a change block's words,
  for a git status and, as each file is read, for a review; `review/jump.rs` carries a line of
  the review to the file's text now, on the review's thread, for `RET`, which
  `app/reviews/visit.rs` opens (step 3), in the review layout's slot that `app/reviews/slot.rs` keeps with
  the spaces' kept trees (`sessions/spaces/kept.rs`, ADR 0160); `review/message.rs`'s fence rule
  (`backticks`) serves `vcs/pr/send` too. `review/view.rs`
  lays out a review buffer's whole text on `oso-review-view`, one thread per review, and
  `review/view/panes.rs` its two panes, which `app/reviews/layout.rs` switches areas to;
  `review/view/highlight.rs` opens each side as a document no buffer owns on the syntax threads,
  through the handle `app/reviews/highlight.rs` gives it, which also offers it the open
  buffers whose text a new side may be (`review/view/highlight/buffers.rs`), and
  `review/view/project.rs` lays the runs over the review's lines (step 9); `review/view/context.rs` lays out the unchanged lines around each hunk and keeps what the
  context keys (`commands/review/context.rs`) asked to see (step 13); `review/view/filter.rs`
  judges which files a review's filter hides and `review/view/files.rs` lays out its files pane,
  which `app/reviews/files.rs` puts in and `commands/review/files.rs` drives (step 6b); and
  `review/count.rs` counts the review menu's scopes on `oso-review-count`. `review/message.rs`
  composes the message of the person's comments that `app/reviews/send.rs` pastes into the
  review's session through `send_to_session` (step 12), or the space's orchestrator
  (ADR 0163), as `app/reviews/target.rs` decides; `review/ask.rs` composes `Q`'s question from
  the model's hunk or a region's rows, which `app/reviews/ask.rs` pastes and submits there, as
  `sessions/send.rs`'s `input_box` reads Claude Code's input box, shown in the layout's slot;
  `app/reviews/start.rs` starts a review in such a space from its repositories, their projects
  found by the detector's `find_root`, and a pull request's head worktree by
  `review/pr.rs`'s `head_worktree` on `oso-review-head`. `review/pr.rs` resolves a pull
  request's sides through `gh` and a fetch of objects alone (step 12b); `review/commits.rs`
  lists its commits and reads a commit's message, `app/reviews/walk.rs` steps through them,
  each an ordinary review of one commit, `walk/since.rs` shows what changed since the last
  review and `walk/saved.rs` links a saved commit's review again, and `commands/review/commits.rs` drives `M-n`, `M-p`
  and the commit list (ADR 0167). `review/saved.rs` is a
  saved review's file format (step 6), which `app/reviews/store.rs` reads and writes on
  `oso-review-store`, under the state directory, and `app/reviews/keep.rs` saves and brings
  back; `carry/reviews.rs` names the reviews a restart opens again (`app/reviews/handed.rs`). A
  review buffer's
  keys are listed in `commands::review::KEYS`, which `?` reads, and bound by
  `bindings/review.rs`.
- `src/git.rs` and `src/git/` are what every run of git shares (ADR 0127, as built): the
  runner (`run`), which starts git only through `oso_platform::process` with oso's own
  arguments and environment, every read bounded (`run/collect`) and a run past 10 s killed; object ids (`id`);
  `TrustedRoot` (`trust`), the only place git starts from; git's names and the secret-name
  check (`path`); what knows a directory again, which a restart keeps, and ADR 0204's one
  migration of what was kept before (`dir_identity`); the empty hooks directory under oso's state directory (`hooks`); and runs
  with no time limit in a process group of their own, which the person stops (`long`); `gh`, about
  the GitHub repository a remote names, and the remote pull requests are asked about
  (`PullTarget`) (`gh`, ADR 0121 and ADR 0127 step 5a); the worktrees git lists (`worktrees`,
  shared by the worktree jobs and a pull request's review); text from a run
  made safe to show (`said`); a push,
  a pull or a fetch gets the proxies and a session of its own with no controlling terminal
  (`Git::for_remote`, ADR 0127 step 2). The review, the worktree jobs and the git status use it;
  it uses none of them.
- `src/vcs.rs` and `src/vcs/` are source control's git status (ADR 0127): one thread per status
  buffer, `oso-vcs` (`work`), which runs git through `git`'s runner for a trusted root only,
  its reads in `read` and its writes to the index in `write`; staging lines cuts the patch
  (`cut`), and discarding is planned in `discard`, run in `keep`, which writes copies back too,
  and recorded in `discarded`, with `app/vcs/discard.rs` and `commands::vcs::discard` (the list's
  keys, `bindings::vcs::DISCARDED`);
  reads porcelain v2 and patches as untrusted bytes (`status`, `patch`), lays out the text with
  its outline and the table of what each line is about (`layout`), and turns the lines commands
  name into staging (`stage`). The index's lock that a stop left or a run failed on is looked at,
  noted and, after the person's `y`, taken away by `lock`, with `app/vcs/lock.rs` (ADR 0168). A
  commit runs on its repository's thread, `oso-vcs-run`
  (`run`), with the repository's hooks; what needs no git, its arguments, message, highlights,
  ring and log lines, is `commit`'s. Pushes, pulls and fetches run there too (`run/remotes`,
  streamed by `run/stream`), what they need that runs no git is `remote`'s, and the commit
  sections are read by `history` (step 2), with `app/vcs/remote.rs` and
  `commands::vcs::remote`. What is stopped, a merge, rebase, pick, revert or `git am` (a
  sequence, in the code), is judged by `sequence`, continued, skipped and aborted on the run
  thread (`run/sequence`), with `app/vcs/sequence.rs` and `commands::vcs::sequence` (step 3a).
  Stashes and branches are `stash`'s and `branch`'s, run on the run thread (`run/stash`,
  `run/branch`), with `app/vcs/stash.rs`, `app/vcs/branch.rs`, `commands::vcs::stash` and
  `commands::vcs::branch` (step 3b). The graph is `graph`'s: its records, `graph/lanes`, the
  text `graph/write` and its thread `graph/work`, `oso-vcs-graph`, with `app/vcs/graph.rs` and
  `commands::vcs::graph` (step 4); what its keys do with a commit is `app/vcs/graph/acts.rs`,
  run on the run thread (`run/graph`) (step 4b). A file's annotation (ADR 0209) is `blame`'s:
  the porcelain and the file's history read, the text `blame/write` and its thread `blame/work`,
  `oso-vcs-blame`, with `app/vcs/blame.rs`, what its keys ask of a line `app/vcs/blame/acts.rs`
  (a file at a revision shown in ADR 0122's side buffer, step 3), and `commands::vcs::blame`. Pull requests are `pr`'s: `gh`'s answers read,
  their texts `pr/write` and the repository's `gh` thread `pr/work`, `oso-vcs-gh`, through
  `git::Gh`, with `app/vcs/pr.rs` and `commands::vcs::pr` (step 5a); making and merging is
  `pr/create`, read for on the `gh` thread (`pr/work/create`) and run on the run thread
  (`run/pr`), with `app/vcs/pr/create.rs` and `commands::vcs::pr::create` (step 5a-2); issues are
  `pr/issue`, with `pr/write/issue`, `pr/work/issue`, `app/vcs/pr/issue.rs` and
  `commands::vcs::pr::issue` (step 5b-1); checks and threads sent to an agent session are
  composed by `pr/send` from what `pr/work/send` reads, with `app/vcs/pr/send.rs`, and shown and
  pasted by ADR 0122's `app/reviews/send.rs` (`send/pull.rs`) (step 6b). Its keys are listed in
  `commands::vcs::KEYS` and
  `commands::vcs::commit`, the commit menu is built in, and `bindings/vcs.rs` binds them;
  `app/vcs.rs` carries out what its commands ask, with `app/vcs/status.rs` (the status's own
  requests), `app/vcs/commit.rs` (messages) and `app/vcs/runs.rs` (runs and their log). What a commit asks of the worktree's agent session,
  a draft and a fix, is written by `vcs/agent.rs` and pasted, and the session tool `draft_set`
  answered, by `app/vcs/agent.rs` (step 6a).
- `src/dired.rs` and `src/dired/` are the directory editor's listings (ADR 0134): read on the
  lister's threads (`lister.rs`) from the descriptor, following no link but to tell where one
  leads, ordered and built there into a rope, highlights and a table of what each row names. A
  listing's keys are listed in `commands::dired::KEYS` and bound by `bindings/dired.rs`. Its
  commands that open a file, show a buffer or write the clipboard are `Person`, as the host
  carries them out after the command, where the agent channel's guards no longer see it.
  `W` writes a file page's address in `dired/browse.rs`, looks at the file on `oso-file-page`
  (`app/dired/browse.rs`) and opens the page with `app/browser/file_page.rs` (ADR 0206, "A
  listed file in a page: `W`").
- `src/project/scan.rs` looks for projects to switch to on `oso-scan` (ADR 0197), by
  detection's rules in `src/project.rs`.
- `src/walk.rs` walks a project's files on `oso-walk` (ADR 0114), and for `RET` on a path
  a native session's reply writes on `oso-transcript-look` (ADR 0207). Only it and
  `sessions/worktree/include.rs`, which matches `.worktreeinclude` (ADR 0121), use `ignore`,
  which review keeps: no guard test checks it. `src/grep.rs` searches them on `oso-grep` over the same
  walk, and `src/grep/preview.rs` reads a row's file for the preview on `oso-preview`, for the
  search, for `M-g d` and for the list of a server's places (ADR 0138). `src/grep/lines.rs`
  runs `consult-line`'s search of a buffer's lines, a snapshot of its text, on `oso-lines`
  (ADR 0154), and reads no file.
- Keep logic that can be tested without a window in `oso-core`. This crate
  translates events and wires things together.
- Dev-only code (the control socket, `oso ctl`, `oso dev`, timings) stays
  behind the `dev` feature; `just release-safety` checks it, the dev socket's restart methods
  among it, though `carry` ships for `oso-restart`.
- `src/channel/` is the agent channel and `oso mcp` (ADR 0085), in every
  build. It has no dev method, and runs only commands whose reach is `Look`
  or `Change`. Its server also serves the sessions' socket (`Policy::Sessions`, ADR 0165,
  step 2), which takes only a native session's bridge's early claim, `oso mcp --claim`
  (ADR 0195). A native session's requests come on its own stream (`--permission-prompt-tool=stdio`):
  `sessions/driver/claude/wire/permission.rs` reads them and their cancels and writes the answers, which
  `sessions/stream.rs`'s writer keeps a place for; they are taken, answered and cancelled in
  `src/app/sessions/hosting/native/permissions/stdio.rs`, and asked of the person
  by `src/app/sessions/hosting/native/permissions.rs` over `sessions::native::asks`: a call in the
  session's conversation (`permissions/request.rs`, over `sessions::native::request`, whose block is
  made on the stream's reader thread; what of it was read in `request/read.rs`, whether a key answers in
  `request/gate.rs`, its keys in `request/keys.rs` and the question before one not read in
  `request/ask.rs`; when point goes to its line, or a call's questions' float, in `request/point.rs`,
  with the input source in
  `app/ime/source.rs`, a tall block's head in
  `request/head.rs`, ADR 0182), a call's questions in a float over its window (`*questions: NAME*`,
  `Mode::Questions`, opened, written and read in `request/float.rs`, its keys and own answers in
  `request/picking.rs`, its send's gate in `request/gate.rs`, ADR 0310), and a plan as a
  block of the conversation (`request/plan.rs`, over `sessions::native::plan`, ADR 0353). What the
  person or an orchestrator answers is carried out in `permissions/answer.rs`: when a request's place
  takes a key in `answer/focus.rs`, the composer's chords in `request/keys.rs`, and what is drawn
  behind a request's line in `app/draw/request.rs` and behind its block in
  `app/draw/transcript.rs` (ADR 0180). What answers runs
  only as the person's key is pressed (`dispatch/answers.rs`). A plan's
  edit and its approvals with a mode are in `answer/plan.rs` (part 3d), the question before
  them in `answer/plan/ask.rs`; `answer/front.rs` says where a request waits, for
  `app/agent/requests.rs` and what is shown late (ADR 0182). `src/app/agent.rs` answers it on the UI thread, and
  `src/dispatch/agent.rs` runs its commands. `channel/diagnostics.rs` reads `oso-lsp`'s
  reports and URI rules, the one module of the channel that does (ADR 0138, step 11).
- End-to-end flows live in `tests/e2e` and run with `just e2e` (ADR 0049). They
  drive a dev build from outside, and start it through `oso_platform::process`.
- Module layers are in `guardrails/layers.txt` (`[oso]`).
- Every Rust file opens with its responsibility and a `Must not depend on:`
  paragraph (ADR 0041). The test checks names in backticks against the layers.
- The repository guard tests live in `tests/` (`workspace_lints.rs`,
  `architecture/`). Tests that need the `Dispatcher` stay inside the crate,
  including the text-grid snapshots in `src/dispatch/grid_tests.rs`
  (ADR 0045).
