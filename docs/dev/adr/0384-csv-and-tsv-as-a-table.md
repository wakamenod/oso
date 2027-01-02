# 0384. CSV and TSV as a table

- Status: Accepted (the author, 2027-01-01), with the answers to Q1 to Q3 below. Steps 1 to 6 built.
- Date: 2027-01-01

## Context

The author asked on 2027-01-01 for CSV and TSV files shown as a table, with no hurry, and added as an idea that the same table could show
what a query returns. A `.csv` file opens in Fundamental mode today.

What files hold:

- **RFC 4180:** commas, a `"` around a field that holds a comma, a quote or a line break, and `""` for a quote in one. Blanks belong to the
  field. Each line *should* have as many fields as the others.
- **TSV,** as IANA has it, knows no quotes: a field holds no tab and no line break. Spreadsheets write quotes in it all the same.
- **Real files** also have semicolons and bars, rows of other lengths, no row of names, a first line `sep=;`, and encodings other than UTF-8.

## Decision

### The look (Q1)

**The text stays, and the columns are aligned on the screen alone** (the author). The blanks that align them are in no buffer: a run in the fold
layer beside inlay hints ([ADR 0369](0369-inlay-hints.md)), which only the view that draws has. Editing, undo, search, several cursors and saving
work on the file's text as they are. **No byte of a file changes by showing it.**

- The first row names the columns. It is bold, and stays at the window's top as the rows scroll.
- Numbers go to the right of their column.
- **A field wider than 40 cells is cut with `…`** (Q2, the author). It opens by `RET`, and as one types in it or a search goes to what is hidden in it. It then goes on below itself in
  its own 40 cells, and the rows beneath move down (the author, 2027-01-01, in place of "whole at the cursor", by which a row would move at each step of the cursor).
- The same display serves any text in columns, such as a command's output.

### The mode

- **`Mode::Csv`,** `CSV` in the header and `csv` in the configuration, for `.csv`, `.tsv` and `.tab`. `csv-mode` sets it by hand (reach `Look`).
- **A save writes the text as it is,** every save alike: it cleans no blanks, reindents nothing, asks no server to format and adds no end to the last
  line, whatever `[save]` says. So does a write under a new name that gives CSV mode. A blank is the field's, and a tab at a line's end parts an empty one;
  so none is marked as stray either.
- **The icon** is a table with its row of names filled, drawn for oso, in green (the author, 2027-01-01, from four shapes).
- **`RET`** opens or cuts the field at the cursor where it is too wide. Elsewhere it breaks the line, and neither drops the blanks at the cursor nor indents. `C-j` breaks a line in any field.
- **`TAB` and `S-TAB`** go to the next field and the one before, over the rows' ends, to where its text starts, inside its quotes. They never change the text. Where no
  separator is known `TAB` indents, as in Fundamental mode.
- **A tab is typed** with `M-i` (`tab-to-tab-stop`) where tabs part the fields.
- **The header says the column** at the cursor: its name, its number and how many the first row has, as `売上 (5/6)`.
- **`csv-copy-column`** (`C-c M-w`, reach `Look` as `M-w`) copies the column's values, a line each, without its name and the quotes around them.
- **A `"`** brings its closer only at a field's start, and steps over it there. Elsewhere it goes in alone, in `5" pipe` and anywhere in a quoted field, one of several lines too, so that the
  keys of a right field typed in full give that field. The fields are followed from the text's start, or past 64 KiB from the line's ([ADR 0218](0218-brackets-and-quotes-typed-in-pairs.md)).

### The separator

A comma, a semicolon, a tab or a bar. It is the first of:

1. what `csv-set-separator` chose for this buffer, none included (reach `Look`);
2. a tab for `.tsv` and `.tab`;
3. the one a first line `sep=;` names, which is then no row;
4. the one that gives most of the first 20 rows, **the very first among them,** the same number of fields, two at least. At most 64 KiB are read. Most of
   them is more than half; where most commas have a blank or the line's end after them, as in sentences, it is three in four (since step 3). Where
   two fit as well, a tab goes before a semicolon, a bar and a comma, as commas stand in numbers and sentences of other files;
5. none: a list of one column, or prose. The text then shows as written.

