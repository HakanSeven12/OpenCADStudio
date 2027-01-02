# Ribbon Reference

Every ribbon tab and panel, in the order they appear, with the commands on it. Click a command for its page. A button with an arrow opens a list of related tools; the last one used becomes the button.

Tabs that appear only in context: **Block Editor** (while editing a block), **Text Editor** (while editing text), **Table Cell** (while table cells are selected), **Image** (while only images are selected) and **Hatch** (while making or editing a hatch). Plugins can add tabs of their own, and `CUI` adds a **My Tools** tab with your own panels.

Which tabs show depends on the [workspace](Workspaces-and-Toolbars): All Tools, the one OCS starts in, has every tab; of the others, Solid, Surface and Mesh are in 3D Modeling, Modify and Analyze are in Civil. Right-click the ribbon and pick **Show Tabs** to add one to the workspace you are in.

## Home

The Home tab of All Tools and Drafting & Annotation. The 3D and Civil workspaces have a Home tab of their own, below.

![Home tab](images/screens/ribbon-draw.png)

| Panel | Commands |
|---|---|
| Draw | [`LINE`](LINE-Command) · [`PLINE`](PLINE-Command) · [`CIRCLE`](CIRCLE-Command) list · [`ARC`](ARC-Command) list · [`RECTANG`](RECTANG-Command) / [`POLYGON`](POLYGON-Command) list · [`ELLIPSE`](ELLIPSE-Command) list · [`HATCH`](HATCH-Command) list; the slide-out adds points, splines, construction lines, rays, regions, wipeouts, revision clouds, donuts and more |
| Modify | [`MOVE`](MOVE-Command) · [`COPY`](COPY-Command) · [`STRETCH`](STRETCH-Command) · [`ROTATE`](ROTATE-Command) · [`MIRROR`](MIRROR-Command) · [`SCALE`](SCALE-Command) · [`TRIM`](TRIM-Command) / [`EXTEND`](EXTEND-Command) · [`FILLET`](FILLET-Command) / [`CHAMFER`](CHAMFER-Command) · [`ARRAY`](ARRAY-Command) list · [`ERASE`](ERASE-Command) · [`EXPLODE`](EXPLODE-Command) · [`OFFSET`](OFFSET-Command); the slide-out adds [`CHSPACE`](CHSPACE-Command), break, join, lengthen, align, [`OVERKILL`](OVERKILL-Command), draw order and the polyline, spline, hatch and array editors |
| Annotation | [`MTEXT`](MTEXT-Command) / [`TEXT`](TEXT-Command) · [`DIM`](DIM-Command) · list of dimensions ([`DIMLINEAR`](DIMLINEAR-Command), [`DIMALIGNED`](DIMALIGNED-Command), [`DIMANGULAR`](DIMANGULAR-Command), [`DIMARC`](DIMARC-Command), [`DIMRADIUS`](DIMRADIUS-Command), [`DIMDIAMETER`](DIMDIAMETER-Command), [`DIMJOGGED`](DIMJOGGED-Command), [`DIMORDINATE`](DIMORDINATE-Command), [`QDIM`](QDIM-Command), [`DIMCONTINUE`](DIMCONTINUE-Command), [`DIMBASELINE`](DIMBASELINE-Command)) · list of leaders ([`MLEADER`](MLEADER-Command), [`AIMLEADEREDITADD`](AIMLEADEREDITADD-Command), [`AIMLEADEREDITREMOVE`](AIMLEADEREDITREMOVE-Command), [`MLEADERALIGN`](MLEADERALIGN-Command), [`MLEADERCOLLECT`](MLEADERCOLLECT-Command), [`LEADER`](LEADER-Command)) · [`TABLE`](TABLE-Command) · slide-out: text, dimension, multileader and table style lists, each with its style window ([`STYLE`](STYLE-Command), [`DIMSTYLE`](DIMSTYLE-Command), [`MLEADERSTYLE`](MLEADERSTYLE-Command), [`TABLESTYLE`](TABLESTYLE-Command)) |
| Layers | [`LAYERS`](LAYERS-Command) · the layer list · [`LAYOFF`](LAYOFF-Command) · [`LAYISO`](LAYISO-Command) · [`LAYFRZ`](LAYFRZ-Command) · [`LAYLCK`](LAYLCK-Command) · [`LAYMCUR`](LAYMCUR-Command) · [`LAYON`](LAYON-Command) · [`LAYUNISO`](LAYUNISO-Command) · [`LAYTHW`](LAYTHW-Command) · [`LAYULK`](LAYULK-Command) · [`LAYMCH`](LAYMCH-Command) · [`LAYCUR`](LAYCUR-Command) · [`COPYTOLAYER`](COPYTOLAYER-Command) · `LAYERP` · [`LAYWALK`](LAYWALK-Command); the slide-out adds [`LAYERSTATE`](LAYERSTATE-Command) · [`LAYMRG`](LAYMRG-Command) · [`LAYDEL`](LAYDEL-Command) |
| Block | [`INSERT`](INSERT-Command) with a gallery of the drawing's blocks · [`BLOCK`](BLOCK-Command) · [`BEDIT`](BEDIT-Command) · [`ATTEDIT`](ATTEDIT-Command) list; the slide-out adds [`WBLOCK`](WBLOCK-Command) · `BLOCKREPLACE` · [`BASE`](BASE-Command) · [`ATTDEF`](ATTDEF-Command) · [`ATTMAN`](ATTMAN-Command) · [`ATTSYNC`](ATTSYNC-Command) · attribute display list ([`ATTDISP`](ATTDISP-System-Variable)) |
| Properties | [`MATCHPROP`](MATCHPROP-Command) · colour, lineweight and linetype for new objects; the slide-out adds the plot style and transparency lists · [`LIST`](LIST-Command) · [`QUICKPROPERTIES`](QUICKPROPERTIES-Command); the arrow in the title bar opens [`PROPERTIES`](PROPERTIES-Command) |
| Groups | [`GROUP`](GROUP-Command) · [`UNGROUP`](UNGROUP-Command) · `GROUPEDIT` · Group Selection on or off ([`PICKSTYLE`](PICKSTYLE-System-Variable)); the slide-out adds Group Bounding Box on or off ([`GROUPDISPLAYMODE`](GROUPDISPLAYMODE-System-Variable)) · [`NAMEDSELOPEN`](NAMEDSELOPEN-Command) |
| Utilities | [`MEASUREGEOM`](MEASUREGEOM-Command) / [`DIST`](DIST-Command) / [`MEASURERADIUS`](MEASURERADIUS-Command) / [`MEASUREANGLE`](MEASUREANGLE-Command) / [`AREA`](AREA-Command) list · [`QSELECT`](QSELECT-Command) · [`SELECTALL`](SELECTALL-Command) · [`QUICKCALC`](QUICKCALC-Command); the slide-out adds [`ID`](ID-Command) · [`PTYPE`](PTYPE-Command) |
| Clipboard | [`PASTECLIP`](PASTECLIP-Command) / [`PASTEBLOCK`](PASTEBLOCK-Command) / `PASTEASHYPERLINK` / [`PASTEORIG`](PASTEORIG-Command) / [`PASTESPEC`](PASTESPEC-Command) list · [`CUTCLIP`](CUTCLIP-Command) / [`CUTBASE`](CUTBASE-Command) list · [`COPYCLIP`](COPYCLIP-Command) / [`COPYBASE`](COPYBASE-Command) list |

