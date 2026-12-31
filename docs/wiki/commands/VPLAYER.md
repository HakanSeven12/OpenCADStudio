---
summary: Freezes, thaws or resets layers in one, several or all viewports of a layout.
related: LAYVPI, LAYER, VPCLIP, SYNCPVIEWPORTS, MSPACE
---

## Usage
1. Switch to a paper layout. The command works inside a viewport and on the sheet itself.
2. Run `VPLAYER`. Inside a viewport, the command line lists the layers already frozen in it.
3. Choose an option and type the layer names, separated by spaces or commas. `*` and `?` are wildcards. A name with spaces goes in double quotes.
4. Choose the viewports: **All**, **Select** (click them and press Enter), **Current**, or **eXcept current**. The last two are offered inside a viewport.
5. Repeat for more layers. Press Enter to finish.

On one line it goes faster: `F Walls Doors` freezes both layers in the current viewport at once, and `F ALL Walls` in every viewport of the layout. On the sheet, `F Walls` asks for the viewports.

## Options
| Option | What it does |
|---|---|
| **?** | Lists the layers frozen in the current viewport, or in the one you click. |
| **Freeze** (`F`) | Freezes the named layers. |
| **Thaw** (`T`) | Thaws the named layers. |
| **Reset** (`R`) | Puts the layers back to what they are in a new viewport: frozen if the layer is set to be frozen in new viewports, else thawed. Enter instead of a name takes all layers. |
| **Color**, **Linetype**, **Lineweight**, **Transparency** | Gives the layers another property in the viewports. On one line: `COLOR Walls 8`. |

## Notes
- Layer names are not case-sensitive.
- The command stays active after each change, so you can change several layers in a row.
- The command line reports how many layers were frozen or thawed, and the Layer panel's viewport columns update at once.
- In model space the command only prints a message.
- To show a layer in one viewport only, use [`LAYVPI`](LAYVPI-Command).
- Changes to the layers of an external reference (`reference|layer`) stay when the reference reloads, when you open the drawing again, and when you bind the reference.
- Each change can be undone.
