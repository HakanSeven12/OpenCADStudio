---
summary: Shows the current layout or model view as it will plot, without opening the Plot dialog first.
related: PLOT, PAGESETUP, PLOTWINDOW, PRINTALL
ribbon: Output tab › Plot panel; Layout tab › Plot panel
web: The web app shows the preview over the page.
---

## Usage
1. Start `PREVIEW`, or click **Plot Preview** in the **File** menu or on the Quick Access Toolbar.
2. The sheet opens in the Plot Preview window, with the settings the Plot dialog would open with: those of the layout's page setup, or the last ones used.
3. Turn the wheel to zoom and drag to pan. **Fit** or a double click shows the whole sheet again.
4. **Plot** plots the sheet, **Close** goes back to the drawing.

## Command-line form
`-PREVIEW` writes the sheet to a temporary SVG file and reports its path, paper size and scale. `PREVIEW` or `-PREVIEW` with a file name writes it to that file. Both suit scripts.

## Notes
- To change the settings first, use **Preview** in the [`PLOT`](PLOT-Command) dialog.
- To add the button to the Quick Access Toolbar, tick **Plot Preview** in the toolbar's customize menu.