- **The header says it where it is no comma:** `CSV[tab]`, `CSV[no separator]`.
- It is guessed once the text is in, and again at an edit only while none is known and the text has at most 4 KiB.
- **A wrong guess only draws badly,** and one command mends it. [ADR 0348](0348-sql.md) guesses no dialect, as a wrong one reports errors in right code.
- **The first row names the columns** until `csv-toggle-header` says that it does not (reach `Look`).

### The reader

**`oso_core::csv`,** a new module beside `sql`, reads a line from the state the line before left, as the other line readers do. The state is two
bytes, no byte is read twice, and nothing looks past the line. A quote that is never closed takes the rest of the text as one field, as it does in any reader, and
costs no more.

- **A `"` opens a field only at its start.** Elsewhere it is a character, as in `5" pipe`. What follows a closing quote is the field's.
- **A number** is an amount: `12`, `-3.5`, `1,234`, `12%`, `1e-6`. `007`, a telephone number and a date are none. Between semicolons, which
  are for numbers with a comma for the point, `0,5` is one too.
- **The colours:** the row of names in bold, numbers as constants, separators and the quotes around fields faint.
- **Fences and Org blocks** named `csv` and `tsv` have them too.

### Large files

- **Only what windows show is coloured,** and 64 KiB above and below it. The reader keeps a state every 4 KiB, but the colours of a whole file are a run for
  each separator and would take most of the memory.
- **After a jump far away** the text shows plain until the worker has painted it. The region, search marks, cursors and the current line are worked out from the text at each
  frame, and are there at once.
- **The limit is 64 MiB,** where other languages have 12 ([ADR 0111](0111-tree-sitter-highlighting.md)): that one is for the memory of trees. The
  measurements are under "As built".
- A text with a line over 16 KiB stays plain, as in every language.

### Shift_JIS and EUC-JP (Q3)

**They are readable first, and saved later** (the author): before this, oso opened such a file read-only, each byte as `\xNN` ([ADR
0022](0022-text-buffer-and-file-loading.md)). It is a step of its own, for every file. `encoding_rs` is in `oso-core` already.

The author, 2027-01-02: oso opens a file as the encoding it takes it for and the header says so; `C-x RET r` chooses another, as in Emacs; and a
search of a project's files finds words in them too, in the same step.

### Safety

- A buffer that may hold secrets has no separator, no colours, no table and no job. Its header says `CSV` and nothing of its text.
- oso evaluates nothing in a field: `=1+1` is text.
- Agents read the text as it is in the file, never the padding. What they are told of a window's header leaves the column's name out, as it is the file's words and not oso's.

## Steps

Each is one pull request, with its docs.

| # | What |
|---|---|
| 1 | The mode, the separator, the reader, the colours, the icon |
| 2 | Moving by cell, the column's name in the header, copying a column |
| 3 | The columns aligned, numbers to the right, `C-n` in a column, `C-c C-c` for the text as written |
| 4 | The row of names stays at the top |
| 5 | Long fields cut: first the cut, and then the open field in its own 40 cells |
| 6 | `C-c '` edits one field, and puts its quotes right |
| 7 | Sorting and filtering, in a read-only buffer of their own: the file keeps its order |
| 8 | Shift_JIS and EUC-JP read, in every file |
| 9 | A command's output as a table |

## Answers

Each by the author, 2027-01-01, through the coordinator.

| Question | Chosen |
|---|---|
| Q1: the look? | Aligned on the screen alone |
| Q2: long fields? | Cut at 40 cells, whole at the cursor; then, the same day: open by `RET`, broken over lines in the field's own width |
| Q3: Shift_JIS? | Read first, saved later |

Not chosen: a colour for each column with nothing aligned, and a separate read-only table (Q1); fields never cut (Q2); reading and saving at once, or
neither for now (Q3).

## Changes to accepted ADRs

