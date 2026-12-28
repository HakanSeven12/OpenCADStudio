---
summary: Opens the Dimension Style Manager, where you create, edit, compare and set the current dimension style.
related: DIMOVERRIDE, DIMLINEAR, STYLE, MLEADERSTYLE
ribbon: Annotate tab › Dimensions panel; Home tab › Annotation panel (slide-out)
---

## Usage
1. Run `DIMSTYLE`. The Dimension Style Manager opens.
2. Pick a style in the list on the left. A preview and the style settings show on the right. After a click in the list, the Up and Down arrow keys select the style above or below; they stop at the first and the last style.
3. Change settings on the tabs: **Lines**, **Symbols and Arrows**, **Text**, **Fit**, **Primary Units**, **Alternate Units** and **Tolerances**.
4. Click **Apply** to save the changes.

The buttons above the list:

| Button | What it does |
|---|---|
| **New** | Adds a new style. |
| **Copy** | Copies the selected style. |
| **Delete** | Deletes the selected style. |
| **Import** | Brings dimension styles in from another drawing. If a name already exists, you choose to overwrite or skip it. |
| **Set Current** | Makes the selected style the one new dimensions use. |
| **Apply** | Saves the edits to the selected style. |

### Typed values
- A size (arrow size, text height, offsets, extensions, the center mark, tolerances, rounding) is in the drawing unit. A unit name converts (`2cm`), and arithmetic works (`=5/2`).
- A factor (overall scale, measurement scale, the jog height and tolerance height factors, the alternate unit multiplier) takes arithmetic (`=3/2`), but not a unit name.
- The jog angle is in degrees, whatever the angle unit of the drawing. A unit name converts (`50g`).
- When the text in a box does not read, the box shows a red edge. Put the pointer on the box to see the reason. OK does not close the dialog while a box that it uses does not read.

## Notes
- Double-click a style name to rename it.
- **Compare with** lists the tab sections in which the selected style differs from another style.
- Styles from external references are shown but cannot be edited.
- The corner arrow of the Annotate tab's Dimensions panel opens this dialog. The style list in the same panel sets the current style, or the style of the dimensions you have selected.
- The **Update** button in the Dimensions panel runs `-DIMSTYLE` with **Apply**.

## Command-line form
`-DIMSTYLE` works without the dialog, so it suits scripts. It first shows the current style and whether it is annotative, then asks for an option:

| Option | What it does |
|---|---|
| **ANnotative** (`AN`) | Asks whether the new style is annotative, then for a name. Saves the current settings under that name and makes it current. The options are asked again afterwards. |
| **Save** (`S`) | Asks for a name and saves the current style's settings under it. If the name is in use, asks whether to redefine it. The saved style becomes current. |
| **Restore** (`R`) | Asks for a style name and makes it current. Press Enter instead to select a dimension and use its style. This is the default. |
| **STatus** (`ST`) | Lists the values of the current style. |
| **Variables** (`V`) | Asks for a style name and lists its values. |
| **Apply** (`A`) | Asks you to select objects. The selected dimensions take the current style, and their overrides are removed. |
| **?** | Asks which styles to list (`*` for all) and lists their names. |

Type `?` at a name prompt to list the styles.

The lists of values show a size in the drawing's units (`1'-6"` in an architectural drawing), a factor with the decimal places that LUPREC sets, and the jog angle in degrees.

In a script, `-DIMSTYLE ["VARIABLES", style, variable, value]` sets one variable of a style. A size takes a unit name (`DIMASZ 2cm`), a factor takes arithmetic (`DIMSCALE =3/2`). DIMJOGANG is in degrees, from 5 to 90; an angle unit name converts (`50g`).
