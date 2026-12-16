---
summary: Stores the scale value for OLE objects in model space that is kept in the drawing file.
type: Real
saved: Drawing
default: 1.0
related: INSERTOBJ, OLEFRAME, OLEHIDE
---

## Values
Any number of 0 or more. A negative value is refused.

## Notes
- Stored with the drawing; it does not change anything in Open CAD Studio yet.
- The prompt shows the value with all the decimal places that LUPREC sets, for example `<1.0000>`. A typed value can use arithmetic (`=1/2`).