- **[ADR 0022](0022-text-buffer-and-file-loading.md):** files in Shift_JIS and EUC-JP are read, as text and read-only.
- **[ADR 0111](0111-tree-sitter-highlighting.md):** the size limit, and that a text is highlighted whole, do not hold for CSV.
- **[ADR 0113](0113-query-replace-keyboard-macros-and-whitespace-cleanup.md):** a save cleans no whitespace in CSV mode. `delete-trailing-whitespace` does, as the person asks for it.
- **[ADR 0030](0030-m2-editing-commands.md), [ADR 0216](0216-reindent-on-save.md) and [ADR 0343](0343-dart-and-flutter.md):** nor does it add a final newline, reindent or format there.
- **[ADR 0369](0369-inlay-hints.md):** a third kind of run, padding, beside its hints.
- **[ADR 0057](0057-frame-layout.md) and [ADR 0300](0300-a-pane-header-in-place-of-the-modeline.md):** the names of a table's columns may take the first row of a window's text.
- **[ADR 0097](0097-visual-aids.md):** blanks at a line's end get no fill there.
- **[ADR 0218](0218-brackets-and-quotes-typed-in-pairs.md):** a `"` pairs there only at a field's start.

## Consequences

- Files in columns can be read as tables and edited as text, with nothing to set.
- The quotes of a field stay in view, faint, and a field with a line break takes several rows.
- Prose in a `.csv` file whose first lines happen to have as many commas each looks like a table until `csv-set-separator` says `none`.
- A line that scrolls in faster than the worker paints shows plain for a moment.

## Alternatives considered

- **A separate read-only table:** it looks best, but cannot be edited, is old once the file changes, and holds a second, longer text. Sorting and
  filtering make one, where no aligned file could do it.
- **A colour for each column:** cheap, but nothing can be compared down a column.
- **A tree-sitter grammar:** a tree of tens of times the text, and C, for what two bytes of state do.
- **A comma wherever a guess finds nothing:** prose would get a table's look.

## As built

### Step 1

- **`Language::Csv` holds the form,** the separator and whether the first row names the columns, so that another separator is another language to the
  worker, and starts from nothing.
- **Measured** on an M-series Mac in the release profile, the middle of three runs, all of it on the worker. Files of plain rows have their first
  colours after 16 ms at 12 MiB, 63 at 50, 80 at 64 and 126 at 100, and hold about 2 MiB. Painted whole, 50 MiB would take 350 ms and 375 MiB. Beside
  it, 11 MiB painted whole take 78 ms, where the SQL reader takes 199.
- **Crafted files cost little more:** 64 MiB behind a quote that is never closed take 62 ms, 64 MiB of quotes 36, and 64 MiB of lines of 16 KiB 111.
- **At 64 MiB** a far jump is coloured after 0.9 ms and a key after 0.05. A quote typed in the middle, which turns over all that follows, takes 50.
- **The look for a line over 16 KiB** ([ADR 0147](0147-highlighting-go-typescript-and-javascript.md)) is not cut into slices, and made the first one 24 ms at 64 MiB and 35 at 100, where 20 is the
  most by design. It now reads only what comes before the first line break of each chunk of the text and after its last, in every language, and no
  slice was over 21.

### Step 2

