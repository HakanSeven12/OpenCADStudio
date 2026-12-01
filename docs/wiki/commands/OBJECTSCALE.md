---
summary: Opens a dialog where you add or remove annotation scales on one annotative object.
related: ANNOSCALE, ANNORESET, SCALELISTEDIT
ribbon: Annotate tab › Annotation Scaling panel
---

## Usage
1. Select one annotative object, such as text, multiline text, a block reference or a multileader.
2. Run the command. The Annotation Object Scale dialog opens.
3. The list shows the scales of the selected objects. Click a scale to select it; Ctrl+click adds or removes one, and Shift+click selects a run. Use the Up and Down arrow keys to move through the list, and Shift+Up or Shift+Down to extend the selection. The keys stop at the first and the last scale.
4. Click **Add...** to add scales from the drawing's scale list, or **Delete** to remove the selected scales.
5. Click **OK** to apply the changes as one undo step, or **Cancel** to drop them.

## Command-line form
- `OBJECTSCALE ADD` adds the current annotation scale to the selected objects. `OBJECTSCALE ADD <scale>` adds the named scale.
- `OBJECTSCALE DELETE` removes the current annotation scale; `OBJECTSCALE DELETE <scale>` removes the named one.
- Without a selection, these forms ask you to select objects first. They suit scripts. On the ribbon they are the **Add Current Scale** and **Delete Current Scale** items of the Annotation Scaling drop-down.

## Notes
- The dialog needs exactly one selected object. If the object does not support annotation scales, a message says so.
