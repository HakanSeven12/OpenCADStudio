# OpenCADStudio - Unreleased (2026-12-21 to Present)

> **Summary:** Grips respond faster on the first move in an active plan viewport by reusing unchanged parts of large references and skipping distant nested blocks. Sheet grips skip unnecessary model work. Faster chaining of hatch boundary edges while preserving join order; DWG references load when duplicate dependency rows carry the same valid fingerprint; Faster repeat refreshes of the External References palette on large drawing sets; Ctrl+PageUp/PageDown from the numeric keypad with NumLock off switch layouts again; MCP commands and scripts are one undo step each, with fixes for templates, paragraph breaks, paper-space blocks and managed-mode files; multileader bounds include their text; XREF attributes keep their text style; plugin panels no longer drop after many scene updates; Plugin API v83 creates alignments with station equations; dynamic block Stretch actions carry other parameters and fire their chained actions; XREF fading reaches hatches and references inside blocks; a minimized ribbon's tool area stays open under a panel slide-out; the ribbon and menu name the orthographic views with their view names; the pallet strip shows names again when set to show them; the MTEXT editor pastes a copied line any number of times; menus stay put when a submenu opens; text style lists leave out shape files; recent documents without a preview show their file type; surface edits work on imported surfaces; a plugin can ask for the default save format of new drawings; every new drawing has a fingerprint of its own; Elevation Colors adds mountain, depth, mountain-and-depth at a water level, and a blue-to-yellow scheme for color-blind eyes.

## Grip editing on large drawings with external references

### Reusing unchanged geometry inside large references

The first grip move in an active plan viewport now reuses the unchanged parts of large references when the viewport has a different annotation scale or visibility setting. OCS rebuilds the groups that may change and preserves the original member order. Snap geometry stays separate from display geometry. The snap search can also skip distant nested blocks when the bounds cover every snap feature. Arrays, attached attributes, clipped inserts and uncertain bounds keep the regular checks.

We compared #5425 at `a2e303c9` (including `e3c6a7c3` and #5588) with this change on the same Windows machine. Both builds used `74230393` as the upstream base. The private site plan had about 1.68 million entities. Each run loaded 89 of 90 references and resolved 11 linked TIFF orthophotos. The drawing has one sheet. A temporary floating viewport (VP) was present before model hit testing warmed up, or was created after the model and sheet tests. In the new VP columns the sheet itself was tested before adding the viewport.

Times cover CPU-side pointer handling with profiling off, eight Rayon threads, optimized libraries and an unoptimized application shell. They exclude image decoding and frame presentation. Each run measured the first move, the first move after Escape and reselection, and the upper median of twelve subsequent moves. The sample is small. Every cell lists both runs. For the existing viewport the execution order was before, after, after, before. For the new viewport we ran two before/after pairs.

| Pointer handling (ms) | Existing VP, before | Existing VP, after | New VP, before | New VP, after |
| --- | ---: | ---: | ---: | ---: |
| Model, first move | 47.79 / 32.04 | 31.36 / 31.17 | 32.10 / 32.19 | 31.53 / 30.99 |
| Model, reselect after Escape | 32.42 / 30.30 | 31.97 / 29.92 | 30.03 / 31.49 | 32.48 / 30.31 |
| Model, later moves | 41.98 / 42.07 | 41.63 / 41.39 | 41.33 / 42.51 | 42.94 / 42.45 |
| Sheet, first move | 33.05 / 30.51 | 35.88 / 29.86 | 172.18 / 177.35 | 182.95 / 177.01 |
| Sheet, reselect after Escape | 0.43 / 0.36 | 0.55 / 0.37 | 145.42 / 150.42 | 156.47 / 146.88 |
| Sheet, later moves | 0.11 / 0.09 | 0.13 / 0.10 | 0.09 / 0.08 | 0.09 / 0.11 |
| Active viewport, first move | 2819.28 / 2820.90 | 870.26 / 808.21 | 2560.25 / 2820.14 | 823.59 / 916.25 |
| Active viewport, reselect after Escape | 17.04 / 18.48 | 17.13 / 16.51 | 16.59 / 16.37 | 16.27 / 18.15 |
| Active viewport, later moves | 18.40 / 17.76 | 18.33 / 17.80 | 17.76 / 17.88 | 17.76 / 18.11 |

The mean first move fell from 2.82 to 0.84 seconds in the existing viewport (70% less time) and from 2.69 to 0.87 seconds in the new viewport (68% less time). Later viewport moves stayed near 18 ms. Model first moves after the change ranged from 30.99 to 31.53 ms. The sheet itself was slightly slower on average, by 1.09 ms with the viewport present and 5.22 ms before adding it. In the latter case one pair was slower by 10.77 ms and the other faster by 0.34 ms. Neither sheet result establishes a consistent speedup.

