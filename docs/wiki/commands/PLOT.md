---
summary: Opens the Plot dialog to print the current layout or model view, or to save it as a PDF or SVG file.
related: PAGESETUP, PLOTWINDOW, PRINTALL, QUICKPRINT, PLOTSTYLE, PLOTSTYLEEDITOR, PRINTERS, EXPORTPDF
ribbon: Output tab › Plot panel; Layout tab › Plot panel
web: The web app has no system printers; it always saves the plot as a PDF file, and -PLOT opens the Plot dialog instead of asking on the command line.
---

## Usage
1. Start `PLOT`. The Plot dialog opens.
2. Choose the printer or output: the system default printer, another printer, **PDF**, **SVG**, **DWF**, or an **image file**.
3. Set the paper size, orientation, plot area, plot scale, plot offset, plot style table and other plot options.
4. Click **Preview** to check the result, if you want. The sheet opens in the Plot Preview window; **Plot** plots it, **Close** goes back to the Plot dialog.
5. Click **Print**, **Export PDF** or **Export SVG**.

## Options
| Setting | What it does |
|---|---|
| **Page setups** | Pick, create, copy, rename, delete or import named page setups, and make one current for the layout. |
| **Printer / plotter** | Where the plot goes. **Properties…** edits the driver options of a system printer. |
| **Paper size** | The sheet. **Custom…** adds your own sheet size with its printable margins. |
| **Orientation** | Portrait or landscape. |
| **Plot area** | **Layout** (in a layout), **Extents**, **Limits**, **Display**, **Window**, or a saved view. **Pick…** lets you pick a window in the drawing. |
| **Plot scale** | **Fit to paper**, a standard scale, or a custom scale. **Scale lineweights** scales lineweights with the plot. |
| **Plot offset** | X and Y offset on the paper, or **Center the plot**. |
| **Plot style table (pen assignments)** | The CTB table used for colours, lineweights and screening. **Edit…** opens the plot style editor. |
| **Shaded viewport options** | Shade plot setting and quality (dots per inch) for model space. |
| **Plot options** | **Plot in background**, **Object lineweights**, **Plot transparency**, **Plot with plot styles**, **Paper space last**, **Hide paperspace objects**, **Plot stamp**, **Plot upside-down**, **Merge overlapping lines**, and **Save changes to layout**. |
| **Copies** | How many copies to print. |

### Typed values
- **Plot offset**, and the width, height and margins of a **Custom…** paper size, are distances on the sheet. A plain number is in the paper unit of the page setup (millimetres or inches), not in the drawing unit. A unit name converts (`1in` on a millimetre sheet, `12.7mm` on an inch sheet), and arithmetic works (`=10/4`).
- Each side of the custom **Plot scale** is a number: arithmetic works (`=1/2`), a unit name does not.
- **Copies** is a whole number (`=2*3`).
- When the text in a box does not read, the box shows a red edge. Put the pointer on the box to see the reason.

For PDF and SVG output, you also choose how the file is named, which folder it goes to, and whether to open it when done. SVG output additionally offers **Non-scaling strokes** under **Plot options**: off by default, or on to keep stroke widths constant under downstream SVG transforms, which is useful for web-map layers and does not change the CAD plot scale. SVG also offers **Text as outlines**: off by default to retain searchable text, or on to draw font-independent glyph paths. PDF never sees either flag.

**Save to image file…** writes the sheet as a raster picture: PNG, JPEG, BMP or TIFF, chosen by the file type in the save dialog. The picture is the sheet at the **Raster DPI** under the plot quality settings, 300 DPI when that is blank, so an A3 sheet at 300 DPI is 4961 × 3508 pixels. The page setup stores this device as `PublishToWeb PNG.pc3`.

PDF file output offers **Include layer information** under **Plot options**, on by default: each drawing layer with plotted content becomes a layer of the PDF that a viewer can toggle. Turn it off for a flat PDF with no layers, as some signing and filing systems require.

PDF file output from root model space additionally offers **Geospatial PDF (GeoPDF)** under **Plot options**. It is off by default and applies independently to each exported page. The option requires a drawing CRS declared by [`GEOGRAPHICLOCATION`](GEOGRAPHICLOCATION-Command), explicit drawing units for a projected CRS, and a top-down orthographic view. It supports model-space area plots, not Layout pages, paper space, the block editor, perspective scenes, or tilted views. The PDF page then carries an ISO 32000-2 geospatial viewport whose registration follows the actual plot scale, offsets, paper size and upside-down rotation; drawing coordinates are converted individually to latitude/longitude in the CRS's base geographic system, without a WGS84 pivot. For EPSG:5514 this means geographic EPSG:4156 plus projected display EPSG:5514. The flag never produces an unregistered file silently: a drawing without a CRS, or with a projected CRS and no explicit drawing units, exports as an ordinary plain PDF, while malformed `GEODATA`, an unsupported scene, or an opted-in window that cannot be represented as a frame still reports an error. Quick print shares the export helpers and only borrows a temporary plot window; it does not change the saved Plot-area choice. Preview and ordinary printing never include GeoPDF metadata.

## Command-line form
`-PLOT` asks for the plot settings on the command line instead of opening the dialog, so it suits scripts:

1. **Detailed plot configuration? [Yes/No] <No>**
2. **Enter a layout name**, the current layout by default.
3. **Enter an output device name <PDF>:** a device name containing `PDF` or `SVG` writes a file of that type.
4. With a detailed configuration: paper size, paper units, orientation, plot upside down, plot area (**Display**, **Extents**, **Limits** or **Window** in model space; **Layout** instead of **Limits** in a layout), window corners for **Window**, plot scale or **Fit**, plot offset or **Center**, plot styles and the table name (`.` for none), and lineweights.
5. **Enter file name:** a name is proposed from the drawing and layout.
6. **Proceed with plot [Yes/No] <Y>:**

The page setup name, paper units, shade plot, paper-space order and save-to-page-setup answers are accepted so scripts run, but they do not change the plot. `-PLOT` only writes to a file; to print on a printer, use `PLOT`.

## Notes
- If the drawing has data extraction tables that are out of date, you are asked about them before the dialog opens.
- References that are missing in the plot, or that changed since they were loaded, are named on the command line.
- `PLOT` cannot be used inside the block editor.
- [`PLOTWINDOW`](PLOTWINDOW-Command) sets the plot window by picking two corners.
- From model space the plot shows the view on the screen: a plan, an isometric view or a perspective. A saved view plots as it was saved. **Limits** are those of a plan, so any other view plots whole.
