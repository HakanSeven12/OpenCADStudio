---
summary: Switches to another workspace (Drafting & Annotation, 3D Basics, 3D Modeling, Classic, or one saved with WSSAVE), or shows which one is current.
related: WSSAVE, RIBBON, MENUBAR, TOOLBAR
---

## Usage
- Type `WSCURRENT`: it shows the current workspace and asks `Enter new value [Drafting & Annotation/3D Basics/3D Modeling/Classic/Ribbon]:`. Answer with a workspace's name, or press Enter to keep the current one.
- `WSCURRENT 3D Modeling` as one line switches at once. Start the line with `>` so that Space does not end the entry (`>WSCURRENT 3D Modeling`), or use it in a script.
- A name only has to be typed far enough to be unique, without spaces or punctuation: `3dm` is 3D Modeling.
- The gear button on the status bar lists the same workspaces.

## Options
| Option | What it does |
|---|---|
| **Drafting & Annotation** | The ribbon, with the 2D tabs: the Solid, Surface and Mesh tabs are hidden. |
| **3D Basics** | The ribbon with Home, Solid, Insert, View and Manage. |
| **3D Modeling** | The ribbon with every tab, the Solid, Surface and Mesh tabs included. |
| **Classic** (`C`) | Hides the ribbon and shows the menu bar. If no toolbar is shown yet, the Draw, Modify, Layers and Properties toolbars appear. |
| **Ribbon** (`R`) | Shows the ribbon again and leaves its tabs as they are. |
| *a saved name* | A workspace saved with WSSAVE: its layout and the ribbon tabs and panels it hides. |

## Notes
- A built-in workspace decides only the standard tabs; the Civil tab and plugin tabs keep what you chose for them.
- The choice is saved with your settings.
