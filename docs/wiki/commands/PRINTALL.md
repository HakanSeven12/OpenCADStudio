---
summary: Opens the Print All dialog, which outputs several paper layouts at once to one multi-page PDF or to the printer.
related: PUBLISH, PLOT, PAGESETUP, PRINTERS
ribbon: Output tab › Plot panel, slide-out; Layout tab › Plot panel
web: Print opens a PDF of the chosen layouts in a browser tab, for the browser's print dialog; there are no system printers.
---

## Usage
1. Run the command. The dialog lists every paper layout of the drawing, each with the sheet it prints on. The layouts that hold something are ticked; an empty one, such as the one a new drawing starts with, is not. To open the dialog with only some layouts ticked, [select their tabs](Layouts-and-Viewports#selecting-several-layouts), right-click one and choose **Plot Selected Layouts**.
2. Untick the layouts you do not want. **Select all**, **Select none** and **Select by paper** help: the last ticks exactly the layouts on one sheet, such as every ISO A1 layout.
3. To print a layout on another page, pick it in the layout's row: one of the drawing's named page setups, or any paper of the list, and beside it **Portrait** or **Landscape**. **Page setup for the selected layouts** gives one choice to every ticked layout at once. `<Layout's own>` goes back to the layout's own page setup.
4. Optionally click **Options…** to set plot settings for the whole batch.
5. Click **PDF** to save one multi-page PDF, or **Print** to send the layouts to the printer.

## Notes
- Each layout is output with its own page setup, unless you set shared settings with **Options…**. A named page setup chosen for a layout wins over both.
- On another paper the whole sheet is reduced or enlarged to fit it, and the row shows the scale: an ISO A1 sheet goes on ISO A3 at 1:2. Everything else stays as in the layout's own page setup.
- Named page setups are made with **New** in [`PAGESETUP`](PAGESETUP-Command), or brought from another drawing with [`PSETUPIN`](PSETUPIN-Command). Make them once in a template drawing (an ISO A1 and an ISO A3 one, say) and bring them into each drawing.
- With **Save the page setups to the layouts** ticked, the chosen page setups and papers are written into their layouts when the sheets are output, as **Set Current** does in the Plot dialog, so the next output needs no choice. One undo takes them back.
- The Model tab is not listed.
- The dialog shows the printer that will be used.
- The result, or any error, is reported on the command line.
