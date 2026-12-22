---
summary: Leaves kinds of objects out of the rollover highlight.
type: Bitcode
saved: Program settings
default: 7
related: SELECTIONPREVIEW, PICKLOCKED, XREF
---

The value is the sum of the kinds left out:

- 0: Nothing is left out.
- 1: Objects on locked layers (whether they light follows PICKLOCKED, as picking does).
- 2: External references.
- 4: Tables.
- 8: Multiline text.
- 16: Hatches.
- 32: Objects in groups.

## Notes
- Only the highlight under the cursor is affected; the objects can still be picked.
