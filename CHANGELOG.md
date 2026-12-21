# OpenCADStudio Changelog

> **Summary:** OpenCADStudio follows a weekly release cycle (Monday 00:05 UTC) with versioning formatted as `v<Year>.<Week>` (e.g. `v2026.41`). This master changelog indexes all releases with an executive summary and links to dedicated per-release changelog documents located in [`changelogs/`](changelogs/).

---

## Index of Releases

| Release | Date | Highlights | Details |
| :--- | :--- | :--- | :--- |
| **[Unreleased](changelogs/unreleased.md)** | *2026-12-21 to Present* | Faster chaining of hatch boundary edges while preserving join order. | [changelogs/unreleased.md](changelogs/unreleased.md) |
| **[Unreleased](changelogs/unreleased.md)** | *2026-12-21 to Present* | DWG references load when duplicate dependency rows carry the same valid fingerprint. | [changelogs/unreleased.md](changelogs/unreleased.md) |
| **[Unreleased](changelogs/unreleased.md)** | *2026-12-21 to Present* | Faster repeat refreshes of the External References palette on large drawing sets. | [changelogs/unreleased.md](changelogs/unreleased.md) |
| **[v2026.52](changelogs/v2026.52.md)** | *2026-12-21* | Drawing views (`VIEWBASE`/`VIEWPROJ`/`VIEWSECTION`/`VIEWDETAIL`), review notes, `SHRINKWRAP`, `CLIPBOUNDARY`, survey symbols/labels/grids, workspaces & custom right-click menu, Grading suite & new surface tools, pipe edits & `LANDXMLIMPORT` alignments, Wayland file drops/pallet tear-out & detached drawing windows, D3D12 image-sheet crash fix, servers asked before contact, faster IFC floor plans, Plugin API v68–v81, 25+ dynamic block stretch fixes, broad LISP compatibility & 10.8× faster runtime, up to a third less sheet memory, 6× faster dense pans, JobXML/FXL/12da moved to a plugin | [changelogs/v2026.52.md](changelogs/v2026.52.md) |
| **[v2026.51](changelogs/v2026.51.md)** | *2026-12-14* | Units & arithmetic in every typed value with `UNITMODE`/`MEASUREMENT`, Civil parcels, survey reduction & `ADJUSTNETWORK`, `PROCESSLINEWORK`/`QUICKPROFILE`/`CONFORM*`/`MCEXPORT`, Plugin API v47–v66, selection halo & command line rework, JPEG 2000 & tiled TIFF images, `MOCORO`/`BSCALE`/`TRANSFORM`/`SVGOUT`, SpaceMouse on macOS & Android mouse, in-app updates, headless MCP, `cargo-deny`/`calamine 0.40`, byte-bounded caches, slimmed `WireModel`/`WireGeom`, chunked wire culling, and paired CPU/RAM benchmarks | [changelogs/v2026.51.md](changelogs/v2026.51.md) |
| **[v2026.49](changelogs/v2026.49.md)** | *2026-12-06* | Android app & phone layout, bundled OpenCAD LISP & IDE, Traverse Editor/Adjustment & DEM/point-cloud/volume surfaces, pallet tear-out windows, Selection Sets palette & User commands, `ARCTEXT`/`TCIRCLE`, whole-command undo, MultiPlot PDF & Word/OLE table import, glow highlight & shared GPU arena, MCP streamable HTTP & takeoff/clearance ops, Plugin API v34–v46, seven new crates, security & CI hardening | [changelogs/v2026.49.md](changelogs/v2026.49.md) |
| **[v2026.48](changelogs/v2026.48.md)** | *2026-11-29* | **Mesh** tab, completed **Surface** tab & glTF import, `IFC2PLAN` & nested/IFCCAD/DXF XREFs, Geometry Cleanup, Civil 3D `Create Points`, deferred `TAN`/`PER`, `TT`/`TK`/point filters/`NAMEDSEL`/`CUTBASE`, BricsCAD visibility states, `.dsd` `PUBLISH` & in-memory `Plot Preview`, integrated title bar & `INTERFACESETTINGS`, dual-backend headless capture & MCP vision, Plugin API v29–v33 & off-UI-thread runs, 10-PR security hardening & `ocs_base`/`ocs_model`/`ocs_io` crates, `parry` BVH & polygon/large-drawing speedups | [changelogs/v2026.48.md](changelogs/v2026.48.md) |
| **[v2026.47](changelogs/v2026.47.md)** | *2026-11-22* | Solidcore B-rep & Surface tab, `SOLIDEDIT`/`STEPOUT`/`EXPORTDWF`, solid LODs & shaded 3D plots, Text Editor/`FIND`/`EATTEDIT` overhauls, `ADCENTER` & `INSERTOBJ`, Civil 3D authoring, Plugin API v24–v27 & `PanelScene` S01, worker-offloaded file reads & panic guard, `--low-memory` & `mimalloc` on Linux/macOS | [changelogs/v2026.47.md](changelogs/v2026.47.md) |
| **[v2026.46](changelogs/v2026.46.md)** | *2026-11-15* | UI kit & Studio Dark redesign, `GEOGRAPHICLOCATION` & GeoPDF placement/export, `ETRANSMIT` ZIP, annotation scaling & Dim/MLeader/Text Style managers, Civil 3D objects, `LINETYPE` manager, table formulas & `PASTESPEC` data links, `ASSISTANT` AI pallet, Plugin API v19–v23, batched Python `ocs` primitives, `mimalloc` & scene/text LRU caches | [changelogs/v2026.46.md](changelogs/v2026.46.md) |
| **[v2026.45](changelogs/v2026.45.md)** | *2026-11-08* | Layer Manager with in-drawing filters & Quick Select/FILTER, tables overhaul (cell styles, in-place editing, fill grips), quad cursor menu with plugin surface, Flip parameters & Parameters Manager, `BLOCKREPLACE`/`XPLODE`, HATCH/OFFSET/MATCHPROP/SELECT parity, annotation scale & complex linetypes, SVG import, CUI/Quick Access Toolbar, TRIM/OSNAP/OTRACK performance | [changelogs/v2026.45.md](changelogs/v2026.45.md) |
| **[v2026.44](changelogs/v2026.44.md)** | *2026-11-01* | Shared OpenCADDocument model with IFCX and converter interchange, dimension/multileader/text/table overhauls, ribbon redesign, layer tools, Plugin API 14, MCP intent tools, and plotting/import/performance fixes | [changelogs/v2026.44.md](changelogs/v2026.44.md) |
| **[v2026.43](changelogs/v2026.43.md)** | *2026-10-25* | Dynamic block authoring, QuickCalc, HATCH editing, expanded import/export, plugin grips, drafting tools, and broad reliability improvements | [changelogs/v2026.43.md](changelogs/v2026.43.md) |
| **[v2026.42](changelogs/v2026.42.md)** | *2026-10-18* | Dynamic block authoring, broad import support (DGN, PDF, STEP, IGES, SAT, WMF, 3DS), dockable palettes, web parity, and drafting/layout tools | [changelogs/v2026.42.md](changelogs/v2026.42.md) |
| **[v2026.41](changelogs/v2026.41.md)** | *2026-10-11* | Sheet Set Manager (`SHEETSET`), `COUNT` command & live tables, associative `SWEEP`, RTL text, DimStyle per-end arrowheads (`DIMBLK1`/`DIMBLK2`), GPU options (Metal/OpenGL) | [changelogs/v2026.41.md](changelogs/v2026.41.md) |
| **[v2026.40 / v2026.40.1](changelogs/v2026.40.md)** | *2026-10-05* | `FIELD` command & dialog, `ATTDEF` parity, Blocks palette, MCP DeepZoom pyramidal tiling & SoM visual ID stamps, DWF/DGN underlays, `DYNMODE`, embedded TrueType PDF, instant layer toggling | [changelogs/v2026.40.md](changelogs/v2026.40.md) |
| **[v2026.39](changelogs/v2026.39.md)** | *2026-09-27* | Block creation & `WBLOCK` dialogs, Enter autocomplete, Python Host Model architecture, parametric constraints parity, `XCLIP` boundary clipping, trackpad pan/pinch, tessellation performance | [changelogs/v2026.39.md](changelogs/v2026.39.md) |
| **[v2026.38](changelogs/v2026.38.md)** | *2026-09-20* | 2D geometric constraints engine (`GEOMCONSTRAINT`), External References (`XREF`) overhaul, 3D OSNAP system (22.7x speedup), `DSETTINGS` & `ALIASEDIT`, associative viewport dimensions, 3D SpaceMouse, Windows printing | [changelogs/v2026.38.md](changelogs/v2026.38.md) |

