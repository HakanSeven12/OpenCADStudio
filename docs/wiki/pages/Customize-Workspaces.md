# Customize: Workspaces

Part of the Customize window, opened with [`CUI`](CUI-Command). A workspace is a set of menus, toolbars, palettes and ribbon tabs you switch to in one go. [Workspaces and Toolbars](Workspaces-and-Toolbars#workspaces) lists those that come with OCS.

![The Workspaces page with a workspace unfolded](images/screens/customize-workspaces.png)

## Example: a workspace with only your tabs
1. Open [`CUI`](CUI-Command) and choose **Workspaces**.
2. Right-click **Workspaces**, choose **New workspace…** and type a name.
3. Unfold the workspace and its **Ribbon** list. Right-click a tab you do not need and choose **Remove**.
4. Pick **Ribbon**: the list on the right has all tabs. Drag one of your own into the workspace.
5. Choose **Apply**, then switch to the workspace with the gear in the status bar.

## Contents of a workspace
The **Workspaces** node lists the workspaces and separators in the order the switch lists show them. Drag a row to move it. Unfold a workspace to see its **Menus**, **Toolbars**, **Palettes**, **Ribbon** (its tabs) and **On Switch** tools. Double-click a menu, toolbar or ribbon tab of yours there to open it on its own page. Under **Palettes**, a palette the switch does not show is greyed, and **Position not changed** lists those it shows or hides without moving them.

The column on the right follows the row you pick: all menus, toolbars, palettes or ribbon tabs, or the Command List for **On Switch**. They stand under the file they come from, OCS or a partial file, which folds as in the Command List. Pick a menu, toolbar, palette or tab of the workspace and the list goes to it. Drag one into the workspace, or double-click it to add it after the picked row. Or right-click it and choose **Add to workspace**. A palette has **Show palette** there too, to show or hide it, also when the workspace does not place it. One that is in the list already is only picked. The **+** above the list makes a new menu, toolbar or ribbon tab: type its title, and it is added to the workspace and opens on its own page.

Right-click menus:

| Row | Choices |
|---|---|
| **Workspaces** | New workspace…, Add separator |
| A workspace or separator | New workspace…, Duplicate (a workspace), Add separator, Delete, Move up, Move down |
| Menus, Toolbars, Ribbon | Add menu…, Add toolbar…, Add ribbon tab…: pick one from a list with a search box; what the workspace has already is left out. New menu…, New toolbar…, New tab…: make one, put it in the workspace and open it on its own page |
| A menu, toolbar or tab | Show (ticked while it shows), Add another after it, Remove, Move up, Move down |
| On Switch | Add tool… |
| An On Switch tool | Add tool…, Delete tool, Move up, Move down |
| Palettes, Left, Right, Floating | Add palette…: to that side; at Palettes itself, to the right |
| A palette | Show palette (ticked when a switch shows it; where it goes stays as it is), Add palette…, Remove (a switch to the workspace then leaves the palette as it is) |

A new workspace starts with the default workspace's menus, toolbars and ribbon tabs, and leaves the palettes as they are. The workspaces OCS comes with open Properties, and the palette of their own work: Browser for 3D Modeling, Surface Explorer for Civil. The other palettes stay as you have them. Delete asks first; the last workspace cannot be deleted.

Properties:

- **Workspace**: Name, ID, Description (the tip in the switch lists), Display (whether the switch lists show it), Default (used at the first start and when the current one is gone), Menu bar and Ribbon (On, Off or Don't change), the Quick Access Toolbar (Don't change, Hidden, In title bar, Before ribbon tabs or Below ribbon) and the toolbar button size.
- **Menu**, **Toolbar**, **Ribbon tab**: which one (ID) and whether it shows. A workspace that lists menus shows only those, in that order; one that lists ribbon tabs shows only those, in that order. The ribbon tabs and panels you hide belong to the workspace you hide them in, and a menu or tab that a later version of OCS adds is added to a workspace that lists its own. The ribbon tab of a plugin shows in every workspace, until you hide it or take it out there.
- **Palette**: Display (Yes, No or Don't change) and where it goes: Floating with its place and size, docked Left or Right with its order and width, or Don't change.
- **On Switch tool**: the command it runs. The tools run in order each time you switch to the workspace, not at start-up and not when you press Apply.

Changes to the workspace in use show once applied. Switch workspaces with [`WSCURRENT`](WSCURRENT-Command) or [`WORKSPACE`](WORKSPACE-Command), the Workspace Switching gear in the status bar or the workspace list in the Quick Access Toolbar; a switch starts on the first ribbon tab. [`WSSAVE`](WSSAVE-Command) keeps what is on screen as a workspace. With [`WSAUTOSAVE`](WSAUTOSAVE-System-Variable) on, the workspace you leave keeps its palettes, menu bar and ribbon as they were.
