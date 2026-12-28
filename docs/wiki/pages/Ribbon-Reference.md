# Ribbon Reference

Every ribbon tab and panel, in the order they appear, with the commands on it. Click a command for its page. A button with an arrow opens a list of related tools; the last one used becomes the button.

Tabs that appear only in context: **Block Editor** (while editing a block) and **Table Cell** (while table cells are selected). Plugins can add tabs of their own, and `CUI` adds a **My Tools** tab with your own panels.

Which tabs show depends on the [workspace](Workspaces-and-Toolbars): Model, Surface and Mesh are in 3D Modeling, Civil is in Civil. Right-click the ribbon and pick **Show Tabs** to add one to the workspace you are in.

## Home

The Home tab of Drafting & Annotation. The 3D and Civil workspaces have a Home tab of their own, below.

![Home tab](images/screens/ribbon-draw.png)

| Panel | Commands |
|---|---|
| Draw | [`LINE`](LINE-Command) · [`PLINE`](PLINE-Command) · [`CIRCLE`](CIRCLE-Command) list · [`ARC`](ARC-Command) list · [`RECTANG`](RECTANG-Command) / [`POLYGON`](POLYGON-Command) list · [`ELLIPSE`](ELLIPSE-Command) list · [`HATCH`](HATCH-Command) list; the slide-out adds points, splines, construction lines, rays, regions, wipeouts, revision clouds, donuts and more |
| Modify | [`MOVE`](MOVE-Command) · [`COPY`](COPY-Command) · [`STRETCH`](STRETCH-Command) · [`ROTATE`](ROTATE-Command) · [`MIRROR`](MIRROR-Command) · [`SCALE`](SCALE-Command) · [`TRIM`](TRIM-Command) / [`EXTEND`](EXTEND-Command) · [`FILLET`](FILLET-Command) / [`CHAMFER`](CHAMFER-Command) · [`ARRAY`](ARRAY-Command) list · [`ERASE`](ERASE-Command) · [`EXPLODE`](EXPLODE-Command) · [`OFFSET`](OFFSET-Command); the slide-out adds [`CHSPACE`](CHSPACE-Command), break, join, lengthen, align, [`OVERKILL`](OVERKILL-Command), draw order and the polyline, spline, hatch and array editors |
| Annotation | [`MTEXT`](MTEXT-Command) / [`TEXT`](TEXT-Command) · [`DIM`](DIM-Command) · list of dimensions ([`DIMLINEAR`](DIMLINEAR-Command), [`DIMALIGNED`](DIMALIGNED-Command), [`DIMANGULAR`](DIMANGULAR-Command), [`DIMARC`](DIMARC-Command), [`DIMRADIUS`](DIMRADIUS-Command), [`DIMDIAMETER`](DIMDIAMETER-Command), [`DIMJOGGED`](DIMJOGGED-Command), [`DIMORDINATE`](DIMORDINATE-Command), [`QDIM`](QDIM-Command), [`DIMCONTINUE`](DIMCONTINUE-Command), [`DIMBASELINE`](DIMBASELINE-Command)) · list of leaders ([`MLEADER`](MLEADER-Command), [`AIMLEADEREDITADD`](AIMLEADEREDITADD-Command), [`AIMLEADEREDITREMOVE`](AIMLEADEREDITREMOVE-Command), [`MLEADERALIGN`](MLEADERALIGN-Command), [`MLEADERCOLLECT`](MLEADERCOLLECT-Command), [`LEADER`](LEADER-Command)) · [`TABLE`](TABLE-Command) · slide-out: text, dimension, multileader and table style lists, each with its style window ([`STYLE`](STYLE-Command), [`DIMSTYLE`](DIMSTYLE-Command), [`MLEADERSTYLE`](MLEADERSTYLE-Command), [`TABLESTYLE`](TABLESTYLE-Command)) |
| Layers | [`LAYERS`](LAYERS-Command) · the layer list · [`LAYOFF`](LAYOFF-Command) · [`LAYISO`](LAYISO-Command) · [`LAYFRZ`](LAYFRZ-Command) · [`LAYLCK`](LAYLCK-Command) · [`LAYMCUR`](LAYMCUR-Command) · [`LAYON`](LAYON-Command) · [`LAYUNISO`](LAYUNISO-Command) · [`LAYTHW`](LAYTHW-Command) · [`LAYULK`](LAYULK-Command) · [`LAYMCH`](LAYMCH-Command) · [`LAYCUR`](LAYCUR-Command) · [`COPYTOLAYER`](COPYTOLAYER-Command) · `LAYERP` · [`LAYWALK`](LAYWALK-Command); the slide-out adds [`LAYERSTATE`](LAYERSTATE-Command) · [`LAYMRG`](LAYMRG-Command) · [`LAYDEL`](LAYDEL-Command) |
| Block | [`INSERT`](INSERT-Command) with a gallery of the drawing's blocks · [`BLOCK`](BLOCK-Command) · [`BEDIT`](BEDIT-Command) · [`ATTEDIT`](ATTEDIT-Command) list; the slide-out adds [`WBLOCK`](WBLOCK-Command) · `BLOCKREPLACE` · [`BASE`](BASE-Command) · [`ATTDEF`](ATTDEF-Command) · [`ATTMAN`](ATTMAN-Command) · [`ATTSYNC`](ATTSYNC-Command) · attribute display list ([`ATTDISP`](ATTDISP-System-Variable)) |
| Properties | [`MATCHPROP`](MATCHPROP-Command) · colour, lineweight and linetype for new objects; the slide-out adds [`LIST`](LIST-Command) · [`QUICKPROPERTIES`](QUICKPROPERTIES-Command); the arrow in the title bar opens [`PROPERTIES`](PROPERTIES-Command) |
| Groups | [`GROUP`](GROUP-Command) · [`UNGROUP`](UNGROUP-Command) · `GROUPEDIT` · Group Selection on or off ([`PICKSTYLE`](PICKSTYLE-System-Variable)); the slide-out adds Group Bounding Box on or off ([`GROUPDISPLAYMODE`](GROUPDISPLAYMODE-System-Variable)) · [`NAMEDSELOPEN`](NAMEDSELOPEN-Command) |
| Utilities | [`MEASUREGEOM`](MEASUREGEOM-Command) / [`DIST`](DIST-Command) / [`MEASURERADIUS`](MEASURERADIUS-Command) / [`MEASUREANGLE`](MEASUREANGLE-Command) / [`AREA`](AREA-Command) list · [`QSELECT`](QSELECT-Command) · [`SELECTALL`](SELECTALL-Command) · [`QUICKCALC`](QUICKCALC-Command); the slide-out adds [`ID`](ID-Command) · [`PTYPE`](PTYPE-Command) |
| Clipboard | [`PASTECLIP`](PASTECLIP-Command) / [`PASTEBLOCK`](PASTEBLOCK-Command) / `PASTEASHYPERLINK` / [`PASTEORIG`](PASTEORIG-Command) / [`PASTESPEC`](PASTESPEC-Command) list · [`CUTCLIP`](CUTCLIP-Command) / [`CUTBASE`](CUTBASE-Command) list · [`COPYCLIP`](COPYCLIP-Command) / [`COPYBASE`](COPYBASE-Command) list |

