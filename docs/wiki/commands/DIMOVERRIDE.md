---
summary: Overrides dimension style settings on selected dimensions without changing the style, or clears those overrides.
related: DIMSTYLE, DIMEDIT, DIMTEDIT
ribbon: Annotate tab › Dimensions panel (slide-out)
---

## Usage
1. Type the name of a dimension variable to override, for example `DIMTXT`.
2. Type the new value, or press Enter to keep the value shown.
3. Repeat steps 1 and 2 for more variables. Press Enter at the variable name prompt when you are done.
4. Select the dimensions and press Enter. If dimensions were already selected, they are used directly.

## Options
| Option | What it does |
|---|---|
| **Clear overrides** (`C`) | Offered at the first prompt. Removes all overrides from the dimensions you then select. |

## Notes
- The dimension style itself does not change; only the selected dimensions get the new values.
- For arrowhead variables such as `DIMBLK`, type a block name; for `DIMTXSTY`, type a text style name.
- Values are checked: an unknown variable name, a text style or block that does not exist, or a value that does not fit the variable is rejected.
- A size (`DIMASZ`, `DIMTXT`, `DIMGAP` and the like) is a length in the drawing's unit: a unit name converts (`2cm`), and arithmetic works. A factor (`DIMSCALE`, `DIMLFAC`) takes arithmetic (`=3/2`), but not a unit name. A whole-number variable takes arithmetic too (`=1+1`).
- The prompt shows the current value of a size in the drawing's units (`<1'-6">`), and of a factor with the decimal places that LUPREC sets (`<1.0000>`). That text can be rounded; Enter keeps the exact value.
- Dimensions on locked layers are not changed.
