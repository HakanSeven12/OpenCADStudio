# OpenCADStudio - Unreleased (2026-12-21 to Present)

> **Summary:** Grip edits reuse nearby geometry in large referenced drawings and skip unnecessary work on sheets and in active plan viewports. Faster chaining of hatch boundary edges while preserving join order; DWG references load when duplicate dependency rows carry the same valid fingerprint; Faster repeat refreshes of the External References palette on large drawing sets; Ctrl+PageUp/PageDown from the numeric keypad with NumLock off switch layouts again; MCP commands and scripts are one undo step each, with fixes for templates, paragraph breaks, paper-space blocks and managed-mode files; multileader bounds include their text; XREF attributes keep their text style; plugin panels no longer drop after many scene updates; Plugin API v83 creates alignments with station equations; dynamic block Stretch actions carry other parameters and fire their chained actions; XREF fading reaches hatches and references inside blocks; a minimized ribbon's tool area stays open under a panel slide-out; the ribbon and menu name the orthographic views with their view names; the pallet strip shows names again when set to show them; the MTEXT editor pastes a copied line any number of times; menus stay put when a submenu opens; text style lists leave out shape files; recent documents without a preview show their file type; surface edits work on imported surfaces; a plugin can ask for the default save format of new drawings; every new drawing has a fingerprint of its own; Elevation Colors adds mountain, depth, mountain-and-depth at a water level, and a blue-to-yellow scheme for color-blind eyes.

## Grip editing on large drawings with external references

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
