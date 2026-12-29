---
summary: Point cloud setting for the memory cache size.
type: Integer
saved: Drawing
default: 512
related: POINTCLOUDPOINTMAX, POINTCLOUDDENSITY
---

## Values
Accepted values are whole numbers from 0 to 32000, in megabytes. A value outside the range ends the command.

## Notes
- It is the memory for the points that views close to a large LAS file read from it, besides those of the cloud ([`POINTCLOUDATTACH`](POINTCLOUDATTACH-Command#las-and-laz-files)). Points that no view shows any more stay up to this size, so that coming back to a place does not read it again.
- With 0, views show only the points of the cloud.
