# OpenCADStudio - Unreleased (2026-12-28 to Present)

> **Summary:** Point clouds attach faster and with much less memory.

- A point cloud (RCS, RCP) is read in parts and unpacked on all processor cores, straight into the lists that the drawing keeps. The window stands still for a shorter time, and the read takes much less memory. When a disk or network error stops the read, the message names the scan file, and attaching the cloud again reads it again.
- Attaching a point cloud reads its file once. It was read twice, for the prompt or the window and again to place it, which took twice the memory.
