---
summary: Opens the Find and Replace dialog to search for text in the drawing and replace it.
related: DDEDIT, TEXTEDIT
---

## Usage
1. Type `FIND`. The dialog opens.
2. Type the text in **Find what**. The arrow at the end of the field lists earlier texts.
3. On the left, pick where to look: the whole drawing, the current space or selected objects. **Selected objects** asks for them in the drawing; click it again to pick others.
4. Click **Find**. Every match is listed, and the first is shown and highlighted in the drawing. Each further click on **Find Next** goes one row down the list.
5. To change text, type the new text in **Replace with** and click **Replace** (the match on show) or **Replace All**.
6. Click **Done** to close the dialog.

## Notes
- The options on the left set how the texts are compared (case, whole words, wildcards, diacritics, width forms) and which kinds of text are searched.
- It looks in single-line text, multiline text, attributes, dimensions, leaders, tables and hyperlinks. Text inside blocks and external references is found too.
- The result list shows each match's location, type and text. Click a row to zoom to it. After a click on a row, the Up and Down arrow keys move through the list and zoom to each match, until you type in a field.
- The buttons over the list zoom to the highlighted row, select its object, or select the objects of all rows.
- Before it changes texts on locked layers, in blocks or in external references, the dialog asks.
- The replacements of one opening of the dialog are undone with one undo.
