# `ocs_plugin_api` — Internal Architecture

Internal-facing architecture documentation for `crates/ocs_plugin_api`. For plugin-author tutorials see [`README.md`](./README.md); for host/plugin integration design goals see [`../../docs/plugin-architecture.md`](../../docs/plugin-architecture.md).

---

## Overview

`ocs_plugin_api` is the stable, semver-versioned contract between the Open CAD Studio host and add-on plugins. The crate is intentionally split into two tiers:

| Tier | Feature | Dependencies | Purpose |
|------|---------|--------------|---------|
| **Core** | default | none | `PluginManifest`, `ApiVersion`, ribbon vocabulary, type registry, version info. Engine crates and external tooling can depend on this cheaply. |
| **Runtime host surface** | `host` | `document`, `interprocess`, `memmap2`, `rkyv`, etc. | `HostApi`, `BuiltinPlugin`, out-of-process spawn, IPC, shared-memory snapshots, runner. |

The host and each plugin run in separate OS processes. The host re-executes itself in `--ocs-plugin-runner` mode, the runner dynamically loads the plugin `cdylib`, and the two sides talk over a local socket. Process isolation keeps plugin crashes from affecting the host or other plugins.

---

## API 47 — host operation frames and registry

A plugin runs a host operation through one generic request, answered by one
generic response:

- `PluginRequest::OpInvoke { request: Box<OpRequest> }` (wire tag 72) and
  `PluginResponse::OpResult(Box<OpResponse>)` (wire tag 59), appended at the
  enum tails (`ipc/protocol.rs` pins both tags).
- `HostApi::op_invoke`, appended at the trait tail and forwarded by the
  client implementations. The host's registry entry point is
  `src/app/plugin/ops.rs`.
- [`src/ops.rs`](src/ops.rs): the frame types, the caps, and the functions
  that check a request or a response against them.

A request names an op (`family.name@major`) and carries items: an id and the
JSON *text* of the arguments. The frames are bincode, which cannot read a
self-describing value, so arguments and summaries are bounded JSON text, and
an op over document data parses the text against its own schema. No such op
exists in API 47.

Caps: 256 items and 256 KiB per request, 1 MiB per response, 64 KiB of JSON
text per item, 64 field errors per rejected item, 200 characters of text.
Each op of the registry declares caps that are equal or tighter. They are
held in three places: the client checks a request before sending it; the
host checks the encoded size of a request when it arrives; and the host
checks a response before sending it.

Known limit of the receive path: the transport accepts a message of up to
1 GiB and decodes a whole plugin message before any op code runs, so a
message above the op caps is allocated first and refused after decoding.
This is how every plugin request is received today, not only the op frames.
`decode_op_request` and `decode_op_response` in `ops.rs` show the byte check
before decoding on its own; they are used by tests. A limit that is applied
before a message is read is a change to the transport and is not part of
API 47.

Rules of the host's answer (`ipc/server.rs`, `answer_op_invoke`):

- A request that breaks a rule is refused with one reason for each of its
  first 256 items. A frame with too many items is refused without an answer
  that repeats the excess.
- A host answer is forwarded only when it names the request id and exactly
  one verdict per item; otherwise the request is refused as not answered.
- The answer is checked against the response cap before it is sent.

What API 47 serves: one op, the catalog read `ops.catalog@1`. It needs no
host state, reads no document data and needs no plugin identity. Any other op
is refused by name. The undo settings are part of the frame, and a read
refuses them. The rule that a mutating request opens exactly one undo step
is not implemented yet; the first mutating op implements it.

Tests in `ops.rs` round-trip the frames, hold every cap, run random bytes
through the decoders, and trace the wire shape of the frames against an
allowlist (text, small integers and the frame types only), so no document,
entity, geometry or record type can enter a frame. Tests in
`ipc/server.rs` send the frames through the plugin request codec and check
the host's answers, including an oversized request and an answer that does
not match its request.

The bridge lists the catalog through `ocs_read` with `op: plugin_ops`. It
adds no tool of its own and cannot run an op yet.

Note for later entries: `wire_schema()` (the wire fingerprint) hashes the
document codec types only, so adding a frame does not change it.

## API 47 — plugin declarations and the record write gate

