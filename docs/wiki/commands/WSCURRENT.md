---
summary: Switches to another workspace (All Tools, Drafting & Annotation, 3D Basics, 3D Modeling, Civil, Classic, 3D Modeling Classic, Civil Classic or one from a customization file), or lists them.
related: WORKSPACE, WSSAVE, WSSETTINGS, WSAUTOSAVE, RIBBON, MENUBAR, TOOLBAR, TOOLBUTTONSIZE, CUILOAD
---

## Usage
- Pick a workspace from the Workspace Switching gear in the status bar, or from the workspace list in the Quick Access Toolbar. **Display Workspace Label** in the gear's menu shows the workspace's name beside it.
- Type `WSCURRENT`: it shows the current workspace and asks `Enter new value [All Tools/Drafting & Annotation/…]:`, listing the workspaces you can pick. Type one to switch, or press Enter to keep the current one.
- Type `WSCURRENT <name>` as one line to switch at once, for example `WSCURRENT Classic`. Start the line with `>` so that Space does not end the entry (`>WSCURRENT 3D Modeling Classic`), or use it in a script.

## Workspaces
| Workspace | What it shows |
|---|---|
| **All Tools** (`R`) | The ribbon with every tab: Home, Insert, Annotate, Parametric, Solid, Surface, Mesh, Civil, Modify, Analyze, View, Manage, Output and My Tools. |
| **Drafting & Annotation** | The ribbon with the tabs Home, Insert, Annotate, Parametric, View, Manage and My Tools. |
| **3D Basics** | The ribbon with a simple Home tab for 3D, and Insert, View, Manage and My Tools. |
| **3D Modeling** | The ribbon with a full Home tab for 3D, and Model, Surface, Mesh, Parametric, Insert, Annotate, View, Manage and My Tools. |
| **Civil** | The ribbon with Home, Insert, Annotate and Output tabs for civil work, and Modify, Analyze, View, Manage and My Tools. |
| **Classic** (`C`) | The menu bar and toolbars: Standard and Styles at the top, with Workspaces, Layers and Properties under them; Draw on the left; Modify and Draw Order on the right. |
| **3D Modeling Classic** | The toolbars of Classic; Modeling and Solid Editing beside Draw; Surface Creation and Smooth Mesh beside Modify. |
| **Civil Classic** | The toolbars of Classic, and two more rows at the top: Civil Survey, Points, Surfaces, Parcels and Grading, then Civil Alignments, Profiles, Corridors, Sections and Pipe Networks. |

Every workspace opens the Properties palette on the left. 3D Modeling and 3D Modeling Classic also open the [`BROWSER`](BROWSER-Command) behind it, one click away on the icon strip, and Civil and Civil Classic open the [`SURFACEEXPLORER`](SURFACEEXPLORER-Command) under it.

A partial customization file loaded with [`CUILOAD`](CUILOAD-Command) can add workspaces of its own.

## Notes
- The name can be typed in any case, with spaces or dashes: `3D Modeling Classic` and `3d-modeling-classic` both work.
- Each workspace keeps its own toolbars: where they are, which ones show, and the button size ([`TOOLBUTTONSIZE`](TOOLBUTTONSIZE-System-Variable)). The first time a workspace is used, its toolbars start where the customization file puts them.
- Reset toolbars in a toolbar's right-click menu puts the current workspace's toolbars back where they started.
- The Ribbon and Toolbar layouts in Interface Settings switch to the partner of the current workspace, such as 3D Modeling and 3D Modeling Classic.
- Earlier versions had a workspace Ribbon with every tab. It is All Tools now, and `WSCURRENT Ribbon` goes there.
- A workspace can show its own menus, ribbon tabs and palettes, and run commands when you switch to it (its On Switch tools); set them on the Customize window's Workspaces page ([`WSSETTINGS`](WSSETTINGS-Command)).
- The switch lists follow the Workspaces page: its order, its separators, and only the workspaces whose Display is Yes. A workspace's description is its tip.
- The choice is saved with your settings. At the first start, All Tools is used.
