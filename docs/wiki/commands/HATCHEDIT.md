---
summary: Changes the pattern, scale, angle, origin, style, properties or boundary of an existing hatch.
related: HATCH, HATCHMERGE, GRADIENT, HATCHTOBACK, DRAWORDER, PROPERTIES
ribbon: Home tab › Modify panel
---

## Usage
1. Select hatch: pick a hatch. If one hatch is already selected, this step is skipped.
2. The prompt shows the current pattern, scale and angle. Type an option, or press Enter for **Properties**.
3. Answer the prompts of that option. The change is applied to the hatch.

## Options
| Option | What it does |
|---|---|
| **Properties** (`P`, or Enter) | Asks for the pattern name (or `Solid`), then the scale, then the angle. |
| **Style** (`S`) | Sets island detection: **Ignore**, **Outer** or **Normal**. |
| **Origin** (`O`) | **Use current origin**, **Set new origin** (pick a point), or **Default to boundary extents** (bottom left, bottom right, top right, top left or center). Then asks whether to store it as the default origin. |
| **Color** (`CO`) | Sets the color: a color number or name, `ByLayer`, `ByBlock`, `.` for the current color, or **Truecolor** (`T`) for R,G,B. |
| **Layer** (`LA`) | Moves the hatch to another layer, or `.` for the current layer. |
| **Transparency** (`T`) | Sets transparency 0-90, `ByLayer` or `ByBlock`. |
| **Draw order** (`DR`) | **Do not change**, **Send to back**, **Bring to front**, **Behind boundary** or **In front of boundary**. |
| **Associate** (`AS`) | Links the hatch to a new boundary: pick an internal point or select boundary objects. |
| **Disassociate** (`DI`) | Removes the link between the hatch and its boundary. |
| **Annotative** (`AN`) | Makes the hatch annotative or not (**Yes**/**No**). |
| **Recreate boundary** (`B`) | Draws a new boundary around the hatch as a **Region** or **Polyline**, and asks whether to link the hatch to it. |
| **ADd boundaries** (`AD`) | Adds areas to the hatch, which keeps its own boundaries, pattern and other settings: choose **Internal point** (`I`, or Enter) and pick inside each area, or **Select objects** (`S`) and select closed boundary objects, then press Enter. The areas picked show filled right away. **Pick Points** and **Select** on the Hatch tab and in the Hatch settings panel do the same; the one you choose stays on until you choose the other, and other settings can be changed in between. **OK** or Enter writes everything in one step. |
| **REmove boundaries** (`RE`) | Click near each boundary of the hatch to take away, then press Enter. The hatch shows without it as soon as you click. The hatch keeps at least one boundary. **Remove** on the Hatch tab and the Hatch settings panel's **Remove boundaries** button start it too. |
| **Separate hatches** (`H`) | Splits a hatch with several separate areas into one hatch per area. **Separate Hatches** on the Hatch tab does it at once, together with the other changes made so far; the command line says how many hatches there are then. To join hatches, use [`HATCHMERGE`](HATCHMERGE-Command). |

## Match Properties
**Match Properties** on the Hatch tab, or **Inherit Properties** in the Hatch settings panel, asks for another hatch and gives its pattern, scale, angle, origin, colors, layer and transparency to the hatch you edit. The drawing shows the result; **OK** or Enter writes it. The boundary, its islands and its link to other objects stay.

## Script form
`-HATCHEDIT` is the same command: HATCHEDIT asks everything on the command line.

## Notes
- The command is also on the right-click menu of a selected hatch.
- The default pattern angle in angle brackets uses the drawing's angle format ([`AUNITS`](AUNITS-System-Variable), [`AUPREC`](AUPREC-System-Variable)), and the default pattern scale is a decimal number with [`LUPREC`](LUPREC-System-Variable) places.
- The scale and the angle shown beside the options use the same formats.