At spawn, the host asks every plugin that declares API 47 or newer for its
declarations: `HostRequest::GetDeclarations` (wire tag 22) and
`HostResponse::Declarations` (wire tag 16), appended at the enum tails
(`ipc/protocol.rs` pins both tags). Older runners are never sent the request
— they could not decode it. The text is stored
(`PluginProcess::declarations()`) and parsed once at spawn
(`PluginProcess::declarations_json()`); it is never re-parsed per call.

The keys the host reads today: `record_schemas`, a list of
`{ "app", "schema_version", "schema" }` entries. The `capabilities` key is
carried by the frame and read by no code yet.

A schema describes an application record in its JSON form
(`records.rs`, `xdata_record_json`): an array with one entry per value, in
record order — a string as a string, a number as a number, a point as three
numbers, a handle as its hexadecimal digits, binary data as an array of
numbers. Only schemas whose `app` is named in the same plugin's manifest
(`xdata_apps`) count.

The gate is `HostApi::check_plugin_record_write` (appended at the trait
tail; the default accepts every write). The host's implementation,
`src/app/plugin/record_schemas.rs`, checks the calling plugin's identity, the
record bounds and the schema, and the IPC dispatch runs it on every path
that writes application records on entities: the record write
(`WriteRecord`), a single entity add (`AddEntity`, `AddEntities`), a single
entity replace (`UpdateEntity`) and the batched replace (`UpdateEntities`).
A refusal pushes the reason to the host's error log and nothing is written:
the write answers `false`, a refused add answers a null handle, and a
refused entity of a batch answers `false` or a null handle while the rest of
the batch proceeds.

The ownership rule: only the plugin that declared a schema may write the app
under it; another plugin's write is refused. Validation is not limited to
the declaring plugin's own write path — every plugin write of that app goes
through the gate, because the dispatch passes the transport's authenticated
plugin id.

The gate refuses (fail-closed) when:

- the declarations of a manifest-naming plugin cannot be read: text that is
  not valid JSON, or a malformed `record_schemas` entry (no text `app`, a
  non-number or over-range `schema_version`, a `schema` that is neither
  object nor array);
- the schema is outside the bounded limits: more than 10,000 nodes, deeper
  than 32 levels, any `$ref`, `$dynamicRef` or `$recursiveRef` keyword, or a
  `pattern` longer than 256 characters;
- the schema does not compile;
- the record carries more than 4,096 JSON values.

A matching record reports at most 64 field errors, each with its path inside
the record form. Compiled validators are cached per (process identity, app
name, schema version); a process identity is unique per spawn and never
reused, so a reloaded plugin is never served its predecessor's validator.

XRecords under dictionary paths (`CreateXRecord`, `UpdateXRecord`, and the
batched `UpdateXRecords`) have no application name, so no schema applies to
them and they are not gated.

## API 19 — styled text and SVG images in dialogs and panels

API v19 appends two presentation controls to `DialogControl`:

- `StyledText { text, style, align_h }` with `TextStyle` = `normal`, `muted`,
  `strong`, `heading`, `success`, `warning`, `danger`. The host maps the style
  onto its theme (bold weight, a larger heading size, the theme's own
  success/warning/danger colour moved in hue only as far as it needs to read
  on the panel surface), so plugins state intent rather than colours.
- `Svg { id, svg, height }`: a static, plugin-rendered SVG document (for
  example a chart), scaled to the available width keeping its aspect ratio,
  or to `height` logical pixels. The handle is parsed once when the panel or
  dialog is registered or updated, not per frame. External references are not
  loaded.

Both are display only: they contribute no `DialogValue` and no snapshot value
(an `Svg` id is declared for duplicate-id checks and `Visible` updates). They
are appended at the enum tail, so every older variant keeps its bincode tag
and older plugins decode unchanged; a v18 host cannot decode them, so a plugin
that sends them declares v19.

Implementation references: `dialog.rs` (`TextStyle`, the two variants and a
wire-tag test), `src/ui/window/plugin_dialog.rs` (`styled_text`,
`svg_image`, `collect_svg_handles`, shared with the panel renderer) and
`src/ui/window/plugin_panel.rs`.

## API 18 — synchronous panel form snapshots (2026-11-11)

