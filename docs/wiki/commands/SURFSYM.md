---
summary: Places a surface texture symbol (ISO 1302) with its roughness value, production method and lay.
related: WELDSYM, POWERDIM, TOLERANCE
ribbon: Annotate tab › Symbols panel
---
## Usage
1. Pick the point on the surface. The tip of the symbol touches it.
2. At `Specify rotation angle <0>:`, type an angle, pick a second point to give the direction, or press Enter for none.
3. Choose the symbol: **Basic**, **Removal required** (machined, with the closing bar) or **removal Prohibited** (with the circle).
4. Type the roughness, such as `Ra 3.2` or `Rz 6.3`. Enter keeps the value shown; `.` leaves it out.
5. Type the production method, such as `ground` or `milled`, or press Enter for none.
6. Choose the lay direction, or **None**:

| Option | Shown as |
|---|---|
| **Parallel** | `=` |
| **perpenDicular** | `⊥` |
| **Crossed** | `X` |
| **Multi** | `M` |
| **ciRcular** | `C` |
| **rAdial** | `R` |
| **parTiculate** | `P` |

7. Answer **Yes** at `All surfaces around` to add the circle that marks every surface of the outline.

## Notes
- The symbol is drawn with the current dimension style's text height and text style, scaled as its dimensions are. With an annotative style it uses the current annotation scale.
- It is made of ordinary lines, circles and texts on the current layer, in one undo step. Change the values afterwards with `DDEDIT`.
- The roughness is written under the extension line and the method above it, as in ISO 1302.
