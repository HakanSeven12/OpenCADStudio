# IFC XREF continuity: qualification

Status on 9 December 2026: ready for maintainer review after native desktop user
acceptance. This is not a claim that every target or the full upstream CI is green.

## Candidate

- Tested OCS implementation: `ecb4aa1adb24382ae23b6d8462dee4b16ea03732`.
- Integrated upstream baseline: `edf761f56771bca1213bf42598b7f3dafc394bde`.
- Immutable open-bim-drawing main pin: `fe5e12bdb50207835126463fd2459e51c337f3f0`.
- Compiler: Rust/Cargo 1.100.1, Windows x86_64 MSVC.
- Local checks used the existing development profile/cache, no explicit features,
  and process-local `RUST_MIN_STACK=67108864`. Compilation used two compiler jobs.
- The publication tail updates documentation and reconciles the upstream zh-TW
  translation conflict only. It does not change the tested Rust source or pins.

## Executed on the candidate

| Check | Result |
| --- | --- |
| `cargo test -p OpenCADStudio --lib ifc_ --locked --timings` | 33 passed, 0 failed |
| `cargo test -p ocs_ui --lib ifc_xref_ --locked --timings` | 7 passed, 0 failed |
| `cargo build --locked --bin OpenCADStudio --timings` | Passed; incremental build 1m09s |
| Native desktop user review | Accepted after testing reload, method choice, moves, dimension repair and undo/save workflows |

The host regressions include real DWG/DXF codec roundtrips, source moves,
restricted extensions, changed object identity, whole-dimension freeze, explicit
endpoint/midpoint reassociation, undo/redo, native reopen refresh, remembered
method/rechoice, stale/failed apply preservation, and automatic/manual text.
The UI tests exercise the actual panel, early draft selection during source
inspection, disabled Apply while pending, healthy current references and warnings.
Source-specific RED tests failed before each relevant fix; the final green runs
have successful exit and confirmed process-tree completion.

The pinned core's workspace tests and strict all-target Clippy also passed.
Earlier adapter/IO checks covered the source-feature comparison and storage
paths; later host tests exercise those paths through the actual application.
These are focused results, not a full OCS workspace pass on this head.

## Native development-runtime finding

The default-stack local development executable crashed while opening a second
provisional test drawing (Windows `0xc00000fd`, stack overflow). Dump inspection
found an approximately 2 MiB faulting thread stack and async stream/file-open
symbols; this was a stack scan, not a complete unwound root-cause trace.
The same executable opened both drawings and supported the accepted user tests
when launched with the existing test-runtime setting
`RUST_MIN_STACK=67108864`. No production stack change or global environment
change is included in this PR. Default-stack/release runtime qualification
remains open; the development launcher is not presented as a universal fix.

## Web and CI limits

The complete app/worker WASM build and real browser acceptance on the earlier
`b098b796ec98f5dc4fac8b6395f0715850475f37` passed, including typed commands,
attachment, legacy upgrade, undo/redo and DWG/DXF roundtrips. That predates the
current explicit-choice UI and source-feature extension and does not qualify
their final web execution. A fresh final-head web/browser acceptance remains open.

Earlier broad CI had failures in MCP, Linux annotative text scaling and Python
drag-preview cases. They are recorded as historical results; the new head's CI
must be read separately. No unrelated fixes are bundled and no full formatter,
Clippy or workspace pass is claimed from the focused results above.

## Manual reproduction

1. Open a released v1/v2 IFC XREF drawing. XRELOAD leaves an undecided legacy
   reference unchanged and refers to External References.
2. Select its IFC row. Choose the earlier/new method below the ordinary Details;
   Apply becomes available after source inspection. Successful Apply is undoable.
3. Keep the earlier method, reload, then change to the new method. The second
   choice must remain applicable, and the saved choice must survive reopening.
4. With a tracked two-wall fixture, translate a source wall while retaining its
   IFC identity. Qualified endpoints and automatic text follow; fixed unbound
   points remain fixed. A dimension between two bound walls follows both ends.
5. Replace the other wall's identity. Its dimension retains its previous value
   and is listed as affected. Select it from the pane and reconnect endpoints
   with DIMREASSOCIATE; undo/redo and another reload must retain the repair.
6. Use a warning-bearing but usable IFC. Current regeneration remains possible,
   details disclose the warning, and unproven associations are not reused.

Synthetic fixtures are exported by
`actual_ifc_reassociation_example_preserves_replaced_object_uncertainty_through_save`
in `src/app/commands/ifc_plan.rs`. No user IFC or drawing is committed.
