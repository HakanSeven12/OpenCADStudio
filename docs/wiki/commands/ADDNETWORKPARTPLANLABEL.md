---
summary: Labels pipes and structures of a pipe network in plan.
related: CREATEPIPENETWORK, ADDSPANNINGPIPEPLANLABEL, ADDNETWORKPARTPROFLABEL
---

## Usage
1. `Select pipes and structures to label`: each pipe gets a pipe label and each structure a structure label.

## Notes
- The drawing must already hold a pipe label (for pipes) or a structure label (for structures): the new labels copy its form and take its label style. In a drawing without one the command stops and names the label it needs.
- The labels go on the current layer, as one undo step.
