---
summary: Opens the Tool Palettes panel, where you keep blocks and drawing tools on palette tabs and use them with one click.
related: TOOLPALETTESCLOSE, INSERT, BLOCK
ribbon: View tab › Palettes panel; Manage tab › Customization panel
---
## Usage
1. Run `TOOLPALETTES`. The Tool Palettes panel opens in the dock.
2. Click a tool to insert its block into the current drawing, or to start the command it runs.

## Panel
| Control | What it does |
|---|---|
| **Search tools** | Filters the tools on the current palette by name. |
| **Add Selected** | Adds the selected objects to the current palette. A block reference becomes a block tool, with its scale and rotation; any other object (a line, a dimension, a hatch, a text…) becomes a tool that runs the command which draws it (`LINE`, `DIMLINEAR`, `HATCH`, `TEXT`…). |
| Block list and **+** | Picks a block defined in the current drawing and adds it to the palette. |
| **New palette name** and **+** / **−** | Creates a new palette tab, or deletes the current one (the last tab cannot be deleted). |
| Palette tabs | The vertical tabs at the side switch between palettes. |
| Tool row buttons | Move a tool up or down, or remove it. |
| **Layer** | Shows under the list for the tool last clicked. **Use current** draws on the current layer; a named layer is made current while the tool's command runs (and made in the drawing when it has none), and the layer that was current comes back when the command ends. |
| **Insertion point** | When on, you pick the insertion point after clicking a tool. |
| **Explode** | When on, the block is exploded after insertion. |

## Notes
- The **Tool Palettes** button on the ribbon opens the palette, and closes it when it is open. The command only opens it.
- A tool stores a full copy of its block definition, so you can insert it into any drawing, also after a restart.
- Dynamic and annotative blocks show a badge next to their name, and a tool with a layer of its own shows that layer.
- The panel's open state and its palettes are saved with your settings.
- You can open or close the panel while another command is running.