---

## [Unreleased] - 2026-12-21

> **Summary:** Nothing yet. See the [full Unreleased notes](changelogs/unreleased.md).

## [v2026.52] - 2026-12-21

> **Summary:** **Drawing views** on layouts (`VIEWBASE`, `VIEWPROJ`, `VIEWSECTION`, `VIEWDETAIL`, `VIEWUPDATE`), **review notes** kept in the drawing, `SHRINKWRAP`, `CLIPBOUNDARY`, survey symbols, labels, grids and legends, `ARRAYCLASSIC`, `BSAVEFILE`, `WMFOUT`, `CLOSEALL`, workspaces with `WSSAVE`, and a right-click menu with your own commands; the **Grading** suite with its elevation editor, transitions and infill, plus new surface tools (`SURFACEOFFSET`, `SURFACETIE`, `SURFACEINTERSECT`, `CREATECOMPOSITESURFACE`, `SURFACEEXTRACT`, catchment and slope bands), pipe network edits from Properties and `LANDXMLIMPORT` alignments and profiles; **Wayland** file drops, pallet tear-out and docking, detached drawing windows and a D3D12 crash fix on image-heavy sheets; a drawing now **asks before it contacts a server**; IFC floor plans inserted as lines, a block or an XREF and built about 4× faster; **Plugin API v68–v81**; 25+ dynamic block stretch fixes and much broader LISP compatibility; and sheets that use up to a third less memory, pans of dense drawings at 6 ms a frame instead of 36 ms, drawings with heavy solids that show in seconds instead of minutes, and a LISP runtime about 10× faster. JobXML, FXL and 12da import and `ADJUSTNETWORK` left the core for a plugin. See the [full v2026.52 release notes](changelogs/v2026.52.md).

