# OpenCADStudio MCP control

> **Client developers start here:** [`API-SPEC.md`](API-SPEC.md) is the
> consolidated, transport-neutral API specification — conventions, envelope,
> error codes and the full operation catalogue in one document. This README
> remains the operator-facing guide (setup, smoke tests, walkthroughs).

Every native OpenCADStudio build contains the same MCP server as the editor. `OpenCADStudio --mcp` starts it over stdio, opens the desktop editor when needed, and exposes the live document without Python, a package manager, a sidecar service, or client-specific code.MCP lets an AI client inspect the open drawing, execute editor commands, and verify the result through a shared protocol. Install OpenCADStudio, then add a local MCP server in the client and set its command to:

```sh
OpenCADStudio --mcp
```

The copy button next to the **MCP** button in the command line copies a ready-to-paste `mcpServers` entry with the path of the running install, and prints the matching `claude mcp add` line in the command history. The client must start that command over standard input/output. If it asks for the executable and arguments separately, select the installed `OpenCADStudio` executable and enter `--mcp` as its only argument. The exact registration screen or configuration location belongs to the client. Once connected, the 20 tools below should appear in the client's MCP tool list.

The server provides four general-purpose tools:

- `ocs_sessions` finds running editor sessions and opens OpenCADStudio when none exists.
- `ocs_read` discovers capabilities and reads document state, complete database records, command manifests, entities, properties, kernel measurements and spatial relationships, history, events, and operation status.
- `ocs_execute` performs one operation, an atomic record update, or a sequential batch against the real editor.
- `ocs_capture` returns a bounded PNG of the drawing viewport or complete window.

It also provides 16 intent tools for common work:

| Inspect | Change | Render |
|---|---|---|
| `ocs_inspect`, `ocs_query`, `ocs_find_text` | `ocs_run`, `ocs_new`, `ocs_open`, `ocs_save` | `ocs_render` |
| `ocs_audit`, `ocs_commands`, `ocs_measure` | `ocs_save_verified`, `ocs_select`, `ocs_cancel` | |
| | `ocs_undo`, `ocs_redo` | |

Intent tools accept their operation arguments directly. When exactly one editor
session is available, `ocs_session_id` is optional; pass it when several are
open. Execute intents also make `request_id` optional and generate one when it
is missing. Pass your own ID and reuse it with the identical request when a
mutation must be retried safely. Automatic IDs preserve the existing
idempotency mechanism, but they cannot make a retry safe without knowing the
key.

`ocs_render` is the low-friction drawing view. It delegates to the capture
implementation and frames to extents by default. Use `ocs_capture` for tiles,
window capture, and resource delivery. `ocs_read` and `ocs_execute`
remain the full-control surface for advanced operations and explicit envelopes.

A complete drawing and verification flow needs no session or request IDs:

```json
{"name":"ocs_new","arguments":{}}
{"name":"ocs_run","arguments":{"command":"LINE 0,0 10,0"}}
{"name":"ocs_run","arguments":{"command":"CIRCLE 5,5 2"}}
{"name":"ocs_inspect","arguments":{}}
{"name":"ocs_query","arguments":{"type":"Circle"}}
{"name":"ocs_render","arguments":{}}
```

### Stale sessions clean themselves up

Dead editor sessions used to leave descriptor files behind that slowed down
session discovery. Discovery now skips processes that are gone (and removes
their leftover files), and a bridge started from an older build exits on its
own once it detects a rebuild so the client starts a fresh one. No action is
needed on your side; if a client reports version errors after an upgrade,
reconnecting its MCP servers picks up the new build.

Run `python docs/automation/mcp_acceptance.py target/debug/OpenCADStudio.exe`
for a repeatable end-to-end acceptance. It creates visible geometry through
MCP, audits and verified-saves DWG 2000/2013/2018 plus DXF 2000, and records a
viewport PNG and JSON report below `target/acceptance/`.

On a Windows workstation with a reference CAD application's command-line
console, run
`docs/automation/reference_acceptance.ps1 -Directory target/acceptance/TIMESTAMP -ConsolePath <console.exe>`.
It opens the three generated DWGs read-only in isolated console profiles, runs
AUDIT without repairs, and keeps one log per version. A console that stays
alive after `QUIT` is terminated after the timeout (only the process the runner
launched), and `ForcedTermination` is recorded separately from the audit result.

Native builds also accept a second, headless entry point (`OpenCADStudio --serve`, one
JSON request per line) for scripts and CI; the two native channels, their startup dialogs
and their limits are described in [native.md](native.md).

For the full-control flow, call `ocs_sessions`, pass its returned `session_id` as `ocs_session_id` to the other facade tools, read the chosen session with `ocs_read`, then pass the returned document state into `ocs_execute`. For example, an undo request has this shape:

```json
{
  "ocs_session_id": "SESSION_FROM_OCS_SESSIONS",
  "request": {
    "op": "undo",
    "request_id": "undo-1",
    "document_id": 1,
    "revision": 12
  }
}
```

Call `ocs_read` with `op: "capabilities"` before unfamiliar work. It reports the command, geometry, transaction, capture, and database facilities supported by the running build. The `records.collections` list gives every available database collection, its record count, and whether it can be edited.

Before delivery, call `ocs_read` with `op: "audit"` and the intended
`target_format` / `target_version`. The report includes entity manifests,
layers, blocks, finite bounds, duplicate entity handles, DXF dangling handle
references, source hash, and `dropped_on_save`, with the type and handle of each such
record in `dropped_records`. A clean in-memory document can
still be lossy for a different format, so target selection is part of the
audit. A template (`.dwt`) and a standards file (`.dws`) hold DWG data: the
audit reads them as DWG, and a `path` with one of these extensions has the
target format `dwg`.

```json
{
  "ocs_session_id": "SESSION_FROM_OCS_SESSIONS",
  "op": "audit",
  "parameters": {"target_format": "dwg", "target_version": "2000"}
}
```

Use `save_verified` for the delivery write. It requires an explicit absolute
path, refuses overwrite and lossy conversion unless separately acknowledged,
writes the requested version, reopens it, checks the actual version, compares
the semantic entity manifest, audits raw DXF handle references, and returns a
SHA-256 hash. A verification failure preserves the output for diagnosis and
reports it as failed instead of silently declaring success.

```json
{
  "ocs_session_id": "SESSION_FROM_OCS_SESSIONS",
  "request": {
    "op": "save_verified",
    "request_id": "deliver-2026-09-22-1",
    "path": "C:\\drawings\\issued\\plan.dwg",
    "target_format": "dwg",
    "target_version": "2000",
    "overwrite": false
  }
}
```

Call `ocs_read` with `op: "record_schema"` before editing an unfamiliar record. With no parameters it lists the complete generated type registry. A collection returns the record types accepted by that collection even when the current drawing has no instance of a type. Supplying both `collection` and `type` returns the type's complete dependency graph, flattened property paths, JSON types, optional and sequence markers, enum variants, integer bounds, unambiguous unit annotations, identity fields, and write rules:

```json
{
  "ocs_session_id": "SESSION_FROM_OCS_SESSIONS",
  "op": "record_schema",
  "parameters": {
    "collection": "entities",
    "type": "Insert"
  }
}
```

Sequence fields include an `item_path_template` such as `/attributes/{index}`. Replace `{index}` with an index returned by `records` before using the path in `set_properties`. When a matching record exists, `runtime_schema` adds its exact JSON shape and bounded scalar examples. The embedded registry is generated from all 48 entity variants, all 36 non-graphical object variants, symbol-table records, header data, summary data, and the remaining stored record roots at build time.

`op: "records"` returns every serializable property of entities, non-graphical objects, symbol-table records, the complete header, document metadata, and derived database views. Omitting `collection` returns the same collection manifest; use `collection: "all"` for a paged query across the complete database. Records have a stable collection plus a handle or name, a type, and `properties`. Entity records also include their display and file record type names.

Property filters and projections use RFC 6901 JSON Pointer paths relative to `properties`. Multiple `where` filters are combined with AND. Supported operators are `eq`, `ne`, `lt`, `lte`, `gt`, `gte`, `contains`, `starts_with`, `ends_with`, `in`, `exists`, and `not_exists`:

```json
{
  "ocs_session_id": "SESSION_FROM_OCS_SESSIONS",
  "op": "records",
  "parameters": {
    "collection": "entities",
    "type": "Insert",
    "where": [
      {"path": "/common/layer", "value": "Equipment"},
      {"path": "/attributes/0/tag", "value": "COMPANY"}
    ],
    "paths": ["/block_name", "/insert_point", "/attributes"]
  }
}
```

Use `set_properties` to replace one or more fields atomically. OCS verifies the record identity, JSON types, optional compare-and-set values, layer locks, document revision, and request ID before committing one undoable edit. Handles, ownership slots, table names, and other database identity fields are read-only; their dedicated editor commands preserve cross-record references.

```json
{
  "ocs_session_id": "SESSION_FROM_OCS_SESSIONS",
  "request": {
    "op": "set_properties",
    "request_id": "attributes-1",
    "document_id": 1,
    "revision": 12,
    "collection": "entities",
    "handle": "2A",
    "updates": [
      {"path": "/attributes/0/value", "expected": "BPH", "value": "Updated"},
      {"path": "/insert_point/z", "value": 3.0}
    ]
  }
}
```

The same operation edits entries in `objects`, every symbol table, `header`, and `summary_info`. Collections marked `mutable: false` are derived or storage metadata and remain queryable. Their source records must be changed so OCS can rebuild those views consistently.

To discover command syntax without reading application source, call `ocs_read` with `op: "commands"`. The unfiltered response lists commands and actions. Add `parameters: {"name": "PLINE"}` for a command's batch examples and interactive guidance.

A complete command can be sent with `run`. Prompt answers are separated by spaces, points use `x,y` or `x,y,z`, and option answers use their displayed token:

