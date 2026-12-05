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
| `OPENAEC_IFC_XREF`: `v2`, project, storey, cut, depth, `bim-drawing.downward-plan/2` | `SharedV2` | Conservative depth range |

Existing v1 references keep the old f32 subdivision, raster and exact-endpoint
cut precedence. Their metadata and original `ocs-ifc-slice-v1` handle namespace
remain unchanged on save. They are never automatically upgraded to a different
projection profile. Full geometry is intentional for v1: filtering can change
its global edge adjacency and raster sampling grid.

IFC2PLAN and newly attached XREFs use the shared profile. New XREFs use a distinct
handle namespace and persist the profile explicitly. Unknown versions/profiles
are not projected under a guessed default. OCS versions that only read v1 cannot
regenerate v2 references; opening such a reference requires a supporting version.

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

`cargo test -p ocs_io --locked ifc_plan` exercises IFC-to-CAD materialization.
`cargo test -p ocs_io --locked compatibility_tests` compares exact legacy CAD
endpoint bits and XREF handles with a frozen export from unchanged OCS main
e766db75 (section blob 52de5264d356fe263ee2567141f8163c55999675).
The fixture includes unchanged/moved/opening geometry, missing/duplicate IDs,
and a UTF-8 BOM. It is not generated with the new projection implementation.

`cargo test --lib --locked io_tests::xref_ifc_probe -- --test-threads=1` exercises
host dimension associations, moved-wall reload and DWG/DXF save/reopen for both
persisted profiles. The legacy cases assert original pre-migration keys before
creating associations. UI warning/readiness tests live in `ocs_ui`.

On Bjorn's Windows computer, heavy commands must run through the shared build
runner documented by the workspace's AGENTS.md. These commands do not start a
development server or replace an existing review bundle.
