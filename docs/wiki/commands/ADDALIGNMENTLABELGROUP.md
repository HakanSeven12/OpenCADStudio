---
summary: Adds a group of station or geometry point labels along an alignment.
related: CREATEALIGNMENT, ADDPROFILELABELGROUP, ADDSTATIONEQUATIONS
---

## Usage
1. `Select an alignment to label`.
2. `Press Enter to add the label group or [Kind/Increment]`: press Enter, or first set options:

| Option | What it sets |
|---|---|
| **Kind** | Major stations (the default), Minor stations or Geometry points (type part of a name, or `?` to list them). |
| **Increment** | The distance between the labels (25 when not given). It must be positive. |

## Notes
- **Major stations**: a label at the start, at every increment along the alignment and at the end.
- **Minor stations**: a label at every increment from the start.
- **Geometry points**: one label at each geometry point (begin, end and the points between); the increment is not used.
- The group takes the drawing's first label group style; a drawing without one gets a style named "Label Group". It goes on the current layer.
