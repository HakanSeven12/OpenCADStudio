# IFC floor plans and references

IFC preparation and projection come from the Git-pinned `bim-drawing-ifc` and
`bim-drawing` crates in [open-bim-drawing](https://github.com/OpenAEC-Foundation/open-bim-drawing),
at immutable main commit `0d2fc6999b4a003f6f028332c9f51f77e48f4e61`.
OCS's `ocs_ifc` adapter materializes millimetre CAD lines, layers and IFC XDATA.
OCS owns document persistence, handles, dimensions, undo and synchronization UI.
No IFCCAD intermediate document is required for IFC2PLAN or an IFC XREF.

IFClite prepares the model once. Storey elevation, cut offset and viewing depth
then select a projection without repeating geometry preparation. Depth selection
conservatively excludes whole prepared objects; it is not selective tessellation
or a filter solely on IFC storey membership.

## Drawing methods and the XREF panel

New IFC2PLAN drawings and IFC references use `ProjectionProfile::Current`
(`bim-drawing:downward-plan/4`). This keeps object-scoped adjacency and adds
view-dependent mesh silhouettes and point-depth triangle-grid visibility.
Visibility transitions remain sampled, not an exact hidden-line proof. Cut regions
and architectural join rules remain outside this change.

Tracked /3 references retain their saved snapshot as the comparison baseline and
regenerate with /4 on reload, without another legacy-method choice. The /3
generator is not retained. Only qualified correspondences keep their source keys;
newly visible, split or reclassified strokes receive fresh keys.

Existing references retain their saved method on ordinary opening. An explicit
XRELOAD of an old reference with no recorded choice leaves it unchanged and
directs the user to **External References**. Its loaded status also indicates
that a choice is needed. The command area reports information; it does not ask
the user to choose a method.

Select the IFC row and use the IFC drawing section below the normal file
properties in **Details**. The user can keep the earlier method or use the new
method. The saved method and draft choice appear while the source is being
checked; **Apply and reload** waits for that check. Applying successfully saves
the choice with this reference and the drawing, in the same undo operation as
the reload. Cancelling or failure does not save a new choice. An earlier-method
choice can later be changed to the new method. A tracked reference cannot be
downgraded to the old method.

Later XRELOAD operations use the saved choice without asking again. Healthy
current references use the normal reload controls and show no redundant method
row or Apply button. Their version and comparison metadata remain in storage.
The legacy `IFCXREFRELOADV2` alias honors the same choice policy; it is not a
hidden way around the normal XRELOAD workflow.

Usable geometry warnings do not prevent selecting the new method. The pane
shows a short warning and expandable technical details, distinguishing warnings
saved with the displayed drawing from the source inspected for a pending reload.
Warnings can prevent reliable line matching; they do not prove source deletion.
Invalid STEP, malformed geometry, invalid units, corrupt saved packets and stale
source/drawing guards still fail without replacing the accepted state.

## Line correspondence and dimensions

OCS records the actual final CAD strokes, their full source/object attribution,
source handles, generation context, coverage and available source-feature
evidence. The core compares these records; OCS applies handle decisions to CAD.
This does not assign a persistent UUID to every projected line.

The bounded `source-features/1` policy supports mutually unique unchanged visible
strokes, translation backed by matching complete translation-normalized 3D
shape evidence, and restricted deformation of proven complete boxes. It does
not infer arbitrary shape edits or match by nearest location. Source scope,
object identity, contributors, supported view/materialization settings and
qualification must agree. Endpoint tolerance is 1 micrometre. Without feature
evidence, only the unchanged-stroke rule is available. Split/merge, ambiguous
identities and uncertain support do not acquire guessed correspondence.

Qualified endpoint and midpoint associations can follow retained source lines,
including supported source moves/extensions and movement of the XREF INSERT.
Endpoint orientation is preserved. Fresh handles are collision-checked, disjoint
from frozen legacy namespaces, and never recycle retired handles.

If any bound point of a dimension cannot be resolved, the whole dimension keeps
its last accepted points and displayed value. It is not partly updated into a
plausible but incorrect value. The XREF pane reports affected dimensions and can
select them or start **DIMREASSOCIATE**. Explicit endpoint/midpoint snaps to the
IFC XREF support repairing model-space linear/aligned dimensions. A repair is
undoable. Unsupported snaps may need repair again after a later reload.
Automatic text positions refresh when the dimension actually changes; manual
text placement and unchanged cached appearance retain their existing policy.

Both algorithm changes and a revised IFC model use this comparison path.
Usable preparation-warning results can regenerate with fresh handles and visible
warnings, leaving unproven bindings unresolved. A topology-partial or failed
projection cannot replace an accepted XREF, its snapshot or its attachments. Globally unlocalized geometry
failures conservatively prevent automatic reuse. More general physical-feature
tracking or interactive conflict resolution is not implemented.

## Storage and compatibility

| Saved `OPENAEC_IFC_XREF` tag | Meaning |
| --- | --- |
| `v1` | Frozen `OcsLegacyV1`, complete scene and historical key namespace |
| `v2` | Frozen `SharedV2`, conservative depth range |
| `tracked-v1` | Explicit profile, persistent block-scoped token and saved comparison packet |

The `tracked-v1` tag names the reference storage contract, not projection
algorithm version 1. Packet schema, generation semantics, comparison policy,
crate versions and DWG/DXF format versions are separate identifiers.

The named-object dictionary `OPENAEC_IFC_XREF_CONTINUITY` stores a block-bound
packet in ordered UTF-8-safe XRecord chunks. Readers support packet schemas 1,
2, 3 and 4; current writers use schema 4 for feature evidence and bounded saved
diagnostics. Schemas 1-3 describe output/snapshot contract 1 and generations /2 or
/3; schema 4 describes output/snapshot contract 2 and generation /4. Unknown or
mixed combinations are rejected. The actual accepted /3 or /4 generation is
stored separately from the current engine selector. Older packets receive no fabricated feature history. The instance
XDATA record `OPENAEC_IFC_XREF_RELOAD` stores the explicit old/current choice.
Conflicting choices among instances are rejected.

Packets survive generated-body stripping for save and XREF unload. Detach removes
the packet within undo. Limits are 64 MiB JSON, 1,000,000 strokes and 4,000,000
issued handles. Malformed chunks, ownership conflicts, unknown critical fields
and nonfinite geometry are rejected. DWG and DXF roundtrips are tested separately.

For the first v2 transition, frozen v2 and the new method are evaluated from the
same frozen current IFC input. Only reproducible old keys and qualified anchors
can be recovered; a missing historical IFC revision cannot be reconstructed.
An explicit v1 transition generates fresh current geometry without claiming
historical v1 correspondence. Frozen v1/v2 remain supported for existing
references; there is no removal date. This is not a commitment to retain every
future algorithm. Older OCS releases cannot regenerate tracked references.

Source bytes/path and relevant drawing/association state are checked again at
Apply. Stale results cannot overwrite another drawing, later edits or newer
IFC bytes. Failed reloads preserve accepted geometry, unload flags and status.
Native and web opening refresh dimensions after resolving successfully loaded
tracked IFC geometry. See the [V4 qualification record](verification/ifc-projection-v4.md)
for this candidate's actual native/web status; older acceptance does not qualify
a newer dependency graph.

## Boundaries

Direct IFC references/imports are covered. IFC slices nested inside another
referenced DWG/DXF remain unsupported by the existing graph reader, which does
not carry the child's INSERT view into IFC dispatch. Missing/duplicate GlobalIds
are diagnosed and cannot become reliable persistent identities by filtering.

The original v1 geometry and hash namespace remain frozen for valid identities.
The short-lived unversioned shared-projection prototype could write a v1 tag
with different geometry; those development references need reattachment. The
compatibility promise concerns released OCS semantics. The prior f32 slab-range
guard remains, including its limit for very thin depths at large elevations.

The IFC **Preview** thumbnail is not implemented here.

## Sections and elevations as drawing views

On a layout, an upright section or elevation can be inserted as a **drawing view**
(`src/app/drawing_view_ifc.rs`). It has the definition of a VIEWBASE view (`OCS_DRAWVIEW`
XDATA on its block reference), with the IFC file, view depth, layer mode and fill setting in
place of solid handles. Its kind is stored as `IFC-BASE`, `IFC-SECTION` and so on: a version
that does not know these views sees a plain block.

VIEWPROJ, VIEWSECTION, VIEWDETAIL, VIEWUPDATE and VIEWUPDATEAUTO work on both sources. Only
the drawing of the lines differs: `ocs_ifc::drawing_view` projects an IFC model upright or
from above; views from below and isometric views are refused. VIEWUPDATE compares the hash of
the file, and lines that correspond keep their handles, so that dimensions on the view follow.
Lines correspond by layer, elements and direction, in order where their number is the same,
and otherwise only where they did not move. The web build does not place or redraw these
views yet.

## Focused qualification

See [executed qualification and remaining gates](verification/ifc-xref-continuity.md).
Useful focused commands, from the smallest build to the largest:

```text
cargo test -p ocs_ifc --locked
cargo test -p ocs_io --locked ifc_
cargo test -p ocs_io --locked compatibility_tests
cargo test -p OpenCADStudio --lib ifc_ --locked --timings
cargo test -p ocs_ui --lib ifc_xref_ --locked --timings
```

- **`ocs_ifc` is an isolated build.** `ocs_ifc::xref` holds the document side of
  a reference: the saved view, the line recipes, the snapshots kept in the
  drawing, the staging of a reload and its commit. Its tests save, reopen and
  stage reloads through the real code and build no renderer, solid modeller or
  window toolkit.
- **`ocs_io` adds the XREF engine**: finding files, merging a read into the
  drawing, relinking dimensions and the reload cache
  (`io::xref::ifc_slice`, which re-exports the document side).
- **The `OpenCADStudio` and `ocs_ui` commands are filters**, not isolated
  builds: they compile the whole application or UI and run only the matching
  tests. Undo and redo live in the application (`src/app/history.rs`), so the
  first of the two is the place that tests a reload together with them.

The compatibility tests use a frozen export of unchanged OCS main `e766db75`
(section blob `52de5264d356fe263ee2567141f8163c55999675`), including moved/opening
geometry, missing/duplicate IDs and UTF-8 BOM. They are not regenerated by the
new implementation. Core fixtures and focused adapter tests precede actual
consumer qualification; they do not replace it.