API v18 adds `PanelSnapshot` and `HostApi::panel_snapshot` so a normal,
document-bound command can read a registered docked panel's complete current
form. The snapshot contains typed `DialogValue`s, exact raw text for
text/number/file controls, collection errors, the host-authenticated panel
owner and the serving session's real tab id. It is an input candidate, never
document truth: the plugin must re-read its records, validate ownership and
run its own geometry/proof gates before writing. A malformed or incomplete
form is rejected, not defaulted.

`PanelAction` remains an asynchronous notification and never becomes a
document write channel. Existing `PanelDef`, registration, update, toggle,
class mirrors, legacy callbacks and API-v16 plugins remain supported. The new
IPC `PluginRequest::PanelSnapshot` / `PluginResponse::PanelSnapshot` variants
are appended at enum tails. An old v17 host refuses a v18-only plugin rather
than accepting a request it cannot decode; a host without the method refuses
the snapshot without a document write. The transport's authenticated plugin
id is used by `register_panel_for_plugin`, `update_panel_for_plugin`,
`toggle_panel_for_plugin` and `panel_snapshot_for_plugin`; title/command
aliases remain owner-checked. The built-in Reset action preserves ownership.

The host does not auto-commit form values, create an IFC undo scope, or infer
a record transaction. The ordinary command's plugin owns its records,
candidate proofs, display refresh and exactly its own undo scope. Panel
refresh on selection is a read-only projection, never a record mutation.

Implementation references: `dialog.rs` (`PanelSnapshot`), `host.rs` (appended
`HostApi` methods), `ipc/protocol.rs` (appended variants), `ipc/server.rs`
(authenticated forwarding), `ipc/client.rs` and `ipc/v4/client.rs`
(forwarding), `src/ui/window/plugin_panel.rs` (recursive collection), and
`src/app/plugin_host/` (owner/tab-bound snapshots). Tests cover nested
controls, raw numeric drafts, duplicate ids, transport ownership, idempotent
registration, Reset, aliases and two-document tab isolation.

## Module map

| Module | Responsibility |
|--------|----------------|
| [`src/manifest.rs`](src/manifest.rs) | `API_VERSION`, `API_VERSION_MIN_SUPPORTED`, `ApiVersion` compatibility, runtime `OCS_PLUGIN_MAX_API_VERSION` gate. |
| [`src/ribbon`](src/ribbon) | `CadModule` trait and plain-data ribbon types (`RibbonGroup`, `ToolDef`, `IconKind`, `ModuleEvent`). |
| [`src/host.rs`](src/host.rs) | `HostApi` plugin-facing runtime trait, `BuiltinPlugin` entry-point trait, `export_plugin!` macro, `HostNotification`, `PluginNotification`. |
| [`src/ipc/mod.rs`](src/ipc/mod.rs) | IPC layer public exports. |
| [`src/ipc/protocol.rs`](src/ipc/protocol.rs) | V2/V3 request/response enums (`HostRequest`, `HostResponse`, `PluginRequest`, `PluginResponse`), `RunnerHandshake`, `PLUGIN_TOKEN_ENV`. |
| [`src/ipc/transport.rs`](src/ipc/transport.rs) | Length-framed bincode send/recv over `interprocess::local_socket::Stream`. |
| [`src/ipc/client.rs`](src/ipc/client.rs) | Plugin-side V2/V3 `IpcClient` and `PluginHostApi` proxy. |
| [`src/ipc/server.rs`](src/ipc/server.rs) | Host-side handler that applies a `PluginRequest` to a `HostApi` implementation. |
| [`src/ipc/v4`](src/ipc/v4) | Multiplexed V4 protocol: frames, notifications, correlation ids. |
| [`src/ipc/proxy.rs`](src/ipc/proxy.rs) | Optional TCP request proxy for plugin child processes. |
| [`src/process.rs`](src/process.rs) | `PluginProcess` lifecycle: spawn, handshake, call, timeouts, `NullHost`, io draining. |
| [`src/process/manager.rs`](src/process/manager.rs) | `PluginManager`: owns loaded plugins, dispatch routing, notification broadcast, V4 gating. |
| [`src/process/v4.rs`](src/process/v4.rs) | Host-side V4 connection and reader thread. |
| [`src/runner.rs`](src/runner.rs) | Runner entry point and V2/V3 vs V4 request loops; loads cdylib via `libloading`. |
| [`src/shm.rs`](src/shm.rs) | Shared-memory document snapshot layout, `DocumentSnapshotStore`, `SharedDocumentReader`, V3/V4 view data. |
| [`src/host_v4.rs`](src/host_v4.rs) | Host-side per-tab V4 snapshot manager. |
| [`src/type_registry.rs`](src/type_registry.rs) / [`src/type_registry_types.rs`](src/type_registry_types.rs) | Build-time `serde-reflection` registry, embedded JSON, schema types. |
| [`src/version_info.rs`](src/version_info.rs) | Embedded version metadata and codec (`acadrust`) source-compatibility helper. |