In separate profiled runs with the existing viewport, preparing block definitions fell from 2,008 to 687 ms and building the local geometry from 764 to 155 ms. The largest reference required rebuilding 2,178 of 106,715 groups of eight source members. Both versions processed 93 scale-sensitive definitions and returned 80 snap candidates. The new viewport also returned 80 in both builds. On the sheet before viewport creation, sorting took about 28 ms in both builds. After reselection, updating resident geometry took 146 and 150 ms respectively.

The earlier 1,041.54 ms first model move did not recur. Its cause remains unknown. In a separate 52.93 ms model event, collecting candidates took 12.00 ms, snapping against the drawing took 17.21 ms and the second pass including the original grip geometry took 12.54 ms. Alternating intersection snaps on and off gave similar medians after reselection (30.11 and 30.33 ms, six samples each). With profiling enabled, grip moves lasting at least 50 ms now report these stages separately.

All 1,760 enabled renderer tests and 666 focused application tests passed. New coverage compares hidden and restored annotations with a full rebuild, checks invalidation and verifies nested snap bounds. The architecture check found no upward dependencies.

In each space the test selected a temporary line, snapped to another endpoint with object tracking enabled, checked six preview moves per edit, cancelled with Escape, then repeated and committed. It verified restoration and the final coordinates. A separate diagnostic run also decoded a 512 × 512 region from each of the 11 orthophotos into memory. The drawing, images, local test harness and raw logs stayed private.

A separate MOVE/COPY comparison reproduced the large-coordinate preview issue tracked in #5385 with identical errors before and after this change. It is independent of grip previews.

### First movement in a plan viewport

After working in the model, the first grip move in an active viewport can reuse current model block definitions. A different annotation scale or visibility setting only requires rebuilding blocks containing scale-sensitive members. Moving past the previous snap area can reuse those updated definitions. Viewport-specific layer styles and sheet colours stay separate. Creating a viewport on an existing layer through `viewport_create` also preserves the model definitions.

We tested #5425 (`3b7ec56b`) on Windows before and after this optimization. Both builds used `74230393`, including #5588. The same private site plan had about 1.68 million entities. Each run loaded 89 of 90 references. The harness resolved the paths to 11 linked TIFF orthophotos in memory. The test used the only sheet in the drawing and a temporary floating viewport (VP). It either created the viewport before warming model hit testing (existing VP) or added it after testing the model and sheet (new VP). It selected a temporary line in each space, snapped a grip to another endpoint with object snap tracking enabled, checked six preview moves per edit, cancelled with Escape, then reselected and committed the edit. It verified the restored and committed geometry.

| Pointer handling (ms) | New VP, before | New VP, after | Existing VP, before | Existing VP, after |
| --- | ---: | ---: | ---: | ---: |
| Model, first move | 60.99 | 55.66 | 54.34 / 53.48 / 36.12 | 59.11 / 1041.54 / 31.68 |
| Model, reselect after Escape | 38.48 | 32.06 | 32.92 / 33.98 / 32.26 | 34.45 / 32.17 / 29.21 |
| Model, later moves | 47.46 | 43.04 | 45.33 / 45.36 / 51.39 | 60.92 / 53.47 / 43.04 |
| Sheet, first move | 224.45 | 214.24 | 33.61 / 42.84 / 42.52 | 50.74 / 40.60 / 32.03 |
| Sheet, reselect after Escape | 178.28 | 178.07 | 0.39 / 0.63 / 0.43 | 0.47 / 0.37 / 0.37 |
| Sheet, later moves | 0.12 | 0.09 | 0.10 / 0.12 / 0.11 | 0.13 / 0.10 / 0.09 |
| Active viewport, first move | 7905.61 | 3422.13 | 7619.34 / 7607.22 / 7724.55 | 3492.22 / 4193.61 / 2704.34 |
| Active viewport, reselect after Escape | 16.89 | 17.80 | 17.43 / 19.08 / 19.83 | 24.74 / 19.53 / 21.18 |
| Active viewport, later moves | 18.74 | 18.76 | 20.26 / 27.92 / 20.61 | 21.00 / 22.56 / 17.92 |

These are CPU-side pointer handling times with profiling disabled. The new VP columns show one run each. For the existing VP, slashes separate three runs per build. We reversed the order for the middle pair. The first move and reselection are single events per run. Later moves use the upper median of twelve events. Timings exclude image decoding and frame presentation.

The first move took 57% less time in the new viewport and 54% less time by median in the existing viewport. It still took several seconds. The existing viewport runs showed higher medians in model space. The first model move went from 53.48 to 59.11 ms and later moves from 45.36 to 53.47 ms. One first model move took 1,041.54 ms after the change. It did not recur in the last pair and its cause is unknown. Sheet and subsequent viewport timings also varied. No Rust compiler was observed in the load samples for the unprofiled runs.