## Home in 3D Modeling

| Panel | Commands |
|---|---|
| Modeling | [`BOX`](BOX-Command) list (every basic solid) · [`EXTRUDE`](EXTRUDE-Command) / [`LOFT`](LOFT-Command) / [`REVOLVE`](REVOLVE-Command) / [`SWEEP`](SWEEP-Command) list · [`POLYSOLID`](POLYSOLID-Command) · [`PRESSPULL`](PRESSPULL-Command) |
| Mesh | [`MESHSMOOTH`](MESHSMOOTH-Command) · [`MESHSMOOTHMORE`](MESHSMOOTHMORE-Command) · [`MESHSMOOTHLESS`](MESHSMOOTHLESS-Command) · [`MESHREFINE`](MESHREFINE-Command); the arrow in the title bar opens [`MESHOPTIONS`](MESHOPTIONS-Command) |
| Solid Editing | [`UNION`](UNION-Command) · [`SUBTRACT`](SUBTRACT-Command) · [`INTERSECT`](INTERSECT-Command) · [`SLICE`](SLICE-Command) · [`THICKEN`](THICKEN-Command) · [`INTERFERE`](INTERFERE-Command) · lists for edges, faces and bodies ([`SOLIDEDIT`](SOLIDEDIT-Command)); the slide-out adds [`CONVTOSOLID`](CONVTOSOLID-Command) · [`CONVTOSURFACE`](CONVTOSURFACE-Command) · [`FILLETEDGE`](FILLETEDGE-Command) · [`CHAMFEREDGE`](CHAMFEREDGE-Command) |
| Draw | [`PLINE`](PLINE-Command) · [`SPLINE`](SPLINE-Command) · [`POLYGON`](POLYGON-Command) · [`3DPOLY`](3DPOLY-Command) · [`LINE`](LINE-Command) · [`RECTANG`](RECTANG-Command) · [`ARC`](ARC-Command) list · [`CIRCLE`](CIRCLE-Command) list · [`ELLIPSE`](ELLIPSE-Command) list; the slide-out has [`HATCH`](HATCH-Command) and the other tools of Draw on Home |
| Groups, Layers | As on Home |
| Modify | [`3DMIRROR`](3DMIRROR-Command) · [`3DALIGN`](3DALIGN-Command) · [`ERASE`](ERASE-Command) · [`3DMOVE`](3DMOVE-Command) · [`3DROTATE`](3DROTATE-Command) · [`3DARRAY`](3DARRAY-Command) · [`MOVE`](MOVE-Command) · [`ROTATE`](ROTATE-Command) · [`SCALE`](SCALE-Command) · [`COPY`](COPY-Command) · [`STRETCH`](STRETCH-Command) · [`OFFSET`](OFFSET-Command) · [`TRIM`](TRIM-Command) / [`EXTEND`](EXTEND-Command), [`FILLET`](FILLET-Command) / [`CHAMFER`](CHAMFER-Command) / [`BLEND`](BLEND-Command) and [`ARRAY`](ARRAY-Command) lists; the slide-out adds [`EXPLODE`](EXPLODE-Command) · [`MIRROR`](MIRROR-Command) and the rest of the slide-out of Modify on Home |
| Section | As on the Solid tab |
| Coordinates | [`UCS`](UCS-Command) list (World, Origin, 3 Points, View, Object, Face, X, Y, Z) · the list of saved coordinate systems |
| View | The visual styles list · the list of saved views · Viewports list ([`VPORTS`](VPORTS-Command)) · [`VIEWBASE`](VIEWBASE-Command) |
| Selection | Vertices, Edges and Faces: which parts of objects a **Ctrl**+click picks, on or off ([`SELECTIONMODES`](SELECTIONMODES-System-Variable)) · [`ISOLATEOBJECTS`](ISOLATEOBJECTS-Command) · [`HIDEOBJECTS`](HIDEOBJECTS-Command) · [`UNISOLATEOBJECTS`](UNISOLATEOBJECTS-Command); the slide-out adds Closed areas |

## Home in 3D Basics

| Panel | Commands |
|---|---|
| Create | [`BOX`](BOX-Command) list (every basic solid) · [`EXTRUDE`](EXTRUDE-Command) · [`REVOLVE`](REVOLVE-Command) · [`LOFT`](LOFT-Command) · [`SWEEP`](SWEEP-Command); the slide-out adds surfaces ([`SURFNETWORK`](SURFNETWORK-Command) and others) and meshes ([`MESH`](MESH-Command) and others) |
| Edit | [`PRESSPULL`](PRESSPULL-Command) · [`UNION`](UNION-Command) · [`SUBTRACT`](SUBTRACT-Command) · [`INTERSECT`](INTERSECT-Command); the slide-out adds more tools for solids, and tools for surfaces and meshes |
| Draw | A list of lines and curves · a list of closed shapes; the slide-out has every [`ARC`](ARC-Command) and [`CIRCLE`](CIRCLE-Command) |
| Modify | [`MOVE`](MOVE-Command) / [`ROTATE`](ROTATE-Command) / [`SCALE`](SCALE-Command) list · [`OFFSET`](OFFSET-Command) · [`COPY`](COPY-Command) · [`ERASE`](ERASE-Command) · [`3DMIRROR`](3DMIRROR-Command) / [`3DALIGN`](3DALIGN-Command) / [`3DARRAY`](3DARRAY-Command) list; the slide-out adds trim, extend, fillet, chamfer, array, mirror, align, stretch, break, join and blend |
| Selection | Vertices, Edges and Faces: which parts of objects a **Ctrl**+click picks, on or off ([`SELECTIONMODES`](SELECTIONMODES-System-Variable)) · [`ISOLATEOBJECTS`](ISOLATEOBJECTS-Command) · [`HIDEOBJECTS`](HIDEOBJECTS-Command) · [`UNISOLATEOBJECTS`](UNISOLATEOBJECTS-Command); the slide-out adds Closed areas |
| Coordinates | [`UCS`](UCS-Command) World · X, Y, Z list · 3 Points, View, Face, Object list |
| Layers & View | [`LAYERS`](LAYERS-Command) · the lists of layers, visual styles and saved views |
| Section | [`SECTIONPLANE`](SECTIONPLANE-Command); the slide-out adds [`SECTION`](SECTION-Command) · [`SECTIONCULL`](SECTIONCULL-Command) · [`FLATSHOT`](FLATSHOT-Command) · `XEDGES` |

## The Civil workspace

