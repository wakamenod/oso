# 0325. Several pictures of a transcript as a grid, and a float that shows one large

- Status: Accepted (the author, 2026-12-19, from pictures of a draft, through the orchestrator):
  every choice as recommended
- Date: 2026-12-19

## Context

A native session's transcript shows each picture large, one under another ([ADR
0231](0231-images-and-pdfs.md), step 8; [ADR
0200](0200-a-native-sessions-finished-turns-fold-to-one-line.md), "A folded turn's pictures"). That
suits one picture. Of six screenshots sent at once ([ADR
0318](0318-files-a-native-session-sends-the-person.md)), one fills a window: in a window of 1400 by
900 points, the six take about 3,900 points, over four screens, and the reply that speaks of them
is out of sight. To compare two, one scrolls.

The author asked for small pictures side by side, and one shown large that turns to the next, with
keys first. They chose from pictures of a draft.

## Decision

### The grid

- **When:** two or more kept pictures that follow one another, of one call, of one message of the
  person's, or of one folded turn. One picture alone shows as before, in every way.
- **What ends a group:** a caption (`sent · CAPTION`), a file's card, or a picture that was not
  kept. Each of those keeps its own line, and the pictures after it are a group of their own.
- **One label line:** `6 images · NAME · SIZE`, NAME and SIZE those of the picture at point. Where
  some are left out it says so: `12 of 15 images · NAME · SIZE`. No picture has a name under it.
- **Below it, one block** ([ADR 0250](0250-the-blockmap.md)) with rows of thumbnails of one height,
  from left to right in the order they came.
- **How many:** at most twelve, where it was six, of a call, or of a folded turn's calls together.
  Then the one line for the rest, `… N more images`, with `RET` on it as before.
- **A picture is always whole.** It is centred in its tile, which is as wide as the picture needs
  at the row's height, but from half as wide as it is tall to 2.2 times as wide. A wider or a
  taller picture has empty room beside it. The tile has a float's fill and an edge one pixel wide.

### Its size

- **A row is 6 text lines tall.** Where every picture fits in one row, the row grows until it is as
  wide as the window's text, or 14 lines tall.
- **Never larger than a picture:** a row is no taller than its tallest picture at a picture's pixel
  to a logical pixel, and no picture shows larger than that. Nor is a row taller than the window's
  text but two lines, nor a tile wider than it.
- **The narrowest tiled window that shows the transcript** sets it, so that no window hides a whole
  picture past its right edge. One picture alone is still fitted to the widest.
- **Once:** the block is set when the size of every picture of the group is read, or could not be,
  so that no tile moves while one looks. A picture whose size cannot be read has an empty square
  tile.

### Keys and clicks

- **On the label line,** with one cursor and no region, `C-f`, `C-b`, `<right>` and `<left>` go to
  the next and the previous picture, and `C-n`, `C-p`, `<down>` and `<up>` to the one below and
  above. They take a count. One cannot step through that line's letters with `C-f`, which the
  author accepts; `C-a`, `C-e`, `M-f` and `M-b` move in it as before.
- **Past the last picture,** or before the first, they go on as usual, to the line after the label
  or the one before it.
- **The picture at point** has a thick line around it in the accent of the Spaces pane's row at
  point. It shows where the window's point is on the label line. Each group keeps which one it was.
- **`RET`** on the label line, or a press on a thumbnail, opens the viewer at that picture. The
  press puts point there too: ADR 0246 lets a click on a block open what it shows.
- `C-c C-x C-v` turns the pictures off and on as before, and `TAB` folds as before.

### The viewer

- **It is a view** ([ADR 0315](0315-where-floats-appear-and-how-they-are-answered.md), family ②):
  the kept file in image-mode, in the buffer float
  ([ADR 0193](0193-a-float-that-shows-a-buffer-and-a-date-prompt.md)). So zoom, turning a picture,
  scrolling, the pixel cache and the sandboxed helper are image-mode's.
