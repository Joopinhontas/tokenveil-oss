# Documents

Status on 2026-12-21: `extract` is tested on files written by python-docx, openpyxl, python-pptx and
reportlab (`crates/tv-docs/tests/files`), on 20 files written by LibreOffice 26.8 that hold a name in
every place it offers (`files/office`, `tests/office.rs`), on damaged, renamed and hostile ones
(`tests/hostile`), and through the isolated reader. Masked copies (`redact`, `restore`, the final
check for leftovers) are tested on the same LibreOffice files, also through the routes of the server
(`tv-server/tests/share_files.rs`) and from a browser (`web/e2e/files.spec.ts`): no name is left in
any part, the copy opens again in LibreOffice and the values come back. A Word file and a PDF joined
to a message are tested from a browser too (`web/e2e/chat-files.spec.ts`). **Nothing has been tried on
files written by Word, Excel or PowerPoint themselves**, nor text recognition, nor large files.

## What is read

| Format | Read | Not read |
|---|---|---|
| docx | body, hidden text included, tables, text boxes, then headers, footers, notes, comments, charts | address behind a link, pictures and their descriptions, files inside, deleted text, controls drawn over the page (check box, list, field), choices and hints of form fields, index entries, names of bookmarks and sections, authors, properties |
| xlsx | every sheet, hidden ones, rows and columns included, with its name; comments, chart titles | the formulas themselves (only their result), address behind a link, printed headers and footers, lists of choices and their messages, names of ranges, pictures, files inside, pivot caches, authors, properties |
| pptx | every slide, hidden ones included, groups, tables, charts, speaker notes, comments | address behind a link, text of the masters, names of slides, pictures and their descriptions, files inside, properties |
| pdf | text of each page, comments, values of form fields | address behind a link, pictures beside a text, files inside, properties |
| txt, md, csv, json | the file as it is | |

What is not read is not sent anywhere. `Document::notes` says what a given file holds that was not
read. Only a PDF gives page numbers:

| Note | Meaning |
|---|---|
| `recognised` | these pages were read from a picture: the text may be wrong |
| `pictures_not_read` | what a picture shows |
| `links_not_read` | the address behind a link. Also said when the text shows the same address |
| `files_not_read` | files, sounds or films inside, and links to other files. A chart brings its workbook with it |
| `deletions_not_read` | text deleted with tracked changes, still in the file |
| `formulas_not_read` | cells with a formula but no stored result |
| `parts_not_read` | a sheet, a slide, a drawing, the printed header and footer of a sheet, or a text written on the master of the slides, which shows on each of them |

Properties (author, company, dates), authors of comments, pivot caches, index entries, and the
choices and hints of form fields are never read and have no note: none of them shows on a page.

In a PDF, two texts that touch while one is cut by its frame, as a long name in a narrow cell is, are
separated by a tab. Glued together, neither would be found.

## API

- `extract(name, bytes, &ExtractOptions)` returns a `Document` (blocks and notes).
- `redact(...)` writes a masked copy of txt, md, csv, json, log, docx, xlsx or pptx.
- `Draft::{read, detect}` then `Redaction::{mask, finish}` is the same in four steps. Only `mask`
  needs the session, so only `mask` goes inside `SessionStore::update`.
- `restore(...)` puts the values back in a copy.

PDF and image files can be read, not rewritten. All calls block: use `spawn_blocking`.

## Files in a message