[Civil](Civil) explains the objects and the order of work. Home starts new objects, **Modify** changes them, and **Analyze** checks and measures them. Insert, Annotate and Output have extra panels for this work.

### Home

| Panel | Commands |
|---|---|
| Palettes | [`SURFACEEXPLORER`](SURFACEEXPLORER-Command) · [`PROPERTIES`](PROPERTIES-Command) · [`TOOLPALETTES`](TOOLPALETTES-Command) · [`LAYERS`](LAYERS-Command) |
| Create Ground Data | [`CREATEPOINTS`](CREATEPOINTS-Command) menu · Surfaces list ([`CREATESURFACE`](CREATESURFACE-Command), [`CREATESURFACEGRIDFROMDEM`](CREATESURFACEGRIDFROMDEM-Command), [`SURFACEFROMPOINTCLOUD`](SURFACEFROMPOINTCLOUD-Command), [`CREATEDETACHEDGRADINGSURF`](CREATEDETACHEDGRADINGSURF-Command), [`CORRIDOREXTRACTSURFACES`](CORRIDOREXTRACTSURFACES-Command), [`CREATECROPSURFACE`](CREATECROPSURFACE-Command), [`CREATECOMPOSITESURFACE`](CREATECOMPOSITESURFACE-Command), [`-CREATESURFACE`](CREATESURFACE-Command)) · Traverse list ([`TRAVERSEEDITOR`](TRAVERSEEDITOR-Command), [`TRAVERSEADJUSTMENT`](TRAVERSEADJUSTMENT-Command)) · [`CREATESURVEYFIGURE`](CREATESURVEYFIGURE-Command); the slide-out adds [`CREATEPOINTGROUP`](CREATEPOINTGROUP-Command) · [`CREATEPOINTLABELSTYLE`](CREATEPOINTLABELSTYLE-Command) · [`CREATESITE`](CREATESITE-Command) |
| Create Design | Parcel list ([`CREATEPARCELBYLAYOUT`](CREATEPARCELBYLAYOUT-Command), [`CREATEPARCELFROMOBJECTS`](CREATEPARCELFROMOBJECTS-Command), [`CREATEPARCELROW`](CREATEPARCELROW-Command)) · Feature Line list ([`DRAWFEATURELINE`](DRAWFEATURELINE-Command), [`CREATEFEATURELINES`](CREATEFEATURELINES-Command), [`CREATEFEATURELINEFROMALIGN`](CREATEFEATURELINEFROMALIGN-Command), [`FEATURELINESFROMCORRIDOR`](FEATURELINESFROMCORRIDOR-Command), [`OFFSETFEATURE`](OFFSETFEATURE-Command)) · Grading list (Grading Creation Tools, Create Grading Infill, [`CREATEGRADINGGROUP`](CREATEGRADINGGROUP-Command)) · Alignment list ([`CREATEALIGNMENT`](CREATEALIGNMENT-Command), [`CREATEOFFSETALIGNMENT`](CREATEOFFSETALIGNMENT-Command)) · Profile list ([`CREATEPROFILE`](CREATEPROFILE-Command), [`CREATESURFACEPROFILE`](CREATESURFACEPROFILE-Command), [`CREATEOFFSETPROFILE`](CREATEOFFSETPROFILE-Command)) · [`CREATECORRIDOR`](CREATECORRIDOR-Command) · Intersections list ([`CREATEINTERSECTION`](CREATEINTERSECTION-Command), [`CREATECURBRETURN`](CREATECURBRETURN-Command)) · [`CREATEASSEMBLY`](CREATEASSEMBLY-Command) · Pipe Network list ([`CREATEPIPENETWORK`](CREATEPIPENETWORK-Command), [`CREATEPRESSURENETWORK`](CREATEPRESSURENETWORK-Command)) |
| Profile & Section Views | [`CREATEPROFILEVIEW`](CREATEPROFILEVIEW-Command) · [`CREATESAMPLELINES`](CREATESAMPLELINES-Command) · [`CREATESECTIONVIEWS`](CREATESECTIONVIEWS-Command) |
| Draw, Modify, Layers, Properties, Clipboard | As on Home |

### Modify

| Panel | Commands |
|---|---|
| Surface | [`ADDSURFACEBREAKLINES`](ADDSURFACEBREAKLINES-Command) · [`ADDSURFACEBOUNDARIES`](ADDSURFACEBOUNDARIES-Command) · [`SURFACEADDPOINT`](SURFACEADDPOINT-Command) · [`SURFACEDELETEPOINT`](SURFACEDELETEPOINT-Command) · [`SURFACESWAPEDGE`](SURFACESWAPEDGE-Command) · [`SURFACERAISE`](SURFACERAISE-Command) · [`SURFACEOFFSET`](SURFACEOFFSET-Command) · [`SURFACETIE`](SURFACETIE-Command) · [`SURFACESMOOTH`](SURFACESMOOTH-Command) · [`SURFACESIMPLIFY`](SURFACESIMPLIFY-Command) |
| Design | [`EDITALIGNMENTGEOMETRY`](EDITALIGNMENTGEOMETRY-Command) · [`EDITPROFILEGEOMETRY`](EDITPROFILEGEOMETRY-Command) · [`EDITCORRIDORPROPERTIES`](EDITCORRIDORPROPERTIES-Command) · [`ADDDESIGNSPEEDS`](ADDDESIGNSPEEDS-Command) · [`ADDSTATIONEQUATIONS`](ADDSTATIONEQUATIONS-Command) · [`ADDSUPERELEVATION`](ADDSUPERELEVATION-Command) · [`REBUILDCORRIDOR`](REBUILDCORRIDOR-Command) · [`VIEWEDITCORRIDORSECTION`](VIEWEDITCORRIDORSECTION-Command) |
| Grading | [`EDITFEATURELINE`](EDITFEATURELINE-Command) · [`OFFSETFEATURE`](OFFSETFEATURE-Command) · [`EXTENDGRADE`](EXTENDGRADE-Command) · [`CHANGEELEVATION`](CHANGEELEVATION-Command) |
| Networks | [`ADDPRESSUREPART`](ADDPRESSUREPART-Command) |
| Modify | As on Home |

### Analyze