## [v2026.51] - 2026-12-14

> **Summary:** Typed values take **units and arithmetic** everywhere (`2m`, `5'6"`, QuickCalc variables) with `UNITMODE`, `MEASUREMENT` and imperial-aware hatches, linetypes and command defaults; Civil gained the **parcel** suite (layout tools, styles, labels, tables), **survey reduction** with JobXML and least-squares `ADJUSTNETWORK`, `PROCESSLINEWORK`, `QUICKPROFILE`, the `CONFORM*` reports and `MCEXPORT`; **Plugin API v47–v66** (host-operated entity reads/writes, declared commands, host-paged tables, tabs, tooltips, pickers and region decoders); a reworked **selection halo** and command line (inline completion, `DYNPROMPT`, LISP `λ` badges); JPEG 2000 and tiled large-TIFF images; `MOCORO`, `BSCALE`, `TRANSFORM`, `HATCHGENERATEBOUNDARY`, `SVGOUT`; SpaceMouse on macOS, a mouse that works as a mouse on Android and in-app updates; headless MCP with SSE notifications; `cargo-deny` and `calamine 0.40`; byte-bounded caches, slimmed `WireModel`/`WireGeom`, chunked wire culling, zero-alloc lookups/fingerprints, and lighter open, save, xref and DGN import paths. See the [full v2026.51 release notes](changelogs/v2026.51.md).

## [v2026.49] - 2026-12-06

