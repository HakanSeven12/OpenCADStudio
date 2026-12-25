---
summary: Sets the angle increment of polar tracking, in degrees.
type: Real
saved: Program settings
default: 45
related: POLAR, DSETTINGS, SNAPANG
---

## Values
An angle in degrees, above 0 and up to 360. An angle with a unit name converts (`100g`).

## Notes
- The menu of the Polar button on the status bar and the Drafting Settings dialog set the same increment.
- A LISP routine reads and sets it in radians, as every angle.
