# CAD automation workflow

Call ocs_sessions, then pass its session_id as ocs_session_id to ocs_read, ocs_execute and ocs_capture (ocs_session_id may be omitted when a single OpenCADStudio session is running). Read capabilities to discover the complete CAD automation surface. Call record_schema to discover every record type, property path, JSON type, enum, unit, constraint and write rule before editing unfamiliar data. Use records to inspect every serializable entity, object, table, header and document record; filter with RFC 6901 JSON Pointer paths. Use set_properties for atomic, type-checked record edits and preserve document_id and request_id.

Use commands with parameters.name for a command manifest. Use batch when several steps are known, and request changed_entities when resulting geometry is needed. For large payloads (grids, schedules, title blocks), pass `steps_file` on `batch` or `entities_file` on `entities_create` pointing to a local JSON file instead of inlining hundreds of objects.

## Space-Locked Layout Targeting & Declarative Sheet Ops

- `layout`: Pass `"Model"` or a Paper Space layout name on `query`, `text_search`, `entities_create`, `entities_set`, `entities_transform`, `set_properties`, and `embed_image` to read or mutate a specific space deterministically without switching the user's active tab. `query` also supports `layer`, `layer_prefix`, and `layers: [...]` (exact names or wildcard globs).
- `entities_create`: Supports `true_color: [r, g, b]` (or ACI `color`), `MText` `attachment`/`justify` (with `\n` automatically converted to CAD `\P`), `LwPolyline` vertex arc `bulge` (via `{x, y, bulge}` vertex objects or a parallel `bulges` array), `Hatch` `scale`/`angle_deg` aliases and optional `islands` cutout loops, and native `Table` creation (`rows`, `cols`, `column_widths`, `row_heights`, `cells`).
- `entities_delete`: Accepts explicit `handles` or `layer` / `layer_prefix` (with optional `layout`) to wipe a layer group in one undo step without paginating handles.
- `records_create`: Generically creates any `document::EntityType` record via serde deserialization (partial `properties` merged onto defaults, optional JSON Pointer `updates`, `records_file` bulk ingest, and optional `layout` targeting) in one atomic undo step — use `record_schema` to inspect fields for entity types not covered by `entities_create`.
- `command`: Declaratively invokes any registered CAD command by `name` with optional preselected `handles` and typed `args` (points `[x,y]`/`[x,y,z]`, numbers, tokens, or structured pick objects) in a single collapsed undo step.
- `script_run`: Runs a multi-line CAD command script (`lines`, `script`, or `script_file`) synchronously in a single collapsed undo step and returns created `handles`, `deleted` count, `output`, and `errors`.
- `viewport_create`: Declaratively creates a Paper Space viewport (`layout`, `center`/`width`/`height` or `rect`, `model_center`, `scale`, `locked`, `freeze_layers` by layer name) in one op.
- `block_import`: Copies a named block definition directly from an external `.dwg`/`.dxf` file (`source_path`, `source_block`, optional `target_block`). With `"overwrite": true` a block that exists takes the new contents, and its placed references stay and show them. The import is refused when the block is open in the Block Editor (`block_in_edit`) or would hold itself (`block_cycle`).
- `page_setup_set`: Supports roll-plotter auto-fit via `roll_width` and `roll_margin` (automatically computes custom sheet length from layout content extents).
- `plot`: Pass `layouts: ["00_COVER", "01_PLAN", ...]` to export a single ordered, merged multi-page vector PDF natively.
- `takeoff` & `check_clearances`: Use `ocs_read` `op: takeoff` for grouped entity counts, linear lengths, and closed/hatched areas by layer, type, or block (pass `output_path` and optional `format: "csv" | "json"` to write large takeoffs directly to disk); use `op: check_clearances` to detect bounding-box/clearance overlaps between `target_layers` and `obstacle_layers`.
- `plugin_reload`: Reloads a rebuilt native plugin DLL live without restarting OpenCADStudio (native plugins are shadow-copied on load).

Before creating an unfamiliar entity, use `ocs_read` with `op: entity_schema` and
`parameters.type` (for example, `Circle`) to get its creation fields, required
values, units, defaults and example. Omit type for the catalog. Creation schemas
describe the inputs to `entities_create`; `record_schema` describes stored records.

Use `ocs_read` with `op: validate` and `parameters.request` containing the proposed
execute request to preflight it without running it. These local operations can
omit `ocs_session_id`; no GUI is launched or contacted. `request_id` may be omitted
for preflight, but is required for actual execution. Static validation checks
operation parameters, nested entity and inline data definitions, and batch
bindings. It uses the real entity constructor for geometry checks. Results
include `valid`, `executed: false`, warnings, unresolved bindings and checks that
still require execution. Live revisions, handles, styles, file access and command
behavior are not certified by static preflight. Batches are not simulated: later
bindings are fully validated when their values become available during execution.
Invalid requests return a tool error with a JSON Pointer identifying the bad
field where available. Unknown top-level operation parameters remain warnings;
unknown entity fields and invalid nested data are rejected before dispatch.

For interactive work, call start and follow state.command.accepts, options and input_example. To have the person at the screen pick entities for you, call user_select and keep polling until it completes; running means they are still picking. A run.cmd contains the command name followed by prompt answers separated by spaces; points use x,y or x,y,z.

After a timeout, query the existing operation and never replay a mutation with a new request_id. Optimistic locking via `revision` is enforced only when you explicitly pass `revision`; omit `revision` when co-working with a user in the GUI unless you want `stale_state` rejection on concurrent edits. On `stale_state` nothing ran: read state and retry once with the same `request_id` and updated `revision` (or omit `revision`). waiting_input and running are not completion. Let OCS and its geometry kernel calculate geometry; use query near, contains_point and intersections for exact relationships.

Before delivery call audit with the intended target_format and target_version; use save_verified with an explicit absolute path to save, reopen, hash and compare the semantic manifest. When you first connect, announce the build you are working with to the user from the `bridge` object on ocs_sessions states and hello/capabilities responses (OpenCADStudio version, build_rev, tool_schema digest); repeat the announcement if a later handshake reports a different build.

For dependent batch steps, read cad://guides/batch-bindings. Use response_detail: summary to reduce batch output; retrieve retained details using ocs_read op: batch_result with parameters.request_id in the same MCP connection.