| Panel | Commands |
|---|---|
| Ground Data | [`QUICKPROFILE`](QUICKPROFILE-Command) · [`WATERDROP`](WATERDROP-Command) · [`SURFACEWATERSHEDS`](SURFACEWATERSHEDS-Command) · [`SURFACECATCHMENT`](SURFACECATCHMENT-Command) · [`SURFACEINTERSECT`](SURFACEINTERSECT-Command) · [`SURFACEDRAPE`](SURFACEDRAPE-Command) · [`SURFACEEXTRACT`](SURFACEEXTRACT-Command) |
| Surface Analysis | [`SURFACEELEVATIONS`](SURFACEELEVATIONS-Command) · [`SURFACEELEVATIONBANDS`](SURFACEELEVATIONBANDS-Command) · [`SURFACESLOPEBANDS`](SURFACESLOPEBANDS-Command) · [`SURFACESLOPEARROWS`](SURFACESLOPEARROWS-Command) · [`SURFACEASPECTS`](SURFACEASPECTS-Command) |
| Design | [`SWEPTPATH`](SWEPTPATH-Command) · [`ALIGNMENTREPORT`](ALIGNMENTREPORT-Command) |
| Volumes | [`CUTFILLMAP`](CUTFILLMAP-Command) · [`STOCKPILEVOLUME`](STOCKPILEVOLUME-Command) · [`SURFACEBOUNDEDVOLUME`](SURFACEBOUNDEDVOLUME-Command) · [`SECTIONVOLUMES`](SECTIONVOLUMES-Command) · [`CREATEMASSHAULLINE`](CREATEMASSHAULLINE-Command) |
| Conformance | [`CONFORMSURFACE`](CONFORMSURFACE-Command) · [`POINTCLOUDCOMPARE`](POINTCLOUDCOMPARE-Command) · [`CONFORMSTRING`](CONFORMSTRING-Command) · [`CONFORMDRAINAGE`](CONFORMDRAINAGE-Command) · [`CONFORMPOINT`](CONFORMPOINT-Command) |
| Inquiry | Measure list · [`LIST`](LIST-Command) · [`ID`](ID-Command) · [`QUICKCALC`](QUICKCALC-Command) |

### Insert, Annotate and Output

The panels these tabs have beside their usual ones:

| Tab | Panel | Commands |
|---|---|---|
| Insert | Ground Data | [`IMPORTPOINTS`](IMPORTPOINTS-Command) · [`LANDXMLIMPORT`](LANDXMLIMPORT-Command) · [`SURVEYSYMBOLS`](SURVEYSYMBOLS-Command) · [`POINTCLOUDCLASSIFY`](POINTCLOUDCLASSIFY-Command) |
| Annotate | Labels & Tables | Labels list ([`ADDALIGNMENTLABELGROUP`](ADDALIGNMENTLABELGROUP-Command), [`ADDPROFILELABELGROUP`](ADDPROFILELABELGROUP-Command), [`ADDSECTIONBAND`](ADDSECTIONBAND-Command), [`ADDSEGMENTLABEL`](ADDSEGMENTLABEL-Command), [`ADDPARCELSEGMENTLABEL`](ADDPARCELSEGMENTLABEL-Command), [`SURVEYLABEL`](SURVEYLABEL-Command), [`ADDNETWORKPARTPLANLABEL`](ADDNETWORKPARTPLANLABEL-Command), [`ADDSPANNINGPIPEPLANLABEL`](ADDSPANNINGPIPEPLANLABEL-Command), [`ADDNETWORKPARTPROFLABEL`](ADDNETWORKPARTPROFLABEL-Command)) · Tables list ([`ADDPOINTTABLE`](ADDPOINTTABLE-Command), [`ADDPARCELTABLE`](ADDPARCELTABLE-Command)) · [`TOPOGRID`](TOPOGRID-Command) |
| Output | Plan Production | [`PLANSHEETS`](PLANSHEETS-Command) · [`SECTIONSHEETS`](SECTIONSHEETS-Command) |
| Output | Machine Control | [`MCEXPORT`](MCEXPORT-Command) |

## Architecture

In All Tools. The panel **Building** has one large button for each kind of building part, with its variants in the list under it. The sizes come first, then the points; what you type is offered the next time.

| Button | List |
| --- | --- |
| Wall | Wall `WALLADD`, Curtain Wall `CURTAINWALLADD`, Curtain Wall Unit `CWUNITADD` |
| Door | Door `DOORADD`, Door/Window Assembly `DOORWINASSEMBLYADD`, Opening `OPENINGADD` |
| Window | Window `WINDOWADD`, Corner Window `CORNERWINDOWADD` |
| Roof Slab | Roof Slab `ROOFSLABADD`, Roof `ROOFADD`, Slab `SLABADD` |
| Stair | Stair `STAIRADD`, Stair Tower `STAIRTOWERGENERATE`, Railing `RAILINGADD` |
| Space (Room) | Space `SPACEADD`, Generate Space `SPACEAUTOGENERATE`, Zone `ZONEADD` |
| Column Grid | Column Grid `COLUMNGRIDADD`, Enhanced Custom Grid `CUSTOMGRIDADD`, Custom Grid Convert `CUSTOMGRIDCONVERT`, Structural Column `COLUMNADD`, Custom Column `CUSTOMCOLUMNADD`, Beam `BEAMADD`, Brace `BRACEADD` |
| Ceiling Grid | `CEILINGGRIDADD` |
| Box | The mass elements of `MASSELEMENTADD`, and Drape `DRAPEADD`, a mesh over contours |

The panel **Section & Elevation** draws the lines sections and elevations are taken from, and their pictures.

| Button | What it does |
| --- | --- |
| Section Line | `BLDGSECTIONLINEADD` draws the line, with jogs if you pick more than two points; it looks to its left. `BLDGSECTIONLINEGENERATE` takes the section of the objects you select |
| Elevation Line | `BLDGELEVATIONLINEADD` and `BLDGELEVATIONLINEGENERATE`, the same for an elevation |
| Horizontal Section | `HORIZONTALSECTION` looks down from a level on the rectangle you pick |
| Quick Slice | `QUICKSLICE` draws the outline of what an upright plane through two points cuts, as polylines |
| Hidden Line Projection | `CREATEHLR` draws the current view of the objects as a block of lines, without the hidden ones |
| Batch Refresh | `2DSECTIONRESULTREFRESH` takes the sections and elevations again after the model or the line changed |

## MEP

In All Tools. Ducts, pipes, cable trays and the devices of building services. The sizes come first, then the points; what you type is offered the next time. A device, a panel and a piece of equipment take their shape from a block: select a reference of it in the drawing.

| Panel | Buttons |
| --- | --- |
| HVAC | Duct `DUCTADD` with Round Duct `DUCTROUNDADD` in its list, Flex Duct `DUCTFLEXADD` |
| Piping | Pipe `PIPEADD` with Flex Pipe `PIPEFLEXADD` in its list, Plumbing Line `PLUMBINGLINEADD` |
| Electrical | Cable Tray `CABLETRAYADD`, Conduit `CONDUITADD`, Wire `WIREADD`, Device `DEVICEADD`, Panel `PANELADD` |
| Equipment | Equipment `MVPARTADD`, Label `LABELCURVEADD` for the ducts, pipes and other runs you select |

## Mechanical

In All Tools. The parts of an assembly with their balloons and list, and the symbols and views of a part drawing.