## Home in the 3D workspaces

The Home tab of 3D Modeling and 3D Basics.

| Panel | Commands |
|---|---|
| Create | As on the Model tab |
| Solid Editing | [`UNION`](UNION-Command) · [`SUBTRACT`](SUBTRACT-Command) · [`INTERSECT`](INTERSECT-Command) · [`SLICE`](SLICE-Command) · [`THICKEN`](THICKEN-Command) · [`INTERFERE`](INTERFERE-Command) · lists for edges, faces and bodies ([`SOLIDEDIT`](SOLIDEDIT-Command)) |
| Draw, Layers | As on Home |
| Modify | [`3DMOVE`](3DMOVE-Command) · [`3DROTATE`](3DROTATE-Command) · [`3DALIGN`](3DALIGN-Command) · [`3DMIRROR`](3DMIRROR-Command) · [`3DARRAY`](3DARRAY-Command) · the tools and slide-out of Modify on Home |
| Section | As on the Model tab |
| Coordinates | [`UCS`](UCS-Command) list (World, Origin, 3 Points, View, Object, Face, X, Y, Z) |
| Visual Style | The visual styles list |

## Home in the Civil workspace

| Panel | Commands |
|---|---|
| Ground Data | [`CREATEPOINTS`](CREATEPOINTS-Command) menu · Surfaces list · [`SURFACEEXPLORER`](SURFACEEXPLORER-Command) · Traverse list · [`CREATESURVEYFIGURE`](CREATESURVEYFIGURE-Command) |
| Create Design | Alignment, Profile, Corridor, Parcel, Feature Line and Grading lists · [`CREATEINTERSECTION`](CREATEINTERSECTION-Command) |
| Views & Networks | [`CREATEPROFILEVIEW`](CREATEPROFILEVIEW-Command) · [`CREATESAMPLELINES`](CREATESAMPLELINES-Command) · [`CREATESECTIONVIEWS`](CREATESECTIONVIEWS-Command) · [`CREATEPIPENETWORK`](CREATEPIPENETWORK-Command) · [`CREATEPRESSURENETWORK`](CREATEPRESSURENETWORK-Command) |
| Draw, Modify, Layers, Properties, Clipboard | As on Home |