- **Its place:** centred on the editing area less the Spaces pane, which a float as large as a
  picture would cover. Where that leaves fewer than 44 columns it is on the whole editing area, as
  other views are. They stay where they are.
- **Its edges:** the picture's name on the top edge, `3 / 6` at its right, and on the bottom edge
  `n next · p previous · RET open in a window · q close`. `‹` and `›` at its sides take a press,
  and each is left out where there is no picture on that side.
- **One size while it turns:** as large as the largest picture of the group at a picture's pixel to
  a logical pixel, within that place. Each picture is fitted in it the same way and centred.
  A zoom changes the picture, not the float.
- **`n`, `p`, `<right>` and `<left>`** turn to the group's next and previous picture, with a count,
  and stop at the last and the first, saying so. The group is the grid's, not every picture in the
  session's directory, which is what `n` walks in an image-mode window. There is no sliding motion.
- **`RET`** closes it and opens the file in image-mode in the window beside, as `RET` on one
  picture's label does. `q` and `C-g` close it, with point on the picture it showed last. Every
  other key is image-mode's, or else closes it and acts beneath, as in any view.
- **`C-c C-c`,** which shows a picture's file as text in image-mode, only says to open the picture
  in a window first. An animation plays in the window, after `RET`; in the viewer `f` and `b` step
  its frames.
- **Its buffers are its own:** turning or closing it kills the buffer it leaves, unless the person
  already had the file open.

### Privacy

- **Nothing new reaches agents.** The transcript stays withheld (ADR 0231, Q5), and a buffer the
  float shows is withheld as every buffer float's is.
- **Nothing new is read, written or run:** the viewer opens files the keeper kept, never a path a
  message names.

### Cost

- **Per frame:** placing the tiles in view, at most 64 pictures as before. Each is a rounded box
  under its picture, so there is no new pipeline. A frame now holds 64 rounded boxes for panels,
  pills and edges, and two for each picture it may draw, so that tiles never take a panel's.
- **Memory,** worked out for a 2x screen, not measured: a large picture is about 9 MB today; a
  thumbnail about 0.3 MB, 1.4 MB in a row grown to 14 lines. The viewer holds one large picture and
  asks for the two beside it ahead, about 45 MB. All stay within `SHOWN_BUDGET` and the cache,
  256 MiB each.
- **Decoding:** as before, one picture at a time in the helper, and only what a frame shows,
  besides the viewer's two.

## Changes to accepted ADRs

- **0231, step 8:** "at most six a call" is twelve. "The widest tiled window showing a transcript
  sets a thumbnail's width" (Q1) and step 8b's "Fit" hold for one picture alone; a group's is
  above. "`RET` on a label opens the kept file … in the window beside" holds for one picture alone;
  on a group's label it opens the viewer. "Clicks wait" (Q4) is settled for a group.
- **0200, "A folded turn's pictures, as amended":** "at most six of the whole turn" is twelve,
  "each a label line … with its picture in a block below" and "Size" hold for one picture alone,
  and `RET` on a group's label opens the viewer. "A tall picture, as amended" holds for one picture
  alone.
- **0318, "What shows":** "a call shows six of its files" and a folded turn's six are twelve.
- **0193, "One at a time":** "it never shows a file's buffer" has one exception, a picture the
  images' keeper kept, through a call of its own (`Editor::open_picture_float`, PR 3). A file that
  may hold secrets is still refused.

- **0315, "Views use the editing area":** the picture viewer leaves the Spaces pane free as well,
  which the editing area includes.

## Pull requests

1. **This ADR, and tiles in `oso-render`:** a picture over a block's row may be in a tile,
   `RowPicture::tile` and `RowTile`. Nothing uses them yet, so nothing looks different.
2. **The grid:** groups, the label, the fit, keys and clicks. Until PR 3, `RET` and a press open
   the picture at point in the window beside.
3. **The viewer.**

