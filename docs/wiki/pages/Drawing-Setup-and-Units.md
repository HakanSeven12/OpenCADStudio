# Drawing Setup and Units

A drawing's geometry is just numbers. Three separate settings decide what those numbers mean and how they are shown, and it helps to keep them apart:

| Question | Setting | Changes the geometry? |
|---|---|---|
| How are lengths and angles **written**? | `LUNITS`, `LUPREC`, `AUNITS`, `AUPREC` | No |
| What does **one unit measure** (a millimetre, an inch, a metre)? | `INSUNITS` | No |
| **Convert** the drawing to another unit | `DWGUNITS` | Yes |

## The Units dialog

`UNITS` (`UN`) opens the drawing units. The same choices are on the status bar's units button.

**Length type** (`LUNITS`):

| Type | Example |
|---|---|
| Decimal | 33.5000 |
| Architectural | 2'9 1/2" |
| Engineering | 2'-9.5000" |
| Fractional | 33 1/2 |
| Scientific | 3.3500E+01 |

**Angle type** (`AUNITS`): decimal degrees (45.0000), degrees/minutes/seconds (45d0'0"), grads (50.0000g), radians (0.7854r) or surveyor's units (N 45d0'0" E). Each format carries its own mark, so a written angle says which kind it is.

**Precision** (`LUPREC`, `AUPREC`) sets how many decimals (or how fine a fraction) are shown.

The command line uses these settings too: prompt defaults and the values that `ID`, `DIST`, `LIST`, `DBLIST` and `MASSPROP` show.

**Angle direction.** `ANGBASE` sets where 0° points (east by default) and `ANGDIR` whether angles count counter-clockwise (default) or clockwise. Survey drawings often use north as 0° and clockwise angles.

Whatever format is set, you can type values in it: `5'-6 1/2"` in architectural units, `N45d20'6"E` as a bearing. Unit names and arithmetic work too (`2m + 45cm`); see [Typing numbers](Precision-Drawing#typing-numbers).

## Insertion units

`INSUNITS` labels what one drawing unit measures. Nothing moves when you change it. Its job is to tell other drawings how to read this one: when a block, drawing or reference is inserted, its units and the target's units decide the scale, so a detail drawn in millimetres lands at the right size in a plan drawn in metres.

A side with no units (Unitless) is not converted. To give it units, set [`INSUNITSDEFSOURCE`](INSUNITSDEFSOURCE-System-Variable) for inserted content and [`INSUNITSDEFTARGET`](INSUNITSDEFTARGET-System-Variable) for the current drawing, or **Options** › **User Preferences** › **Insertion scale**. Both are 0 by default, so a unitless block keeps its size.

## Imperial and metric drawings

A drawing records whether it is imperial or metric (MEASUREMENT: 0 imperial, 1 metric). A new drawing is metric. A drawing from an imperial template or user can be imperial. In an imperial drawing, a new hatch uses each pattern at its size in inches, so a pattern looks the same at scale 1 in both kinds of drawing. A linetype from the built-in catalog loads at its size in inches too, so it looks the same at a linetype scale of 1. The ISO patterns and linetypes keep their millimetre size.

## Converting a drawing

`DWGUNITS` converts the drawing to another unit: it changes the unit label **and** scales the geometry, so a drawing in inches becomes the same drawing in millimetres. Use it when you really want the numbers to change.

## Limits

`LIMITS` sets a rectangular drawing area. The grid shows only inside it, and with `LIMCHECK` on you cannot pick points outside it. `ZOOM` › **All** shows the limits or the extents, whichever is larger.

## Starting from a template

A template (`.dwt`) is a drawing kept as a starting point: units, layers, text and dimension styles, layouts and title blocks already set. `QNEW` (**Ctrl+N**) uses the default template from **Options › Files**; `NEW` asks which one. Save any drawing as `.dwt` to make your own.

## Drawing properties

`DWGPROPS` records a title, subject, author, keywords and your own properties in the drawing, and shows statistics such as when it was created and how long it has been edited. Fields in title blocks can show these values.

For properties of single objects, such as a material or an order number, use [`PROPERTYSET`](PROPERTYSET-Command).

## Geographic location

`GEOGRAPHICLOCATION` sets the root drawing's coordinate reference system (CRS) in native `GEODATA`, using an EPSG code such as `EPSG:5514`, a WKT definition, or a MapGuide XML definition carrying an EPSG alias. It preserves the other geographic metadata, works as one undo step, and persists in DWG and DXF. A `GEODATA` the dialog creates defaults north to +Y, up to +Z, and sets its unit scales from `INSUNITS` (a unitless drawing keeps a 1.0 scale); the XML the drawing stores follows the MapGuide shape so external CAD libraries can read it back.

This declaration does not reproject geometry or change drawing units. In particular, an EPSG:5514 drawing already containing Krovak east/north metres keeps those coordinates, including negative values. Missing or unreadable CRS metadata must be chosen explicitly; OCS does not infer it from coordinates or `INSUNITS`.

When a drawing carries geographic data, the status bar shows the coordinate system's name; hover it for the details. Georeferenced images (with geo tags or a world file) can be attached at their own location; see [References and Underlays](References-and-Underlays). Interactive `PDFATTACH` offers automatic GeoPDF placement when every selected page has a CRS equivalent to the drawing CRS and an affine representable without shear or reflection. The option can be cleared for manual placement; unsupported or mixed selections use the manual controls.
