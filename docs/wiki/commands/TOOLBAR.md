---
summary: Lists the toolbars, and shows, docks, floats or hides one (or all) by name.
related: CUI, CUILOAD, WSCURRENT, RIBBON, RIBBONCLOSE
---
## Usage
- Type `TOOLBAR` alone to list every toolbar. A `●` marks the ones shown now.
- Type `TOOLBAR <name>` to toggle one toolbar, for example `TOOLBAR Dimension`. Give its name as shown, or its alias (`object-snap`); a name with spaces may be quoted.
- Add an option after the name to set where it goes, for example `TOOLBAR Dimension Bottom`.
- Use `All` for every toolbar: `-TOOLBAR All Hide` hides them all.

## Options
| Option | What it does |
|---|---|
| `Show` (`S`) | Shows it where it was last, or at its default place. A shown toolbar stays where it is. |
| `Hide` (`H`) | Hides it. |
| `Left` (`L`), `Right` (`R`), `Top` (`T`), `Bottom` (`B`) | Docks it at that side of the window, at the end of the innermost row there. A row too long for the window wraps into a new row. |
| `Float` (`F`) | Floats it over the drawing. |

## Notes
- `-TOOLBAR` does the same as `TOOLBAR`.
- Each workspace keeps its own toolbars and their places (see [`WSCURRENT`](WSCURRENT-Command)).
- Ribbon panels are not toolbars. Drag a panel off the ribbon to float it.
- Toolbars from a partial customization file have its group name in front, for example `TOOLBAR ET:Blocks`.
- The toolbars hide on a clean screen and on the Start tab.
