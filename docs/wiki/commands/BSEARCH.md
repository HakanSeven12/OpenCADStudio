---
summary: Finds copies of a group of objects by their geometry and turns them into block references.
related: BLOCK, BLOCKREPLACE, COUNT, OVERKILL
---

## Usage
1. Run the command and select the objects of one copy, for example of one chair.
2. All other groups with the same geometry are found: moved, turned and mirrored. Each is highlighted and has a number.
3. Click a group, or type its number, to leave it out or to take it back.
4. Press Enter and give the name of a new block, or of a block the drawing already has.
5. For a new block, specify the base point, or press Enter for the lower left corner.

The groups are replaced by references of the block in one undo step.

## Options
- **Scaled:** also find groups of another size. Off by default.
- **Mirrored:** also find mirrored groups. On by default. A group that holds text is never matched mirrored, because the text would read backwards.
- **Properties:** the objects must be on the same layer and have the same color and linetype. On by default.
- **Tolerance:** how far a point may be from its place, in percent of the size of the group.

## Notes
- The objects of the current space on visible, unlocked layers are searched.
- Dimensions, leaders, tables, solids and similar objects cannot be compared. Select the group without them.
- An existing block is used only when it has the same geometry as the group.
