# 0351. How Markdown looks

- Status: Accepted (the author, 2026-12-24, through the orchestrator), with the answers to Q1 to Q9
  below; "Emphasis that cannot slant, as amended" (2026-12-24); "The band in replies and descriptions, as
  amended" (2026-12-24). Amended by 0354 (headings' sizes in a reply)
- Date: 2026-12-24

## Context

In a Markdown file the marks and the words they mark have one colour. `**bold**` is yellow, stars
included, and not bold; `*italic*` is the same yellow. Headings are red, and only levels 1, 5 and 6
are bold. A fence of code is on the text's background. So the marks are as loud as the words, and
what Markdown says of the words is not seen.

Org ([ADR 0228](0228-org-mode-showing-org-files-and-tangling.md)) and a session's replies
([ADR 0165](0165-native-claude-sessions-the-route.md)) already draw bold and italic, each in its own colours.

What bounds the look:

- **No font slants Chinese, Japanese or Korean.** The system's fonts have a bold for them, but no
  italic, and oso synthesizes no style.
- **A mark must still be read** where it is typed, and be told from whitespace marks.
- **A review's two sides line up row by row,** and a band there means added, removed or changed.

## Decision

The look is the same in a Markdown file, in Org, in a session's replies and in a server's
description (Q6), but where this section says otherwise.

### Marks

- `#`, `*`, `_`, `~~`, backticks, fences with their info string, list and quote marks, thematic breaks, a
  link's brackets, a table's pipes and the row under its header are faint and regular (Q5).
- They have a palette name of their own, `FgMark`: `#7d8399` in `dark`, `#6f6d60` in `light` and
  `#b7b9c9` in `dusk`.
- Its floors are 4.5:1 where text is written (the background, the current line, a code band, a float
  and a card) and 3:1 on a review's bands. It is at least 0.05 in OKLab from the whitespace and wrap marks.

### Words

- **`**bold**`** is bold, in the text's colour.
- **`*italic*`** is italic, in the text's colour. A span holding a Chinese, Japanese or Korean
  letter, or a full-width form, keeps the yellow of `SynMarkup`, as nothing else would show it (Q1),
  and so does strong text inside it.
- **Looks add up:** emphasis in strong text is bold and italic, and code or a link in strong text or
  in a heading is bold. A mark takes none, and neither does code in a fence.
- **Inline code** has a string's colour, and no band (Q4). Org's `~code~` and `=verbatim=` take the
  colour that code has elsewhere (Q7).
- **A table's header row** is bold (Q9).
- A link's words and target, checkboxes, HTML and indented code stay as they are.

### Headings

- Every level is bold, in the text's colour (Q2).
- Level 1 stays 1.2 times larger. Level 2 is 1.1 times larger, in Markdown and in Org (Q8).
- A Markdown line is level 2 for its height if it starts with `##` and a blank, outside a fence. A
  line over `---` is bold but not larger: the same dashes end front matter and draw a rule, and a
  wrong guess would make a row jump.
- A review's sides have bold and italic, but no larger rows.

### Fenced code

- The lines of a fenced block have Org's band, `BgOrgBlock` (Q3), under the current line's.
- A fence that is not closed has none, so that typing one does not flash the rest of the file.
- A review's sides have none. In a float the band is a fill inside its content.

### Steps

1. The marks, words, headings' weight and tables in Markdown files, and in what shows their text: a
   review, a plan and `M-y`'s preview.
2. The band behind a file's fenced code.
3. Org, replies and descriptions: emphasis, bullets, Org's code.
4. The band in replies and descriptions.
5. A second scale of rows. Nothing visible changes.
6. Level 2 at 1.1, and line numbers on a heading's baseline.

Step 4 needs 2 and 3; step 6 needs 5.

- Erratum (2026-12-24, step 3): step 6 is level 2 alone. A scaled row's line number is on the row's
  baseline since ADR 0246's PR 6, and nothing of its §4 changes here.

### The author's answers

All of 2026-12-24.