| Panel | Buttons |
| --- | --- |
| Parts | Part Reference `AMPARTREF` marks a part and holds its name, description, material, standard and quantity; Balloon `AMBALLOON` belongs to a part reference; Parts List `AMPARTLIST` |
| Symbols | Datum `AMDATUMID`, Note `AMNOTE`, Feature Control Frame `AMFCFRAME`, Weld `AMWELDSYMBOL`. `AMWELDSYM` remains the alias of [`WELDSYM`](WELDSYM-Command) |
| Views | Section Line `AMSECTIONLINE`, Detail `AMDETAIL`, Hole Chart `AMHOLECHART`, a table of the circles you select measured from an origin |

## Plant

In All Tools. Piping in 3D, the P&ID and the steel structure of a plant. Supports, inline parts, equipment and P&ID symbols take their shape from a block: select a reference of it in the drawing.

| Panel | Buttons |
| --- | --- |
| Piping | Pipe `PLANTPIPEADD`, Pipe Support `PLANTSUPPORTADD`, Inline Part `PLANTPARTADD`, Equipment `PLANTEQUIPMENTADD` |
| P&ID | P&ID Line `PIDLINEADD`, P&ID Symbol `PIDASSETADD`, Off-page Connector `PIDOFFPAGEADD`, each with a tag |
| Structure | Steel Member `PLANTSTRUCTUREMEMBER` (I section, H section, pipe, round bar or flat bar), Plate `PLANTSTRUCTUREPLATE`, Grating `PLANTSTRUCTUREGRATING`, Railing `PLANTSTRUCTURERAILING`, Ladder `PLANTSTRUCTURELADDER`, Footing `PLANTSTRUCTUREFOOTING` |

## Civil

In All Tools, beside the Modify and Analyze tabs of the Civil workspace. It holds the panels that workspace has on its other tabs: Palettes, Create Ground Data, Create Design and Profile & Section Views from Home, Ground Data from Insert, Labels & Tables from Annotate, and Plan Production and Machine Control from Output.

## Parametric

![Parametric tab](images/screens/ribbon-parametric.png)

| Panel | Commands |
|---|---|
| Geometric | [`AUTOCONSTRAIN`](AUTOCONSTRAIN-Command) · [`GCCOINCIDENT`](GCCOINCIDENT-Command) · [`GCCOLLINEAR`](GCCOLLINEAR-Command) · [`GCCONCENTRIC`](GCCONCENTRIC-Command) · [`GCFIX`](GCFIX-Command) · [`GCPARALLEL`](GCPARALLEL-Command) · [`GCPERPENDICULAR`](GCPERPENDICULAR-Command) · [`GCHORIZONTAL`](GCHORIZONTAL-Command) · [`GCVERTICAL`](GCVERTICAL-Command) · [`GCTANGENT`](GCTANGENT-Command) · [`GCSMOOTH`](GCSMOOTH-Command) · [`GCSYMMETRIC`](GCSYMMETRIC-Command) · [`GCEQUAL`](GCEQUAL-Command) · show, hide and reset the constraint bars; arrow: [`CONSTRAINTSETTINGS`](CONSTRAINTSETTINGS-Command) |
| Dimensional | [`DCLINEAR`](DCLINEAR-Command) list ([`DCHORIZONTAL`](DCHORIZONTAL-Command), [`DCVERTICAL`](DCVERTICAL-Command)) · [`DCALIGNED`](DCALIGNED-Command) · [`DCRADIUS`](DCRADIUS-Command) · [`DCDIAMETER`](DCDIAMETER-Command) · [`DCANGULAR`](DCANGULAR-Command) · [`DCCONVERT`](DCCONVERT-Command) · show and hide dimensional constraints; slide-out: dynamic or annotational form for new constraints ([`CCONSTRAINTFORM`](CCONSTRAINTFORM-System-Variable)) |
| Manage | [`DELCONSTRAINT`](DELCONSTRAINT-Command) · [`PARAMETERS`](PARAMETERS-Command) · [`VISIBILITYSTATESPANELOPEN`](VISIBILITYSTATESPANELOPEN-Command) |

## Solid

![Solid tab](images/screens/ribbon-model.png)

| Panel | Commands |
|---|---|
| Primitive | [`BOX`](BOX-Command) · [`CYLINDER`](CYLINDER-Command) · [`SPHERE`](SPHERE-Command) · [`POLYSOLID`](POLYSOLID-Command) list ([`WEDGE`](WEDGE-Command), [`CONE`](CONE-Command), [`PYRAMID`](PYRAMID-Command), [`TORUS`](TORUS-Command)) |
| Solids | [`EXTRUDE`](EXTRUDE-Command) · [`PRESSPULL`](PRESSPULL-Command) · [`REVOLVE`](REVOLVE-Command) · [`SWEEP`](SWEEP-Command) / [`LOFT`](LOFT-Command) list |
| Boolean | [`UNION`](UNION-Command) · [`SUBTRACT`](SUBTRACT-Command) · [`INTERSECT`](INTERSECT-Command) |
| Solid Editing | [`SLICE`](SLICE-Command) · [`THICKEN`](THICKEN-Command) · `IMPRINT` · [`INTERFERE`](INTERFERE-Command) · `XEDGES` · [`OFFSETEDGE`](OFFSETEDGE-Command) · [`FILLETEDGE`](FILLETEDGE-Command) / [`CHAMFEREDGE`](CHAMFEREDGE-Command) list · lists for faces and bodies ([`SOLIDEDIT`](SOLIDEDIT-Command), [`SHELL`](SHELL-Command)); the slide-out adds Color Edges and Copy Edges · [`CONVTOSOLID`](CONVTOSOLID-Command) · [`CONVTOSURFACE`](CONVTOSURFACE-Command) |
| Section | [`SECTIONPLANE`](SECTIONPLANE-Command) · [`SECTION`](SECTION-Command) · [`SECTIONCULL`](SECTIONCULL-Command) · [`FLATSHOT`](FLATSHOT-Command); the slide-out adds `XEDGES` |
| Selection | As on Home in 3D Modeling |

## Surface