```json
{
  "ocs_session_id": "SESSION_FROM_OCS_SESSIONS",
  "request": {
    "op": "run",
    "request_id": "polyline-1",
    "document_id": 1,
    "revision": 12,
    "cmd": "PLINE 0,0 10,0 10,10 C"
  }
}
```

Use `batch` when the steps are already known. OCS supplies each step with the state produced by the previous one and stops on the first failure. `completed_steps` and `next_step` show exactly what committed. For an all-or-nothing batch, set `"atomic": true`: the steps then run inside one held transaction - a single undo step on success, rolled back leaving no trace on any failure - and `require`/`expect` assertions (batch-level or per step) verify preconditions and results inline (`code: "assertion_failed"` with an `assertions` detail array). See the batch-bindings guide.

```json
{
  "ocs_session_id": "SESSION_FROM_OCS_SESSIONS",
  "response_detail": "changed_entities",
  "request": {
    "op": "batch",
    "request_id": "shape-1",
    "steps": [
      {"op": "run", "cmd": "LINE 0,0 10,0"},
      {"op": "run", "cmd": "CIRCLE 5,5 2"}
    ]
  }
}
```

Execute responses use `response_detail: "compact"` by default and return only the state needed for the next edit. Use `changed_entities` to receive the current geometry of affected handles in the same response, or `full` when the complete editor state is needed.

For large batches, use `response_detail: "summary"`. It omits the full step
results and change list, returning step counts, `failed_steps`, `change_count`,
compact final state and a `details` tool request. `change_count` counts change
records, not unique entities. Warnings, failed or waiting-input steps in
`attention`, and any `active_step` are retained so the next action remains clear.
For non-batch operations, `summary` behaves like `compact`.

To inspect the retained full result, call the tool and arguments in `details`:
`ocs_read` with the same `ocs_session_id`, `op: "batch_result"`, and
`parameters: {"request_id": "<original batch request_id>"}`. This reads a cached
snapshot without executing or resuming any step. Results are retained in the
originating MCP connection, for up to 64 batches per session; after eviction or
reconnection the read fails explicitly. Do not replay a mutation merely to
retrieve expired details. A `running` snapshot is not completion; resume work
through the existing batch retry/task workflow.

`ocs_read` query accepts exact handles, type/layer filters, field projection, world-XY bounds, nearest-curve ranking, closed-curve containment, and exact intersections between two planar curves. `detail: "full"` adds the complete serialized entity properties. Nearest points, containment, curve length, area, and intersections are calculated by the geometry kernel:

```json
{
  "ocs_session_id": "SESSION_FROM_OCS_SESSIONS",
  "op": "query",
  "parameters": {"intersections": ["2A", "31"]}
}
```

For unfamiliar or conditional commands, use `start`, then inspect `state.command` in every response. Its `accepts` array gives the valid MCP input kinds, `options` gives the current tokens, and `input_example` gives the next request shape. Add the current state fields and a new `request_id` to each step.

Every `ocs_execute` request requires a caller-generated `request_id`. Reuse that ID only to retry the identical request after a timeout, together with the same session ID, document ID, expected revision, and selection. Commands report `waiting_input` while more input is required and asynchronous work remains `running` until its real callback finishes.

A `run` reply also carries two fields that describe what happened to the line:

