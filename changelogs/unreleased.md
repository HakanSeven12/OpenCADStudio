# OpenCADStudio - Unreleased (2026-12-21 to Present)

> **Summary:** External References can rename attached drawings and images and move direct placements to the front or back. Images and PDF underlays appear under their owning reference. Restored drawing references show Stale until a successful reload. External References hides unloaded descendants and avoids reading dormant drawings for missing paths. External References reuses the attachment tree read when a drawing opens. Layer toggles reuse unchanged block geometry and raster details. Hiding or freezing a layer clears its grips. Grip snaps use the same dimension and table pictures as the viewport, and a grip drag stops expanding nearby blocks at the reuse limit; the External References palette has a name filter and detail actions; the External References tree shows a shared drawing under every parent; Save As offers JSON or CBOR and compression for IFCCAD, and lists conversion losses before the file is chosen; ECW images can be attached; previews stay exact at survey coordinates; every sheet viewport sharpens its own part of a large image; grip snaps and object tracking share their curve work; `XLA`/`XLAYER` name the reference and the layer of a picked object; a nested DWG reference can be unloaded for the session; Opening a drawing skips an unplaced copy of a reference that a nested attachment already loaded; Faster chaining of hatch boundary edges while preserving join order; DWG references load when duplicate dependency rows carry the same valid fingerprint; Faster repeat refreshes of the External References palette on large drawing sets; Ctrl+PageUp/PageDown from the numeric keypad with NumLock off switch layouts again; MCP commands and scripts are one undo step each, with fixes for templates, paragraph breaks, paper-space blocks and managed-mode files; multileader bounds include their text; XREF attributes keep their text style; plugin panels no longer drop after many scene updates; Plugin API v83 creates alignments with station equations; dynamic block Stretch actions carry other parameters and fire their chained actions; XREF fading reaches hatches and references inside blocks; a minimized ribbon's tool area stays open under a panel slide-out; the ribbon and menu name the orthographic views with their view names; the pallet strip shows names again when set to show them; the MTEXT editor pastes a copied line any number of times; menus stay put when a submenu opens; text style lists leave out shape files; recent documents without a preview show their file type; surface edits work on imported surfaces; a plugin can ask for the default save format of new drawings; every new drawing has a fingerprint of its own; Elevation Colors adds mountain, depth, mountain-and-depth at a water level, and a blue-to-yellow scheme for color-blind eyes; the first rest of the pointer over a drawing with many solids no longer stalls; drawings with many texts open faster. A drawing with many texts sends a third less to the graphics card, and that text reaches the card faster on Linux.

## Fonts and text layout as a library