> **Summary:** Shipped the first **Android** app (arm64 APK, touch gestures, phone layout); bundled **OpenCAD LISP & IDE** as a first-party plugin with ~100 compatibility PRs and a 67.5% faster evaluator; added **Traverse Editor & Adjustment**, surfaces from DEM/GeoTIFF/point clouds, grid & volume surfaces, the dockable **Create Points** pallet and `IMPORTPOINTS`; pallets tear out into their own windows with docking and Windows snapping; added the **Selection Sets** palette, **User commands**, `ARCTEXT`, `TCIRCLE`, right-drag Move/Copy Here and whole-command undo; Model Space **MultiPlot** PDF publishing, Word/DOCX import and Office tables from OLE; hover/selection glow and one shared GPU arena; MCP over streamable HTTP plus takeoff, clearance, script and command ops; **Plugin API v34–v46**; split `ocs_ui`/`ocs_render`/`ocs_session`/`ocs_commands`/`ocs_prefs`/`ocs_mcp`/`ocs_expr` crates; a 10-PR security and CI hardening wave. See the [full v2026.49 release notes](changelogs/v2026.49.md).

## [v2026.48] - 2026-11-29

> **Summary:** Added the **Mesh** ribbon tab, completed the **Surface** tab, bumped Solidcore (`8d1db50`), added glTF/GLB mesh import (`#3779`), and enabled `EXPLODE` for proxy/application objects; introduced `IFC2PLAN` editable floor-plan extraction and native nested/IFCCAD/DXF/IFC XREFs; shipped **Geometry Cleanup** (`GEOMETRYCLEANUPOPEN`/`GEOMETRYCLEANUPCLOSE`) with review mode and background scanning; expanded precision drafting with deferred `TAN`/`PER` first points, `TT`, seven OTRACK points, `TRACKING` (`TK`), `.X`/`.XY` point filters, `NAMEDSEL`, `CUTBASE`, AutoSnap Magnet, `Tab`/`Shift+Tab` snap cycling, `Object Snap` & dockable side toolbars, `MODEMACRO`/`$M=` DIESEL, `LAYOUT Template`, `DWGUNITS` scale prompt, `UCS Object`, and BricsCAD parametric visibility states; delivered the Civil 3D **Create Points** suite and grammar-backed pipe/parcel/surface properties; added multi-drawing `.dsd` `PUBLISH` with PDF hyperlinks/gradients/compact streams, in-memory `Plot Preview`, `DWF6 ePlot.pc3`, and print-resolution `"Save to image file"`; added the integrated title bar, `INTERFACESETTINGS` popover (`kit::form`), **Files** palette, Start page pinned recents, and **Uzbek (`uz-UZ`)** plus complete `zh-CN`/`hu-HU`/`fr-FR`/`zh-TW` translations; shipped dual-backend headless off-screen capture (`wgpu` + CPU `resvg`) with layout-scoped DeepZoom pyramids & `vision.rs` grounding, automation `key` op, and **Plugin API v29–v33** (`PanelSurface` S02–S08 + MCP parity, folder/date pickers, multi/contextual ribbon tabs, `OCS_LANGUAGE`, and off-UI-thread command execution); landed a 10-PR security & parser hardening wave alongside `ocs_base`/`ocs_model`/`ocs_io` crate extraction; and delivered major performance gains across `parry2d`/`parry3d` BVH & frustum culling, polygon/XCLIP overlays, shared viewport wire sets, single-pass `PURGE`, batched `DGNIMPORT`, and large-drawing Properties/opening paths. See the [full v2026.48 release notes](changelogs/v2026.48.md).

## [v2026.47] - 2026-11-22

> **Summary:** Migrated 3D modeling onto Solidcore with the **Surface** ribbon tab, `SOLIDEDIT`/`IMPRINT`/`XEDGES`, exact `STEPOUT` B-rep export, display LODs (½ and ¼), `VISUALSTYLES` Manager and shaded/hidden-line 3D plotting; added `EXPORTDWF` and DWF raster image/draw-order support, `ADCENTER` Design Center, `INSERTOBJ` document OLE packaging, `PNGOUT`/`JPGOUT`/`BMPOUT`/`TIFOUT`, `POPMENU`, `ADDVERTEX`/`DELVERTEX`, `GAPCHECK`, `ALIGNSPACE`, and clicked-box `Fence`/`WPolygon`/`CPolygon` selection; expanded Civil 3D authoring and read ops; overhauled the **Text Editor** ribbon tab, `FIND`, `EATTEDIT`, `Field` formula chips, and `Table Style`/`Text Style` card layouts; shipped Plugin API v24–v27 (`on_undo_step`, MCP `plugin_call`, `CustomPropertiesSet`, `DocumentChangedDelta`, `InteractiveInputKind::TextInput`, `PanelScene` S01, `PanelStyle::Form`, Python `request_drag`); offloaded 15+ blocking file-read paths to background workers with an `update_root` panic guard; and delivered `--low-memory`, `mimalloc` on Linux/macOS, 2D rollover highlight caching, instanced solid outlines, resident wire reaper/sharing/orbit culling, incremental block/undo-budget invalidation, and layout viewport LRU caps. See the [full v2026.47 release notes](changelogs/v2026.47.md).

