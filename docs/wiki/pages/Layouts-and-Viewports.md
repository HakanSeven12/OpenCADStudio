# Layouts and Viewports

You draw at full size in **model space**. To print, you place views of the model on a **layout**: a sheet of paper (paper space) with a title block, notes and one or more **layout viewports**, each showing the model at a scale.

The **Model** tab and one tab per layout sit under the drawing area. Click a tab to switch, right-click it to create, rename, duplicate, move or delete layouts. **Ctrl+PgDn** and **Ctrl+PgUp** move to the next and the previous tab.

## Creating a layout

1. Right-click a layout tab › **New layout**, or use `LAYOUT`.
2. Open the new layout and set the paper with <img src="images/icons/pagesetup.svg" width="20" alt=""> **Page Setup** (`PAGESETUP`): printer, paper size, orientation, plot style table. See [Plotting and Publishing](Plotting-and-Publishing).
3. Insert the title block, usually as a block.
4. Create viewports.

`LAYOUTCREATEVIEWPORT` decides whether a new layout starts with one viewport. `MVSETUP` sets up a layout from the command line.

## Selecting several layouts

To duplicate, delete, set up, plot or export several layouts in one step, select their tabs:

- **Ctrl+click** (**Cmd+click** on macOS) a tab to add it to the selection or take it out. The open layout is part of the selection from the start.
- **Shift+click** a tab to select all the tabs from the open layout, or from the last tab you Ctrl+clicked, to this one.

The selected tabs are filled, and the open layout stays open. Its tab always has a border; while other tabs are selected and it is not, it has no fill. Right-click one of them for the commands:

| Menu row | What it does |
|---|---|
| **Duplicate Selected Layouts** | Adds a duplicate of each layout. The duplicates get the next free names. |
| **Delete Selected Layouts** | Deletes them all. One undo brings them all back. A drawing always keeps one layout, so if you delete all of them, a new empty one takes their place. |
| **Page Setup for Selected Layouts** | Opens the page setup of the layout you right-clicked. **Set Current** writes it to all the selected layouts. See [`PAGESETUP`](PAGESETUP-Command). |
| **Plot Selected Layouts** | Opens [Print All](PRINTALL-Command) with only these layouts ticked. |
| **Export Selected Layouts to Model** | Writes each layout to a drawing of its own, all in one folder. See [`EXPORTLAYOUT`](EXPORTLAYOUT-Command). |

A click on a tab, a right-click on a tab that is not selected, or **Esc** ends the selection. The **Model** tab cannot be selected.

## Layout viewports

<img src="images/icons/viewport.svg" width="24" alt=""> `MVIEW` (`MV`) creates viewports on a layout: by two corners, **Fit** to the printable area, as a **Polygonal** outline, from an existing closed **Object**, or with **Insert view** from a named model view.

You can also start in model space: run `MVIEW`, pick two corners around an area, and place it on a layout at a scale. See [`MVIEW`](MVIEW-Command#from-model-space).

For a plan too large for one sheet, run [`PLANSHEETS`](PLANSHEETS-Command) in model space, or click **Plan Sheets** on the **View** tab. You give the paper size and the scale in a window, and it makes as many layouts as the plan needs, with match lines where a sheet goes on and a key plan on each sheet. Each side of the paper has its own margin, so you can leave room for a title block.

To set what a viewport shows:

1. Double-click inside the viewport to work in model space through it (`MSPACE`). Its border becomes thick. A double-click on the border itself maximizes the viewport (`VPMAX`).
2. Pan and zoom to the area you want.
3. Set the scale from the status bar list or in Properties (**Standard scale**, or a custom scale).
4. Double-click outside the viewport to go back to paper space (`PSPACE`).

**Lock the viewport** (status bar, or **Display locked** in Properties) so that a zoom inside it cannot change its scale by accident.

Other viewport tools:

| Command | What it does |
|---|---|
| `VPCLIP` | Gives a viewport a polygonal or object outline, or removes it. |
| `VPLAYER` | Freezes layers in chosen viewports only. The Layer Manager has VP Freeze and VP override columns for the same purpose; see [Layers and Object Properties](Layers-and-Properties). |
| `VIEWTEMPLATE` | Keeps the layers and the scale of several viewports the same, from one named template. Alone it opens the View Templates window. |
| `CHSPACE` | Moves objects between paper space and the model space of a viewport, keeping their printed size. |
| `ALIGNSPACE` | Pans, zooms and rotates a viewport so model points line up with points on the sheet. |
| `VPSYNC` / `SYNCPVIEWPORTS` | Lines up the views of several viewports with a master viewport. |
| `VPAREAS` | In the Model tab, outlines the area of each layout viewport with its layout name and scale. Double-click an outline to open its layout. |
| [`VIEWDETAIL`](VIEWDETAIL-Command) | Circles part of a viewport or of the model and places it enlarged in a round viewport. |
| [`VIEWTITLE`](VIEWTITLE-Command) | Places a title under a viewport with its name and scale. Both follow the viewport. |
| [`SCALEBAR`](SCALEBAR-Command) | Places a scale bar for a viewport. It is drawn again when the scale of the viewport changes. |
| **Ctrl+R** | Moves to the next viewport. |

A viewport can have a name: type it in the **Name** row of Properties. Its view titles show it.

Viewports are objects on the layout: copy, move, stretch and erase them, and put them on a layer that does not plot to hide their borders.

## Scales and linetypes on sheets

- Enter or select a viewport and pick its scale in the scale menu of the status bar. For a scale of your own, type a ratio such as `1:33` in the **Custom…** field of that menu and press Enter: the viewport takes it, and the scale joins the drawing's list. **Manage...** opens the list to rename, change or delete scales.
- [`VPSCALE 1:33`](VPSCALE-Command) sets the scale from the command line, without adding it to the list.
- `PSLTSCALE` = 1 makes dashed linetypes look the same in every viewport, whatever its scale.
- Annotative text, dimensions and hatches show at the right size in each viewport; see [Annotation Scaling](Annotation-Scaling).
- Dimensions placed on the layout can measure model objects through a viewport and stay associative.

## Paper units

A layout has its own units, taken from its page setup: millimetres or inches. The scale of a viewport compares paper units to model units, so check both when a scale looks wrong.

## The Layout tab

While a layout is active, the **Layout** tab shows on the ribbon with the Layout Viewports tools (insert a view, create, clip, lock, and layers and scale in the slide-out), Drawing Views and the Plot tools.
