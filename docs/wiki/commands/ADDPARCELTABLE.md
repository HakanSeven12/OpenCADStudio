---
summary: Places a parcel area table (Parcel, Area, Perimeter, Points) for the selected parcels.
related: ADDPOINTTABLE, CREATEPARCELBYLAYOUT, ADDPARCELSEGMENTLABEL
---

## Usage
1. Select parcels and press Enter. Press Enter without selecting anything to list every parcel in model space.
2. Specify the insertion point of the table.

## Notes
- **Parcel** is the parcel's name as its area label shows it.
- **Area** and **Perimeter** are measured on the parcel's outline in drawing units, with the drawing's linear precision (LUPREC). An arc side is measured along its chords.
- **Points** lists the numbers of the COGO points that sit on the parcel's corners, in order around the parcel; consecutive numbers are shortened to a range (`1,2,3-12,31`).
- The table uses the current table style, as ADDPOINTTABLE does. It is an ordinary table: it does not update when the parcels change.
- The command is also in the **Tables** list of the Annotate tab in the Civil workspace.
