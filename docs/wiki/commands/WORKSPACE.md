---
summary: Makes a workspace current, saves what is on screen as one, renames or deletes one, opens the Workspaces page, or lists the workspaces.
related: WSCURRENT, WSSAVE, WSSETTINGS, WSAUTOSAVE, CUI
---

## Usage
Type `WORKSPACE` and pick an option. A workspace's name typed at the first prompt makes it current.

## Options
| Option | What it does |
|---|---|
| **setCurrent** (`C`, Enter) | Asks a name and switches to that workspace, as [`WSCURRENT`](WSCURRENT-Command) does. Its On Switch commands run. |
| **SAveas** | Asks a name and keeps what is on screen (toolbars, palettes, menu bar, ribbon) as that workspace, as [`WSSAVE`](WSSAVE-Command) does. |
| **Rename** | Asks the workspace and its new name. It keeps its ID, toolbars and place in the switch lists. |
| **Delete** | Asks the workspace, then asks again before deleting it. The last workspace cannot be deleted. When the current one goes, the default workspace is used. |
| **SEttings** | Opens the Workspaces page of the Customize window, as [`WSSETTINGS`](WSSETTINGS-Command) does. |
| **?** | Lists the workspaces and says which one is current. |

## Notes
- In a script, give the option and the names on one line, names in quotes: `WORKSPACE R "My Space" "Drafting"`.
- Rename and Delete change your own customization file. A workspace of a loaded partial file is changed there too, as the Workspaces page does.
