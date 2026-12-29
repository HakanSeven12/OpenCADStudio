---
summary: Opens the plot style editor, where you change the plot colour, lineweight and screening of each colour in a CTB table.
related: PLOTSTYLE, PLOTSTYLEPANEL, PLOT, PAGESETUP
ribbon: Output tab › Plot panel
---

## Usage
1. Start `PLOTSTYLEEDITOR`. The editor opens with the plot style table chosen in the Plot dialog.
2. Pick a colour index (ACI) from the list. Use the Up and Down arrow keys to move through the list; the keys stop at ACI 1 and ACI 255, and the list scrolls to show the colour. After you type in a field, the keys stay with the field until you pick a colour again.
3. Set its **Plot color** (with **Choose color…**, or **Reset** to use the object colour), **Lineweight** (or **Use object lineweight**) and **Screening (0-100)**. Changes apply to the entry as you make them. Screening is a whole number of percent: arithmetic works (`=100-30`), a fraction does not, and a box whose text does not read shows a red edge.
4. Click **Save** to write over the table, or **Save As…** to save a copy under a new name.

## Notes
- The editor lists the layers in the current drawing that use the selected colour.
- **Load CTB/STB** loads another table, and **Clear Table** removes the active one.
- When you open it from the Plot dialog, the editor appears above the dialog.
- [`PLOTSTYLEPANEL`](PLOTSTYLEPANEL-Command) and [`STYLESMANAGER`](STYLESMANAGER-Command) open the same editor.