## [v2026.46] - 2026-11-15

> **Summary:** Redesigned the UI kit, icons, menus, dropdowns, document tabs, Start page and added the Studio Dark theme; delivered `GEOGRAPHICLOCATION`, automatic `PDFATTACH` GeoPDF placement, Geospatial PDF export and complete `ETRANSMIT` ZIP packaging; expanded annotation scaling, Dimension/Multileader/Text Style managers and Table formulas/data links; deepened Civil 3D decoding and dynamic block parameter grip workflows; added the `ASSISTANT` AI chat pallet, Plugin API v19–v23, batched Python `ocs` primitives and `?embed=1` web bridge; and shipped major performance gains across text shaping, scene caches, dynamic blocks, selection and `mimalloc`. See the [full v2026.46 release notes](changelogs/v2026.46.md).

## [v2026.45] - 2026-11-08

> **Summary:** Rebuilt the Layer Manager with in-drawing layer filters and a shared selection-filter engine, overhauled tables with cell styles, in-place editing and fill grips, added `BLOCKREPLACE`/`XPLODE` and the Quad cursor menu with a plugin quad surface, expanded dynamic block authoring (Flip parameters, ordered action follow-ups, Parameters Manager), advanced HATCH island/boundary handling, annotative scale and complex linetypes, added `COMPARE`, `BURST`, `XBIND`, `PREVIEW`/`PUBLISH` and SVG import, and delivered broad TRIM/OSNAP/OTRACK/viewport performance work. See the [full v2026.45 release notes](changelogs/v2026.45.md).

## [v2026.44] - 2026-11-01

> **Summary:** Migrated the drawing database onto the shared OpenCADDocument model with IFCX open/save and converter-based interchange, overhauled dimensions, multileaders, text editing, tables and layer workflows, redesigned the ribbon and command search, expanded the plugin host, automation and MCP surfaces, and delivered broad plotting, import, snapping, localization and performance improvements. See the [full v2026.44 release notes](changelogs/v2026.44.md).

## [v2026.43] - 2026-10-25

> **Summary:** Expanded dynamic block authoring and editing, added QuickCalc and richer geometry workflows, advanced drawing exchange and automation, and delivered broad drafting, annotation, plotting, rendering, and reliability improvements. See the [full v2026.43 release notes](changelogs/v2026.43.md).

## [v2026.42] - 2026-10-18

> **Summary:** Major release bringing dynamic block authoring and evaluation, import workflows for DGN/PDF and additional 2D/3D formats, a modern docking and graphic-attributes workspace, web/PWA improvements, and a broad set of drafting, layout, automation, plugin, and file-compatibility updates.

