---
summary: Compares the layers, linetypes and styles of the drawing with its standards files, and fixes the differences.
related: STANDARDS, LAYTRANS, PURGE
web: Not available in the web app, which cannot read the standards files.
---

## Usage
1. Attach a standards file with [`STANDARDS`](STANDARDS-Command).
2. Run the command. The window lists every layer, linetype, text style and dimension style that differs from the standard or is not in it.
3. Select a row. The table below shows each property in the drawing and in the standard.
4. Click **Fix**, **Fix All of This Kind** or **Skip**.

A name that is in the standard gets the properties of the standard. For a name that is not, choose the one to use instead under **Replace with**: the objects move over to it, and the old one is removed.

## Command-line form
`-CHECKSTANDARDS` with **Report** writes the differences and their number to the command line. With **Fix** it first corrects every name that is in the standard. While a script runs, `CHECKSTANDARDS` writes the report too.

## Notes
- Whether a layer is on, frozen or locked is not compared and does not change.
- Names from external references and the layer `Defpoints` are not checked.
- A standards file with no linetype besides `Continuous` allows no other: every other linetype of the drawing is listed.
- `DIMJOGANG` of a dimension style is not compared.
