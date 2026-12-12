---
summary: Turns the performance panel on or off.
---

## Usage
1. Type `PERF`. The performance panel opens, or closes if it is already open.

## Notes
- The panel shows a running log of how long drawing and interaction take, and a summary of the last geometry update (time, number of wires).
- Use **Copy** to copy the log, for example into a bug report, and **Clear** to empty it.
- Copy the log to inspect `cpu-view-memory-json` snapshots for the active viewport and `gpu-live-json` for logical GPU resources. CPU cache estimates can overlap and exclude allocator overhead. OS process counters are reported separately when available. Compare fit-all, zoom, and pan using the same drawing.