* `blocked_by` — `null` when the command finished, otherwise what *this line*
  left open and waiting: `"command"` (an interactive command), `"text_editor"`
  (the in-place editor opened by the `TEXT` content step), `"mtext_editor"`, or
  `"modal:<Kind>"` for a dialog. A surface that was already open when the line
  started (an earlier line's editor, another tab, a startup dialog) is not
  attributed to this line, so a caller polling for `completed` is never stuck
  waiting on someone else's editor. `blocked_by` is set whenever `status` is
  `waiting_input`.
* `unconsumed` — the tokens of the line that no prompt ever asked for, in order.
  A fully consumed line reports `[]`; `CIRCLE 0,0 5 9` reports `["9"]` because
  the radius step ends the command. Over-typed input is reported instead of
  being dropped on the floor.

When a line ends at the `TEXT` content step (`TEXT 0,0 5 0 hello`) the text is
typed into the in-place editor and committed, so the line behaves exactly as the
same input typed into the GUI command line would: one `Text` entity, nothing
unconsumed, and the command closed rather than left armed for a second line. Geometry stays in OpenCADStudio and its geometry kernel.

`ocs_capture` defaults to the drawing viewport and a longest edge of 1600 pixels. Set `scope` to `window` for the full interface or change `max_dimension` between 256 and 4096.

Every capture delivers its image under the requested `delivery`. The retired
`diff`, `diff_mode` and `reset_diff_baseline` parameters are refused by name: the
comparison's baseline moved with the camera and the on-screen command line
counted as changed pixels, so it was removed rather than repaired. Capture twice
and compare the two images if you need a visual delta.

Clients using MCP 2026-07-28 can advertise `io.modelcontextprotocol/tasks`. OCS then returns a standard task handle when an operation is still running and accepts `tasks/get`, `tasks/update`, and `tasks/cancel`. Other clients continue to receive the existing operation status and can read it with `ocs_read`.

The source-tree protocol smoke test treats the executable as a black box and uses only the Python standard library. It checks both supported protocol styles, the published schemas, structured errors, and the four-tool surface:

```sh
cargo build
python3 docs/automation/mcp_smoke.py target/debug/OpenCADStudio
```

The repeatable live-editor evaluation draws three isolated entities in one batch, verifies exact intersections, nearest geometry and kernel measurements, removes the entities, and reports call count, elapsed time and wire bytes:

```sh
python3 docs/automation/mcp_eval.py target/debug/OpenCADStudio
```

The web build is driven through two JavaScript functions instead of a process; see [web.md](web.md).

## MCP over HTTP (`--mcp --http`)

`OpenCADStudio --mcp --http [HOST:]PORT` serves the same MCP server over
streamable HTTP instead of stdio, for a client in another process or container
(such as the OpenAEC SuperCloud). Each `POST /mcp` carries one JSON-RPC message
as `application/json` and gets one JSON answer. Server-initiated notifications
(task progress, log lines) stream over a `GET /mcp` connection with
`Accept: text/event-stream`, as SSE frames with per-session event ids; a
reconnect with `Last-Event-ID` replays the retained history it missed
(bounded at 256 events per session). A notification, a client's response, or a request withdrawn by
`notifications/cancelled` is answered `202 Accepted` with no body. Messages are
handled one at a time in arrival order, the same loop as stdio, so a cancel
posted while a request waits still cancels it.

```sh
OpenCADStudio --mcp --http 8765                 # 127.0.0.1:8765
export OCS_MCP_TOKEN="$(openssl rand -hex 32)"
OpenCADStudio --mcp --http 0.0.0.0:8765         # off loopback: token required
```

| Variable | Meaning |
|---|---|
| `OCS_MCP_TOKEN` | Shared secret. Clients send `Authorization: Bearer <token>`. Required, at least 32 characters, to listen off loopback; when set it is required on every address. |
| `OCS_MCP_TOKEN_FILE` | Path to a file holding the token instead (takes precedence); re-read when its mtime changes, so the secret rotates without a restart — handy with a secrets manager. A file that becomes unreadable keeps the last good token. |
| `OCS_MCP_HOSTS` | Comma-separated host names a request's `Host` header may carry besides the defaults (`cad.example` or `cad.example:443`). |
| `OCS_MCP_ORIGINS` | Comma-separated browser origins that may call (`https://app.example`). |

The rules are those of Open Infra Studio's MCP server:

- A bare port, `localhost` or an empty host listens on 127.0.0.1 only. Any other
  address needs `OCS_MCP_TOKEN` of at least 32 characters; without it the
  server exits with code 2 before it listens.
- `Host` must be exactly one of `localhost`, `127.0.0.1`, `::1`, the listen
  address (unless it is `0.0.0.0` or `::`) or a name in `OCS_MCP_HOSTS`;
  anything else gets 403. This stops DNS rebinding.
- A request with an `Origin` header gets 403 unless the origin is in
  `OCS_MCP_ORIGINS`. MCP clients that are not browsers send none.
- With a token, a missing or wrong `Authorization` gets 401 with
  `WWW-Authenticate: Bearer`. The token is compared in constant time.
- After those checks: 405 for a method other than POST (GET opens the SSE
  stream above when it carries `Accept: text/event-stream`), 404 for a path other
  than `/mcp` or `/`, 415 when `Content-Type` is not `application/json`, 411 for a
  chunked body or without one `Content-Length`, 413 above 16 MiB, and 400 with
  a JSON-RPC parse error for a body that is not JSON.

At most 8 connections are served at once. A client has 5 seconds to send the
request line and headers (each line at most 8 KiB, all of them at most 64 KiB,
else 431) and 15 seconds for the body; a connection that misses either is
closed. The wait for the answer has no limit, because a request may wait for
the person at the drawing. The stdio
server's rebuild check (exit when the executable was replaced) is off over HTTP.

`--http HOST:PORT` is for `--mcp` only. Without `--mcp`, `--http PORT` starts
the REST API of the next sections, which always listens on 127.0.0.1.

## Managed mode (`OPENAEC_BEHEERD=1`)

With `OPENAEC_BEHEERD=1` in its environment, `OpenCADStudio --mcp` (stdio or
HTTP) keeps every file an agent names inside the work folder `OPENAEC_MAP`. The
adapter checks each request before it reaches the editor: every `ocs_read` and
`ocs_execute` call, every intent tool (they go through the same path) and every
`batch` step as it runs. A refused request reaches the editor not at all; the
tool error, or the failed batch step with code `managed_mode`, says why.

A file is allowed when:

- its real path, after every symbolic link, lies in the work folder. A file that
  does not exist yet is judged by its longest existing parent, and `..` is
  refused in the rest. A relative path is relative to the work folder. The
  request is rewritten to that real path, so the check and the editor mean the
  same file;
- the work folder holds no symbolic link and no file with more than one hard
  link, as a name inside could then still reach a file outside (hard links are
  not checked on Windows);
- the name has no quote, control character, or whitespace other than a space
  (and, on Linux and macOS, no backslash).

Without a usable `OPENAEC_MAP` (unset, relative, or not a folder) no file is
allowed at all; everything that names no file keeps working.

An `ocs_execute` request may carry only the parameters its operation declares
in the `ocs_execute` schema ([`API-SPEC.md`](API-SPEC.md) §6) and the envelope
fields, so a field the editor reads but the schema does not list
cannot carry a file. Its `client_id` is set to the adapter's own.

| Operations | In managed mode |
|---|---|
| Every read except `capture` | Allowed: they name no file. `audit` uses its `path` only for the extension. `ocs_capture` and `ocs_render` work; the bare `capture` read op is refused. |
| `new` (`template`), `open`, `embed_image`, `dgn_import`, `xref_set_path`, `save_verified` (`path`), `wblock` (`path`, `template`), `block_import` (`source_path`), `batch` (`steps_file`), `takeoff` (`output_path`) | The file fields are confined. A `batch` is also checked step by step as its steps run. |
| `save` | With `path`: confined. Without: the drawing's own file is looked up, confined and named in the request. A drawing that has no file yet needs a `path`. |
| `plot`, `page_setup_set` | `path` is confined. A `plot_style` that is a bare name (`monochrome.ctb`) stays a name; one with a folder is confined. |
| `xref_reload`, `xref_bind` | Only for the active drawing, and only when the reference was found on disk inside the work folder. |
| `property`, `set_properties`, `entities_create`, `records_create` | Refused when a field name names a file (`path`, `file`, `filename`, `font`, `sheet`, `stylesheet`, `folder`, ...). `entities_file` and `records_file` must be in the work folder, like `steps_file`; the adapter reads them and checks their definitions as inline ones. |
| `run`, `start`, `command`, `input` | See [typed commands](#typed-commands-in-managed-mode). |
| `script_run`, `plugin_reload` | Refused: a script is many commands, or a file of them, that the adapter cannot check one by one (type them with `run`), and a reload loads plugin code again from disk. |
| `action` | Only the listed UI actions: toggles, layer switches, dialog answers, text and MText editing, undo, redo, zoom extents. The refusal lists them. |
| `node_graph` | Only `library`, `state`, `show` and `hide`: the graph runs after every edit and its nodes read and write files. |
| `click`, `pointer`, `key` | Refused: a shortcut can run any command, and a double click opens an embedded OLE package in another program. |
| All other operations | Allowed: entity, block, group and selection edits, draw order, views, layouts and viewports, `sysvar`, `close`, `xref_unload`, `xref_detach`, `xref_set_type`, `plugin_call` and plugin panels name no file. |

### Typed commands in managed mode

One rule covers the host and every plugin: an agent may type a command that
cannot reach a file, or a command of a plugin, which confines its own files.

- One command per call. `;`, line breaks, control characters and transparent
  commands (`'ZOOM`) are refused, `start` and `command` take only the command
  name, and `run` is sent with `"chain": false`: words the command does not
  take come back in `unconsumed` instead of starting the next command. The
  `args` of `command` answer that command's prompts, under the rules of
  `input`.
- The command is a host command on the managed list: drawing, modify, inquiry,
  view, dimension, constraint and solid commands plus `-LAYER` and `-BLOCK`.
  The host runs these without a file, a file dialog or another command.
  Commands that read or write files (`OPEN`, `SAVEAS`, `SCRIPT`, `INSERT`,
  `ATTACH`, `PLOT`, ...) are not on it. The refusal lists the allowed commands.
- Or the command lies in the namespace a loaded plugin declares in its manifest
  (`command_prefixes`, a prefix of at least two characters that ends in `_`,
  such as `GIS_`). The plugin then confines its own file arguments: in managed
  mode it reads `OPENAEC_BEHEERD` and `OPENAEC_MAP` and refuses files outside.
  Ribbon entries do not count, as a plugin ribbon may hold host commands.
- `input` answers the prompt of a command this client started; the editor
  already refuses input to a command another client or the person holds. Its
  text may not be a transparent command or hold control characters.

Plugin tools called through `plugin_call` follow the same contract. The bundled
Python plugin refuses `PY_EVAL`, `PY_RUN` and `PY_RESUME` in managed mode,
because a script can open any file.

What managed mode does not cover:

- A drawing opened from the work folder may reference files outside it (xrefs,
  images, fonts, and DGN references when the user's settings translate them).
  The editor resolves those when it opens the drawing.
- A bare plot style name is tried as a file in the editor's working directory
  before the drawing's folder and the plot styles folder.
- A file can change between the check and the editor's access to it, if another
  process writes in the work folder at that moment.
- A plugin prefix that overlaps host command names would let those commands
  through. The bundled plugins (`GIS_`, `PY_`) do not.
- A button in a plugin panel runs the command its plugin declared for it.
  Like a plugin command, keeping that inside the work folder is the plugin's
  job.
- The user's command aliases (`ocad.pgp`) are trusted configuration.


## Headless automation server (`--serve`)

Application clients that do not speak MCP spawn `OpenCADStudio --serve` and exchange one JSON object per line over stdin/stdout (`--port N` switches to `127.0.0.1:<N>`, one client at a time). The greeting line carries the build version and the session identity:

```json
{"ok":true,"ready":true,"version":"2026.38","session_id":"…"}
```

Legacy ops (`new`, `open`, `run`, `entities`, `query`, `records`, `layers`, `header`, `save`, …) act on the active document and need no envelope. Mutation ops of the shared control protocol — `wblock`, `plot`, `embed_image`, `set_properties`, `undo`, … — are addressed with an envelope: `"protocol":1`, a caller-generated `request_id` (≤128 bytes), and the `document_id` from `{"protocol":1,"op":"state"}`. An absent `session_id` is accepted; only a wrong one is refused. Settled responses carry `{ok, status, request_id, result, changes, state}`; `status` stays `accepted`/`running` for asynchronous work, polled with `{"protocol":1,"op":"operation","request_id":…}`.

### `wblock` — export entities or a block to a new DWG/DXF

Either a handle list or a block name, never both. The open document is not modified; the output format follows the path extension (`.dwg` or `.dxf`).

```json
{"protocol":1,"op":"wblock","request_id":"clone-1","document_id":1,"path":"C:/out/page-01.dwg","handles":["2A","31"]}
{"protocol":1,"op":"wblock","request_id":"clone-2","document_id":1,"path":"C:/out/cover.dwg","block":"A_CPT"}
```

The result reports `{"path":…, "entities":<count>}`. Referenced layer definitions travel with the entities; block definitions export flattened into model space.

### `plot` — render to PDF or SVG

Plots the active document without any dialog. The `path` extension selects PDF or SVG. `layout` selects `"Model"` (default), one layout name, or `"all"` (a layout with nothing to plot is left out and listed in `result.skipped`). `area` is `"extents"` (default), `"display"`, `"limits"`, `"window"` (needs `window:[x0,y0,x1,y1]`), or `"layout"` (the laid-out sheet, layouts only). `paper` names a catalog sheet, `orientation` is `"Portrait"`/`"Landscape"`, and `shade` selects the shaded-viewport plot mode. Sizing is `"fit":true` (default) or `"scale":"1:100"`, plus `center`, `offset_x/offset_y`, `upside_down`. `plot_style` accepts a CTB path or discovered name; `apply_plot_styles` can enable/disable the selected stored table. Output controls are `transparency`, `lineweights`, `scale_lineweights`, `paperspace_last`, `merge_lines`, and `stamp`. A layout's shaded viewports plot as a raster at the shade-plot resolution; `vector_edges` (default `false`) also plots the visible edges of their solids as vectors over that raster, hidden by the depth of the same render. SVG additionally offers `non_scaling_stroke` — constant stroke widths under downstream SVG transforms, useful for web-map layers; it defaults `false` and does not change the CAD plot scale. For SVG, `"text_as_outlines":true` replaces font-dependent text elements with glyph paths; the default retains searchable text. PDF ignores all SVG-only options. `layer_attributes` additionally tags every drawn item with a `data-layer` attribute so web-map consumers can toggle drawing layers dynamically:

```json
{"protocol":1,"op":"plot","request_id":"plot-1","document_id":1,"path":"C:/out/pages.pdf","layout":"all","paper":"ISO_A4_(210.00_x_297.00_MM)","fit":true,"center":true}
```

Explicitly supplied fields override a layout's stored page setup; unspecified fields keep it. When `plot_style` is supplied, styling defaults to enabled; an explicit `apply_plot_styles:false` disables that table as well. The result reports `{"path":…, "pages":<n>, "page_sizes":[[w,h],…]}` in millimetres.

### `plugin_wait` — wait until plugins have drawn

A plugin may draw from a thread of its own, some time after a drawing is opened or changed. Send this before `plot` to have its graphics in the file:

```json
{"op":"plugin_wait","quiet_ms":250,"timeout_ms":5000}
```

It serves the plugins until none has asked anything for `quiet_ms` (default 250, at most 5000), or until `timeout_ms` (default 5000, at most 60000) is over. The answer is `{"ok":true,"settled":true,"waited_ms":…}`; `settled` is `false` when a plugin was still asking at the end. A plugin that works longer than `quiet_ms` without asking anything counts as done, so give slow plugins a longer `quiet_ms`.

A plugin can also say itself when it is done (`drawing.drawn@1`, plugin API v104). Name the plugins to wait for exactly that, however busy the computer is:

```json
{"op":"plugin_wait","plugins":["opencad.example"],"timeout_ms":20000}
```

It ends when each of them has dealt with the last change of the drawing they were told of; `quiet_ms` does not count then. The answer also has `version`, that change, and `waiting`, the plugins that have not said it when the time is over (`settled` is `false`). A plugin made for an older API never says it.

### `embed_image` — attach a picture

Places the picture at `at:[x,y]` with `width` in drawing units (default ≈ pixels/100). The default embeds the raster into the drawing as a self-contained OLE2FRAME (`"kind":"Ole2Frame"`). `"linked":true` stores a `RasterImage` + `ImageDefinition` referencing the file path instead (`"kind":"RasterImage"`) — the image file must then travel with the drawing.

#### Embedded vs linked — when images can "break"

The embedded default carries the image bytes **inside** the DWG. There is no
path to lose, so the classic broken-image failure (PNG moved, renamed or
deleted after placing) cannot happen: the drawing renders the same on any
machine, and embedded images travel normally through `block_define`,
`wblock` and `entities_copy_to` like any other entity. Barcode/QR placement
(the SPM flow: attach → wrap into a block → plot → clone) should stay on
this default. Two deliberate trade-offs: the DWG grows by the image's file
size, and the picture never updates when the source PNG changes — which is
exactly what self-contained means.

`"linked":true` keeps the path and therefore keeps the failure mode. It
exists for images that must be swappable without touching the drawing.
Legacy SPM.ACAD files arrive with linked QR images, so a broken one is
still possible there; repair is a three-step composition, no dedicated op
needed:

1. Find it: `query` with `type:"RasterImage"` (or the `records` op) —
   `detail:"full"` exposes the definition path and the entity `bounds`.
2. Erase the broken reference by handle (`entities_delete`).
3. Re-place a fresh `embed_image` (embedded, so it cannot break again) at
   the same `at`/`width` read from the old `bounds`.

An image inside a block definition is reached the same way after opening
the block's content — SPM's `FindAndChangeRasterImagePath` (Catalog §5.3)
maps onto these three steps rather than a native op.

### Text content and bounds

`query` entities of type `TEXT`/`MTEXT` return the raw stored string in `value` plus a formatting-free rendering in `text` (MTEXT inline codes such as `\A1;` or `\P` are resolved; `%%d`-style TEXT codes become their glyphs). With `detail:"full"`, degenerate-width text bounds are widened with a documented estimate (height × 0.8 × character count) so `bounds`-based region filters stay usable.

Every entity above `summary` detail also carries `constraints` — the constraints referencing it, as `{kind, participants, enabled, conflict, form}` entries, where `conflict` names a constraint the solver flagged (`Redundant` or `Conflicting`) and is `null` otherwise, and `form` is `Dynamic`/`Annotational` for a dimensional constraint's dimension (`null` for a geometric constraint) (see the API spec for the exact shape).

### Text operations — search, audit and replace

Three dedicated text operations go beyond `query` for bulk text work:

**`text_search`** (read) scans all `Text`, `MText`, and `Insert` attribute values for a pattern. It supports case-insensitive, whole-word, and accent-insensitive matching, scoped to a layer, entity type list, or handle set. A dimension is found by the text it shows, its measurement included.

In all three operations `handles` must be a list of hexadecimal handles when it is given; an empty list or anything else in it is an error (`handles_required`, `invalid_handle`), never "the whole drawing". The scope `blocks` means block definitions only, not the other layouts; `text_search` reports in `space` where a match lies: `active`, `definition`, or `layout` for a layout that is not current.

```json
{"op":"text_search","find":"CUVE","match_case":false,"whole_word":true,"ignore_accents":true}
```

**`text_audit`** (read) is a non-mutating spell-check and dry-run replacement preview. It accepts three independent analysis modes, all optional, in one call:

| Parameter | Effect |
|---|---|
| `pairs` | `[{"find":"X","replace":"Y"}, …]` — simulates a batch replacement and reports what would change, without touching the document |
| `check_terms` | `["CIRTUITS","NON TRAITE"]` — flags entities that contain suspect strings |
| `dictionary` | `["EAU","POMPE","VANNE"]` — any word ≥ 3 letters not found in this list is reported as unrecognised |
| `system_spellcheck` | `true` to use the OS native spell-checker alongside or instead of the agent dictionary |
| `language` | BCP-47 tag for the system speller, e.g. `"en-US"` or `"fr-FR"` (defaults to the OS default) |
| `suggest` | `true` (default) to include spelling suggestions for unrecognised words |

The agent dictionary and system spell-checker work as a layered pipeline: a word that matches the agent dictionary is accepted immediately; only words that fail (or when no dictionary is supplied) are forwarded to the OS spell-checker when enabled.

System spell-check backends:

| Platform | Backend | Notes |
|---|---|---|
| Windows 8.1+ | Win32 `ISpellChecker` COM API | Per-language; checks available via Settings → Language. ALL-CAPS words are checked in lowercase since Windows skips all-caps by default. |
| macOS | `NSSpellChecker` | Uses the system language or the `language` parameter |
| Linux | Hunspell `.dic` files or `hunspell` CLI | Reads `/usr/share/hunspell/` dictionaries; falls back to pipe mode |

Example combining an agent dictionary with system spell-check:

```json
{
  "op": "text_audit",
  "dictionary": ["VANNE", "CHAUDIÈRE", "POMPE"],
  "system_spellcheck": true,
  "language": "fr-FR",
  "suggest": true
}
```

The response includes a `system_speller` object with `enabled`, `available`, `backend`, and `language` fields, plus an `unrecognized_words` array with each word's `handle`, `position`, and optional `suggestions`.

**`text_replace`** (execute) performs the actual batch replacement with single-transaction undo. Add `"dry_run": true` to preview the result without mutating the document or pushing an undo entry.

### Smoke test

The stdio path is covered black-box by a Python script that draws two entities, exports them with `wblock`, plots them with `plot`, and checks the capability advertisement:


```sh
python3 docs/automation/serve_smoke.py target/debug/OpenCADStudio
```

## Capability areas

The automation surface is organised around the capability areas a CAD
automation client needs — application and documents, database objects, the
editor, events and plotting.

## REST API (`--http`) — for ordinary HTTP clients

`OpenCADStudio --http 8090` runs the same headless session behind a
resource-oriented REST surface on `http://127.0.0.1:<port>/api/v1`. Any
HTTP client works — curl, Python, C# `HttpClient`, JS `fetch`; there is no
SDK and nothing AI-specific. The server keeps one drawing session alive
across requests, binds loopback only, and serves its machine-readable
description at `GET /api/v1/openapi` (OpenAPI 3, embedded from
`src/rest_openapi.json`).

Every request carries `Authorization: Bearer <token>`; anything else is
answered `401 {"code":"unauthorized"}`. Loopback is shared by every process
and user on the machine, so the port alone proves nothing. Set the token
yourself with `OCS_API_TOKEN` before launching, or read the random one the
server prints on stderr at startup. No CORS headers are sent, so a web page
cannot drive or read the session. The same token guards `--serve --port`
(as a `"token"` field in each JSON line) and the GUI-hosted channel below.

```sh
export OCS_API_TOKEN=$(openssl rand -hex 32)
OpenCADStudio --http 8090            # start the REST server (headless)
curl -H "Authorization: Bearer $OCS_API_TOKEN" http://127.0.0.1:8090/api/v1/ready
```

### GUI-hosted REST channel (`--http` + file)

`OpenCADStudio.exe "<file>" --http 8090` boots the **normal editor** and
hosts a loopback REST channel on this very process, bound to
`http://127.0.0.1:8090/api/v1`: the **full REST API aimed at the live
session** — control the drawing (create, move, plot, query, records, …)
while the person keeps working, plus two person-in-the-loop picks only this
process can answer. Routes resolve through the same table as the headless
server, with the same ergonomics.

`GET /api/v1/state` caches the active `document_id` and later mutations
address the drawing without the caller repeating it; a stale cache (the
person switched documents) costs one state refresh and a retry, not an
error. `session_id` is not needed (the channel has no descriptor handshake;
a guessed value is stripped). Unknown POST paths are treated as automation
ops and forwarded — MCP-style, any op works; truly unrouted paths answer
`404 {"code":"unknown_route"}`.

On top of the shared surface, two **person-in-the-loop** picks exist only
on this channel — they need the GUI and the person at the screen:

| Call | Purpose |
|---|---|
| `POST /api/v1/getpoint` | Ask the person to pick one point; the connection stays open until they click (or Esc). |
| `POST /api/v1/user_select` | Ask the person to pick a sample set; the connection stays open until they press Enter (or Esc). |

Requests run one thread per connection, so a parked `getpoint`/`user_select`
never blocks other calls; a pick may park up to 30 minutes before the bridge
answers `response_timeout`.

**`getpoint`** — `{"prompt"}` is optional (shown on the command line):

```json
{"ok":true,"status":"completed","result":{"point":[125.5,64.25,0.0]}}
```

The next left-click in the drawing answers with the same snapped world
point a command would receive; **Escape** (or `{"op":"cancel"}`) answers
`{"ok":true,"status":"cancelled","result":{"cancelled":true}}`. While the
pick is pending, other mutations wait (`busy`), so `status:"running"` on a
poll means the person has not clicked yet.

**`user_select`** — interactive selection sampling: the person picks entities with the
normal gestures, **Enter** confirms, **Escape** cancels. The request body is
the `user_select` op verbatim (`type`/`layer` filter what counts as picked,
`prompt` replaces the command-line hint, `detail` is `summary`/`geometry`/
`full`, `clear` starts a fresh selection — all optional):

```json
POST /api/v1/user_select
{"request_id":"sample-1","type":"LINE","prompt":"Chọn đối tượng mẫu","detail":"full","clear":true}
```

The connection stays open while the person picks and answers with the same
payload the MCP/native callers see:

```json
{"ok":true,"status":"completed","result":{"cancelled":false,"count":1,"ignored":0,
 "handles":["2A"],"entities":[{"handle":"2A","type":"Line","layer":"0","start":[0,0,0],"end":[10,10,0],…}]}}
```

Escape (or `{"op":"cancel"}`) answers `status:"cancelled"` with
`{"cancelled":true,"count":0}`. Picks outside the `type`/`layer` filter are
deselected and reported in `ignored`.

**`get_selection` response** — `handle`/`type`/`layer`/`bounds` match the
`query` output exactly so clients share one parser; `text` is the
MTEXT-stripped string and `value` the raw one (both `null` for non-text
entities), and `block`/`position` identify an INSERT's block definition and
insertion point (`null` otherwise):

```json
{"ok":true,"status":"completed","result":{"count":2,"entities":[
  {"handle":"2A","type":"LwPolyline","layer":"CUT","bounds":{"min":[0,0,0],"max":[100,50,0]},"text":null,"value":null,"block":null,"position":null},
  {"handle":"31","type":"Block Reference","layer":"TITLE","bounds":{"min":[0,0,0],"max":[420,297,0]},
   "text":null,"value":null,"block":"A3","position":[0,0,0]}]}}
```

The read is passive — it never changes the selection, and the person can
keep working while the client polls.

### Endpoints

| Method & path | Purpose |
|---|---|
| `GET  /api/v1/ready` | Version, session id, active document id. |
| `GET  /api/v1/state` | Full editor state (documents, selection, command, camera). |
| `GET  /api/v1/capabilities` | Feature/collection advertisement incl. `operations`. |
| `GET  /api/v1/openapi` | OpenAPI 3 description of this whole surface. |
| `GET  /api/v1/documents` · `POST /api/v1/documents` | List; open `{"path":…}`, start from a template `{"template":…}` (a `.dwt`/`.dwg` file; the active drawing is replaced), or `Add()` a fresh untitled document (empty body) → **201**. |
| `DELETE /api/v1/documents/{id}?discard=true` | Close a document; `discard=true` drops unsaved changes, otherwise a dirty document is refused (`document_dirty`). |
| `GET  /api/v1/entities` | Query — `type`, `layer`, `detail`, `offset`, `limit`, `fields`, `handles`, `bounds`, `near`, `contains_point`, `intersections` (comma-separated) and `where` (a JSON-encoded property filter array, e.g. `[{"path":"/radius","op":"gt","value":2}]`). |
| `GET  /api/v1/entities/{handle}` | One entity, `detail:"full"`. |
| `POST /api/v1/entities` | Create a typed batch → **201** with `handles`. |
| `POST /api/v1/entities_set` | Atomically patch common properties over unique handles in one undo step. |
| `DELETE /api/v1/entities?handles=a,b` | Erase by handle (body `{"handles":[…]}` also accepted). |
| `POST /api/v1/entities/transform` | move/copy/rotate/scale/mirror/array. |
| `POST /api/v1/entities/copy-to` | Copy entities into another open document: `{"handles":[…],"document_id":target}` → **201** with the new handles. |
| `GET  /api/v1/entities/{h}/xdata?app=` · `PUT …/xdata/{app}` · `DELETE …/xdata/{app}` | Read / replace / remove extended data. |
| `POST /api/v1/blocks` | Define a block from entities (+ Insert); `"replace":true` drops a same-named definition first. |
| `DELETE /api/v1/blocks/{name}` | Delete a block definition and its children/markers; referenced blocks require `?force=true` to erase their INSERTs too. |
| `POST /api/v1/file-identity` | Stable per-document GUID (`{"renew":true}` mints a fresh one). |
| `POST /api/v1/groups` | Create a named group from handles → **201**. |
| `POST /api/v1/selection-sets` · `GET /api/v1/selection-sets/{name}` | Save a named selection set → **201**; recall it (`?select=true` also makes it the current selection). |
| `POST /api/v1/get_selection` | Read-only snapshot of the current selection (see [the GUI-hosted channel](#gui-hosted-rest-channel---http--file) below). |
| `GET  /api/v1/sysvars?names=a,b` · `POST /api/v1/sysvars` | Read sysvars (`{"get":[…]}` in the body also works) / set them (`{"set":{"ltscale":2.5}}`). |
| `GET  /api/v1/layouts` | List Model and paper layouts with canonical names, handles, current flags, and tab order. |
| `POST /api/v1/layouts` | Create a layout with default page setup without activating it → **201**. |
| `PATCH /api/v1/layouts/{name}` | Rename a paper layout with `{"new_name":…}`. |
| `DELETE /api/v1/layouts/{name}` | Delete a paper layout (one undo step). |
| `POST /api/v1/layouts/{name}/activate` | Make Model or a paper layout current (non-undoable view state). |
| `GET · PUT /api/v1/layouts/{name}/page-setup` | Read / write a layout's plot configuration (paper, orientation, fit/scale, center, offsets, area, window, plot style). |
| `GET /api/v1/xrefs` · `POST /api/v1/xref_{reload,unload,detach,bind,set_path,set_type}` | Fresh external-reference report · direct-reference lifecycle writes. |
| `POST /api/v1/dgn_import` | Direct, named-option DGN conversion without positional prompt replay. |
| `POST /api/v1/plot` · `/api/v1/wblock` · `/api/v1/images` | PDF export (`"layout":"all","per_page":true` writes one PDF per layout) · DWG/DXF export (`"template"` bases the new database on a file, `"normalize":true` shifts the export to the origin) · attach picture. |
| `POST /api/v1/commands` | Run one command line (`{"cmd":"LINE 0,0 10,10"}`). |
| `POST /api/v1/undo` · `/redo` · `/save` | Lifecycle (`/save` to a `*.dwt` path writes the template — DWG bytes). |
| `GET  /api/v1/layers` · `/header` · `/records?collection=…` | Database reads. |
| `POST /api/v1/{op}` | Generic passthrough for any automation op. |

Percent-encode every layout `{name}` path segment (for example, `Floor Plan` is
`Floor%20Plan`). Names resolve case-insensitively and responses return canonical
spelling; an unknown name returns `layout_missing`.

Status codes: `200`/`201` on success; `400` validation; `404` unknown route,
handle (`code:"entity_absent"`), layout (`code:"layout_missing"`), or reference
(`code:"xref_missing"`); `409`
stale state or GUI required; `503` busy. Every failure body keeps the symbolic
`code` and message, so
clients can branch on either. The server-generated `request_id` and the
retry-on-stale-state dance happen inside the REST layer — callers just do
HTTP.

### Walkthrough with curl

```sh
# 1. Create entities (the missing layer "FRAME" is created automatically;
#    the whole batch commits as one undoable step or not at all).
curl -s -H "Authorization: Bearer $OCS_API_TOKEN" -X POST http://127.0.0.1:8090/api/v1/entities \
  -H "Content-Type: application/json" \
  -d '{"entities":[
        {"type":"Line","start":[0,0],"end":[100,0],"layer":"FRAME"},
        {"type":"LwPolyline","vertices":[[0,0],[100,0],[100,60],[0,60]],"closed":true},
        {"type":"Text","value":"PAGE-01","position":[10,50],"height":3.0},
        {"type":"Circle","center":[80,30],"radius":5}
      ]}'
# → 201 {"ok":true,"status":"completed","result":{"handles":["63","64","65","66"],…}}

# 2. Verify: query it back.
curl -s -H "Authorization: Bearer $OCS_API_TOKEN" "http://127.0.0.1:8090/api/v1/entities?type=Line&detail=full"
# → {"ok":true,"entities":[{"handle":"63","start":[0,0,0],"end":[100,0,0],…},…]

# 3. Move the circle 10 units right.
curl -s -H "Authorization: Bearer $OCS_API_TOKEN" -X POST http://127.0.0.1:8090/api/v1/entities/transform \
  -H "Content-Type: application/json" \
  -d '{"handles":["66"],"action":"move","vector":[10,0]}'

# 4. Mark the text with extended data (RegApp "SPM" registered implicitly).
curl -s -H "Authorization: Bearer $OCS_API_TOKEN" -X PUT http://127.0.0.1:8090/api/v1/entities/65/xdata/SPM \
  -H "Content-Type: application/json" \
  -d '[{"code":1000,"value":"PAGE-01"},{"code":1070,"value":3}]'
curl -s -H "Authorization: Bearer $OCS_API_TOKEN" "http://127.0.0.1:8090/api/v1/entities/65/xdata?app=SPM"

# 5. Turn the two frame lines into a block definition + Insert.
curl -s -H "Authorization: Bearer $OCS_API_TOKEN" -X POST http://127.0.0.1:8090/api/v1/blocks \
  -H "Content-Type: application/json" \
  -d '{"name":"FRAME-MARK","base":[0,0,0],"handles":["63","67"]}'
# → 201 {"result":{"block":"FRAME-MARK","insert":"6B"}}

# 6. Save and prove persistence.
curl -s -H "Authorization: Bearer $OCS_API_TOKEN" -X POST http://127.0.0.1:8090/api/v1/save \
  -H "Content-Type: application/json" -d '{"path":"C:/out/session.dwg"}'

# 7. Filter entities by any property (RFC 6901 pointers, SQL-ish operators).
curl -s -H "Authorization: Bearer $OCS_API_TOKEN" "http://127.0.0.1:8090/api/v1/entities?type=Circle&detail=geometry&where=%5B%7B%22path%22%3A%22%2Fradius%22%2C%22op%22%3A%22gt%22%2C%22value%22%3A2%7D%5D"

# 8. Set and read back drawing sysvars.
curl -s -H "Authorization: Bearer $OCS_API_TOKEN" -X POST http://127.0.0.1:8090/api/v1/sysvars \
  -H "Content-Type: application/json" -d '{"set":{"ltscale":2.5}}'
curl -s -H "Authorization: Bearer $OCS_API_TOKEN" "http://127.0.0.1:8090/api/v1/sysvars?names=ltscale,mirrtext"

# 9. Provision a sheet with structured ops (no -LAYOUT scripting). Create
#    does not activate it, so make activation a separate explicit request.
#    Spaces and other reserved characters in path names are percent-encoded.
curl -s -H "Authorization: Bearer $OCS_API_TOKEN" -X POST http://127.0.0.1:8090/api/v1/layouts \
  -H "Content-Type: application/json" -d '{"name":"Floor Plan"}'
curl -s -H "Authorization: Bearer $OCS_API_TOKEN" -X POST http://127.0.0.1:8090/api/v1/layouts/Floor%20Plan/activate \
  -H "Content-Type: application/json" -d '{}'
curl -s -H "Authorization: Bearer $OCS_API_TOKEN" -X PUT http://127.0.0.1:8090/api/v1/layouts/Floor%20Plan/page-setup \
  -H "Content-Type: application/json" \
  -d '{"paper":"ISO_A4_(210.00_x_297.00_MM)","orientation":"landscape","fit":true,"center":true,"offset_x":5,"offset_y":5,"area":"layout"}'
curl -s -H "Authorization: Bearer $OCS_API_TOKEN" http://127.0.0.1:8090/api/v1/layouts/Floor%20Plan/page-setup
curl -s -H "Authorization: Bearer $OCS_API_TOKEN" http://127.0.0.1:8090/api/v1/layouts
# Plot every layout to its own PDF (one file per entry in result.files).
curl -s -H "Authorization: Bearer $OCS_API_TOKEN" -X POST http://127.0.0.1:8090/api/v1/plot \
  -H "Content-Type: application/json" \
  -d '{"path":"C:/out/plan.pdf","layout":"all","per_page":true}'

# 10. Save the drawing as a template (a .dwt is DWG bytes — same writer,
#     no lock held on the file) and start a fresh drawing from it.
curl -s -H "Authorization: Bearer $OCS_API_TOKEN" -X POST http://127.0.0.1:8090/api/v1/save \
  -H "Content-Type: application/json" -d '{"path":"C:/out/session.dwt"}'
curl -s -H "Authorization: Bearer $OCS_API_TOKEN" -X POST http://127.0.0.1:8090/api/v1/documents \
  -H "Content-Type: application/json" -d '{"template":"C:/out/session.dwt"}'

# 11. Second document, then copy entities across documents.
curl -s -H "Authorization: Bearer $OCS_API_TOKEN" -X POST http://127.0.0.1:8090/api/v1/documents -d '{}'   # a fresh document
curl -s -H "Authorization: Bearer $OCS_API_TOKEN" -X POST http://127.0.0.1:8090/api/v1/entities/copy-to \
  -H "Content-Type: application/json" \
  -d '{"handles":["63","67"],"document_id":2}'

# 12. Group the copies, save them as a named selection set, recall it.
curl -s -H "Authorization: Bearer $OCS_API_TOKEN" -X POST http://127.0.0.1:8090/api/v1/groups \
  -H "Content-Type: application/json" -d '{"name":"FRAME","handles":["63","67"]}'
curl -s -H "Authorization: Bearer $OCS_API_TOKEN" -X POST http://127.0.0.1:8090/api/v1/selection-sets \
  -H "Content-Type: application/json" -d '{"name":"frame-set","handles":["63","67"]}'
curl -s -H "Authorization: Bearer $OCS_API_TOKEN" "http://127.0.0.1:8090/api/v1/selection-sets/frame-set?select=true"

# 13. Close a document, discarding unsaved changes.
curl -s -H "Authorization: Bearer $OCS_API_TOKEN" -X DELETE "http://127.0.0.1:8090/api/v1/documents/2?discard=true"
```

The same lifecycle — create → verify → transform → xdata → block →
save → reopen → verify persisted → erase → undo, then where filters,
sysvars, structured layout list/create/read/rename/activate/delete, page setup,
percent-encoded names and per-page plotting, a `.dwt` template →
new-from-template round trip, a cross-document copy, groups and selection
sets, and a close-with-discard — runs as an automated black-box check:

```sh
python3 docs/automation/rest_smoke.py target/debug/OpenCADStudio
```

## Entity operations reference (protocol ops)

These are the underlying operations the REST routes call; every native
transport (stdio `--serve`, TCP, MCP, wasm) exposes them under the same
names and semantics. Angles are **degrees** on the wire; points accept
`[x,y]` (z=0) or `[x,y,z]`; handles are hexadecimal strings.

### `entities_create` — add entities

Batch of typed definitions, validated in full before anything commits; one
undo step; missing `layer`s are created and reported in `layers_created`.

| type | fields |
|---|---|
| `Line` | `start`, `end`, optional `thickness` |
| `Circle` | `center`, `radius` (≥ 0) |
| `Arc` | `center`, `radius` (> 0), `start_angle_deg`, `end_angle_deg` |
| `Spline` | `control_points` (more than `degree`) or `fit_points` (≥ 2), optional `degree` (1–10, default 3), `knots` (control points + degree + 1, non-decreasing), `weights` (one positive value per control point), `closed`, `periodic`, `rational`, `planar`, `linear` |
| `LwPolyline` | `vertices` (≥ 2), `closed`, optional `constant_width` |
| `Point` | `location` |
| `Text` | `value`, `position`, optional `height` (default 2.5), `rotation_deg`, `style` |
| `MText` | `value`, `position`, optional `height`, `width`, `rotation_deg`, `style` |
| `Insert` | `block` (must exist), `position`, optional `scale` (number or `[x,y,z]`, nonzero), `rotation_deg`, `attributes` (`{"TAG":"value"}`; tags are case-insensitive, the ones left out keep their default; unknown or constant tags are refused) |
| `Solid` | `corners` (3 or 4 `[x,y,z]`) |
| `Hatch` | `boundary` (≥ 3 points, closed), `solid`, or `pattern` (catalog name, default `ANSI31`), `pattern_scale`, `pattern_angle_deg` |

Every definition also accepts `layer` and `color` (ACI index). Response:
`{"handles":[…], "created":N, "layers_created":[…]}`. An invalid definition
(`unknown_entity_type`, `invalid_radius`, `invalid_vertices`, …) aborts the
whole batch with nothing committed.

### `entities_set` — atomic common-property batches

Apply one flat patch to every supplied handle in a single undo step:

```json
{"protocol":1,"op":"entities_set","request_id":"cleanup-1","document_id":1,
 "handles":["2E2","32D"],"layer":"Hranice katastru","color":"ByLayer",
 "linetype":"Continuous","linetype_scale":1.0,"invisible":false,
 "label":"Cadastral cleanup"}
```

Fields that are absent stay unchanged; at least one editable field is required.
`layer` and named `linetype` must already exist and resolve case-insensitively.
Colors accept `"ByLayer"`/`"ByBlock"`, ACI `0..256`, `{"Index":5}`,
`{"Rgb":{"r":24,"g":0,"b":0}}`, or `{"rgb":[24,0,0]}`. Handles must be unique
and every target must exist and be editable. Unknown fields, a bad handle, a
locked layer, or invalid values reject the entire request before history opens.

The result is `{requested,written,unchanged}`; `written` counts actual changes.
An identical repeat succeeds with `written:0` and creates no undo entry. One call
handles thousands of entities without plugin IPC chunking, and `label` names the
single undo group. Use generic REST `POST /api/v1/entities_set` or MCP
`ocs_execute`; no `-PROPERTIES`/Python prompt scripting is needed.

### `entities_delete` — erase entities

`{"op":"entities_delete","handles":[…]}` — every handle must exist
(`entity_absent` lists the missing ones and nothing is erased). One undo
step; `result.erased` counts the objects that are gone, and
`result.skipped` lists the ones that stay with a `reason` (`locked`,
`not_editable`, `sheet_viewport`). A repeated handle counts once.

### `clip` — cut to a boundary

`{"op":"clip","boundary":{"rectangle":[0,0,100,100]},"keep":"inside"}` cuts in
plan, as the `CLIPBOUNDARY` command does. `boundary` is one of `rectangle`
`[x1,y1,x2,y2]`, `polygon` `[[x,y],…]` or `handle` (a closed object); `keep` is
`inside` (default), `outside` or `both`; `handles` defaults to the selection,
or to the whole current space without one. `strict` changes nothing when any
object fails; `keep_type` (default true) keeps a cut polyface mesh a
polyface mesh; `include_invisible` (default false) clips invisible objects too.

`result.applied` says whether the drawing changed; `result.cut` lists each cut
object with its `pieces`, and `erased`, `unchanged` and `failed` (with a
`reason`; also in `unchanged`) the others. The whole clip is one undo step.

### `entities_transform` — move, rotate, scale, mirror

`{"op":"entities_transform","handles":[…],"action":…}` with, per action:

- `move` / `copy` — `vector:[dx,dy(,dz)]`; `copy` keeps the originals and
  returns the new handles in `result.created`.
- `rotate` — `center:[x,y]`, `angle_deg` (CCW positive).
- `scale` — `center`, `factor` (nonzero).
- `mirror` — `axis:[[x1,y1],[x2,y2]]` (points must differ); optional
  `"copy":true` to keep the originals.
- `array` — `rows`, `columns`, `row_spacing`, `column_spacing`; creates
  rows×columns−1 copies (the original counts as cell 0,0).

`result.affected` counts the addressed entities; `result.created` lists new
handles for copy/mirror-copy/array.

### `xdata_set` / `xdata_get` — extended data

`{"op":"xdata_set","handles":[…],"app":"SPM","data":[{"code":1000,"value":"PAGE-01"},{"code":1070,"value":7}]}` —
replaces that application's record on every handle and registers the APPID
table entry implicitly. Supported codes: `1000` string, `1003` layer name,
`1004` hex bytes, `1005` hex handle, `1010`–`1013` `[x,y,z]` (point,
position, displacement, direction), `1040`/`1041`/`1042` real, `1070` int16,
`1071` int32. An empty (or absent) `data` list removes the record — that is
the clear operation.

`xdata_get` is a **read**: `{"op":"xdata_get","handles":[…],"app":"SPM"}` →
`{"ok":true,"items":[{"handle":"65","xdata":{"SPM":["PAGE-01",7]}}]}` — no
`request_id`, no `document_id` needed.

### `block_define` / `block_delete` — block definition lifecycle

```json
{"op":"block_define","name":"MARK","base":[0,0,0],"handles":["63","67"],"insert_at":[0,0,0]}
{"op":"block_define","name":"MARK","base":[0,0,0],"handles":["6C"],"replace":true}
{"op":"block_delete","name":"MARK"}
```

BLOCK semantics: the sources move into the definition (flattened at
`base` = block origin) and one `Insert` is placed at `insert_at` (default
`base`), so the drawing looks unchanged while the entities became one
reusable block. Response: `{"block":"MARK","insert":"6B"}`. Names must be
unique and may not start with `*`. `"replace":true` drops a same-named
definition — its children, markers and inserts — inside the same undo step
before creating the new one: that is SPM's barcode re-import flow, so
`block_define` never fails with "already exists" on a re-import.
`block_delete` removes a definition completely (children, Block/BlockEnd
markers and the table record). A definition anything still points at — an
INSERT, a dimension-style arrow block, a multi-leader's block content — is
refused with `block_referenced` and the shared message text; add
`"force":true` to erase the referencing INSERTs in the same undo step and get
`result.references` with the number that were overridden. `result.erased`
counts every entity the step removed. Unknown names are `block_missing`,
`*`-prefixed layout records, anonymous and xref definitions are
`block_protected`, and a block with an open BEDIT session is `block_in_edit`.
Definitions survive save/open round trips
and are consumable by `wblock` (by block name) and `INSERT` creation via
`entities_create`.

### `file_identity` — per-document GUID

```json
{"op":"file_identity"}                     → {"identity":"<guid>","created":true}
{"op":"file_identity"}                     → {"identity":"<same guid>","created":false}
{"op":"file_identity","renew":true}        → {"identity":"<new guid>","created":true}
```

A stable RFC 4122 v4 GUID per drawing, minted on first call and rewritten
only with `"renew":true`. The identity lives on a single invisible marker
text (height 0.0001) at the origin carrying the XData application
`SPMDOCUNIQUE` — exactly how SPM.ACAD marks files — so it survives
save/open round trips and travels with clones that include the marker.
`GET /api/v1/state` also reports the document's `hand_seed` (the DWG handle
seed, hex).

### `view_focus` — GUI sessions

```json
{"op":"view_focus","handles":["65"],"highlight":true}
```

Fits the entities into the view and selects them. Headless servers refuse
with `code:"gui_required"`; REST clients get HTTP 409.

### `dgn_import` — direct, prompt-free DGN conversion

```json
{"protocol":1,"op":"dgn_import","request_id":"dgn-1","document_id":1,
 "path":"draco-dgn-in-7.dgn","model":"Default","units":"Master",
 "mapping":"Standard","codepage":1250}
```

This invokes the same conversion and placement pipeline as `-DGNIMPORT`,
without positional prompt answers. The model is read and converted off the UI
thread, and an import into a new drawing is also built there; the operation
settles once the import is placed (a large file replies `accepted`, polled
with `operation`). If the new drawing is edited, saved or closed before the
import is built, the import opens in another new drawing, and the operation's
`state.document_id` names that drawing; `cancel` while it is built drops the
import and leaves the new drawing empty. Model names resolve
case-insensitively and omitted model selects the first design model. Units are
`Master`/`Sub`; mapping is `Standard` (the command's `;codepage=N` suffix is
accepted, with an explicit numeric `codepage` taking precedence). The result
contains canonical `model`, `path`, and `entities`: the number of top-level
converted model entities, excluding block-definition members and later
reference attachments.

Failures include `invalid_dgn`, `model_missing` (with `available_models`),
`invalid_units`, `invalid_mapping`, `invalid_codepage`, and `empty_dgn_model`.
Validation finishes before a new tab or undo entry is created. Target-drawing,
text-node, duplicate-naming, and reference choices follow the same saved DGN
import settings as the command. The positional command and dialog remain
available as fallbacks. Use generic REST `POST /api/v1/dgn_import` or MCP
`ocs_execute`.

### `xrefs` / `xref_*` — structured external-reference lifecycle

```json
{"op":"xrefs"}
{"protocol":1,"op":"xref_set_type","request_id":"xr-1","document_id":1,
 "id":"8F","reference_type":"overlay"}
{"protocol":1,"op":"xref_set_path","request_id":"xr-2","document_id":1,
 "id":"8F","path_type":"relative"}
{"protocol":1,"op":"xref_reload","request_id":"xr-3","document_id":1,"id":"8F"}
```

`xrefs` is a passive, fresh read returning `{count,xrefs[]}`. Rows expose
`id`, `name`, `kind`, `format`, `reference_type`, `status`, raw `saved_path`,
`resolved_path`, `parent_id`, `nested`, `size_bytes`, and `modified_unix_ms`.
The list includes direct and nested drawing xrefs, linked raster images,
underlays, and point clouds; embedded images are not external references.

The six envelope mutations operate on one direct `id` in the active document:
`xref_reload`, `xref_unload`, `xref_detach`, `xref_bind`, `xref_set_path`, and
`xref_set_type`. Actual changes use one undo step. `xref_set_path` takes
exactly one of `path` or `path_type` (`full`/`relative`/`none`) and never
reloads implicitly; its result includes `reload_required`. `xref_set_type`
takes `reference_type:"attach"` or `"overlay"`. `xref_unload` reports whether
loadedness is `session_only`; bind reports the local `block` and `unremapped`
count. Repeating an unchanged path, type, or unload creates no history.

Nested rows are read-only (`xref_nested_read_only`), unknown IDs return
`xref_missing`, and invalid kind/action pairs return `xref_kind_unsupported`.
Native protocol and REST requests reject misspelled fields with
`unknown_xref_field`; MCP preflight reports them as tool validation errors.
Reload failures preserve existing content and include diagnostics. DWG/DXF
xrefs support reload, bind, and type changes; raster reload and non-DWG
bind/type changes are refused explicitly. Structured attach is not exposed
until INSERT failure can be rolled back atomically; create references with the
existing `XATTACH` command, then manage them with these operations. REST uses
`GET /api/v1/xrefs` and `POST /api/v1/{operation}`; MCP uses `ocs_read` and
`ocs_execute`.

### `action` — the UI toggles and the open dialogs

```json
{"op":"action","name":"grid","value":"on"}
```

Toggles need no other field. Most other actions take one `value`. These
actions take other fields:

| Action | Fields |
|---|---|
| `layer_visible`, `layer_locked`, `layer_frozen`, `layer_current` | `layer`: the name of the layer |
| `pointer_*` | `x`, `y`: viewport pixels |
| `dialog_answer` | `tag`: the tag or the caption of the row; `value`: its text |
| `dialog_page` | `page`: `next` or `previous` |
| `dialog_inspect` | `dialog`: the dialog to read; without it, the one in front |
| `customize_toolbar` | `value`: the toolbar; `item`: the index of the button to select |
| `ifc_plan` | `storey`, `view_kind`, `angle`, `reversed`, `height`, `depth`, `output`, `layers`, `placement`, `x`, `y`, `rotation`, `dragging` |

Over MCP, a field that is not in this table gives a warning. Managed mode
refuses it.

UI toggles go by name. The open import dialogs are driven field-by-field: the
DGN Import window answers `dgn_import_dialog` with
`value="path=<file>"`, `"model=<index>"`, `"target=new|current"`,
`"conflict=prefix|ignore"`, `"units=master|sub"`, `"explode=on|off"`,
`"code_page=<windows page>"` (e.g. `1252` default, `1250` Central European,
`932` Shift-JIS, `65001` UTF-8), `"references=translate|ignore|underlay"`,
`"existing=prompt|overwrite|keep"`, `"mapping=layer|linetype|lineweight|color"`,
then `"ok"` to import or `"cancel"`. The window must already be open — run
`DGNIMPORT` (or open the Import File dialog and pick a DGN) first.

`dialog_ok`, `dialog_cancel` and `dialog_discard` press the buttons of the
Customize window (`CUI`, `customize_toolbar`) too:

- `dialog_ok` applies the changes and closes the window.
- `dialog_discard` closes it without the changes.
- `dialog_cancel` closes it when nothing changed. With changes the window
  asks first, as it does for the user: answer with `dialog_ok` (apply),
  `dialog_discard` or `dialog_cancel` (back to the window).
- A smaller dialog in front of the window takes `dialog_ok` and
  `dialog_cancel` first. One that has no such button answers `no_dialog`.

`ribbon_tab` selects a tab that the user can see. A tab that the workspace
leaves out, that the user hid, or that needs another selection answers
`tab_hidden`; a tab that does not exist answers `no_tab`.

## Document, sheet and organization operations (protocol ops)

Same envelope conventions as the entity operations: `protocol:1`,
caller-generated `request_id`, `document_id` addressing, one undo step.
Angles stay **degrees** on the wire everywhere below.

### `close` — close a document

```json
{"protocol":1,"op":"close","request_id":"cl-1","document_id":1,"discard":true}
```

Closes the addressed document. A document with unsaved changes is refused
with `code:"document_dirty"` unless `"discard":true`; an unknown document id
is `document_closed`. The last tab is replaced by a fresh empty drawing, so
the session always keeps one document. `result.closed` reports the outcome.
`activate`, `close` and `entities_copy_to` are exempt from the
active-document guard — they may address any open document.

### `sysvar` — read and write system variables

```json
{"protocol":1,"op":"sysvar","request_id":"sv-1","document_id":1,"set":{"ltscale":2.5,"clayer":"Walls"}}
{"protocol":1,"op":"sysvar","request_id":"sv-2","document_id":1,"get":["ltscale","extmax"]}
```

`set` applies a JSON object of name → value pairs atomically (unknown names
→ `unknown_sysvar`, wrong values → `invalid_sysvar_value`, nothing partial).
`get` (also with an omitted list = every readable name) returns
`result.values`. The registry:

| var | meaning | writable |
|---|---|---|
| `ltscale` | global linetype scale (positive) | ✓ |
| `celtscale` | current-entity linetype scale | ✓ |
| `clayer` | current layer (must exist) | ✓ |
| `ctextstyle` | current text style (must exist) | ✓ |
| `textsize` | default text height | ✓ |
| `filletrad` | fillet radius (≥ 0) | ✓ |
| `mirrtext` | mirror-text flag (`0`/`1`) | ✓ |
| `insunits` | insertion units (integer) | ✓ |
| `osmode` | object-snap bitmask (integer) | ✓ |
| `pdmode` / `pdsize` | point display mode / size | ✓ |
| `extmin` / `extmax` | model-space extents `[x,y,z]` | read-only |
| `constraintstatus` | active space's constraint state: `{scope, constraint_count, enabled_count, dof}` | read-only |

### Layouts and page setups

Use the structured layout operations rather than scripting `-LAYOUT`. Creation
adds a layout with the default page setup, a sheet viewport, and the normal
initial model viewport when `LAYOUTCREATEVIEWPORT` is enabled, but deliberately
does **not** activate it; compose `layout_create` with `layout_activate` when
the new sheet should become current:

```json
{"op":"layouts"}
{"protocol":1,"op":"layout_create","request_id":"lc-1","document_id":1,"name":"PLAN"}
{"protocol":1,"op":"layout_activate","request_id":"la-1","document_id":1,"name":"plan"}
{"protocol":1,"op":"page_setup_set","request_id":"ps-1","document_id":1,"layout":"PLAN",
 "paper":"ISO_A4_(210.00_x_297.00_MM)","orientation":"landscape","scale":"1:100","center":true,
 "offset_x":12.5,"offset_y":-4.0,"area":"window","window":[0,0,210,297],"plot_style":"monochrome.ctb"}
{"op":"page_setup_get","layout":"PLAN"}
{"protocol":1,"op":"layout_rename","request_id":"lr-1","document_id":1,"name":"PLAN","new_name":"Floor Plan"}
{"protocol":1,"op":"layout_delete","request_id":"ld-1","document_id":1,"name":"floor plan"}
```

The passive `layouts` read returns `current`, `count`, and `layouts[]`; each
entry contains `name`, `handle`, `current`, `model`, and `tab_order`.
`page_setup_get` returns the canonical `layout` and a `page_setup` containing
`initialized`, `paper`, `paper_width_mm`, `paper_height_mm`, `rotation`,
`orientation`, `scale` (`numerator`, `denominator`, `fit`), `center`,
`plot_style`, `area`, `view`, `window`, `offset_x`, and `offset_y`.

`page_setup_set` keeps its existing request shape: explicit fields win and all
others retain their stored values. In particular, `offset_x`/`offset_y` (mm),
`area`, and `window` are applied, and an orientation-only update preserves the
rest of the setup. `paper` resolves through the paper catalog; sizing is
`"fit":true` or a positive `"scale":"paper:drawing"` ratio such as `"1:100"`.
Orientation accounts for the medium's natural orientation. `area:"window"`
requires a finite, positive-size `window` on every transport. Any normal initial
viewport creation belongs to the undoable create/page-setup write, never to
activation. The stored setup is what `plot` consumes when its own fields are absent.

Layout names resolve case-insensitively and responses return their canonical
spelling. Unknown names are `layout_missing`, duplicates are `layout_exists`,
blank create names or `new_name` values are `name_required`, and invalid
characters or excessive length are `invalid_layout_name`. Model appears in
`layouts` and can be activated, but renaming or deleting it returns
`layout_protected`. Rename and delete each create one undo step; activation is
non-undoable view state, and both reads are passive.

Over MCP, use `ocs_read` with `op:"layouts"` or `op:"page_setup_get"`
(`parameters.layout`) and `ocs_execute` for the mutations. The operations are
listed by `capabilities.operations` and in the MCP tool schemas.

### Templates — start from and save as `.dwt`

```json
{"protocol":1,"op":"new","request_id":"nt-1","template":"C:/tpl/base.dwt"}
{"protocol":1,"op":"wblock","request_id":"wb-1","document_id":1,"path":"C:/out/x.dxf","handles":["2A"],"template":"C:/tpl/base.dwg"}
```

`new` with `"template"` starts an untitled drawing from a `.dwg`/`.dxf`/
`.dwt` file: tables, styles and entities come from the template and the
document keeps no source path (`result.total` counts the imported
entities). A `.dwt` file is **DWG bytes** — the same binary DWG writer
produces it through a hidden scratch file that is renamed into place, so
no lock is held on the target and a save can never leave a half-written
template. `wblock` with `"template"` bases the exported database on the
template's tables/styles instead of the source drawing's.

### `entities_copy_to` — copy into another document

```json
{"protocol":1,"op":"entities_copy_to","request_id":"cp-1","document_id":2,"handles":["2A","31"]}
```

Copies the entities from the active document into the open document
addressed by `document_id`. Every handle must exist in the source
(`entity_absent` otherwise); the target must be open (`document_closed`).
The dependencies the interactive copy carries travel along: layer, linetype
and style records the copy needs, and the block definition the source holds
for a copied reference — transitively, with its object graph. A reference
whose definition the source itself does not hold stays a dangling reference,
as it does when the drawing is loaded, and the audit reports it.
`result.created` lists
the new handles in the target, `result.count` their number. Combined with
an empty `POST /documents` (REST) this is the multi-document assembly
workflow.

### `group_create` — named groups

```json
{"protocol":1,"op":"group_create","request_id":"g-1","document_id":1,"name":"FRAME","handles":["2A","31"]}
```

Creates an anonymous-group-record-backed named group over existing handles
(`entity_absent` if any is missing). `result` reports the `group` name and
its object `handle`.

### `selection_set_save` / `selection_set_load` — SelectionSet reuse

```json
{"protocol":1,"op":"selection_set_save","request_id":"s-1","document_id":1,"name":"frame-set","handles":["2A","31"]}
{"protocol":1,"op":"selection_set_load","request_id":"s-2","document_id":1,"name":"frame-set","select":false}
```

Named sets are saved in the drawing (dictionary `OCS_NAMED_SELECTIONS`), so
they open with the file; they are the sets the `NAMEDSEL` command saves and
recalls. `save` keeps the handles of objects that are in the drawing, in one
undo step, and returns them (`count`); a name that exists already (without
case) is replaced. A bad name is `invalid_value`, and no live handle is
`entity_absent`. `load` finds the name without case and, with
`"select":true` (the default), also makes the entities the current selection
(`result.selected` counts). Unknown names are `selection_set_missing`.

### `user_select` — ask the person at the screen to pick entities

```json
{"protocol":1,"op":"user_select","request_id":"us-1","document_id":1,"type":"CIRCLE","layer":"Equipment","prompt":"Pick the equipment circles","detail":"full","clear":true}
```

Hands the screen to the person operating the GUI: they pick entities with the normal gestures and **Enter confirms,
Escape cancels**. The operation resolves only after that answer — pollers
see `status:"running"` the whole time, and every other mutation waits, so
treat `running` as "the person is still picking", not as a hang. When they
confirm, `result` carries `cancelled:false`, the picked `handles` and the
matching `entities` with their attributes (`detail`: `summary`, `geometry`
or `full` — default `full`, the whole entity object). Escape answers
`cancelled:true` with empty lists; an immediate Enter with nothing picked
is an empty answer.

Optional filters: `type` / `layer` gate the *answer*, not the gestures —
picks outside the filter are deselected at confirm time and counted in
`result.ignored`. `prompt` replaces the on-screen instruction, `clear`
(default `true`) starts from an empty selection, and `detail` controls the
attribute depth. Requires the desktop GUI (headless `--http`/`--serve`
sessions answer `gui_required` — there is nobody at a screen to ask).

### `plot` per-page publishing

`{"op":"plot", …, "layout":"all","per_page":true}` writes **one PDF per
layout** instead of one multi-page document, returning `result.files`
(`[{path,…},…]`) — one entry per layout, ready for sheet-by-sheet delivery.
Without `per_page` the result stays `{path, pages, page_sizes}`.

### `query` `where` — property filters

```json
{"op":"query","type":"Circle","detail":"geometry",
 "where":[{"path":"/radius","op":"gt","value":2},{"path":"/layer","op":"eq","value":"Walls"}]}
```

`where` filters query results on the returned entity JSON using RFC 6901
JSON Pointer paths: `/layer` works at every detail, geometry fields such as
`/radius` use `detail:"geometry"`, and serialized fields such as
`/properties/common/color/Index` use `detail:"full"`. Legacy raw-property paths
such as `/common/layer` remain accepted as a fallback. Supported operators are
`eq`, `ne`, `lt`, `lte`, `gt`, `gte`, `contains`, `starts_with`,
`ends_with`, `in`, `exists`, `not_exists`. Filters combine with
AND and are validated up front (a bad pointer or unknown operator fails the
query before any entity is inspected). The same filter shape works over the
REST `GET /entities?where=<json-encoded>` parameter. Hatch queries expose
their loop definitions under `properties` so boundaries can be read back.