| Panel | Commands |
|---|---|
| Create | [`SURFNETWORK`](SURFNETWORK-Command) · [`LOFT`](LOFT-Command) · [`SWEEP`](SWEEP-Command) · [`PLANESURF`](PLANESURF-Command) · [`EXTRUDE`](EXTRUDE-Command) · [`REVOLVE`](REVOLVE-Command) · [`SURFBLEND`](SURFBLEND-Command) · [`SURFPATCH`](SURFPATCH-Command) · [`SURFOFFSET`](SURFOFFSET-Command) · switches for associative surfaces and NURBS surfaces |
| Edit | [`SURFFILLET`](SURFFILLET-Command) · [`SURFTRIM`](SURFTRIM-Command) · [`SURFUNTRIM`](SURFUNTRIM-Command) · [`SURFEXTEND`](SURFEXTEND-Command) · [`SURFSCULPT`](SURFSCULPT-Command); the slide-out adds Extract Intersections · [`OFFSETEDGE`](OFFSETEDGE-Command) |
| Control Vertices | [`3DEDITBAR`](3DEDITBAR-Command) · [`CONVTONURBS`](CONVTONURBS-Command) · [`CVSHOW`](CVSHOW-Command) · [`CVHIDE`](CVHIDE-Command) · [`CVREBUILD`](CVREBUILD-Command) · [`CVADD`](CVADD-Command) · [`CVREMOVE`](CVREMOVE-Command) |
| Curves | Spline CV, Spline Fit and Spline Freehand list · [`SURFEXTRACTCURVE`](SURFEXTRACTCURVE-Command) · [`3DPOLY`](3DPOLY-Command) · [`PLINE`](PLINE-Command) · [`LINE`](LINE-Command) · [`BLEND`](BLEND-Command) · [`ARC`](ARC-Command) list · [`CIRCLE`](CIRCLE-Command) list; the slide-out adds [`ELLIPSE`](ELLIPSE-Command) list · points list · [`RECTANG`](RECTANG-Command) · [`POLYGON`](POLYGON-Command) · [`EXTEND`](EXTEND-Command) · [`JOIN`](JOIN-Command) · [`BREAK`](BREAK-Command) · Break at Point |
| Project Geometry | Auto Trim switch · [`PROJECTGEOMETRY`](PROJECTGEOMETRY-Command) to the UCS, the view or two points |
| Analysis | [`ANALYSISOPTIONS`](ANALYSISOPTIONS-Command) · [`ANALYSISZEBRA`](ANALYSISZEBRA-Command) · [`ANALYSISCURVATURE`](ANALYSISCURVATURE-Command) · [`ANALYSISDRAFT`](ANALYSISDRAFT-Command) |

## Mesh

| Panel | Commands |
|---|---|
| Primitives | [`MESH`](MESH-Command) list (box, cone, cylinder, pyramid, sphere, wedge, torus) · [`REVSURF`](REVSURF-Command) · [`EDGESURF`](EDGESURF-Command) · [`RULESURF`](RULESURF-Command) · [`TABSURF`](TABSURF-Command); the arrow in the title bar opens [`MESHPRIMITIVEOPTIONS`](MESHPRIMITIVEOPTIONS-Command) |
| Mesh | [`MESHSMOOTH`](MESHSMOOTH-Command) · [`MESHSMOOTHMORE`](MESHSMOOTHMORE-Command) · [`MESHSMOOTHLESS`](MESHSMOOTHLESS-Command) · [`MESHREFINE`](MESHREFINE-Command) · [`MESHCREASE`](MESHCREASE-Command) · [`MESHUNCREASE`](MESHUNCREASE-Command); the arrow in the title bar opens [`MESHOPTIONS`](MESHOPTIONS-Command) |
| Mesh Edit | [`MESHEXTRUDE`](MESHEXTRUDE-Command) · [`MESHSPLIT`](MESHSPLIT-Command) · [`MESHMERGE`](MESHMERGE-Command) · [`MESHCAP`](MESHCAP-Command); the slide-out adds [`MESHCOLLAPSE`](MESHCOLLAPSE-Command) · [`MESHSPIN`](MESHSPIN-Command) |
| Convert Mesh | [`CONVTOSOLID`](CONVTOSOLID-Command) · [`CONVTOSURFACE`](CONVTOSURFACE-Command) · smooth or faceted list ([`SMOOTHMESHCONVERT`](SMOOTHMESHCONVERT-System-Variable)) |
| Section | As on the Solid tab |
| Selection | As on Home in 3D Modeling |

## Insert

![Insert tab](images/screens/ribbon-insert.png)

| Panel | Commands |
|---|---|
| Block | [`BLOCKPALETTE`](BLOCKPALETTE-Command) · [`INSERT`](INSERT-Command) with a gallery of the drawing's blocks · [`ATTEDIT`](ATTEDIT-Command) list · attribute display list ([`ATTDISP`](ATTDISP-System-Variable)) · `BLOCKREPLACE` |
| Block Definition | [`BLOCK`](BLOCK-Command) · [`WBLOCK`](WBLOCK-Command) · [`ATTDEF`](ATTDEF-Command) · [`ATTMAN`](ATTMAN-Command) · [`BEDIT`](BEDIT-Command) |
| Reference | [`ATTACH`](ATTACH-Command) (the list has one entry per file type: XREF, PDF, image, DWF, DGN, point cloud) · [`CLIP`](CLIP-Command) · [`ADJUST`](ADJUST-Command) · underlay layers · frames list ([`FRAME`](FRAME-System-Variable)) · underlay snapping list; slide-out: [`REFEDIT`](REFEDIT-Command), xref fading; arrow: [`EXTERNALREFERENCES`](EXTERNALREFERENCES-Command) |
| Import | import list ([`PDFIMPORT`](PDFIMPORT-Command), [`DOCXIMPORT`](DOCXIMPORT-Command), [`DGNIMPORT`](DGNIMPORT-Command), IFC floor plan, [`IMPORT`](IMPORT-Command)) · [`PDFSHXTEXT`](PDFSHXTEXT-Command) · [`TXT2MTXT`](TXT2MTXT-Command); slide-out: [`LANDXMLIMPORT`](LANDXMLIMPORT-Command) |
| Data | [`FIELD`](FIELD-Command) · [`UPDATEFIELD`](UPDATEFIELD-Command) · [`INSERTOBJ`](INSERTOBJ-Command) · [`HYPERLINK`](HYPERLINK-Command) |
| Linking & Extraction | [`DATALINK`](DATALINK-Command) · [`DATAEXTRACTION`](DATAEXTRACTION-Command) |
| Location | [`GEOGRAPHICLOCATION`](GEOGRAPHICLOCATION-Command) · Online Map list ([`GEOMAP`](GEOMAP-Command)) |
| Content | [`ADCENTER`](ADCENTER-Command) |

## Annotate

![Annotate tab](images/screens/ribbon-annotate.png)

