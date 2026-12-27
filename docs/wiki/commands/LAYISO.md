---
summary: Isolates the layers of the selected objects by turning off, or locking, every other layer.
related: LAYUNISO, LAYOFF, LAYFRZ, LAYWALK, ISOLATEOBJECTS
ribbon: Draw tab › Layers panel
---

## Usage
1. Select objects. If objects are already selected, their layers are isolated at once.
2. Otherwise, at the `Select objects or [Settings]:` prompt, pick the objects and press Enter, or type an option.
3. All other layers are turned off, or locked, depending on the setting.

## Options
| Option | What it does |
|---|---|
| **Settings** (`SE`) | Asks how other layers are treated: **Off** turns them off; **Lock and Fade** locks them, so they stay visible but faded and cannot be edited. Then you select the objects. |

## Notes
- In the [Layer Manager](LAYERS-Command), select the layer rows, right-click one of them and choose **Isolate Layer**. This also works for layers with no objects.
- If the current layer is outside the selection, one of the isolated layers becomes current. `LAYUNISO` restores the previous current layer.
- The setting stays for the drawing until you change it. The default is **Off**.
- To return the layers to how they were, use [`LAYUNISO`](LAYUNISO-Command).
- The change can be undone.
