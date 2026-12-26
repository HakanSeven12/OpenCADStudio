---
summary: Opens the Field dialog and places the chosen field as multiline text that updates itself.
related: UPDATEFIELD, MTEXT, TEXT
ribbon: Insert tab › Data panel
---

## Usage
1. Type `FIELD`. The Field dialog opens.
2. Pick a **Category**, then a field name. Set its format and options. The **Preview** and the **Field expression** update as you go.
3. Click **Insert**.
4. At `Specify start point or [Height/Justify]:`, click where the text goes.

## Options
| Option | What it does |
|---|---|
| **Height** (`H`) | Type the text height, or pick two points. |
| **Justify** (`J`) | Choose the attachment point: `TL`, `TC`, `TR`, `ML`, `MC`, `MR`, `BL`, `BC` or `BR`. The default is `TL`. |

## Field categories
| Category | Fields |
|---|---|
| Date & Time | CreateDate, Date, PlotDate, SaveDate |
| Document | Author, Comments, Filename, Filesize, HyperlinkBase, Keywords, LastSavedBy, Subject, Title |
| Linked | Hyperlink |
| Objects | BlockPlaceholder, Count, CountInArea, Formula, NamedObject, Object |
| Other | DieselExpression, SystemVariable |
| Plot | DeviceName, Login, PageSetupName, PaperSize, PlotDate, PlotOrientation, PlotScale, PlotStyleTable, and more |

**All** lists every field.

## Command-line form
`-FIELD` puts a field on text that is already in the drawing, so it suits scripts. The handle is the hexadecimal handle of a text, a multiline text, an attribute or an attribute definition.

| Line | What it does |
|---|---|
| `-FIELD <handle>` | Shows the field that the object has. |
| `-FIELD <handle> FILENAME` | Shows the name of the drawing file. |
| `-FIELD <handle> DATE <format>` | Shows the date, for example `DATE "yyyy-MM-dd"`. |
| `-FIELD <handle> CODE <expression>` | Shows a field expression, for example `CODE "\AcVar CustomDP.Client"`. The `%<` and `>%` around it are optional. |

A field that reads an object needs the dialog, because the line cannot name the object.

A field on an attribute definition goes to the blocks that you insert after that. Run [`ATTSYNC`](ATTSYNC-Command) to give it to the blocks that are already placed. The field then replaces the values that were typed for that attribute.

## Notes
- The **Conversion factor** under the additional format takes arithmetic (`=1/25.4`), but not a unit name; the field keeps the number it reads as.
- For an **Object** field, click **Select object** in the dialog, pick the object in the drawing, then choose the property to show.
- For a **Formula** field, the **Average**, **Sum**, **Count** and **Cell** buttons let you pick a cell or a range of cells in a table.
- The text is placed in the current text style.
- Use [`UPDATEFIELD`](UPDATEFIELD-Command) to refresh field values.
- The default text height in angle brackets uses the drawing's length format ([`LUNITS`](LUNITS-System-Variable), [`LUPREC`](LUPREC-System-Variable)).
- A field goes along when its text, its block or its attribute definition goes to another drawing: with copy and paste, `WBLOCK`, `INSERT` of a file, and the block and tool palettes.
