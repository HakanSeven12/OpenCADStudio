---
summary: Sets the current annotation scale, which sizes annotative objects.
type: String
saved: Drawing
default: 1:1
related: ANNOSCALE, ANNOALLVISIBLE, ANNOAUTOSCALE, MSLTSCALE
---

## Values
A scale from the drawing's scale list, such as `1:50`, `2:1` or `1/2" = 1'-0"`, or a plain factor. A scale that is not in the list joins it.

## Notes
- [`ANNOSCALE`](ANNOSCALE-Command) sets the same value. Typing `CANNOSCALE` alone starts the same prompt.
- When [`ANNOAUTOSCALE`](ANNOAUTOSCALE-System-Variable) is on, a new scale is also added to existing annotative objects.
