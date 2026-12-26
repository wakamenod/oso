# 0231. Images and PDFs

- Status: Accepted (the author, 2026-12-06); step 2 as built (2026-12-06), and for the session switches and modelines (2026-12-07); step 3 as built, in part (2026-12-06); step 4 as built, in part (2026-12-06); step 5 as built (2026-12-06, done 2026-12-07); step 6 as built, in part (2026-12-07); step 7 as built (2026-12-07); step 8 as built (2026-12-07); amended by 0245, 0251, 0200 (a folded turn's pictures, 2026-12-13), 0318, 0325 (several pictures as a grid), 0330 (marks for kinds), and 0355 (the session states' marks, and icons for kinds); colour profiles (the author, 2026-12-26); amended by 0362 (an SVG's text in XML mode)
- Date: 2026-12-06

## Context

The author asked for three things:

- **(a) Marks drawn as images.** *Spaces*' state marks and spinner, the fold placeholder and
  the like are text glyphs today. Drawn as small pictures, a cell wide, they look more like a
  modern UI. This is about looks only: the M-j drift was fixed in #829, and an image spinner
  would not have fixed it, as ages change the text too.
- **(b) Images in a native session's transcript.** A screenshot a tool returned, an image the
  person pasted, or an image file a Read showed, shown inline as a thumbnail that opens
  larger. The author's own Emacs client for Claude Code already does this.
- **(c) Image and PDF files, as the author's Emacs shows them.** Opening a `.png`, `.jpg`,
  `.gif`, `.webp` or `.svg` shows the picture, as Emacs's image-mode does. Opening a `.pdf`
  shows its pages, as the author's Emacs does.

What exists:

- `oso-render` draws pictures: `PaneContent::Image` (a web page's snapshot) and
  `PaneContent::Icons`. `image.rs` keeps one texture per picture id while a pane shows it, at
  most `MAX_IMAGES` (64) a frame ([ADR 0206](0206-a-browser-in-a-pane-through-cef.md), B3c).
- `oso_platform::image::decode` decodes JPEG and PNG through CoreGraphics, in oso's process. It
  exists only on macOS with the `browser` feature. Its input is only Chromium's own snapshots.
- The glyph atlas has a coverage texture (tinted by the face) and a colour texture
  ([ADR 0036](0036-text-system-and-glyph-atlas.md)).
- [ADR 0006](0006-display-model.md) plans variable row heights for inline images. The
  BlockMap that would hold them is not built.
- [ADR 0142](0142-attaching-the-clipboard-s-image-to-a-session.md) keeps a session's pasted
  images in a private directory. It converts a TIFF with `sips` in a child process, "so that
  decoding another app's image never runs in oso's own process, which holds every buffer".
- There is no decoder for files or for agents' images.

Images and PDFs from disk and from agents are untrusted input. Image and PDF decoders written
in C have a long record of memory-safety bugs exploited through a single file, such as
CoreGraphics' JBIG2 decoder (FORCEDENTRY) and libwebp (BLASTPASS). A crafted file can also
cost unbounded memory or time through a decompression bomb, a huge size in a small header, or
thousands of animation frames. oso's process holds every buffer and the agent channel.

The author's Emacs, read for this ADR:

- **Images:** image-mode with no settings of its own, so Emacs's defaults hold.
  `image-auto-resize` is `t`: a picture is scaled down to fit the window, never up. It is fit
  again 1 s after the window's size changes. An animation plays once on `RET`.
- **PDF:** pdf-tools, with `pdf-view-mode` for `*.pdf` and for files starting `%PDF`. The
  author's settings:
  - `pdf-view-display-size` is `fit-page`, `pdf-view-use-scaling` is `t` (sharp on a Retina
    screen), and `pdf-view-resize-factor` is 1.1.
  - Own keys: `j` and `k` go to the next or previous line or page. `C-s` is isearch, which
    pdf-tools turns into a search of the PDF. `h`, `t` and `D` add and delete annotations.
  - Line numbers and whitespace mode are turned off in PDF buffers. The page is saved per file
    (saveplace-pdf-view).
  - Midnight mode is not set, and continuous scrolling (pdf-roll) is off. doc-view is not used.

The author's Emacs client for Claude Code shows a transcript's images:

- The line's text names the image: "image · NAME · SIZE". The picture is drawn over that text,
  at most 400 px tall and at most the width of the text column.
- At most 6 images per tool call, then "… N more images". A tool call that brought an image is
  unfolded.
- `RET` opens the image in image-mode beside the session. GIFs loop inline. Images given by URL
  are never fetched; they are drawn as a link.
- One command turns inline images on and off.

## Decision

### Decoding: one sandboxed helper (Q1, Q2)

- **All decoding of untrusted bytes runs in `oso-view-helper`**, a separate small executable.
  This covers image files, images in a transcript and PDF pages. oso's own binary links no
  image or PDF decoder; a guard test checks that `image`, `png`, `zune-jpeg`, `gif` and
  `image-webp` are not in `oso`'s dependency tree.
- **One helper per oso instance**, started at first use through `oso_platform::process`
  ([ADR 0010](0010-process-and-network-policy.md)). It stays running. It is started again after
  it crashes or is killed.
- **Requests run on a thread of their own** (`oso-view`), never on the UI thread. One request
  runs at a time. A new request for a picture replaces one still waiting for it.
- **The file goes by fd.** oso opens the file as it opens any file, then passes the open
  descriptor (`PassedFd`). The helper never opens a path.
- **Pixels go over a shared mapping.** oso makes a file in its private runtime directory with
  `create_new`, unlinks it at once, sets it to 64 MiB, and passes it to the helper, which maps it
  as well. The helper's decoder writes straight into the mapping. The pipe carries only
  requests and replies: a picture's header and "done". oso copies the pixels out, or uploads
  them to the GPU from the mapping, before it sends the next request.
- **The macOS sandbox:** the helper loads the frameworks it needs, then calls
  `sandbox_init` with the named profile `pure-computation`. After that it cannot open files,
  reach the network or start processes. It can still use the descriptors it was given.
  - The helper's first PR checks that PDFKit still draws a PDF's text with fonts the PDF does
    not embed. If it does not, the helper uses a profile of its own that also allows reading
    the system's fonts and nothing more. The author reviews that profile.
- **New crates** (ADR 0038):
  - `oso-view`: the requests, the replies and the limits. Used by `oso` and by the helper.
  - `oso-view-helper`: the executable. It holds the decoders.
  - `oso-platform` gains two modules: `shared_map` (the mapping) and `sandbox` (the
    `sandbox_init` call).
  - `guardrails/layers.txt`: `oso-view-helper` goes on the top line with `oso` and
    `oso-browser-helper`, and `oso-view` on the line of `oso-render`.
- **Packaging:** the helper is bundled with oso the way the browser's helper is, and updated
  with oso ([ADR 0212](0212-a-dist-updates-itself.md)).
- **Unchanged:** ADR 0206's `oso_platform::image` keeps decoding the browser's snapshots in
  process. They are Chromium's own output, not a file's bytes.

### Decoders (Q3)

| Kind | Decoder | Where |
|---|---|---|
| PNG, JPEG, GIF, WebP, BMP | the `image` crate (`png`, `zune-jpeg`, `gif`, `image-webp`) | every platform |
| SVG | `resvg` | every platform |
| HEIC, HEIF, TIFF | ImageIO | macOS only |
| PDF pages | CoreGraphics' `CGPDFDocument` | macOS only |
| PDF text, glyph rects, outline, page labels | PDFKit (`objc2-pdf-kit`) | macOS only |

- **Colour profiles (the author, 2026-12-26).** A still PNG, JPEG or WebP with an ICC profile for red, green and
  blue has its colours turned into sRGB, by the crate `moxcms`, which `image` already brought in. Before, the numbers in
  the file were shown as if they were sRGB, so a photo or a screenshot in Display P3 looked dull.
  - The module `profile`, below the decoders, does it in the helper's sandbox, once the picture has its drawn size. The profile is the file's, so a stranger's.
  - One of 4 MiB or more, one that cannot be read, or one of another kind (grey, or ink) leaves the picture as it was.
    So does one that is sRGB itself, by trying 216 colours, so that rounding touches no pixel.
  - An animation's profile, a GIF's, and a PNG's colour chunks other than the profile are not read. ImageIO turns HEIC,
    HEIF and TIFF into sRGB itself.
- An SVG reads no external file, and its text uses fonts loaded before the sandbox starts.
- Licences: these crates are MIT, Apache-2.0, Zlib or BSD-3-Clause, which `deny.toml` allows.
  `just deny` checks this when they are added.
- Not used: MuPDF (AGPL) and Poppler (GPL) by licence. pdfium: see Alternatives.

### Limits

- **Read from the header before any pixel is allocated:** a picture is at most 16384 px on a
  side and 100 megapixels. A larger picture is refused, and the buffer says its size.
- **The helper's memory:** `image::Limits` caps its allocations at 1 GiB. oso also watches the
  helper's memory and kills it past 1.5 GiB.
- **Time:** each request has 5 s. Past that oso kills the helper and starts it again. The
  buffer says the picture took too long.
- **What a reply holds:** at most the GPU's largest texture side, and at most 64 MiB of RGBA.
  A larger picture is drawn scaled down to fit that limit.
- **Animations:** at most 1000 frames and 512 MiB in all. Past either, only the first frame
  shows.
- **A transcript's image block:** at most 20 MiB once decoded from base64. A larger block shows
  its label only.
- **File size:** at most 256 MiB for an image file and 1 GiB for a PDF. A larger file shows its
  bytes, as any binary file does
  ([ADR 0022](0022-text-buffer-and-file-loading.md)).

### Textures and caches

- `MAX_IMAGES` stays 64 a frame. Marks do not count toward it: they are glyphs.
- Textures of the pictures shown come to at most 256 MiB in all. A picture past that shows its
  label until room frees.
- Textures no pane showed in a frame are kept up to 64 MiB, least recently used first out, so
  scrolling back is cheap.
- Decoded pixels are cached in oso up to 256 MiB, least recently used first out, keyed by the
  source, its version, the size, and the page or frame.

### Marks drawn as images (a, Q5, Q6)

- **Artwork:** marks are SVGs drawn for oso, kept in `oso-render` and embedded with
  `include_bytes!`. If they look poor at review, Lucide's icons (ISC) replace them.
- **Rasterizing:** `resvg`, in process, rasterizes the marks into the glyph atlas's coverage
  texture at the cell's size times the scale factor. Only embedded bytes reach it; an SVG file
  goes to the helper.
- **Colour:** a mark is tinted by its face, as a glyph is. Themes, dimming and *Spaces*' blink
  work unchanged.
- **The text stays:** the buffer keeps the mark's character. Copying, search, `n`/`p` and
  agents see the same text as today; only the drawing changes. A producer tags the cell as a
  mark. A mark with no SVG draws its character.
- **The first marks:** *Spaces*' state marks, the spinner and the fold placeholder
  ([ADR 0229](0229-folding.md)).
  - The spinner keeps [ADR 0131](0131-an-orca-style-sessions-pane.md)'s clock: one frame every
    125 ms, one character edit per frame. Each Braille frame draws as one frame of the mark, so
    the spinner adds no wakeups.
- **The modeline's marks** follow only after the author reviews a screenshot. Emacs shows them
  as text.
- **On by default.** `[ui] marks = "text"` in `config.toml` draws the characters as today.

### The display model

- **A whole-buffer view:** an image or PDF file opens as a file buffer of a "view" kind.
  - Its text stays the file's bytes, read-only, as a binary file's text is today (ADR 0022).
  - Its window draws `PaneContent::Image`, extended with a source rectangle, a scale, a
    rotation and a recolour, which midnight mode uses.
  - Line numbers and whitespace marks are never drawn in a view.
- **Inline pictures:** the first slice of the BlockMap (ADR 0006).
  - A block is a whole number of rows below a buffer line. There are no pixel heights yet.
  - The cursor never enters a block: `C-n` from the line above it goes to the line after it,
    as Emacs moves over an image's line.
  - A text pane carries pictures placed on its rows, drawn over the block's cells.

### Image files: image-mode (c)

- **Which files:** by extension, ignoring case: `png`, `jpg`, `jpeg`, `gif`, `webp`, `bmp` and
  `svg`, plus `heic`, `heif`, `tif` and `tiff` on macOS. Also a file whose leading bytes say
  PNG, JPEG, GIF or WebP.
- **The first view:** scaled down to fit the window, never enlarged (`image-auto-resize` `t`).
  It is fit again 1 s after the window's size changes.
- **The modeline** names the mode `Image[png]`, as Emacs does.
- **Keys:** Emacs's `image-mode-map` as `emacs -Q` has it:

  | Keys | Command |
  |---|---|
  | `i +`, `i -` | increase and decrease the size, 20% a step |
  | `s w`, `s h`, `s i`, `s b` | fit to window, to height, to width, both (scale down only) |
  | `s o`, `s 0`, `s s`, `s p` | original size, initial size, set scale, set percent |
  | `i r`, `s r`, `i h`, `i v` | rotate, set rotation, flip horizontally, flip vertically |
  | `SPC`, `S-SPC`, `DEL`; `C-n`, `C-p`, `C-f`, `C-b`, `C-a`, `C-e`, `M-<`, `M->` | scroll a picture larger than the window |
  | `RET` | play or stop an animation, once through |
  | `f`, `b`, `F` | next frame, previous frame, go to frame |
  | `a +`, `a -`, `a 0`, `a r` | faster, slower, reset speed, reverse |
  | `n`, `p` | next and previous image file in the directory, by name |
  | `w` | copy the file's name |
  | `C-c C-c` | show the file's bytes, and back |
  | `g`, `q` | revert, quit the window |
  | `C-<wheel>` | zoom |

- **Not built:** Dired marks (`m`, `u`), the wallpaper (`W`), fit the frame (`s f`), smoothing
  (`s m`), crop, cut and save (`i c`, `i x`, `i o`), and the hex view (`C-c C-x`).

### PDF files, as pdf-tools (c)

- **Which files:** `*.pdf` in any case, and any file starting `%PDF`. macOS only (Q4).
- **The first view:** fit the page (`fit-page`). Pages are drawn at the screen's scale
  (`pdf-view-use-scaling`). One page shows at a time, with no continuous scrolling.
- **Keys:** pdf-tools' map with the author's additions:

  | Keys | Command |
  |---|---|
  | `n`, `p`, `<next>`, `<prior>` | next and previous page |
  | `SPC`, `DEL`, `S-SPC` | scroll a screen, or go to the next or previous page at the edge |
  | `C-n`, `C-p`, `<down>`, `<up>`, and the author's `j`, `k` | scroll a line, or go to the next or previous page at the edge |
  | `M-<`, `M->` | first and last page |
  | `M-g g` | go to a page |
  | `M-g l` | go to a page label |
  | `+`, `=`, `-` | zoom in and out by `pdf-view-resize-factor`, 1.1 |
  | `0` | reset the zoom |
  | `W`, `H`, `P` | fit width, height, page |
  | `R` | rotate |
  | `B`, `N`, `l`, `r` | back and forward through the page history |
  | `m`, `'` | save the position in a register, jump to it |
  | `o` | the outline, in a buffer of its own; `RET` goes to the page |
  | `C-s`, `C-r` | search the page text forward and backward, going on to the next page |
  | `M-s o` | occur: every match, in a buffer of its own |
  | `C-c C-r m` | midnight mode, in pdf-tools' colours `#839496` on `#002b36` |
  | `C-c C-r t` | themed mode, in the theme's foreground and background |
  | `g`, `q`, `Q` | revert, quit the window, kill the buffer |

- **Midnight and themed modes** recolour the page on the GPU. The page is not drawn again.
- **Search** finds matches with the `regex` crate over the page text the helper gives. Each
  match is drawn as a box over its glyph rects.
- **The modeline** shows the page as `P3/12`.
- **The page before and after** the one shown are drawn ahead.
- **The page and fit** are saved per file in oso's state directory, as saveplace-pdf-view does.
- **Later:** annotations (the author's `h`, `t`, `D`; Q8), links (`f`, `F`), selecting and
  copying text with the mouse, and slices (`s b`, `s m`, …).
- **Linux and Windows (Q4):** a PDF shows a message that says so, with a key to open it in the
  system's viewer. Opening it there needs a person at the keyboard (reach `Person`).

### Images in a native transcript (b, Q7, Q8)

- **Where images come from:**
  - Image blocks in tool results: a Read of an image file, an MCP screenshot.
  - Image blocks in the person's messages.
  - The `@PATH` images oso kept for a prompt (ADR 0142).
- **Where they are kept:** each block is decoded from base64 and written to the session's
  private directory from ADR 0142, `0600`, with `create_new`.
  - The file is named `<tool_use_id>-<n>.<ext>`. The id may hold only `[A-Za-z0-9_-]`, and the
    extension comes from the media type: `png`, `jpg`, `gif` or `webp`.
  - A block streamed during a turn and the same block in the message that closes the turn get
    the same name, so the image is written once.
  - The files go when ADR 0142's sweep or a session's archive removes that directory.
- **Images given by URL** are never fetched. They show as a link.
- **What shows:**
  - A label line is the text: "image · NAME · SIZE". NAME is the file a Read named, or else
    the kept file's name.
  - Below it, a block holds the thumbnail: at most 400 logical px tall, at most the width of
    the text column, to scale, never enlarged. (Since ADR 0200's "A folded turn's pictures", a
    picture's pixel to a logical pixel, within the window's text width and its height but two
    lines.)
  - The block appears once the helper has read the picture's size. Until then the label line
    shows alone.
- **Animations:** an animated GIF or WebP shows its first frame, still (Q7). `RET` in
  image-mode plays it once.
- **How many:** at most 6 images per tool call, then a line "… N more images". `RET` on that
  line shows them all.
- **Unfolding:** a tool call that brought an image is unfolded. (Since ADR 0200's "A folded
  turn's pictures", a finished turn folded to one line shows its calls' pictures under that line,
  six of them, then `… N more images`.)
- **Opening one larger:** `RET` or a click on the label or the thumbnail opens the kept file in
  image-mode beside the session, as the transcript opens any file it names.
- **On and off:** one command turns the thumbnails off and on. The labels stay either way.
- **Markdown images** in the model's text still show as written, and nothing is fetched
  ([ADR 0165](0165-native-claude-sessions-the-route.md)).
- **Left out (Q8):** the credit for images a shell command wrote, found by scanning the command
  for paths, which would read files the model names. Also left out: first frames of videos,
  which need ffmpeg.

### Agents

- **An image or PDF buffer's `text`** is one description line, such as
  `image/png 1920×1080, fit to window, 62%` or `PDF, page 3 of 12, fit page`.
- **`look` and `state`** give the same fields: mode, format, size, scale or fit, page and page
  count.
- **No pixels and no PDF text go over the channel.** An agent can read the file itself.
- **In a transcript,** agents see the label line.
- **Secret paths:** a view buffer whose path is secret is withheld as any buffer is
  ([ADR 0044](0044-control-socket-trust-and-secret-buffers.md)).
- **No new tool.** Opening an image with `open` is opening a file, and decoding runs nothing.

### Platforms

- **macOS:** everything above.
- **Linux and Windows:**
  - Images and SVG work through the same helper and the same Rust decoders.
  - The helper is not sandboxed at first. It still runs out of process, with its memory and
    time limits. Linux's (landlock and seccomp) and Windows' (a job object and an AppContainer)
    sandboxes are later steps.
  - HEIC and TIFF do not open.
  - PDF shows the message above.

### Steps

Each step is one PR with its tests. A step that changes what shows is checked in the app;
window runs are asked for first.

1. **This ADR.**
2. **Marks.** Add `resvg` (asking first). Sprite keys in the atlas; *Spaces*' marks and spinner,
   and the fold placeholder.
   - Tests: a mark is rasterized once per size; snapshots of rows; the text agents see is
     unchanged.
   - In the app: *Spaces* in a light and a dark theme, at 1x and 2x, through the spinner's
     frames.
3. **The helper and the protocol, no UI.** The new crates and dependencies, and the
   `layers.txt` edit. The PDFKit font check under the sandbox.
   - Tests: a proptest and a fuzz target of the protocol.
   - Tests with crafted files: a tiny file that claims 100000 × 100000 px, a zlib bomb, a GIF of
     10000 frames.
   - Tests of the helper's life: a stand-in that hangs is killed; the sandbox refuses opening a
     file and connecting.
   - `just deny` and `just audit`.
4. **image-mode.** The view kind, fitting, the keys, the modeline, the budgets, and agents'
   description.
   - e2e: open a fixture over the control socket and read the screenshot.
5. **PDF on macOS.** Pages, fit and zoom, the page keys, history, registers, the outline,
   midnight and themed modes, drawing ahead, and the saved page.
6. **PDF search.** `C-s`, `C-r` and `M-s o`.
7. **The BlockMap, whole-row blocks.**
   - Tests: a proptest of y ↔ row with blocks over folds and wrap; motion skips blocks.
   - The benchmarks are protected files; changing them is asked first.
8. **Transcript images.**
   - e2e: a fixture transcript with image blocks.
9. **Linux and Windows.** The helper's sandboxes.

### Measurements (Q1)

Taken on an Apple Silicon Mac, December 2026, with a scratch crate outside the repo, in
release builds. The figures are medians of 20 runs after 3 warmups.

- **Starting the helper:** spawn to ready takes 1.1–2.5 ms, with or without `pure-computation`.
  The sandbox adds no measurable time. The first run of a newly installed binary takes about
  140 ms once, while macOS checks it.
- **Per picture (ms):**

| Size | RGBA | Decode PNG | Decode JPEG | Pipe, extra | Shared mapping, extra |
|---|---|---|---|---|---|
| 1920 × 1080 | 7.9 MiB | 3.1 | 5.6 | ~0.7 | ~0.1 (~0.2 with one copy) |
| 3840 × 2160 | 31.6 MiB | 12.5–13.4 | 22–23 | ~2.6 | ~0.3 (~0.8 with one copy) |
| 2480 × 3508 (A4 at 2x) | 33.2 MiB | 13–18 | 23–34 | ~2.5 | ~0.3 (~0.8–1.0 with one copy) |

- **What was measured:**
  - The decodes used `image` 0.25 (`png`, `zune-jpeg`), with screenshot-like pictures
    converted to RGBA. A decode takes the same time in the helper; the extra columns are what
    the helper adds.
  - A copy of the same pixels within one process takes 0.12–0.55 ms.
- **The result:** over a shared mapping the helper adds under 1 ms per picture, 3–7% over the
  decode. Over a pipe it would add 10–25%.

## Step 2, as built

- **usvg and tiny-skia, not resvg (oso-2's choice, 2026-12-06).** `resvg` turns on
  `tiny-skia`'s `png-format`, which would link a PNG decoder into oso, and this ADR keeps every
  decoder in the helper. So `usvg` 0.50 parses the marks and `tiny-skia` 0.12 fills them, both
  with their default features off (`tiny-skia` keeps `std` and `simd`). oso draws the paths
  itself, in `oso-render`'s `sprite` module, a new bottom line of its `layers.txt` section.
  - On Linux, `winit`'s `sctk-adwaita` still brings `tiny-skia` 0.11 for its window frames, so
    the tree has two versions there.
- **Lucide's icons (the author's choice, 2026-12-06, after screenshots of oso's own).** The
  marks are Lucide's icons as released, vendored in `oso-render` with their licence (ISC, and
  MIT for those from Feather) and listed in its `third-party.md` with the version and which
  icon draws which mark. After the first Lucide screenshots the author asked for larger,
  bolder marks: a mark fills its cell's square past the blank border of Lucide's grid, and a
  stroke is at least 1.5 device pixels wide, so its ink matches the font's marks at an 8-pixel
  cell; larger cells draw Lucide's own stroke.
- **A state mark spills into a plain space after it** (the author's choice, 2026-12-06). Its
  square is then up to the row's height and 1.6 cells, centred over its cell and the space,
  so a fifth of a cell stays clear at each side and it never meets the next character. It
  spills only where that space shows, has the background of the mark's cell, and holds no
  cursor box; elsewhere, as before a character, at a row's end or in a blink's one-cell box,
  it keeps its own cell. The state marks, the title's counts and the spinner spill; a fold's
  chevrons and placeholder keep their cell. The mark still takes its own cell: the text,
  copying and agents see what they saw.
  The author chose the icons for the states (2026-12-06): `git-pull-request-arrow` for ready
  for review, `bell` for done (its turn ended, not yet seen), `coffee` for idle (seen,
  waiting) and `circle-stop` for stopped (after `power-off` read as a blob at 8 px); `third-party.md` maps the rest.
- **A subset of SVG.** The marks use paths with plain colour fills and strokes. A tree with a
  clip path, a mask, a filter, group opacity, a gradient or pattern, an image or text is not
  drawn, and the mark draws its character. A test holds every embedded SVG to the subset.
- **Size and place.** A mark is the largest square its cells hold, at most the row's height,
  centred in its cells and down the row, from the cell size the text system reports, which is
  in device pixels. The atlas keeps a mark by its kind and its cells, as it keeps a glyph, and
  clears it with the glyphs when the scale or the font changes.
- **How a mark is found.** The view says which marks it draws as images (`TextView::sprites`).
  Every buffer draws a fold placeholder's `▼` as one. `*Spaces*` names the bytes of the marks it
  placed: in each row's head and at its right edge, the title's counts and the roll-ups, all
  text the list writes itself (the author's choice, 2026-12-06, after the first screenshots).
  The same character in a name or a reason stays a character, so a name cannot pass for a
  mark. The shaping cache reads the mark as a piece of its own, shapes its character as
  before, then puts the mark in place of its glyphs, in the cluster's face; a change of the
  view's marks shapes its rows again.
- **The spinner** is Lucide's `loader-circle`, an arc, turned 36° a frame. Each Braille frame draws as its own
  turn, so the spinner keeps its clock and adds no wakeup.
- **`[ui] marks`** takes `"images"` (the default) or `"text"`, and applies at the next frame.
- **The session switches and the modelines** (the author's choice, 2026-12-07). The same icons
  draw the state marks of `C-c a l` and the other session switches' rows, and the modelines'
  `⚠ N` and `● N`, in the faces ADR 0131, as amended, gives each state. These rows are spans,
  not a buffer, so their pane names its marks: `PaneContent::MarkedLines` holds the rows and,
  for each mark, its row and the index of the span it begins (`MarkedLines::marks`). The float
  names a row's mark span where the row shows it and the mark is a state's; a modeline names
  its two counts' spans, which hold blanks while their marks blink off. Any other character,
  such as a `⚠` in a session's name, stays text, and the text is the characters, as before.
  - A mark spills into a plain space after it as in `*Spaces*`. In rows that are no buffer's
    both cells show the pane's background unless a span's face fills its cells, as a review's
    bands do (ADR 0201), so a mark keeps its cell only before a space filled in another face.
  - A working session's row keeps a still `▶` there, drawn as `play`: it does not spin
    (ADR 0136). `[ui] marks = "text"` draws these marks as characters too.
  - The shaping cache compares a row's marks as it does its text, so a change of the marks
    alone shapes the row again.

## Step 3, as built

Step 3 is three PRs: 3a the platform pieces and the protocol, 3b the helper and its decoders,
3c oso's side. This section grows with each.

- **No decoding without the sandbox, on any system (oso-2's choice, 2026-12-06).** This
  replaces "Platforms": the helper decodes nothing where it cannot shut itself in. Until
  step 9 brings Linux's and Windows' sandboxes, image-mode says "images not yet on Linux" or
  "on Windows" there, and transcripts show their labels only.
- **The channel is a control stream's pair (oso-2's choice, 2026-12-06).** `ControlStream`
  already has the pair `oso-restart` shares with the instance it starts (ADR 0133), the end a
  child inherits as its descriptor 3, the same-user check, and descriptors passed with
  `SCM_RIGHTS`. The helper inherits one end at descriptor 3 and nothing else, and takes it
  with `ControlStream::inherited` before it enters the sandbox. The mapping's descriptor goes
  with the first message, and each file's with its request. No module moves, and local
  sockets stay in `oso_platform::control`.
- **3a:**
  - **Shared memory whose size cannot change, not a file (oso-2's choice, 2026-12-06).** This
    replaces the unlinked file of "Pixels go over a shared mapping". The helper holds a
    writable descriptor to the mapping. With a regular file, a compromised helper could
    truncate it, and oso's next read of a page past the new end would end oso with `SIGBUS`.
    No check before a read closes that race. So `oso_platform::shared_map` makes:
    - on macOS, a POSIX shared memory object under a random name, `0600`, unlinked at once and
      sized once; macOS refuses every later resize;
    - on Linux, a `memfd` sealed against growing and shrinking (`F_SEAL_SHRINK`,
      `F_SEAL_GROW`, `F_SEAL_SEAL`);
    - elsewhere, nothing: creating one fails.

    A test has the descriptor try to shrink and grow the memory, sees each refused, and then
    copies all of it out.
  - **Each side has its own type.** `SharedMap` is oso's: it maps the memory read-only and only
    copies bytes out, through raw pointers, so no Rust reference is made to memory the helper
    may change. `SharedMapWriter` is the helper's: it lends the mapping as a `&mut [u8]`, which
    is sound because only the helper writes.
  - `oso_platform::sandbox`: `enter` calls `sandbox_init` with the named profile
    `pure-computation` on macOS, and fails elsewhere. A test enters it in a child of its own and
    checks that reading a file, making one, connecting to the loopback address and spawning a
    process all fail, and that a descriptor opened before still works.
  - The crate `oso-view`: `limits`, `message` (length-prefixed, little-endian, at most 64
    bytes; a pixels reply that would not fit the mapping does not decode) and `channel` (a
    request brings exactly one descriptor, a reply none). Its fuzz target is a long proptest
    run, `#[ignore]`d, with no recipe of its own.

- **3b:**
  - The executable `oso-view-helper`, the only crate with image decoders:
    - `image` 0.25 (PNG, JPEG through zune-jpeg, GIF, WebP and BMP; no rayon and no other
      format);
    - `resvg` 0.50 with no default features: SVG with no text, no system fonts and no raster
      images, and an image resolver that resolves nothing, so an SVG reads no file and no
      other format;
    - ImageIO for HEIC, HEIF and TIFF on macOS.
  - **ImageIO's bindings are `oso_platform::image_io` (oso-2's choice, 2026-12-06).** Only
    `oso-platform` may use OS bindings (ADR 0039), so they sit there, behind the feature
    `view-decoders`, which only `oso-view-helper` turns on. `cargo tree -p oso -e features`,
    with no feature, `browser` or `dev`, shows no `view-decoders`. `cargo tree -p oso`, with
    each of them, shows none of `image`, `png`, `zune-jpeg`, `gif`, `image-webp`, `resvg` or
    `objc2-image-io`.
  - **A build of the whole workspace does not build the helper (after #856, 2026-12-06).** As
    built in 3b, `cargo build --workspace`, which `just install` without the browser and
    `just release` run, built the helper too, and Cargo's unification turned `view-decoders`
    and tiny-skia's `png-format` on for oso in that build. Now, as for the browser's helper
    (ADR 0206), every dependency of `oso-view-helper` is optional under its own feature
    `helper`, which its binary and its process tests require. `just release-safety` checks that
    the release build makes no helper and turns neither feature on, and that a build with
    `helper` does both.
  - The helper's life:
    - exit 2 if its descriptor 3 is not a socket of its user;
    - exit 3 if it cannot enter the sandbox, which is every system but macOS for now;
    - exit 4 if its first message is not a mapping it can open;
    - otherwise it answers one request at a time until oso closes the channel.
  - A file's format comes from its bytes, its size from its header before any pixel is
    decoded, and a frame is drawn at the size that fits. Every check is in the helper, and
    oso checks each reply again.
  - **The PDF font check failed (2026-12-06).** A scratch Swift program outside the repository
    drew page 1 of a PDF whose text is in a font the PDF does not embed. It drew at 2x into a
    600 × 200 gray bitmap and counted pixels darker than 128. Each run was a fresh process,
    and the sandboxed one read the file before `sandbox_init`.

    | Font, not embedded | No sandbox | `pure-computation` | Drawn once before entering, then after | Another font drawn before entering |
    |---|---|---|---|---|
    | Helvetica (Type 1, base 14) | 5107 | 0 | 5107 | 0 |
    | HeiseiMin-W3 (CID, Adobe-Japan1) | 6252 | 0 | 6252 | 0 |

    Under `pure-computation`, CoreGraphics draws no text in a font it must load from the
    system. Drawing before the sandbox keeps only the fonts drawn, so no warm-up can serve a
    PDF's fonts, which are not known beforehand. Images are not affected: no SVG text is drawn
    yet. **PDFs get a helper of their own (the author's choice, 2026-12-06).** Step 5 draws PDF pages
    in a second helper process, under a custom SBPL profile: `pure-computation`'s rules, plus
    read-only access to the system's font directories, plus whatever font-server lookup
    CoreText needs, found by trial with the same ink check. The image helper keeps
    `pure-computation`, so a PDF never shares a process with image decoding. The profile and its
    measurements go to the coordinator before use, in step 5. Rejected: a profile for PDF
    requests in the one helper, which would widen it for images too, and drawing only embedded
    fonts, which leaves text blank where every reader shows it.
- **3c-1, the client:**
  - `oso_view::client` is oso's side (oso-2's choice, 2026-12-06). It is in `oso-view`, beside
    the protocol, so it is tested without the app. A `Viewer` owns one thread, `oso-view`, which
    starts the helper at the first request and sends one request at a time with its file. A
    new request for a slot replaces one still waiting there, and the replaced file is closed at
    once. The thread copies a reply's pixels out of the mapping before the next request.
  - A second thread for each helper, `oso-view-replies`, reads its replies. So the wait for one
    is cut into 50 ms slices, and no read is ever cut off halfway through a message.
  - **Kills.** In each slice the client looks at the request's time, 5 s, and at the helper's
    memory, 1.5 GiB, through `Child::footprint`: on macOS `proc_pid_rusage`'s physical
    footprint, and on Linux the resident pages of `/proc/<pid>/statm`. Past either, the helper
    is killed and reaped. The next request starts another. **The memory is read each 50 ms, so a
    spike shorter than one slice can pass unseen** (oso-2, 2026-12-06). The helper's own 1 GiB
    `image::Limits` and the 5 s still bound it.
  - **Restarts.** A helper that ends with exit 3 has no sandbox, so none is started again for
    the viewer's life. Three that end before they are ready, in a row, leave the viewer
    unavailable for 60 s. A helper that dies after it was ready is started again for the next
    request.
  - **Replies are checked again.** A reply must name its request, be of the kind the request
    allows, and claim no more pixels than were asked. Otherwise the helper is killed, and the
    request failed.
  - **Off macOS nothing is shipped or started** (oso-2's choice, 2026-12-06). oso says images
    are not yet on that system without starting a helper. The client itself is Unix-only, as
    the channel is.
  - Nothing in oso uses the client yet. Step 4's image-mode starts a `Viewer` when first needed,
    with the helper beside oso's own program.
  - **For step 4 (oso-2, 2026-12-06):**
    - oso calls `Viewer::start` with no arguments and `Bounds::default()`, and a test pins
      that down. The arguments and other bounds are there only for the client's own tests.
    - `Hello` carries a protocol version, which the helper checks before it answers `Ready`.
      Then an older oso that meets a newer helper after an install fails plainly, not
      through early deaths (3c-2).
- **3c-2, packaging and the guard test:**
  - Every `oso.app` holds the helper as `Contents/MacOS/oso-view-helper`, beside oso, where
    step 4 looks for it. `just install`, `just dist` and `just dev-bundle` build it with
    `-p oso-view-helper --features oso-view-helper/helper` in a cargo invocation of its own,
    so its decoders' features never unify into oso. On Linux nothing is installed.
  - It is signed on its own, before the bundle that seals it: identifier
    `io.github.wakamenod.oso.view-helper`, the hardened runtime, and no entitlements whatever
    the bundle's kind, as `sandbox_init` needs none. `app-bundle.sh check` and
    `browser-bundle.sh check` fail on a bundle without it, with another Mach-O, or with the
    helper signed otherwise. `packaging/macos/app-bundle-test.sh` checks both scripts on
    stand-in programs signed ad hoc, in `just script-tests`.
  - Missed here, fixed 2026-12-11: oso's own updater (`oso-browser`'s `update/sign.rs`) did
    not know the helper, so B7b's CEF install refused any copy that held it, and ADR 0212's
    dist check every dist. It now signs the helper in B7b as `sign-view-helper` does and
    checks it as `check-view-helper` does, and a dist's helper by the team, its identifier
    and notarization.
  - An install replaces the helper while an older oso may run. That oso starts the new helper
    at its next picture. If the protocol changed between the two builds, its requests fail
    until oso is started again. A protocol version in `Hello` is on step 4's list above.
  - The guard test, `crates/oso/tests/no_decoders.rs`: `cargo tree -p oso` with no feature,
    `browser`, `dev`, and both, holds none of `image`, `png`, `zune-jpeg`, `gif`,
    `image-webp`, `resvg` and `objc2-image-io`, no `view-decoders` on oso-platform, and no
    `png-format` on tiny-skia 0.12, while the helper's own tree holds them all. A build of the
    whole workspace is `just release-safety`'s to check.

## Step 4, as built

Step 4 is four PRs, in order: 4a the view, 4b the keys, 4c animation and 4d the budgets.

- **4a, the view:**
  - `Mode::Image(ImageFormat)` in oso-core, named `Image[png]` and so on with Emacs's
    `image-type`. A name gives it by extension, ignoring case; `heic`, `heif`, `tif` and `tiff`
    only on macOS. A name that gives Fundamental gives it when the file's first bytes say PNG,
    JPEG, GIF or WebP, read with the shebang once the text is all in, and only for a file
    judged ordinary. A file that may hold secrets keeps Fundamental, as its mode shows no hint
    of its bytes.
  - The buffer's text stays the file's bytes. `ReadOnly::Image` (`"image"`) keeps it from edits,
    an SVG's text among them, and a save says "Cannot save a picture shown as one". Its window
    has no line numbers. No major-mode keys yet: they are 4b's.
  - The host's `app/images` keeps a view for each (window, buffer) pair. It probes the file,
    then asks for the picture fitted to the window's text area in device pixels, scaled down
    only, and asks again once a new size has held for 1 s. A load of the buffer, a revert
    among them, starts its views again. A view not drawn in a frame lets go of its pixels, and
    one whose window or buffer is gone is dropped.
  - A thread, `oso-view-open`, finds the helper beside oso's executable where links lead, and
    starts the viewer with no arguments and `Bounds::default()`, which a test pins down. It
    opens each file as oso opens any file, with `file_meta::open_for_reading`, off the UI
    thread. Off macOS no helper starts, and a view says "Images are not yet shown on Linux."
    Windows builds no client of the helper (`oso_view::client` is Unix's), so `app/images`
    there only says "Images are not yet shown on this system."
  - The client premultiplies a reply's pixels on its own thread and hands them over as
    `Arc<[u8]>`, so the UI thread neither converts nor copies a picture. The renderer's
    `ImageView` takes a `Placement`: `Width` for a page's snapshot, as before, and `Pixels`,
    one of the picture's pixels to one of the screen's, cut at the pane's edges.
  - A view that has no picture says why in one line: decoding, too large with its size, the
    file too large, a format not read here, too much memory, too long, a damaged file, no
    helper beside oso, no sandbox, the helper failing again and again, or "Restart oso: its
    image helper is from another build." That last one comes from `Hello`'s protocol version:
    the helper exits 5 on another version, and the client never starts it again.
  - Agents: `state` gives an image buffer `kind` `"image"`, its `mode`, and an `image` object
    with its format, size, frames and the size it is shown at, unless it may hold secrets or
    is withheld. `text` refuses it in one line that says it shows a picture and that `state`
    describes it.
  - `just run`, `run-dev`, `dev`, `run-release`, `e2e` and `e2e-remote` build the helper beside
    oso, in a cargo invocation of its own. `just dev`'s rebuilds are oso's alone.
  - Opening a picture runs nothing of the file's: only the sandboxed helper reads its bytes.
  - e2e: a 64 × 48 BMP made by the flow opens read-only and, on macOS, is drawn at its own
    size.
- **4b, the keys,** is two PRs: 4b-1 the view's keys, and 4b-2 `n`, `p` and `C-c C-c`.
- **4b-1, the view's keys:**
  - image-mode has its own keymap, Emacs's `image-mode-map` as `emacs -Q` 32 has it, with the
    global motion and scrolling keys it remaps: `i +`, `i -`, `s w`, `s h`, `s i`, `s b`,
    `s o`, `s 0`, `s s`, `s p`, `i r`, `s r`, `i h`, `i v`; `SPC`, `DEL`, `C-v`, `M-v`,
    `<next>`, `<prior>`, `C-n`, `C-p`, `C-f`, `C-b`, `C-a`, `C-e`, `M-<`, `M->`, `<`, `>`
    and the arrows, `<home>` and `<end>`; `w`, `g` and `q`. `S-SPC` is not bound: oso reads a
    shifted space as a space (ADR 0033), and `DEL` scrolls back.
  - Each command asks the host through the editor, with an `ImageRequest`: a change to the
    selected window's view of its picture. They are `Look`, as scrolling is, but `w`, which
    writes the clipboard, is `Person`. `g` and `q` are `revert-buffer` and `quit-window`.
  - What each does is Emacs's code in `image-mode.el` and `image.el`, the same in 31 and 32:
    `i +` and `i -` multiply the size shown by 1 ± N/10, N 2 unless given, and keep that
    scale; `s s` and `s p` give a scale of the picture's own size; `s w` fits the window both
    ways, larger or smaller; `s i` and `s h` fit its width or its height and scroll the other
    way; `s b` fits down only, as a picture first shows. `i r` turns a quarter clockwise, back
    with a prefix argument; `i h` flips; `i v` turns half and flips. The turn is drawn before
    the flip, as `image.el` says. `s 0` makes it as it first showed; `s o` shows its own size
    and keeps its turn, as Emacs's code does. Scrolls go by a line or a column of text, or a
    window less two lines, and stop at the picture's edges; the picture stays at the window's
    top left.
  - `C-<wheel>` zooms a step a turn, in for up and out for down; the wheel alone scrolls a
    picture.
  - Choices that differ from Emacs:
    - `s r` takes only quarter turns, and says "Only quarter turns are shown here" otherwise.
    - A flip stays through `s` keys other than `s 0`: Emacs loses it there only as a side
      effect of making the image again.
    - A picture's larger side shows at most 32768 pixels; a zoom past that says it is as large
      as it can be.
  - It is decoded at the size it shows, but never past its own size nor 8192 pixels a side; the
    GPU scales it up from there, so a zoom in decodes nothing. A key's change asks at once; a
    window's new size still waits 1 s.
  - The renderer's `Placement::Pixels` is now `Placement::Shown(Shown)`: the size it shows at,
    its scroll, its quarter turns and its flip. Each corner of the picture's quad names its own
    point of the picture, so one quad draws any turn and flip.
  - Agents: `state`'s `image.shown` gives the size shown, `rotation` in degrees, `flipped` and
    `scroll`. The dev socket's `get-state` gives the same.
  - e2e: a 64 × 32 BMP, red left and blue right, made by the flow, is turned by `i r` (red on
    top), flipped by `s 0 i h` (blue on the left) and zoomed by `i +` (77 × 38).
- **4b-2, `n`, `p` and `C-c C-c`:**
  - `n` and `p` visit the picture N after or before the buffer's own in its directory, N 1
    unless given, in place of its buffer, which is killed, as Emacs's `find-alternate-file`
    does. They are `Person`, as `C-x C-f` is.
  - The order differs from the Decision's "by name": it is the one Emacs's code follows, an
    open dired listing's of that directory, as its rows show it, `s` and `C-u s` among them.
    With none open, the order a new listing would show, dired's default. Of several listings,
    the one opened first. The directory is read, and the picture chosen, on a short-lived
    thread, oso-image-files; a listing's rows are shared with it, not copied.
  - The pictures are the entries whose name gives image-mode, and the buffer's own file. A
    directory is never one. The walk stops at either end with Emacs's words: "No next file in
    this directory", "No prev file in this directory".
  - `C-c C-c` shows the picture's file as text in Fundamental mode, and a buffer so shown has a
    keymap of `C-c C-c` alone, above its mode's, which shows the picture again, as Emacs's
    `image-minor-mode-map` without its hex view. A per-buffer mark, `picture_as_text`, holds the
    picture's format; any mode set since forgets it, as `image-minor-mode` goes on a change of
    major mode. Emacs's words are said: "Type C-c C-c to view the image as an image", and back,
    for an SVG only, "… as text".
  - A PNG's text is read-only as binary; an SVG's may be edited and saved, as in Emacs.
  - Choices that differ from Emacs:
    - Emacs opens a dired listing of the directory when none is open, and moves the point of
      each one open. oso opens none and moves none.
    - Emacs steps N lines of the listing at a time and stops at the first picture on such a
      line, so `2 n` may skip pictures or stop early. oso visits the Nth picture, as the
      docstring says.
    - `C-c C-c` back refuses while the text is changed: "Save the picture's text first: it is
      shown from its file". The helper reads the file, not the buffer.
    - The text view is Fundamental mode, and an SVG's XML mode since
      [ADR 0362](0362-xml.md). Its
      modeline does not add Emacs's ` Image[svg]` minor-mode lighter.
    - A restart's handoff keeps the buffer's mode but not the mark, so a restored text view has
      no `C-c C-c`; `g` gives image-mode again from the file's name.
  - e2e: three 8 × 8 BMPs and a text file made by the flow: `n` twice visits b.bmp then c.bmp,
    the buffers before killed, `n` again says there is none, `p` goes back; `C-c C-c` shows
    b.bmp's text, read-only as binary, and again the picture.
- **Left to do next:** Emacs 32 turns a picture as its EXIF orientation says when it opens
  (`exif-orientation`, a rotation only). oso does not read EXIF yet. (Done in 4b-3, below.)
- **4b-3, EXIF orientation:**
  - A JPEG first shows as its EXIF orientation says, as Emacs 32's image-mode shows it: its
    `image-toggle-display-image` gives a JPEG the rotation `exif-orientation` reads when none is
    set. `emacs -Q --batch` on made APP1 segments gives 0 for codes 1 and 2, 180 for 3 and 4,
    90 for 5 and 6, and 270 for 7 and 8.
  - The view helper reads the tag, in its sandbox, from a JPEG only, as Emacs reads only a
    JPEG's: the `image` crate's `ImageDecoder::orientation`. None, or one it cannot read, is 1,
    as Emacs ignores an `exif-error`. HEIC and TIFF come from ImageIO turned already, and say 1.
  - The protocol is version 2: `Reply::Info` and the client's `Answer::Info` carry
    `orientation`, the EXIF code 1 to 8; any other byte is refused. The pixels are still
    decoded as stored, and oso turns them on the GPU as `i r` does.
  - The view starts from the orientation's quarter turns and flip. Keys act on top of them; `s 0`
    goes back to them, and `s r 0` to their turn, as Emacs takes a rotation of 0 to mean the
    file's own. `state`'s `image` gives `orientation`, and `shown.rotation` the whole turn.
  - A choice that differs from Emacs, the author's: a mirrored orientation, 2, 4, 5 or 7, is
    also flipped, as the EXIF spec asks; Emacs turns it only, so it shows mirrored. With oso's
    turn then flip: 1 none, 2 flipped, 3 180, 4 180 flipped, 5 90 flipped, 6 90, 7 270 flipped,
    8 270.
  - e2e: a 32 × 16 JPEG, red left and blue right, held as the bytes `image`'s encoder makes of
    it (the helper's tests check that), with orientation 6 put in by the flow: it shows turned,
    16 × 32 with red on top; `i r` then `s 0`, and `i r` then `s r 0`, go back to 90.
- **4c, animation:**
  - Keys, as Emacs 32's `image-mode-map` has them: `RET` (`image-toggle-animation`), `f`, `b`
    and `F` (`image-next-frame`, `image-previous-frame`, `image-goto-frame`), and `a +`, `a -`,
    `a r`, `a 0` (`image-increase-speed`, `image-decrease-speed`, `image-reverse-speed`,
    `image-reset-speed`). They are `Look`, as the view keys are. On a picture of one frame they
    say "No image animation.", as Emacs does. `ImageChange` gains `Animate`, `Frame(i64)`,
    `FrameNumber(i64)` and `Speed(ImageSpeed)`.
  - As in Emacs, an animation opens still on its first frame. `RET` plays it once through
    (`image-animate-loop` is nil) from the frame shown, or from the first if the last shows,
    0.2 s after the key, and stops on the last frame, or the first backwards; `RET` again stops
    it. `f` and `b` take a count and stop at the ends; `F` takes the number as a prefix argument,
    or reads it in a prompt, "Show frame number: ".
  - The animation is the buffer's, as Emacs keeps the frame on the image the buffer shows: every
    window that shows the buffer shows the same frame, each decoded at its own size. Its
    modeline says the frame after the mode, `Image[gif] [2/12]`, as Emacs's
    `mode-line-process` does. An animation no window shows stops.
  - Each frame shows for its delay over the speed's size, at least 10 ms, counted from when it
    was asked for, or 10 ms after it showed if that is later, as Emacs takes the time a frame
    took to load off its delay. How late the event loop takes each due frame adds up, the sum
    cut by a tenth each frame; past 2 s it stops with Emacs's "Stopping animation; animation
    possibly too big".
  - A speed key says the speed as Emacs prints it ("Image speed is now 2", `0.5`, `-1`, and
    `1.0` once halved), and starts a playing animation again from the frame shown.
  - A choice that differs from Emacs: a frame whose delay is 0 shows for 100 ms. The `image`
    crate gives 0 both for a GIF frame with no delay and for one that says 0; Emacs shows the
    first for 100 ms and the second for 10 ms.
  - The view helper keeps the last animation it decoded between requests: its bytes, its
    decoder after the frame it gave last, and that frame at its own size. A request for the
    next frame decodes that frame only; the same frame again, as a second window asks for it,
    decodes nothing; an earlier one, as backwards play asks, starts the decoder again from the
    first frame. It is used only for the same file, known by its device, inode, length and
    modification time, and holds no more than one request may: the file within its limit, one
    frame of a picture whose frames were counted within the animation limits. It lives in the
    helper's process, so a helper killed or started again starts with none. The protocol does
    not change. The module is `animation`, in `layers.txt` between `decode` and the decoders.
  - A request for any other file, a probe too, lets go of the kept animation first, so the
    helper never holds it and another file at once. The cost: two animations playing at once,
    in two windows, take turns and start each other's decoder again, so each frame decodes
    every frame before it, as before 4c.
  - `state`'s `image` gives `frame`, from 1, `playing` and `speed`.
  - e2e: an 8 × 8 GIF of three frames, red, green and blue, held as the bytes `image`'s encoder
    makes of it (the helper's tests check that): it opens on frame 1, red, with `[1/3]` in the
    modeline; `f` shows green, `F 3 RET` blue, `b` frame 2, `RET` plays to frame 3 and stops,
    and `a +` says "Image speed is now 2".
  - **Left to do next:** `image-animate-loop` (play forever), which Emacs sets only from its
    menu; a key or a setting may come later. Decoding every frame once into oso, so that
    backwards play and two animations at once cost no more than one played forwards, is 4d's
    budget question. (Done in 4d-1, below.)
- **4d, the budgets,** is two PRs: 4d-1 oso's decoded pixels, and 4d-2 the renderer's kept
  textures.
- **4d-1, decoded pixels:**
  - Already built before 4d, as the Decision's Limits set them: the header's 16384 px and
    100 megapixels, the 256 MiB file, the helper's 1 GiB of allocations and the kill past
    1.5 GiB, 5 s a request, 64 MiB a reply, and an animation past 1000 frames or 512 MiB shown
    still. Each says why in the view's line.
  - oso keeps decoded pixels (`app/images/cache.rs`), keyed by the buffer, its revision, the box
    a decode was asked to fit and the frame, since the helper's answer is the same for them.
    One budget of 256 MiB counts every entry, those windows show now among them: a view's
    picture and its entry share one `Arc`. Past it, entries no window drew in the last frame
    leave first, least recently used first, then drawn ones; pixels past the budget alone are
    not kept. A buffer gone, or loaded again, lets go of its entries.
  - A view whose next request the cache can answer takes the pixels from it and asks the helper
    nothing: a window shown again, a second window at the same size, and an animation played
    again decode nothing.
  - When `RET` plays an animation whose frames, at the size a seen window shows them, come to at
    most 128 MiB (half the cache), each frame the cache lacks is asked for first to last, one at
    a time, into the cache (`app/images/prefetch.rs`). One animation is decoded ahead at a time,
    the others waiting their turn, so the helper's kept animation only goes forwards; backwards
    play and two animations at once then read the cache. An answer with no pixels, or its buffer
    gone or loaded again, stops it. Past 128 MiB an animation plays as in 4c.
  - The pictures windows draw in one frame come to at most 256 MiB, counted in window order. A
    window whose picture would pass it shows "Too many pictures are shown at once: this one waits
    for room." until room frees. Browser snapshots keep ADR 0206's bounds; transcript images
    join this budget in step 8.
  - An animation stops when every seen window of its buffer has stopped, as after a frame that
    timed out, rather than wait for a frame that will not come.
  - Each put into the cache gives the pixels a version from one counter, and a view that shows
    them gives that version to the renderer: the same pixels shown again keep it, so 4d-2's kept
    textures are used again, and a picture's id never comes back with other pixels at a version
    the renderer has seen.
  - `state`'s `image` gains `cached`, how many of the buffer's pictures oso keeps decoded.
  - Choices that differ from Emacs: Emacs's image cache lets an image go 300 s after it was
    last shown (`image-cache-eviction-delay`); oso's keeps by bytes, with no timer. Emacs refuses
    an image past 10 times the frame (`max-image-size` 10.0); oso's fixed header limits stand in
    for it.
  - e2e: the GIF flow checks that its three frames are kept after the first play, then plays
    them again with `b RET`.
- **4d-2, kept textures:**
  - oso-render keeps a texture by its picture's id and version, not one per id, so the frames of
    an animation played again in one window are each a texture of their own.
  - After each frame, every texture drawn stays. Of the others, only those whose picture set
    `PaneImage::keep` stay, the most recently drawn first, while they come to at most 64 MiB
    and 256 textures (four times `MAX_IMAGES`). The count bounds the linear search for a
    picture's texture when many are small. A texture is used again only for the same id and
    version, which 4d-1's versions make the same pixels.
  - image-mode's pictures set `keep`. Browser snapshots and icons, and every other picture,
    leave it off, so ADR 0206's rule holds as written: a site's pixels leave the GPU after the
    first frame that does not show them.
  - Tests: a unit test, with no GPU, of which textures stay: drawn ones, then the newest kept
    ones within the bytes and the count; and one of a picture not to be kept, which goes after
    the first frame that does not draw it.

## Step 5, as built

Step 5 is five PRs: 5a the helper's PDF role and the protocol, with no UI; 5b the mode, its
first view and its page keys; 5c scrolling, `R`, the history, registers and the saved page; 5d
the outline, `o`, and `M-g l`; 5e midnight and themed modes, and opening a PDF in the system's
viewer. Search stays step 6.

- **5a, the helper's PDF role:**
  - **Two roles, one executable (Q2).** `oso-view-helper` with no argument is the picture role,
    in `pure-computation`, as in step 3. With the one argument `pdf` it is the PDF role, in a
    profile of its own. Each role refuses the other's requests and formats as `Unknown`. Any
    other argument is another build's: the helper stops with exit 5, as for another protocol.
    oso starts one viewer per role, so at most two helpers run, each as "Decoding" says.
  - **The fonts profile.** The check "Decoding" asked for: inside `pure-computation`,
    CoreGraphics draws a PDF's text in a font it does not embed as nothing at all, 0 dark pixels
    where Helvetica draws 6316 and HeiseiMin-W3 4207. The PDF role's profile,
    `oso_platform::sandbox::FONTS_PROFILE`, reviewed by the author's coordinator, denies
    everything but reading `/System/Library/Fonts` and `/Library/Fonts`, the directory of ATS's
    resources itself, and the metadata of ApplicationServices' files, which CoreGraphics looks at
    to find a PDF's standard fonts. Under it both PDFs draw as without a sandbox. No path in the
    person's home is in it (the author's choice): fonts the person installed, or macOS downloads
    on demand, are not read, and the system's substitutes draw instead. Under it, opening another
    file, `/etc/hosts`, a process and a connection are all refused.
  - `oso_platform::sandbox::enter` takes a `Profile`: `PureComputation` or `Fonts`.
  - **What runs before the sandbox, and what never does (the author's coordinator's
    condition):**
    - Before `sandbox_init`, the PDF role warms CoreGraphics and PDFKit up on a blank PDF made in
      code, `oso_platform::pdf::warm_up`: it draws its page and reads its outline, labels and
      text. PDFKit fails inside a sandbox without it. No byte of a file oso passes is read before
      the sandbox is entered: files come only with requests, after the mapping, which comes after
      `sandbox_init` succeeded.
    - The PDF reaches the helper as a read-only descriptor oso opened, passed over the channel,
      never by path. `oso_platform::pdf::Document::open` refuses a descriptor that could write,
      and the helper answers `Failed`.
    - If `sandbox_init` fails, the helper exits with 3 before it reads any request, and decodes
      nothing.
  - **Reading a PDF:** `oso_platform::pdf` maps the file read-only and gives the same bytes to
    CoreGraphics, which draws the pages, and to PDFKit, which reads the outline and labels on the
    first ask. CoreFoundation unmaps them when the last of the system's references goes, so
    neither framework outlives them. A file cut short while it is mapped ends the helper at the
    next read past its end, which oso already answers as a helper that died. The PDF read for a
    request is kept for the next while the file's device, inode, length and time are the same,
    as an animation is (4c).
  - Only a file whose first KiB holds `%PDF-` is given to the system to read. A PDF needing a
    password is refused as `Locked`, one of more than 100000 pages as `TooManyPages`, and one
    longer than 1 GiB as `FileTooLarge`.
  - **Protocol version 3:** `Format::Pdf`; the requests `Page`, a page's size in points as it
    shows and its quarter turns, `Outline` and `Labels`; the replies `Page` and `Listed`, a list
    of `count` entries in `len` bytes at the start of the mapping. An outline entry is at most 64
    deep with a title of at most 512 bytes, at most 10000 entries; a label at most 64 bytes. The
    helper cuts titles and labels at a character's edge; oso copies the list out and reads it
    again, and a list past a limit is the helper's fault. A probe of a PDF gives its first page's
    size in points and its page count as its frames. `Decode` of a PDF draws page `frame` on
    white, at the size that fits the box asked, up or down (`limits::fit_page`), within the
    mapping.
  - `no_decoders` counts `objc2-pdf-kit` among the crates oso must not link.
  - Tests:
    - In the helper, in its sandboxes: a code-made PDF's probe, a turned page's size, its
      pixels drawn up to fit, a page past the last, the outline and the labels, and the same
      through the client; text in Helvetica, not embedded, draws, and the same test fails with
      the PDF role in `pure-computation`; a descriptor that could write gets `Failed`; the
      picture role refuses a PDF and the PDF requests; an argument it does not know stops it
      with exit 5; a helper started by `sandbox-exec` inside a sandbox that allows everything,
      whose own `sandbox_init` is then refused, stops with exit 3 and answers nothing, though a
      PDF was sent to it.
    - The sandbox from the inside, in a child for each profile: only the fonts profile reads a
      system font, and neither reads a file the child made before entering.
    - `oso_platform::pdf`: sizes, turns and crop boxes; pixels at any size and turned; the
      outline, with a UTF-16 title and an entry that goes to no page, and the labels; refused
      descriptors; the mapping goes when the document does.
    - Proptests of the messages and the lists, and the messages' fuzz run by hand.
- **5b-1, the mode and its first view:**
  - **Which files:** `Mode::Pdf`, named `PDFView` as pdf-tools' mode names itself, for `*.pdf` in
    any case on every system, and for a file whose name gives Fundamental and whose first bytes
    are `%PDF-`, read as a picture's are (4a): once the text is all in, and only for a file
    judged ordinary. `Buffer::is_viewed` says a buffer is an image's or a PDF's.
  - The buffer's text stays the file's bytes, read-only as `ReadOnly::Pdf` (`"pdf"`); a save
    says "Cannot save a PDF shown as pages". Its window has no line numbers. There is no
    `C-c C-c` (Q3), and the question before a large file stays (Q4).
  - **Its views (Q2):** in the images host, beside the pictures' views: one per window and
    buffer, sharing the cache, where a page is kept as its frame, the budget of what one frame
    shows, and the opener. The opener starts a second viewer, its helper started with `pdf`, at
    the first PDF's request, so at most two helpers run.
  - **The first view (Q5):** a view probes its file for the page count, then asks for page 1
    fitted up or down to the window's text area in device pixels, and draws it from the text
    area's top left. A window whose size changed asks again once it has kept its new size for a
    second, as a picture's does.
  - **The modeline** says `PDFView P1/12`. The page is the window's, not the buffer's, so the
    host notes it per window: `Editor::set_view_note` and `Editor::view_note`; a closed
    window's note goes when another is set.
  - **Lines in place of the page:** "Drawing the page…" while it is drawn; one line for each
    refusal, such as "The PDF needs a password: it is not shown."; and off macOS, "PDFs are
    shown on macOS only.", on Linux and Windows alike. The key that opens the file in the
    system's viewer comes with 5e.
  - **Agents:** `state` gives a PDF buffer `kind` `"pdf"`, its `mode`, and a `pdf` object with
    `pages`, the `page` shown from 1, `fit` (`"page"`), `cached` and `shown`, its size in pixels.
    `text` refuses it in one line that says it shows a PDF and that `state` gives its pages and
    the page shown, as a picture's does (4a), in place of the description line "Agents" planned.
  - No keys yet: 5b-2 brings pdf-view-mode's map.
  - Tests: the mode by name and by leading bytes, unjudged or named for another mode; the
    read-only reason; the window's modeline note; a view's probe, its first ask, its refit
    once settled, nothing asked for an empty text area, a page past the last brought back, and
    a refusal's line; each refusal's line speaks of a PDF; the PDF helper's launch argument.
    e2e: a two-page PDF the flow makes opens read-only in pdf-view-mode; on macOS its first
    page draws at the size `state` gives, twice as wide as high, no pixel of the second page
    shows, and the modeline says `PDFView P1/2`.
- **5b-2, the page keys, zoom, fits and drawing ahead:**
  - **Keys**, pdf-tools' names: `n`, `p`, `<next>`, `<prior>`, `C-x ]` and `C-x [`
    (`pdf-view-next-page-command`, `pdf-view-previous-page-command`, with a numeric argument);
    `M-<`, `M->` (`pdf-view-first-page`, `pdf-view-last-page`); `M-g g` and `M-g M-g`
    (`pdf-view-goto-page`, "Goto page: ", with its own history, or a numeric argument); `+`,
    `=`, `-` (`pdf-view-enlarge`, `pdf-view-shrink`, by `pdf-view-resize-factor`, 1.1); `0`
    (`pdf-view-scale-reset`); `W`, `H`, `P` (`pdf-view-fit-width-to-window`,
    `-height-`, `-page-`); `g` and `q` as image-mode's. `Q` is left out: oso has no command
    that kills the current buffer without asking which.
  - Past the last or the first page a key says "Last page" or "First page" and changes
    nothing; a page out of range says "No such page: 9", as pdf-tools does.
  - `0` goes back to the first view, fit page, not to pdf-tools' default fit-width (the
    author's coordinator's choice).
  - The keys ask the host through image-mode's queue, as `ImageChange::Pdf(PdfChange)`, not a
    queue of their own: `Editor` is at its size limit, and one queue keeps their order with
    image-mode's.
  - **Fits and zoom:** a view asks a page's size in points with `Ask::Page` before it draws
    any page but the first, whose size the probe gives. Fit page asks the page drawn within
    the text area, fit width within its width and `MAX_SIDE`, fit height within `MAX_SIDE` and
    its height. A zoom sets a scale in device pixels a point, the scale its fit gives times or
    over 1.1, not the picture still shown, which may be another fit's; a scale does not follow
    the window's size. Below 0.1 a point, or past
    `MAX_SIDE` or the mapping, the zoom says the page cannot be shown smaller or is as large
    as it can be drawn.
  - **Placement:** a page narrower than the text area is centred across it, from the top, as
    pdf-tools' `pdf-view-center-in-window` does; a wider or taller one shows its top left
    until 5c scrolls it. `oso_render::Shown` has an `inset`, the pixels from the pane's top
    left to the picture; a picture's is none.
  - **Drawing ahead:** once a view's page is drawn and no refit is due, it asks the next page,
    then the previous one, at its fit, one at a time on a second slot of its own, into the
    cache only; a page the cache holds is not asked, nor one the helper could not draw. `n`
    and `p` then show a page from the cache with no request.
  - **A revert** starts a view again on the same page, within the new count, and the same fit.
  - **The modeline** of a picture's or a PDF's buffer says no line, column or encoding: a
    PDF's page takes the position's place, `%% a.pdf  P3/12  PDFView`, as pdf-tools'
    `mode-line-position` does, and a picture says `Image[gif] [2/12]`. Stock Emacs shows a
    meaningless `All (1,0)` and a `=` there; neither says anything of a picture.
  - Agents: `state`'s `pdf.fit` is `"page"`, `"width"`, `"height"` or `"scale"`.
  - Tests: each command's request; a view's page steps and edges, goto, nothing before the
    count, zoom from a fit and from a scale and its clamps, a zoom right after a fit, each fit's box asked at once, a
    scale not following the window, a revert keeping page and fit, the centred inset, and the
    pages drawn ahead, by box, once, skipped when cached or failed, and a scale's after its
    size; the renderer's inset cut at the pane's edges. e2e: a three-page PDF of tall pages
    the flow makes: its first page centred, `n`, `M->` and `n` saying "Last page", `M-<`,
    `M-g g 2 RET`, `+` 10% wider, `W` as wide as the window, and `0` back to the first view.
- **5c-1, scrolling on to the next page, and turning:** 5c is two PRs: 5c-1 scrolling and `R`,
  5c-2 the history, registers and the saved page. pdf-tools' `pdf-view.el` and `pdf-history.el`
  were read for what they do, nothing copied (the author's coordinator's leave).
  - **Keys:** `SPC` and `C-v` (`pdf-view-scroll-up-or-next-page`), `DEL` and `M-v`
    (`pdf-view-scroll-down-or-previous-page`) scroll a window less two lines, or with a numeric
    argument that many lines; `C-n`, `<down>` and the author's `j`
    (`pdf-view-next-line-or-next-page`), `C-p`, `<up>` and `k`
    (`pdf-view-previous-line-or-previous-page`) a line, a cell's height. At the page's edge, as
    pdf-tools' default `pdf-view-continuous` does, a scroll down shows the next page from its
    top and one up the previous page from its bottom, scrolled across as before. `S-SPC` is not
    bound, as in image-mode (ADR 0033).
  - Past the last or the first page, `SPC` and `DEL` say "Last page" or "First page", where
    pdf-tools' own error names the page past the end; `C-n` and `C-p` say nothing, as
    pdf-tools ignores that error there.
  - pdf-view-mode's map is image-mode's below its own: `RET` (`image-next-line`) scrolls a
    line within the page, and `C-f`, `C-b`, `C-a`, `C-e`, the side arrows, `<home>` and `<end>`
    across, image-mode's commands, which scroll a PDF's page within it (`PdfChange::Scroll`).
    `<` and `>` go to the first and last page, as pdf-tools' remaps of `beginning-of-buffer` and
    `end-of-buffer` make special-mode's keys do.
  - A page's number, from `n`, `p`, `M-g g` and the rest, shows that page from its top,
    scrolled across as before, as `pdf-view-goto-page` does. A fit or a zoom keeps the scroll,
    within the page drawn.
  - Until the helper draws the page for a new fit or turn, a scroll goes by the size it will
    draw it at, from the page's points: pdf-tools draws before the next key, but here a `SPC`
    right after `W` would otherwise take the whole page still shown for its bottom and go on.
  - **`R`** (`pdf-view-rotate`) turns the pages a quarter clockwise, anticlockwise with a
    prefix argument, in every window that shows the buffer, as pdf-tools' rotation is the
    buffer's; a revert keeps it. The helper draws a page upright, in the box its fit gives the
    page as turned, turned back, so the cache keeps upright pages; the renderer turns it with
    `Shown::turns`, as a picture's.
  - `PdfChange` gains `Scroll(ImageScroll)`, `ScrollOrPage(ImageScroll)`, `LineOrPage(i64)` and
    `Rotate(i8)`.
  - Agents: `state`'s `pdf` gains `scroll`, `x` and `y` in pixels, and `rotation`, 0, 90, 180
    or 270; `shown` is the page's size as turned.
  - Tests: each new command's request; a page scrolled by lines, columns and windows within
    itself; on to the next page from its top and back to the previous one's bottom once
    drawn, across kept, and a page's number from its top; a scroll right after a fit; the ends saying so for a window and
    not for a line; a turned page asked upright in the turned box and shown turned and
    centred; a turn kept across a revert and made before the count. e2e: a three-page PDF of
    tall pages fitted to the width: `SPC` scrolls within the page, then goes on to page 2 from
    its top; `DEL` goes back to page 1's bottom; `C-n` there goes on; `P R` shows the page
    turned, wider than tall.
- **5c-2, the history of pages, registers and the saved page:** pdf-tools' `pdf-history.el`
  was read for what it does, nothing copied.
  - **The history** is the window's, as `pdf-history-minor-mode` keeps it: the page a view
    counted its pages on, then every page shown after a change, newest first, with no page
    twice in a row; a page shown after a walk back drops the pages ahead of it. It keeps 100
    pages, where pdf-tools keeps all. `B` and `l` (`pdf-history-backward`) and `N` and `r`
    (`pdf-history-forward`) walk it, with a numeric argument. Past the oldest page `B` says
    "End of history", and past the newest `N` says "Beginning of history", as pdf-tools does.
    A revert starts it again on the page kept.
  - **Registers** are each buffer's, as pdf-tools' default `pdf-view-use-dedicated-register`
    keeps them, in memory until oso exits, at most 256 in all; a killed buffer's go. `m`
    (`pdf-view-position-to-register`, "Position to register: ") keeps the page, the fit and the
    scroll under one character read as zap-to-char reads it; `'` (`pdf-view-jump-to-register`,
    "Jump to register: ") shows them again, as a page change the history keeps. An empty one
    says "Register a holds no place in this PDF".
  - **The saved page** is each file's, as saveplace-pdf-view keeps it: the page, the fit, with
    its scale, and the turn a key left it at, in `oso/pdf-places` in the per-user state
    directory, beside `recent-files`, read and written as it is (ADR 0148): read once at start
    on `oso-pdf-places-read`, written on `oso-pdf-places` a quiet second after the last change
    and at an exit or a restart's start with the other records, through a `.part` of mode
    `0600` in the private directory, merging another instance's places, the newest of each
    file, at most 400 files (Emacs's `save-place-limit`) and 256 KiB. A file whose name may
    hold secrets is never kept, nor a path the recent files would not keep; no text of a file
    is. A view takes its file's place before it counts the pages, which bring the page within
    them; one that counts them before the places are read starts on page 1. A restart's new
    instance reads what the old one wrote at its start, so a PDF comes back on its page.
  - `PdfChange` gains `Back(i64)`, `ToRegister(char)` and `JumpToRegister(char)`.
  - Tests: the history's walk, its ends, its drop of the pages ahead and its hundred; each new
    command's request and a register's name typed; a view's history walked through `B` and
    `N`, a mark shown again with its fit and scroll as a page the history keeps, and a place
    taken before the count, brought within it and not taken after; the file read back with a
    scale and a turn, another instance's places merged by the newest, paths not kept, lines
    with no whole entry, a link or an oversized file neither read nor replaced, the newest 400
    kept, and the writer's quiet and flush. e2e: `M-g g 3`, `B` back to page 1, `N` to page 3
    and again saying "Beginning of history"; `m a`, `M-<`, `' a` back on page 3; `W`, an exit,
    and the file opened again on page 3 fitted to the width.
- **5d-1, the outline buffer and `M-g l`:** 5d is two PRs: 5d-1 the outline buffer and its
  keys, and `M-g l`; 5d-2 the outline's folding (`TAB`, `d`, `s`, `a`, `Q`, `u`, `f`, `b`, and
  only the top level of a long outline). pdf-tools' `pdf-outline.el` was read for what it does,
  nothing copied. The author's init changes none of its keys.
  - **Asked through a view:** the helper's `Outline` and `Labels` (5a) are asked through a PDF
    view's own slot once its page needs nothing more, and kept by buffer and revision. The
    labels are asked once a view counted the pages; the outline when `o` wants it. An answer
    that is not the list, such as a timeout, says the list could not be read and leaves the
    page as it is. A list a view asked for whose window went is asked for through another.
  - **`o`** (`pdf-outline`) shows `*Outline NAME*` in the window that shows it, else in
    another window, split off below if there is none, as `display-buffer`, and selects it;
    with a prefix argument it stays in the PDF's window. Until the outline is read it says
    "Reading the PDF's outline…". A PDF with none says "PDF has no outline"; one that could
    not be read says so. A new outline buffer says "Try SPC, o, . or M-RET".
  - **The buffer** is internal, in `Mode::PdfOutline` ("PDF Outline"), read-only, with lines
    truncated, and listed and killed as a person's buffer, as pdf-tools' is. One line an entry:
    two spaces for each level below the top, the title, then ` (N)`, its page from 1, or
    ` (invalid)` for an entry that goes to no page (pdf-tools writes it with no space). The
    text has no newline at its end. A title is the PDF's: each control character and run of
    white space is one blank, none at either end, and each invisible character, a bidi
    control among them, is dropped.
  - **Deviation (the coordinator's choice):** after a revert, `o` builds the outline again in
    the same buffer from the new revision's; pdf-tools shows the old one.
  - **Its keys:** `RET` (`pdf-outline-follow-link`) shows the entry's page in the PDF's window
    and selects it; `M-RET` does so and quits the outline's window first; `SPC` and `C-o`
    (`pdf-outline-display-link`) show it and stay; `o` selects the PDF's window; `.` goes to
    the first entry of the page shown or one after it, after its indent; `q` is `quit-window`;
    `C-c C-q` quits and kills the buffer; `n`, `p`, `<`, `>`, the digits and `-` as
    pdf-tools binds them. "Nothing to follow here" on an entry with no page, and "PDF buffer
    was killed" once the PDF's is gone. The PDF's window is the one `o` was typed in while it
    shows the PDF, else any that does, else one beside the outline's that it is shown in. A
    page goes through that window's view as `M-g g` does, so its history keeps it; a view
    just made opens on it. `C-c C-f` (the follow mode) and `mouse-1` come with links.
  - **Quitting keeps the window:** `q`, `M-RET` and `C-c C-q` quit the outline's window as
    oso's `quit-window` does (ADR 0171): it shows the buffer it showed before, here the PDF,
    and stays. Emacs deletes a window `display-buffer` split off; oso's `quit-window` deletes
    none, for every buffer, so the outline follows it.
  - **Quitting, since [ADR 0245](0245-q-deletes-a-window-made-for-display.md)**
    (2026-12-07): `q`, `M-RET` and `C-c C-q` delete the outline's window when `o` split it
    off, and select the PDF's window again, as pdf-tools' do in Emacs. When `o` reused a
    window, that window shows its buffer before again. `C-c C-q` then kills the outline.
  - **`M-g l`** (`pdf-view-goto-label`) reads "Goto label: ", completing the selected PDF's
    labels from a host list kept to that PDF, empty for any other buffer. Each label is listed
    once, at its first page, with that page from 1 beside it, where pdf-tools shows none. It
    shows that page, or says "No such label: X". A label is what the PDF names a page, or its
    number from 1.
  - `PdfChange` gains `Outline(OutlineAct)`, and `OutlineAct` is `Show { select }`, `Follow`,
    `FollowAndQuit`, `Display`, `SelectPdf`, `ToCurrentPage` and `QuitAndKill`.
  - Tests: the lines of entries, their indent, pages and invalid ones, titles cleaned, and the
    current page's entry; the labels asked for once a page is drawn and listed once each, the
    outline asked for first when wanted and shown once read, a failed one asked for again, and
    a gone view's list asked for through another; `o` with and without a prefix, the outline's
    commands only in an outline, and a label's page. e2e: `o` lists a three-entry outline,
    `n RET` shows page 2 in the PDF's window, `M-g l 1` page 3, labelled `1`, and `o` on a PDF
    with no outline says so.
- **5d-2, the outline's folding:** pdf-tools' outline is Emacs's `outline-mode` with every line
  a heading, one level below a line of two fewer spaces of indent. Its keys were checked
  against `outline-mode` itself, run in `emacs -Q --batch` on a synthetic outline with those
  settings; nothing was copied.
  - **The keys:** `TAB` (`outline-toggle-children`) hides an entry's subtree if the line after
    it shows, else shows its children with theirs hidden; `d` (`outline-hide-subtree`) and `s`
    (`outline-show-subtree`) hide and show its subtree; `a` (`outline-show-all`) shows all;
    `Q` (`outline-hide-sublevels`) keeps the top N levels, or with no argument those down to
    the entry at point's, and says "Must keep at least one level of headers" below one. `u`
    (`pdf-outline-up-heading`) goes up N levels, or to the top, sets the mark where point was,
    and says "Already at top level of the outline" there; `f` and `b`
    (`outline-forward-same-level`, `outline-backward-same-level`) go to the Nth sibling, as far
    as there are, then say "No following same-level heading" or "No previous same-level
    heading". `f`, `b` and `u` go to the start of the line; the others keep point. The names
    are Emacs's, and each says "Not in a PDF's outline" in any other buffer.
  - **`>`** is now `pdf-outline-end-of-buffer`, as pdf-tools binds it: to the start of the last
    entry that shows, setting the mark. `end-of-buffer` would land inside a fold, which oso then
    opens (ADR 0229), where Emacs shows point after the last line shown.
  - **The folds:** which lines show is read back from the buffer's folds, so nothing is kept
    beside it. Each command folds the whole buffer again in one `Editor::refold`: one fold for
    each run of hidden lines, from the end of the line shown before it, behind `...`,
    `outline-mode`'s ellipsis. A top-level entry always shows.
  - **Opening:** an outline longer than one and a half frames, in rows, opens with only its
    top level shown, as pdf-tools' does. One built again after a revert drops its folds and
    does so again. `.` first shows the entry it goes to, as pdf-tools' `pdf-outline-move-to-page`
    does: for each line above it that was hidden, up to the first that showed, the children of
    the line above that one.
  - The commands are in `commands/pdf_outline.rs`, with the flags' changes in a child module;
    the host calls them when it builds an outline and for `.`. outline-mode's own `C-c C-*`
    keys, which pdf-tools' outline inherits, are left out.
  - Tests: each change of the flags as `outline-mode` left the same outline; the folds and the
    ellipsis, point, the mark, and what is said at an edge; `>` with the last entry hidden; a
    long outline's top level and a short one's folds dropped; `.`'s path; and the commands
    only in an outline. e2e: `TAB` hides and shows `Section`, `Q` keeps the top level, and `.`
    from page 3 shows `Section` again and goes to it.
- **The wheel over a PDF (added on 2026-12-07, after step 6b-2):** steps 5b and 5c left the
  wheel out, so a wheel or a trackpad scrolled the buffer's hidden text and the page did not
  move. Now the wheel scrolls the page as `C-n` and `C-p` do, a line a row, on to the next page
  or back to the one before at its edge, saying nothing past the first or the last; sideways it
  scrolls within the page; and with Control it zooms a step a turn, by 1.2 or 0.8, as it does
  a picture (step 4b). Tests: the changes a turn asks of a PDF and of a picture; e2e: the
  wheel over a zoomed page scrolls it, and on past its bottom to the next page.
- **The outline kept from agents (fixed on 2026-12-07, with step 6c):** 5d-1 built
  `*Outline NAME*` as an internal buffer the agent channel could read, whatever the PDF's own
  buffer was. A PDF whose buffer may hold secrets, or is withheld from agents, has its outline
  withheld too, each time it is built; with the PDF's buffer gone, it stays as it was. Test:
  a list of a secret PDF, a withheld one and a plain one.
- **5e-1, the system's viewer (2026-12-07):** Q4's key is `C-c C-o`
  (`pdf-view-open-externally`, `Person`), as [ADR 0249](0249-open-a-pdf-in-the-systems-viewer.md)
  decides: on Linux and Windows it opens the PDF's file in the system's viewer, and the line in
  place of the page names it; on macOS it opens nothing and says so. `PdfChange::OpenExternally`
  asks the host, which checks the path and starts the opener on a thread of its own.
- **5e-2, midnight and themed modes (2026-12-07):**
  - **Keys and defaults:** `C-c C-r m` (`pdf-view-midnight-minor-mode`) and `C-c C-r t`
    (`pdf-view-themed-minor-mode`), both `Look`. Both are off when a PDF opens, as in
    pdf-tools, where each is a buffer-local minor mode turned on by its key or a hook; the
    author's Emacs sets neither, and oso has no setting for them (Q3). Its key turns a mode
    off again.
  - **One at a time, the buffer's (Q1):** pdf-tools keeps both in one set of render options,
    so turning either off drops the colours while the other's lighter may still show. oso
    keeps one recolour per buffer, in every window that shows it, kept as long as the buffer
    and never saved: turning one on turns the other off.
  - **Midnight (Q2 of the 5e plan, Q5):** pdf-tools' default, `pdf-view-midnight-invert` on,
    keeps each colour's hue and turns its OKLab lightness round between the midnight colours,
    `#839496` on `#002b36`, so white paper takes the background and black ink the
    foreground. Its a and b are its own plus the two colours' by its lightness. The gamma is
    pdf-tools' 1.0, not a setting. The table's colours above stand: the mode uses them.
  - **Themed (Q2):** each colour's lightness, `0.30 R + 0.59 G + 0.11 B` in sRGB, puts it on
    the line from the theme's text foreground to its background, losing its hue, as pdf-tools
    does. The colours are read each frame, so a change of theme shows at once; pdf-tools reads
    them when the mode is turned on, saved or reverted.
  - **Drawing:** `image.wgsl` colours the page's pixels again before dimming them; the page is
    not drawn again and the helper is not asked. A search's marks are drawn over it as before.
    `Recolour` is oso-core's (Q4), with `PdfChange::Recolour`, and oso-render's `ImageView`
    takes it.
  - **The modeline and agents:** the lighter follows the mode, `PDFView Mid` or `PDFView Thm`;
    `state` gives the PDF's `recolour`, `"midnight"`, `"themed"` or null.
  - **Tests:** the two mappings on the CPU, white and black to the colours, hues kept or lost,
    and the shader's matrices held to them; the toggle; the lighter; the keys. e2e: a white
    page turns `#002b36` with `C-c C-r m`, loses it with `C-c C-r t`, and is white again
    with `C-c C-r t`.

## Step 6, as built

Step 6 is three PRs: 6a the helper reads a page's text, 6b `C-s` and `C-r`, and 6c `M-s o`.
pdf-tools' `pdf-isearch.el` and `pdf-occur.el` were read for what they do, nothing copied.

- **6a, a page's text:** a new request, `Text { page }`, answers with the page's text as
  PDFKit reads it and the box of each of its characters, as a list in the mapping, as the
  outline and labels come (5a). The protocol's version is 4.
  - **The boxes:** each character's box is in the page as it shows, turned as the page is,
    from its top left, in 65535ths of its width and height, so that oso maps it as it maps the
    page, with no size of its own. A character drawn nowhere, such as a line break PDFKit adds,
    has a box of no width. A box past the page is kept within it.
  - **Characters:** Unicode scalars, each with the box of its first UTF-16 unit, which PDFKit's
    indices count. A lone surrogate is U+FFFD.
  - **Limits:** at most 65 536 characters a page (`MAX_PAGE_TEXT`); a page with more is cut,
    and the reply says so. oso reads the list again: a count past the limit, a text that is
    not UTF-8 or not of that many characters, a box whose sides cross, or bytes over or short,
    is the helper's fault.
  - **Untrusted:** the text is the file's. Its `Debug` prints its size alone, in
    `oso_platform::pdf` and in `oso_view::message`, so no log holds it.
  - No `objc2` feature was added: `characterBoundsAtIndex:` and `string` are in `PDFPage`.
  - Tests: what is written reads back, cut past the limit, a box kept within the page, and
    any bytes an error or a page's text, never a panic; a synthetic PDF's `Hi` read with each
    box where it is drawn, upright and turned a quarter, and cut at one character; the helper
    reads `Hello` in a font the PDF does not embed inside its sandbox, refuses page 2 and, in
    the picture role, the request; the client gets a page with no text as none.
- **6b, `C-s` and `C-r`:** in pdf-view-mode they search the PDF's pages' texts as isearch
  searches a buffer: `pdf-isearch-forward` and `pdf-isearch-backward` open a prompt, `I-search: `
  or `I-search backward: `, and as it is typed the window shows the nearest match.
  - **Matching:** the string goes through `Editor::page_find`, as the browser's find: literal,
    smart case, migemo's words, and a space that matches any run of white space, line breaks
    too. `PageFind::regex` builds one regex of the strings, each escaped, within isearch's size
    limit and migemo's nest limit; a string past them, or past 4096 bytes, says "The string is
    too long to search". The regex runs on the UI thread, a page at a time: at the limits, a
    page of `MAX_PAGE_TEXT` characters and 2048 words, it takes about 1.5 ms in a dev build,
    0.1 ms of it the regex; a test keeps it under 20 ms in a dev build and 2 ms in a release
    one. Pages read from texts kept go on for at most 2 ms an event, then after the next
    frame.
  - **Where it goes:** the first match is the nearest at or after the window's top left, or for
    `C-r` before its bottom right, as pdf-tools starts; a longer string keeps the match where
    it was if it still matches there. Matches go top to bottom, then left to right. `C-s` and
    `C-r` in the prompt go to the next match and the one before; with nothing typed they take
    the last string, as isearch does. The first step the other way only turns the search
    round. Past a page's last match, the next pages' texts are read one at a time through a
    view of the buffer, until one has a match. Past the last page the prompt says "Failing",
    and the next `C-s` goes round from the first page and says "Wrapped"; after eight pages
    without a match it says "Searching…". A prompt's label is fixed once it opens, so these
    are its message (Q1).
  - **Marks:** the page's matches are marked as pdf-tools draws them: each match's area is the
    union of its characters' boxes on each line, and a mark draws its part of the page again,
    its ink in the face's foreground and its paper in its background, by each pixel's
    lightness, `SearchCurrent` for the current match and `SearchMatch` for the others, at
    most 192 a page. oso-render's `ImageView` gained `marks`; a picture's has none. The
    current match is scrolled into view, the least scroll that shows it.
  - **The end:** `RET` ends the search where it is: if the page changed, it goes in the
    window's history after the one the search began on, so `B` goes back there (Q2). `C-g`,
    or anything else that closes the prompt, shows the page, fit and scroll it began with
    again, and adds no history. The search ends at once if its window, buffer or view goes,
    or the buffer loads again.
  - **Texts:** a page's text is asked for once a view of the buffer has nothing of its page to
    ask, and kept by buffer, revision and page, at most 8 MiB a buffer, the least recently
    used going first. A page whose text could not be read is searched as one with none.
  - **Untrusted:** nothing logs or shows a page's text in 6b. The agent channel's state says,
    while a search is open, how many matches the page shown has, which is current, and
    whether it fails; never the string or the text.
  - The commands are `Person`: they read a prompt as it is typed. A key that steps reads what
    was typed before it first, so that keys that come together, `w o r d C-s`, step from the
    string's first match.
  - **6a's boxes, fixed:** PDFKit's character indices count none of the line breaks its page
    string adds, so 6a gave each line's characters the boxes of characters further on, by as
    many as the breaks before it, and the last line's last characters none. The helper now
    gives each line break a box of nothing, as 6a meant, and does not count it; the spaces
    PDFKit adds between words drawn apart are counted, and drawn across the gap.
  - Tests: matches and their areas, one a line, across a line break; the nearest either way;
    the finder's steps, its walk through the pages, waiting for a text, failing and going
    round, a longer string kept where it was; the texts' limit; the least scroll and a turned
    area; the commands' requests and the last string; the renderer's marks, placed and cut,
    and on a GPU, a mark's ink and paper in its face's colours; the time a page takes at the
    limits; in the helper, a page of three lines, each character's box on its own line and
    each line break's empty. An e2e flow types `w o r d`, sees the second page's match marked,
    steps to the third page and fails, ends with `C-g` on the first page, then types
    `w o r d C-s`, ends with `RET` on the third page, and `B` goes back to the first.
- **6b-2, the match clear of the prompt's float:** the author chose that the search keeps its
  current match in view under the prompt's float
  ([ADR 0241](0241-the-prompt-float-opens-where-completion-does.md)).
  - Where the float hides any of the current match, or comes within half a row of it, once
    it is revealed, the page scrolls up or down the least that shows the match above or below
    the float, half a row apart, within the window; it never scrolls sideways.
  - Where no scroll can, as when the whole page shows, the prompt floats low, at the tiled
    area's bottom (`Editor::set_prompt_low`, ADR 0241, as amended), if it hides none of the
    match there; else it stays where prompts open. Once low it stays low until the search
    ends, so that it does not move at each match.
  - Only the search's own prompt moves, and only while it is the innermost.
  - Tests: a low float's place, as tall and wide as usual, and a short frame's at the top;
    the flag kept with its own prompt; the least scroll above or below the float, or none;
    a float's part of a window's text area, half a row wider each way. The e2e flow of 6b sees the float go low over the
    second page's match, which a whole page shows under it.
- **6c, `M-s o`:** in pdf-view-mode `pdf-occur` lists each match in the PDF's text, with the
  line it is on, in `*PDF-Occur*`, as pdf-tools' `pdf-occur` does.
  - **The prompt:** the host opens it, as the search's, so that it can offer the last
    pattern: "List lines matching regexp: ", the last pattern dim at the right (ADR 0315),
    which `RET` with nothing typed takes; with a prefix argument "List lines containing
    string: ", matched as it is. Its history is `pdf-occur`. The regexp is the regex crate's,
    compiled as query-replace's, with its limits and smart case, so the prompt says "regexp"
    where pdf-tools says "PCRE"; one that does not compile keeps the prompt open, saying why.
  - **`M-s o` in the search's prompt** (`pdf-isearch-occur`) ends the search where it is, as
    `RET` does, and lists what its string finds, through the search's own regex, migemo and
    lax white space too, as the search last read it.
  - **The search:** the pages are searched in order, one text at a time through a view of the
    PDF, from the search's texts, which they share; the search under way asks first. Each event
    searches for at most 2 ms, as the search does. A PDF no window shows waits until one does.
    At most 10 000 matches are listed; past them the header says "[stopped: too many
    matches]".
  - **The buffer:** internal, `Mode::PdfOccur` ("PDF Occur"), read-only, lines truncated, and
    listed and killed as a person's buffer, as the outline's. One buffer, written again for
    each pattern, as pdf-tools' is; it shows in the window that shows it, else in another, split
    off below if there is none, and the PDF's window stays selected, as Emacs's occur leaves
    it (Q1). Its first line is "N matches in document `NAME`", with " [N pages left]" while the
    pages are searched; then one line a match, its page from 1, right-aligned to the PDF's last
    page's width, `: ` and its line, the match highlighted through the new `Highlight::Match`
    (Q2), in `CompletionMatch`'s colour: a highlight colours text alone, and `SearchMatch`
    colours only what is behind it. A line runs from the line break before the match to the one
    after it; a match across lines shows each break as `\n`, as pdf-tools does. The line is
    cleaned as an outline's title is, and cut after 200 characters with `…`. While pages are
    searched, the buffer is written again at most every 200 ms, its windows' cursors kept on
    their lines; once all are, the echo area says "Occur search finished with N matches".
  - **Its keys:** `RET` (`pdf-occur-goto-occurrence`) shows the line's match in the PDF's
    window, marked in `SearchCurrent`'s face and scrolled into view, and selects that window;
    `C-o` and `SPC` (`pdf-occur-view-occurrence`) show it and stay; `g`
    (`pdf-occur-revert-buffer`) lists the pattern again, in the PDF as it is now; `n` and `p`
    move by lines; `q` is `quit-window`, which deletes the window `M-s o` split off (ADR 0245).
    The PDF's window is chosen as the outline's is. The page goes through the view as `M-g g`
    goes, so its history keeps it. The match stays marked while its page shows, until a search
    starts or another match is shown. A list of a PDF killed says "PDF buffer was killed", and
    one changed since says so and that `g` lists it again. pdf-tools' tablist sorting and
    marks, and its lists of several PDFs, are left out.
  - **Agents:** the list holds the PDF's text, so each build withholds it from them while the
    PDF's buffer is, a secret or withheld, as the outline's now is (the fix to 5d-1 under step
    5); else they read it as any buffer (Q5). Nothing logs the text or the pattern.
  - **API:** `PdfChange::Occur(OccurAct)`, with `OccurAct` `Read { literal }`, `Start {
    pattern }`, `FromSearch`, `Goto`, `View` and `Again`; as `Start` holds a `String`,
    `PdfChange`, `ImageChange` and `ImageRequest` are no longer `Copy`. `Mode::PdfOccur` and
    `Highlight::Match`, drawn in oso-render's `CompletionMatch` face.
  - The commands that read the pattern and search are `Person`; those of the list, `Look`.
  - Tests: a match's line, across breaks, cleaned and cut, its mark following; the header and
    the aligned pages; the walk through the pages, each text waited for, the budget, smart
    case, another revision's texts none, the most matches; the page wanted and the match
    shown marked only on its page in its window; the commands' requests and reaches; a list of
    a secret, a withheld and a plain PDF. An e2e flow lists `word`'s two lines, goes to the
    second with `RET`, its match marked, shows the first with `C-o`, quits with `q`, takes the
    offered pattern, and lists a search's string with `M-s o` in its prompt.

## Step 7, as built

Step 7, the BlockMap's first slice, is decided in [ADR 0250](0250-the-blockmap.md): the plan's
six questions, approved as recommended. It is two PRs: 7a the model, 7b the screen and its
readers.

- **7a, the model:** a buffer's blocks in its `DisplayMap`, anchored at their lines' ends and
  following edits and folds; their rows in each window's rows, a window whose buffer does not
  wrap holding rows that never wrap while the buffer has blocks; scrolling that counts them and
  never leaves a window's top in one; and `Editor::set_blocks`, with no caller yet. Nothing
  shows a block yet.
  - **A block's rows:** at most 255 (`MAX_BLOCK_ROWS`), not the 1024 the plan named, so that
    the count stays in the byte a view row has free and a view row stays 8 bytes. One block a
    line; of several, the last wins.
  - **The rows' meanings:** the WrapSnapshot's rows stay rows of text; its `y`s count the
    blocks' too, and a window's `Rows` and every scrolling rule count `y`s.
  - Two enums that held a display model by value got it boxed, as the model grew by the
    blocks: `Excerpt`'s and `BlameReport::Laid`'s.
  - Tests: a proptest of sets, folds and edits against a reference built line by line, of the
    rows kept through them against rows made from scratch, provisional rows included, and of
    `y`s and rows both ways; anchors through `\r\n`, the last line and edits; a window that
    does not wrap getting rows and losing them; `C-n` over a block; the top never in a block
    after `C-v`, the wheel and `recenter`; a block taller than the window.
- **7b, the screen and its readers:** a `Screen` gives a block's rows after its line's last
  row, each a `ScreenRow` whose `block` is a `ScreenBlock { key, row, rows }`, with no text and
  no point: `column` and `end_column` are `usize::MAX`, and `start` and `end` both where the
  line's last row ends, so no number, cursor, region or match lands there. Every reader of a
  screen's rows was looked at; those that went by a row's line or start now leave block rows
  out: the renderer's text (which would have overflowed on one, scrolled 64 columns or more),
  the current line's band, the gutter's current row, trailing whitespace, review and Org
  bands, a transcript's, a card's and `*Spaces*`'s bands, a request's reading rows, read review
  comments, the listed view's preview, and `move-to-window-line`, which goes to the line above
  a block's row. Where a frame puts the cursor and a preedit's caret count the rows of blocks
  above them; `C-M-a`'s recenter and a load's check of what a window reaches count rows as
  the window does, through the new `Window::row_of`.
  - **Agents and the dev socket:** `get-state`'s visible rows and the agent channel's give a
    block once, `{ "block": rows }`, between the rows of text; the agent's, which are display
    lines, read it through the new `DisplaySnapshot::block_rows_below` and count its rows
    among the window's. `get-text`'s rows stay rows of text.
  - **`set-blocks`**, a dev-only control request and `oso ctl set-blocks START END
    [LINE:ROWS]...`, puts blocks on the selected window's buffer, each keyed by its line, and
    refuses a buffer that may hold secrets.
  - Tests: the screen's block rows, unwrapped and wrapped, cut at the window's end, from a top
    after a block, with a preedit on and below the line; the gutter, the current line's band
    and trailing whitespace beside a block; `get-state`'s and the agent's rows; the renderer
    drawing nothing on block rows, scrolled far left or not; `set-blocks`'s parsing. An e2e
    flow sets a block, reads it in `get-state`, goes over it with `C-n` and `C-p`, scrolls by
    `C-u 3 C-v` and `C-u 1 M-v` past and back onto its line, and compares a frame with one of
    the same text with three empty lines in its place.

## Step 8, as built

Step 8, a transcript's images, is planned with seven questions, all answered as recommended:
the widest tiled window showing a transcript sets a thumbnail's width, and a narrower one cuts
it at its right edge (Q1); a picture's size is read as it is kept, the newest first (Q2); the
person's own pictures show too (Q3); `RET` opens a picture, and clicks wait for ADR 0246's
second PR (Q4); a transcript stays withheld from agents (Q5); a picture counts toward the past
turns' bytes as its label, not its base64 (Q6); `C-c C-x C-v` turns the thumbnails off and on
(Q7). It is two PRs: 8a the labels and the kept files, 8b the thumbnails.

- **8a, labels and kept files:** the wire reads an `image` block of a tool's result, and of
  the person's message, on the thread that reads the line: base64 decoded there, at most 20
  MiB of it, measured before anything is decoded; PNG, JPEG, GIF and WebP only; an address
  kept as text and never fetched. At most 64 pictures of a message or a result are read, and
  only how many more there are is kept past them, so a line of many small pictures makes no
  more files than that.
  - **Kept:** each as `<id>-<n>.<ext>` in the session's private directory of ADR 0142, `0600`,
    made with `create_new` by the images' keeper thread; `id` is the call's, or the person's
    message's line's, and one of anything but ASCII letters, digits, `_` and `-`, or longer
    than 64, names no file: that picture is shown but not kept. The keeper checks each name
    again. A file of that name is the same picture, kept before, so a streamed message and a
    resume write it once. The bytes leave the events as they reach the UI thread, for the
    keeper's: the rows keep labels only.
  - **Shown:** a label line, `image · NAME · SIZE`, NAME the file a `Read` named or else the
    kept file's, under a call's result, which opens; at most six a call, then `… N more
    images`, where `RET` shows them all. The person's pictures are a row of labels under their
    message, which a finished turn never folds away. An address shows as written with "not
    fetched"; a picture too large, unreadable or not kept says so.
  - **`RET` on a label** opens the kept file, never a path the message names, in image-mode in
    the window beside the session. The file is written a moment after the label shows; `RET`
    looks once whether it is there, and says "Picture not kept" for one the keeper could not
    write, rather than opening a new, empty file.
  - **Past turns:** a line longer than 64 KiB counts toward the 8 MiB of past lines shown
    without its pictures' base64, found as each string after `"data":"` in a line with an
    `"type":"image"`, neither of which stands unescaped in a string's text. A shorter line
    counts whole.
  - **Agents:** a transcript is withheld from agents (ADR 0165), so they see neither labels nor
    pictures; the dev socket's rows give the labels. No pixels or base64 go to a log, the dev
    socket or an agent.
  - Tests: pictures read and named; ids refused, never made into a name; addresses, types not
    kept, bad base64 and too large; the cap on a message; the keeper's files, their modes,
    names written once, names it refuses and a link not followed; the labels and the line past
    six; a `Read`'s row opening on its label, and the person's under their message from the
    stream and from a transcript; the base64 a line is measured without, and twelve turns of
    1 MiB pictures all shown. An e2e flow streams the person's picture and a `Read`'s, reads
    both labels, finds both files private with the picture's bytes, opens the `Read`'s with
    `RET` in image-mode, and after removing the person's file, reads "Picture not kept" for it.
- **8b, thumbnails:** below each kept picture's label, a block (ADR 0250) holds its
  thumbnail.
  - **Sizes:** the keeper says which pictures it kept, whether written now or before, a link
    in a name's place not counting. Their sizes are read then, through the opener and the
    helper as image-mode's are, the newest first and four at a time. A label shows alone
    until its size is read, and for good if it cannot be.
  - **Fit:** at the widest tiled window that shows the transcript, as wide as that window's
    text past the label's column and one cell, at most 400 logical pixels tall, to scale,
    never enlarged, turned as its EXIF orientation says. (Replaced by ADR 0200's "A folded turn's
    pictures": a picture's pixel to a logical pixel, as wide as that window's text past the
    label's column and as tall as its text but two lines at most, to scale, and fitted again when
    the window's height changes.) Its block takes as many rows as that
    height reaches, at most 255. Every window shows the same rows; a narrower one cuts the
    picture at its right edge. (Since ADR 0246's PR 5, its block is exactly that height in
    physical pixels, one row, so no blank band is left under a short picture.)
  - **Blocks set:** a row drawn again loses its blocks with its line breaks, so each drawing
    of a row with pictures, live or from past turns, sets them again from the last fit.
    Before a frame, the thumbnails are fitted again when a size was read, the widest window's
    width, the cell or the scale changed, or a row with labels was drawn; only the rows whose
    blocks changed are set. A block's key is `1 << 61`, the label's column and the
    thumbnail's serial, so a frame needs no table to find a block's picture.
  - **Pixels:** asked after a frame, for the thumbnails whose blocks its screens showed, at
    the fitted size, first frame only, an animation's still. They are kept in the pixel
    cache under a key of their own, within its budget. A frame draws them within what
    image-mode's pictures leave of `SHOWN_BUDGET`, and the renderer's `MAX_IMAGES` holds.
    A thumbnail no frame showed lets go of its pixels; shown again, the cache gives them.
    There is no decoding a screen ahead: a thumbnail scrolled into view shows a frame later.
  - **Drawn:** `TextView.pictures`, a `RowPicture` for each run of a block's rows on the
    screen, drawn after the text where ADR 0246's `rows_px` places those rows by their tops and
    heights, from the label's column, cut to the rows in view and the pane. A block cut at the
    view's top shows its bottom, its rows above taken as high as its first row in view. (Since
    ADR 0246's PR 5, a `RowPicture` is over its block's one row, with no `rows` or `above`; a
    block the view's top cuts by a `vscroll` shows its bottom past that `vscroll`.)
  - **Off and on:** `native-session-toggle-images`, `C-c C-x C-v` in the transcript and
    the composer, sets no blocks while off, and the labels stay. Its reach is `Person`, as
    every key of the transcript is (ADR 0165), not the `Look` the plan said. It is
    `NativeAction::Pictures`, a new variant of oso-core's.
  - **Not here:** clicks wait for ADR 0246's second PR (Q4); Linux and Windows show labels
    only, as no helper reads sizes there.
  - Tests: the fit, at most 400 logical pixels, the window past the column, 255 rows, none
    for no room; sizes read newest first and a few at a time, turned by orientation, a
    failure not asked again; pixels asked once a frame shows them, at the fit, as the file
    has them, taken from the cache when shown again, a failure not asked again; a block's
    key; a text view's pictures from their column, cut to their rows and the pane. The e2e
    flow, on macOS, waits for both blocks, counts both thumbnails' colour at their own size
    in a screenshot, and turns them off, the labels staying and no pixel of it left, and on.

## Changes to accepted ADRs

- **[ADR 0131](0131-an-orca-style-sessions-pane.md), "The spinner" (Q12):** the ten Braille
  frames stay the row's text. With `[ui] marks` at its default, each frame draws as a frame of
  the spinner's mark.
- **[ADR 0140](0140-a-spaces-pane-with-sections-and-guides.md), a row's mark:** the state marks
  stay the row's first character past the indent and the guides, for `n`, `p`, `M-n` and
  `M-p`. They draw as marks.
- **[ADR 0229](0229-folding.md), the placeholder:** the ellipsis stays the placeholder's text
  and cells. It draws as a mark.
- **[ADR 0131](0131-an-orca-style-sessions-pane.md), the modelines' marks, and
  [ADR 0136](0136-issue-spaces.md), the session switches' rows (2026-12-07):** the marks stay
  their characters and faces, and draw as marks.

## Consequences

- Images and PDFs open as they do in the author's Emacs, and a transcript shows what tools
  returned.
- Faults in a decoder or a crafted file cost the helper, not the process that holds every
  buffer. The cost is about 1 ms a picture and one more executable to bundle and update.
- Two new crates, the decoders as new dependencies, and two new modules in `oso-platform`.
- The BlockMap's first slice comes in. Pixel row heights stay for later.
- PDF on Linux and Windows, the sandboxes there, annotations, links and the modeline's marks
  remain open (`open-questions.md`).

## Alternatives considered

- **Decoding in oso's process:**
  - ImageIO and PDFKit in process are the fastest, with no new dependency, but they put the
    C decoders behind FORCEDENTRY and BLASTPASS in the process that holds every buffer.
  - Rust decoders in process, on a worker thread, are memory-safe. But a crafted file can pin
    the thread with no way to stop it, and the helper costs only about 1 ms a picture.
  - Rejected for Q1.
- **Pipes for the pixels:** simpler, but they add 10–25% to a decode, against 3–7% for the
  shared mapping.
- **oso started again as its own helper, with a hidden flag:** no packaging change, but the
  decoders would be in oso's binary. Rejected for Q2.
- **ImageIO for every format on macOS:** it reads more formats, but it is C and macOS only.
  Rust decoders give the same result on every platform. Kept only for HEIC and TIFF (Q3).
- **PDF on Linux and Windows now:**
  - pdfium is a large C++ binary to ship and update.
  - A pure-Rust renderer (hayro) is young.
  - The person's `mutool` or `pdftoppm`, as doc-view uses, would depend on what is installed.
  - Deferred (Q4).
- **Marks from an icon font, or drawn by shaders:**
  - An icon font needs a font build step and a licence the deny list does not name.
  - Shaders need code for each shape.
  - SVGs through `resvg` are what Zed does, and the same crate reads SVG files (Q5).
- **Looping GIFs in the transcript, as the author's Emacs client does:** motion pulls the eye,
  and each loop is a timer. A still first frame was chosen (Q7).
