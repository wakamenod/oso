# 0355. Marks that say how, and icons that say what

- Status: Accepted (the author, 2026-12-25, from pictures), amended the same day by 0301 (a message's mark) and by
  0356 (Java's icon) and 0359 (Kotlin's icon), and on 2027-01-01 (a fifth place, directory listings; "Seven more languages, as amended")
- Date: 2026-12-25

## Context

oso draws its marks as images from one set of thin outlines (ADR 0231). The author asked for marks that look designed
for oso, and compared whole screens in several looks.

- **Where icons are matters more than how they are drawn.** New state marks alone changed little. An icon beside each
  file changed much: files are told apart before their names are read.
- **Git status and the lists are almost only text.**
- ***Spaces* has its marks and colours already.** A folder on each space said the same thing ten times.

## Decision

The author decided the points marked so, on 2026-12-25, from pictures and through the orchestrator.

### Two families

1. **A mark that says how something is going is an outline, from Material Design Icons or Octicons** (the author). It is
   the same everywhere a state shows: *Spaces*, the header, a session switch and a transcript. So no state has
   two marks. *Spaces* has no folder icons (the author).
2. **An icon that says what something is, is solid** (the author): files, tools and Git. A
   file's language has its own logo, from Devicon, and TOML has Nerd Fonts' shape. A directory, a web page, a terminal,
   a session, a list, a document and a settings file have shapes drawn for oso.

| State | Mark |
|---|---|
| needs the person | triangle with `!` |
| failed: a session, a call or a turn | octagon with a cross |
| a message that says something failed | circle with `!` (amended, the author, 2026-12-25; ADR 0301) |
| working, still or turning | two arrows in a circle |
| ready for review | pull request |
| done | bell |
| idle | cup |
| stopped | square in a circle |
| a turn's end | check in a circle |

The author chose the two arrows and the circled square last. Earlier the same day the author had agreed to a ring for
working and a small square for stopped, with another look for *Spaces*. **This choice reverses that one.**

Fold chevrons stay as they are.

### Where icons go

The author chose four places, a pull request each, and sees each before the next:

1. `C-x b`, `C-x k`, `C-x C-f` and `C-x C-w`
2. the pane header
3. Git status
4. the transcript

A fifth was added on 2027-01-01 (the author): directory listings ([ADR 0134](0134-a-directory-editor.md)).

### In a list

- **Every row has an icon.** A file's is found from its name, as its mode is (`Mode::for_path`), and never from what it
  holds. So a script with no extension has a document's.
- **A kind that is not a file never takes an icon from its name.** So a page called `main.rs` has a web page's.
- **A file of no language told apart has a document,** in the annotation's quiet colour. A Makefile and a Justfile have
  a settings file's.
- **LaTeX has a document too.** Its logo is a word in thin letters, which cannot be read at 12 pixels.
- **`C-x C-r` and `C-x p f` have the same icons** (the author, 2026-12-26), in the same column, though each of their rows
  is a file. The icon says the file's language there.
- **An icon costs the rows shown, not the list.** A row keeps its kind in two bytes that it has already, and its icon is
  found from its name as it is drawn, so that `C-x p f` can list 100,000 files.
- **A session's mark in `C-c a b` and `C-c a l` has two blanks after it,** as an icon has. With one, as ADR 0136 had it,
  the picture touched the name.
- **With `[ui] marks = "text"` there is no icon and no room for one,** as ADR 0330 says. The words say the kind, and a
  file's name says its language.

### Colours

Eight faces, `IconRed` to `IconMagenta`, are for icons alone. Each is read at 4.5:1 on a list, on its selected row, on
the text's background and on the current line, in every theme. A colour is a second sign, never the only one: icons of
one colour differ in shape.

### Other marks

- **A turn's end has a quiet check only where its row already has words** (the author): above the composer, and on a
  transcript's row that says something.
- **`●` loses three of its meanings** (the author). A running conversation in the search and running checks take the
  working mark, and comments not sent take a pencil.
- **The questions' arrow is a solid dart in the accent colour** (the author). It is built apart from this ADR.

### Outside material

The author approved SVG files of only the shapes used, from Devicon (MIT), Nerd Fonts (MIT, the TOML shape alone),
Material Design Icons (Apache 2.0) and Octicons (MIT). No font and no crate is added. Each file is as its project
released it, and `crates/oso-render/third-party.md` lists it with its version and licence. A language's logo is its
owner's trademark, and oso uses it only to name the language.

### Drawing

- **An icon is drawn on its own grid.** Its blank border is kept, so that icons keep their sizes beside one another, and
  its square has an even number of pixels. Marks from the older set are still drawn as large as their paths allow.
  A state's mark is drawn on its own grid too, and the two arrows are of one size, still or turning, so that none
  presses on the icon beside it. The bell, the cup, the pull request and the circled square are from the same sets as the
  octagon and the arrows, and as large (the author, 2026-12-26). The triangle alone fills its square, so that what needs
  the person is the largest.
- **An icon has a character of Unicode's private use** that stands for it in a row. In a list it is only drawn, never
  read.
- **In Git status and in the transcript an icon is drawn over blanks.** The text holds three blanks, and oso's code names the first of them
  with an icon and a colour. The icon takes two cells, and the third parts it from the words. So copying gives blanks,
  a search finds no odd character, and no character of a file's name ever draws as an icon.

### Git status, as built

The author chose the bar, the headings and the column on 2026-12-25, from pictures of four drawings.

- **Each part of a status has an icon:** the branch checked out, unmerged paths, untracked files, unstaged changes,
  staged changes, stashes, commits not pushed, commits not pulled, and recent commits. The nine are drawn for oso, in one
  style. An icon grows with its heading, which is 1.2 times larger (ADR 0354).
- **A file has the icon and the colour that it has in the lists.**
- **The numbers stand in one column** (the author), past the longest path of all sections, each side right-aligned. They
  fit the narrowest window that shows the status. A row whose path is too long for them there is the exception: its
  numbers follow its path, as before, it has no bar, and the other rows keep the column (the author). A path is never
  cut. The column stays where it is, while it is wide enough and fits, so that staging a file does not move it.
- **A slim bar past the numbers says how large a change is** (the author): 12 cells at most, 5 points high, with round
  ends. The part added is filled and the part removed is an outline, so that the two differ without their colours. Its
  length is on a square-root scale against the largest change of the status, so that one line still shows beside
  thousands.
- **A heading has its numbers alone** (the author), and so have a binary file, an untracked one and one with no line
  changed. A window without room for a whole bar has none.
- **With `[ui] marks = "text"` there are no icons, no blanks for them and no bars.** The numbers keep their column.
- **At most 256 parts of bars are in a frame,** 128 rows with both parts, so that a float always has the room for its
  frame. Rows past that keep their numbers and lose the bar.

### The transcript, as built

The author chose the third of three drawings on 2026-12-25.

- **Each tool has an icon** in the colour of what it does. Reading has a document, a command a terminal and the web a
  web page. Writing, searching, an agent, tasks and any other tool have shapes drawn for oso.
- **There is no tint behind it** (the author). ADR 0165's chip goes.
- **A path to one file has that file's icon before it** (the author), in the colour that it has in the lists. This is for
  a call that reads or changes one file. A row of several calls has none, and neither has a search, whose path may be a
  directory's.
- **A call that failed has the octagon, and a call or thinking under way has the two arrows.** Both are drawn in place of
  the row's `✗` and `…`, which stay in the text. They are the same pictures as in *Spaces*, so those two marks and the
  spinner change there too.
- **A mark of what runs turns** (the author, 2026-12-25, from a film of it), in step with the mark above the composer and
  those in *Spaces*. This is the mark of a call, of a row of several calls while one of them runs, and of a thought, a
  subagent's and a folded one's too.
- **The mark above the composer is the two arrows too** (the author, 2026-12-26), as large as in *Spaces* and with a blank
  more after it, so that no place draws what runs in another shape. With `[ui] marks = "text"` it is the dots.
- **So is the mark of an update of oso's,** in the header or on the modeline, while one is looked for, checked or
  installed (the author, 2026-12-26). It keeps the colour that it had in each.
- **It stands still when oso cannot say that the call runs:** while a request of that conversation waits for the person
  (the author), as a call beside one that waits may not have started; while the turn is being interrupted or the conversation
  compacted; and in a session that has stopped. `[sessions] spinner = false` and `[ui] marks = "text"` keep it still too.
- **Only the picture turns.** The text stays as it is, and a step shapes no row again. No step is drawn while no such mark
  is in view or oso's window is hidden.
- **A tool's name is one cell further right,** and a thought's name with it. A file's path is three cells further right.
- **With `[ui] marks = "text"` a tool has its character, and a path has no blanks before it.** Another setting draws the
  rows of calls and of thinking again.
- **oso keeps the places of a row's icons with the row.** A frame looks up only the rows in view.
- **The marks of messages that are being sent stay characters for now.**

### Directory listings, as built

The author decided the points marked so, on 2027-01-01, from pictures of three places for the icon.

- **A row's icon is right before its name, in the colour it has in the lists** (the author). It is drawn over three
  blanks, as in Git status.
- **`.` and `..` have a folder too** (the author), as a directory and a link to one have.
- **A program of no known language has a document** (the author). Its name's colour says that it runs.
- **Icons stay in narrow windows** (the author), with the details shown too.
- **Any other row has its file's icon by its own name,** a link's too. A pipe, a socket or a device has the quiet
  document, whatever its name.
- **The icon comes from the row table,** never from the text. So while names are edited it stays that of the file
  listed.
- **A window keeps the icons of whole blocks of 256 lines** around its rows, as a new list of icons has the renderer
  shape a window's rows again. So scrolling by a line shapes no more rows than before, in a listing of 100,000 too.
- **With `[ui] marks = "text"` there are no icons and no blanks for them.** A change of the setting lists the open
  listings again.

### The pane header, as built

"(The author)" marks what the author chose on 2026-12-25, before the build. A choice made from pictures of the built
header has its date, 2026-12-26.

- **The icon of what a window shows is before its name,** the same as in the lists, in colour and as large as the name (the
  author). The order is the state's mark, the icon, the name, the mode (the author).
- **In a narrow window** the right group and the mode go first, as before. Then the name is cut, and the icon stays (the
  author). An icon with the blanks after it takes three cells.
- **There is no folder at the right,** by the project's name (the author).
- **An orange icon has a lighter orange on the selected window's pill in `dark`:** the lists' has 3.9:1 there,
  and this one 4.7:1 (the author, 2026-12-26). The other colours, and the other themes, hold 4.5:1 as they are. A test
  holds each pair.
- **A git status has the branch,** in the header and in the lists, where it had the list's icon (the author, 2026-12-26).
- **A web page has the globe** (the author, 2026-12-26), before the word that says whether the page is secure and as large
  as that word. In a narrow window the space's name goes first, as before, then the end of the address, the title and the
  smaller words at the right. The globe goes just before the site would, and the word stays (ADR 0328).
- ***Spaces* has a session's icon** (the author, 2026-12-26), in the header and in the lists.
- **With `[ui] marks = "text"` there is none.**

## Seven more languages, as amended

Amended on 2027-01-01. The author chose these by pictures, as seven kinds of files get modes. Each icon comes with its mode.

| Files | Icon | From |
|---|---|---|
| `.env` ([ADR 0385](0385-names-of-files-that-may-hold-secrets.md)) | a key, yellow | drawn for oso |
| SCSS | CSS's logo, magenta | Devicon, as CSS's |
| Terraform | its logo, magenta | Devicon |
| GraphQL | a hexagon with its six corners, magenta: its logo's lines are too thin at the size of a letter | drawn for oso |
| C# | its logo, magenta | Devicon |
| Perl | its logo, blue | Devicon |
| LaTeX | a sigma, green, in place of the document | drawn for oso |

The logos are of Devicon 2.18.0 (MIT), as the others.

## Changes to accepted ADRs

What each says of these points holds no more:

- **[ADR 0231](0231-images-and-pdfs.md), "Step 2, as built":** Lucide's icons for the states, and `play` for a working
  session that stands still. The bell, the cup, the pull request and the
  circled square stay as pictures, from Material Design Icons and Octicons. "A mark fills its cell's square" does not hold for icons.
- **[ADR 0300](0300-a-pane-header-in-place-of-the-modeline.md), "No icon font" and question 7:** the header gets icons.
  There is still no icon font.
- **[ADR 0314](0314-what-the-pane-header-shows-beyond-0300.md), "No icons":** the same.
- **[ADR 0328](0328-a-web-pages-window-has-a-header-row.md), "The row is always there" and "What a narrow row drops":** the
  globe is in the pill, and goes between the zoom and the site.
- **[ADR 0330](0330-rows-that-pick-a-file-or-a-buffer.md), "Marks":** "a plain file has none", the annotation's face, the
  five icons of Lucide, "the headers keep no icons", and that the lists of `C-x C-r` and `C-x p f` have no mark.
- **[ADR 0136](0136-issue-spaces.md), "Session switches, as amended":** the mark is three cells before the texts where it
  is a picture, not two.
- **[ADR 0127](0127-source-control-and-github.md), "Step 1a: the status buffer":** a row is no longer only its letter, its
  path and its counts, two blanks apart. Icons, the column and the bar are added, as "Git status, as built" says.
- **[ADR 0134](0134-a-directory-editor.md), "No icons in step 1" and "File-type icons once oso has a font setting":**
  listings have icons, and need no font.
- **[ADR 0165](0165-native-claude-sessions-the-route.md), "The rows' colours, as built":** the badge's characters, where
  marks are pictures, and the chip behind them.
- **[ADR 0354](0354-strength-weight-and-size-of-osos-own-text.md), "A tool's name and what tells it from a reply":** "the
  badge on its chip". What still tells the two apart is in its "No chip behind a tool's icon, as amended".
- **[ADR 0304](0304-the-composers-top-edge-says-what-the-session-is-doing.md), "Changes to accepted ADRs":** "the session's
  one spinner", and the static marks of the transcript's rows. The mark above the composer draws as the two arrows.
- **[ADR 0212](0212-a-dist-updates-itself.md), "As built (the header says how far an update is, 2026-12-23)":** the `⠹` of its
  examples draws as the two arrows, a cell further from the words.
- **[ADR 0327](0327-how-a-conversation-reads.md), "A folded thought's first line, as amended":** two blank cells.
- **[ADR 0301](0301-errors-that-look-like-errors-and-messages-as-toasts.md):** an error's mark and a failed session's are
  one. Amended by the author, 2026-12-25: they are two again. A message's mark says "look here", and a failed session's how it
  ended.

## Consequences

- A file is found by its shape and colour before its name.
- The few rows that are not files stand out less than under ADR 0330, as every row has an icon now.
- Colour comes back to places ADR 0354 made quiet. It is on icons alone, not on text.
- `oso-render`'s public API gains `Icon`, and nine faces. No new crate, crate edge or public trait.
- In Git status too, it gains nine icons, and what a view draws over its blanks: icons and bars.
- In the transcript, it gains five icons, which of a view's marks turn, and the step that they show.
- A conversation scrolled up, whose composer is out of view, draws 8 frames a second while a mark that turns is in view.
- A new language needs a file, a row in `third-party.md` and a colour, or it has a document.

## Alternatives considered

- **New solid marks for states and nothing more:** the author found it unremarkable.
- **One outside set for everything:** its thin places and files are weak at scale 1.
- **oso's own shapes for files too:** they say "code" or "settings", and not which language.
- **A ring for working and a small square for stopped:** the ring is clearer as it turns and at scale 1, but both are
  heavier or lighter than the outlines beside them.
- **Five squares for a change's size, a bar from a middle line, or a strip of where a file changes:** squares say little
  of size, the middle line takes twice the room, and the strip needs every file's hunks, which the status does not read.
- **An icon's character in Git status's text:** copying a row would give a character that nothing else can show.
- **The tint kept behind a tool's icon,** with or without a file's icon: the author chose the icons alone.
- **An icon font:** a dependency of megabytes for some thirty shapes.
