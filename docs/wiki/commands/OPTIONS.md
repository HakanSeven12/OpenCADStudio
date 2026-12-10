---
summary: Opens the Options dialog, where you set program preferences.
related: DSETTINGS, OSNAP, UNITS
ribbon: Manage tab › Application panel
web: The Graphics tab is not available in the web app.
---

## Usage
1. Run the command. The Options dialog opens.
2. Pick a tab and change the settings.

The tabs are **General**, **Files**, **Open and Save**, **Display**, **Drafting**, **3D Modeling**, **Selection**, **User Preferences** and **Graphics**.

## Notes
- The graphics backend is chosen on the Graphics tab.
- The User Preferences tab sets how typed numbers with unit names and arithmetic are read; see [Typed number preferences](Precision-Drawing#typed-number-preferences).
- The zoom factor is a whole number (`=5*12`). The drafting rotation is in degrees, whatever the angle unit of the drawing; an angle unit name converts (`50g`). When the text in a box does not read, the box shows a red edge.
- The default template used by [`QNEW`](QNEW-Command) is set on the Files tab.
- The Open and Save tab selects Preserve, Structured-by-type, or Flat packages for [`ETRANSMIT`](ETRANSMIT-Command) and [`ARCHIVE`](ARCHIVE-Command).
