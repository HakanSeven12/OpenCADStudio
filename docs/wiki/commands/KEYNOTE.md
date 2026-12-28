---
summary: Opens the Keynotes palette, a numbered list of notes kept in the drawing, with tags that show a note's key and legends that list the notes of a sheet.
related: MLEADER, MLEADERSTYLE, TABLE, REVIEWNOTE
ribbon: Annotate tab › Markup panel
---

## Usage
1. Run `KEYNOTE`. The palette lists the keynotes of the drawing; run it again to close the palette.
2. Click **New**, type a key and a text, and click **Save**. Or click **Import** to read a list.
3. Pick a note and click **Place** (or double-click the note), then pick the arrowhead and the landing of its tag, as in [`MLEADER`](MLEADER-Command).
4. On a layout, click **Legend** and pick a point for the table.

## The list
Each row shows a key, the note's text and the number of its tags. The keys sort as they are read: `2` before `10`, `09 29 00.A` before `09 29 00.B`. **Search** leaves the rows that hold every word you type, in the key or the text.

| Button | What it does |
|---|---|
| **Place** | Starts a multileader that shows the note's key. |
| **New** | Writes a new note. It offers the next free number as its key; type another one if you like. |
| **Edit** | Changes the key and the text of the picked note. Its tags and the legend of the sheet follow. |
| **Not used** | Takes the note out of use, or back into it. Its key stays in the list and on the legends as *Not used*, so the other notes keep their numbers. |
| **Delete** | Removes the note. A note that is still on a tag stays in the list as not used. |
| **Legend** | Places a table of the notes. |
| **Convert Leaders** | Makes tags of the selected multileaders, see below. |
| **Import**, **Export** | Reads and writes the list as text, one note per line: the key, a tab and the text. A key the list already has takes the text of the file. |

## Tags
A tag is an ordinary multileader in the current multileader style. While tags are selected, the palette has two settings for them:
- **Show text** shows the note's text after its key.
- **Qualifier** adds words of that tag only, in brackets: `09 29 00.A (2 LAYERS)`. Type them and press Enter.

**Convert Leaders** turns notes written with `MLEADER` into tags. The text of each selected multileader goes into the list under the next number, and the leader shows that number. Leaders with the same text share a note.

## Legends
A legend lists the notes whose tags show on its sheet: those in the layout's viewports, with the frozen layers of each viewport left out, and those on the sheet itself. Notes that are not used are listed too. In Model it lists the notes of model space.

The legend follows the list when you change a note while its sheet is open, and when you open its sheet. To bring it up to date after you placed, moved or erased tags, right-click the selected legend and choose **Update Legend**, or run `KEYNOTE UPDATE`. There is nothing to select again: the legend finds the tags of its sheet itself. A plot of several sheets uses each legend as it last was.

## Options at the command line
`KEYNOTE` also takes one step on the line. Put a key with spaces in quotes.

| Line | What it does |
|---|---|
| `KEYNOTE ADD "09 29 00.A" Gypsum board` | Adds a note. |
| `KEYNOTE PLACE key` | Places a tag. |
| `KEYNOTE NOTUSED key`, `KEYNOTE DELETE key` | As the buttons. |
| `KEYNOTE CONVERT`, `KEYNOTE LEGEND` | As the buttons. |
| `KEYNOTE UPDATE` | Writes the text of every tag and the legends of the open sheet again. |
| `KEYNOTE IMPORT`, `KEYNOTE EXPORT` | As the buttons. |

## Notes
- The list is saved in the drawing itself. Other programs show the tags and legends as the multileaders and tables they are.
- Each change is one undo step.