| Panel | Commands |
|---|---|
| Text | [`MTEXT`](MTEXT-Command) / [`TEXT`](TEXT-Command) · [`SPELL`](SPELL-Command) · [`TEXTALIGN`](TEXTALIGN-Command) · [`JUSTIFYTEXT`](JUSTIFYTEXT-Command) · text style list; slide-out: [`SCALETEXT`](SCALETEXT-Command), text layer list; arrow: [`STYLE`](STYLE-Command) |
| Dimensions | [`DIM`](DIM-Command) · dimension style list · [`DIMBREAK`](DIMBREAK-Command) · [`DIMSPACE`](DIMSPACE-Command) · [`DIMJOGLINE`](DIMJOGLINE-Command) · [`DIMINSPECT`](DIMINSPECT-Command) · apply the current style · [`DIMREASSOCIATE`](DIMREASSOCIATE-Command) · the dimension types list · [`QDIM`](QDIM-Command) · [`DIMCONTINUE`](DIMCONTINUE-Command) / [`DIMBASELINE`](DIMBASELINE-Command); slide-out: [`TOLERANCE`](TOLERANCE-Command) · [`DIMEDIT`](DIMEDIT-Command) · [`DIMTEDIT`](DIMTEDIT-Command) · [`DIMOVERRIDE`](DIMOVERRIDE-Command) · [`DIMDISASSOCIATE`](DIMDISASSOCIATE-Command); arrow: [`DIMSTYLE`](DIMSTYLE-Command) |
| Centerlines | [`CENTERMARK`](CENTERMARK-Command) · [`CENTERLINE`](CENTERLINE-Command); slide-out: [`CENTERRESET`](CENTERRESET-Command) · [`CENTERDISASSOCIATE`](CENTERDISASSOCIATE-Command) · [`CENTERREASSOCIATE`](CENTERREASSOCIATE-Command), center layer list |
| Symbols | [`SURFSYM`](SURFSYM-Command) · [`WELDSYM`](WELDSYM-Command) · [`POWERDIM`](POWERDIM-Command) |
| Leaders | [`MLEADER`](MLEADER-Command) · multileader style list · add, remove, align and collect leaders; slide-out: [`MLEADEREDIT`](MLEADEREDIT-Command); arrow: [`MLEADERSTYLE`](MLEADERSTYLE-Command) |
| Tables | [`TABLE`](TABLE-Command) · table style list · [`DATAEXTRACTION`](DATAEXTRACTION-Command) · [`DATALINK`](DATALINK-Command); arrow: [`TABLESTYLE`](TABLESTYLE-Command) |
| Parts | [`PARTSLIST`](PARTSLIST-Command) · [`AUTOBALLOON`](AUTOBALLOON-Command) · [`PARTSLISTEDIT`](PARTSLISTEDIT-Command) |
| View Labels | [`VIEWTITLE`](VIEWTITLE-Command) · [`SCALEBAR`](SCALEBAR-Command) |
| Markup | [`WIPEOUT`](WIPEOUT-Command) · [`REVCLOUD`](REVCLOUD-Command) list · [`REVIEWNOTE`](REVIEWNOTE-Command) · [`KEYNOTE`](KEYNOTE-Command) |
| Annotation Scaling | the current annotation scale · [`SCALELISTEDIT`](SCALELISTEDIT-Command) · [`OBJECTSCALE`](OBJECTSCALE-Command) · [`ANNORESET`](ANNORESET-Command) |

## View

![View tab](images/screens/ribbon-view.png)

| Panel | Commands |
|---|---|
| Viewport Tools | [`UCSICON`](UCSICON-Command) · [`NAVVCUBE`](NAVVCUBE-Command) |
| Named Views | the six straight and four isometric views ([`VIEW`](VIEW-Command)) · list of the saved views |
| Navigate | [`ZOOM`](ZOOM-Command) Extents and a list of its other options · [`PAN`](PAN-Command) · [`3DORBIT`](3DORBIT-Command) |
| Visual Style | [`VISUALSTYLES`](VISUALSTYLES-Command) |
| Projection | `PARALLEL` · [`PERSP`](PERSP-Command) |
| Model Viewports | [`VPORTS`](VPORTS-Command) layouts and named configurations · [`VPJOIN`](VPJOIN-Command) · highlight the active viewport |
| Coordinates | [`UCS`](UCS-Command) and its options · list of the saved coordinate systems |
| Object Snap | one-time object snaps · [`OSNAP`](OSNAP-Command) |
| Palettes | [`TOOLPALETTES`](TOOLPALETTES-Command) · [`PROPERTIES`](PROPERTIES-Command) · [`BLOCKPALETTE`](BLOCKPALETTE-Command) · [`COUNTLIST`](COUNTLIST-Command) · [`SHEETSET`](SHEETSET-Command) · [`COMMANDLINETOGGLE`](COMMANDLINETOGGLE-Command) · [`LAYERS`](LAYERS-Command) · [`QUICKCALC`](QUICKCALC-Command) · [`ADCENTER`](ADCENTER-Command) · [`EXTERNALREFERENCES`](EXTERNALREFERENCES-Command) · [`FILESPALETTE`](FILESPALETTE-Command); slide-out: [`TEXTSCR`](TEXTSCR-Command) · [`GRAPHICATTRIBUTES`](GRAPHICATTRIBUTES-Command) · Assistant · [`GEOMETRYCLEANUPOPEN`](GEOMETRYCLEANUPOPEN-Command) |
| Interface | Switch Windows (the open drawings) · [`FILETAB`](FILETAB-Command) · layout tabs · [`HORIZONTAL`](HORIZONTAL-Command) · [`VERTICAL`](VERTICAL-Command) · [`CASCADE`](CASCADE-Command) |
| Review | [`COMPARE`](COMPARE-Command) |

## Manage

![Manage tab](images/screens/ribbon-manage.png)

| Panel | Commands |
|---|---|
| Customization | [`CUI`](CUI-Command) · [`TOOLPALETTES`](TOOLPALETTES-Command) · [`CUIIMPORT`](CUIIMPORT-Command) · [`CUIEXPORT`](CUIEXPORT-Command) · [`ALIASEDIT`](ALIASEDIT-Command) · [`SHORTCUTS`](SHORTCUTS-Command) · [`CUILOAD`](CUILOAD-Command) |
| Applications | [`PLUGINMANAGER`](PLUGINMANAGER-Command) · [`SCRIPT`](SCRIPT-Command) |
| CAD Standards | [`LAYTRANS`](LAYTRANS-Command) |
| Cleanup | [`GEOMETRYCLEANUPOPEN`](GEOMETRYCLEANUPOPEN-Command) · [`PURGE`](PURGE-Command) · [`FINDNONPURGEABLE`](FINDNONPURGEABLE-Command) · [`AUDIT`](AUDIT-Command) · [`OVERKILL`](OVERKILL-Command) |
| Performance | [`PERF`](PERF-Command) |
| Application | [`OPTIONS`](OPTIONS-Command) · [`ABOUT`](ABOUT-Command) · [`HELP`](HELP-Command) · `CHECKFORUPDATES` |

## Output

| Panel | Commands |
|---|---|
| Plot | [`PLOT`](PLOT-Command) · [`PUBLISH`](PUBLISH-Command) · [`PREVIEW`](PREVIEW-Command) · [`PAGESETUP`](PAGESETUP-Command) · [`PLANSHEETS`](PLANSHEETS-Command) · [`PLOTSTYLEEDITOR`](PLOTSTYLEEDITOR-Command); the slide-out adds [`PRINTALL`](PRINTALL-Command) · `MULTIPLOT` · [`PLOTWINDOW`](PLOTWINDOW-Command) |
| Export | [`EXPORTPDF`](EXPORTPDF-Command) / [`EXPORTDWF`](EXPORTDWF-Command) / [`EXPORTSVG`](EXPORTSVG-Command) list · `PNGOUT` / `JPGOUT` / `BMPOUT` / `TIFOUT` list · [`EXPORTSTEP`](EXPORTSTEP-Command) / [`EXPORTSTL`](EXPORTSTL-Command) / [`FBXEXPORT`](FBXEXPORT-Command) list · [`EXPORT`](EXPORT-Command) · [`ETRANSMIT`](ETRANSMIT-Command) · [`ARCHIVE`](ARCHIVE-Command) |

