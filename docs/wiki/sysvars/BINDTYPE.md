---
summary: Sets how binding an external reference names its layers, styles and blocks.
type: Integer
saved: Program settings
default: 0
related: XREF, XBIND
---

- 0: Bind. The reference's symbols are renamed `reference$0$name`, so they never meet the drawing's own.
- 1: Insert. The symbols keep their own names, as if the drawing had been inserted; where the drawing already has a symbol of that name, the drawing's own is used.

## Notes
- Applies to Bind in the External References palette and to `-XREF` Bind.