---

## Versioning and ABI stability

- `API_VERSION` (currently `6`) is the host's advertised major.
- `API_VERSION_MIN_SUPPORTED` (currently `2`) is the oldest plugin major the host loads.
- `OCS_PLUGIN_MAX_API_VERSION` can cap the accepted major at runtime (e.g. `5` to disable V6).
- A plugin built against major `N` runs on a host whose major is `>= N` because new vtable entries and enum variants are appended at the end.
- V4 introduces the **codec gate**: plugins targeting API v4 or later must resolve the same codec (`acadrust`) source as the host (see [`src/version_info.rs`](src/version_info.rs)).
- V5 introduces `BuiltinPlugin::on_load` and tab-keyed document paths.
- V6 appends typed system-variable access to `HostApi`; the host currently
  supports `CLAYER`, `SNAPANG`, `HPNAME`, `HPSCALE` and `HPANG` (plus a
  read-only `CTAB`).

The runtime enforces three gates:

1. `ocs_plugin_api_version()` exported by the cdylib must be within `[API_VERSION_MIN_SUPPORTED, effective_max_api_version()]`.
2. For v4+, `acadrust_sources_compatible(host_acadrust_source(), plugin_acadrust_source)` must be true.
3. For v4+, the plugin must declare `rustc_version`, and `rustc_versions_compatible(host_rustc_version(), plugin_rustc_version)` must be true.

---

## Process model

```mermaid
sequenceDiagram
    participant PM as PluginManager (host)
    participant PP as PluginProcess (host)
    participant R as Runner child
    participant L as Plugin cdylib

    PM->>PP: spawn(cdylib_path, host)
    PP->>PP: create local socket listener
    PP->>R: spawn --ocs-plugin-runner <socket> <cdylib>
    R->>L: unsafe { load(cdylib_path) }
    L-->>R: Box<dyn BuiltinPlugin>
    alt API v4+
        R->>PP: connect + RunnerHandshake::TokenV4
        PP->>PP: verify token + V4 protocol/API gate
    else API v2/v3
        R->>PP: connect + RunnerHandshake::Token
        PP->>PP: verify token
    end
    opt API v5+
        R->>L: on_load(HostApi)
    end
    PP->>R: HostToPlugin::Request(GetManifest)
    R->>L: manifest()
    L-->>R: PluginManifest { api_version }
    R-->>PP: HostResponse::Manifest
    PP->>PP: verify api_version + ABI metadata gates
    alt accepted
        PP-->>PM: success, keep alive
    else rejected
        PP->>R: Shutdown
        PP-->>PM: error
    end
```

Key invariants:

- The runner process is the host binary re-executed with special CLI args, so runner and host share the same `ocs_plugin_api` build.
- The plugin cdylib is `dlopen`-ed inside the runner, not the host.
- A pre-shared token (`OCS_PLUGIN_TOKEN`) authenticates the runner to the host.
- `PluginProcess` owns the `Child` handle and a reader thread; `PluginManager` owns the loaded plugins.

---

## Wire protocols

### V2/V3: request/response over a single socket

A single bidirectional socket carries both directions. While the host waits for a response to a `HostRequest`, it may receive nested `PluginRequest`s from the runner and handles them inline.

```mermaid
sequenceDiagram
    participant H as Host
    participant R as Runner
    participant P as BuiltinPlugin

    H->>R: HostToPlugin::Request(Dispatch { cmd: "LINE" })
    R->>P: dispatch(host, "LINE")
    P->>R: PluginToHost::Request(AddEntity(...))
    R->>H: HostToPlugin::Request(AddEntity(...))
    H-->>R: PluginToHost::Response(Handle)
    R-->>P: PluginResponse::Handle
    P-->>R: true
    R-->>H: PluginToHost::Response(Bool(true))
```