* **`ocs_text`:** the fonts and the TEXT/MTEXT layout are a crate of their own, with no window toolkit and no GPU below it, so other Rust programs can lay out a text without the application. *(asked for by @BjornFidder, #1616)*

## Text as its author saw it

- Letters of SHX, big and TrueType fonts stand at the widths and heights the drawing format gives them, so lines keep their length, break at the same words and stay on their anchors. One-line texts, attributes, paragraphs, columns, stacked fractions, table cells and leader texts all go by this (#5540).
- A drawing whose fonts are not on the computer keeps its line lengths, or nearly so: a table of open font data gives each missing font its letter widths, and a stand-in is fitted to them. A TrueType font that is nowhere and that the table does not know is drawn in strokes.
- Chinese, Japanese and Korean text comes from one font instead of a mix of strokes and a typeface, and fonts for columns (`@SimSun`) lay the signs of East Asia on their backs.
- TrueType text is no longer kerned, as the format sets each character by its own advance. Arabic, Hindi and other scripts that join are still shaped.
- The text of a multileader stands where the drawing stores it, and its frame and underline take the colour of the leader.
- With `MIRRTEXT` 0 a mirrored text keeps the mirror image of its own box, and a text that was upside down stays so.
- Long text-heavy drawings are laid out faster, on all processor cores.

## Road and site objects by view direction

- Surfaces, pipes, structures and corridors are drawn as the view asks for. Seen from the top they show the plan symbols of their style, from any other direction their 3D bodies with the components the style shows in 3D. This holds in the model, in each sheet viewport and in a plot. A pipe has its wall, and a box culvert its rectangular section.
- Profile and section views draw surfaces, pipes and structures with the components their style shows in a profile or a section. A section view takes its title and axis texts from its style.
- A survey figure is drawn with its lines and arcs, not as the box around it. The boundary of a catchment, the marker of an intersection, and a mass haul view with its axes, grid and line are drawn with the components of their styles, also when the drawing holds no picture of them.
- `ZOOM` Extents and Object, picking and the glow of a selection follow the 3D bodies in an angled view.
- An online map captured into a drawing is shown where it lies. It moves with the image commands, a DWG save keeps it, and Properties lists its copyright lines.
- PDF, DWF and DGN underlays of drawings that use the other name of their class are read as underlays. A material given to a face of a solid is read and written.

## Cross sections on sheets

- `SECTIONSHEETS` draws the cross sections along an alignment on numbered paper sheets, one layout a sheet: the surfaces, a table of levels, crossfalls, cut and fill, and where strings, pipes, services, IFC objects and solids cross. **Rebuild** makes the set again after the design changes (#5865).

## Corridors that follow elevations

- A lane, shoulder or other strip of a corridor takes the level of its outer edge from a 3D polyline or a feature line (an elevation target). The corridor follows the line when it is edited, and a width target runs to these lines and to alignments too. Where a line does not reach a section, the section keeps the assembly's shape and the rebuild says so. `EDITCORRIDORPROPERTIES` sets the target from the selected lines (#5845).

## A page for each layout in Print All

- Every row of the Print All dialog picks the paper its layout prints on and its orientation, also in a drawing without named page setups. The sheet is reduced or enlarged whole, and the row shows the scale: an ISO A1 sheet goes on ISO A3 at 1:2. The choice can be given to every ticked layout at once and saved to the layouts.

## Fitting a point cloud onto placed ones

- `POINTCLOUDALIGN`, or *Align…* on a floating cloud in the Point Cloud Manager, fits a scan onto clouds that are placed already. Two or three picked pairs give the start, and the fit then works on all points. The window says how well the place is known and in which direction the cloud could still slide. Where several places fit about as well, it lists them and chooses none. The drawing changes only with *Accept*, in one undo step (#6017, part 3 of #5841).

## Adjusting all point clouds together

- `POINTCLOUDADJUST` fits every two placed scans that overlap onto each other and adjusts them all at once, as a survey network is. Scans can be fixed, move, move together as a group, or be left out, and points with known coordinates hold or check them. The window shows how far each scan moves and how well it is then known, names a pair that does not agree, and saves a report as text and CSV. No scan moves before *Accept* (#6041).

## Comparing a point cloud with a surface

- `POINTCLOUDCOMPARE` colours a placed point cloud by its distance from a surface, square to it or in height, in the colours of the cut/fill map. The window says the mean, the spread, the share within the tolerance and where the greatest distances are, and saves a report as text and CSV. Points beside the surface or too far away are grey and counted on their own. Each class of the cloud can be taken in or left out, and classes from 64 up can be named. Everything can be typed on one line for a script (#6105, part of #6091).

## Weeding a point cloud

- `POINTCLOUDWEED` writes a copy of a point cloud in which no two points are closer than a typed spacing, and attaches it at the same place. A finer spacing can hold at edges, so that kerbs and corners stay sharp, and each class has its own rule. The points keep everything the file has of them, and the new file has the classes found or set in the program, which otherwise last until it closes. Only LAS files, and the original file is never changed (#6106).

## Parts lists and balloons

- `PARTSLIST` places a table of the parts a layout viewport shows, with their quantities, and `AUTOBALLOON` numbers the parts in view with balloons whose leaders keep clear of each other. `PARTSLISTEDIT`, or a double click on either, changes numbers, names and order, and leaves parts out (#6050).
- A parts list can stop at a level of the assembly: **Level** of `PARTSLIST`, or *Detail level* in `PARTSLISTEDIT`, lists the subassemblies that deep as one item each, and *Take Assembly Apart* and *List Assembly as One* change a single one. The balloons follow the list (#6085).
- `AUTOBALLOON` places its balloons many times faster. On a large sheet it could take several seconds for each part.

## Gaps in hatch boundaries

- When `HATCH` or `GRADIENT` finds no closed boundary, each gap that keeps the picked area open gets a red X. **Zoom to gap** goes to it, and **CLose gap** repairs it and goes on to the next; after the last one the area is filled (#6025).

## Fixes for scripts, plots and damaged files

- **Objects from plugins:** an object that a plugin makes for model space goes there also while a sheet is open. It went to the sheet (#6069).
- **Dimension texts:** the text of a dimension stands on its text point the way it does in a drawing from another program. It is an `MTEXT` in the dimension's block now, as there. As a `TEXT` it was centred on the ink of its letters and stood up to 0.1 mm beside it on paper (#6070).
- The text of `MLEADER` and `MTEXT` can follow the points on the same line, or stand on the next rows of a script up to a blank one. The rows were taken for commands (#6066).
- **Drafting Settings:** while the dialog is open, a click on ortho, polar tracking, object snap, object snap tracking or dynamic input in the status bar works, and OK no longer sets the old state back (#6021).
- **PDF plots:** a long straight edge of a solid fill between two rounded corners, such as the web of a steel section, stays straight and no longer bows out of its outline (#6020).
- **STEP import:** tubes and other bodies whose edges lie a little off their faces are no longer dropped. Bodies that cannot be imported are named as an error, a large assembly is read on every processor core, and its big solids are built in the background (#6001).
- **Opening large references:** a big solid that is built in the background no longer makes the whole drawing build its lines a second time when it arrives (#6002).
- **Solids at survey coordinates:** moving a solid, and uniting, subtracting or intersecting solids, takes the same time far from the origin as near it. Two plain cylinders took some 20 s to unite, and two partly over each other were refused (#6012).
- **Parts of objects:** Ctrl+click also picks vertices, segments of 3D polylines and the faces, edges and vertices of meshes, and with Closed areas on the area between objects. `SELECTIONMODES`, or the menu of Selection Filtering, sets which kinds. After Ctrl is let go, Tab steps through every part under the cursor. `MOVE` and `ROTATE` move the corners and edges of flat-faced solids, `ERASE`, `PRESSPULL`, `FILLETEDGE`, `CHAMFEREDGE`, `HATCH` and `BOUNDARY` take the picked parts, a material can go to a single face (and materials come along when objects are pasted or inserted into another drawing), Quick Select can pick the vertices, edges or faces of what it finds, and Properties counts and measures them (#6077).
- **3D polylines:** `LINETYPE3DPLINE` 2 runs the linetype from end to end through every vertex, so short segments keep their dashes (#6078).
- **Home › Properties:** lists for the text, dimension and multileader style. With texts, dimensions or multileaders selected, the list for them shows and changes their style; with nothing selected it sets the style of new ones (#6084).
- **Layer Manager:** the right-click menu of a layer has Select All, Invert Selection and Isolate Layer. Select All and Ctrl+A take the layers the list shows and leave out those a filter hides, and after a click in the drawing Ctrl+A selects its objects again, not the layers. Descriptions and viewport settings also apply to every selected layer in one undo step (#6074).
- **Balloons of multileaders:** a multileader with a block is drawn at the scale it is stored with. After a `SCALE` in AutoCAD its balloon was drawn as a dot, `SCALE` and `MIRROR` here left the block as it was, and a new overall scale in Properties counted twice for it (#6096).
- **Plan Sheets:** each side of the paper has a margin of its own, which leaves room for a title block along one edge (#6076).
- **Paper units in Plan Sheets:** the paper size, the margins and the overlap are in the unit of the paper, so an ANSI, ARCH or Letter sheet has them in inches and an ISO or JIS sheet in millimetres, whatever the units of the drawing (#6086).
- **Captures of a sheet:** a capture taken while the window is open shows the sheet's own notes, tables and balloon numbers again; they could be missing (#6073).
- **Back to the Model tab:** in a large drawing, a quick visit to a layout no longer throws the model's lines off the graphics card, and the search index for picking is built beside the window, not in its way. The long stalls on the way back are gone, and layouts come up faster (#6072).
- **DXF:** an associative array whose items were replaced by other objects keeps the list of them, in a file from here as in one from AutoCAD (hakanaktt/acadrust#1937).
- **Named views:** a view saved with a named UCS keeps it, in a drawing from here as in one from AutoCAD: the name was not saved, and in a DWG it was read as the UCS it is based on. Restoring the view makes the named UCS current again. A named UCS that is moved or turned afterwards no longer goes on under its old name (hakanaktt/acadrust#1939).
- **`ZOOM` Previous** steps back through up to 100 views instead of changing places with one, and the new **Next** (`ZN`) steps forward again. Wheel steps in quick succession are one step, and each layout, viewport and model tile has its own list (#6023).
- **Enter** at an empty prompt repeats the last command also when it ended at once: `ERASE` or `EXPLODE` on selected objects, a picked suggestion, or a ribbon button. Undo and Redo from the ribbon do not count, as Ctrl+Z does not (#6024).
- **Dimensions** go with their layer on `LAYOFF` and `LAYISO`: one whose picture is on an off layer was drawn again from its definition (#6028).
- **Large references** open faster: a new reference no longer searches the drawing for an old copy of itself, and its layers are replaced at once (#6029).
- **Going from a sheet to the Model tab and back** in a drawing with large references no longer builds their lines again when memory is short: both keep the geometry they share, and it counts once (#6052).
- **Reopening a DWG:** the layout another program left open is shown, also when this program had saved the drawing with another one open (#6048).
- **Command line:** the lines above the input can be selected and copied, and a click on them no longer goes through to the drawing. **Ctrl+V** after a copy of objects pastes what was copied in another program since, on every system (#6031).
- **Layer Manager:** a new layer stays below the current one while its name is typed, also in a sorted or searched list (#6049).
- **Layer Manager:** the printer of a layer that is not plotted stands in line with the others, with the red cross on its corner (#6053).
- **Quick Access Toolbar:** Options › Display › Window Elements sets how wide the layer list is, up to 600 pixels. In a narrow window it gives way before a button does (#6051).
- **Android:** Ctrl, Shift and Alt of a keyboard work, for shortcuts such as Ctrl+Z and for orbiting with Shift (#6027).
- **Civil records from a DXF:** alignments, points and the other Civil objects in a DXF, or in a DWG saved by a program that does not know them, are read as what they are and can be added to. Before, CREATEALIGNMENT was refused there with "root tree node cannot be read". Where that is not possible, the command says which version to save the drawing as (#6068). After an undo of the first one, an alignment can be made again.
- **Imports:** IGES files bring their lines, arcs, circles, ellipses, parabolas, hyperbolas, polylines, parametric splines and points, and a spline ends where the file ends it (#6042, #6043, #6056, #6061). What an IGES file draws through subfigures (its blocks) comes in at every place they are put (#6067). OBJ files with continued lines, an unreadable vertex or a comment behind a face keep their faces (#6034, #6036, #6065). SVG files in another encoding than UTF-8 are read, and what is fully transparent in one is left out (#6062, #6063). 3DS files keep accented names and the faces without a material (#6037, #6038). WMF texts are read in the character set of their font, and a restored drawing state brings back its pen (#6039, #6040). Quantized glTF models come in at full size (#6035), mirrored parts keep their faces outwards, triangle strips, fans and sparse positions are read, and buffer files with accents in their names are found (#6057, #6058, #6059, #6060). A file embedded in a drawing keeps the accents in its name (#6044).
- **DWG and DXF:** a table from a DXF keeps its title and header suppression, its rows without a background and its hidden borders. A DXF made from a DWG has the extended data of attributes. An R12 drawing with a damaged application table opens (hakanaktt/acadrust#1951).
- **Dynamic input:** a polar point such as `@1.5<-12` keeps its `<` on keyboards that type it with Shift. `MOVE`, `STRETCH` and `CIRCLE` took it as the temporary Center snap and went to another point without a word (#5997).
- A drawing written by a script, with its objects on map coordinates and its view left at the origin, opens on its objects instead of an empty screen (#5998).
- **`--serve`:** plugins are served while no request comes in over stdin, and the new operation `plugin_wait` waits until they have drawn, so the first `plot` after opening a drawing or `OOPS` has their graphics (#5940).
- A corridor or a station command no longer gives the stations of an undrawn transition between two curves (a compound Bloss, for example) to the line after it. The stations count on from its stored length, or are refused when that is not known (#5941).
- **Plugins:** a field of a dialog or panel can be marked as wrong or missing (`DialogValue::Invalid`, API v103, #5931), and a list scrolls to a given row (`DialogValue::ScrollToRow`, API v103, #5933). A plugin's panel can be dragged as wide as the Layers panel (#5930), and Properties follows a selection made by a plugin (#5929).
- Enter after a typed command that ended at once, such as `U`, repeats that command (#5934).
- **REST:** `limit` and `offset` in the query string of `GET entities` and `GET records` are used; a value that is not a number is refused (#5932).
- A spiral group of a Civil alignment is drawn in the shape it stores, and moving a point no longer turns such a spiral into a clothoid: the edit is refused (hakanaktt/acadrust#1898).
- A DWG or DXF saved again keeps dictionary entries whose object is missing, linetypes of the same name, the display values of polyline vertices, and the associative flag of a hatch without sources (hakanaktt/acadrust#1900).
- A preset view and a click on the ViewCube turn about what is in view, so a drawing at its real height stays in sight (#5876). Walls of a shaded mesh stay flat up to their corners (#5879).
- A large picture that a plugin adds is unpacked before the window needs it, and one placed with `IMAGEATTACH` is no longer unpacked a second time. The window stands still for a shorter time.
- `IMAGEATTACH`: a typed number is the width of the image (#5878). `OSMODE` and `ORTHOMODE` answer what the status bar shows (#5874).
- Alignments and profiles have a **Style** row in Properties, and a plugin can give them another style (`CivilAlignmentStyleSet`, `CivilProfileStyleSet`, API v102, #4133). A plugin can also change what a civil style draws with: the visibility, colour, layer, linetype and lineweight of its components, a point style's marker, the height, colour and orientation of a label style's text, and a profile view style's vertical exaggeration.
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
- Zooming inside a layout viewport no longer stops for seconds on a large drawing whose references hold linetypes with text or shapes (`PSLTSCALE` 1). The view keeps the old pattern until the new one is made in the background, and what the zoom does not change is neither made nor sent to the graphics card again (#5862).
- Large plans with references: zooming in two steps and out again no longer sends the visible part to the graphics card again at every second step (#5862).
- Large plans with references: a wide pan, or a zoom far in and back out, inside a layout viewport stops for less time, since the large blocks that stay in view are not made again (#6022).
- Switching between Model and a layout keeps the views already made while at least a quarter of the memory is free, so a large plan does not make them again (#5862).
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
- The edges of a solid inside a block plot in the lineweight of the solid, not in that of the block reference. ByBlock and layer 0 still take theirs from the reference.
- A negative first-line indent no longer moves an MTEXT line out of its box (#5812).
- Plotting several sheets to PDF that show the same aerial photo is quicker: the photo is reduced and packed once. Five A1 sheets took 3.2 s instead of 20.5 s.
- 3D objects that a plugin adds in batches no longer come in slower as the drawing fills: 15,400 buildings in batches of 500 took 3.2 s instead of 8.5 s. Lines added in batches come in faster too.
- Blocks palette, Libraries tab: the two **Browse** buttons open in the library that the path box shows, instead of the folder the system used last (#6101).
- Color fields and other gradients in the windows are drawn with OpenGL on older GeForce cards and OpenGL versions, too (#5946).
- Review notes in a space get the same marker size at any zoom. `REVIEWNOTE` › **Size** changes the size of all of them (#6103).
- A DWG of an imperial drawing keeps the page of its empty template section; other programs reported the section as missing (hakanaktt/acadrust#1964).
- **DXF R12:** the text of an MTEXT and the text and arrowhead of a multileader stay in their plane, for example on a wall (hakanaktt/acadrust#1962).
- Design Center: right-click a drawing you loaded with **Browse** to reload it or take it off the list, alone or with all the others. A file you load again takes its old place instead of being listed twice (#6099).
- An MTEXT that runs straight up or down a wall keeps its direction in a DXF, in a multi-line attribute and after a turn. LISP reads and sets the direction of a paragraph in any plane (#6100).
- Large drawings with a clipped reference: going back and forth between Model and a sheet no longer builds the blocks again each time, and opening takes less time (#6102).

## Animated previews in ribbon tooltips

- The tooltips of 24 solid and modify tools play a short preview of the command: Extrude, Revolve, Loft, Sweep, Presspull, Union, Subtract, Intersect, Slice, Thicken, Shell, Fillet Edge, Chamfer Edge, Offset, Mirror, Rotate, Scale, Stretch, Trim, Extend, Fillet, Chamfer and the rectangular and polar arrays. They are drawn in the colours of the theme and stop with the tooltip. **Options › Display** turns them off (#3099).

## Drawings other programs refused or changed

- **DXF:** a drawing with a lookup parameter of a dynamic block, or with an image clipped by a polygon, opens in AutoCAD. A spline with square-root or uniform knots keeps its shape there (hakanaktt/acadrust#1856).
- **DWG:** the current linetype and the current multiline style are saved as set (hakanaktt/acadrust#1858).
- Data an AutoLISP routine kept with `vlax-ldata-put` is written when a drawing is saved in another DWG version or as a DXF. Before, such a drawing was refused in another version (hakanaktt/acadrust#1930).
- **Gradings:** one to a surface or an elevation round corners is saved as the drawing's own record (hakanaktt/acadrust#1854). A grading group's surface follows the arcs round corners of the gradings the drawing brought along instead of their chords (hakanaktt/acadrust#1863).

## Viewport areas in model space

Zoom stays under the cursor in rotated viewports and at large coordinates. The crosshair and double-click hit testing respect curved and concave VPCLIP outlines.

- `VPAREAS` (**View › Viewport Areas**) outlines in the Model tab what each layout viewport shows, with the layout name and the scale. A double-click on an outline opens its layout. The outlines do not plot and are not saved in the drawing (#5824).

## Plugin API v100

- `entity.graphics_set@1` takes `"mode": "replace"`: a plugin's symbol is shown in place of the line, polyline or text it hangs on. The hidden lines are not plotted, highlighted or picked; grips, properties and the file stay as they are (#5868).
- `entity.graphics_set@1` takes a part of the kind `wipeout` (plugin API v106): a polygon without a frame that hides what is drawn before the object, on screen and on a plot, while the object's own lines and what is drawn after it stay in view (#5990).
- A viewport erased from a layout leaves the layout's list of viewports as well, and an undo puts it back. Entries of lost viewports in a file are dropped when it is saved (#5991).

## Plugin API v98

- The plugin that owns a panel hears when the panel comes on screen and when it leaves it (#5823).

## Quick Profile: point clouds, IFC objects, and keeping a section

- **IFC objects** in the pallet's Settings draws the outlines of the attached IFC files' objects where the line cuts them, with the drawing's 3D solids and the bodies of walls, doors, windows, stairs and multi-view blocks. Measuring snaps to them and the printed page has them (#5825).
- The Quick Profile pallet shows the points of the attached point clouds in a slice along the line, in their colours. Measuring snaps to them and the printed page has them (#5819).
- **Keep in drawing** turns a section along an alignment into surface profiles and a profile view at the chart's exaggeration, in one undo step (#4611). `CREATESURFACEPROFILE` along the alignment itself now stores the elevations too, so the profile shows at once.

## Drawings with large corridors open faster

A built corridor keeps millions of short texts in its record, the codes of every point and link at every station. Drawing one read the whole record several times over. It is now read once for its links, and its references are read without the texts.

## Large assemblies of solids

- Orbit, zoom and hover are faster over a large 3D assembly, and it opens in about a third of the memory: a part of a block placed smaller than drawn is meshed for the size it shows at, and in a parallel view a part a few pixels across draws no silhouette (its edges are still drawn). (#6010)
- Zooming over a large 3D assembly no longer stops for a moment each time the zoom doubles: the outlines drawn last stay until the new ones are found in the background. Parts outside the view are not drawn (#6018).
- The edges of white solids inside blocks show on a white sheet in 2D wireframe, as those of solids outside blocks do (#6018).

## Drawings with a terrain

A drawing with a large terrain or another large mesh opens faster and with less memory. The program worked out which edges of a mesh to draw by keeping a separate list of faces for each edge. It now sorts the edges once. Without a window, a drawing with a terrain of 1.2 million triangles opens in 2.4 s where it took 3.1 s, and needs 330 MB less at its highest. The edges drawn are the same.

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

Each plan view uploads nearby raster tiles and overlay lines with a margin for short pans. ECW detail follows screen resolution and shared tiles stay available while another viewport needs them.

After hiding a layer of lines, the editor could pause while checking whether a raster needed more detail. A line and an image can share a parent block. OCS used to search the block hierarchy again even when only the line changed visibility. Model and viewport image lists now keep their existing detail crops when the changed layer affects only wires. Changing an image or its placement still refreshes the list. An earlier unrendered change cannot bring a hidden image back.

Compared with `8979de6aa` (PR #5664) on the same read-only site plan with 1,788,065 entities, 21,036 layers, 46 DWG references and 45 ECW images. Windows Release, DirectX 12, 1551 × 920, low-memory mode. Three runs per build each measured eight `Defpoints` cycles after a warm-up, without edits or selection. The order of the builds was reversed for the middle run. Each toggle waited for the preceding edit frame. Median time from requesting the toggle to receiving the first editor state fell from 511 to 63 ms to hide and from 406 to 76 ms to show. The reply can precede drawing. Median time from edit dispatch through frame encoding changed from 2,318 to 2,065 ms to hide and from 2,191 to 1,892 ms to show.

Background load varied. Matching samples within five percentage points of background CPU use and 1 GiB of available memory gave 500 to 57 ms to hide (13 pairs) and 390 to 73 ms to show (14 pairs). Both builds passed 55 checks on the same drawing across Model, Layout1 and its active viewport, including grips, endpoint snaps, freezing, LINE previews, cancellation, completion and undo. The renderer passed 1,784 tests plus the regional layer pick test. Five of 78 separate GPU tests failed with the same diagnostics as before on a GeForce GTX 670.

## Layer visibility on large referenced drawings

The ribbon, Layer Properties and LAYWALK build the visible rows with a small margin. Filtering, keyboard selection and adding a layer keep the active row in view.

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

Sheet zoom reuses viewport linework while visible linetype detail is unchanged. The late drawing pass skips opaque spans.

A view of a model with thousands of faces no longer stops the window. `VIEWBASE`, `VIEWPROJ`, `VIEWSECTION`, `VIEWDETAIL` and `VIEWUPDATE` work their views out on a thread, and so does the update when a layout opens. The drawing changes once the views are ready, as one undo step. Esc, another command, UNDO or closing the drawing cancels them; a newer update replaces the one that runs. Scripts, automation and plots still get their views before they go on.

## Saving

A save that the disk or the network drive refuses no longer costs the drawing. Some drives take every byte and only report at the end that there is no room; OCS did not look at that answer, said "Saved" and put the cut file in the place of the drawing, and its `.bak` could be cut the same way. Now the new file has to be whole on the disk before the backup or the drawing is touched. If it is not, the command line says that the drawing is not saved and why, the drawing stays marked as changed, and the old file and its backup stay as they were. This holds for DWG, DXF, IFCCAD, WBLOCK and the autosave copies. For DWG R12 to R2000 the last bytes could be lost on a plain full disk as well.

## Hatch boundaries

Hatches with long edge lists could take extra time to prepare. The renderer now skips edges that cannot improve the current match and stops at the first exact join. On a synthetic 4,096-edge boundary, median chaining time fell from 14.27 ms to 0.14 ms in order and from 14.68 ms to 5.51 ms after shuffling. The resulting points and directions matched on 1,000 generated inputs. Regression tests cover ties, reversals, gaps and empty edges.

A boundary that `BOUNDARY` or `HATCH` with Retain boundaries draws round an arc or a circle has one bulged segment for it, with a vertex at each end of the arc. It had a vertex for every short piece the arc was traced in, so a grip drag at a corner bent only the last piece and the outline lost its arc (#5637).

The Hatch panel puts Inherit Properties on a row of its own, above Cancel and OK. With longer labels, as in Spanish, the three buttons did not fit the panel and OK was squeezed to a sliver (#5639).

## DWG references

A previously missing DWG or DXF can reappear on disk while its geometry is still absent. The palette, command line and automation report Stale until a successful reload. Regression tests cover restoring a file in an open drawing, failed reloads, a valid empty drawing, undo and redo.

An attachment could appear in the reference list without its geometry when more than one FileDepList entry identified the same drawing. Matching valid fingerprints are now accepted. Tests with a generated DWG verify loading and reloading, the warning for a different drawing, and preservation of existing geometry when a duplicate has a conflicting, missing or malformed fingerprint.

## External References

External References now resolves an image relative to the drawing that displays it, even when a file with the same name exists beside the host.

Opening External References after a DWG load reuses the attachment tree. If a missing child returns or a file changes, the next refresh rebuilds the affected walk. On a local drawing with 3,624,651 entities and 189 reference rows, collecting the first list after loading took 357.84 s before and 1.48 s after. Resolution plus collection took 803.86 s and 339.02 s. Median refresh over three further calls went from 1.82 s to 1.24 s. One run per build on Windows in the dev profile, excluding window rendering.

Editing a drawing with the palette open could trigger a reread of every referenced drawing after the scan cache reached 64 entries. OCS now evicts individual old scans and rechecks file stamps before reuse. With 65 synthetic DWG references, median list refresh time fell from 95.69 ms to 2.79 ms and repeat reads fell from 65 to zero. Changing one file caused one reread. Tests also cover missing and reappearing nested drawings.

## Keynotes

`KEYNOTE` opens a palette with a numbered list of notes, kept in the drawing. **Place** puts a note's key on a multileader, **Convert Leaders** turns multileaders already written into numbered tags, and **Legend** places a table on a layout that lists only the notes its viewports show. A tag can show the text too, and words of its own in brackets. A note taken out of use keeps its number as *Not used*. The list is imported and exported as tab-separated text.

## Objects of other applications in DXF

The save warning lists proxy objects and entities whose separate text stream would be lost in a DXF older than 2007.

A drawing with objects only another application can read (BricsCAD's mechanical and BIM data, for instance) keeps them in a DXF, as proxy objects; they were left out before, and a recovery copy in DXF was called incomplete because of them. Saved from DXF to DWG, such a proxy is stored under its own class again, so its application finds it.

## Dimension text

Linear and aligned dimensions can reuse a current spatial index to find geometry at their definition points.

`DIMTEDIT` with Left or Right puts the text at that end of the dimension line, whichever extension line was picked first; a dimension drawn from right to left had them the wrong way round. The text now stands inside the extension line, clear of the arrowhead, and Center keeps it above the line when the style says so (#5791).

`DIMSPACE`, the Distribute option of `DIM` and `DIMTEDIT` move annotative dimensions on screen too. They changed the dimension, but not the place its annotation scale keeps, which is the one that is drawn (#5796).

The MTEXT option of `DIMRADIUS`, `DIMDIAMETER`, `DIMARC`, `DIMANGULAR`, `DIMORDINATE` and `DIMJOGGED` opens the editor at the height the current dimension style draws the text. All but `DIMJOGGED` opened it 2.5 units high whatever the style said, and `DIMJOGGED` ignored a fixed height of the text style (#6087).

A text angle that cannot be read is refused and asked for again in every dimension command, as in `DIMLINEAR`; the others dropped it without a word (#6087).

`DIMDIAMETER` answers a point it cannot read with "Invalid point input.", as `DIMRADIUS` does (#6090).

`DIMLAYER` and `MLEADERLAYER` with a name that is no valid layer name (`bad/name`) mean the current layer. They made a layer other programs cannot name. Setting them can be undone, as with the other layer variables (#6090).

## Find and Replace

A search also finds the texts and block attributes of objects that name no owner, which the drawing shows but the search left out (#5789).

## Keyboard shortcuts

With NumLock off, the keypad 9 and 3 keys are PageUp and PageDown again, so Ctrl with them switches to the previous or next layout (#5327). With NumLock on, Ctrl with a keypad digit is still the digit's shortcut (#5046).

## Automation (MCP)

A `command` call with handles is one undo step again: when nothing was selected beforehand, undo used to take back nothing and then the operation before (#5328). `script_run` keeps all of its lines in its one step. `new` with a template opens a drawing of its own instead of replacing the open file and keeping its edit lock (#5329). A newline or `\P` in a `text_replace` replacement is a paragraph break (#5331). `blocks` takes `layout` and lists paper-space inserts (#5332). Managed mode reads `entities_file` and `records_file` from the work folder and checks them like inline definitions (#5333). `records` warns about an unknown path, batch steps report what `entities_create` added, the bridge no longer logs a `plugin_commands` error after `new`, and a document's title follows its opened file (#5334). `sysvar` reads and sets `LAYOUTCREATEVIEWPORT`, `layout_create` takes `viewport`, `response_detail: summary` works for single operations, `block_import` runs on a background document, `save_verified` can be a batch step and `entities_create` takes `linetype_scale` (#5335). A query builds the answer for the asked page only: `limit: 1` in a large drawing no longer costs as much as reading all of it.

## Drawing data

PURGE removes unused application registrations in one pass. The dialog keeps its selection while scrolling through large lists.

A multileader's bounds include its text, so block `local_bounds` cover leader text (#5330). Attributes of a block reference inside an attached drawing keep their text style, layer and linetype, and a dimension style's text style is renamed with the reference (#5338). The autosave copy of a drawing is written in the format it was opened or saved in: a DXF drawing recovers as DXF and an IFCCAD drawing as IFCCAD, also one with content OCS cannot show, which had no autosave before. When that format would lose something, such as a civil object, the copy is a DWG, which keeps it. Save As offers the drawing's own format for a recovered drawing either way (#5431). A save as DXF, also a plain Save of a DXF drawing, now asks first when it would drop civil objects such as an alignment and names them; they were left out without a word. `--export` to DXF refuses them without `--allow-lossy`; SAVEALL, a script without a window and a plugin that saves as DXF report them on the command line. After a Save As, fields with the drawing's file name show the new name. Every new drawing gets its own `$FINGERPRINTGUID`, also one started from a template and a New Sheet made from one; opening a file and Save As keep the one it has (#5431).

## Plugins

A panel plugin that republishes its scene no longer gets disconnected after about 10,000 scene elements in all: the decode budget is per message again (#5336). Plugin API v83 adds `CivilAlignmentCreateWithEquations`, an alignment with station equations in one undo step (#5341). A plugin thread that waits for each answer now gets its requests served in the same turn instead of one per 100 ms, so a background export or import in a plugin finishes many times sooner. A plugin can ask for the format new drawings are first saved in, with `default_save_format` in its `plugin.toml`; Options names the plugin that asked, and a format picked there always comes first (#5431). A start removes the plugin copies that a crashed or killed run left in the temp folder (`ocs-plugin-shadow`); they stayed there for good. A text field in a plugin panel no longer loses letters when the plugin registers its panel again while you type. Many record writes by a plugin no longer slow down with the size of the drawing: each one read every object to look for associated centre lines and centre marks (#5460). The drawing a plugin asks for is put together faster: the objects are divided over the processors and copied fewer times, with the same bytes for the plugin. What a plugin asks outside a command is answered when it arrives, no longer at the next 100 ms tick, and the window gets time to draw between two turns. A plugin command in a minimized window no longer waits 300 ms for a frame that does not come.
- Data that a plugin stores on objects for its own use no longer makes the program redraw the drawing, and neither does undoing or redoing it: an export that gave 23,846 objects an identity took 8.8 s instead of 21.4 s.

A plugin whose request for the drawing fails once asks for it again on its next read. It worked on an empty drawing until its command ended (#6088).

## Dynamic blocks

A Stretch action's selection can now take other parameters (point, linear and flip), by their markers, the selection window or `Parameter "name"`, as chained-action tutorials do. A carried parameter with Chain Actions set runs its own actions with the movement the Stretch gave it (#5344).

## References and interface

XDWGFADECTL now fades the hatches of an attached drawing and a reference attached inside a block of the host drawing, as it fades the reference's lines (#4793). With the ribbon minimized to tabs, a panel's slide-out keeps the tool area it opens from (#5324). The ribbon's Top, Front and Right tools and the menu bar's 3D Views entries take the view names, so a language can word them apart from margins and buttons (PR #5342). With the pallet strip set to Icons and names or Names only, the tabs show their names again; only the icons were drawn.

## Text, menus and Start page

While TEXT and MTEXT are being edited, the editor skips idle rollover picks and avoids rechecking unchanged history entries.

Text copied in the MTEXT editor and pasted back at the end of the text, a line with its break, no longer goes one formatting group deeper with every paste; the ninth paste was refused at the nesting limit (#5354). A submenu opened near the bottom of a long right-click menu no longer moves the whole menu up to stay on screen (#5355). The MTEXT editor's Style list and the table and dimension style dialogs no longer list the unnamed shape-file style loaded for complex linetypes (#5356). A recent document without a preview shows a larger icon with a badge naming its file type (#5353). In a drawing with very many texts, changing, moving, adding or erasing a text, and undoing it, no longer rebuilds and uploads the glyphs of all of them: only the chunk of text it lies in is made again. Text under a hatch shows whole right after HATCHTOBACK; parts of it stayed hidden until the next text edit.

The text editor that `ATTEDIT` opens on a multi-line attribute value writes at the height of the attribute. It was always 2.5 units high (#6089).

## Surfaces

Adding edges to an associative surface preserves the earlier region references and links in its subentity manager.

`ADDSURFACEBREAKLINES` adds lines, polylines, 3D polylines and feature lines to a TIN surface, also to the empty one the Create Surface window makes, and `ADDSURFACEBOUNDARIES` adds an outer, show, hide or data clip boundary (#5801).

SURFACEADDPOINT, SURFACEDELETEPOINT, SURFACESWAPEDGE and SURFACERAISE work on a surface imported from LandXML, made from stored triangles or copied: the rebuild starts from its stored triangles and applies the edits on top (#5340).

## Updates and loading

Install Update downloads in the background: the window stays usable, the notice shows a progress bar and the result, and the status bar carries the percentage once the notice is closed. A new release is offered two hours after it is published instead of one. The web app's loading screen shows how much of the program has arrived, also for returning visitors after an update.

## Surface elevation colors

`SURFACEELEVATIONS` has four more color schemes (#5111). **Mountain** runs from green low through yellow to orange high, and **Depth** from dark blue at the deepest through lighter blues to white. **Mountain and depth** colors below a typed water level with the depth colors and above it with the mountain colors; the change lies exactly on the level with any number or height of ranges and with fading, and the line takes it as `ZERO <elevation>`. **Blue to yellow** grows evenly lighter from dark blue to yellow, so it reads the same for eyes that mix up red and green. The four earlier schemes give the same colors as before.

## Duplicate reference definitions

A drawing can hold a reference that is placed nowhere and names a file that a nested attachment has already loaded. Opening the drawing no longer reads and keeps that file a second time; the reference loads when it is attached or reloaded. References placed in any space, stored unload flags and explicit reloads work as before (#5430).

## Nested DWG references

Images and PDF underlays inside an attached drawing now appear under their immediate owner. Reloading the drawing no longer creates extra host rows. A regression test checks two attachments of the same drawing, a host image with the same name, a missing image that returns, an unused PDF definition and removal of temporary definitions before saving.

The External References palette can hide and restore a nested DWG under one parent for the current session. The parent file, its stored unload flags and the same drawing under other parents stay as they are (#5381).

## Reference and layer inspection

`XLA` (also `XLAYER`) reports the external reference that a picked object belongs to and the layer it takes effect on. It follows nested inserts, layer 0 inside blocks and images inside references, and changes nothing in the drawing (#5380).

## Grip snaps and tracking

Space steps a hot grip through Stretch, Move, Rotate, Scale and Mirror also while the caret is in the command line, where it placed the grip instead, and on the grips of circles and rectangles (#5060).

`D` at a circle's quadrant grip takes the diameter instead of the radius, as in `CIRCLE`; `R` goes back to the radius (#5994).

The grip at the centre of a group takes clicks again: it moves the group, and Space, the right-click menu and the typed modes work on the whole group (#5992).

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

Unloading a DWG hides its descendants while independent placements and missing files remain available. The list reuses known ownership and checks dormant DWGs only for unresolved ownership of empty, unplaced definitions with an accessible source. Tests cover a drawing saved with an unloaded parent, two occurrences, repeated reloads and a missing file sharing a name with an inactive child. In a combined Windows dev build on `ab8025756`, narrowing the check reduced first list collection from 61.57 s to 1.02 s on a 3,624,651-entity drawing and kept all 36 missing rows available for repair.

A drawing that two references use is listed under both of them, at its own level, and folding one branch leaves the other open. The palette no longer reads the referenced drawings a second time to build the tree: with 65 references its first refresh fell from 2.5 s to 23 ms (#5648).

## External References palette

**Rename reference** changes the block name of an attached drawing or the image dictionary entry of a raster image. All placements use the new name. The drawing's dependent layers, blocks, linetypes, text styles and dimension styles follow it. The source file and its saved path stay the same (#5649).

Bring to Front and Send to Back in the reference menu move unlocked placements in the current space. Double-clicking a direct drawing’s Type cell switches Attach and Overlay. Detail values allow partial text selection, and a filtered tree shows arrows only for matching branches. Tests cover menu clicks, switching the type twice, ordering multiple insertions and undo.

The list and the tree can be filtered by name; matching branches open for the search and fold back afterwards. The host drawing folds with its own arrow, and Shift-click follows the order shown. Right-click a detail to copy it, or a path to open its folder (#5649).

## Polylines and hatches

In Quick mode `TRIM` takes the clicked segment out of a polyline that nothing crosses. `FILLET` rounds the corner between two segments of one polyline when one or both are arcs, and gives an arc that already rounds it a new radius. A hatch that is not associative has a grip in the middle of each side, with **Convert to Arc** and **Convert to Line** in its menu (#5906).

## Erased objects

A save leaves out the extension dictionary of an erased object, with everything in it (#5902). A save no longer removes a record of the open drawing because an object with the same handle was erased in the drawing before it. Hidden objects, LAYWALK and what plugins show with objects no longer carry over to the next drawing in the same tab either (#5965).

## Pointing at solids

The first time the pointer came to rest after opening a drawing, a search tree was built for the triangles of every solid in it, also of those nowhere near the pointer. A tree is now built when the pointer is over the box of its solid.

## Opening drawings

Opening a drawing with many texts keeps all processor cores busy. Each text searched its font three times among all installed fonts, and the threads waited in line for that search; a font is now searched once. The letter outlines of texts, attributes and leaders are traced only where something uses them (scripts whose letters join, exploding, extents): the drawing itself shows letters from its glyph atlas.

## Saving settings

The window no longer waits for the disk while the settings are saved, which happens each time a drawing is opened. On a busy disk that wait could take more than half a second. The program still finishes the last save before it closes.

## Text on the graphics card

A letter goes to the graphics card as its four corners. It went as the six corners of its two triangles, which took half as much memory again there and an extra copy of all letters when a drawing opened, or when its texts changed. On Linux, that text is written to the graphics card from front to back. It was often copied from back to front, which made the system hand out the memory one page at a time instead of sixteen.

## Point clouds and the grid

Attaching a point cloud asks whether it is georeferenced and whether it is scaled to the grid (**Attach Point Cloud**, or *Georeferencing* in `-POINTCLOUDATTACH`). A cloud that is not scaled takes the combined factor (grid and height) in east and north; its heights stay. The Point Cloud Manager lists the clouds under *Fixed* and *Floating*, and Properties has a scale for the plan and one for the heights (#5841).

## Plot Preview

`PREVIEW` opens the Plot Preview window with the page setup of the layout, and **Plot Preview** in the File menu and on the Quick Access Toolbar is no longer greyed out. `-PREVIEW` writes the SVG file that `PREVIEW` wrote before (#5995).

## Images clipped to the photo

`IMAGECLIP` has an **Outline** option, and the Image tab a **Clip to Photo** button: an orthophoto is clipped to the photo itself, without the white or black painted around it. The result is an ordinary clip boundary (#5993).

## A map behind the drawing

`GEOMAP` shows an aerial photo or a road map behind the drawing, in plan and in 3D, for the Model view or for one viewport of a sheet. The pictures come from a plugin (Plugin API v105); without one that offers a map there is nothing to show. The drawing needs a location (`GEOGRAPHICLOCATION`). The map is not an object and is not plotted.

## Plugin API v104

A plugin can ask how the user moved, turned, scaled, mirrored or copied whole objects, with the matrix and the handles, so coordinates it keeps on them go along (`drawing.edits@1`, #5967). It can say that its graphics for a change are there (`drawing.drawn@1`), and `plugin_wait` waits for that with `"plugins"` (#5940).

## Plugin API v107

- The lines, polylines, circles and arcs a plugin shows with an object can have a lineweight of their own (`entity.graphics_set@1`, #6046).
- What a plugin shows in paper units has its size in every viewport, by the annotation scale of that viewport and not that of the Model tab. An object can have parts of its own for single annotation scales (`scales`, #6054).
- A plugin that keeps coordinates in records of the drawing can make a save wait until it has moved them along (`drawing.drawn@1` with `before_save`, #6026).
- The start a plugin gives to an empty attribute stays as it is (#6047). Going to another drawing and back no longer makes an undo step of an aborted plugin command (#6033).

## Plugin API v105

A plugin can bring the pictures of a live map (`set_map_sources`, `add_map_tiles`), and a point step can take a typed keyword or number as well (`InteractiveInputKind::PointOrText`).

## Typed answers in LISP

A number typed at `getdist`, `getangle` or `getorient` and an `initget` keyword typed at `getpoint` or `getcorner` reach the routine again, instead of "Invalid point.".

## Undo and Redo of plugins

A plugin group that removes everything it added leaves no undo step, and Redo still works after it (#5964).

The same goes for a group that goes to another layout, whether it comes back or ends there (#5964).

Undo and redo of a plugin step that changed objects and wrote the plugin's own records no longer rebuild the whole drawing. The two states are compared at that moment, and when only the step's objects and those records differ, just these are redrawn and named to plugins: `records` in `DocumentChangedDelta` now also holds the records that undo and redo changed. A step that also changed something else, such as a layer or a block definition, still takes the full path. What a plugin draws in answer to an undo no longer takes the handle of an object that redo brings back.

## Thin lines

A hairline is one pixel wide in a picture taken of the drawing on a scaled display, as it is on screen. It was thinner there, and with line smoothing off some horizontal and vertical lines were missing (#5966).

## Sheets

`PLANSHEETS` splits a plan too large for one sheet over several layouts: give the paper, the scale, the margin and the overlap, and each layout gets a locked viewport at the exact scale. *Change* makes a set again with other settings. Where a neighbouring sheet goes on there is a match line with a label that names it, and the label follows a new name of that layout. A key plan in the corner of each sheet shows all sheets of the set with a frame around the current one (#5999). The settings are in one window, which counts the sheets while you type and can give the viewports a view template. **Plan Sheets** on the View tab opens it; `-PLANSHEETS` keeps the prompts, for scripts (#6004).

A viewport of a layout inserted from a file keeps the outline that clips it.

A picture inside a block, such as a logo in a title block, no longer plots with an outline around it at `OLEFRAME` 2.

`-FIELD` takes the handle of an attribute definition, so blocks inserted after that show the field, and `ATTSYNC` brings it to the placed ones. A code given with its `%<` and `>%` now keeps updating.

A field in an attribute definition goes along when its block goes to another drawing by copy and paste, the Blocks palette, a tool palette or a sheet set. A drawing that gets its first field that way, or by `WBLOCK`, keeps it when saved as DWG.

`ATTSYNC` replaces the field of an attribute when its definition has another one. The old field stayed behind, and its next update wrote the old value back. A field set on a single attribute stays with it.

The MTEXT editor shows a text in its own colour or its layer's while you edit it.

`VIEWTEMPLATE` makes a view template from a layer state and links layout viewports to it, so they keep the same layers and, if wanted, the same scale. `UPDATE` brings them up to date, a viewport changed by hand keeps its change until `RESET`, and `UNLINK` or `DELETE` leaves them as they look. `VIEWTEMPLATE` alone, or **View Templates** on the Layout tab, opens a window to edit the templates: name, scale and rules, with the layers that each rule matches. Nothing changes in the drawing until **Apply** (#5988). A layer that is added or renamed while you work follows the rules at once, in the same undo step; for new layers that came with an xref, the command line says how many wait for `UPDATE` (#6000). Properties of a viewport shows its template, the number of settings that differ and a way back, and the Layer Manager marks each of them with a dot (#6003). A save to R12, which cannot store view templates, asks first (#6019).

## Files

Multiline text in a DWG from before 2007 is read and written by the character set of each font in it, so Cyrillic, Greek or East Asian letters after a font change come out right.

A DXF with an attached drawing keeps the link between the attachment and its layers, linetypes and text styles.
