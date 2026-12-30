---
summary: Changes the layer, colour, linetype, linetype scale, lineweight or transparency of selected objects at the command line.
related: PROPERTIES, MATCHPROP, SETBYLAYER
---

## Usage
1. Select the objects, or run `CHPROP` and select them, then press Enter.
2. At "CHPROP  property  [Layer / Color / Linetype / LtScale / LWeight / Transparency]:", type a property.
3. Type the new value and press Enter. The property prompt comes back for the next property.
4. Press Enter at the property prompt. All the properties are set in one step and the command reports how many objects were updated.

## Options
| Option | What it does |
|---|---|
| **Layer** (`LAYER`) | Moves the objects to the layer you name. |
| **Color** (`COLOR`) | Sets the colour by name or number: 1–255, 256 for ByLayer, 0 for ByBlock. |
| **Linetype** (`LINETYPE`, `LT`) | Sets the linetype you name. |
| **LtScale** (`LTSCALE`) | Sets the linetype scale of the objects. |
| **LWeight** (`LWEIGHT`) | Sets the lineweight in millimetres, for example `0.5`, or ByLayer, ByBlock or Default. Only the standard lineweights are accepted. |
| **Transparency** (`TRANSPARENCY`) | Sets the transparency, from 0 to 90 percent. |

## Command-line form
You can give the property and value on one line, for example `CHPROP COLOR 1` or `CHPROP LAYER Walls`. This works on the objects that are selected and suits scripts. At the prompts a script can give several, ended by an empty answer: `CHPROP ALL "" COLOR 1 LAYER Walls ""`. A property name can be shortened as long as no other begins the same way, for example `CHPROP C 1`.

## Notes
- Objects on locked layers are not changed.
- An invalid value, such as a layer that does not exist, prints an error and leaves that property as it was.
- The change can be undone with [`UNDO`](UNDO-Command).
