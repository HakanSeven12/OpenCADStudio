# Captures and visual verification

ocs_capture operates quietly in background and overlapped window states without stealing user focus. Viewports and captured snapshots are available as MCP resources under cad://session/{session_id}/viewport.png and cad://session/{session_id}/snapshot/{hash}.png; ocs_capture accepts delivery: 'resource' to avoid large inline base64 payloads, supplies standardized spatial grounding in _spatial, and provides multiscale DeepZoom pyramidal tiling via tile: {level, x, y} or cad://session/{session_id}/pyramid/manifest.json and cad://session/{session_id}/tile/{level}/{x}/{y}.png. 

Use annotate: true for entity IDs. To verify a targeted edit without eyeballing full PNGs, capture before and after and call `ocs_read` with `op: "compare_captures"` and `parameters: { hash_a, hash_b }` (accepts full SHA-256 hashes, 6+ char prefixes, `cad://` snapshot URIs, or `"latest"`, plus optional `threshold`, `merge_distance`, `max_regions`, and `include_diff_image: true` to cache a magenta-on-dimmed-baseline diff PNG returned in `diff_uri`). It returns `identical`, `changed_pixels`, `changed_ratio`, `changed_bounds`, and clustered `changed_regions` bounding boxes. (The retired stateful `diff` parameter on `ocs_capture` remains removed because its baseline moved with the camera.) delivery: resource returns a resource_link; read its URI only when you need the image. delivery: both includes the link and inline image.

## Headless / Off-Screen Layout & Aspect-Fit Capture

- `layout`: Pass `"Model"` or any Paper Space layout name to render headlessly off-screen without switching the active GUI tab, moving the live camera, or mutating selection. Works in headless `--serve` sessions, minimized windows, and inactive document tabs. Defaults `aspect_fit` to `true` unless `aspect_fit: false` is explicitly passed.
- `aspect_fit`: When `true` (default for off-screen `layout` captures), output PNG dimensions fit cleanly to the aspect ratio of `bounds`, `focus_handles`, `extents`, or sheet (longest edge = `max_dimension`). Pass `aspect_fit: false` to keep the live GUI viewport aspect ratio (or `4:3` when headless).
- `renderer`: Choose the off-screen backend (`"auto"`, `"gpu"`, or `"cpu"`):
  - `"auto"` (default): Uses headless `wgpu` WYSIWYG rendering (hardware adapter or software/WARP fallback on native) and falls back cleanly to `"cpu"` on web or when no adapter is available.
  - `"gpu"`: Requires headless `wgpu` WYSIWYG rendering (preserves active 3D perspective/shaded view on `view: "current"`, `Defpoints` display, and canvas styling).
  - `"cpu"`: Forces vector SVG/`resvg` plot-style rasterization (deterministic CPU output with polygonal viewport clipping, `draw_viewports_first` ordering, and plot visibility filtering).
- `document_id`: On `ocs_capture`, `ocs_render`, and protocol-1 `capture`, pass an open tab's `document_id` (from `ocs_sessions`) to capture an inactive drawing tab headlessly without activating it or updating `snapshot/latest.png`.
- `fit_layer`: Pass a layer name (case-insensitive) to frame the off-screen capture camera to the bounds of entities on that layer in the target layout.
- `visible_layers`: Pass a non-empty array of layer names or wildcard patterns (e.g. `["LIMITE TERRAIN", "PARC_*"]`, case-insensitive) to transiently isolate only those layers during the off-screen capture without modifying live layer visibility or undo history.
- `include_spatial`: Defaults to `true`. Set `include_spatial: false` to omit `_spatial`, `annotations`, and `visible_entities` from the capture metadata when you only need to inspect the rendered image.
- `output_path`: Optional local file path where a copy of the rendered PNG is written directly (creating parent directories if needed).
- Layout-scoped pyramid resources: Capturing a specific `layout` stores its manifest at `cad://session/{session_id}/layout/{layout}/pyramid/manifest.json` and tiles at `cad://session/{session_id}/layout/{layout}/tile/{level}/{x}/{y}.png`, keeping cached bounds isolated per layout.
- `scope: "window"` is refused on off-screen captures; use the default `scope: "viewport"`.

