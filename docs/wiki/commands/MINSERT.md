---
summary: Inserts a block as a rectangular array of rows and columns held in one block reference.
related: INSERT, ARRAY, BLOCK
---

## Usage
1. Enter the block name. Start typing to filter the list of blocks; matching names appear as options you can click.
2. Specify the insertion point.
3. Enter the X scale factor (default 1) and the Y scale factor (default: the X scale factor).
4. Specify the rotation angle (default 0), or pick a point to give the direction.
5. Enter the number of rows (default 1).
6. Enter the number of columns (default 1).
7. Enter the row spacing (default 0).
8. Enter the column spacing (default 0). The array is created.

## Notes
- Press Enter at any number prompt to keep the value shown in angle brackets.
- The drawing must contain at least one user-defined block, or the command shows an error and ends.
- Rows and columns are at least 1. The whole array is one object.
- A value the command cannot use is refused, and the prompt stays.
- On one line: `MINSERT CHAIR 0,0 1 1 0 2 3 100 80` places 2 rows and 3 columns, 100 and 80 apart.
- The blocks you use most often and most recently are listed first.
- The rows and columns are whole numbers and take arithmetic (`=2*3`); see [Typing numbers](Precision-Drawing#typing-numbers).
- The default row and column spacing in angle brackets use the drawing's length format ([`LUNITS`](LUNITS-System-Variable), [`LUPREC`](LUPREC-System-Variable)).
