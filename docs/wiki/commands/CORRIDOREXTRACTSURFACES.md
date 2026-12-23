---
summary: Creates static TIN surfaces from a corridor's surfaces, in the Create Corridor Surfaces window.
related: CREATECORRIDOR, CREATESURFACE
---

## Usage
1. Run the command (Civil > Create Ground Data > Surfaces > Create Surface from Corridor).
2. In the window, pick the corridor surfaces to copy; each shows its style and render material.
3. Press **OK**.

## Notes
- Each surface picked becomes a TIN surface named after it with the next free number, "S1 (1)", "S1 (2)"…, on C-TOPO with the corridor surface's style, and the command line reports "Surface 'S1 (1)' created.".
- The new surface keeps a copy of the corridor surface's triangulation as a snapshot; it does not follow later changes to the corridor. A corridor rebuilt here (see REBUILDCORRIDOR) gives its surfaces as they are now; one neither built nor rebuilt has nothing to copy.
- Without corridors the command reports "There are no corridors in the current drawing."; with corridors but no corridor surfaces, "No Corridor Surface exists to create.".
- The command is one undo step.
