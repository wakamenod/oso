# 0360. Previews beside the code: SwiftUI and Compose

- Status: Accepted (the author, 2026-12-25); amended the same day, after the trials: oso draws SwiftUI itself
- Date: 2026-12-25

## Context

SwiftUI's `#Preview("name")` and Compose's `@Preview(name = "…")` show one view with a label. The author wants to see
them inside oso, beside the code, as the code changes, with one look for both languages.

What was tried on 2026-12-25 on a small sample: oso's Swift grammar and the Kotlin grammar of [ADR
0359](0359-kotlin.md) read every form of preview written for it. Both vendors' renderers drew a small sample:

- **Xcode has a tool that draws a named preview** and gives other programs a PNG, once the person allows it in Xcode's
  settings. A Mac preview came 3.0 s after an edit. Xcode asked again at the second start of the same program.
- **That permission is wide.** It covers all of the tool set, such as building and changing files, in every project
  open in that Xcode. No limit to a folder was found for this way of using it.
- **Google's `android` program draws Compose previews** on the Mac with no emulator, 1.9 to 3.0 s after an edit.

## Decision

What is marked (A) was chosen by the author on 2026-12-25, through the orchestrator. The rest is proposed.

- **Pictures first, for both languages;** a live SwiftUI preview in the device pane comes later, in an ADR of its own
  (A).
- **SwiftUI is drawn by oso itself,** not through Xcode's tool (A, after the trial). Another program could probably
  pass as the one the person allowed, and so have Xcode build and change files for it.
- **Compose is drawn by Google's `android` program,** which the person installs (A). oso downloads nothing.
- **A new picture comes after each save, while the window shows** (A).
- **Agents do not see previews.** The names stay in a file's outline, which is the file's own text.
- **No desktop Compose for now.**

### Finding previews

The definitions queries ([ADR 0190](0190-emacs-motion-by-expressions-defuns-paragraphs-and-sentences.md)) get a kind
`preview`: Swift's `#Preview` and types that are a `PreviewProvider`, and Kotlin's functions with `@Preview`. It runs
nothing, so it works in a restricted project too. A name that is computed is not known, and the row then has the line
alone.

### The window

`M-x preview-open` shows the file's previews in the other window: the list, and the chosen one's picture. The
selection stays in the code. The chosen preview is the one the cursor is in, else the last one.

| Command | Key in the buffer | What it does |
|---|---|---|
| `preview-open` | – | Show this file's previews and draw one |
| `preview-next`, `preview-previous` | `n`, `p` | Another preview |
| `preview-visit` | `RET` | Go to it in the code |
| `preview-refresh` | `g` | Draw it again |
| `preview-save-picture` | `s` | Save the PNG |
| `quit-window` | `q` | Close the window |

All are `Person`. The old picture stays, marked `old`, until the new one is there.

### Drawing

**SwiftUI has two ways, by what the project builds for.** Both use the project's own build and give the compiler a
changed copy of the one file, so the file itself stays as it is:

- **For the Mac:** a process with no window draws the view and ends.
- **For iOS:** a small host app of oso's shows the view in a simulator, and oso takes the picture there.

Neither has been tried on a project like a real app. A trial comes first, and the section for each says what it starts
and writes.

- **In a trusted project only,** checked at the command and before each start. Drawing builds and runs the project's
  code. The first `preview-open` in a project says so.
- **Opening a file draws nothing.** A hidden window draws nothing.
- One drawing at a time; a save meanwhile makes one more afterwards. `C-g` ends it. After three failures in a row,
  none until `g`.
- Processes start through `oso-platform::process`, off the UI thread, with no shell. `android` always gets
  `--no-metrics`.
- **oso changes no file of the project.** The build tools write their usual build directories.
- The view helper decodes the picture ([ADR 0231](0231-images-and-pdfs.md)), with a size limit.
- What is missing is named with the command that repairs it. oso never runs that command.

### Steps

| # | What | Needs |
|---|---|---|
| 1 | This ADR | |
| 2 | The finder for Swift | |
| 3 | The window | 2 |
| 4 | The finder for Kotlin | step 3 of ADR 0359 |
| 5 | Compose pictures | 3 and 4; a section here |
| 6 | SwiftUI pictures, for the Mac | 3, its trial; a section here |
| 7 | SwiftUI pictures, for iOS | 6, its trial; a section here |
| 8 | Dark mode, text size and device | 5 to 7 |

Step 5 and steps 6 and 7 do not wait for each other.

## Changes to accepted ADRs

- [ADR 0190](0190-emacs-motion-by-expressions-defuns-paragraphs-and-sentences.md): a preview counts as a definition
  for `imenu`, `C-M-a`, `C-M-e` and `C-M-h`.
- [ADR 0350](0350-code-outlines-and-symbol-places-for-agents.md): the outline names previews.

## Consequences

- Compose rests on a vendor's tool, which can change with any release.
- For SwiftUI, oso holds no permission in Xcode, and Xcode need not be open. In return oso has to get a real
  project's build, images and fonts right by itself.
- A SwiftUI picture may differ from the one in Xcode.
- A picture is as late as the build: seconds, not at each key.
- Build daemons may go on after oso ends, as for Java ([ADR 0356](0356-java.md)).

## Alternatives considered

- **SwiftUI through Xcode's own tool,** with a small helper program that holds the permission: the least work, and the
  same picture as Xcode's. The helper makes the gap smaller but does not close it. An agent kept in a sandbox could
  get work done outside it. Not taken (A).
- **A live preview at once,** in a small app of oso's own in the simulator: about twice the work, and it waits for the
  device pane.
- **Fetching the Compose renderer's files:** oso would download and keep up with them.
- **A plugin or a test target in the project:** it changes the person's project.
- **A language server for the names:** the grammars know them, also in a restricted project.
