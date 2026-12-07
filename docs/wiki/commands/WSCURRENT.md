---
summary: Switches between the Classic workspace (menu bar and toolbars) and the Ribbon workspace, or shows which one is current.
related: RIBBON, MENUBAR, TOOLBAR
---

## Usage
- Type `WSCURRENT`: it shows the current workspace and asks `Enter new value [Classic/Ribbon]:`. Answer `Classic` or `Ribbon` to switch, or press Enter to keep the current one.
- `WSCURRENT Classic` or `WSCURRENT Ribbon` as one line switches at once. Start the line with `>` so that Space does not end the entry (`>WSCURRENT Classic`), or use it in a script.

## Options
| Option | What it does |
|---|---|
| **Classic** (`C`) | Hides the ribbon and shows the menu bar. If no toolbar is shown yet, the Draw, Modify, Layers and Properties toolbars appear. |
| **Ribbon** (`R`) | Shows the ribbon again. |

## Notes
- The choice is saved with your settings.