## Parametric

![Parametric tab](images/screens/ribbon-parametric.png)

| Panel | Commands |
|---|---|
| Geometric | [`AUTOCONSTRAIN`](AUTOCONSTRAIN-Command) · [`GCCOINCIDENT`](GCCOINCIDENT-Command) · [`GCCOLLINEAR`](GCCOLLINEAR-Command) · [`GCCONCENTRIC`](GCCONCENTRIC-Command) · [`GCFIX`](GCFIX-Command) · [`GCPARALLEL`](GCPARALLEL-Command) · [`GCPERPENDICULAR`](GCPERPENDICULAR-Command) · [`GCHORIZONTAL`](GCHORIZONTAL-Command) · [`GCVERTICAL`](GCVERTICAL-Command) · [`GCTANGENT`](GCTANGENT-Command) · [`GCSMOOTH`](GCSMOOTH-Command) · [`GCSYMMETRIC`](GCSYMMETRIC-Command) · [`GCEQUAL`](GCEQUAL-Command) · show, hide and reset the constraint bars; arrow: [`CONSTRAINTSETTINGS`](CONSTRAINTSETTINGS-Command) |
| Dimensional | [`DCLINEAR`](DCLINEAR-Command) list ([`DCHORIZONTAL`](DCHORIZONTAL-Command), [`DCVERTICAL`](DCVERTICAL-Command)) · [`DCALIGNED`](DCALIGNED-Command) · [`DCRADIUS`](DCRADIUS-Command) · [`DCDIAMETER`](DCDIAMETER-Command) · [`DCANGULAR`](DCANGULAR-Command) · [`DCCONVERT`](DCCONVERT-Command) · show and hide dimensional constraints; slide-out: dynamic or annotational form for new constraints ([`CCONSTRAINTFORM`](CCONSTRAINTFORM-System-Variable)) |
| Manage | [`DELCONSTRAINT`](DELCONSTRAINT-Command) · [`PARAMETERS`](PARAMETERS-Command) · [`VISIBILITYSTATESPANELOPEN`](VISIBILITYSTATESPANELOPEN-Command) |

## Model

![Model tab](images/screens/ribbon-model.png)

| Panel | Commands |
|---|---|
| Create | [`BOX`](BOX-Command) list ([`CYLINDER`](CYLINDER-Command), [`CONE`](CONE-Command), [`SPHERE`](SPHERE-Command), [`PYRAMID`](PYRAMID-Command), [`WEDGE`](WEDGE-Command), [`TORUS`](TORUS-Command), [`POLYSOLID`](POLYSOLID-Command)) · [`EXTRUDE`](EXTRUDE-Command) · [`REVOLVE`](REVOLVE-Command) · [`LOFT`](LOFT-Command) · [`SWEEP`](SWEEP-Command) · [`PRESSPULL`](PRESSPULL-Command) |
| Boolean | [`UNION`](UNION-Command) · [`SUBTRACT`](SUBTRACT-Command) · [`INTERSECT`](INTERSECT-Command) |
| Edges | [`FILLETEDGE`](FILLETEDGE-Command) · [`CHAMFEREDGE`](CHAMFEREDGE-Command) · [`SHELL`](SHELL-Command) |
| Section | [`SECTIONPLANE`](SECTIONPLANE-Command) · [`SECTION`](SECTION-Command) · [`SECTIONCULL`](SECTIONCULL-Command) · [`FLATSHOT`](FLATSHOT-Command) |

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
| Plot | [`PLOT`](PLOT-Command) · [`PAGESETUP`](PAGESETUP-Command) · [`PUBLISH`](PUBLISH-Command) · [`PLANSHEETS`](PLANSHEETS-Command) |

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

