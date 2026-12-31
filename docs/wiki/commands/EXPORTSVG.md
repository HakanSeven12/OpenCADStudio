---
summary: Exports the current layout or model space straight to an SVG file, using the current plot settings.
related: EXPORT, EXPORTPDF, PLOT
ribbon: Output tab › Export panel
web: In the web app the SVG is downloaded by the browser instead of saved to a folder you pick.
---

## Usage
1. Type `EXPORTSVG`.
2. In the save dialog, pick a file name and location. The dialog proposes an `.svg` name.
3. The SVG is written. The command line shows `Exported: <path>`.

## Notes
- No plot dialog opens. The export uses the settings last chosen in the plot dialog (sheet, scale, plot style, and so on).
- Gradient fills are written as SVG gradients. A curved one, for which SVG has no gradient, is written as fine steps of color.
- `EXPORTSVG` also makes SVG the output choice for later [`EXPORT`](EXPORT-Command) runs.
- If the plot settings name an output folder, the file goes there directly and no save dialog opens. When a file of that name is already there, the next free number is added (`plan-2.pdf`, `plan-3.pdf`, …), so earlier plots are kept.