- **Q1:** emphasis with a letter no font slants keeps the yellow.
- **Q2:** headings have the text's colour.
- **Q3:** the band is Org's.
- **Q4:** no band behind inline code.
- **Q5:** the marks are at about 5:1, not 7:1.
- **Q6:** Markdown, Org, replies and descriptions look alike.
- **Q7:** Org's code and verbatim text have the colour of code elsewhere.
- **Q8:** level 2 at 1.1 times, in Markdown and Org.
- **Q9:** a table's pipes are faint and its header row bold.

## Changes to accepted ADRs

Each passage stays in its ADR as written; what holds now follows it, from the step that builds it.

- [ADR 0089](0089-built-in-themes-switched-at-run-time.md): a mark of Markdown is held to 4.5:1 where text is
  written and 3:1 on a review's bands.
- [ADR 0111](0111-tree-sitter-highlighting.md), "The highlight classes": `Markup` is the marks alone.
  Strong text and emphasis have classes of their own, and `StrongHeading` is gone, as every
  `Heading` is bold.
- [ADR 0138](0138-language-servers.md): a description's fenced code has the band (step 4), and its
  text these looks (step 3).
- [ADR 0165](0165-native-claude-sessions-the-route.md), "The look: styles": more views than a transcript have
  styles, and a parser gives classes that have one (step 1). A reply's emphasis has the text's colour
  but where Q1 says otherwise, and its bullets are faint (step 3).
- [ADR 0228](0228-org-mode-showing-org-files-and-tangling.md): Org's emphasis, bullets, markers and code (step 3), "No band in
  Markdown fences" (step 2), and level 2's size (step 6).
- [ADR 0246](0246-variable-row-heights.md): "Weights" of PR 7, by which levels 2 to 4 were regular
  (step 1); "Which lines" of §6 and PR 7, "fits one scale" of PR 1 and PR 6's `Goal::Scaled`, as there
  are two scales (steps 5 and 6); and §4's place of a scaled line's number (step 6).

## Consequences

- What is written stands out from how it is marked, and the four places read alike.
- Bold and italic no longer need a colour, so yellow means one thing: emphasis that cannot slant.
- A row draws at most 8 styled stretches, as in Org: a line with more has its last ones regular.
- A font with no italic shows emphasis only by its faint stars.
- A row 1.1 times larger costs a second scale through the wrap map, the renderer and the restart, the
  dearest step for the smallest effect. It comes last.

## Alternatives considered

- **All emphasis in yellow:** it needs no new class and covers fonts with no italic, but keeps a
  colour where the slant says it.
- **Emphasis always in the text's colour:** Japanese emphasis would show only by its stars, and not at
  all in a reply, which hides them.
- **Headings in their red, bold:** in `dark` the red is within 0.05 in OKLab of an error's.
- **A bluer band:** it hides the cursor's line in `dark`, 0.004 from it.
- **A band behind inline code:** its colour says it, and each span would be a rectangle in its row.
- **Marks at 7:1:** too near the words.
- **Hiding the marks:** the text on screen would not be the text in the file.
- **Markdown files only:** the same words would look different in a reply.

## Emphasis that cannot slant, as amended

Amended on 2026-12-24, by the author, after step 1. In `light` its yellow, `#504f2e`, was hard to
tell from the text.

- **In `light` it is an amber, `#6d4802`.** The author chose it by eye, from real captures of the old
  yellow, a stronger one (`#575102`) and this.
- It keeps the contrast floors: 7:1 on the background, the current line, a code band and a float. It is
  0.059 in OKLab from an escape's colour, where text of its kind keeps 0.10. That is an exception, by
  name, in the theme's test: emphasis is in prose, where an escape seldom is.
- Its palette name is `SynEmphasis`, as `SynMarkup` colours no mark since step 1. Until step 3, Org's
  slanted emphasis has this colour too.
- **A reply's emphasis keeps `#504f2e`,** as `FgReplyEmphasis`: a reply holds others' text, which is
  held to 0.10 from an escape's colour. Whether it takes the amber is for step 3.
- **Emphasis inside strong text** with no blank before its star was misread after a Chinese, Japanese
  or Korean letter or a full-width mark, and the strong text was lost. The inline grammar is now
  given commas for the letter before such a star, as many bytes. After a letter right behind the
  strong text's own stars it is still misread.

## Step 3, as built