## Layout

Shown while a sheet layout is active.

| Panel | Commands |
|---|---|
| Viewport | [`MVIEW`](MVIEW-Command) · [`VIEWTEMPLATE`](VIEWTEMPLATE-Command) |
| Plot | [`PAGESETUP`](PAGESETUP-Command) · [`PRINTALL`](PRINTALL-Command) |

## Civil

Tools for survey points, surfaces, alignments, profiles, corridors, parcels and pipe networks. [Civil](Civil) explains the objects and the order of work.

| Panel | Commands |
|---|---|
| Create Ground Data | [`CREATEPOINTS`](CREATEPOINTS-Command) menu · [`CREATEPOINTGROUP`](CREATEPOINTGROUP-Command) · [`CREATEPOINTLABELSTYLE`](CREATEPOINTLABELSTYLE-Command) · Surfaces list ([`CREATESURFACE`](CREATESURFACE-Command), [`-CREATESURFACE`](CREATESURFACE-Command), [`CREATESURFACEGRIDFROMDEM`](CREATESURFACEGRIDFROMDEM-Command), [`SURFACEFROMPOINTCLOUD`](SURFACEFROMPOINTCLOUD-Command), [`CREATEDETACHEDGRADINGSURF`](CREATEDETACHEDGRADINGSURF-Command), [`CORRIDOREXTRACTSURFACES`](CORRIDOREXTRACTSURFACES-Command), [`SURFACETIE`](SURFACETIE-Command), [`CREATECROPSURFACE`](CREATECROPSURFACE-Command), [`SURFACEINTERSECT`](SURFACEINTERSECT-Command), [`WATERDROP`](WATERDROP-Command), [`SURFACEWATERSHEDS`](SURFACEWATERSHEDS-Command), [`SURFACECATCHMENT`](SURFACECATCHMENT-Command), [`SURFACESLOPEBANDS`](SURFACESLOPEBANDS-Command), [`SURFACEELEVATIONBANDS`](SURFACEELEVATIONBANDS-Command), [`SURFACEASPECTS`](SURFACEASPECTS-Command), [`SURFACESLOPEARROWS`](SURFACESLOPEARROWS-Command), [`SURFACEEXTRACT`](SURFACEEXTRACT-Command), [`SURFACEDRAPE`](SURFACEDRAPE-Command), [`ADDSURFACEBREAKLINES`](ADDSURFACEBREAKLINES-Command), [`ADDSURFACEBOUNDARIES`](ADDSURFACEBOUNDARIES-Command), [`SURFACEADDPOINT`](SURFACEADDPOINT-Command), [`SURFACEDELETEPOINT`](SURFACEDELETEPOINT-Command), [`SURFACESWAPEDGE`](SURFACESWAPEDGE-Command), [`SURFACERAISE`](SURFACERAISE-Command), [`SURFACEBOUNDEDVOLUME`](SURFACEBOUNDEDVOLUME-Command), [`SURFACESMOOTH`](SURFACESMOOTH-Command), [`SURFACESIMPLIFY`](SURFACESIMPLIFY-Command); Create Surface from TIN and Create Surface from GIS Data are listed but not available yet) · Traverse list ([`TRAVERSEEDITOR`](TRAVERSEEDITOR-Command), [`TRAVERSEADJUSTMENT`](TRAVERSEADJUSTMENT-Command)) · [`CREATESITE`](CREATESITE-Command) · [`CREATESURVEYFIGURE`](CREATESURVEYFIGURE-Command) |
| Parcels & Grading | Parcel list ([`CREATEPARCELBYLAYOUT`](CREATEPARCELBYLAYOUT-Command), [`CREATEPARCELFROMOBJECTS`](CREATEPARCELFROMOBJECTS-Command), [`CREATEPARCELROW`](CREATEPARCELROW-Command), [`ADDPARCELTABLE`](ADDPARCELTABLE-Command)) · Feature Line list ([`DRAWFEATURELINE`](DRAWFEATURELINE-Command), [`CREATEFEATURELINES`](CREATEFEATURELINES-Command), [`CREATEFEATURELINEFROMALIGN`](CREATEFEATURELINEFROMALIGN-Command), [`FEATURELINESFROMCORRIDOR`](FEATURELINESFROMCORRIDOR-Command), [`OFFSETFEATURE`](OFFSETFEATURE-Command), [`EDITFEATURELINE`](EDITFEATURELINE-Command)) · Grading list (`GRADINGTOOLS`, `CREATEGRADINGINFILL`, [`CREATEGRADINGGROUP`](CREATEGRADINGGROUP-Command), [`EXTENDGRADE`](EXTENDGRADE-Command)) |
| Alignments | [`CREATEALIGNMENT`](CREATEALIGNMENT-Command) · [`CREATEOFFSETALIGNMENT`](CREATEOFFSETALIGNMENT-Command) · [`EDITALIGNMENTGEOMETRY`](EDITALIGNMENTGEOMETRY-Command) · Alignment Tools list ([`ADDDESIGNSPEEDS`](ADDDESIGNSPEEDS-Command), [`ADDSTATIONEQUATIONS`](ADDSTATIONEQUATIONS-Command), [`ADDSUPERELEVATION`](ADDSUPERELEVATION-Command), [`ALIGNMENTREPORT`](ALIGNMENTREPORT-Command)) |
| Profiles | [`CREATEPROFILE`](CREATEPROFILE-Command) · [`CREATESURFACEPROFILE`](CREATESURFACEPROFILE-Command) · [`CREATEOFFSETPROFILE`](CREATEOFFSETPROFILE-Command) · [`EDITPROFILEGEOMETRY`](EDITPROFILEGEOMETRY-Command) · [`CREATEPROFILEVIEW`](CREATEPROFILEVIEW-Command) |
| Corridors | [`CREATEASSEMBLY`](CREATEASSEMBLY-Command) · [`CREATECORRIDOR`](CREATECORRIDOR-Command) · [`REBUILDCORRIDOR`](REBUILDCORRIDOR-Command) · [`EDITCORRIDORPROPERTIES`](EDITCORRIDORPROPERTIES-Command) · [`VIEWEDITCORRIDORSECTION`](VIEWEDITCORRIDORSECTION-Command) |
| Road Intersections | [`CREATEINTERSECTION`](CREATEINTERSECTION-Command) · [`CREATECURBRETURN`](CREATECURBRETURN-Command) · [`SWEPTPATH`](SWEPTPATH-Command) |
| Sections | [`CREATESAMPLELINES`](CREATESAMPLELINES-Command) · [`CREATESECTIONVIEWS`](CREATESECTIONVIEWS-Command) · [`SECTIONVOLUMES`](SECTIONVOLUMES-Command) · [`SECTIONSHEETS`](SECTIONSHEETS-Command) · [`CREATEMASSHAULLINE`](CREATEMASSHAULLINE-Command) |
| Labels | [`ADDALIGNMENTLABELGROUP`](ADDALIGNMENTLABELGROUP-Command), [`ADDPROFILELABELGROUP`](ADDPROFILELABELGROUP-Command), [`ADDSECTIONBAND`](ADDSECTIONBAND-Command), [`ADDSEGMENTLABEL`](ADDSEGMENTLABEL-Command), [`ADDPARCELSEGMENTLABEL`](ADDPARCELSEGMENTLABEL-Command) |
| Networks | [`CREATEPIPENETWORK`](CREATEPIPENETWORK-Command) · [`CREATEPRESSURENETWORK`](CREATEPRESSURENETWORK-Command) · [`ADDPRESSUREPART`](ADDPRESSUREPART-Command) · [`ADDNETWORKPARTPLANLABEL`](ADDNETWORKPARTPLANLABEL-Command) · [`ADDSPANNINGPIPEPLANLABEL`](ADDSPANNINGPIPEPLANLABEL-Command) · [`ADDNETWORKPARTPROFLABEL`](ADDNETWORKPARTPROFLABEL-Command) |
| Conformance | [`CONFORMSURFACE`](CONFORMSURFACE-Command) · [`CONFORMSTRING`](CONFORMSTRING-Command) · [`CONFORMDRAINAGE`](CONFORMDRAINAGE-Command) · [`CONFORMPOINT`](CONFORMPOINT-Command) |
| Machine Control | [`MCEXPORT`](MCEXPORT-Command) |
