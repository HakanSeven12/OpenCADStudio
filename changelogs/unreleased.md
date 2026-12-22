# OpenCADStudio - Unreleased (2026-12-21 to Present)

> **Summary:** Faster chaining of hatch boundary edges while preserving join order; DWG references load when duplicate dependency rows carry the same valid fingerprint; Faster repeat refreshes of the External References palette on large drawing sets; Ctrl+PageUp/PageDown from the numeric keypad with NumLock off switch layouts again; MCP commands and scripts are one undo step each, with fixes for templates, paragraph breaks, paper-space blocks and managed-mode files; multileader bounds include their text; XREF attributes keep their text style; plugin panels no longer drop after many scene updates; Plugin API v83 creates alignments with station equations; dynamic block Stretch actions carry other parameters and fire their chained actions; XREF fading reaches hatches and references inside blocks; a minimized ribbon's tool area stays open under a panel slide-out; the ribbon and menu name the orthographic views with their view names; the MTEXT editor pastes a copied line any number of times; menus stay put when a submenu opens; text style lists leave out shape files; recent documents without a preview show their file type; surface edits work on imported surfaces.

## Hatch boundaries

Hatches with long edge lists could take extra time to prepare. The renderer now skips edges that cannot improve the current match and stops at the first exact join. On a synthetic 4,096-edge boundary, median chaining time fell from 14.27 ms to 0.14 ms in order and from 14.68 ms to 5.51 ms after shuffling. The resulting points and directions matched on 1,000 generated inputs. Regression tests cover ties, reversals, gaps and empty edges.

## DWG references

An attachment could appear in the reference list without its geometry when more than one FileDepList entry identified the same drawing. Matching valid fingerprints are now accepted. Tests with a generated DWG verify loading and reloading, the warning for a different drawing, and preservation of existing geometry when a duplicate has a conflicting, missing or malformed fingerprint.

## Image detail in model space and on sheets

Each visible plan viewport can now show its own sharp area of a large image, including images in nested drawing references. On desktop, the image follows the placement of each insert and the physical scale of the visible part of the sheet. Zooming in on one detail leaves other viewports free to show different parts of the picture. Displaying an XREF keeps the image path resolved from its source drawing. Binding still uses the destination definition.

Verified on Windows with a large local drawing, nested references and 11 tiled TIFFs. The region reader recognized all 11 automatically. For comparison, the baseline (`56a37e58`) needed the same files linked in memory. After the view settled, both test viewports had separate detail crops, up from zero. On a repeat run, the six sheet refresh calls and result handling took 46.45 ms before and 47.42 ms after. Worker time rose from 6.80 ms to 64.50 ms to supply the extra detail. A small pan within the retained area and a stationary view triggered no new reads. Selection, snapping, grip previews, cancellation and completion passed in the model, on a sheet and inside an active viewport.

## External References

Editing a drawing with the palette open could trigger a reread of every referenced drawing after the scan cache reached 64 entries. OCS now evicts individual old scans and rechecks file stamps before reuse. With 65 synthetic DWG references, median list refresh time fell from 95.69 ms to 2.79 ms and repeat reads fell from 65 to zero. Changing one file caused one reread. Tests also cover missing and reappearing nested drawings.

## Keyboard shortcuts

With NumLock off, the keypad 9 and 3 keys are PageUp and PageDown again, so Ctrl with them switches to the previous or next layout (#5327). With NumLock on, Ctrl with a keypad digit is still the digit's shortcut (#5046).

## Automation (MCP)

A `command` call with handles is one undo step again: when nothing was selected beforehand, undo used to take back nothing and then the operation before (#5328). `script_run` keeps all of its lines in its one step. `new` with a template opens a drawing of its own instead of replacing the open file and keeping its edit lock (#5329). A newline or `\P` in a `text_replace` replacement is a paragraph break (#5331). `blocks` takes `layout` and lists paper-space inserts (#5332). Managed mode reads `entities_file` and `records_file` from the work folder and checks them like inline definitions (#5333). `records` warns about an unknown path, batch steps report what `entities_create` added, the bridge no longer logs a `plugin_commands` error after `new`, and a document's title follows its opened file (#5334). `sysvar` reads and sets `LAYOUTCREATEVIEWPORT`, `layout_create` takes `viewport`, `response_detail: summary` works for single operations, `block_import` runs on a background document, `save_verified` can be a batch step and `entities_create` takes `linetype_scale` (#5335).

## Drawing data

A multileader's bounds include its text, so block `local_bounds` cover leader text (#5330). Attributes of a block reference inside an attached drawing keep their text style, layer and linetype, and a dimension style's text style is renamed with the reference (#5338).

## Plugins

A panel plugin that republishes its scene no longer gets disconnected after about 10,000 scene elements in all: the decode budget is per message again (#5336). Plugin API v83 adds `CivilAlignmentCreateWithEquations`, an alignment with station equations in one undo step (#5341). A plugin thread that waits for each answer now gets its requests served in the same turn instead of one per 100 ms, so a background export or import in a plugin finishes many times sooner.

## Dynamic blocks

A Stretch action's selection can now take other parameters (point, linear and flip), by their markers, the selection window or `Parameter "name"`, as chained-action tutorials do. A carried parameter with Chain Actions set runs its own actions with the movement the Stretch gave it (#5344).

## References and interface

XDWGFADECTL now fades the hatches of an attached drawing and a reference attached inside a block of the host drawing, as it fades the reference's lines (#4793). With the ribbon minimized to tabs, a panel's slide-out keeps the tool area it opens from (#5324). The ribbon's Top, Front and Right tools and the menu bar's 3D Views entries take the view names, so a language can word them apart from margins and buttons (PR #5342).

## Text, menus and Start page

Text copied in the MTEXT editor and pasted back at the end of the text, a line with its break, no longer goes one formatting group deeper with every paste; the ninth paste was refused at the nesting limit (#5354). A submenu opened near the bottom of a long right-click menu no longer moves the whole menu up to stay on screen (#5355). The MTEXT editor's Style list and the table and dimension style dialogs no longer list the unnamed shape-file style loaded for complex linetypes (#5356). A recent document without a preview shows a larger icon with a badge naming its file type (#5353).

## Surfaces

SURFACEADDPOINT, SURFACEDELETEPOINT, SURFACESWAPEDGE and SURFACERAISE work on a surface imported from LandXML, made from stored triangles or copied: the rebuild starts from its stored triangles and applies the edits on top (#5340).

## Updates and loading

Install Update downloads in the background: the window stays usable, the notice shows a progress bar and the result, and the status bar carries the percentage once the notice is closed. A new release is offered two hours after it is published instead of one. The web app's loading screen shows how much of the program has arrived, also for returning visitors after an update.
