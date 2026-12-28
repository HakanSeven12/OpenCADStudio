---
summary: Browses the blocks, layers, layouts, linetypes and styles of an open or saved drawing and adds the picked ones to the current drawing.
related: CONTENTBROWSER, LAYER, BLOCKSPALETTE
ribbon: Insert tab › Content panel; View tab › Palettes panel
---

## Usage
1. Start the command (`ADC` or `DC`). The Design Center window opens.
2. Under **Drawings**, pick one of the open drawings, or click **Browse...** to read a DWG or DXF file from disk.
3. Under **Named Objects**, pick Blocks, Dimension styles, Layers, Layouts, Linetypes, Multileader styles or Text styles.
4. Click items to pick them (click again to unpick), or click **Select All**.
5. Click **Add to Drawing**.

## Notes
- The **Design Center** button on the ribbon opens the palette, and closes it when it is open. The command only opens it.
- After a click under **Drawings** or **Named Objects**, Up and Down select the row above or below in that list, as a click does. They stop at the first and the last row. A click in the drawing or a typed command gives the keys back.
- What an item needs comes with it: a layer's linetype, a dimension style's text style and arrow blocks, the blocks nested in a block.
- A layout comes with its page setup and its paper-space objects, and what they use, as `LAYOUT` › Template adds it. A layout name the drawing already has gets a ` (2)` suffix, and the first added layout becomes current.
- Any other item whose name the current drawing already has is skipped; its definition there is kept. The command line reports how many items were added and skipped.
- Drawings picked with Browse... stay listed the next time the window opens. Right-click one for **Reload**, which reads the file again, **Remove from List** and **Remove All from List**. The files themselves stay on disk. **Move to Top**, **Move Up**, **Move Down** and **Move to Bottom** change its place among these drawings, and **Open File** opens it in a tab. Open drawings leave the list when you close them.
- A file is listed once: picking it again with Browse... reads it again.
- One Undo removes everything an Add brought in.