- **One reader of fields** (`oso_core::csv`'s `Cells`) serves the moving, the header and the copying. It runs on the UI thread, so what it reads is bounded: 4 MiB a command
  across all its cursors, and 128 KiB for the header.
- **A row is found from the text's start,** or past 64 KiB from its line's. So far down a file, a line that starts inside a quoted field is read as a row of its own: the
  header may then name another column, until the worker tells it where rows start.
- **Files over 4 MiB** have no copying of a column yet: it would read all of the text on the UI thread.

### Step 3

- **Padding is a third kind of run** in the map that holds inlay hints ([ADR 0369](0369-inlay-hints.md)): blank cells in the drawn view alone. Motion, search, copying, saving
  and what agents read go by the text, which has none. Unlike a hint it shows on a cursor's line and at a line's very start, for a first column of numbers.
- **The separator is drawn as `│`** in its own cell, in a TSV too, where each field is padded up to one cell before a tab stop.
- **It is made on the UI thread,** for the lines in view and 4 around them, before a cursor is followed and before a frame is drawn. So a typed key shows lined up at once.
  Only lines new in view or edited are read; the others again only where one of them makes a column wider, or a quote or a line break changes how they are read.
- **Measured** in the release profile in a window of 50 rows, the middle and the 99th percentile of 200: with 7 fields a row a key takes 0.01 ms (0.17) and a far jump 0.16
  (0.18); with 64 fields 0.04 (2.37) and 1.89 (2.07). Reading the rows to draw them takes 0.20 and 1.33.
- **How wide a column is, and whether it is numbers,** is measured once over the whole text on a thread of its own, `oso-tables`, in
  59 ms for 12 MiB and 306 for 64. Until then the lines in view say it.
- **Columns do not jump:** after the measure a column only gets wider, when a line that shows has a wider field, and a column of numbers stays one. A text read anew, another
  separator, and `C-c C-c` twice measure afresh. A column first filled after the measure is at the left until then.
- **A column is at most 40 cells wide.** Step 5 cuts a wider field.
- **A cursor at a field's end** shows right after its text, before the blanks. `C-n` and `C-p` go by the column as it shows.
- **Files do not wrap unless asked to,** so a CSV opens as a table. Where its lines wrap, by `C-x x t`, the text shows as written. `C-c C-c` switches between the two.
- **Inlay hints never show in CSV mode.**
- **A guess is harder on prose** than in step 1, as a wrong one now draws lines in place of commas. Three rules were tried on 18 made texts and the 23 CSV files that came with
  the system and with packages on one Mac. Three in four everywhere lost 7 of 14 made tables and 3 of the 23 files: short tables with notes below, and exports that leave
  empty last fields out. Three in four only where commas are written as in sentences lost 1 and none, and took the same prose for none.

### Step 4

- **The names stay over the rows** once a window's view is past them: they take the first row of its text area, which starts a row lower then and is a row shorter. So what counts
  rows from the text area, as clicks, search marks, the region, paging and docks do, goes on as it is.
- **The names are the first row that is no blank line,** past a line that names the separator. They stay only once that row is past the top, in a table whose first row names
  the columns, and in a window with four rows of text at least. Each window has its own. Of a name with a line break the first line stays.
- **The names are on a faint band,** the ground of oso's own headers (the author, 2027-01-01, from pictures of three looks). It is behind them in the text too, so nothing changes as
  they begin to stay. Where the cursor is on their line, the band of the cursor's line covers it.
- **What shows moves by as many rows as asked:** where a scroll crosses the names, a row more goes by, as they take one from then on, and a row less on the way back. A top is always a
  whole row, as a table's rows are all one cell high.
- **The cursor never hides under them:** where it goes to their line, the view does.
- **They are that row of the buffer, drawn again** in its colours, its padding and its place sideways, with its line's number. A click on them does nothing, and no region or copy takes
  them in. Agents are given the rows of the text alone.

### Step 5, first part

- **The `…` is in the drawn view alone,** as the padding is: a third kind of run there, which hides the field's text from its 40th cell on, or from the 39th where a wide character does not fit. A
  field of 40 cells is whole. What reads the text has all of it: search, the region, copying, saving and agents, who are given what a cut hides with its row, up to 4 KiB of one field and 16 KiB in one answer of the screen, from its top row on. An edit that touches what
  a cut hides drops the cut at once, so that nothing written is hidden before the row is lined up again.
- **Each line of a field is cut by itself.** Numbers are cut at their end like the rest, and so is a name, in the row that stays too.
- **A cursor stands in a cut field without opening it,** at the `…` for a place past it. `C-n` and `C-p` go on from there by the cells past the cut, so that the way back ends where it began.
- **Each window has one open field at most,** the one that holds its first cursor. It closes as that cursor leaves it, and `C-n` and `C-p` leave it. With several cursors `RET` breaks the lines.
- **A hit in what is hidden** gives its colour to the `…`, and so does the region. A frame looks through 16 KiB of what one cut hides. Jump labels are given to what shows alone.

### Step 5, second part

- **An open field is broken into lines in its column's width,** by the rules of any text that wraps ([ADR 0100](0100-soft-wrap.md)): after blanks, and between Japanese characters. A line has 39 cells, and one
  blank may stand in the 40th. The rest of its row stays on its first line. The rows beneath move down, and no column moves. Where the window
  has no room for all that is before the field, its view goes aside as far as shows the field's column whole.
- **The lines after the first are rows of that window,** one cell high as the others, and of no other window on the buffer. There is no list of rows, whatever the file's size: one place and the
  starts of the field's lines say them all. So paging and scrolling count them, the view follows the cursor through a field that is taller than the window, and the step 4 rules stay.
- **The field is drawn over its row,** whose text has it cut still, from a view of the buffer's text that ends where the field does. So the cursor, the region, a search's hits, a click and what an
  input method composes are in the text itself. The line's number shows once, and the band of the cursor's line and the lines between the columns go over all its rows.
- **`C-n` and `C-p` go to the table's next row,** as motion goes by the lines of the text in wrapped text too.
- **Of a field with line breaks** only the line that holds the cursor opens. A field of more than 1,000 lines of its column stays cut: `C-c C-c` shows it.
- **With several cursors** none opens, as the others would be hidden under it. A jump gives no labels in an open field, as they would be under it too.
- **Not taken:** a block below the line (ADR 0250), which is the buffer's, so that each window on it would have the gap, and which makes a window keep a list of its rows.

### Step 6

- **As a Markdown code block** ([ADR 0286](0286-markdown-editing-headings-tables-and-code-blocks.md)): `C-c '` `csv-edit-field` (`Look`) opens the value of the field at the cursor in a buffer of no file,
  `*Field: NAME COLUMN (LINE)*`, whose long lines wrap. There `C-c '` `csv-field-exit` and `C-x C-s` `csv-field-save` (`Change`) write it back, and `C-c C-k` `csv-field-abort` (`Person`) drops it. Secrets, agents, undo,
  restarts and a source that changed meanwhile are as there: both keep their links in `editor/parts.rs`.
- **The buffer's name** has the column's name where the first row names the columns, or else `column N`. In a table withheld from agents it is always `column N`, as agents are told the names of
  buffers whose text they may not read, and a column's name is the file's text.
- **The value** is without the quotes around the field, and `""` in them is one `"`. One that did not change leaves the field byte for byte, odd quotes too. Any other gets quotes around it where it holds
  the separator, a `"` or a line break, or where the field had them; in TSV too, as spreadsheets write it. An empty value alone in its row gets them, as the row would else be a blank line.
- **Line breaks are never turned into others.** Typing puts in the value's first, or the file's for a value with none, so a `\r\n` in a file of `\n` stays, and the other way round.
- **Back in the table** the cursor is at its place in the value. A field that is cut is open if what was written changed it, as typing in it opens it, or if it was open before.
- **Refused:** a field whose quote is never closed, as no one can say where it ends; one over 1 MiB, or with bytes that are no text; a text read in no columns; and several cursors.

### Step 7

- **A table has one list,** `*Table: NAME*`: read-only, in CSV mode, drawn as the table is, and with its columns' widths. `C-c ^` `csv-sort` sorts by the column at the cursor and `C-c /` `csv-filter` asks for words; in the list
  `s` and `/` do. `RET` `csv-list-visit` goes to the row in the table, `g` `csv-list-again` reads the table anew, `o` opens a field that is cut, and `q` leaves. All are `Look`: none changes a file.
- **The author, 2027-01-02:** the list opens in the table's place; `↑` or `↓` stands at the name of the column and in the header, on the screen alone; the line numbers are the file's; and the keys. The header's line is the
  file's too. `M-g g` counts the list's own lines.
- **Sorting** goes up, down, and then back to the file's order. Rows that are equal keep the order of the two columns sorted by before. Empty fields go last both ways.
  - **Numbers by amount,** with all their digits, where more than half of a column's values are numbers and none is a code with a zero in front, as `007`. A percent is read as its number, and a decimal comma where a semicolon
    parts the fields. What is no number goes after them as text.
  - **Else as text,** each run of digits by amount (`file2`, `file10`), capitals as small letters, katakana as hiragana and full-width letters as half-width ones. Kanji go by their code, as no text says how a name is read.
- **Words** are all to be there, in any order and column; `!word` is not to be. `COLUMN:word` asks one column, `COLUMN=word` for the whole value, and `COLUMN>10`, `>=`, `<` and `<=` its amount. In the list, words join those
  before, and none bring all rows back.
- **From the text as it was read.** The list keeps that text, whose memory it shares with the table, and each list is made from it, so `s` and `/` go by the same rows. An edit, or a reload from disk, while the work goes on does not stop it or reach it. The header says once the table changed, and nothing moves until `g`.
- **Back to a row** goes through the edits made since, and only where the row is the same bytes. After a reload from disk, or 65,536 edits, no row leads back until `g`.
- **Off the UI thread,** on `oso-tables`, one at a time (`app/tables/lister.rs`). A new order, `C-g` and a killed list stop the work, which looks at whether to go on at most 40 ms apart in rows of common length. What the list
  showed stays until the new rows are there; a first one that fails or is stopped goes again.
- **Limits:** 64 MiB, as for the colours, and 4 million rows to sort, counted once the words are taken, so that a filter brings a larger file under it. Measured with a release build, the whole process's most memory, 97 MiB of it
  there before for the file:

  | Text | By | Time | Most memory |
  |---|---|---|---|
  | 4 million rows, 44 MiB | a number | 0.43 s | 470 MiB |
  | 4 million rows, 44 MiB | Japanese text | 0.85 s | 598 MiB |
  | 1.6 million rows, 64 MiB | Japanese text | 0.48 s | 563 MiB |
  | 11.4 million rows, 64 MiB | words alone | 0.38 s | 311 MiB |
  | one field of 64 MiB | it | 0.42 s | 692 MiB |

  Most of it goes again. What stays is the list's text, its display and 8 bytes a row.
- **Secrets and agents:** a buffer that may hold secrets is read in no columns, so it has no list. A list takes what keeps its table from agents. Its name says nothing of the text; the columns' names and the words are in the
  header alone.
- **A restart** leaves a list behind, as it does search results, and shows the table.

### Step 8, first part: opening

- **Finding out** (`decode.rs`, `decode/japanese.rs`). Up to a file's first byte that is not ASCII the three encodings read alike. From there on it is read as UTF-8 and shown at once, as before. Only where a byte is wrong within 64 KiB of that
  first one is the file held back until they are read, and then weighed as the other two; what was shown of it by then is taken back. What comes later changes nothing, so a file reads alike however it comes in.
  - **UTF-8 with a fault stays UTF-8:** where more characters are right in it than bytes are wrong.
  - **Ordinary Japanese** is asked for: of the characters, 60 % or more are kana, kanji of JIS's first level or full-width signs, in company, and at most 1 % of them are wrong. A lone kanji does not count, as `don’t` in Windows' Latin
    encoding has one in Shift_JIS. Half-width katakana count little, as EUC-JP read as Shift_JIS is full of them.
  - **EUC-JP needs a kana** among 200 characters, as Korean and Chinese files have all its kanji. So one with none is not taken for it.
  - A file with a NUL in its first 8 KB is binary, and is not weighed.
- **Measured** on 85,000 pieces of 1 to 2,000 lines, made of the system's own texts in 16 languages in their old encodings: none in UTF-8 was taken for another. Of the Japanese ones of 5 lines or more, 2 of 2,620 were missed, which then show
  as before; of single lines, 7 % in Shift_JIS and 18 % in EUC-JP. 236 others, all of 1 to 5 lines, were taken for Japanese: in Mac Roman, Thai and Big5, and one in Russian; none in Windows' Latin, Korean or GB 18030.
- **What it then is:** text in UTF-8, as any buffer's, with search, colours, tables and copying. The header says `Shift_JIS CRLF`. A byte that is wrong shows as `\xNN`, and the header says `(invalid)` too. Shift_JIS is read as Windows writes it.
- **Read-only, as `ReadOnly::Encoding`:** typing and saving say that oso cannot save these encodings yet. A language server gets no such file, as for one with invalid bytes.
- **`C-x RET r`, `revert-buffer-with-coding-system`** (`Look`), reads the file again as `utf-8`, `shift_jis` or `euc-jp`; `undecided` lets oso find out again. A buffer with unsaved edits is refused. The choice holds for each later reading, as when the file
  changes on disk, and over a restart: the state has an optional `encoding` for a buffer, which an older oso ignores.
- **A file that turns into one of them on disk** while its buffer has no edits is read anew with no undo, as an undo and a save would write it in UTF-8.
- **Left as they are:** emergency copies, which oso writes in UTF-8, and what git gives a review or a diff.
