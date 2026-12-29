---
summary: Opens the Blocks palette, where you browse blocks and insert them into the drawing.
related: BLOCKSPALETTECLOSE, INSERT, BLOCK, BEDIT
ribbon: Insert tab › Block panel; View tab › Palettes panel
web: The Libraries tab cannot browse for a folder in the web app.
---

## Usage
1. Run the command. The Blocks palette opens on the tab you used last, also after a restart.
2. Choose a tab:
   - **Current Drawing**: the blocks defined in this drawing.
   - **Recent**: blocks you inserted recently.
   - **Favorites**: blocks you added to your favorites.
   - **Libraries**: drawings and blocks from a library folder you choose. Click a sub-folder to open it, **Up** to go
     back. The tab opens again in the folder it showed last, unless `BLOCKNAVIGATE` names a folder.
3. Type in the filter box to narrow the list. The wildcards `*` and `?` work.
4. Set the insertion options, then click a block to insert it.

## Options
| Option | What it does |
|---|---|
| **Insertion Point** | When on, you specify the insertion point on screen. |
| **Scale** / **Uniform Scale** | When on, you specify the scale on screen. When off, the X, Y and Z factors you type are used; with **Uniform Scale** you type one factor. A factor takes arithmetic (`=3/2`) but no unit names. |
| **Rotation** | When on, you specify the rotation on screen. When off, the angle you type is used: in degrees, whatever the drawing's angle unit, unless you type a unit name (`100g`). |
| **Repeat Placement** | Keeps inserting the same block until you cancel. |
| **Explode** | Inserts the block as separate objects instead of a block reference. |

## Notes
- The **Blocks** button on the ribbon opens the palette, and closes it when it is open. The command only opens it.
- Right-click a block for more actions: **Insert**, **Open Drawing** (a library drawing, or a whole drawing on the
  Recent or Favorites tab, opens in its own tab for editing), **Show Blocks** (a library drawing), **Redefine**, **Add to Favorites** or **Remove from Favorites**, **Edit Block** and **Remove Block** (or **Remove from List** on the Recent and Favorites tabs).
- The view can show the blocks as icons in several sizes, as a list or with details.
- A box whose text does not read has a red edge; rest the pointer on it to see why.
- You can also drag a block into the drawing. It is placed where you drop it, with the typed scale and rotation.
- The palette can also insert a whole DWG or DXF file as a block.
- The **Auto-Placement** switch is remembered but does not change how blocks are placed yet.
