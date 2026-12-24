# 0351. How Markdown looks

- Status: Accepted (the author, 2026-12-24, through the orchestrator), with the answers to Q1 to Q9
  below; "Emphasis that cannot slant, as amended" (2026-12-24). Amended by 0354 (headings' sizes in a reply)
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