Built on 2026-12-24.

- **Emphasis** in Org, in a reply and in a server's description is italic in the text's colour, and
  keeps a colour where it holds a letter no font slants: `oso_core::syntax::is_upright` is the one
  rule. The class is `PlainEmphasis` in all of them.
- **A reply's emphasis that no font slants stays `#504f2e` in `light`** (the author, 2026-12-24), not
  Markdown's amber, which is too near an escape's colour for others' text.
- **In a reply looks do not add up:** strong text inside emphasis is bold alone, as in ADR 0165. In a
  font with no italic, a reply's plain emphasis cannot be told, as its stars are hidden.
- **Bullets, a list's numbers, a quote's bar and a rule** in a reply are in `FgMark`, and so are Org's
  bullets and rules.
- **Org's marks** (`OrgMeta`: stars, emphasis's marks, brackets, `#+` lines) are in `FgMark` too, with
  a mark's floors: 4.5:1 where text is written and 3:1 on a review's bands. A heading's `DONE` and tags
  stay in a prompt's colour, as they are words.
- **The value of a `#+` line that a person reads** is in the text's colour, and only its key is faint:
  `SUBTITLE`, `AUTHOR`, `EMAIL`, `DATE`, `DESCRIPTION` and `CAPTION`. A title's keeps its own colour.
  Any other line is a setting or a block's delimiter, and faint whole. Org gives the first four and
  the title's value a colour of their own.
- **Org's `~code~` and `=verbatim=`** have the colour of a reply's inline code, `FgInlineCode`: a
  string's in `dark` and `light`, but not in `dusk`, where a string is in the text's colour, so
  that code would not show once its marks are hidden. In `dark` and `light` code in an Org table has
  the table's own colour, and only its marks tell it.
- **Org's headings** keep the colours and weights of ADR 0228 and ADR 0246: "Headings" above holds for
  Markdown, and for Org only in level 2's size.

## The band in replies and descriptions, as amended

Amended on 2026-12-24, by the author, before step 4. "Fenced code" above holds for files. In a
session's replies and in a server's description:

- **A description's band is the editor's own background, `BgMain`,** not Org's band. A float has a
  background of its own, and in `light` Org's band is 0.013 in OKLab from it, where a band is to be at
  least 0.02 lighter or darker. `BgMain` is 0.033 to 0.055 from a float's in the three themes. A
  reply's band stays Org's, `BgOrgBlock`.
- **A block that is not closed has the band too, line by line.** A reply grows only at its end, so no
  text below an open fence can flash, and what an open fence holds is drawn as code already. Files
  stay as they are.
- **The band goes from the code's first column** to where the text ends: a reply's to the width its
  rows wrap at, as the band of the person's message does
  ([ADR 0327](0327-how-a-conversation-reads.md)), and a description's to the edge of
  the float's content. The empty lines of the code have it, and the empty rows around the block do not.
- **None** behind inline code, indented code, a table, or a fence that is drawn as written: in a
  quote, after a bullet, or with a long info string.

## Step 4, as built

Built on 2026-12-25.

- **A reply's code is known by its line breaks.** `render` and `markdown::lay` give the break of a line
  of a fence's code the class code has, `SessionCode`; no other break has a class, whatever Claude
  writes. An empty line of the code has it too, for which the walk of a reply's lines gives a piece
  with no text. A break draws nothing, and a copy and a search do not read it.
- **`TranscriptFills` fills the band** in `OrgBlock`, under the current line's, a search's matches and
  the region. With `global-font-lock-mode` off there is none, as there are no bars.
- **A description keeps where its code is** beside its text, as its last line has no break. Its band is
  a fill of `Face::Text`, whose background is `BgMain`, and code keeps its colours on it.
- **`TranscriptFills` reads `Screen::in_view`,** so that a window whose rows are shorter than a cell has
  all that is behind its last rows too.
- **Cost,** in a release build, for a window of 102 rows, a frame: 46 µs where it was 30 with prose, 71
  where it was 36 with code, and 75 where it was 53 with tools' rows. With a block of 6 pixels below
  each line of code, 57 µs for 177 rows, where it was 16 for the 102 it then read.
