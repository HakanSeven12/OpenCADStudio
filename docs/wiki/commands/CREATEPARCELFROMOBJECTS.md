---
summary: Converts lines, arcs and polylines into lot lines and the parcels they enclose, with a window for site, style, layers and labels.
related: CREATEPARCEL, CREATEPARCELBYLAYOUT, CREATEPARCELROW, ADDPARCELSEGMENTLABEL, ADDPARCELTABLE
---

## Usage
1. `Select lines, arcs, or polylines to convert into parcels or [Xref]`: select the objects and press Enter. **Xref** picks objects one by one inside attached references (`Select from XREF`).
2. In the **Create Parcels - From objects** window set:
   - **Site**: the drawing's last site to start with (a new `Site 1` in a drawing without sites). The buttons beside it make a new site (Site Properties opens for it) or take the site of an object you pick.
   - **Parcel style**: its menu can also make, copy, edit or pick a style from the drawing.
   - **Parcel layer** and **Parcel segment layer**: a layer that does not exist is made.
   - **Area label style**, and **Automatically add segment labels** with the line and curve segment label styles.
   - **Erase existing entities** (on): the selected objects are erased after conversion.
3. Press **OK**.

## Notes
- Every area the lot lines enclose becomes a parcel. Lines on one site interact, so a new line can split an existing parcel.
- Polyline arcs stay arcs; a closed polyline makes a closed lot line.
- Once objects are picked with **Xref**, objects selected before it are left out. Objects from references are not erased, and the erase switch is not shown for them.
- With automatic segment labels, each piece of a lot line between crossings with the other new lines is labelled at its middle.
- The whole conversion is one undo step.