Each brings its tests, its e2e flow and its changes to the API snapshots. None needs a dependency,
`unsafe`, a process or a new kind of file. A change of design on the way is recorded here, as
built.

### The grid, as built (PR 2)

- **The keys are the motion commands' own.** `forward-char`, `backward-char`, `next-line` and
  `previous-line` go among the pictures themselves, instead of keys of the transcript's: a mode's
  keys come before the person's `[keys]`, so such keys would take back `C-f` or `C-n` on every
  line of a transcript from a person who binds them otherwise. Whatever key runs the command, and
  a macro, does the same. With Shift, which selects text, and in an agent's run they move as on
  any other line.
- **The tiles are on the buffer,** in `oso-core`, under their block's key, with which one is at
  point. The motions, a press and the frame read the same ones. The host arranges them and is
  asked to write the label again when point goes to another picture.
- **So the keys need the grid to show:** with the pictures off, before every size is read, and
  where no size of the group could be, there is no block and the label is a line like any other.
- **A count** does what the key pressed that many times would: what is left past the last picture
  goes on from the label line's end, and past the first from its start.
- **The row above or below** is entered at the picture nearest across.
- **A picture the keeper could not write** is one whose size could not be read.
- **The folded turn's grid and the call's** are two groups, each with its own picture at point.

### The viewer, as built (PR 3)

- **`n` and `p` are image-mode's own commands,** answered from the group while the viewer shows, so
  that a person who binds them otherwise has them here too. `q`, `RET`, `<right>` and `<left>` are
  a table of its own above image-mode's.
- **A picture shows once its file is loaded,** as only then is it known to hold no secret. The float
  keeps the picture before until the next has its pixels, so that nothing flashes between them.
- **The two beside it are decoded ahead by their paths,** with no buffer: a hidden buffer for each
  would put files in `C-x b` that nobody opened. The one it left is kept too, for turning back.
- **It is centred on the windows it covers,** from the first beside the Spaces pane to the end of the
  last, as under cards the gaps between them take columns from the editing area's end.
- **Its sides have columns of their own,** two of the float's text and its padding. A press anywhere
  in them turns it, and the buttons never cover a picture.
- **It has 52 columns and 8 rows at least** where there is room, so that its edges hold its name, its
  place and its keys around an icon.
- **The picture it turns to is at point at once** in the transcript, not only as it closes.
- **A group with a picture that was not kept** has no grid and no viewer: `RET` on its label opens
  the one it names in a window, as before.

## Consequences

- Six pictures take 107 points where they took about 3,900, and the reply under them stays in
  sight.
- A screenshot's words cannot be read in a small thumbnail. Two or three pictures grow to a
  readable size in a wide window; for more, one opens the viewer.
- Two windows of unlike widths on one transcript both show the narrower one's grid.
- The label line's keys differ from every other line's of the transcript.

## Alternatives considered

- **Rows of 10 lines:** 334 points for the same six, and in a window of 60 columns 829, more than
  it shows. 6 lines take 313 there.
- **A name under each thumbnail:** a line more for every row, and the names of tools' pictures are
  often ids.
- **Six, as before:** nine fit in two small rows, so the limit would hide pictures there is room
  for.
- **Cropping a picture to its tile:** tiles of one shape, but a strip or a long page would lose the
  part that says what it is.
- **The widest window's fit, as for one picture:** a narrower window cuts whole pictures off.
- **The viewer going round from the last picture to the first:** one could not tell that one has
  seen them all.
- **The viewer as large as each picture:** it would jump at each turn, and its side buttons with
  it.
- **The viewer over the Spaces pane,** as other views are: it would cover most of the pane, and the
  conversation is beside it.
- **Every view off the Spaces pane:** it moves floats that nobody asked to move.
- **The picture in a window instead of a float, with `n` and `p`:** it exists, as `RET` in the
  viewer gives it, but it takes a window's place and walks every picture of the session.
- **A viewer oso draws itself, with no buffer:** it would need its own zoom, scrolling and budget.
