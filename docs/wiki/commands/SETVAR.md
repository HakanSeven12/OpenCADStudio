---
summary: Reads or changes the value of a system variable from the command line.
related: OPTIONS
---

## Usage
1. Enter the variable name.
2. Enter the new value, or press Enter to only show the current value.

## Command-line form
You can give both on one line, for example `SETVAR LTSCALE 2`. Use `SETVAR ?` to list the variables that SETVAR knows.

## Notes
- Some variables are read-only, for example `CLAYER`, `CELTYPE` and `TEXTSTYLE` in the list.
- Many variables can also be typed directly at the command prompt without SETVAR.
- A number takes arithmetic (`SETVAR PICKBOX =2*4`). A length (`TEXTSIZE`, `PDSIZE`, `THICKNESS`, `ELEVATION`, `TRACEWID`) takes unit names and is in the drawing's unit (`SETVAR TEXTSIZE 1cm`). `HPGAPTOL`, `DONUTID`, `DONUTOD`, `PLINEWID`, `CENTEREXE`, `SKETCHINC` and `COMPARETOLERANCE` are lengths too. `ANGBASE` and `SNAPANG` are in degrees; an angle unit name converts (`SETVAR SNAPANG 100g` is 90). A variable typed with its value reads the same way (`LTSCALE =2*3`, `PDSIZE 1cm`). A dimension variable that is a size (`DIMASZ`, `DIMTXT`, `DIMGAP`, `DIMEXO` and the like) is a length in the drawing's unit (`DIMASZ 2cm`); a factor (`DIMSCALE`, `DIMLFAC`, `DIMTFAC`) takes arithmetic but not a unit name. See [Typing numbers](Precision-Drawing#typing-numbers).
- SETVAR shows the value of `TEXTSIZE`, `PDSIZE`, `THICKNESS`, `ELEVATION`, `TRACEWID`, `HPGAPTOL`, `SKETCHINC` and `COMPARETOLERANCE` in the drawing's units, for example `<1'-6">` in an architectural drawing. It shows `LTSCALE`, `CELTSCALE`, `CMLSCALE` and `SKTOLERANCE` with every decimal place that LUPREC sets, for example `<1.0000>`. The dimension variables show the same way: a size in the drawing's units, a factor with every decimal place.
