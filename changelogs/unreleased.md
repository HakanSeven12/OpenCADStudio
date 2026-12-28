# OpenCADStudio - Unreleased (2026-12-21 to Present)

> **Summary:** Added docked and floating toolbars, a menu bar and workspaces driven by customization (CUI) files, with the `CUI` Customize window and partial files; Layer toggles reuse unchanged block geometry and raster details. Hiding or freezing a layer clears its grips. Grip snaps use the same dimension and table pictures as the viewport, and a grip drag stops expanding nearby blocks at the reuse limit; the External References palette has a name filter and detail actions; the External References tree shows a shared drawing under every parent; Save As offers JSON or CBOR and compression for IFCCAD, and lists conversion losses before the file is chosen; ECW images can be attached; previews stay exact at survey coordinates; every sheet viewport sharpens its own part of a large image; grip snaps and object tracking share their curve work; `XLA`/`XLAYER` name the reference and the layer of a picked object; a nested DWG reference can be unloaded for the session; Opening a drawing skips an unplaced copy of a reference that a nested attachment already loaded; Faster chaining of hatch boundary edges while preserving join order; DWG references load when duplicate dependency rows carry the same valid fingerprint; Faster repeat refreshes of the External References palette on large drawing sets; Ctrl+PageUp/PageDown from the numeric keypad with NumLock off switch layouts again; MCP commands and scripts are one undo step each, with fixes for templates, paragraph breaks, paper-space blocks and managed-mode files; multileader bounds include their text; XREF attributes keep their text style; plugin panels no longer drop after many scene updates; Plugin API v83 creates alignments with station equations; dynamic block Stretch actions carry other parameters and fire their chained actions; XREF fading reaches hatches and references inside blocks; a minimized ribbon's tool area stays open under a panel slide-out; the ribbon and menu name the orthographic views with their view names; the pallet strip shows names again when set to show them; the MTEXT editor pastes a copied line any number of times; menus stay put when a submenu opens; text style lists leave out shape files; recent documents without a preview show their file type; surface edits work on imported surfaces; a plugin can ask for the default save format of new drawings; every new drawing has a fingerprint of its own; Elevation Colors adds mountain, depth, mountain-and-depth at a water level, and a blue-to-yellow scheme for color-blind eyes.

## Toolbars, menus and customization (CUI)