The paper clip of a conversation, in a project or not, sends the file to `POST /api/files/extract`, a
form of 21 MiB at most with the `file` last. The file goes through the isolated reader, with the
limits, the queue and the errors of [the files of a project](projects.md#knowledge), and the same
refusal when the reader is missing (503 `files_unavailable`) or not confined (503
`files_not_isolated`). The answer:

```json
{ "text": "Contract with Jane Doe...", "notes": [{ "note": "links_not_read", "pages": [] }] }
```

The text is at most 1 MiB (413 `too_large`), because the message that carries it is limited to
2 MB. The page shows `notes` under the file before anything is sent, and writes the text in the
message after a header, `[Document joint (PDF)]`. From there it is a text like the one typed: the
same preview of what will leave, masked in the same request with the same mapping, restored in the
reply. Nothing of the file is written to the disk, and no part of it is kept but what follows.
`GET /api/features` says `chat_files`.

### The header gives no right

A file is a text that its asker did not write, and it may give orders to the model. The server
treats every message that carries one as such:

- connectors ask the person before they act, as for the texts of a project or a page of the web
  (`Exchange::foreign`, see [Connectors](connectors.md)), in that conversation from then on;
- the memory takes nothing from it: no proposal of a line, at once or when the conversation is
  read again later (see [Memory](memory.md)).

The header cannot decide that alone: a person can type it, a document can hold it, a page or a
client can leave it out or change it. So:

- the header only takes rights away. Found in any spelling (`[document  JOINT(pdf)]`), it ends
  what the person typed, and the message counts as carrying a file. Typed by hand, it costs the
  person a question from the connectors, nothing more;
- the server remembers what it read. For each person, the 16 latest files of the last 12 hours, up
  to 256 lines of each (lines of 12 characters or more, 6 of them letters or digits, or any line
  with a letter when a file has none of those), as digests keyed with a secret drawn at each
  start, in memory only. A message that holds one of these lines carries a file, with or without
  a header, wherever the header is. A line of a file that stands before the first header, or
  without any header, means that nothing in the message is taken for typed;
- the judgement is stored with the message (`document`), so that the next questions of the
  conversation are judged the same way after those 12 hours, or a restart;
- the header never spares a value: the whole message is masked as one text, a known value
  included, whatever header stands before it (rule 8).

Not covered: a file read before the last start of the server, or more than 12 hours ago, or by
another person, sent without its header; a file whose every line was changed. Its text is then
what the person typed, as a text pasted from elsewhere is: the page still marks a paste, and the
memory ignores a message longer than 2,000 characters.

## Masked copies

**Paste elsewhere** (`#/share`) takes a file for an AI that is used in another tab, such as Copilot.
The copy keeps its format and layout, with tokens in place of the values. The file the AI gives back
gets its values again.

What cannot be searched is not in the copy. Nothing is ever left there with a warning beside it.
Part by part:

| Part | In the copy |
|---|---|
| text, tables, text boxes, drawings, charts, notes, comments and their authors | masked |
| printed headers and footers of a sheet, slide masters and layouts, lists of choices, hints, descriptions of pictures, names of sheets | masked, though the normal reading skips them |
| names of bookmarks, tables and ranges | read as words (`Contract_Jane_Doe`). A bookmark, a sheet or a table that tells gets another name. A range that tells goes, and the formulas that use it keep their last result |
| pictures, sounds, films, thumbnail | replaced by a grey area, or removed |
| author, company, title, dates, template and other properties, custom XML, data of other programs | removed |
| attached objects, controls drawn over the page, links to other files, templates and workbooks | removed |
| pivot tables and their hidden copy of the data | removed, the values in the cells stay |
| tracked deletion | removed when it holds a value, otherwise kept |
| formula | dropped when it holds a value or a removed name: its last result stays |
| names of the theme and of its colours | replaced by `Office` |
| names of typefaces (`w:rFonts`, the font table and its `altName`, `w:sym`, the fonts of `styles.xml` and of rich cells in Excel, `typeface` in slides, charts and themes) | searched for the values the session knows, never by the engine. A name that holds one becomes `Arial`, the same in every part that names it |
| signature, optional settings of recent versions (`extLst`) | removed |
| macros | the whole file is refused |
| any part that is not in the list of known ones | removed |
| words anywhere else: a setting, the name of a style, an unknown element | searched by the engine. One hit refuses the copy |

The page lists what was removed. A refused copy is 400 `copy_incomplete` with `place`, where the
value is: `text`, `header`, `comment`, `sheet`, `slide`, `master`, `drawing`, `style`, `settings` or
`other`. Remove it there, or copy the content into a new file. Two checks lead there: the engine
reads every attribute that looks like words, and the copy is opened again and searched for every
known value.

Coming back, the file is a hostile one: an AI wrote it, or somebody else. It goes through the same
cleaning, and no value is put where Office would send it out by opening the file: fields that fetch
something (`INCLUDEPICTURE`, `INCLUDETEXT`, `DATABASE`, `DDE`...), formulas such as `WEBSERVICE`,
`IMAGE`, `RTD`, the old macro functions `EVALUATE`, `CALL` and `REGISTER` (`REGISTER.ID`), a
reference to another workbook by its address (`'https://x.example/[b.xlsx]Sheet1'!A1`,
`[b.xlsx]Sheet1!A1`), and links to other files. Such a formula is dropped and keeps its last
result. A reference to a link of the file (`[1]Sheet1!A1`) stays: its address gets no value back. A link that needs a click gets its value back. A field that
fetches and takes its address in pieces, from the next paragraph or from another field such as `REF`
or `STYLEREF`, is emptied: the pieces are texts of the page, which get their values back.

PDF files and pictures cannot be written again. The answer then has the masked text and no file.

### Routes

Both take a form of 21 MiB at most, with the `file` last, its size limited to 20 MiB. They need the
isolated reader, share its queue with the other files (one at a time for each person), and have the
same errors as [the files of a project](projects.md#knowledge). Nothing of the file is written to the disk.

`POST /api/mapping-share/file` with `share_code`, or with `title`, `expires_in_hours` (a number, or
`none`) and `export_allowed` (`true`), all optional:

```json
{
  "share_code": "TV-...", "anonymized": "Contract with <PERSON_1>", "cut": false,
  "detected": {"PERSON": 1}, "file": "UEsDBBQ...", "mime": "application/...",
  "removed": ["properties"], "notes": []
}
```

`file` is in base64, `null` for a PDF or a picture. `cut` is true when `anonymized` is only the first
50,000 characters. The text analysed is limited to 2 MiB (400 `file_limit`).

With `share_code`, the file goes in the mapping of an earlier text or file of the same person: the
same name has the same token in all of them. `POST /api/mapping-share` takes `share_code` too.

`POST /api/mapping-share/restore-file` with `share_code`, for anyone who holds the code, as for a
text:

```json
{
  "file": "UEsDBBQ...", "mime": "application/...", "name": "Contract.docx", "removed": [],
  "restored": 4, "missing": [{"token": "<PERSON_2>", "value": "Jane Doe"}], "unknown": ["<PERSON_9>"]
}
```

`missing` compares with the copy of this mapping that shares the most tokens with the file. A token
whose case or brackets changed is still recognised. One that was cut, translated or deleted is
missing. `unknown` are tokens of another mapping, left as they are.

`GET /api/mapping-share` has `files`, the names of the last 20 files of each mapping, for its owner
only. Names and tokens are sealed in the database, and erased when the mapping ends.

## Hostile files

`Limits` sets the defaults: 20 MiB per file, 200 MiB unpacked, 5,000 entries, 6 million XML nodes,
200 levels of XML, 20 MiB of text, 1,000 pages, 30 pages to recognise, 50 million pixels, 180
seconds. A file over a limit is refused, never cut. XML with a DOCTYPE is refused, and so is an
entry whose name is absolute or leaves the archive. Nothing is ever unpacked to the disk.

`DocError` holds no free text from the reader: `Damage`, `Excess` and `Fault` are closed lists, and an
answer of the reader that is not in them is refused. An error can be shown and logged as it is.

Without `ExtractOptions::worker`, a PDF is read in the calling process, where memory is not limited.
A server must set `Worker::this_program("<argument>")` and call `run_worker()` first in `main` when
it gets that argument. The reader:

- has 2 GiB of address space, and is killed 2 seconds after the time limit;
- gets none of the environment but `PATH`, `HOME`, `LANG`, `LC_ALL`, `LD_LIBRARY_PATH`,
  `TESSDATA_PREFIX` and `TMPDIR`;
- takes everything it started with it when it ends, whatever the reason, and on Linux ends with the
  server. Its answer is waited for 2 seconds more at most, whoever still holds the pipe;
- on Linux, confines itself before the first byte of the file, for itself and all it starts.
  Landlock (5.13 or later) closes every file. For a PDF or a picture, when tesseract is installed,
  it leaves the programs and libraries of the system (`/usr`, `/bin`, `/lib`) and the folders named
  by `TESSDATA_PREFIX` and `LD_LIBRARY_PATH` readable: never keep the data or the key of the server
  there. Seccomp refuses every socket, also local ones, every change of the rights, owner or
  dates of a file, leaving the group of processes that the server stops, and every signal, by a
  call, by a file or by a limit of processor time, also to the programs it started: the server
  stops them all together. It gains no right, and writes to no file.

Where Landlock or seccomp is missing, the reader tries what must be refused, sees that it is not, and
reads nothing: `DocError::NotIsolated`, 503 `files_not_isolated` for the user. Only the configuration
of the server can allow it all the same (`TOKENVEIL_ALLOW_UNISOLATED_FILES`, `Worker::unconfined`),
and the health page then keeps a warning. `Worker::isolation` starts a reader that
tries what must be refused, and `tokenveil doctor` and the health page show the result
(`file_reader`). `crates/tv-docs/tests/isolation.rs` plays a reader taken over by its file. Not
closed: the reader can use processor time up to its limits.

`redact` and `restore` start the reader twice: it gives the texts, then writes the copy from the
list of changes. The detection and the mapping stay in the server, so a reader taken over by its file
sees the values of that file only, and those that go back in it.

## Text recognition

Scans need the `tesseract` program with the `fra` or `eng` data. Without it the call fails with
`OcrMissing` and the page numbers. A page is recognised when over 10% of its glyphs have no known
character, or when it has fewer than 40 letters and digits beside a picture or many shapes.

## Choice of the PDF library

MuPDF is excluded by its licence (AGPL). The others were run on files generated with reportlab.
`pdftotext` (poppler) served as a reference only.

| Case | hayro 0.10 | pdf-extract 0.12.1 | pdfium (pypdfium2 5.15.2) | pdftotext |
|---|---|---|---|---|
| Two columns, stored column by column | right | glues the two columns | right | right |
| Two columns, stored row by row | one line per row | one line per row | one line per row | right |
| Ligatures ff, fi, fl, ffi, ffl | kept, we expand them | kept | expanded | kept |
| Page turned by 90 degrees | right | glues lines | right | right |
| Text at 45, 90, 180, 270 degrees | right | glues lines | right | breaks the line at 45 |
| Letter-spaced text | right with our layout | right | right | right |
| Glyphs without a known character | reported | wrong text, no warning | wrong text, no warning | wrong text, no warning |
| Wrong ToUnicode table | garbage, mostly recognisable | garbage | garbage | garbage |
| Invisible text of a scan | read | read | read | read |

hayro was chosen (MIT or Apache-2.0, Rust only). It can report unknown glyphs, so such a page goes to
text recognition instead of passing as clean, and it renders pages. pdfium needs a C++ binary and
gives no such warning. The hayro column describes the prototype used for the comparison: the code in
the crate is a rewrite of it and has not been run on these files.

## Known limits

- A value cut by a line break in a PDF, or split between columns stored row by row, can be missed.
- The names of built-in styles stay in a copy as they are, and so do the names of typefaces that hold
  no value known to the session: the engine does not read them.
- A formula in a CSV file is a text like another: one that an AI added is not removed.
- A misread character in recognised text can hide a value from detection.