### 🌟 Key Highlights
* **Dynamic Block Authoring:** Added the Block Editor workflow for native parameters and actions, including Move, Scale, Rotate, Flip, Stretch, Polar Stretch, Array, Visibility, Lookup tables, and Block Properties Tables. Evaluated references respond to definition and parameter changes. *(Contributed by [@KarimJerbi](https://github.com/KarimJerbi))*
* **Import and Conversion:** Added `IMPORT`/`DGNIMPORT` workflows for DGN, 3D Studio, SAT/ACIS, STEP, IGES, and WMF, plus PDF geometry import and SHX text recognition. Improved STEP/IGES surfaces and colors, DGN cells and text, and reader hardening. *(Contributed by [@ramox81](https://github.com/ramox81), [@HakanSeven12](https://github.com/HakanSeven12), and [@sclMAX](https://github.com/sclMAX))*
* **Workspace and Graphic Attributes:** Added dockable/floating palette groups, vertical icon rails, auto-hide behavior, draggable tabs, and a Graphic Attributes palette. *(Docking workspace and Graphic Attributes palette contributed by [@MarcelP102](https://github.com/MarcelP102))*
* **Web and File Workflows:** Added in-place browser saving, PWA offline use and recovery, worker-routed file operations, web plot preview, and expanded image handling. *(Contributed by [@afonsop](https://github.com/afonsop))*
* **Drafting and Layout:** Added `-VIEW` presets, `DVIEW` twist, `MVSETUP`, `PUBLISH`, `TXT2MTXT`, `ATTMAN`, richer `REFEDIT`, layout viewport creation and copying, and improvements to selection, snapping, `STRETCH`, `TRIM`/`EXTEND`, and measurements. *(Contributed by [@ramox81](https://github.com/ramox81), [@HakanSeven12](https://github.com/HakanSeven12), and [@gianlucafiore](https://github.com/gianlucafiore))*
* **Automation and Plugins:** Extended MCP preflight, dynamic entity schemas, batch bindings and specialist guides; added plugin reference-only entities and plugin-defined entity labels. *(Contributed by [@KarimJerbi](https://github.com/KarimJerbi), [@YsDirector](https://github.com/YsDirector), and [@schoeller](https://github.com/schoeller))*

---

## [v2026.41] - 2026-10-11

> **Summary:** Major feature milestone introducing the Sheet Set Manager (`SHEETSET`) with `.dst` project support; the automated entity `COUNT` command and palette with dynamic table generation; network-integrated associative swept surfaces (`SWEEP`); complete right-to-left (RTL) text layout in `MTEXT`; independent dimension style per-end arrowheads (`DIMBLK1`/`DIMBLK2`); table cell style overrides; GPU hardware selection options (Metal/OpenGL); MCP differential capture payload optimizations; and extensive drafting, plotting, spatial indexing, and memory fixes.

### 🌟 Key Highlights
* **Sheet Set Manager (`SHEETSET`):** Complete Sheet Set Manager palette, `.dst` project wizard, cross-drawing sheet fields, drawing lock-file coordination, and background sheet opening. *(Contributed by [@ramox81](https://github.com/ramox81) and [@HakanSeven12](https://github.com/HakanSeven12))*
* **Automated Entity Counting (`COUNT`):** Interactive block counting across model space or designated boundaries, collision diagnostics, and live evaluated count table insertion. *(Contributed by [@ramox81](https://github.com/ramox81) and [@HakanSeven12](https://github.com/HakanSeven12))*
* **Associative Swept Surfaces & 3D Modeling:** Network-tracked associative swept surfaces (`SWEEP`) with path-relative base points, miter corner history, B-rep `MASSPROP`, and curved offset/fillets. *(Contributed by [@ramox81](https://github.com/ramox81) and [@HakanSeven12](https://github.com/HakanSeven12))*
* **Advanced Typography & Table Overrides:** Fully compliant right-to-left (RTL) text rendering in `MTEXT`, exact bounding boxes for shaped/rotated text fields, and in-place table cell style overrides with automated formula updates. *(Contributed by [@ramox81](https://github.com/ramox81))*
* **Dimension Style Independent Arrowheads (`DIMBLK1`/`DIMBLK2`):** Supported independent arrowhead configurations for start and end leaders with real-time preview synchronization. *(Contributed by [@KarimJerbi](https://github.com/KarimJerbi))*
* **GPU Platform Routing & Hardware Info:** Hardware-aware backend routing (Metal on macOS, OpenGL fallback for legacy hardware), hardware info in About dialog, and dedicated Graphics options tab. *(Contributed by [@KarimJerbi](https://github.com/KarimJerbi))*

---

## [v2026.40 / v2026.40.1] - 2026-10-05 *(v2026.40.1 replaced pulled v2026.40)*

> **Summary:** Major release for release week 2026.40 (replacing the pulled `v2026.40` release). Introduces the interactive `FIELD` evaluation command and dialog, full `ATTDEF` attribute definition workflow parity, a redesigned tabbed Blocks palette with drag-and-drop insertion, multiscale pyramidal DeepZoom tiling & Set-of-Marks visual ID stamping for MCP vision tools, DWF/DGN and point cloud underlay support, dynamic input control (`DYNMODE`), script engine upgrades (`.scr`), TrueType embedded font PDF export, and smooth exponential zoom navigation. Incorporates immediate stability hotfixes for instant layer visibility toggling without CPU re-tessellation, 3D cylinder height input validation, load-time `BLOCK`/`ENDBLK` sentinel recovery, and MCP server request lifecycle & cancellation hardening.

### 🌟 Key Highlights
* **Instant Layer Visibility Toggling:** Toggle visibility states directly on GPU batches without triggering CPU re-tessellation passes. *(Contributed by [@HakanSeven12](https://github.com/HakanSeven12))*
* **`FIELD` Evaluation System & Dialog:** Real-time text/MText field evaluation, table formulas, block placeholders, and plot-time updates. *(Contributed by [@ramox81](https://github.com/ramox81))*
* **Attribute Definition (`ATTDEF`) Parity:** Complete `ATTDEF`/`-ATTDEF` dialogs, tag visibility management, and ribbon integration. *(Contributed by [@ramox81](https://github.com/ramox81))*
* **Blocks Palette Overhaul:** Redesigned Blocks palette with categorized tabs (Current Drawing, Recent, Favorites) and drag-and-drop insertion. *(Contributed by [@ramox81](https://github.com/ramox81))*
* **MCP Multiscale Pyramidal Tiling (DeepZoom):** On-demand cached multi-resolution pyramid tiling protocol (`manifest.json` and `tile/{level}/{x}/{y}`) allowing LLM vision agents to inspect dense drawings without exceeding token budgets. *(Contributed by [@KarimJerbi](https://github.com/KarimJerbi))*
* **Set-of-Marks Visual Grounding & Vision ID Stamp:** High-contrast numbered visual ID badge stamps on entity centroids in viewport captures with bidirectional grounding manifests mapping tags to handles and world bounds. *(Contributed by [@KarimJerbi](https://github.com/KarimJerbi))*
* **Visual Differential Streaming & Spatial CRS:** Standardized WCS spatial metadata under `_spatial` and visual diff engine (`compute_visual_diff`) with dirty region cropping (`diff_mode: crop`). *(Contributed by [@KarimJerbi](https://github.com/KarimJerbi))*
* **Drawing Load Sentinel Recovery:** Materialized missing `BLOCK`/`ENDBLK` sentinels on load, preventing crashes and corrupt database states. *(Contributed by [@KarimJerbi](https://github.com/KarimJerbi))*
* **PDF TrueType Font Embedding:** Subset TrueType font embedding directly in vector PDF export. *(Contributed by [@Chrisyeh1983](https://github.com/Chrisyeh1983))*

---

## [v2026.39] - 2026-09-27

> **Summary:** Milestone release featuring the initial Python Host Model plugin architecture, full dimensional and geometric parametric constraint parity (Linear, Aligned, Angular, Radial, Diameter), interactive Block Definition (`BLOCK`/`BMAKE`) and Write Block (`WBLOCK`) dialogs, command-line autocomplete execution on Enter, the `XCLIP` boundary clipping tool, redesigned PDF/XREF underlay integration panels, interactive plugin command previews, trackpad gesture navigation (pan and pinch-to-zoom), major rendering & tessellation performance optimizations, and robust metric drawing template defaults.

### 🌟 Key Highlights
* **Block Definition (`BLOCK`/`BMAKE`) & WBLOCK Dialogs:** Interactive block creation dialogs with on-screen sequencing, base point coordinate pickers, unit settings, and external file block export. *(Contributed by [@KarimJerbi](https://github.com/KarimJerbi))*
* **Command-Line Autocomplete & Architecture Modularization:** Pressing Enter executes highlighted autocomplete suggestions immediately. Modularized monolithic 11.5k-line command driver into clean domain modules. *(Contributed by [@KarimJerbi](https://github.com/KarimJerbi))*
* **Python Host Model & Plugin Architecture:** Foundational embedded Python runtime host with CAD entity data structures and automation APIs. *(Contributed by [@felixriestra](https://github.com/felixriestra))*
* **Parametric Constraints Parity:** Complete geometric and dimensional constraint toolsets (Linear, Aligned, Angular, Radial, Diameter). *(Contributed by [@ramox81](https://github.com/ramox81))*
* **Tessellation & Pipeline Performance:** Optimized polyline arc tessellation sampling, bypassed wide fills on thin polylines, memoized constraint glyphs, and capped selection grips at 4096. *(Contributed by [@KarimJerbi](https://github.com/KarimJerbi))*
* **Boundary Clipping (`XCLIP`):** Polygonal and rectangular clipping boundaries for external references and block inserts. *(Contributed by [@ramox81](https://github.com/ramox81))*
* **Trackpad Navigation Gestures:** Smooth two-finger panning and pinch-to-zoom gestures. *(Contributed by [@swit33](https://github.com/swit33))*

---

## [v2026.38] - 2026-09-20

> **Summary:** Massive foundational release bringing the geometric 2D constraint engine (Horizontal, Vertical, Concentric, Smooth, Symmetric, Equal, Fixed, Autoconstrain), complete External References (XREF) Manager overhaul, independent 3D object-snap engine with 22.7x tracking speedup, modernized `DSETTINGS` dialog, `ALIASEDIT` command alias manager, associative paper space viewport dimensions, 3Dconnexion SpaceMouse navigation on Windows, comprehensive Windows printing & CTB routing, context right-click menus, and 3D format fixes (STEP/OBJ).

### 🌟 Key Highlights
* **External References (XREF) Manager Overhaul:** Docked palette with tree/list views, resizable columns, status detection (loaded, unloaded, stale, orphaned), detach/reload/bind/path ops, and split toolbar. *(Contributed by [@KarimJerbi](https://github.com/KarimJerbi))*
* **Independent 3D Object Snap System & Performance:** 3D OSNAP engine supporting 6 distinct modes, coupled with a 22.7x broadphase and tangent gating speedup in cursor snap tracking. *(Contributed by [@KarimJerbi](https://github.com/KarimJerbi))*
* **Drafting Settings (`DSETTINGS`) & `ALIASEDIT` Modernization:** Modern tabbed `DSETTINGS` dialog with editable grid/snap spacing, and full shortcut-editor parity in `ALIASEDIT`. *(Contributed by [@KarimJerbi](https://github.com/KarimJerbi))*
* **Geometric Parametric Constraints Engine:** 2D constraint engine with `AUTOCONSTRAIN` and the interactive `CONSTRAINTBAR`. *(Contributed by [@ramox81](https://github.com/ramox81))*
* **Polyline Arc & Offset Grip Editing:** Interactive radius grip editing for LWPOLYLINE arcs and parallel segment offset grips preserving connected geometry. *(Contributed by [@MarcelP102](https://github.com/MarcelP102))*
* **Fusion Themes & UCS Face/Object Alignment:** Fusion Black and Fusion White visual themes, interactive sketch mode, and direct UCS alignment to solid 3D faces (`UCS FACE`). *(Contributed by [@dasmatus](https://github.com/dasmatus))*
* **Associative Viewport Dimensions:** Associative dimensioning in layout viewports dynamically tied to 3D model geometry. *(Contributed by [@HakanSeven12](https://github.com/HakanSeven12), [@CiberNin](https://github.com/CiberNin), and [@kevin9327](https://github.com/kevin9327))*
* **3Dconnexion SpaceMouse Support:** Native 6-DOF controller navigation support on Windows. *(Contributed by [@HakanSeven12](https://github.com/HakanSeven12))*
* **Windows Plotting & Printing Subsystem:** Reliable DEVMODE queries, custom paper routing, and lenient CTB loading. *(Contributed by [@HakanSeven12](https://github.com/HakanSeven12) and [@CiberNin](https://github.com/CiberNin))*

