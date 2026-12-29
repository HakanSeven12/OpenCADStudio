# OpenCADStudio - Unreleased (2026-12-28 to Present)

> **Summary:** Point clouds attach faster and with much less memory. More for the drawings listed in the Design Center. A multileader keeps its blocks in a DXF R12. Point clouds are compared along their normals, and dense ones classified in seconds. Tags show the values of property sets in the drawing.

## Point clouds

- A point cloud (RCS, RCP) is read in parts and unpacked on all processor cores, straight into the lists that the drawing keeps. The window stands still for a shorter time, and the read takes much less memory. When a disk or network error stops the read, the message names the scan file, and attaching the cloud again reads it again (#6109).
- Attaching a point cloud reads its file once. It was read twice, for the prompt or the window and again to place it, which took twice the memory (#6109).

- `POINTCLOUDATTACH`, `ATTACH` and `XATTACH` take a **LAZ file** (`.laz`), a compressed LAS file, and give the cloud of its LAS file. `POINTCLOUDWEED` reads it too, and writes a LAS file (#6183).
- A cloud of a **LAS or LAZ file with more than 50 million points** shows all its points up close: a view that comes near reads the missing ones from the file and shows them a moment later. `QUICKPROFILE` reads them near its line too. `POINTCLOUDCACHESIZE` is the memory for them (#4627, #6198).
- **Plots** show the points of a cloud in every view that shows them on the screen: viewports in 3D Wireframe and Hidden, the Model tab, a window of a sheet and the frames of a batch plot. Only viewports that plot shaded had them. The points lie under the lines, and a plot waits for a cloud that is still being read (#6202).
- `POINTCLOUDCOMPARE` also measures **along the cloud's own normals**, from the mean of the points around, which averages the noise of the scan. It can leave out a part of the surface that looks another way than the cloud (#6117).
- `POINTCLOUDCOMPARE` keeps long lists of limits whole, sees that the scan file was replaced, and **Keep in drawing** and **Save report…** work only while the colours on show are those of the settings as typed (#6136).
- **Find normals only** in the same window gives normals to a cloud whose file has none, so that `POINTCLOUDSTYLIZE` › Normals works for it. **Pick scanner…** says where the scanner stood, and the normals look towards it (#6117).
- `POINTCLOUDCLASSIFY` takes seconds instead of minutes on a dense scan: its time grows with the number of points, not with how close they are (#6115, #6118).

## Layouts

- `VIEWDETAIL` also takes a detail of a **viewport** or of the **model**, so of 2D drawings too: pick the center and the radius, type the scale, and click where it goes. The detail is a round viewport with a title. Its circle and letter stay right when the scale of a viewport changes.
- **IFC sections and elevations as drawing views:** on a layout, the IFC window has a new choice, **Drawing view**, with a scale. The view keeps its link to the file: `VIEWUPDATE` draws it again when the file has changed, and dimensions on it follow their lines. `VIEWPROJ`, `VIEWSECTION` and `VIEWDETAIL` make further views from it, as from a view of solids (#5821).
- `PLANSHEETS`: plugins can offer **title blocks** for the sheets. A list in the window shows the ones that fit the paper. The chosen one sets the margins, so the views stay clear of it, and one undo takes back the sheets with their title blocks (#6195).

## Property sets

- **Tags:** `PROPERTYSET` › **Tag** places a text beside each selected object that shows the value of one of its properties. The text changes with the value, and a block that you can edit gives it its look (#2475).
- The tags in drawings from architectural CAD programs show their texts, such as a room number or a door mark. Only their frames were drawn. They follow a change of the property too, and go along when their object is moved, copied or erased (#2475).

## Architectural drawings

- **Wall hatches:** a wall from an architectural CAD program shows in plan the hatches of its style, layer by layer: patterns, plain or crossed lines and solid fills, with the colors the style or the material gives them. Only the outlines were drawn. Low walls that a plan does not cut stay empty, as they do there (#6205).
- **Architectural walls:** a niche or a part that stands out, made with a wall modifier, is drawn in plan and in 3D when it goes over the whole height of the wall's right face at the size its style is drawn (#6205).
- **Doors, windows and wall layers** show in plan the colors, linetypes and lineweights of their parts, such as a dashed swing or glass in a color of its own, and leave out what the style hides. All of an object had one look (#6205).
- **Windows and openings:** the lines of the wall that run on across a window follow the faces of the wall, also where the frame does not stand in its middle, as in a wall with several layers (#6205).

## Speed

- **First drawing:** its window shows sooner after the start of the program. The shaders are made ready while the Start page is up, except with OpenGL (#6177).
- **First hover in a viewport:** in a large site plan with references, finding what can be picked under the cursor looked at every object in them. It now looks only at the blocks that hold fills, on all processor cores (#5862).
- **REGENALL and opening:** a drawing made of few, very large references is drawn again on all processor cores. One core did all of it (#5862).
- **Large clipped references:** opening and `REGENALL` take less time and memory, because the parts outside the clip boundary are no longer kept until the end. Going back to Model after the cursor was over the drawing is faster too (#6144).
- **Memory of an open drawing:** the lists of objects read from a DWG or DXF take 11 to 16 % less in the drawings measured, and more in a drawing of plain points (codec #1990). A drawing of many simple objects, such as one made from a PDF, takes another quarter less (codec #1991).
- **Memory:** after a drawing is opened or saved, the program gives the memory it no longer needs back to the system within seconds. The processor cores that had done the work held on to it (#6141).
- **Between Model and a layout:** the lines of the blocks are prepared for the graphics card on all processor cores (#5862).
- **Text editor:** typing keeps up in a long text. Spell checking read the whole dictionary again for every word on every key (#6122).
- **Plugins in a large drawing:** a command that adds blocks, layers and many objects takes less time and memory. Each new block, layer lock and question about the units had the whole drawing looked at again (#6151).
- **Plugins without a window:** a session started with `--headless-session` answers a plugin at once. It looked ten times a second (#6151).
- **Draw order:** a label under a line of the same command keeps its edge. It lost a few pixels until `REGEN` (#6151).

## External References

- After `XLA` or `XLAYER` reports the reference and layer under the cursor, **Hide layer** turns off just that reference layer. **Unload reference** asks for confirmation before unloading the named reference. Enter keeps the drawing as it was. Undo restores either change.

- `FOLLOWLINE` draws a line that follows a line of an external reference, a block or the drawing at a fixed distance, such as a finish 15 mm from a wall. It goes along when the reference is reloaded or moved, also after a save, and stays an ordinary line for other programs. Properties shows its source and whether it was found (#3765).
- Two open drawings made from the same template no longer mix up their references: with both open, a dimension on a reference could lose its link when the first drawing was saved, and `FOLLOWLINE` said that there was no line to follow.

## Design Center

- The right-click menu of a drawing you loaded with **Browse** also moves it up or down in the list, and opens it in a tab (#6107).

## Options

- Each card of the Options window has its own **Restore Defaults**, for its own settings only. Panels, toolbars, shortcuts and the other cards stay as they are (#6125).
- **Settings file** on the General page: **Export…** saves your settings to a file and **Import…** loads them, with your ribbon panels, shortcuts and theme. What belongs to one computer is left out: recent files, folders, allowed servers, plugins and window places (#6126).

## Start page

- The right-click menu of a recent document also has **Clear unpinned documents**, and a line sets the pinned documents apart from the others (#6121).
- **From Template** also lists the drawings (`.dwg`, `.dxf`) of the template folder, not only templates (`.dwt`). With drawings alone in the folder it did the same as **New Drawing** (#6135).

## Layer Manager

- Drag the header of a column with the mouse to move the column. A line shows where it lands. **Move Left** and **Move Right** in the right-click menu work as before (#6055).

## Civil palettes

- **Create Parcels** and **Create Gradings** are palettes like **Create Points** now: docked at the right edge, with the commands by name in groups that fold open. They were wide toolbars of icons over the drawing, named Parcel Creation Tools and Grading Creation Tools. The layout parameters and the criteria's values are in the same palette, each under a bar of its own. A wide place kept from before is dropped once.

## Grading

- Saving a drawing writes an infill as the drawing's own infill record once all gradings of its group are records too, and opening it makes it an infill of these tools again, with its style and layer. An infill that cannot be written so stays the block it was (#6134).
- **Pick from Drawing** in the lists of grading styles also reads the styles of an infill, and of the gradings and infills that a drawing brings with it. A list of fill styles takes the cut style of the grading you pick, as the list of cut styles does (#6137).
- An infill also fills an area that an arc bounds, with the arc in chords of the group's tessellation spacing, and it is saved as the drawing's own infill record. An area that a drawing's own grading or infill covers already is not filled a second time (#6149).

## Plugins

- A picture in a plugin's window or panel can take clicks and drags, when the plugin asks for them (plugin API v114, #6208).
- A plugin can give the texts on layers it names a **halo**, so that plot numbers and street names read over an aerial photo, on screen and on paper. Nothing of it is saved in the drawing (plugin API v113, #6179, #6199).
- Plugin API 109: `DialogControl::Scroll`, a column of controls that scrolls past a height of its own, in a panel, a dialog or a popup. A search field above it stays in place (#6132).

## Polar tracking

- Polar angles can be measured from the segment you just drew instead of the X axis of the UCS: **Relative to last segment** on the **Polar Tracking** page of `DSETTINGS`, or `POLARMODE` 1. It works in `LINE`, `PLINE`, `3DPOLY` and `MLINE` (#6150).

## Find and Replace

- The window has a new layout, in the look of **Options**: where to look and all options by name in a column on the left, the texts and the results beside it. Nothing moves when an option is pressed, and a larger window gives its room to the results (#6165).
- **Find** always lists every match and steps down the list. **Selected objects** picks the objects itself. The list of earlier texts is as wide as its field (#6165).

## Fixes

- **Gradings of a Civil drawing:** a grading that was not changed is saved exactly as it was read, and a changed one keeps its handles, its place in the drawing order and its criteria copy. Each save wrote it anew at the end of the drawing, so labels and references to it were lost (#6213).
- **Text in many fonts:** a drawing with thousands of different letters, such as a Korean, Chinese or Japanese one in several TrueType fonts, shows all of them. After about 2500, each new letter was left out and only its room in the line was kept (#3385).
- `OFFSET` works on an object that stands upright or lies tilted, such as a rectangle on the front face of a cube. A polyline gave nothing there, and a line moved out of the face instead of along it. Lines now move in the plane of the current UCS (#6204).
- **Colour of part of a text:** with the editor's own toolbar on show (`MTEXTTOOLBAR` 1), both colour lists opened at once and closed at the click, so no colour was taken and *Select Color…* did nothing. Each list opens by itself now (#6192).
- **Keynote legend:** right-click the selected legend and choose **Update Legend** to bring it up to date with the tags of its sheet.
- **Viewport height:** a height typed in Properties keeps the scale of the viewport, as a typed width did. A sheet at 1:500 became another scale without a word (#6189).
- **Recovery copy:** pictures and references beside the drawing are found when its autosave copy is opened (#6190). A picture that a relative path no longer reaches is looked for in its subfolder beside the drawing (#6191).
- **Mesh parts** (vertices and faces of a polyface mesh) keep the data of other programs when a DWG is saved in another version, and their copies keep it too (hakanaktt/acadrust#1987).
- **Annotative objects:** rebuilding their scales leaves no data behind of the records it removes (hakanaktt/acadrust#1989).
- **HATCHEDIT:** **Separate** in the panel and on the ribbon now divides the hatch when you confirm. The first region keeps the hatch it was, holes stay with their region, and one undo brings the single hatch back. Annotative hatches keep their scales, each with its own boundary (#6186).
- **OFFSET:** a closed polyline of straight lines keeps sharp corners on the inside too where a step is shorter than the distance. A piece of an arc could be left there (#6186).
- **Linux, Wayland with an NVIDIA card:** the window no longer waits for the display's vsync when Vulkan was chosen automatically, because it could stay frozen after the screen had been off. `ICED_PRESENT_MODE=vsync` brings the old behaviour back (#6185).
- **Windows:** the program closes again after a text was edited with **Spell Check** on. Its window stayed on the screen (#6182).
- **Dialogs:** what you type while a dialog's window is still opening no longer ends in the command line or acts on the drawing. Esc closes the dialog (#6184).
- **Palettes:** when the icons at the edge of the window do not all fit, the strip grows by the width of its scroll bar. The bar covered the icons (#6147).
- **Palettes:** Quick Profile, Surface Explorer, Create Parcels, Create Gradings and the grading editors are open again after a restart when they were open before (#6152).
- **Palettes:** in a drawing without the point clouds they need, Align, Adjust, Compare and Weed are greyed in the menu, and a tooltip says what is missing. A click on them seemed to do nothing (#6153).
- **DXF made by other programs:** the viewports of a layout that was never opened stay on. Saved as a DWG, they were plotted as empty frames (hakanaktt/acadrust#1985).
- **Annotative text in a DWG 2007 or older:** has its right height again. A text at 1:20 was drawn 20 times too small (hakanaktt/acadrust#1981).
- **Balloons (multileaders with a block):** the number is read along its leader however the balloon is turned or mirrored, with the slant and width of its text style, and it follows `MIRRTEXT`. An exploded balloon keeps the tag of its number (#6171).
- **Drawing tabs:** with more drawings open than fit in the bar, the bar scrolls to the drawing you open or switch to. In a scrolled bar the list of a tab's layouts opens under that tab, and a drawing dragged back from its own window lands where you drop it (#6154).
- **Find and Replace:** with wildcards, a `*` at the end of the search takes the rest of the word: `door*` finds all of "doors". `*25` finds what ends in 25 and `25*` what starts with it. A replacement leaves the formatting codes of multiline text alone; it could remove a colour (#6164).
- **Text Editor:** the **Color** list shows the colour of the selected characters. It went on showing the colour of the whole text after a part had been given its own (#6163).
- **Closing the program:** the list of unsaved drawings has **Select All** and **Deselect All** buttons in place of the tick on its heading, when there are two or more (#6166).
- **Gradings:** a surface made from the grading records of a drawing cuts the arcs at its corners by the tessellation angle of the group (#6162).
- **Properties on the ribbon:** the color, linetype and lineweight lists show **\*VARIES\*** when the selected objects differ, as the layer list and the Properties palette do. They kept showing the value of what was selected before (#6167).
- **Properties on the ribbon:** a click on the panel's title opens **Transparency**, **Plot style** and **List** (#6168). A long linetype or style name is cut in the middle, on one line, and its tooltip has all of it (#6169).
- **Properties palette:** when the Layer, Linetype or Lineweight list opens, the field goes on naming the current value and the list starts at it. The field turned empty or showed **\*VARIES\***. The three also show the arrow of a list on the selected row, as the other rows do (#6172).
- **Dimensions:** a label with a space in it stays on one line. It went over two lines when it was wider than 10 drawing units, such as `8'-1 3/8"` at an architectural scale (#6175). Dimensions already saved that way are right once they are edited or drawn again.
- **Hatch:** selecting one hatch shows the **Hatch** tab with its values. The first change there starts editing it, as `HATCHEDIT` or a double-click does (#6173).
- **Hatch grip:** the options of the grip in the middle follow the cursor. **Origin Point** puts the origin of the pattern where you click, **Hatch Angle** and **Hatch Scale** show the result while you move, or take a typed value (#6176).
- **PEDIT:** a closed polyline offers **Open** and an open one **Close**, not both (#6174).
- **Lists of the ribbon:** a button that no choice was made in yet shows the command it runs. The measuring tools showed **Quick** and started **Distance** (#6138).
- **Palettes:** the menu of the **+** button stays open when you add a palette, as it does when you hide one, so several can be picked in a row. A click beside it closes it (#6148).
- **Dimensions:** the arrows stay between the extension lines whenever the text and the arrows fit there. The width of the text was estimated from its number of characters, so with a narrow font they turned outside too early (#4367).
- **Dimensions and multileaders:** an arrowhead made from a block of your own shows the colors of its parts, such as a magenta stroke in a tick. The whole arrowhead took the color of the dimension line. `EXPLODE` and saved files keep the colors too, and they plot with their own pens (#4367).
- **Annotative blocks:** the text in a tag changes its size with the frame around it when the annotation scale changes. A scale added to a block gives it, and its text, the size for that scale; the block kept the size it had (#4367).
- **Balloons (multileaders with a block):** drawn where the drawing stores them, and the leader ends where it meets the block, also for a triangle or a turned box. `MLEADERCOLLECT` puts the balloons where you pick, and a balloon that loses its leader stays (#6146).
- **Dimensions:** the text in a saved dimension's block is aligned to the middle of its line, as other programs write it. It sat a trace lower, 0.006 mm on paper for a 2.5 mm text (#6070).
- **Dimensions:** the block of a saved angular or arc length dimension holds a true arc that ends at its arrows, not a row of short lines. Every saved dimension also has its definition points on the Defpoints layer (#6133).
- **ROTATE, 3DROTATE:** a typed angle turns counterclockwise, and a negative one clockwise, wherever the cursor is. With the cursor below the base point it turned the other way (#6120).
- **Selection:** a line, circle or fill selected together with a solid keeps its halo also where it lies inside the solid's outline. The solid's halo hid it (#6130).
- **Closing the program:** the list of unsaved drawings has a **Discard & Quit** button that drops all changes at once, without unticking each drawing first (#6131).
- **Hatch:** in a drawing in national grid coordinates that is turned, an associative hatch keeps to its area when a dimension is placed on its outline or an object along it changes. Hatch the area again if it was made before this fix (#6123).
- **Circle grips:** at a quadrant grip Dynamic Input also shows how much the radius changes, and that box comes first: `+3` makes the radius 3 larger, `-3` smaller, and `3` goes the way the cursor does. **Tab** goes on to the radius itself. After `D` both are of the diameter. DYNDIGRIP without 2 shows the radius alone, as before (#6129).
- **Grip dimensions:** a length change typed without a sign goes the way the cursor changes the length, so a line gets shorter without a minus. A `+` or `-` in front decides it whatever the cursor does (#6128).
- **Grip dimensions:** a length typed at the end of a line or a polyline vertex goes in the direction of the cursor, like at every other point. Close to the segment the segment keeps its own direction (#6128).
- **Dynamic blocks:** a Point parameter's **Position X** and **Y** are the point's coordinates in the block, in Properties and at its grip. They were the distance from where the block's definition has the point, so a typed value put it elsewhere (#5309).
- **Dynamic blocks:** moving a Point that carries a Flip line keeps the flipped attributes and objects in their place beside it. They moved to the wrong side (#5309).
- **Dynamic blocks:** a reference edited for the first time keeps the draw order of its block at once. A line over a wipeout disappeared until `REGEN` (#5309).
- **Grip dimensions:** the change of an angle shows at its arc, not beside the crosshairs where the change of the length is (#6127).
- **Object snap:** a click in open space beside an object goes where the cursor is. Only an object within 10 pixels of the cursor offers a point further away than the aperture (#6124).
- **Grips:** Space goes on to the next mode (Stretch, Move, Rotate, Scale, Mirror) also when it is set to `FINALIZE` in the keyboard shortcuts. It placed the grip. The letters `MO`, `RO`, `SC`, `MI`, `C` and `B` now work on the grips of circles and rectangles too (#5060).
- **Grips:** the dashed guide of a clicked grip starts at the grip's own anchor at once, not where the last one began (#6111).
- **Grips:** the place a grip was taken from is a point to snap to, once the cursor has left it. A click there ends the edit and changes nothing (#6139).
- **Weed Point Cloud:** a file with another name than the one chosen in the file window is written over only after you tick it. A `site.bak` chosen there wrote over a `site.bak.las` without a question (#6116).
- **Surface contours:** no contour runs along the edge of a flat area when that edge lies exactly east-west (#6119).
- **Customize User Interface:** its window stops at a size where every page still shows its fields and buttons (#6112), and the table of the keyboard shortcuts takes the width of the window (#6113).
- **Menus:** the pointer stays on the menu over a greyed row or a separator. It disappeared there, and the drawing's crosshair moved behind the menu (#6110).
- **REFEDIT:** editing a large external reference starts sooner, and `REFCLOSE` takes seconds instead of minutes. Saving keeps the names of its dimension styles, and lines of `FOLLOWLINE` stay with their source (#6197).
- **Parts lists:** the same part in several blocks, such as `NUT`, `NUT_1` and `NUT_2`, is one item of `PARTSLIST` with one number for its balloons (#6196).
- **Quad menu:** Tab goes round all tabs, **Recent** too (#6143).
- **DXF R12:** a multileader keeps its balloon with the number, and an arrowhead that is a block (hakanaktt/acadrust#1966).
- **Multileaders:** a mirrored balloon stands at the end of its leader, and its number is in the middle of the circle and can be read (#6096).
- **Plugins:** a click in a plugin's own command no longer waits half a second when the plugin asked the program for something just before (#6140).
- **VBA project:** a drawing that holds a VBA project keeps it when it is saved as a DWG of 2004 or later (hakanaktt/acadrust#1974).
- **LISP:** `nentselp` with a point finds polylines and ellipses too, also in a turned or moved UCS. `entget` lists the groups of an `LWPOLYLINE` in the usual order, with the thickness (39) always there (#6209).
- **LISP:** `vla-GetInterfaceObject` gives `AutoCAD.AcCmColor` objects, and entities have `TrueColor`, with the name of a color book. `vla-put-Color` works on an entity with a true color: it had no effect there (#6207).
- **LISP:** when an interactive routine ends, its changes are in the drawing at once. The program could stop at "LSPFLUSH is running …", or refuse the changes with `SCRIPTCOMMANDS` 0 (#6201).
- **LISP:** `princ` shows its text at once while a routine asks for input. `entmake` and `entmod` skip `nil` in their list, `entsel` sets `ERRNO` to 52 on Enter, `UNDOCTL` tells of an open undo group, and `ssget` finds flat splines drawn here by their planar flag (#6201).
- **Shaded and hidden-line views:** a 3D face hides what is behind it as a solid does: the edges of solids, pictures, texts and point clouds, on the screen and in a plot. A see-through face shows what is behind it, and a see-through solid tints the face behind it (#6210).
- **Pictures:** a picture keeps every cut, on the screen and in a plot: a clip of its own, the clip of the block it is in, and the viewport. Seen at an angle, a block that lies at a height cuts its picture in the right place (#6211).
- **Plots in Hidden:** lines, dimensions, texts, pattern hatches, masks and pictures end where a solid or a 3D face hides them, as on the screen, in every format. A 3D face plots empty, solid and gradient hatches are left out, and the edges of a solid with a material keep the solid's colour (#6215).
- `XCLIP` cuts blocks that **stand upright** or on a slope, such as a facade: put the `UCS` on the block and draw the boundary there. Nothing was left of such a block before. With a turned `UCS` on the plan, a rectangle now follows its axes (#6215).
- `IMAGEFRAME`, `WIPEOUTFRAME` and `FRAME` reach pictures and masks inside blocks at once, without a `REGEN` (#6215).
- An **SVG** has only the letters that show of a text cut by `XCLIP` (#6215).
