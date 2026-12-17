---
summary: Adds a group of station or vertical curve labels to a profile in a profile view.
related: CREATEPROFILE, CREATEPROFILEVIEW, ADDALIGNMENTLABELGROUP
---

## Usage
1. `Select a profile to label`.
2. `Select the profile view to label it in`.
3. `Press Enter to add the label group or [Kind]`: press Enter, or type `K` first and choose the kind (type part of a name, or `?` to list them):
   - **Stations** (the default) or **Minor stations**: labels at the profile's stations.
   - **Horizontal geometry points**: labels where the alignment's geometry changes.
   - **Sag curves** or **Crest curves**: labels on the vertical curves of that kind.

## Notes
- The group takes the drawing's first label group style; a drawing without one gets a style named "Label Group". It goes on the current layer.
