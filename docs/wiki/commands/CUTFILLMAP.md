---
summary: A cut/fill map of two surfaces. A difference surface colored with zero in the middle, the zero line and other contours, difference labels on an East/North grid or along an alignment, a legend with areas and volumes, and a table.
related: SURFACEELEVATIONS, SURFACEBOUNDEDVOLUME, CREATETINSURFACE, CONFORMSURFACE
---

## Usage
`CUTFILLMAP` (**Cut/Fill Map** in the Surfaces list) opens a panel. Two selected surfaces and a selected closed polyline are filled in.

The difference is always **To minus From**: positive means the final surface is above the initial one (fill), negative means it is below (cut). Areas are shown in m2, volumes in m3 and levels in metres, whatever the units of the drawing. No spacing, limit or tolerance is built in: what is left empty is not drawn.

| Field | What it sets |
|---|---|
| **From (initial)** / **To (final)** | The two surfaces. **Swap** changes them over. |
| **Display units** / **Decimals** | How differences are shown, in **Metres** or **Millimetres**: the labels on points and contours, the legend (which names the unit), the table and the values typed below. Without decimals typed, millimetres have none and metres three. |
| **Boundary** | A closed polyline that limits the map. Without one it covers all the ground the two surfaces share. |
| **Name** | The name of the difference surface. Left empty, "To - From". |
| **Milling depth** | Moves the zero: a difference of this much counts as nothing to do. |
| **Colors** | **Red and blue** (the start), **Mountain and depth** (cut from pale blue near zero down to dark blue, fill from green up to orange) or **Blue and yellow**, for color-blind eyes (cut from a middle grey down to dark blue, fill up to yellow). |
| **Tolerance up**, **Tolerance down**, **Same both ways** | Differences from -down to +up are green with red and blue, light grey with the other colors. Ticked (the start), the one value counts both ways; unticked they differ, for example up 10 and down 20 mm, and either may be 0. A minus may be typed for down. |
| **Stepped colors** | Off, the colors fade smoothly from zero to the largest difference. On, each band has one flat color, and the legend has a row for it with its area and volume. |
| **Step every** | Bands this far apart, counted from zero to both sides as far as the differences go (the green tolerance stays in the middle and the limits stay round). The last band on each side is open. At most 10 bands a side: a smaller step is refused and the command line says which step will do. |
| **Cut limits** | Instead of a step, the bands below the zero. Any values will do, uneven ones too, such as `20, 50, 200`; a minus may be typed, and the order does not matter. Typed limits win over the step. |
| **Same for fill**, **Fill limits** | Ticked (the start), the limits count for both sides. Unticked, fill has limits of its own; left empty, all fill beyond the tolerance is one band. |
| **Leave uncolored** | **Cut side** or **Fill side**: that side gets no color beyond the tolerance. It keeps its legend row (marked not colored), its volume and its labels. |
| **Red is** | With red and blue only: red where the difference is low (cut), the start, or where it is high (fill). The other side is blue. |
| **Contour every** / **Contours at** | Contour lines besides the zero line, labeled with their difference. |
| **Labels** | **None**, **East/North grid** (spacing, one number or east and north; rotation; the points fall on whole multiples of the spacing) or **Along an alignment** (every so far in chainage; offsets typed as a list, or every so far out to a width; a chainage range). Left offsets are negative. |
| **Text height**, **Mark** | How the labels are written. The text height starts as the drawing's. |
| **Both levels as well** | The final and the initial level under the difference. |
| **Table file (.csv)** | Saves the label points: chainage and offset, or East and North, both levels and the difference. |

**Milling depth**, **Tolerance**, **Step every**, **Cut limits**, **Fill limits**, **Contour every** and **Contours at** are typed in the display units, shown beside each name; changing the display units converts what is typed. All other distances (spacing, offsets, chainage, text height) are in drawing units.

**Apply** makes the map and keeps the panel open. Applying again with the same name makes it anew in place of the old one, and one UNDO takes it back.

For scripts, the same as one line. Here every distance is in drawing units, also the differences: `UNIT` only sets how they are shown.
`CUTFILLMAP FROM "<surface>" TO "<surface>" [NAME "<name>"] [BOUNDARY <handle>] [SHIFT <d>] [TOLERANCE <d> | <up>,<down>] [LIMITS <l,..>] [CUTLIMITS <l,..>] [FILLLIMITS <l,..>] [STEP <d>] [COLORS REDBLUE|MOUNTAINDEPTH|BLUEYELLOW] [REDHIGH NO|YES] [UNCOLOURED CUT|FILL|BOTH|NONE] [CONTOUREVERY <d>] [CONTOURS <v,..>] [GRID <east>[,<north>]] [ROTATION <degrees>] [ALIGNMENT "<name>" CHAINAGE <d> OFFSETS <o,..> | OFFSETEVERY <d> WIDTH <d>] [START <ch>] [END <ch>] [UNIT M|MM] [DECIMALS <n>] [PLUS YES|NO] [LEVELS YES|NO] [MARK CROSS|TICK|DOT|NONE] [HEIGHT <h>] [LABELCOLOUR MAP|LAYER] [LEGEND YES|NO] [AT <x>,<y>] [CSV "<file>"]`

## Notes
- With two tolerance values the first is up (above the zero), the second down: `TOLERANCE 0.01,0.02` is +10 / -20 mm.
- The legend writes areas and volumes in columns. Ground exactly at zero is neither cut nor fill: it has its own **At zero** line, shown only when there is some.
- The tolerance row of the legend shows its net volume with its sign. The **Cut** and **Fill** lines count the tolerance band too, each on its own side of the zero, so all the rows together add up to **Net**, and the cut rows alone are less than **Cut** by the cut inside the band.
- Bands meet exactly at the limits, and a difference of exactly the tolerance, on either end, is within it. For example `TOLERANCE 0.02 CUTLIMITS 0.2` gives four bands: below -200 mm, -200 to -20, within 20, and above +20.
- A band alone on its side has a middle strength of its color.
- Labels, marks and contour values on a colored band are written black or white, whichever reads better on it; with **Labels in the map's colors** they take a darker or lighter shade of the band. Off the map and on an uncolored side they keep their layer's color.
- The difference surface is a TIN volume surface: it stays in the drawing, and its volumes can be read like any other. It has its own surface style, **Cut and fill map**.
- Everything is worked out from the triangles themselves: the areas, the volumes and the lines are exact, and the grid only places the labels.
- The zero line is on the layer `CUTFILL-ZERO`: a 3D polyline at the level of the final surface, carrying the string name `<name> zero` (numbered when there are several), so it can be set out. A wide line a quarter of the text height under it makes it stand out on screen and in print. Where the two surfaces are exactly equal over an area, its outline is drawn and the command line says so.
- A contour's value sits in the middle of its line, or further along where that is taken by another text; a line with no free place gets none. Point labels stay where their points are: when the spacing is too small for the text height, the command line says how many overlap.
- The labels, contours and legend are on `CUTFILL-LABELS`, `CUTFILL-CONTOURS` and `CUTFILL-LEGEND`.
- The map does not follow later changes of its surfaces. The panel says which maps were made from surfaces that have changed since; run the map again.
- There is no label where the two surfaces do not overlap. On the inside of a tight curve, offsets past the radius are left out and counted.
- At most 50,000 labels are drawn.
