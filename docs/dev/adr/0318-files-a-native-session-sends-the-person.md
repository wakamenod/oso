# 0318. Files a native session sends the person

- Status: Accepted (the author, 2026-12-15, through the orchestrator), amended by 0325 (twelve
  files, several pictures as a grid)
- Date: 2026-12-15

## Context

A native session ([ADR 0165](0165-native-claude-sessions-the-route.md)) may call
`SendUserFile` to show the person a file, such as a PNG it rendered. The call's input names
the files, `{"files": [PATH, …], "caption": TEXT, "display": "render" | "attach", "status":
…}`, and its result is text that lists them as delivered. No picture reaches the stream, so
the transcript shows only the call, and a finished turn folds it away
([ADR 0200](0200-a-native-sessions-finished-turns-fold-to-one-line.md)). The author asked
for such pictures to show in the conversation, as other agents' UIs show them.

What exists:

- A picture a result or the person's message brings as an `image` block is kept in the
  session's private directory ([ADR 0142](0142-attaching-the-clipboard-s-image-to-a-session.md))
  as `<id>-<n>.<ext>`, labelled `image · NAME · SIZE`, and drawn below its label by the
  sandboxed view helper ([ADR 0231](0231-images-and-pdfs.md), step 8). A folded turn keeps
  its calls' pictures under its line (ADR 0200, "A folded turn's pictures, as amended").
- ADR 0231 left out (Q8) reading files the model names, and `RET` on a label opens "the kept
  file, never a path the message names" (step 8a).
- `RET` on a path in a reply opens it as `C-x C-f` would
  ([ADR 0198](0198-opening-links-and-paths-in-a-native-transcript.md)).

Here oso must read a file an agent named, so this is a change to the trust model.

## Decision

### What is read, and when

- **The call:** a `SendUserFile` call of the session's whose result is not an error. A call
  the person denied, or that failed, shows nothing more than its line.
- **When:** as its result reaches oso live. An earlier turn read from the transcript, on a
  resume or a restart, reads no file: it shows the copy kept then, or says it is no longer kept
  (see "Earlier turns").
- **Which files:** the first 64 of `files`; past them, only how many is said. A relative path
  is taken from the session's directory, `~` is not expanded, and a path is kept to 4096
  bytes.
