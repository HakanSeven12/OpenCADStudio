---
summary: Chooses what the plot stamp says and where it stands on the paper.
related: PLOT, PAGESETUP, PUBLISH
---

## Usage
1. Run the command, or click **Settings...** beside **Plot stamp** in the Plot window.
2. Tick **Print the stamp on every plot** to turn the stamp on.
3. Tick the fields it shows: program, drawing name, layout name, login name, date and time, device name, paper size, plot scale. **Own text** comes last.
4. Choose the **Corner** of the paper, the offsets from its two edges, and the **Direction**: along the horizontal or the vertical edge.
5. Choose the **Font** and the **Height**, and click **OK**.

## Command-line form
`-PLOTSTAMP` sets the same on the command line, for scripts. It asks for options until you press Enter:

| Option | What it sets |
|---|---|
| **ON**, **OFF** | Whether plots get the stamp. |
| **Fields** | Each field in turn, with Yes or No. |
| **User text** | Your own text; `.` for none. |
| **LOcation** | The corner (`BL`, `BR`, `TR` or `TL`), the direction and the two offsets in millimeters. |
| **Text properties** | The font, `.` for the default, and the height in millimeters. |

## Notes
- The settings are kept with the program, not in the drawing: every plot gets the same stamp.
- The stamp stands on the paper itself. The plot scale, the plot window and the plot style don't change it.
- The plot scale of a plot fitted to the paper is the scale it came out at, in millimeters to a drawing unit.
- Without a field and a text of your own there is no stamp.
