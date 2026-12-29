---
summary: Unloads a partial customization file loaded with CUILOAD.
related: CUILOAD, CUI
web: Available in the web app.
---

## Usage
- Type `CUIUNLOAD` alone to list the loaded partial files.
- Type `CUIUNLOAD <group>` to unload one, for example `CUIUNLOAD ET`.

## Notes
- The group's toolbars, menus and workspaces go away at once.
- The keyboard shortcuts it added go away too. The keys you had before you loaded it stay.
- The file you loaded is never deleted. If the group has changes that are not saved to it, `CUIUNLOAD` keeps OCS's copy as `<group>.cui.bak` in the `cui` folder of your settings and says where. In the Customize window, unloading asks first: save, don't save or cancel.
- An unknown group name is reported on the command line.
