# 0249. Open a PDF in the system's viewer where oso does not show it

- Status: Accepted, amended by 0319
- Date: 2026-12-07

## Context

oso shows a PDF's pages on macOS only, through the view helper
([ADR 0231](0231-images-and-pdfs.md), step 5). On Linux and Windows a pdf-view-mode window
shows one line instead: "PDFs are shown on macOS only." ADR 0231's Q4 promised a key there that
opens the PDF in the system's viewer, with reach `Person`, and left it to step 5e.

oso starts the system's opener today only on web addresses: `open_link` and its kin in
`oso_platform::process` ([ADR 0127](0127-source-control-and-github.md), step 5a, Q5;
[ADR 0191](0191-local-tools-and-services.md); [ADR 0206](0206-a-browser-in-a-pane-through-cef.md), B4f). Each takes an address it checks
character by character. A file is another matter: the system's opener runs whatever app the
file's type names, so the file it is given decides what runs. The openers guard
(`crates/oso/tests/architecture/openers.rs`) says a new opener needs an ADR.

## Decision

1. **`C-c C-o` (`pdf-view-open-externally`) in pdf-view-mode** opens the PDF's file in the
   system's viewer (Q4 of the step 5e plan). Its reach is `Person`: agents never run it, as ADR
   0231's Q4 says.
2. **Off macOS only (Q3):** on Linux and Windows the line in place of the page names the key:
   "PDFs are shown on macOS only. C-c C-o opens this one in the system's viewer." On macOS, where
   oso shows the PDF, the key is bound too but opens nothing and says so: "The PDF is shown
   here; C-c C-o opens it elsewhere only off macOS"
3. **`oso_platform::process::open_file_in_viewer(path)`**, a new opener beside `open_link`:
   - It opens only a file the opener cannot take as anything but a PDF document: `path`, once
     made canonical, must be absolute, name a regular file, and end in `.pdf` in any case. The
     opener picks the app by that name, so a file that is not named `.pdf` never reaches it,
     whatever its content.
   - The path is the canonical one, so a link is followed first and the opener is given the
     file it leads to, whose name is the one checked.
   - It must hold no control character. On Windows it must also hold no `"` or `,`, which
     `explorer.exe` takes apart, and the `\\?\` prefix that making it canonical adds is taken
     off a drive's path; a UNC path is refused.
   - The tool is the one links use: `/usr/bin/open` on macOS (never called by this ADR's key,
     but kept for one rule), `xdg-open` from `PATH` elsewhere on Unix, without the project on
     it, and `explorer.exe` in `SYSTEMROOT` on Windows. It is spawned as every child is, its
     input closed, its output dropped.
   - The spawn line logs no argument: a file's path is the person's, and stays out of the log.
4. **Off the UI thread:** making the path canonical and reading its kind are I/O, so the key
   asks the host, which does both on a thread of its own, starts the opener there, and waits for
   it as links are waited for (`app/opener.rs`). The echo area says "Opened NAME", "Opening
   NAME" or why it could not, with the file's name, not its directory.
5. **What it refuses:** a buffer that visits no file ("The PDF is not associated with a
   file"), and any path the opener refuses, with its reason.
6. **The openers guard** gains `open_file_in_viewer`, with the one file that may call it, once.

## Consequences

- The promise of ADR 0231's Q4 is kept: on Linux and Windows a PDF can be read, outside oso.
- A file sniffed as a PDF but named otherwise does not open: the name is what the opener goes
  by, so it is what is checked.
- A PDF that may hold secrets ([ADR 0044](0044-control-socket-trust-and-secret-buffers.md)) opens like any other: the person asked for it, at the
  keyboard, and nothing of it reaches oso, the log or agents.
- oso-core's `PdfChange` gains a variant, and oso-platform a function: both public API.
- No e2e flow can check it, as none may start a desktop app; unit tests check the opener's
  rules and the command's reach and messages.

## Alternatives considered

- **Record the opener as built under ADR 0231 (Q5 (a)).** Rejected (Q5 (b)): the guard asks
  for an ADR for each new opener, and a file is a new kind of thing to open.
- **Check the file's content, not its name.** Rejected: the opener goes by the name, so a check
  of the content would let a file named `.command` or `.desktop` through if it began as a PDF.
- **Bind it on macOS to open the PDF in Preview (Q3 (b)).** Rejected for now: oso shows PDFs
  there, and no one asked for it.
- **`W`, as dired's `browse-url-of-dired-file` (Q4 (b)).** Rejected: pdf-view-mode's own keys
  of this kind are `C-c` keys, and `W` fits the page to the window's width there.