- **Where they may be:** anywhere on this computer (the author's choice), within the checks
  below. An agent's renders are usually in its temporary directory, outside its checkout.

### The checks (the trust model)

In this order, off the UI thread; the first that fails gives the card's reason:

1. **Not on another computer or a device:** a path ADR 0198 never looks at (`//host`,
   `\\host`, a prefix other than a drive's, `/net/…`, macOS's `/Network/…`, a Windows
   device's name) is not opened. Reason: "on another computer".
2. **Not secret:** a path whose name, or that of where it leads, may hold secrets (ADR 0028,
   ADR 0044) is not opened. Reason: "secret".
3. **A regular file of this user's:** opened without following a link at its last name and
   without waiting (`file_meta::open_regular_here`), then checked on the open file: a regular
   file, and this user's (`privacy::is_this_users`). A directory, a device, a pipe, a socket, a
   link or another user's file is not read. Reasons: "not found", "not a regular file", "not
   this user's". On Windows, which has no such simple owner, the file need only be regular.
4. **What it is, by its leading bytes:** with `display` `attach`, nothing is read: the file is
   a card. Otherwise its first bytes are read: PNG, JPEG, GIF and WebP are pictures, by the
   bytes, never the extension. Anything else is a card, and no more is read.
5. **Size:** a picture of at most 20 MiB, ADR 0231's limit for a transcript's picture, is read
   whole. A larger one is a card. Reason: "too large to show". One call reads at most 64 MiB in
   all; past that, a picture is a card. Reason: "not kept, too many bytes".

- **The copy:** a picture read is kept in the session's private directory as
  `<tool_use_id>-sent-<n>.<ext>`, `0600`, made with `create_new`, by the images' keeper, as a
  picture from the stream is. From then on it is that picture: its size and pixels are read
  by the sandboxed view helper from the kept file, `RET` opens the kept file, and ADR 0142's
  sweep and a session's archive remove it.
- **A snapshot:** what shows is the file as it was when the result came. A later change to
  the file changes nothing shown.
- **oso decodes nothing.** Only the leading bytes are looked at in oso's process, as image-mode
  does (ADR 0231, "Image files").
- **Its thread:** one thread of its own, `oso-sent-files`, started at its first job, reads the
  files one at a time and hands the pictures to the keeper. A file on a slow disk holds only
  this thread, never the UI thread, the stream's reader or the keeper.

### What shows

Under the call, and under its folded turn's line:

- **The caption,** if any: a line `sent · CAPTION`, cut to one line.
- **A picture:** `image · NAME · SIZE` with its picture below, as a `Read`'s; NAME is the
  path's file name.
- **A card,** for anything else: `file · PATH · SIZE`, and the reason if one of the checks
  above gave one. PATH is the path as the agent wrote it, dim, as a name from the model is.
  An SVG, a PDF and an HTML page are cards for now. `RET` on a card opens PATH beside the
  session as ADR 0198 opens a path: as `C-x C-f` would, where opening runs nothing and a secret
  file is a secret buffer. A card that says "on another computer" opens nothing.
- **How many:** a call shows six of its files, then `… N more`, where `RET` shows them all,
  as for its pictures (ADR 0231).
- **A folded turn** shows its sent files first among its six, in the order they came, then its
  other pictures, then `… N more` (amending ADR 0200). Captions do not count toward the six.
- **Until the files are read,** the call shows its caption only. Their lines come with the
  keeper's answer, and the row is drawn again, as for a late result (ADR 0200).
- **The call's line** gives the caption, or else the first file, as its text.

### Earlier turns

- A sent picture of a turn read from the transcript shows its kept copy if one is there,
  found by its name, one look per picture on `oso-sent-files`.
- If none is, because the sweep took it after 7 days or the transcript came from elsewhere,
  the card says "no longer kept", and the path is not read again (the author's choice): the
  file may have changed since.
- Which file had no copy because it was no picture is not recorded, so the card goes by the
  path's extension alone, which nothing reads: `png`, `jpg`, `jpeg`, `gif` or `webp` says "no
  longer kept", any other shows PATH without a size or a reason. `RET` opens PATH either way.

### Agents

- **Nothing new reaches them.** A native transcript, with its captions, labels and pictures,
  stays withheld from every agent, and a picture of oso's window paints it over
  ([ADR 0259](0259-a-picture-of-osos-window-for-agents.md)). A picture opened with `RET` is
  an image buffer of the kept copy, as a `Read`'s is today.
- The dev socket's rows give the labels and cards, as before; dev builds only.

### Cost

- No work per frame, and nothing on the UI thread but the rows and their labels.
- Each sent picture costs one read of at most 20 MiB and one write, off the UI thread, then
  what any transcript picture costs.

### Public items

None. No new dependency, crate, crate edge or `unsafe`.

## Changes to accepted ADRs

- **ADR 0231, "Left out (Q8)":** files the model names are still not read for a shell
  command. A file a `SendUserFile` call names is read, as above.
- **ADR 0231, step 8a, "`RET` on a label opens the kept file, never a path the message
  names":** this still holds for pictures. A sent file's card opens the path the call named,
  as ADR 0198 opens a reply's path.
- **ADR 0200, "A folded turn's pictures, as amended", "What stays" and "How many":** a folded
  turn shows its sent files first among its six, and their cards and captions as well as its
  pictures.

## Consequences

- A picture an agent renders for the person shows in the conversation, in an open turn and a
  folded one, as other agents' UIs show it.
- oso now reads a file an agent named. The checks keep it to this user's regular, non-secret
  files on this computer, and only for a call the person let run. The agent could read the same
  file, and a `Read` of it already shows it inline.
- A kept copy sits in oso's cache directory for up to 7 days, readable by this user's
  processes, as the original was.
- A turn read from a transcript after the sweep shows cards where pictures were.
- A session may keep up to 64 MiB per call, with no bound per session beyond the 7-day sweep,
  as for its other pictures.
- SVGs and PDFs show as cards; showing them inline is later work.

## Alternatives considered

- **Draw the file at its path, with no copy:** what shows would change when the file did, and
  a resume would read whatever is at the path then.
- **Read on the stream's reader thread:** a slow disk would hold the session's stream.
- **Read on the keeper's thread:** a slow disk would hold pasted images and the sweep.
- **Only the session's directories:** an agent's renders are usually in its temporary
  directory, so most would not show.
- **Show the files of a failed call:** a denied call is a decision; its files are not shown.
- **Read the path again on a resume:** the file may have changed, and the person would see
  it as what was sent.
- **Parse the result's text for the delivered paths:** its form is not documented; the input
  and `is_error` say the same.