Compatibility rule: new variants are appended at the end of `HostRequest`, `HostResponse`, `PluginRequest`, and `PluginResponse`, preserving bincode discriminant indices for old plugins.

### V4: multiplexed frames

V4 keeps the V3 request vocabulary but multiplexes requests, responses, and best-effort notifications over one local socket. Every request/response carries a correlation `id`; notifications carry an optional `command_id`.

```mermaid
sequenceDiagram
    participant H as Host
    participant R as V4 Runner
    participant P as BuiltinPlugin

    H->>R: HostToPluginV4::Notification(DocumentChangedV4 { tab_id })
    H->>R: HostToPluginV4::Request { id: 7, ExecuteCode }
    R->>P: start_execute_code(host, 7, ...)
    P-->>R: true
    P->>R: Notification(Output { text: "..." })
    R->>H: PluginToHostV4::Notification(Output)
    P->>R: Response { id: 7, result }
    R->>H: PluginToHostV4::Response { id: 7, CodeExecutionResult }
```

Key types in [`src/ipc/v4/protocol.rs`](src/ipc/v4/protocol.rs):

- `HostToPluginV4`: `Request { id, HostRequest }`, `Response { id, PluginResponse }`, `Notification<HostNotification>`.
- `PluginToHostV4`: `Request { id, tab_id, PluginRequest }`, `Response { id, HostResponse }`, `Notification<PluginNotification>`.
- `NotificationEnvelope<T>`: `{ command_id: Option<u64>, payload: T }`.

Notifications are best-effort: per-process errors are logged, not propagated. Unknown host-notification discriminants deserialize to `HostNotification::Unknown(raw)` so a newer host does not crash an older plugin.

---

## Shared-memory document views

V3 and V4 avoid cloning the full `Document` over IPC for large reads. The host owns a memory-mapped file; the plugin maps it read-only.

```mermaid
sequenceDiagram
    participant P as Plugin
    participant R as Runner
    participant H as Host
    participant S as DocumentSnapshotStore

    P->>R: request(OpenDocumentView)
    R->>H: PluginRequest::OpenDocumentView
    H->>S: DocumentSnapshotStore::new / publish
    S-->>H: DocumentViewInfo { path, version }
    H-->>R: PluginResponse::DocumentView { path, version }
    R-->>P: DocumentViewInfo
    P->>S: SharedDocumentReader::open(path)
    S-->>P: read-only mapping
    loop host publishes new version
        H->>S: publish(data)
        S->>S: swap active segment, increment version
        P->>S: read() + check version
    end
    P->>P: close reader
    H->>S: close(tab_id)
```

- [`src/shm.rs`](src/shm.rs) defines the generic double-buffered control page and the `SnapshotData` trait. Implementations live in the same file for V3 (`DocumentViewData`) and V4 (`DocumentViewDataV4`).
- [`src/host_v4.rs`](src/host_v4.rs) keeps a global `HostV4SnapshotManager` keyed by `tab_id`, so each document tab has its own snapshot.
- Segment size defaults to 16 MiB and is configurable via `OCS_V4_SNAPSHOT_SEGMENT_SIZE` (minimum 1 MiB).

---

### Region pixels (API v66)

A region decode (`HostRequest::DecodeRegion`) sends its pixels the other
way, plugin to host, through a file the host creates for the one request
(`process::region`): exactly `out_w × out_h × 4` bytes, which the runner maps
and fills with the plugin's RGBA rows before it answers, and which the host
reads back and removes. The request goes to a second runner of the plugin
started for decoding alone (`PluginProcess::spawn_region_decoder`), because
the views and the plot ask from worker threads while the loaded instance may
be running a command.

## Notifications

- **Host → plugin:** `HostNotification` in [`src/host.rs`](src/host.rs). V4-only delivery via `PluginManager::broadcast_notification`. Currently emitted examples: `DocumentChangedV4`, `SelectionChangedV4`, `DocumentTabClosed`, and — routed per endpoint instead of the legacy `DocumentChangedRegions` stream to manifests declaring API 27+ — `DocumentChangedDelta` (`broadcast_for_api`).
- **Plugin → host:** `PluginNotification` in [`src/host.rs`](src/host.rs). Examples: `Output`, `Progress`, `Log`. Handler installed via `PluginManager::set_notification_handler`.

