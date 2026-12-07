# IFC floor plans and references

IFC preparation and projection are provided by the Git-pinned
`bim-drawing-ifc` and `bim-drawing` crates from
https://github.com/OpenAEC-Foundation/open-bim-drawing.
OCS owns file selection, UI, millimetre CAD materialization, layers, IFC XDATA,
XREF persistence, line handles and dimension associations. It does not own the
cutting, feature-edge or hidden-line algorithms.

An IFC is processed once with IFClite and retained as a prepared model.
Storey elevation plus cut offset and viewing depth select a new projection,
without another geometry pass. New plans conservatively exclude whole objects
outside the requested depth interval after preparation. This is not selective
tessellation and does not filter solely by IFC storey membership.

## Persisted reference versions

| Stored XDATA | Projection | Selection |
| --- | --- | --- |
| `OPENAEC_IFC_XREF`: `v1`, project, storey, cut, depth | Frozen `OcsLegacyV1` in the shared crate | Complete scene |
| `OPENAEC_IFC_XREF`: `v2`, project, storey, cut, depth, `bim-drawing.downward-plan/2` | Frozen `SharedV2` | Conservative depth range |
| `OPENAEC_IFC_XREF`: `tracked-v1`, project, storey, cut, depth, profile, token | Explicit profile 2 or 3, with saved comparison packet | Conservative depth range |

Existing v1 references keep the old f32 subdivision, raster and exact-endpoint
cut precedence. Their metadata and original `ocs-ifc-slice-v1` handle namespace
remain unchanged on save. They are never automatically upgraded to a different
projection profile. Full geometry is intentional for v1: filtering can change
its global edge adjacency and raster sampling grid.

IFC2PLAN and qualified newly attached XREFs select `ObjectScopedV3`. New tracked
XREFs persist their profile and comparison packet explicitly. An unqualified
first attachment retains usable frozen-v2 geometry with a warning instead of
saving an unusable tracked baseline. Ordinary opening of old v2 retains v2;
explicit preview-aware reload can offer the transition described below. Unknown
versions/profiles are not projected under a guessed default. Older OCS releases
cannot regenerate tracked references; use a supporting release after upgrading.

Geometry warnings are retained and displayed; usable returned geometry may be
drawn after a reported CSG failure. This does not repair CSG geometry. Invalid
STEP, refused units/inputs and malformed geometry still fail. Duplicate GlobalIds
are explicitly retained with warnings and snapshot-local projection identities;
they do not become eligible for reliable persistent line correspondence.

The legacy profile supports compatibility, not a general continuity algorithm.
Existing shape-change limitations (for example a new opening splitting a line)
remain explicit unresolved associations, rather than guessed matches.

## Existing boundaries

This migration covers direct IFC slices and imports. IFC slices nested inside
another referenced DWG/DXF remain unsupported by the existing OCS graph reader,
which does not carry the child's INSERT view into IFC dispatch. That limitation
already exists on upstream main; supporting it needs a separate graph/cache
change with per-view projected results and shared source preparation.

GlobalId ambiguity is classified across the source, including representation-free
products, not just emitted lines. For invalid duplicated IDs, safety takes
precedence over unsafe legacy persistent-key eligibility: reload may report
unresolved dimensions rather than guess another object. The legacy geometry and
hash formula/namespace stay frozen for ordinary valid identities. Missing-ID
fallback keys are snapshot-local; cross-revision or cross-target correspondence
is not guaranteed for them.

The short-lived opt-in shared-projection development viewer preceded profile
versioning and could produce shared geometry while tagging an XREF as v1. Such
prototype drawings cannot be unambiguously distinguished from released OCS v1
solely by their view tag; reattach those development references. The v1
compatibility promise concerns released OCS's original projection semantics.

OCS retains its prior f32 slab-range guard even for SharedV2; extremely thin
viewing depths at large local elevations can still be refused. General f64
projection remains available directly through the shared crate.

## Focused qualification

`cargo test -p ocs_ifc --locked` exercises IFC-to-CAD materialization without building the app's windowing, GPU or solid-modelling dependencies; `cargo test -p ocs_io --locked ifc_` adds the XREF import and reload.
`cargo test -p ocs_io --locked compatibility_tests` compares exact legacy CAD
endpoint bits and XREF handles with a frozen export from unchanged OCS main
e766db75 (section blob 52de5264d356fe263ee2567141f8163c55999675).
The fixture includes unchanged/moved/opening geometry, missing/duplicate IDs,
and a UTF-8 BOM. It is not generated with the new projection implementation.

`cargo test --lib --locked io_tests::xref_ifc_probe -- --test-threads=1` exercises
host dimension associations, moved-wall reload and DWG/DXF save/reopen for both
persisted profiles. The legacy cases assert original pre-migration keys before
creating associations. UI warning/readiness tests live in `ocs_ui`.


