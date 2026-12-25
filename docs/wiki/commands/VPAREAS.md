---
summary: Outlines in model space the area of each layout viewport, with its layout name and scale.
related: MVIEW, VPCLIP, LAYOUT
---

The Model tab shows which part of the model each layout viewport shows. You see what is on two sheets and what is on no sheet.

## Usage
1. Run `VPAREAS`, or select **View › Viewport Areas**. There are no prompts.
2. The Model tab shows the outline of each viewport on each layout. A label at the top-left corner of the outline gives the layout name and the scale, for example `A-101  1:50`.
3. Double-click an outline or its label to open its layout.
4. Run `VPAREAS` again to remove the outlines.

## Notes
- The menu item has a check mark when the outlines are on. When they are off, it is grayed out if the drawing has no viewport whose area can be shown.
- A clipped viewport shows its clip boundary. A rotated viewport view shows a rotated outline.
- These viewports have no outline: viewports that are off, perspective views, and views that are not plan views (elevations, isometric views).
- The outlines are for display only. They do not plot, you cannot select them or snap to them, and they are not saved in the drawing.
- The setting is saved with your settings and applies to all drawings.
- A double-click on an object over an outline edits the object, as before.
- The double-click opens a layout only with `PICKFIRST` on.