In separate profiled runs, block preparation went from 7.43 s to 3.15 s for the viewport added later and from 6.32 s to 3.34 s for the viewport present at warmup. Both cases rebuilt 93 scale-sensitive definitions out of 19,900 and returned the same count of 80 snap candidates.

All 1,757 enabled renderer tests and 666 focused application tests passed on Windows. The tests cover reuse across snap windows, off-scale annotations, frozen layers, viewport overrides, edited blocks, viewport creation and grip clicks. The architecture check found no upward dependencies.

### Earlier grip changes in #5425 and #5423

Moving a grip in a newly activated plan viewport can now search nearby nested references without preparing the full model for display. A sheet containing only ordinary linework and viewport borders skips the model's block definitions. When geometry is already available, a drag can reuse a small set of expanded inserts. Each move still checks the current snap aperture, point rows and excluded objects. Cancelling or committing the edit releases the drag cache.

The combined change includes the resident wire bounds from `0d903af3`, viewport and sheet handling from `f7d0b024` and drag reuse from `e6f7b211`. We tested these last two revisions separately and together on `eff80b17`. The Windows tests used one drawing with about 1.68 million entities. Each run loaded 89 of 90 references and resolved the paths of 11 TIFF orthophotos in memory.

| CPU time (ms) | Drag reuse alone | Viewport and sheet changes alone | Combined |
| --- | ---: | ---: | ---: |
| Model, first move | 42.03–60.19 | 30.89–43.22 | 32.69–32.98 |
| Model, reselect after Escape | 41.67–42.13 | 30.64–33.01 | 31.89–33.86 |
| Model, later moves | 41.87–42.26 | 46.41–46.51 | 42.57–43.76 |
| Sheet, first move | 5030.29–5762.17 | 183.67–197.38 | 181.59–186.28 |
| Sheet, reselect after Escape | 150.53–159.73 | 144.86–148.85 | 153.56–221.20 |
| Sheet, later moves | 0.09 | 0.08–0.09 | 0.09–0.13 |
| Active viewport, first move | 43942.95–44745.66 | 7160.49–7633.77 | 7940.10–8236.57 |
| Active viewport, reselect after Escape | 66.45–69.22 | 16.80–17.40 | 16.30–17.17 |
| Active viewport, later moves | 41.89–42.30 | 17.83–19.07 | 17.54–17.95 |

Each column covers two runs in opposite test orders. The later-move values are the upper medians of 12 events per run. Timings cover pointer handling and exclude raster decoding and frame presentation. During sustained dragging in the model, the combined build took less time per move than `f7d0b024` alone. Its first viewport move took longer in this sample, with several seconds spent preparing blocks. Tests checked selection, endpoint snapping with tracking enabled, preview, restoration after Escape and exact committed geometry in model space, on the existing sheet and in a temporary floating viewport.

After integrating `e9d52f4d`, the same test passed again. The first movement took 31.94 ms in the model, 179.67 ms on the sheet and 7.17 s in the viewport. The first movement after reselection in the viewport took 17.33 ms. All 1,752 enabled renderer tests and 633 focused application tests passed on Windows. The architecture check found no upward dependencies.

## Drawing views

A view of a model with thousands of faces no longer stops the window. `VIEWBASE`, `VIEWPROJ`, `VIEWSECTION`, `VIEWDETAIL` and `VIEWUPDATE` work their views out on a thread, and so does the update when a layout opens. The drawing changes once the views are ready, as one undo step. Esc, another command, UNDO or closing the drawing cancels them; a newer update replaces the one that runs. Scripts, automation and plots still get their views before they go on.

## Hatch boundaries

Hatches with long edge lists could take extra time to prepare. The renderer now skips edges that cannot improve the current match and stops at the first exact join. On a synthetic 4,096-edge boundary, median chaining time fell from 14.27 ms to 0.14 ms in order and from 14.68 ms to 5.51 ms after shuffling. The resulting points and directions matched on 1,000 generated inputs. Regression tests cover ties, reversals, gaps and empty edges.

## DWG references

An attachment could appear in the reference list without its geometry when more than one FileDepList entry identified the same drawing. Matching valid fingerprints are now accepted. Tests with a generated DWG verify loading and reloading, the warning for a different drawing, and preservation of existing geometry when a duplicate has a conflicting, missing or malformed fingerprint.

## External References

Editing a drawing with the palette open could trigger a reread of every referenced drawing after the scan cache reached 64 entries. OCS now evicts individual old scans and rechecks file stamps before reuse. With 65 synthetic DWG references, median list refresh time fell from 95.69 ms to 2.79 ms and repeat reads fell from 65 to zero. Changing one file caused one reread. Tests also cover missing and reappearing nested drawings.

## Keyboard shortcuts