## Tracked v3 references

New IFC2PLAN imports and newly attached direct IFC references select
`ObjectScopedV3` (`bim-drawing:downward-plan/3`). Its edge adjacency and
face-occurrence handling are scoped to each source object. This does not add
silhouette extraction, architectural joins, cut regions or a new visibility
algorithm. The crease threshold and the existing raster limitations remain.

A tracked reference stores `OPENAEC_IFC_XREF` as `tracked-v1`, project, storey,
relative cut, depth, generation profile, and a persistent block-scoped token.
The named-object dictionary `OPENAEC_IFC_XREF_CONTINUITY` holds a block-bound
`SavedIfcXrefSnapshotV1` in ordered, UTF-8-safe XRecord chunks. Schema version 1,
generation semantics 3, comparison policy `unchanged-visible-line/1`, package
versions and DWG/DXF format versions are separate identifiers.

The packet records actual final CAD strokes in canonical world metres, complete
source-scoped contributor sets, preparation/selection/materialization context,
coverage and qualification, ordered endpoints, active source handles and all
known issued/retired handles. No extra line UUID is introduced. Host-copy handles
can change on reopening; saved reference paths identify the source handles.
The packet is retained when generated XREF bodies are stripped for saving and
when a reference is unloaded. True detach removes its packet within host undo.
Corrupt, missing or unsupported tracked metadata fails closed.

The first comparison policy accepts only mutually unique unchanged visible
strokes with the same source/object/part/material/kind attribution and role,
under equivalent supported view/preparation/materialization settings. Its
endpoint tolerance is fixed at 1 micrometre. Endpoint order may reverse and
presentation may change. Moves, trims, splits, merges, ambiguous/local identities
and changed contributor sets do not gain correspondence by proximity. A 2D
match is not proof of persistent physical surface/edge identity.

Matched source handles retain their previous endpoint order. Fresh handles use
a collision-checked namespace disjoint from frozen v1/v2 hashes; retired handles
are not recycled. Only qualified line endpoint and midpoint associations are
relinked. Nearest, intersection, extension, perpendicular and other unqualified
attachments keep unresolved paths and their last displayed dimension values.

### Existing v2 drawings

The one-time transition evaluates frozen SharedV2 keys and v3 from one frozen
current IFC byte input, sharing the qualified `OcsCompatibleV1` preparation.
This recovers only keys that today's supported v2 recipe can reproduce; it does
not reconstruct a missing historical IFC revision. Saved endpoint/midpoint snap
points qualify their historical anchor and, where possible, recover endpoint
orientation. If any supported anchor on a recovered line cannot be certified,
the whole old source key is retired. This conservatively leaves other
attachments on that line unresolved rather than letting an uncertain attachment
silently reconnect on a later reload.

A transition with zero unresolved associations commits automatically. Otherwise
the IFC dialog shows retained/new line counts and unresolved-reference counts.
Accept upgrades the geometry, handles, packet and profile together as one undo
step. Keep v2 or closing the dialog cancels that reload without changing the
accepted reference. Moving an instance, an ancestor INSERT, or a relevant viewport, or changing
associations while the preview is open invalidates acceptance. Ordinary later tracked reloads compare
the saved snapshot directly; they do not execute the old v2 algorithm again.

`IFCXREFRELOADV2` explicitly reloads an untracked v2 reference with the frozen
recipe. It does not downgrade tracked references. Failed reloads and cancelled
previews retain accepted geometry, unload flags and cached reference status.

The supported pairs are explicitly 2-to-2, 2-to-3 and 3-to-3. Frozen v1 is never
automatically upgraded. Explicit v1/v2 generation APIs remain available, with
their historical geometry and key interpretation. There is no removal date.
Older OCS releases do not understand tracked tags; use a supporting release to
regenerate a drawing after accepting its transition.

### Limits

Partial or globally unqualified preparation cannot be used to silently replace
an accepted comparison baseline. Geometry warnings remain visible, and usable
geometry can still be imported or first attached. No missing/hidden stroke is
labelled source deletion. Tracked reload deliberately leaves moved lines
unresolved in this first policy. Changes of view/preparation meaning require a
separately qualified route; no automatic physical-feature or split/merge
reconciliation is claimed.

Packets are limited to 64 MiB JSON, 1,000,000 strokes and 4,000,000 issued handles.
Malformed chunks, ownership/binding conflicts, nonfinite geometry and unknown
critical fields are rejected before replacement. The last accepted document
state survives projection, validation, allocation or storage failure. DWG and
DXF persistence are qualified independently; an IFCCAD drawing is not required.
