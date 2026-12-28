---
summary: Opens the Multileader Style manager, where you create, edit and set the current multileader style.
related: MLEADER, MLSTYLE, DIMSTYLE, TABLESTYLE
ribbon: Annotate tab › Leaders panel; Home tab › Annotation panel (slide-out)
---

## Usage
1. Type `MLEADERSTYLE`, or click the arrow at the corner of the Leaders panel. The style manager opens.
2. Pick a style in the list to see its preview and details. After a click in the list, the Up and Down arrow keys select the style above or below; they stop at the first and the last style.
3. Use the buttons to create a new style, copy, rename or delete a style, set it current, or apply it to selected multileaders.
4. Edit the selected style on its four tabs: **Leader Format** (leader line and arrowhead), **Leader Structure** (leader points, segment angles, landing and scale), **Content** (text settings) and **Block Content** (block settings).

## Options
You can also type a sub-option after the command name, which suits scripts:

| Option | What it does |
|---|---|
| **LIST** (`?`) | Lists the styles with text height, arrow size, landing distance and how many multileaders use each. |
| **NEW** `<name> [property value ...]` | Creates a style, optionally setting properties in pairs, e.g. `NEW NOTE TEXT 2.5`. |
| **SET** `<name> <property> <value>` | Changes one property of a style. |
| **APPLY** `<name> [ALL]` | Gives the style to the selected multileaders, or to every multileader with `ALL`. |
| **INFO** `[ALL]` | Prints which style each selected (or every) multileader uses. |
| **CURRENT** `[<name>]` | Shows the current style, or makes the named style current. |

Properties for NEW and SET: `text_height`, `arrowhead_size`, `landing_distance`, `landing_gap`, `scale` and `arrowhead` (an arrowhead name, or `.` for closed filled).

## Notes
- In the window, the arrowhead size, break size, landing distance, landing gap and text height are lengths in the drawing unit (`2cm`). The overall scale and the block scale take arithmetic (`=3/2`), but not a unit name. **Maximum leader points** is a whole number. A box whose text does not read shows a red edge; put the pointer on it to see the reason.
- New multileaders use the current style. You can also choose it in the style list on the Leaders panel. With multileaders selected, that list shows and sets their style.
- The compare list shows how the selected style differs from another one.
- `MLEADERSTYLE SET <style> <property> <value>` reads a text height, arrowhead size, landing distance or gap as a length (`2.5mm`) and the scale as a factor (`=3/2`); see [Typing numbers](Precision-Drawing#typing-numbers).
