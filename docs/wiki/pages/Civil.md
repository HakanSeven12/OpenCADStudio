# Civil

The **Civil** workspace holds the tools for land, road and site design: survey points, ground surfaces, road centrelines with their profiles and cross sections, lots, and pipe networks. These objects are kept in the drawing as native design objects, so a DWG file that already has them opens with them, and the ones you make are saved the same way.

This page explains what the objects are, the usual order of work, and every command. **Home** has the tools that make objects, **Modify** those that change them and **Analyze** the checks and volumes; labels and tables are on **Annotate**, sheets and machine control on **Output**. [Ribbon Reference](Ribbon-Reference#the-civil-workspace) lists them per panel.

## The objects

| Object | What it is |
|---|---|
| **COGO point** | A survey point with a number, an elevation, a name and a description. COGO points live in the drawing's point database. |
| **Point group** | A named set of COGO points, chosen by number, elevation, name, description or a query. A group keeps its rule, so new points that match it join it. |
| **TIN surface** | A ground model of triangles between points, with breaklines and boundaries. Most surface tools (contours, slopes, water drop, volumes) work on TIN surfaces. |
| **Grid surface** | A ground model on a regular grid, for example from a DEM file. |
| **Alignment** | A horizontal path, usually a road or pipe centreline, made of lines, curves and spirals. Positions along it are *stations*. It can carry design speeds, station equations and superelevation. |
| **Profile** | The elevations along an alignment. A *surface profile* is sampled from a surface; a *layout profile* is designed from PVIs (points of vertical intersection) with vertical curves. |
| **Profile view** | A graph that draws an alignment's profiles with stations across and elevations up, with optional data bands below. |
| **Assembly** | A typical cross section of a road: lanes, shoulders, pavement depth and side slopes. |
| **Corridor** | An assembly applied along an alignment and its profile. A corridor builds the 3D road model and can give top and datum surfaces. |
| **Sample lines and section views** | Sample lines cut across an alignment at intervals; section views draw the surfaces along each cut. A mass haul line shows cut and fill volumes along the alignment. |
| **Feature line** | A 3D line with an elevation at each point, for kerbs, ponds, pads and breaklines. |
| **Site** | A container for parcels, lot lines and feature lines. Objects on one site interact: lot lines make parcels together, and feature lines must not cross. |
| **Lot line and parcel** | Lot lines divide a site; every area they enclose becomes a parcel with its area label. |
| **Grading** | Slopes projected from a feature line. Gradings are collected in grading groups. Gradings come with drawings that have them; they cannot be created yet. |
| **Pipe network** | Gravity pipes between structures (manholes, inlets). |
| **Pressure network** | Pressure pipes through a run of points. |
| **Survey figure** | A line from survey work, such as a kerb or a building outline, kept with the survey data. |
| **Traverse** | A chain of measured sides (angles and distances) from a known point, entered in the Traverse Editor and adjusted to close. |

## A typical workflow

1. **Ground data.** Bring in survey points with [`CREATEPOINTS`](CREATEPOINTS-Command), group them with [`CREATEPOINTGROUP`](CREATEPOINTGROUP-Command), or enter a traverse in [`TRAVERSEEDITOR`](TRAVERSEEDITOR-Command).
2. **Surface.** Build the existing ground surface from the points and breaklines with [`-CREATESURFACE`](CREATESURFACE-Command), or from a DEM file or a point cloud. Check it with contours ([`SURFACEEXTRACT`](SURFACEEXTRACT-Command)), slope and elevation bands, and water drop.
3. **Alignment.** Draw the centreline as a polyline and turn it into an alignment with [`CREATEALIGNMENT`](CREATEALIGNMENT-Command).
4. **Profile.** Sample the ground along the alignment with [`CREATESURFACEPROFILE`](CREATESURFACEPROFILE-Command), show it in a profile view with [`CREATEPROFILEVIEW`](CREATEPROFILEVIEW-Command), and design the road levels with [`CREATEPROFILE`](CREATEPROFILE-Command).
5. **Assembly.** Make the typical cross section with [`CREATEASSEMBLY`](CREATEASSEMBLY-Command).
6. **Corridor.** Run the assembly along the alignment and profile with [`CREATECORRIDOR`](CREATECORRIDOR-Command), and take its surfaces out with [`CORRIDOREXTRACTSURFACES`](CORRIDOREXTRACTSURFACES-Command).
7. **Sections and volumes.** Place sample lines with [`CREATESAMPLELINES`](CREATESAMPLELINES-Command), draw them with [`CREATESECTIONVIEWS`](CREATESECTIONVIEWS-Command), and add a mass haul line with [`CREATEMASSHAULLINE`](CREATEMASSHAULLINE-Command). [`SURFACEBOUNDEDVOLUME`](SURFACEBOUNDEDVOLUME-Command) reports cut and fill inside an outline.

Lots, feature lines and pipe networks fit in wherever the project needs them. After construction, the Conformance panel checks as-built points against the design, and Machine Control exports the design for site machines.

## Create Ground Data

| Command | What it does |
|---|---|
| [`CREATEPOINTS`](CREATEPOINTS-Command) | **Create Points** opens a menu of point tools; the command creates COGO points where you click or type. |
| [`CREATEPOINTGROUP`](CREATEPOINTGROUP-Command) | Makes a point group from numbers, elevations, names, descriptions or a query. |
| [`CREATEPOINTLABELSTYLE`](CREATEPOINTLABELSTYLE-Command) | Creates a point label style and gives it to COGO points. |
| **Surfaces** list | |
| [`CREATESURFACE`](CREATESURFACE-Command) | Creates an empty surface from the Create Surface window. |
| [`-CREATESURFACE`](CREATESURFACE-Command) | Builds a TIN surface from points, breaklines and a boundary on the command line. |
| [`CREATESURFACEGRIDFROMDEM`](CREATESURFACEGRIDFROMDEM-Command) | Creates a grid surface from a DEM file. |
| [`SURFACEFROMPOINTCLOUD`](SURFACEFROMPOINTCLOUD-Command) | Creates a TIN surface from point cloud points. |
| Create Surface from TIN | Not available yet. |
| Create Surface from GIS Data | Not available yet. |
| [`CREATEDETACHEDGRADINGSURF`](CREATEDETACHEDGRADINGSURF-Command) | Creates a static surface from a grading group's surface. |
| [`CORRIDOREXTRACTSURFACES`](CORRIDOREXTRACTSURFACES-Command) | Creates static surfaces from a corridor's surfaces. |
| [`SURFACETIE`](SURFACETIE-Command) | Runs batters from a base string to a surface and draws where they daylight. |
| [`CREATECROPSURFACE`](CREATECROPSURFACE-Command) | Creates a surface from the part of another surface inside a crop area. |
| [`SURFACEINTERSECT`](SURFACEINTERSECT-Command) | Draws where two TIN surfaces cross. |
| [`WATERDROP`](WATERDROP-Command) | Draws the path water takes down a surface. |
| [`SURFACEWATERSHEDS`](SURFACEWATERSHEDS-Command) | Outlines each watershed of a surface. |
| [`SURFACECATCHMENT`](SURFACECATCHMENT-Command) | Outlines the area draining to the same place as a point. |
| [`SURFACESLOPEBANDS`](SURFACESLOPEBANDS-Command) | Outlines the parts of a surface in each slope band. |
| [`SURFACEELEVATIONBANDS`](SURFACEELEVATIONBANDS-Command) | Outlines the parts of a surface in each elevation band. |
| [`SURFACEASPECTS`](SURFACEASPECTS-Command) | Outlines the parts of a surface facing each compass direction. |
| [`SURFACESLOPEARROWS`](SURFACESLOPEARROWS-Command) | Draws a downhill arrow on every triangle. |
| [`SURFACEEXTRACT`](SURFACEEXTRACT-Command) | Draws a surface's outline and contours as 3D polylines. |
| [`SURFACEDRAPE`](SURFACEDRAPE-Command) | Drapes lines and polylines on a surface. |
| [`ADDSURFACEBREAKLINES`](ADDSURFACEBREAKLINES-Command) | Adds lines and polylines to a surface, also to an empty one. |
| [`ADDSURFACEBOUNDARIES`](ADDSURFACEBOUNDARIES-Command) | Adds a boundary to a surface. |
| [`SURFACEADDPOINT`](SURFACEADDPOINT-Command) | Adds a point to a surface. |
| [`SURFACEDELETEPOINT`](SURFACEDELETEPOINT-Command) | Deletes a surface point. |
| [`SURFACESWAPEDGE`](SURFACESWAPEDGE-Command) | Swaps a surface edge. |
| [`SURFACERAISE`](SURFACERAISE-Command) | Raises or lowers a whole surface. |
| [`SURFACEBOUNDEDVOLUME`](SURFACEBOUNDEDVOLUME-Command) | Reports cut, fill and net volume inside a closed polyline. |
| [`SURFACESMOOTH`](SURFACESMOOTH-Command) | Adds a smoothed copy of a surface. |
| [`SURFACESIMPLIFY`](SURFACESIMPLIFY-Command) | Adds a copy of a surface with fewer points. |
| **Traverse** list | |
| [`TRAVERSEEDITOR`](TRAVERSEEDITOR-Command) | Enters a traverse row by row and draws it. |
| [`TRAVERSEADJUSTMENT`](TRAVERSEADJUSTMENT-Command) | Adjusts a saved traverse so it closes. |
| [`CREATESITE`](CREATESITE-Command) | Creates an empty site. |
| [`CREATESURVEYFIGURE`](CREATESURVEYFIGURE-Command) | Creates survey figures from closed polylines. |

### How a surface looks

Select a surface and open [`PROPERTIES`](PROPERTIES-Command):

- **Style** lists the drawing's surface styles. **Triangles**, **Border** and **Contours** show or hide those parts of the style in plan.
- **Minor contour interval** and **Major contour interval** set the height between contours, in the drawing's unit. The major interval is a whole number of minor ones. If a new minor interval does not divide it, the major interval becomes five minor ones.
- Surfaces share styles, so a change shows on every surface with the same style; the command line says so. To change one surface only, first choose **<Copy of this style for this surface>** in the **Style** list.

## Design

| Command | What it does |
|---|---|
| **Parcel** list | |
| [`CREATEPARCELBYLAYOUT`](CREATEPARCELBYLAYOUT-Command) | **Create Parcels** opens a palette of layout tools: draws lot lines and subdivides, joins and edits parcels. |
| [`CREATEPARCELFROMOBJECTS`](CREATEPARCELFROMOBJECTS-Command) | Converts lines, arcs and polylines into lot lines and parcels. |
| [`CREATEPARCELROW`](CREATEPARCELROW-Command) | Creates right of way parcels along alignments. |
| [`ADDPARCELTABLE`](ADDPARCELTABLE-Command) | Places a parcel area table. |
| **Feature Line** list | |
| [`DRAWFEATURELINE`](DRAWFEATURELINE-Command) | Draws a feature line point by point with grades and elevations. |
| [`CREATEFEATURELINES`](CREATEFEATURELINES-Command) | Converts lines, arcs and polylines into feature lines. |
| [`CREATEFEATURELINEFROMALIGN`](CREATEFEATURELINEFROMALIGN-Command) | Creates a feature line along an alignment and its profile. |
| [`FEATURELINESFROMCORRIDOR`](FEATURELINESFROMCORRIDOR-Command) | Extracts feature lines from a corridor. |
| [`OFFSETFEATURE`](OFFSETFEATURE-Command) | Creates a feature line offset from another, raised or lowered. |
| [`CREATEALIGNMENT`](CREATEALIGNMENT-Command) | Creates an alignment from a line or polyline. |
| [`CREATEOFFSETALIGNMENT`](CREATEOFFSETALIGNMENT-Command) | Creates an alignment that follows another at a distance. |
| [`ADDDESIGNSPEEDS`](ADDDESIGNSPEEDS-Command) | Adds design speeds to an alignment. |
| [`ADDSTATIONEQUATIONS`](ADDSTATIONEQUATIONS-Command) | Adds station equations to an alignment. |
| [`ADDSUPERELEVATION`](ADDSUPERELEVATION-Command) | Adds superelevation to an alignment's curves. |
| [`CREATEPROFILE`](CREATEPROFILE-Command) | Creates a layout profile from PVIs. |
| [`CREATESURFACEPROFILE`](CREATESURFACEPROFILE-Command) | Creates a profile sampled from a surface. |
| [`CREATEOFFSETPROFILE`](CREATEOFFSETPROFILE-Command) | Creates a profile for an offset alignment. |
| [`CREATEPROFILEVIEW`](CREATEPROFILEVIEW-Command) | Creates a profile view of an alignment. |
| [`EDITPROFILEGEOMETRY`](EDITPROFILEGEOMETRY-Command) | Moves a PVI of a profile in its profile view. |
| [`EDITALIGNMENTGEOMETRY`](EDITALIGNMENTGEOMETRY-Command) | Moves a PI of an alignment. |
| [`EDITFEATURELINE`](EDITFEATURELINE-Command) | Inserts, sets or deletes feature line points. |
| [`CREATEASSEMBLY`](CREATEASSEMBLY-Command) | Creates a road assembly. |
| [`CREATECORRIDOR`](CREATECORRIDOR-Command) | Creates a corridor along an alignment with an assembly. |
| [`REBUILDCORRIDOR`](REBUILDCORRIDOR-Command) | Works out corridors again and draws them. |
| [`EDITCORRIDORPROPERTIES`](EDITCORRIDORPROPERTIES-Command) | Changes a corridor's regions, frequencies and targets. |
| [`VIEWEDITCORRIDORSECTION`](VIEWEDITCORRIDORSECTION-Command) | Shows a corridor's cross section at each station. |
| [`CREATESAMPLELINES`](CREATESAMPLELINES-Command) | Creates sample lines along an alignment. |
| [`CREATESECTIONVIEWS`](CREATESECTIONVIEWS-Command) | Creates section views of a sample line group. |
| [`CREATEINTERSECTION`](CREATEINTERSECTION-Command) | Creates an intersection of two alignments. |
| [`CREATECURBRETURN`](CREATECURBRETURN-Command) | Creates a curb return between two roads. |
| [`CREATEMASSHAULLINE`](CREATEMASSHAULLINE-Command) | Creates a mass haul line for a sample line group. |
| [`ADDALIGNMENTLABELGROUP`](ADDALIGNMENTLABELGROUP-Command) | Adds station or geometry point labels along an alignment. |
| [`ADDPROFILELABELGROUP`](ADDPROFILELABELGROUP-Command) | Adds station or curve labels to a profile in a view. |
| [`ADDSECTIONBAND`](ADDSECTIONBAND-Command) | Adds a data band below a section view. |
| [`ADDSEGMENTLABEL`](ADDSEGMENTLABEL-Command) | Adds a segment label to a feature line. |
| [`ADDPARCELSEGMENTLABEL`](ADDPARCELSEGMENTLABEL-Command) | Adds a label to a lot line segment. |
| [`CREATEGRADINGGROUP`](CREATEGRADINGGROUP-Command) | Creates a grading group. |

## Networks

| Command | What it does |
|---|---|
| [`CREATEPIPENETWORK`](CREATEPIPENETWORK-Command) | Creates a gravity pipe network with structures and pipes. |
| [`CREATEPRESSURENETWORK`](CREATEPRESSURENETWORK-Command) | Creates a pressure network of pipes. |
| [`ADDPRESSUREPART`](ADDPRESSUREPART-Command) | Adds a fitting or an appurtenance to a pressure network. |
| [`ADDNETWORKPARTPLANLABEL`](ADDNETWORKPARTPLANLABEL-Command) | Labels pipes and structures in plan. |
| [`ADDSPANNINGPIPEPLANLABEL`](ADDSPANNINGPIPEPLANLABEL-Command) | Adds a label spanning several pipes. |
| [`ADDNETWORKPARTPROFLABEL`](ADDNETWORKPARTPROFLABEL-Command) | Labels pipes and structures in a profile view. |

## Conformance

| Command | What it does |
|---|---|
| [`CONFORMSURFACE`](CONFORMSURFACE-Command) | Checks as-built points against a design surface. |
| [`CONFORMSTRING`](CONFORMSTRING-Command) | Checks as-built points against a design string. |
| [`CONFORMDRAINAGE`](CONFORMDRAINAGE-Command) | Checks as-built pipes and pits against the design. |
| [`CONFORMPOINT`](CONFORMPOINT-Command) | Checks as-built points against design points. |

## Machine Control

| Command | What it does |
|---|---|
| [`MCEXPORT`](MCEXPORT-Command) | Writes surfaces and 3D lines as LandXML and DXF for machine control. |

## See also

- [Ribbon Reference](Ribbon-Reference#civil)
- [Command Reference](Command-Reference)
- [References and Underlays](References-and-Underlays), for attaching point clouds
