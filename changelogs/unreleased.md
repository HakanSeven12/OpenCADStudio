# OpenCADStudio - Unreleased (2026-12-28 to Present)

> **Summary:** A multileader keeps its blocks in a DXF R12.

## Fixes

- **DXF R12:** a multileader keeps its balloon with the number, and an arrowhead that is a block (hakanaktt/acadrust#1966).

## Point clouds

- A point cloud (RCS, RCP) is read in parts and unpacked on all processor cores, straight into the lists that the drawing keeps. The window stands still for a shorter time, and the read takes much less memory. When a disk or network error stops the read, the message names the scan file, and attaching the cloud again reads it again.
- Attaching a point cloud reads its file once. It was read twice, for the prompt or the window and again to place it, which took twice the memory.
