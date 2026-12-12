# IFC projection V4: candidate qualification

Status: focused IFC tests and Windows desktop review completed. Current-head browser runtime and upstream CI are separate checks.

## Source and behavior

- OCS base: `064fac046fb0c1d630b1f7bb15d64420de1b00ad`.
- Immutable open-bim-drawing main pin: `7ef39f6da9a2d0b1cd3e31373306b756f226474a`.
- Current generation: `bim-drawing:downward-plan/4`, output/snapshot contract 2.
- Packet writer 4, readers 1�4; generation/schema/contract combinations are explicit.
- Rust/Cargo 1.100.1, x86_64 Windows MSVC, existing dev/test profiles and cache.
  No explicit application features or release-profile change.

The adapter keeps complete contributor attribution and CAD materialization.
Tracked /3 baselines upgrade through bounded correspondence without retaining a
V3 generator or presenting another legacy-method choice. Frozen V1/V2 remain.
New/split/reclassified or unsupported strokes get unused keys. A topology-partial
projection cannot replace an accepted XREF, including explicit V1 upgrades.
First-time partial output retains its actual quality; usable IFClite preparation
warnings remain distinct from projection failure.

## Executed focused checks

| Check | Result |
| --- | --- |
| `cargo test -p ocs_ifc --locked` | 47 passed, 1 ignored |
| Host IFC controls before the final replacement guard | 33 passed, expected V1 Partial regression failed, 2 ignored |
| Final focused host controls after the guard | 35 passed, 2 ignored |
| Joint application/IO IFC gate | 33 app + 35 IO passed, 2 IO ignored |
| Native desktop build and runtime review | Passed on `4ece7c447d45`; saved-V3 reload and cylinder confirmed |
| New-head web runtime | Not executed |

The host controls already passed actual saved-V3 -> 4 DWG/DXF reload, repeated
reload, unchanged source-key/anchor semantics, translations/box extensions,
orientation, old V2 method choice, tracked Partial preservation and undo/source
guards. The single failing behavioral RED reproduced explicit V1 replacement
with topology-partial output. The subsequent central apply guard passed its green run, including the first-attach Partial control (74 seconds compilation, 4.58 seconds tests).

The captured synthetic V3 DXF has SHA-256
`c2632d7ed383f8ba22f4caf46eee9b66c457236b8d51d172f17bb9daf19c72ca`.
Its exact source has SHA-256
`146553adbae57f732d3997bee81a963d409020693fc71c74e1544116cfac6152`.
No old generator was reconstructed to create this baseline.

The joint app/IO check ran on commit `aba207c1afa800bc050e87d500311a71d2fe54fc`. It passed actual application dispatch for method selection/upgrade, native reopen with changed IFC, end/midpoint and text updates, unsafe binding freeze/repair, selected-row details, and undo. Cargo took 30m 36s; tests took 4.33s + 0.27s. The aggregate Job peaked at 8.60 GiB commit and 5.40 GiB working set. Its timing/log/exit0 and confirmed drain are preserved in the task evidence. These are focused IFC checks, not all upstream tests.

## Build route and cache context

Use local desktop qualification for this milestone. Inspected PR workflows
test/check; they do not supply a branch desktop application artifact. Existing
release/deployment workflows are not used to publish a test release.

The initial standalone IO selection rebuilt a different transitive feature
context: the full app enables `smallvec/serde` through `printpdf`, while standalone
IO does not. This changes Spade and Solidcore compiled units despite unchanged
Solidcore source/compiler/profile/flags. The initial attempt reused 748 units
and rebuilt 93; total Cargo time 74m 28.6s, including 26m 37.8s for solidcore-kernel.
It ended at a new-test type-annotation error, so it was not a test pass.
Its subsequent corrected host RED compiled in 53.54s and ran in 0.48s.

These are coordinated low-priority wall times, not an exclusive benchmark or a
per-crate memory measurement. The next app/IO gate uses the full app feature
context; its targeted Cargo-tree preflight matches the intended desktop context.
The executed joint gate reported Solidcore-kernel as Fresh. Headless IFC tests remain separate. Existing cache paths/profile/flags are retained.

The local Windows desktop build at `4ece7c447d45` finished with exit 0 and
confirmed job drain. The exact executable opened the saved V3 DXF, ran
`XRELOAD`, saved as V4, reopened and reloaded again. Both dimensions kept their
extension origins on the unchanged IFC. The visible desktop review confirmed
that the previously saved V3 XREF reloads without a legacy-method prompt and
that the IFC XREF of the horizontal cylinder shows both long silhouettes with
the entire cylinder below the cut plane. The live web comparison used the
older released OCS build and does not qualify the V4 browser runtime.

## Manual acceptance

1. Open the archived synthetic V3 drawing with its exact `building.ifc` source.
   It should load/reload with the current method, retain proven bindings and save
   as generation 4 without another legacy prompt.
2. Run IFC2PLAN/attach on `horizontal-cylinder.ifc` with cut 2.6 m and depth 3 m.
   Both 4 m side silhouettes at y = +/-1 m must appear.
3. Exercise legacy V2 choice/upgrade, usable warnings, lost-anchor repair,
   persistence and undo on the matching executable.
4. An incomplete new projection must leave an already accepted body, dimensions,
   saved method choice and history unchanged.

Fixtures and their provenance are described in
`tests/fixtures/ifc-xref/README-v4.md`. Broader upstream CI and older acceptance
results are independent gates, not inferred green from these focused controls.
