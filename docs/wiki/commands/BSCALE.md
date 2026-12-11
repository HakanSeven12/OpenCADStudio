---
summary: Sets or multiplies the X, Y and Z scale of selected block references, each about its own insertion point.
related: SCALE, INSERT, PROPERTIES
---

## Usage
1. Select the block references first, or start the command and select them. Only block references are picked.
2. `Specify type of scaling [Absolute (final)/Relative (multiply)]`: press Enter or type `A` to give the final scale, or type `R` to multiply the current scale.
3. `X scale or [XYZ]`: type one value for all three axes, or type `XYZ` to give X, Y and Z one at a time. At the Y and Z prompts, Enter uses the X value.

## Options
| Option | What it does |
|---|---|
| **Absolute** (`A`) | Each axis gets the value typed. An axis that is mirrored (negative) stays mirrored. |
| **Relative** (`R`) | Each axis is multiplied by the value typed; a negative value mirrors it. |
| **XYZ** | Asks for the X, Y and Z values separately. |

## Notes
- The insertion point stays put; attributes are scaled with the block.
- References on locked layers are left as they are. The command line reports how many references changed.
- A value takes arithmetic (`=3/2`); zero is refused.