* **Toolbars, Menus and Customization (CUI):** Toolbars dock in rows on any edge or float, with flyouts, controls (layer, colour, linetype, lineweight, styles, views, UCS, workspace and more), drag-to-dock, a right-click menu, `TOOLBUTTONSIZE` and `LOCKUI`; `TOOLBAR` shows, hides and places them from the command line. The toolbars, the menu bar, the ribbon, the Quick Access Toolbar and the right-click menus are all read from one customization file, `assets/cui/main.cui`: that is where a new button or menu item of OCS goes. `CUILOAD` and `CUIUNLOAD` add and remove partial customization files, on the desktop and the web. Ribbon panels docked at a side in an earlier version are not carried over: show or make a toolbar instead. *(Contributed by [@MarcelP102](https://github.com/MarcelP102))*
* **The Customize window:** `CUI` has a page each for workspaces, the ribbon, toolbars, the Quick Access Toolbar, menus, the right-click menus, keyboard shortcuts and command aliases; the separate windows for ribbon panels and for commands, shortcuts and aliases are gone. A page shows the real toolbar or ribbon panel on top, then its tree, the properties and the Command List side by side, with a right-click and ⋯ menu on every row. What you change can be tried with Apply, is marked *edited* and can be put back; the list goes to what you just added. **Customization files** loads or starts a partial file, exports and imports. **Manage changes** lists every change with what it was before, down to a panel's rows and buttons, each to keep or put back. *(Contributed by [@MarcelP102](https://github.com/MarcelP102))*
* **The Command List:** Each command is defined once (name, macro, help and images); toolbars, menus, the ribbon, the Quick Access Toolbar and shortcuts refer to it, so a change shows everywhere it is used. The list files the commands in toolboxes (Draw, Modify, Dimensions, …), which you add, rename and fill by dragging. A command of your own can have a name to type it by and a picture: a built-in icon, a file or up to three letters. Macros run entry by entry: `^C^C` cancels, `;` and a space are Enter, `\` waits for your input. Commands made in an earlier version move there once. A command without a picture shows a red box with a cross. *(Contributed by [@MarcelP102](https://github.com/MarcelP102))*
* **Your own ribbon tabs and panels:** On the Ribbon page of `CUI` you change the ribbon's own tabs and panels, put them back as shipped, or build your own by drag and right-click: rows, sub-panels, buttons in five styles, split buttons, toggle buttons that follow a system variable, the ribbon's lists, a slide-out and a dialog launcher, with key tips. A panel on a tab can be set never to collapse, and you choose which tabs show while editing text, table cells, blocks or hatches. The ribbon's lists also work on the Quick Access Toolbar and My Tools. Your earlier My Tools panels move over. *(Contributed by [@MarcelP102](https://github.com/MarcelP102))*
* **Right-click menus in CUI:** The drawing's right-click menus come from the customization file, as shortcut menus: Default, Edit, Command, Grips, an Object Snap menu on Shift+right-click, and menus per kind of object (text, blocks, xrefs, polylines, dimensions, tables, hatches, multileaders, viewports, and any you add) that join the Edit menu when such objects are selected. The `CUI` window's Shortcut Menus page edits them like the menu bar's menus; the command's options, Recent Input and Repeat are filled in as before, and rows that cannot run are greyed. Earlier right-click changes are carried over. *(Contributed by [@MarcelP102](https://github.com/MarcelP102))*
* **More right-click menus:** Splines, arrays, images, PDF, DWF and DGN underlays, point clouds, meshes, surfaces, center marks and centerlines have a right-click menu of their own, with commands such as **Reverse Spline**, **Edit Array Source** and **Clip Underlay** for the selected object. *([@MarcelP102](https://github.com/MarcelP102))*
* **Right-click menus of loaded files:** A workspace of a loaded customization file shows that file's right-click menus. OCS's workspaces show OCS's own, with only the rows of the file they lack and OCS can run, so nothing shows twice. The Customize window lists each menu under its own file. *([@MarcelP102](https://github.com/MarcelP102))*
* **More in the menu bar:** Three new menus: **Model** for solids, surfaces, meshes, sections and drawing views (in the 3D workspaces), **Express Tools** for block, text and layout helpers, and **Civil** (in the Civil workspaces). File has Import and Export submenus, Dimension has Center Marks and Lines, and rows for commands OCS already had are added, such as **Drawing Recovery**, **Polygonal Viewport**, **Isolate**, **Data Links**, **Annotative Object Scale** and **Lock Location**. *([@MarcelP102](https://github.com/MarcelP102))*
* **Toolbars per file in the menu bar:** The **Toolbars** submenu of View and Tools lists OCS's toolbars under **OCS** and those of each loaded customization file under its name, as the toolbars' right-click menu does. *([@MarcelP102](https://github.com/MarcelP102))*
* **Toolbars completed:** The classic workspaces show a **Workspaces** list and the **Draw Order** toolbar, 3D Modeling Classic has the Styles, Draw and Modify toolbars too, and Civil Classic shows all of Civil in ten toolbars, from **Civil Survey** to **Civil Pipe Networks**. New are the toolbars **Reference**, **Drawing Views**, **Section**, **Attributes**, **Isolate**, **Center Marks and Lines** and three for Express Tools; others, such as **Modeling**, **UCS** and **Visual Styles**, gain missing buttons. *([@MarcelP102](https://github.com/MarcelP102))*
* **Workspaces with their own Home tab:** The Draw tab is called **Home**, and the 3D and Civil workspaces have a Home tab of their own with the tools for that work. New is the workspace **Civil**. The Model, Surface and Mesh tabs are in 3D Modeling and the Civil tab in Civil; right-click the ribbon and pick **Show Tabs** to add a tab to another workspace. The workspace Ribbon is gone: Drafting & Annotation takes its place. *([@MarcelP102](https://github.com/MarcelP102))*
* **A Civil tab you can read:** The long Design panel is now seven panels with named buttons: Parcels & Grading, Alignments, Profiles, Corridors, Road Intersections, Sections and Labels. *([@MarcelP102](https://github.com/MarcelP102))*
* **Modify with names:** The tools of Modify on the Home tab show their names. Its slide-out has **Change Space**, **Edit Array** and **Overkill** too, one list for the align tools, and draw order for text, dimensions, leaders and hatches. `TEXTTOFRONT` takes `T`, `D`, `L` or `A` for one kind or all. *([@MarcelP102](https://github.com/MarcelP102))*
* **More tools in a narrow window:** When the ribbon runs out of room, a panel first shows its small buttons without names. Only then it folds into one button. *([@MarcelP102](https://github.com/MarcelP102))*
* **More in Draw on the Home tab:** The slide-out has **Wipeout**, **3D Polyline** and the **Revision Cloud** shapes too, and rectangles, ellipses and hatches show their names. *([@MarcelP102](https://github.com/MarcelP102))*
* **More in Layers on the Home tab:** **Make Current** and **Match Layer** show their names, and **Layer Previous** is there too. The new slide-out holds **Layer States**, **Layer Merge** and **Delete Layer**; the last two have icons of their own. *([@MarcelP102](https://github.com/MarcelP102))*
* **More in Block on the Home tab:** The tools show their names, and **Edit Attribute** edits one block or several. The slide-out has **Replace Block** and the attribute display list too. Write Block, the Block Palette and each attribute display have icons of their own. *([@MarcelP102](https://github.com/MarcelP102))*
* **More in Properties on the Home tab:** The arrow in the title bar opens the Properties palette, the slide-out has **List** and **Quick Properties**, and the lists stand in the order colour, lineweight, linetype. *([@MarcelP102](https://github.com/MarcelP102))*
* **More in Groups on the Home tab:** The slide-out has **Group Bounding Box**, which switches the box round a selected group on or off and is lit while it is on, and **Selection Sets** with its name. The last button of the Group toolbar switches group selection at once instead of asking for a number. *([@MarcelP102](https://github.com/MarcelP102))*
* **Utilities panel on the Home tab:** The Measure panel is now called Utilities and stands before Clipboard. Beside the Measure list it has **Quick Select**, **Select All** and **QuickCalc**, and its slide-out has **ID Coordinates** and **Point Style**. *([@MarcelP102](https://github.com/MarcelP102))*
* **More in Clipboard on the Home tab:** Cut and Copy are lists that also have **Cut with Base Point**, with an icon of its own, and **Copy with Base Point**. The large Paste button always pastes, whatever was picked from its list before. *([@MarcelP102](https://github.com/MarcelP102))*
* **A tidier Insert tab:** One **Attach** button takes every kind of file (`ATTACH`), with a list to pick XREF, PDF, image, DWF, DGN or point cloud at once. Block has **Replace Block**, and the new **Location** panel has **Geographic Location**. Attach, Attach XREF, Attach Image, Attach DGN, the Word, DGN and IFC imports, OLE Object and Hyperlink have icons of their own. *([@MarcelP102](https://github.com/MarcelP102))*
* **More in the Annotate tab:** The slide-outs have more tools: Centerlines has **Reset**, **Disassociate** and **Reassociate Centerline**, Dimensions has **Disassociate Dimensions**, and Leaders has **Edit Multileader**. Lines group the dimension tools. Nine tools for dimensions, data links and annotation scales have icons of their own. *([@MarcelP102](https://github.com/MarcelP102))*
* **A tidier Parametric tab:** The twelve geometric constraints stand in three rows with their names, and a line sets the show and hide tools apart. The arrow of Geometric opens **Constraint Settings**. The new slide-out of Dimensional picks the dynamic or annotational form for new constraints, and the one in use is lit. **Show/Hide** opens its list at once. *([@MarcelP102](https://github.com/MarcelP102))*
* **A fuller View tab:** **Named Views** has all six straight and four isometric views and a list of the saved ones, Navigate lists every zoom option, and **Coordinates** and **Review** (Compare Drawings) are new panels. Palettes opens more palettes, with the others in its slide-out, and Interface has a **Switch Windows** button that lists the open drawings. Each view, zoom option, UCS option and visual style has an icon of its own. *([@MarcelP102](https://github.com/MarcelP102))*
* **Lists of views and coordinate systems on the ribbon:** The lists of saved views, saved UCSs, visual styles, viewport scales and open drawings can stand on any ribbon panel, as lists. The list of coordinate systems shows the one in use. *([@MarcelP102](https://github.com/MarcelP102))*
* **A fuller Manage tab:** New panels **Applications** (Load Application, Run Script), **CAD Standards** (Layer Translator) and **Performance**. In Cleanup, Geometry Cleanup and Purge are large buttons, and Find Non-Purgeable Items is in the list under Purge. The small buttons show their names, and Help and Check for Updates are next to Options and About. *([@MarcelP102](https://github.com/MarcelP102))*
* **Palette buttons open and close:** A second click on Tool Palettes, Blocks, Design Center, External References, Geometry Cleanup or Layers on the ribbon closes the palette, and the button is lit while it is open. `BLOCKSTATE` now tells whether the Blocks palette is open. *([@MarcelP102](https://github.com/MarcelP102))*
* **Plot from the View tab:** The Plot panel has **Plot** and **Publish** beside Page Setup, so you can plot from model space without leaving the ribbon. *([@MarcelP102](https://github.com/MarcelP102))*
* **Lines in ribbon lists:** Long lists such as **Arc** and **Circle** are split into groups by a line, and lists of a loaded file show the lines it has. *([@MarcelP102](https://github.com/MarcelP102))*
* **More in Annotation on the Home tab:** **Dimension** starts `DIM`, with lists of dimensions and multileader tools and **Table** beside it. The slide-out under the panel picks the current text, dimension, multileader and table style and opens their windows. *([@MarcelP102](https://github.com/MarcelP102))*
* **Icons for the 3D modify tools:** `3DMOVE`, `3DROTATE`, `3DALIGN` and `3DMIRROR` have pictures of their own, next to the 2D tools in Modify on the 3D Home tab. *([@MarcelP102](https://github.com/MarcelP102))*
* **Workspaces stay up to date:** A workspace you changed, for example by moving a palette, still gets the ribbon tabs a later version gives it. Once you pick its tabs yourself, your own list stays. *([@MarcelP102](https://github.com/MarcelP102))*
* **Ribbon and Toolbar keep your work:** The layout switch in Interface Settings goes to the partner of the workspace you are in, such as 3D Modeling and 3D Modeling Classic, with its palettes and menus, and back again. *([@MarcelP102](https://github.com/MarcelP102))*
* **Palettes per workspace:** Civil and Civil Classic open the **Surface Explorer** under Properties, and the 3D Modeling workspaces open the **Browser** behind it. *([@MarcelP102](https://github.com/MarcelP102))*
* **A wider Block Palette:** It opens 360 wide instead of 260, so four large pictures fit beside each other. A width you set stays; double-click the palette's edge for the new one. *([@MarcelP102](https://github.com/MarcelP102))*
* **Icons in the menus:** 44 menu items without an icon have one, such as **Publish**, **Rename**, **Pan**, **Maximize Viewport**, **Layer Previous** and the survey tools, and the ways to draw an arc, circle or ellipse, the views, viewports and draw order items show their own icon instead of a shared one. *([@MarcelP102](https://github.com/MarcelP102))*
* **Menus without dead entries:** The menus and the command list no longer show commands OCS does not have yet, such as **Plotter Manager**, **Time Variables** and **Cascade**. They come back when the command is there. *([@MarcelP102](https://github.com/MarcelP102))*
* **Workspaces:** A Workspace Switching gear in the status bar and a workspace list in the Quick Access Toolbar switch workspaces and offer Save Current As… (`WSSAVE`), Workspace Settings… (`WSSETTINGS`) and Customize…. A workspace keeps its menus, toolbars, ribbon tabs in its own order, palettes (open, closed or as they are; docked, grouped or floating, with place and size), menu bar, ribbon and the place of the Quick Access Toolbar, and can run commands when you switch to it. `WORKSPACE` makes current, saves, renames, deletes and lists workspaces, and `WSAUTOSAVE` keeps how you left one. All of it is in the customization file, in the layout other DWG programs read; workspaces saved with `WSSAVE` in an earlier version are kept. *(Contributed by [@MarcelP102](https://github.com/MarcelP102))*
* **Save partial files:** what you change in a loaded partial file in the Customize window is kept in that file, not in your own customizations. Its name shows when changes are not saved to the file. **Save partial file** and **Save partial file as…** write it with its commands and pictures, and OCS asks before such changes are lost or somebody else's are overwritten. **Move to partial file** puts a toolbar, menu, right-click menu, ribbon tab or panel of your own in a partial file, with the commands, flyouts and panels it uses, and **Copy to partial file** a workspace with everything of yours it shows. *([@MarcelP102](https://github.com/MarcelP102))*
* **Load `.cuix` files:** `CUILOAD` and the Customize window read `.cuix` files as well as `.cui`. Buttons that open a list, dialog launchers, palette buttons, **Insert** and the style, colour, linetype, lineweight and layer lists in files of other programs work, as do the lists for attribute display, frames and snapping to underlays, tabs that a workspace of the file lists all show, commands those programs name differently run OCS's own, a workspace of the file shows the file's own menus, and a loaded file no longer takes over keyboard shortcuts already in use, nor takes them away when you unload it. *([@MarcelP102](https://github.com/MarcelP102))*
* **Keys in your customization file:** a key your customization file gives to a command works, also when OCS uses it itself, such as F3, Ctrl+S or Delete. *([@MarcelP102](https://github.com/MarcelP102))*
* **Commands everywhere:** the command search also finds commands that have no button or menu item, a name, picture or help text you give a command in `CUI` shows in the command line, right-click menus and quad menu too, and 24 more commands, such as `QUICKPROFILE`, `BSCALE` and `CREATEPOINTS`, are in the Command List. *([@MarcelP102](https://github.com/MarcelP102))*
* **IDs that say what they are:** Every workspace, toolbar, menu, right-click menu, ribbon tab and ribbon panel in a customization file has an ID that starts with what it is (`wsClassic`, `tbDraw`, `mnFile`, `cmDefault`, `rtMyTools`, `rpMyDraw`), commands are named in lower_snake_case (`zoom_e`), toolbar aliases are `TB_` and the name (`TB_Draw`), and workspaces have plain names (`Civil Classic`). New ones made in the `CUI` window get such IDs too. *(Contributed by [@MarcelP102](https://github.com/MarcelP102))*
* **Icons of their own:** 68 commands that borrowed another command's icon or had none have one of their own, among them Smart Dimension, Centerline and Center Mark, 3D Polyline, Block Editor, Clip PDF and Clip Image and the constraint Show All/Hide All buttons. A customization file from another DWG program that names these icons by its own IDs shows them on its buttons. *(Contributed by [@MarcelP102](https://github.com/MarcelP102))*
* **Menu letters:** Alt underlines the letter of each menu, and a menu opened from the keyboard underlines the letter of each item. *([@MarcelP102](https://github.com/MarcelP102))*
* **More Commands:** This choice of the Quick Access Toolbar opens its page in the Customize window, where every command can be dragged onto it. *([@MarcelP102](https://github.com/MarcelP102))*
* **Export and import your customizations:** `CUIEXPORT` writes all your own toolbars, menus, ribbon tabs and panels, workspaces, commands with their pictures, shortcuts and aliases to one `.cui` file. `CUIIMPORT` lists what such a file, or another program's `.cui` or `.cuix`, holds: tick what to copy, with a choice to replace yours or keep both when they differ. What a ticked item uses comes along, and nothing changes until you press Apply or OK. The `.json` files of earlier versions and shortcut text files are still read. *([@MarcelP102](https://github.com/MarcelP102))*
* **More shipped workspaces and contextual tabs:** The main customization file has the Drafting & Annotation, 3D Basics, 3D Modeling and Civil workspaces, and the Hatch and Image tabs as contextual ribbon tabs (shown while a hatch is made or edited, or only images are selected), so Customize can change them like the other tabs. Up and Down step through the Customize window's tree, Command List and Keyboard Shortcuts after a click in them; a composite surface has its own right-click menu with **Edit Composite Surface...**; the menus show Ctrl+F4 (Cmd+W on macOS) next to Close. *(Contributed by [@MarcelP102](https://github.com/MarcelP102))*
* **LISP in menus:** A LISP expression, and a command of a loaded LISP file, runs from the menu bar, the Quick Access Toolbar and the right-click menus. Commands made in an earlier version with a Windows path keep working when they move over. A shortcut of one of your own commands follows its new name. *([@MarcelP102](https://github.com/MarcelP102))*
* **DIESEL in menus:** A menu label's DIESEL ticks or greys out its item, and `getvar` in DIESEL (menu labels, `$M=` macros, `MODEMACRO`) reads the system variables OCS keeps, such as `GRIDMODE`, `TILEMODE` and `CMDACTIVE`, as well as the drawing's. *(Contributed by [@MarcelP102](https://github.com/MarcelP102))*
* **Customization over automation:** The `cui` read returns the customization files as XML, and the `cui_set` action puts a file in place of your own, so an MCP client can change everything the Customize window does. *(Contributed by [@MarcelP102](https://github.com/MarcelP102))*
* **Snapping floating palettes:** A floating palette dragged near another floating palette or a floating toolbar snaps edge to edge, and lines up with its top or side. *(Contributed by [@MarcelP102](https://github.com/MarcelP102))*
* **Your own help text in tooltips:** The Help text you give a command in the Customize window shows in its tooltip on the ribbon, the Quick Access Toolbar and toolbars, and toolbar buttons say what their command does, like the ribbon's. *(Contributed by [@MarcelP102](https://github.com/MarcelP102))*
* **Titles in your language:** The names of commands, toolbars, menus and ribbon panels now show in all 23 other languages; many were still English. *(Contributed by [@MarcelP102](https://github.com/MarcelP102))*

## Cross sections on sheets

- `SECTIONSHEETS` draws the cross sections along an alignment on numbered paper sheets, one layout a sheet: the surfaces, a table of levels, crossfalls, cut and fill, and where strings, pipes, services, IFC objects and solids cross. **Rebuild** makes the set again after the design changes (#5865).

## Fixes for scripts, plots and damaged files

- A preset view and a click on the ViewCube turn about what is in view, so a drawing at its real height stays in sight (#5876). Walls of a shaded mesh stay flat up to their corners (#5879).
- `IMAGEATTACH`: a typed number is the width of the image (#5878). `OSMODE` and `ORTHOMODE` answer what the status bar shows (#5874).
- **Plugins:** `drawing.records@1` reads another open drawing (`tab_id`, API v101, #5882); `VIEWDIR` and `PERSPECTIVE` can be read (#5875); tabs stay in sight while their page scrolls (#5880); Escape empties a search field (#5881); a panel never takes over a command of the same name (#5873); after a change of language a plugin hears again what is on screen (#5877).
- The surface of a grading group places the daylight points across from those of the footprint (#5883).
- A 2D polyline of a DWG with a width on some vertices keeps the others thin in a DXF too (hakanaktt/acadrust#1877).
- `DRAPEIMAGE` lays an image over a mesh as seen from above, such as an aerial photo over a terrain, and `Off` takes it off. A drawing opened from a DXF can take materials (#5885).
- A plugin can say that a folder beside a drawing belongs to it, and a save in another folder takes it along. A save through automation adjusts relative reference paths, and a save on another drive keeps references working (#5887).
- A grading infill is found inside a pad the drawing keeps as a grading of its own, and takes the site's lines inside it as breaklines (#5890).
- In a wireframe and in a plot, the edges of meshes and solids follow the draw order (#5889).
- A change to an object on a locked layer names that layer on the command line (#5886).
- `LEADER` follows an annotative dimension style: the arrowhead has the size of the annotation scale, the text takes the style's text colour and stands the style's gap off the line, which meets the middle of its first line. EXPLODE keeps the arrowhead's size. A second line of its text is stored as a paragraph break (#4367).
- Surface contours follow an edge between a rising face and a flat one, and a flat area gets one closed contour (#5867).
- A grading whose daylight line runs into another grading's draws each piece with the styles of its own grading (#5866).
- **DXF and older DWG:** solids, NURBS surfaces, tables, underlays, associative actions and attributes above the XY plane are written in the form of the file's version, so AutoCAD opens drawings it refused or read wrongly. A vertex of width 0 in a wide polyline keeps it (hakanaktt/acadrust#1879).
- Splines made by JOIN: a short part keeps its shape, a hairpin too, and LENGTHEN, DIVIDE, MEASURE and the length and area in Properties count every part (#5859, #5863, #5864).
- A DWG with a text whose background is only marked "use the window colour" (flag 2) opens in AutoCAD again after a save in the 2018 format (#5850).
- The cone angles of a spotlight and the turn of a point symbol in a DXF are read and written in degrees (hakanaktt/acadrust#1826).
- Zooming inside a layout viewport no longer stops for seconds on a large drawing whose references hold linetypes with text or shapes (`PSLTSCALE` 1). The view keeps the old pattern until the new one is made in the background (#5862).
- The picture of a dimension in the saved file carries its tolerance (DIMTOL). It showed only the nominal value once the drawing was opened again (#5854).
- **LISP:** `getvar` gives the variables SETVAR keeps in the program's settings, such as `MSLTSCALE`, `WIPEOUTFRAME`, `LWDEFAULT`, `UCSICON` and `POLARANG`, and `setvar` changes them in the program (#5849). `entmake` makes STYLE, LTYPE, APPID and UCS records (#5848), and an entity goes to the space its group 410 names, whatever tab is current (#5851).
- `SETVAR` also takes `SNAPMODE`, `SNAPUNIT`, `SNAPTYPE`, `SNAPISOPAIR`, `POLARANG`, `FACETRES`, `UCSICON`, `LWDISPLAY` and `SAVETIME` (#5849).
- **MTEXT:** `\W0.7;` replaces the width factor of the text style; it was multiplied by it (#5846). The background mask and the text frame stand the border offset off the text, no longer half a height more (#5847).
- A save that leaves out records of other applications names each by type and handle: `SAVEAS` on the command line, the reply of a save through automation (`dropped_records`) and the audit. `SAVEAS` with a path asks first when the program has a window (#5852).
- A script or plugin that makes an image keeps its connection to the program (hakanaktt/acadrust#1859).
- A copied 2D or 3D polyline or polygon mesh gets handles of its own. A DXF of the drawing held those of the source twice.
- A thin tube at national grid coordinates keeps its walls when it is edited and saved more than once (#4779).
- A LISP routine can save: `(command "_.SAVEAS" "2018" "/tmp/s.dwg")`, `SAVE` and `QSAVE` write the file before the routine goes on. A command a routine may not run says so on the command line (#5815).
- A drawing whose object map is damaged no longer opens empty without a word. It counts as recovered, and an open through automation returns `recovered` and `read_errors` (#5814).
- A solid hatch in colour 7 inside a block plots black, as one outside a block does (#5813).
- A negative first-line indent no longer moves an MTEXT line out of its box (#5812).

## Animated previews in ribbon tooltips

- The tooltips of 24 solid and modify tools play a short preview of the command: Extrude, Revolve, Loft, Sweep, Presspull, Union, Subtract, Intersect, Slice, Thicken, Shell, Fillet Edge, Chamfer Edge, Offset, Mirror, Rotate, Scale, Stretch, Trim, Extend, Fillet, Chamfer and the rectangular and polar arrays. They are drawn in the colours of the theme and stop with the tooltip. **Options › Display** turns them off (#3099).

## Drawings other programs refused or changed

- **DXF:** a drawing with a lookup parameter of a dynamic block, or with an image clipped by a polygon, opens in AutoCAD. A spline with square-root or uniform knots keeps its shape there (hakanaktt/acadrust#1856).
- **DWG:** the current linetype and the current multiline style are saved as set (hakanaktt/acadrust#1858).
- **Gradings:** one to a surface or an elevation round corners is saved as the drawing's own record (hakanaktt/acadrust#1854). A grading group's surface follows the arcs round corners of the gradings the drawing brought along instead of their chords (hakanaktt/acadrust#1863).

## Viewport areas in model space

- `VPAREAS` (**View › Viewport Areas**) outlines in the Model tab what each layout viewport shows, with the layout name and the scale. A double-click on an outline opens its layout. The outlines do not plot and are not saved in the drawing (#5824).

## Plugin API v100

- `entity.graphics_set@1` takes `"mode": "replace"`: a plugin's symbol is shown in place of the line, polyline or text it hangs on. The hidden lines are not plotted, highlighted or picked; grips, properties and the file stay as they are (#5868).

## Plugin API v98

- The plugin that owns a panel hears when the panel comes on screen and when it leaves it (#5823).

## Quick Profile: point clouds, IFC objects, and keeping a section

- **IFC objects** in the pallet's Settings draws the outlines of the attached IFC files' objects where the line cuts them, with the drawing's 3D solids and the bodies of walls, doors, windows, stairs and multi-view blocks. Measuring snaps to them and the printed page has them (#5825).
- The Quick Profile pallet shows the points of the attached point clouds in a slice along the line, in their colours. Measuring snaps to them and the printed page has them (#5819).
- **Keep in drawing** turns a section along an alignment into surface profiles and a profile view at the chart's exaggeration, in one undo step (#4611). `CREATESURFACEPROFILE` along the alignment itself now stores the elevations too, so the profile shows at once.

## Drawings with large corridors open faster

A built corridor keeps millions of short texts in its record, the codes of every point and link at every station. Drawing one read the whole record several times over. It is now read once for its links, and its references are read without the texts.

## Architectural objects

Walls, doors, windows, openings, stairs and multi-view blocks of architectural drawings are drawn from their own data, and MOVE, COPY, ROTATE, MIRROR, SCALE, ERASE and arrays work on them.

- A copied wall takes its doors, windows and openings along.
- Copy and paste, paste as block, and inserting a file bring the styles and blocks these objects use into the other drawing.
- Save As in another DWG version keeps them, from 2000 to 2018. Before, they were left out.
- 3D views show their bodies, also inside blocks. The layers of a wall, frames, panels, glass, treads and risers have the colours their styles and materials give them, and parts a style hides stay hidden.
- Doors, windows and openings that are arched, round, oval, gothic, triangular, pentagonal, hexagonal or octagonal, or have a profile of their own, show that shape, and so do their frame and the hole in the wall. Quarter round, trapezoid and right triangle shapes still show as rectangles.
- Stairs of straight flights and turns show treads, risers and the slab under them. Stairs with round flights or landings still show their plan only.

## Properties of your own on any object

`PROPERTYSETDEFINE` defines a named set of properties (text, real, integer, yes or no, a running number), and `PROPERTYSET` attaches it to objects. The Properties palette shows a section for each set of the selection and edits its values, for many objects at once. Data extraction lists the properties, so they reach tables and files. Copies and pasted objects have their own values. The sets are stored as architectural CAD programs store theirs, so sets in such drawings show and can be edited too (#2475).

## Faster response to layer visibility changes with raster references

After hiding a layer of lines, the editor could pause while checking whether a raster needed more detail. A line and an image can share a parent block. OCS used to search the block hierarchy again even when only the line changed visibility. Model and viewport image lists now keep their existing detail crops when the changed layer affects only wires. Changing an image or its placement still refreshes the list. An earlier unrendered change cannot bring a hidden image back.

Compared with `8979de6aa` (PR #5664) on the same read-only site plan with 1,788,065 entities, 21,036 layers, 46 DWG references and 45 ECW images. Windows Release, DirectX 12, 1551 × 920, low-memory mode. Three runs per build each measured eight `Defpoints` cycles after a warm-up, without edits or selection. The order of the builds was reversed for the middle run. Each toggle waited for the preceding edit frame. Median time from requesting the toggle to receiving the first editor state fell from 511 to 63 ms to hide and from 406 to 76 ms to show. The reply can precede drawing. Median time from edit dispatch through frame encoding changed from 2,318 to 2,065 ms to hide and from 2,191 to 1,892 ms to show.

Background load varied. Matching samples within five percentage points of background CPU use and 1 GiB of available memory gave 500 to 57 ms to hide (13 pairs) and 390 to 73 ms to show (14 pairs). Both builds passed 55 checks on the same drawing across Model, Layout1 and its active viewport, including grips, endpoint snaps, freezing, LINE previews, cancellation, completion and undo. The renderer passed 1,784 tests plus the regional layer pick test. Five of 78 separate GPU tests failed with the same diagnostics as before on a GeForce GTX 670.

## Layer visibility on large referenced drawings

Turning off or freezing a layer removes the grips of hidden objects while keeping grips on the remaining selection. The hidden grips can no longer intercept a click after the layer is shown again. Automation snap queries inside an active layout viewport use its camera and clipping bounds.

When a nested block changes visibility, its parents can keep their local geometry and update their bounds. Independent fills and masks stay available. In Model, switching the same layer straight back on with an empty selection can restore the previous block definitions within a memory budget. Large references are packed in parallel. Matching indexed wire buffers can stay on the GPU. An idle rollover waits for current geometry without requesting frames while the pick index is being built.

Compared with `54478b41e` on Windows with DirectX 12, a 1551 × 920 view and the same read-only DWG in low-memory mode (1,788,065 entities, 21,036 layers, 46 DWG references and 45 ECW images). After one warm-up, six unedited Model cycles toggled `Defpoints` with no selection, waiting for each edit frame to finish encoding. Median time through encoding fell from 4,131 to 2,510 ms to hide and from 4,582 to 2,170 ms to show. The median time to the first editor state response rose from 590 to 787 ms when hiding and fell from 762 to 668 ms when showing. This response can precede rendering. All six shows avoided rebuilding 6,072 block definitions. Extra retained storage was estimated at 53 MiB.

The same drawing passed 54 checks in Model, Layout1 and its active viewport, up from 42 on the base. These covered selection, endpoint snaps, layer visibility and freezing, LINE preview, cancellation, completion, undo and restoration of the layer and image state. The change passed 3,000 renderer, application and UI tests, plus 73 of 78 GPU checks. The five GPU failures also occurred on the base with the same assertions.

## Grip editing on large drawings with external references

Grips use the same model geometry as the viewport. An empty search outside a stored dimension or table picture no longer creates snap targets on invisible, reconstructed lines. A sheet with only linework and viewport borders skips model block preparation. Creating a viewport on an existing layer no longer reloads the references.

### Grip snapping during a drag

- Reuse nearby insert geometry during a drag. Check the 4,000-wire and estimated 32 MiB budgets before cloning each leaf, including nested inserts. On overflow, discard the partial result and remember the miss for that area. When an edit changes the geometry or block revision during a drag, skip the wider expansion. The exact aperture still works in both cases.
- Keep point queries, exclusions and the two snap passes from #5422 current on every move. Release the drag cache on commit or Escape.

## Drawing views

A view of a model with thousands of faces no longer stops the window. `VIEWBASE`, `VIEWPROJ`, `VIEWSECTION`, `VIEWDETAIL` and `VIEWUPDATE` work their views out on a thread, and so does the update when a layout opens. The drawing changes once the views are ready, as one undo step. Esc, another command, UNDO or closing the drawing cancels them; a newer update replaces the one that runs. Scripts, automation and plots still get their views before they go on.

## Saving

A save that the disk or the network drive refuses no longer costs the drawing. Some drives take every byte and only report at the end that there is no room; OCS did not look at that answer, said "Saved" and put the cut file in the place of the drawing, and its `.bak` could be cut the same way. Now the new file has to be whole on the disk before the backup or the drawing is touched. If it is not, the command line says that the drawing is not saved and why, the drawing stays marked as changed, and the old file and its backup stay as they were. This holds for DWG, DXF, IFCCAD, WBLOCK and the autosave copies. For DWG R12 to R2000 the last bytes could be lost on a plain full disk as well.

## Hatch boundaries

Hatches with long edge lists could take extra time to prepare. The renderer now skips edges that cannot improve the current match and stops at the first exact join. On a synthetic 4,096-edge boundary, median chaining time fell from 14.27 ms to 0.14 ms in order and from 14.68 ms to 5.51 ms after shuffling. The resulting points and directions matched on 1,000 generated inputs. Regression tests cover ties, reversals, gaps and empty edges.

A boundary that `BOUNDARY` or `HATCH` with Retain boundaries draws round an arc or a circle has one bulged segment for it, with a vertex at each end of the arc. It had a vertex for every short piece the arc was traced in, so a grip drag at a corner bent only the last piece and the outline lost its arc (#5637).

The Hatch panel puts Inherit Properties on a row of its own, above Cancel and OK. With longer labels, as in Spanish, the three buttons did not fit the panel and OK was squeezed to a sliver (#5639).

## DWG references

An attachment could appear in the reference list without its geometry when more than one FileDepList entry identified the same drawing. Matching valid fingerprints are now accepted. Tests with a generated DWG verify loading and reloading, the warning for a different drawing, and preservation of existing geometry when a duplicate has a conflicting, missing or malformed fingerprint.

## External References

Editing a drawing with the palette open could trigger a reread of every referenced drawing after the scan cache reached 64 entries. OCS now evicts individual old scans and rechecks file stamps before reuse. With 65 synthetic DWG references, median list refresh time fell from 95.69 ms to 2.79 ms and repeat reads fell from 65 to zero. Changing one file caused one reread. Tests also cover missing and reappearing nested drawings.

## Keynotes

`KEYNOTE` opens a palette with a numbered list of notes, kept in the drawing. **Place** puts a note's key on a multileader, **Convert Leaders** turns multileaders already written into numbered tags, and **Legend** places a table on a layout that lists only the notes its viewports show. A tag can show the text too, and words of its own in brackets. A note taken out of use keeps its number as *Not used*. The list is imported and exported as tab-separated text.

## Objects of other applications in DXF

A drawing with objects only another application can read (BricsCAD's mechanical and BIM data, for instance) keeps them in a DXF, as proxy objects; they were left out before, and a recovery copy in DXF was called incomplete because of them. Saved from DXF to DWG, such a proxy is stored under its own class again, so its application finds it.

## Dimension text

`DIMTEDIT` with Left or Right puts the text at that end of the dimension line, whichever extension line was picked first; a dimension drawn from right to left had them the wrong way round. The text now stands inside the extension line, clear of the arrowhead, and Center keeps it above the line when the style says so (#5791).

`DIMSPACE`, the Distribute option of `DIM` and `DIMTEDIT` move annotative dimensions on screen too. They changed the dimension, but not the place its annotation scale keeps, which is the one that is drawn (#5796).

## Find and Replace

A search also finds the texts and block attributes of objects that name no owner, which the drawing shows but the search left out (#5789).

## Keyboard shortcuts

With NumLock off, the keypad 9 and 3 keys are PageUp and PageDown again, so Ctrl with them switches to the previous or next layout (#5327). With NumLock on, Ctrl with a keypad digit is still the digit's shortcut (#5046).

## Automation (MCP)

A `command` call with handles is one undo step again: when nothing was selected beforehand, undo used to take back nothing and then the operation before (#5328). `script_run` keeps all of its lines in its one step. `new` with a template opens a drawing of its own instead of replacing the open file and keeping its edit lock (#5329). A newline or `\P` in a `text_replace` replacement is a paragraph break (#5331). `blocks` takes `layout` and lists paper-space inserts (#5332). Managed mode reads `entities_file` and `records_file` from the work folder and checks them like inline definitions (#5333). `records` warns about an unknown path, batch steps report what `entities_create` added, the bridge no longer logs a `plugin_commands` error after `new`, and a document's title follows its opened file (#5334). `sysvar` reads and sets `LAYOUTCREATEVIEWPORT`, `layout_create` takes `viewport`, `response_detail: summary` works for single operations, `block_import` runs on a background document, `save_verified` can be a batch step and `entities_create` takes `linetype_scale` (#5335). A query builds the answer for the asked page only: `limit: 1` in a large drawing no longer costs as much as reading all of it.

## Drawing data

A multileader's bounds include its text, so block `local_bounds` cover leader text (#5330). Attributes of a block reference inside an attached drawing keep their text style, layer and linetype, and a dimension style's text style is renamed with the reference (#5338). The autosave copy of a drawing is written in the format it was opened or saved in: a DXF drawing recovers as DXF and an IFCCAD drawing as IFCCAD, also one with content OCS cannot show, which had no autosave before. When that format would lose something, such as a civil object, the copy is a DWG, which keeps it. Save As offers the drawing's own format for a recovered drawing either way (#5431). A save as DXF, also a plain Save of a DXF drawing, now asks first when it would drop civil objects such as an alignment and names them; they were left out without a word. `--export` to DXF refuses them without `--allow-lossy`; SAVEALL, a script without a window and a plugin that saves as DXF report them on the command line. After a Save As, fields with the drawing's file name show the new name. Every new drawing gets its own `$FINGERPRINTGUID`, also one started from a template and a New Sheet made from one; opening a file and Save As keep the one it has (#5431).

## Plugins

A panel plugin that republishes its scene no longer gets disconnected after about 10,000 scene elements in all: the decode budget is per message again (#5336). Plugin API v83 adds `CivilAlignmentCreateWithEquations`, an alignment with station equations in one undo step (#5341). A plugin thread that waits for each answer now gets its requests served in the same turn instead of one per 100 ms, so a background export or import in a plugin finishes many times sooner. A plugin can ask for the format new drawings are first saved in, with `default_save_format` in its `plugin.toml`; Options names the plugin that asked, and a format picked there always comes first (#5431). A start removes the plugin copies that a crashed or killed run left in the temp folder (`ocs-plugin-shadow`); they stayed there for good. A text field in a plugin panel no longer loses letters when the plugin registers its panel again while you type. Many record writes by a plugin no longer slow down with the size of the drawing: each one read every object to look for associated centre lines and centre marks (#5460). The drawing a plugin asks for is put together faster: the objects are divided over the processors and copied fewer times, with the same bytes for the plugin. What a plugin asks outside a command is answered when it arrives, no longer at the next 100 ms tick, and the window gets time to draw between two turns. A plugin command in a minimized window no longer waits 300 ms for a frame that does not come.

## Dynamic blocks

A Stretch action's selection can now take other parameters (point, linear and flip), by their markers, the selection window or `Parameter "name"`, as chained-action tutorials do. A carried parameter with Chain Actions set runs its own actions with the movement the Stretch gave it (#5344).

## References and interface

XDWGFADECTL now fades the hatches of an attached drawing and a reference attached inside a block of the host drawing, as it fades the reference's lines (#4793). With the ribbon minimized to tabs, a panel's slide-out keeps the tool area it opens from (#5324). The ribbon's Top, Front and Right tools and the menu bar's 3D Views entries take the view names, so a language can word them apart from margins and buttons (PR #5342). With the pallet strip set to Icons and names or Names only, the tabs show their names again; only the icons were drawn.

## Text, menus and Start page

Text copied in the MTEXT editor and pasted back at the end of the text, a line with its break, no longer goes one formatting group deeper with every paste; the ninth paste was refused at the nesting limit (#5354). A submenu opened near the bottom of a long right-click menu no longer moves the whole menu up to stay on screen (#5355). The MTEXT editor's Style list and the table and dimension style dialogs no longer list the unnamed shape-file style loaded for complex linetypes (#5356). A recent document without a preview shows a larger icon with a badge naming its file type (#5353). In a drawing with very many texts, changing, moving, adding or erasing a text, and undoing it, no longer rebuilds and uploads the glyphs of all of them: only the chunk of text it lies in is made again. Text under a hatch shows whole right after HATCHTOBACK; parts of it stayed hidden until the next text edit.

## Surfaces

`ADDSURFACEBREAKLINES` adds lines, polylines, 3D polylines and feature lines to a TIN surface, also to the empty one the Create Surface window makes, and `ADDSURFACEBOUNDARIES` adds an outer, show, hide or data clip boundary (#5801).

SURFACEADDPOINT, SURFACEDELETEPOINT, SURFACESWAPEDGE and SURFACERAISE work on a surface imported from LandXML, made from stored triangles or copied: the rebuild starts from its stored triangles and applies the edits on top (#5340).

## Updates and loading

Install Update downloads in the background: the window stays usable, the notice shows a progress bar and the result, and the status bar carries the percentage once the notice is closed. A new release is offered two hours after it is published instead of one. The web app's loading screen shows how much of the program has arrived, also for returning visitors after an update.

## Surface elevation colors

`SURFACEELEVATIONS` has four more color schemes (#5111). **Mountain** runs from green low through yellow to orange high, and **Depth** from dark blue at the deepest through lighter blues to white. **Mountain and depth** colors below a typed water level with the depth colors and above it with the mountain colors; the change lies exactly on the level with any number or height of ranges and with fading, and the line takes it as `ZERO <elevation>`. **Blue to yellow** grows evenly lighter from dark blue to yellow, so it reads the same for eyes that mix up red and green. The four earlier schemes give the same colors as before.

## Duplicate reference definitions

A drawing can hold a reference that is placed nowhere and names a file that a nested attachment has already loaded. Opening the drawing no longer reads and keeps that file a second time; the reference loads when it is attached or reloaded. References placed in any space, stored unload flags and explicit reloads work as before (#5430).

## Nested DWG references

The External References palette can hide and restore a nested DWG under one parent for the current session. The parent file, its stored unload flags and the same drawing under other parents stay as they are (#5381).

## Reference and layer inspection

`XLA` (also `XLAYER`) reports the external reference that a picked object belongs to and the layer it takes effect on. It follows nested inserts, layer 0 inside blocks and images inside references, and changes nothing in the drawing (#5380).

## Grip snaps and tracking

A grip edit works the curves near the cursor out once for the drawing and the grip's original shape together. A cursor that rests on a point is acquired for tracking without another move. Dragging a minor-axis grip of an ellipse keeps the axis from the start of the drag, and crossings with very long polylines are found again in crowded places (#5422).

## Images in sheet viewports

Two viewports that show distant parts of one large image are each sharp at their own scale, also turned viewports and an image inside a reference that is placed several times. A binding still uses the path of the new definition (#5456).

## Previews at large coordinates

The guide line of `MOVE` and `COPY` no longer jumps at survey coordinates, and the previews of `ARRAY`, `FILLET`, `CHAMFER`, `OFFSET`, `MIRROR`, `ROTATE`, `TRIM`, `EXTEND` and `JOIN` use the same curves as the finished geometry (#5385).

## ECW images

`IMAGEATTACH`, `ATTACH` and dropping a file take ECW images (versions 1 to 3) on the desktop. A zoomed-in view and a plot read only the part they show, at the resolution they need, and the placement stored in the file is offered before a world file. An opacity band is not used yet, and the web version does not read ECW (#5382).

## Save As and IFCCAD files

Save As has separate lists for the format and its version. For IFCCAD it offers CBOR or JSON, with or without Zstd compression; a new file is compressed CBOR and an existing one keeps its own settings. All four open directly as `.ifccad`. What a conversion would lose is listed in the dialog before you choose the file, and saving the same file again only asks about new losses (#5149).

## External References tree

A drawing that two references use is listed under both of them, at its own level, and folding one branch leaves the other open. The palette no longer reads the referenced drawings a second time to build the tree: with 65 references its first refresh fell from 2.5 s to 23 ms (#5648).

## External References palette

The list and the tree can be filtered by name; matching branches open for the search and fold back afterwards. The host drawing folds with its own arrow, and Shift-click follows the order shown. Right-click a detail to copy it, or a path to open its folder (#5649).

## Polylines and hatches

In Quick mode `TRIM` takes the clicked segment out of a polyline that nothing crosses. `FILLET` rounds the corner between two segments of one polyline when one or both are arcs, and gives an arc that already rounds it a new radius. A hatch that is not associative has a grip in the middle of each side, with **Convert to Arc** and **Convert to Line** in its menu (#5906).

## Erased objects

A save leaves out the extension dictionary of an erased object, with everything in it (#5902).
