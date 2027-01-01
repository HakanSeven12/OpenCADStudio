---
summary: Opens the plot dialog for the current layout, where you set the printer, paper size, orientation, plot area, scale and plot style table.
related: PLOT, PRINTALL, MVSETUP, PLOTSTYLE
ribbon: Output tab › Plot panel; Layout tab › Layout panel
---

## Usage
1. Switch to the layout or model space you want to set up.
2. Run the command. The plot dialog opens with the settings stored for that layout.
3. Change the settings you need.

## Several layouts at once
1. [Select the tabs](Layouts-and-Viewports#selecting-several-layouts) of the layouts.
2. Right-click the one whose settings you want to start from and choose **Page Setup for Selected Layouts**. The line **Applies to** in the dialog names the layouts.
3. Change the settings and click **Set Current**. All the layouts get the whole page setup, also the settings you did not change. One undo takes it back.

**Print** and **Preview** in this dialog plot the open layout alone. With **Save changes to layout** ticked, **Print** also writes the page setup to all the selected layouts. To plot the selected layouts, use **Plot Selected Layouts**.

## Notes
- Page setup and plotting share one dialog; [`PLOT`](PLOT-Command) opens the same dialog.
- In model space the Layout plot area is not offered; Window is used instead.
- `-PAGESETUP` manages named page setups on the command line (SAVE, APPLY, RENAME, LIST, DELETE).
