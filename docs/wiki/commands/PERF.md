---
summary: Turns the performance panel on or off.
ribbon: Manage tab › Performance panel
---

## Usage
1. Type `PERF`. The performance panel opens, or closes if it is already open.

## Notes
- The panel shows a running log of how long drawing and interaction take, and a summary of the last geometry update (time, number of wires).
- Use **Copy** to copy the log, for example into a bug report, and **Clear** to empty it. The copy ends with the ten slowest frames and what each of them drew, and with the ten frames that a pan or zoom waited for longest, so there is no hurry after a stutter.
- Copy the log to inspect `cpu-view-memory-json` snapshots for the active viewport and `gpu-live-json` for logical GPU resources. CPU cache estimates can overlap and exclude allocator overhead. OS process counters are reported separately when available. Compare fit-all, zoom, and pan using the same drawing.
- Start a native build with `PERF=1` and `PERF_FRAME_MEMORY=1` to record `frame-memory-json` for cold viewport uploads. Checkpoints cover fills, text, wire and block uploads, overlays, and GPU frame completion. The wgpu backend allocator report covers its own reservations and allocations. The completion callback reports process memory only and does not wait on the GPU.
- Set `OCS_DX12_SPLIT_UPLOAD=0` for a comparison run with DX12 and Vulkan cold uploads left in a single submission. Keep the same drawing, camera and viewport size when comparing checkpoints.
