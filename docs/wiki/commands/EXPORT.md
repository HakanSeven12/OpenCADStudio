---
summary: Exports the current layout or model space straight to a PDF, SVG or DWF file, using the current plot settings.
related: EXPORTPDF, EXPORTSVG, EXPORTDWF, PLOT, PUBLISH, STLOUT, STEPOUT
ribbon: Output tab › Export panel
web: In the web app the file is downloaded by the browser instead of saved to a folder you pick.
---

## Usage
1. Type `EXPORT`.
2. In the save dialog, pick a file name and location. The file type follows the last output choice (PDF or SVG).
3. The file is written. The command line shows `Exported: <path>`.

## Notes
- No plot dialog opens. The export uses the settings last chosen in the plot dialog (sheet, scale, plot style, and so on).
- The file type is chosen from the extension: `.svg` writes SVG, `.dwf` writes DWF, anything else writes PDF.
- If the plot settings name an output folder, the file goes there directly and no save dialog opens. When a file of that name is already there, the next free number is added (`plan-2.pdf`, `plan-3.pdf`, …), so earlier plots are kept.
- If "open when done" is set in the plot settings, the file opens in your viewer afterwards.
- If model space has nothing to print, you see `Nothing to plot: model space contains no printable geometry.`
- Use [`EXPORTPDF`](EXPORTPDF-Command), [`EXPORTSVG`](EXPORTSVG-Command) or [`EXPORTDWF`](EXPORTDWF-Command) to force one format, and [`PLOT`](PLOT-Command) for the full plot dialog.