Broadcasting is V4-gated inside `PluginManager::broadcast_notification`: V2/V3 processes are skipped. The handler runs on the V4 reader thread and must not block.

---

## Error handling and timeouts

| Kind | Default | Env var | Behavior |
|------|---------|---------|----------|
| Spawn / connect timeout | 30 s | `OCS_PLUGIN_SPAWN_TIMEOUT_SECS` | Host aborts spawn, plugin is not loaded. |
| Per-call timeout | 30 s | `OCS_PLUGIN_CALL_TIMEOUT_SECS` | Host kills runner, plugin marked dead. Floor timeouts apply to `GetManifest`/`GetRibbon`, `Dispatch`, and interactive events. |
| Oversized message | — | — | Transport rejects messages > 64 MiB with `TransportError::TooLarge`. |
| Malformed message | — | — | `bincode` deserialize error; V4 reader logs and continues if possible. |
| Panic in plugin code | — | — | Caught by `catch_unwind` in the runner; converted to `HostResponse::Error`. |
| Dead runner | — | — | Detected via `try_wait` on next dispatch or ribbon rebuild; plugin dropped. |

---

## Embedded metadata

The crate embeds two JSON blobs at build time:

- **Type registry** (`OUT_DIR/type_registry.json`) — a language-binding-friendly schema for every editor record root and its dependent types, generated by `serde-reflection` in `build.rs`. See [`src/type_registry.rs`](src/type_registry.rs).
- **Version info** (`OUT_DIR/version_info.json`) — host version, `ocs_plugin_api` version, codec (`acadrust`) version and source, `rustc` version, API versions, build timestamp, and the wire schema (the hash a host and a plugin build must share), so the record in a binary tells which hosts a plugin build runs on. See [`src/version_info.rs`](src/version_info.rs).

Both are accessible without enabling the `host` feature.

---

## Security / isolation boundaries

- **Process isolation:** plugin code runs in a child process.
- **Token handshake:** `OCS_PLUGIN_TOKEN` is generated per spawn and checked before accepting the runner connection.
- **C-ABI export:** plugins expose only two symbols, `ocs_plugin_api_version` and `ocs_plugin_register`, defined by `export_plugin!`.
- **Message size cap:** 64 MiB per length-framed message.
- **Shared memory:** plugin maps snapshots read-only; the host controls publish/close.

This is defense-in-depth, not a sandbox: plugins execute native code.

---

## Failure modes

| Scenario | Result |
|----------|--------|
| Plugin panics during dispatch | Runner catches, returns error response, process stays alive. |
| Call timeout | Host kills runner, plugin marked dead. |
| Spawn timeout or crash | Spawn fails; plugin not loaded; error surfaced in UI/logs. |
| Version mismatch | Host refuses plugin before running plugin code. |
| Acadrust source mismatch (v4+) | Host refuses plugin to avoid binary incompatibilities. |
| Rustc mismatch (v4+) | Host refuses plugin to avoid cross-compiler ABI crashes. |
| Unknown notification discriminant | Deserializes to `HostNotification::Unknown`; plugin can ignore. |

---

## Open tasks

- **Reduce broadcast notification clone/serialize overhead.** `PluginManager::broadcast_notification` clones the `HostNotification` (including its `Vec<Handle>`) once per loaded V4 plugin, and `transport::send` re-serializes the payload into a new `Vec<u8>` per plugin. Fixing this properly requires either a public API change (`Arc<Vec<Handle>>` in `HostNotification`) or a new bytes-oriented broadcast path in the IPC layer. It only matters with many plugins plus very large selections.

---

## Cross-references

- Plugin-author quick start: [`README.md`](./README.md)
- Host/plugin integration spec: [`../../docs/plugin-architecture.md`](../../docs/plugin-architecture.md)
- Plugin template: [`../../docs/plugin-template/`](../../docs/plugin-template/)
- Process spawn: [`src/process.rs`](src/process.rs)
- Process manager: [`src/process/manager.rs`](src/process/manager.rs)
- Runner loop: [`src/runner.rs`](src/runner.rs)
- V4 protocol: [`src/ipc/v4/protocol.rs`](src/ipc/v4/protocol.rs)
- Shared memory: [`src/shm.rs`](src/shm.rs)