With NumLock off, the keypad 9 and 3 keys are PageUp and PageDown again, so Ctrl with them switches to the previous or next layout (#5327). With NumLock on, Ctrl with a keypad digit is still the digit's shortcut (#5046).

## Automation (MCP)

A `command` call with handles is one undo step again: when nothing was selected beforehand, undo used to take back nothing and then the operation before (#5328). `script_run` keeps all of its lines in its one step. `new` with a template opens a drawing of its own instead of replacing the open file and keeping its edit lock (#5329). A newline or `\P` in a `text_replace` replacement is a paragraph break (#5331). `blocks` takes `layout` and lists paper-space inserts (#5332). Managed mode reads `entities_file` and `records_file` from the work folder and checks them like inline definitions (#5333). `records` warns about an unknown path, batch steps report what `entities_create` added, the bridge no longer logs a `plugin_commands` error after `new`, and a document's title follows its opened file (#5334). `sysvar` reads and sets `LAYOUTCREATEVIEWPORT`, `layout_create` takes `viewport`, `response_detail: summary` works for single operations, `block_import` runs on a background document, `save_verified` can be a batch step and `entities_create` takes `linetype_scale` (#5335).

## Drawing data

A multileader's bounds include its text, so block `local_bounds` cover leader text (#5330). Attributes of a block reference inside an attached drawing keep their text style, layer and linetype, and a dimension style's text style is renamed with the reference (#5338). Every new drawing gets its own `$FINGERPRINTGUID`, also one started from a template and a New Sheet made from one; opening a file and Save As keep the one it has (#5431).

## Plugins

A panel plugin that republishes its scene no longer gets disconnected after about 10,000 scene elements in all: the decode budget is per message again (#5336). Plugin API v83 adds `CivilAlignmentCreateWithEquations`, an alignment with station equations in one undo step (#5341). A plugin thread that waits for each answer now gets its requests served in the same turn instead of one per 100 ms, so a background export or import in a plugin finishes many times sooner. A plugin can ask for the format new drawings are first saved in, with `default_save_format` in its `plugin.toml`; Options names the plugin that asked, and a format picked there always comes first (#5431). A start removes the plugin copies that a crashed or killed run left in the temp folder (`ocs-plugin-shadow`); they stayed there for good.

## Dynamic blocks

A Stretch action's selection can now take other parameters (point, linear and flip), by their markers, the selection window or `Parameter "name"`, as chained-action tutorials do. A carried parameter with Chain Actions set runs its own actions with the movement the Stretch gave it (#5344).

## References and interface

XDWGFADECTL now fades the hatches of an attached drawing and a reference attached inside a block of the host drawing, as it fades the reference's lines (#4793). With the ribbon minimized to tabs, a panel's slide-out keeps the tool area it opens from (#5324). The ribbon's Top, Front and Right tools and the menu bar's 3D Views entries take the view names, so a language can word them apart from margins and buttons (PR #5342). With the pallet strip set to Icons and names or Names only, the tabs show their names again; only the icons were drawn.

## Text, menus and Start page

Text copied in the MTEXT editor and pasted back at the end of the text, a line with its break, no longer goes one formatting group deeper with every paste; the ninth paste was refused at the nesting limit (#5354). A submenu opened near the bottom of a long right-click menu no longer moves the whole menu up to stay on screen (#5355). The MTEXT editor's Style list and the table and dimension style dialogs no longer list the unnamed shape-file style loaded for complex linetypes (#5356). A recent document without a preview shows a larger icon with a badge naming its file type (#5353). In a drawing with very many texts, changing, moving, adding or erasing a text, and undoing it, no longer rebuilds and uploads the glyphs of all of them: only the chunk of text it lies in is made again. Text under a hatch shows whole right after HATCHTOBACK; parts of it stayed hidden until the next text edit.

## Surfaces

SURFACEADDPOINT, SURFACEDELETEPOINT, SURFACESWAPEDGE and SURFACERAISE work on a surface imported from LandXML, made from stored triangles or copied: the rebuild starts from its stored triangles and applies the edits on top (#5340).

## Updates and loading

Install Update downloads in the background: the window stays usable, the notice shows a progress bar and the result, and the status bar carries the percentage once the notice is closed. A new release is offered two hours after it is published instead of one. The web app's loading screen shows how much of the program has arrived, also for returning visitors after an update.

## Surface elevation colors

`SURFACEELEVATIONS` has four more color schemes (#5111). **Mountain** runs from green low through yellow to orange high, and **Depth** from dark blue at the deepest through lighter blues to white. **Mountain and depth** colors below a typed water level with the depth colors and above it with the mountain colors; the change lies exactly on the level with any number or height of ranges and with fading, and the line takes it as `ZERO <elevation>`. **Blue to yellow** grows evenly lighter from dark blue to yellow, so it reads the same for eyes that mix up red and green. The four earlier schemes give the same colors as before.