## Layout

Shown while a sheet layout is active.

| Panel | Commands |
|---|---|
| Layout | [`LAYOUT`](LAYOUT-Command) list (new, or from a template) · [`PAGESETUP`](PAGESETUP-Command) · [`LAYOUTMANAGER`](LAYOUTMANAGER-Command) |
| Layout Viewports | Insert view · [`MVIEW`](MVIEW-Command) list (rectangular, polygonal, object, fit) · [`VPCLIP`](VPCLIP-Command) · lock · maximize; the slide-out adds [`ALIGNSPACE`](ALIGNSPACE-Command) · [`VPSYNC`](VPSYNC-Command) · [`VIEWTEMPLATE`](VIEWTEMPLATE-Command) · [`VPLAYER`](VPLAYER-Command) · [`VPSCALE`](VPSCALE-Command) |
| Space | [`MSPACE`](MSPACE-Command) · [`PSPACE`](PSPACE-Command) · [`CHSPACE`](CHSPACE-Command) |
| Drawing Views | [`VIEWBASE`](VIEWBASE-Command) · [`VIEWPROJ`](VIEWPROJ-Command) · [`VIEWSECTION`](VIEWSECTION-Command) · [`VIEWDETAIL`](VIEWDETAIL-Command) · [`VIEWUPDATE`](VIEWUPDATE-Command) |
| Plot | [`PLOT`](PLOT-Command) · [`PUBLISH`](PUBLISH-Command) · [`PREVIEW`](PREVIEW-Command) · [`PRINTALL`](PRINTALL-Command) · [`EXPORTPDF`](EXPORTPDF-Command) · [`PLANSHEETS`](PLANSHEETS-Command) |

## Block Editor

Shown while a block is open in the Block Editor. [Blocks and Attributes](Blocks-and-Attributes#the-block-editor) explains dynamic blocks.

| Panel | Tools |
|---|---|
| Open and Save | [`BEDIT`](BEDIT-Command) · Save Block list ([`BSAVE`](BSAVE-Command), [`BSAVEAS`](BSAVEAS-Command), [`BSAVEFILE`](BSAVEFILE-Command)) · [`BTESTBLOCK`](BTESTBLOCK-Command) |
| Geometric | [`AUTOCONSTRAIN`](AUTOCONSTRAIN-Command) · the geometric constraints · Show/Hide list · Show All · Hide All; the arrow in the title bar opens [`CONSTRAINTSETTINGS`](CONSTRAINTSETTINGS-Command) |
| Dimensional | Linear list · Aligned · Radius · Diameter · Angular · Convert · [`BTABLE`](BTABLE-Command); the slide-out shows or hides the constraints |
| Manage | [`DELCONSTRAINT`](DELCONSTRAINT-Command) · Construction Geometry list ([`BCONSTRUCTION`](BCONSTRUCTION-Command)) · Constraint Status · [`PARAMETERS`](PARAMETERS-Command) · [`BAUTHORPALETTE`](BAUTHORPALETTE-Command); the slide-out has [`BGRIPSET`](BGRIPSET-Command), [`BCYCLEORDER`](BCYCLEORDER-Command), [`BACTIONSET`](BACTIONSET-Command) and [`BASSOCIATE`](BASSOCIATE-Command), and the arrow in the title bar opens [`BESETTINGS`](BESETTINGS-Command) |
| Action Parameters | Parameter list ([`BPARAMETER`](BPARAMETER-Command)) · Action Tool list ([`BACTIONTOOL`](BACTIONTOOL-Command)) · [`ATTDEF`](ATTDEF-Command); the slide-out shows or hides all action bars |
| Visibility | [`BVSTATE`](BVSTATE-Command) · Visibility Mode · [`BVSHOW`](BVSHOW-Command) · [`BVHIDE`](BVHIDE-Command) · list of the visibility states |
| Close | [`BCLOSE`](BCLOSE-Command) |

## Text Editor

Shown while a multiline text is edited; its tools change the selected text, or what you type next. [`MTEXT`](MTEXT-Command) explains the editor.

| Panel | Tools |
|---|---|
| Style | The text styles · Annotative · text height · Mask |
| Formatting | Match · bold, italic, strikethrough, underline, overline, stack, superscript, subscript · remove formatting · letter case · font, color and layer; the slide-out adds oblique angle, tracking and width factor |
| Paragraph | Justification · bullets and numbering · line spacing · alignment; the slide-out adds Combine Paragraphs, and the arrow in the title bar opens the Paragraph settings |
| Insert | Columns · symbols · field |
| Spell Check | Spell Check · Edit Dictionaries; the arrow in the title bar opens the spelling settings |
| Tools | Find & Replace; the slide-out adds Import Text and All CAPS |
| Options | More · Ruler · undo · redo |
| Close | Close Text Editor |

## Table Cell

Shown while table cells are selected; its tools change those cells. [Leaders and Tables](Leaders-and-Tables) explains them.

| Panel | Tools |
|---|---|
| Rows | Insert Above · Insert Below · Delete Row(s) |
| Columns | Insert Left · Insert Right · Delete Column(s) |
| Merge | Merge Cells list (all, by row, by column) · Unmerge Cells |
| Cell Styles | Match Cell · Alignment list · Cell Borders; the arrow in the title bar shows or hides the floating Table Cell panel |
| Cell Format | Cell Locking list (unlocked, content, format, both) · Data Format list, with **Custom** for its window |
| Insert | Block · Field · Formula list (sum, average, count, cell, equation) · Manage Cell Contents |
| Data | Link Cell · Download from Source |

## Image

Shown while only images are selected; its tools change those images. [References and Underlays](References-and-Underlays#clipping-and-adjusting) explains them.

| Panel | Tools |
|---|---|
| Adjust | Reset · sliders for brightness, contrast and fade |
| Clipping | Create Clipping Boundary · Remove Clipping · Clip to Photo; the slide-out adds Show clipped and Clip inverted |
| Options | Show image · Transparency · [`EXTERNALREFERENCES`](EXTERNALREFERENCES-Command); the slide-out hides the frames, or shows them with or without plotting |

## Hatch

Shown while a hatch is made or edited; its tools change that hatch. [`HATCH`](HATCH-Command) explains the settings.

| Panel | Tools |
|---|---|
| Boundaries | Pick Points · Select · Draw · Remove; the slide-out adds Keep Boundaries |
| Pattern | The patterns, or the gradients |
| Colors | Color and background, or the two colors of a gradient |
| Properties | Type · layer · transparency · angle · scale or spacing; the slide-out adds Double |
| Origin | Origin X and Y |
| Options | Associative · Annotative · Match Properties (a new hatch takes the settings of one you pick) · islands · draw order · gap tolerance; the slide-out adds Separate, and the arrow in the title bar shows or hides the floating Hatch panel |
| Close | OK · Cancel |
