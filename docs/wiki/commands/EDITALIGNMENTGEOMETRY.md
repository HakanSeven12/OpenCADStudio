---
summary: Moves a PI of an alignment.
related: CREATEALIGNMENT, EDITPROFILEGEOMETRY, REBUILDCORRIDOR
---

## Usage
1. Select an alignment.
2. Specify a point near the PI to move; the ends of the alignment count.
3. Specify the PI's new place.

## Notes
- Curves and spirals keep their radii and lengths, and must still fit between the PIs. The shape of a spiral (clothoid, Bloss and others) stays too, and so does a spiral on one side only.
- Corridors that are drawn follow the alignment. The edit is one undo step.
- Profiles keep their stations. A shorter alignment whose profiles reach past its new end is refused.
- Many alignments made in other programs are not edited and stay as they are: those with superelevation, offset alignments, and those whose data OpenCAD Studio cannot write again. The command line gives the reason.
