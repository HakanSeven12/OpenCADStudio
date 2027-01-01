# Plugin panel API — behaviour as implemented (API v21 base, v22 + v27 additions)

Behaviour documentation for the dockable-side-panel surface a plugin
exercises, verified against a live host (see `plugin-pallet-menu.md` for the
pallet-menu extension; the v22 additions from `selection-panel-v22` are in
[value](#api-v22--selection-digest-structured-panel-state-panel_action)).
Evidence: the `firetest-ocsgui` skill (native MCP bridge firetest,
2026-11-14 session) plus host source references.

## Column widths (API v84)

In a palette, form panel or modal dialog, put sized columns in a row.
For example, reserve 112 logical pixels for tools and give the rest to
the search field and object list.

```rust
use ocs_plugin_api::dialog::{ControlWidth, DialogControl};

let row = DialogControl::row(vec![
    DialogControl::sized(ControlWidth::Fixed(112.0), tools),
    DialogControl::sized(ControlWidth::Fill(1), vec![search, objects]),
]);
```

With a fixed panel width, changing 112 to 88 gives the results another
24 pixels. Two filling columns with weights 1 and 2 share the remaining
space in a 1:2 ratio after gaps and fixed widths. A zero weight counts as
one. Child controls retain their own sizing. The original `column` keeps
its automatic sizing. Declare API v84 or later when sending `Sized`.

## Scrolled columns (API v109)

`DialogControl::scroll(max_height, controls)` is a column as tall as its
controls, up to `max_height` logical pixels. When they are taller it scrolls
with the mouse wheel and a scrollbar. It works in a panel, a dialog and a
popup. In a popup, put what should stay in place beside it:

```rust
let popup = DialogControl::Popup {
    id: "linetype".into(),
    controls: vec![trigger, search, DialogControl::scroll(320.0, linetypes)],
    width: Some(260.0),
};
```

The list starts at its top each time the popup opens. Controls hidden with
`DialogValue::Visible(false)` take no room. Declare API v109 or later when
sending `Scroll`.

## Registration

- `HostApi::register_panel(PanelDef)` installs the panel's control state and
  registers BOTH its id and its `command` string as dynamic command-line
  completions. It leaves the edges as they are.
- The first time a panel opens it docks in a new group on the edge with
  Properties, or on the right while Properties is not docked. After that its
  place is the user's: the settings keep it by panel id, whatever order the
  panels register in.
- Re-registration of an unchanged `PanelDef` is **idempotent** and keeps the
  panel's mid-edit values, focus, and layout (`register_panel_for_plugin`):
  safe to call at every plugin load.
- Re-registration of a CHANGED `PanelDef` takes every value from the new
  definition, except where that is behind the user. A plugin builds its panel
  from the keys it has heard, so while the user types a field may come back
  as it was some keys ago. The host knows the values the user gave the field
  since the plugin last caught up: when the definition shows one of those,
  the field keeps what the user typed, with its cursor and selection. Any
  other value is the plugin's own and wins, also in the middle of typing.
  This goes for text, number, date, path and slider fields; not for table
  cells.
- A click on another control, another selection and another drawing end the
  typing: from then on the definition's value always wins, so a button can
  empty a field. `update_panel` with a value for the field always wins.
- `visible` starts **false**; a plugin shows a fresh panel only through
  `toggle_panel` or the user's pallet-menu pick.
- A panel id is owned by exactly one plugin: `register_panel_for_plugin`
  refuses another owner's id. One plugin's registration never displaces
  another's.
- The pallet (**+**) menu lists every registered panel: built-ins first in
  their historical order, then plugin panels title-sorted, capped at 32 rows
  per edge (overflow reported at registration time on stderr/gui.log).
  Toggling a menu row rides `EdgeMenuToggle` → the generic `PanelId::Plugin`
  dock arms; **works without any open drawing**.
- Commands routed THROUGH the command line (`EPL_*` prefixes) require an
  open drawing (`no_document` guard otherwise) — `op:"new"` from automation,
  or a user-created drawing, unblocks them.

## Panel control events

- The host broadcasts `PanelAction { panel_id, control_id, action, value }`
  to every loaded plugin:
  - `change` for text/number/checkbox/choice/color/file edits (live, per
    keystroke for text);
  - `submit` for Enter in a one-line text, number, date or path field (API
    v94), with the field's text; every key before it has already arrived as a
    `change`. Only plugins that declare v94 or later receive it. A text area
    keeps Enter for a new line;
  - `click` for buttons **without** an `action` string and for list rows;
  - `toggle` for the triangle of a list row and `button` for its button;
  - built-in keywords (`close`/`hide`, `clear`, `reset`) are consumed by the
    host before reaching plugins.
- `on_notification` carries **no host reference**: plugins TRACK control
  state there; any host write-back (`update_panel`, entities) happens from
  `on_load` or `dispatch`.
- The panel itself reports with an empty `control_id` (API v98): `shown` when
  it comes on screen and `hidden` when it leaves it (closed, behind another
  pallet, on a folded edge, no drawing in front). Only the plugin that owns
  the panel hears it, once per change, and only when it declares v98 or
  later. Use it to fetch or compute nothing for a panel nobody sees.
- `update_panel(panel_id, values: HashMap<String, DialogValue>)` rewrites
  control drafts in an open panel (or modal dialog state). Engine-side it is
  an idempotent UI draft write — records and geometry never change
  implicitly.

## List row clicks

A `ListBox` row reports `change` on a click, `double_click` on a second click
and, from API v90 on, `right_click` on a right-click. `right_click` always
carries the one row it hit as `DialogValue::Choice { index, text }`. A list
without `multi_select` also marks that row as its value, so the user sees what
was hit; a list with it keeps its checks. A disabled row or list reports
nothing. The same holds in dialogs.

## Lists shown as a tree (API v90)

Give a `ListBox` a `ListTreeRow` for each option and it shows a tree: rows are
indented by `depth`, and a row with `expanded: Some(..)` has a triangle.

```rust
use ocs_plugin_api::dialog::{DialogValue, ListTreeRow};

let rows = vec![
    ListTreeRow { depth: 0, expanded: Some(true) },
    ListTreeRow { depth: 1, expanded: None },
];
let panel = panel.with_list_tree("objects", rows.clone());
let dialog = dialog.list_tree("objects", rows.clone());

// Later, in one update map with the new options of the list:
let options = ("objects".to_string(), DialogValue::ChoiceOptions { options, selected_index: 0 });
let tree = ("objects:tree".to_string(), DialogValue::ListTree(rows));
```

A click on the triangle reports `toggle` with the row as
`DialogValue::Choice { index, text }` and changes neither the selection nor the
value. The rest of the row reports `change`, `double_click` and `right_click`
as before. The plugin keeps what is open: it answers a `toggle` with new
options under the list's id and new tree rows under the id with `:tree` after
it. The triangle of a row disabled through `list_row_id` still works; that
of a disabled list does not. An empty `ListTree` shows the rows plain again.
Declare API v90 or later when sending tree rows.

## A list that fills the panel, and a footer (API v91)

```rust
let panel = PanelDef::new("objects", "Objects")
    .with_control(filter)
    .with_control(tree)                 // a ListBox with the id "tree"
    .with_fill_height("tree", 120.0)
    .with_footer(properties);           // a Fields group
```

`with_footer` puts a control at the bottom edge of the panel, in view whatever
the rest is scrolled to; several stand in the order they are added. Keep the
footer low: it takes its height first, and does not scroll.

`with_fill_height(id, least)` gives a `ListBox` the height that is left above
the footer, and never less than `least` pixels (48 to 2000). When the user
folds a `Fields` group, the list grows by itself. Several such lists share the
height. In a panel too low for all of it, the part above the footer scrolls.
It holds for a list added to the panel itself; one inside a row, column, tab,
popup, group or the footer keeps its `height`. Both work in both panel styles.
Declare API v91 or later when using them; an older host shows the footer after
the other controls, or refuses the plugin.

## Tabs that stay in sight

End a panel in the `PanelStyle::Palette` style with `DialogControl::Tabs` and
only the page scrolls. The strip stays in sight, and so do the controls above it
and a text field without a label, a search field, at the top of a page that is a
`Column`. Keep that part low: past half the height of the panel it scrolls by
itself. Below the page there is room for a footer (`with_footer`).

## Enter in a text field of a dialog (API v94)

Enter in a text field of a dialog does nothing. `DialogDef::submits(id)` lets
the plugin hear it: `on_dialog_action` gets the action `submit` with the
field's text, after the last `change`, as for a field of a panel. Escape first
empties such a field, and the next one closes the dialog. Use it for a search
field. An older host ignores it.

## Controls that open hidden (API v96)

`DialogDef::hidden(id)` opens a control of a dialog hidden, as `disabled(id)`
opens it disabled: a message or a list that shows only when there is something
in it. A `DialogValue::Visible(true)` update shows it. An older host ignores
`hidden` and shows the control.

## Controls only a person can use (API v115)

A client of the automation API, such as an AI assistant, reads the ids of your
controls and uses them as the user does. Your plugin cannot tell the two apart. When
a button gives permission for something, keep it for the person at the screen:

```rust
PanelDef::new("sources", "Sources").with_control(allow).with_person_only("allow")
DialogDef::new("Permission").person_only(CONFIRM_ID) // the dialog's confirm button
```

The host then refuses it to a client, by whatever way it asks, with the code
`person_only` and a sentence that tells it to ask the person. Your plugin hears
nothing. `state` lists the ids under `person_only`. In a session without a window
nobody can use the control.

- It holds for the control itself: a client can still use the other ones, so keep a
  "do not ask again" check box too.
- Do not let a command, or a tool for AI clients, do the same as the button. A client
  can run those.
- It is not a sandbox. A program that can move the mouse or change your plugin's files
  is not stopped.
- An older host ignores it and lets a client use the control. Declare API v115 when
  you rely on it.

## A dialog that follows another one (API v115)

A dialog shown with `DialogActionResponse::ReplaceDialog`, or as the next one of the
same answer, comes in the window of the last and keeps that window's size.
`DialogDef::fit_window(true)` gives the window the new dialog's own size. Set it for a
new page, not for the same dialog with other rows: a size the user dragged is lost. An
older host ignores it.

## A field marked as wrong or missing (API v103)

`DialogValue::Invalid(true)` draws a red border around a text, number, date,
path or choice field of a dialog or panel, and `Invalid(false)` takes it off:

```rust
let mark = ("size:invalid".to_string(), DialogValue::Invalid(size.is_none()));
```

The key is the field's id, also with `:invalid` after it, so one update can
carry the field's value too. The mark is only shown: it does not block OK, and
the plugin still decides what to accept. Declare API v103 when sending it.

## A list row brought into view (API v103)

`DialogValue::ScrollToRow(index)` scrolls a `ListBox` of a panel or dialog as
little as possible to show that row. A row already in view moves nothing.

```rust
let options = ("objects".to_string(), DialogValue::ChoiceOptions { options, selected_index: row });
let scroll = ("objects:scroll".to_string(), DialogValue::ScrollToRow(row));
```

The key is the list's id, also with `:scroll` after it, so one update can carry
the list's new options and tree rows too. It works for a tree and for a list
that fills the panel. Each update scrolls once; a list that is not on screen
at that moment does not move, so send it again when the panel reports `shown`.
Declare API v103 when sending it.

## Numbers the wheel changes (API v97)

`PanelDef::with_wheel_steps` and `DialogDef::wheel_steps` give a `Text` or
`Number` control the numbers the mouse wheel walks over, from small to large
and written as the field is to show them:

```rust
let panel = panel.with_wheel_steps("resolution", ["0.1", "0.25", "0.5", "1"]);
```

The wheel works while the field has the focus and the pointer is over it; the
panel does not scroll along. A step reports what typing that text reports.
The user can still type any number. An older host ignores the steps.

## List row accents (API v85)

Use `list_row_id` with a zero-based option index to give a `ListBox` row
an RGB accent. For example, a plugin can mark the category header above a
group of objects while keeping the header selectable.

```rust
use ocs_plugin_api::dialog::{DialogValue, list_row_id};

let header = list_row_id("objects", 0);
let panel = panel.with_row_color(&header, [36, 155, 210]);
let dialog = dialog.row_color(&header, [36, 155, 210]);

// Send either update in the usual control update map.
let change = (header.clone(), DialogValue::RowAccent(Some([223, 142, 41])));
let clear = (header, DialogValue::RowAccent(None));
```

The builders populate `row_colors` on `PanelDef` or `DialogDef`. Omit an
entry for the normal appearance. Selection and disabled state work as
before. Accents follow row indices, so when filtering or reordering the
options, clear obsolete accents and set the ones for the new positions.
Declare API v85 or later when sending accents.

## List rows in italics (API v119)

A row of a `ListBox` can be written in italics, plain or in a tree, for
example when it is shared with other branches. It says so without a colour.

```rust
use ocs_plugin_api::dialog::{DialogValue, list_row_id};

let shared = list_row_id("objects", 4);
let panel = panel.with_italic_row(&shared);
let dialog = dialog.italic_row(&shared);

// Later, with `:italic` when the same update has the row's accent too.
let on = (format!("{shared}:italic"), DialogValue::RowItalic(true));
let off = (shared, DialogValue::RowItalic(false));
```

Like accents, italics follow row indices: when filtering or reordering the
options, clear the old rows and set the new ones. An older host ignores the
rows a panel or dialog opens with, but it cannot read `RowItalic`: declare
API v119 when sending it.

## A tooltip for one list row (API v120)

A row of a `ListBox`, plain or in a tree, can have a tooltip of its own, for
example to say what kind of row it is. It goes in the same `tooltips` as those
of the controls, under the row's id. A row without one keeps the list's.

```rust
use ocs_plugin_api::dialog::{DialogValue, list_row_id};

let group = list_row_id("objects", 0);
let panel = panel.with_tooltip(&group, "A main group of the standard");
let dialog = dialog.tooltip(&group, "A main group of the standard");

// Later, with `:tooltip` when the same update has something else for the row.
let on = (format!("{group}:tooltip"), DialogValue::RowTooltip(Some("An object".into())));
let off = (group, DialogValue::RowTooltip(None));
```

Tooltips follow row indices, as accents and italics do: when filtering or
reordering the options, clear the old rows and set the new ones. An older host
cannot read `RowTooltip`: declare API v120 when sending it.

## List rows (API v92)

A `ListRow` is one row of a list as a control of its own: with a mark, a
second line, a note and a button, and with room for other controls between
two rows. It is drawn as the host's own palettes draw their rows. Put rows
under one another and they touch, so they read as one list. A list of plain
names is shorter to write as a `ListBox`.

```rust
use ocs_plugin_api::dialog::{DialogControl, ListTreeRow, RowIcon, RowMark, TextStyle};

let row = DialogControl::ListRow {
    id: "buildings".into(),
    title: "Buildings".into(),
    detail: Some("City register, today".into()),
    detail_style: TextStyle::Muted,
    mark: Some(RowMark::Eye(true)),
    note: Some("1,071".into()),
    button: Some("Update".into()),
    icon: Some(RowIcon::Again),
    tree: ListTreeRow { depth: 0, expanded: Some(false) },
    heads_group: false,
};
```

Every part but the title is optional. The plugin hears a `PanelAction` with
the row's id:

| Pressed | `action` | `value` |
|---|---|---|
| The row | `click` | none |
| The triangle | `toggle` | none |
| The mark | `change` | `Bool` |
| The button | `button` | none |

- The mark is the row's value: `panel_snapshot` reports it as a `Bool`, and
  a `Bool` update sets it.
- `tree` is the `ListTreeRow` of a list shown as a tree. The row does not
  fold anything itself. On a `toggle`, register the panel again with
  `expanded: Some(true)` and the controls that belong under the row after it.
  Rows under it get a `depth` one higher: each level moves the triangle, mark,
  title and detail to the right, six levels at most; the note and the button
  stay at the end. A row without a triangle keeps no room for one.
- With an `icon` (`Add`, `ZoomTo`, `Stop`, `Again`) the button shows the
  host's own icon for it, flat until the pointer is on it, and its caption
  in a tooltip. Without one the button shows the caption.
- A row that `heads_group` has a larger, bold title, for the rows a long list
  is divided by.
- In a panel a title without a note wraps. Otherwise a title or note without
  room is cut with "…" and shown whole in a tooltip. The detail wraps, so it
  can carry a message; give it `TextStyle::Success` or `TextStyle::Danger`
  for a state.
- A row in `disabled` is greyed and only its triangle still works.
- Automation: `panel_action` with `click`, `toggle`, `button`, or `change` and a
  boolean.

Declare API v92 or later when sending a `ListRow`.

## A web map in a dialog (API v95)

A `Map` is a web map in a modal dialog. The host drags it, zooms it with the
wheel about the cursor and draws an area on it. The plugin brings the tiles,
so the host does no networking and knows no map service.

```rust
use ocs_plugin_api::dialog::{DialogControl, MapView};

let map = DialogControl::Map {
    id: "map".into(),
    height: 480.0,
    view: MapView { center: [4.66, 51.81], zoom: 15.0 },
    area: vec![[4.65, 51.80], [4.67, 51.80], [4.67, 51.82], [4.65, 51.82]],
    credit: "© OpenStreetMap contributors".into(),
};
```

`on_dialog_action` hears:

| What happens | `action` | `value` |
|---|---|---|
| The view lacks tiles | `tiles` | `MapTiles`, the middle first |
| A click on the map | `click` | `MapPoints`, one point |
| A side or corner of the area moves | `resize` | `MapPoints`, the four corners |
| It is let go | `resized` | `MapPoints`, the four corners |

- Answer with `UpdateValues` and a `DialogValue::Map`: pictures to add
  (`tiles`), a place to move to (`view`), an area to draw instead (`area`).
  Each part is optional.
- `tiles` waits for the plugin, as every dialog action does: return what is at
  hand and fetch the rest on another thread. Send it from there with
  `PluginRequest::UpdatePanel`, the dialog's title as its `panel_id`.
- A later `tiles` list replaces the earlier one: drop what is no longer in it.
- A tile with an empty `picture` says that there is nothing at its place; the
  map does not ask for it again.
- Points are degrees east and north. The four corners need not lie along the
  map; a side keeps its angle.
- The terms of a map service ask for its credit: `credit` stands in the
  corner for as long as the map shows.
- The map is no form value and shows in a dialog only.

Declare API v95 or later when sending a `Map`.

## Icons

- A panel brings its own icon with `PanelDef::with_icon(IconKind::Svg(...))`
  (API v94). It shows in the strip at the edge of the window, in the **+**
  menu and on the title bar of a floating panel, in the one colour of the
  icons around it. The art follows the rules below, at most 8 KiB.
- Without an icon, with a glyph or with art the host cannot draw, a panel has
  the built-in asset all plugin panels share (`PLUGIN_PANEL`, a docked-panel
  outline). An older host ignores the icon.
- Plugin-provided ribbon/QAT art (`IconKind::Svg`) must follow the OCS
  pixel grid: `width="16" height="16" viewBox="0 0 16 16"`, 1 px strokes on
  half-pixel coordinates, fills on whole pixels, OCS palette colours
  (`#ffffff` primary, `#888888` secondary, `#4a9eff` accent…). The host
  re-tints per active theme and refits the art to every slot with sharp
  line weights. `currentColor` is NOT filled in in this pipeline (renders
  black); glyph fallbacks (`IconKind::Glyph`) draw as text via
  the ribbon font stack — a glyph the stack lacks renders as NOTHING, so
  ship SVG art (the 8 KiB / unparsable fallback is the label abbreviation).
- Quad-menu (v15) art differs: 24×24 viewBox, final colours, no recolouring.

## Automation (MCP) surface — how a host session is firetested

- `ocs_read {op:"state"}` exposes `plugin_panels`: id, owner, dock
  location, `visible`, `on_screen`, and current per-field draft values
  (Text/Number structured; Checkbox/Choice/Color/Label gained typed
  `value` fields in v22 — see below).
- `ocs_execute` carries the same primitives a user clicks:
  `panel_input` (draft edits), `panel_button` (declared-action buttons
  only — action-less `click` buttons are UI-only by design), `panel_action`
  (v22 — drives clicks AND typed change values, below), `run` / `new`
  (document-bound command routes).
- `request_id` is MANDATORY and idempotency-keyed for the whole session:
  reuse with a changed payload is refused (`request_id_reused`); a retry
  with the SAME payload replays the original verdict — the mechanism that
  makes agent retries safe.

## API v22 — selection digest, structured panel state, `panel_action`

- `notification_api_version` is **22** (`API_VERSION` moved 21→22). The
  runner ABI gate is unchanged: manifests report their own `api_version`,
  and the host streams each plugin the event shapes it understands.
- **`SelectionChangedDigest`** (discriminant 14, ser+deser) is what an
  API-22+ plugin receives at every selection boundary instead of
  per-handle lists: only `{tab_id, revision, count}` — O(1) bytes even for
  tens of thousands of selected entities. `revision` increases
  monotonically **per tab** whenever the selection fingerprint actually
  changes (`bump_selection_revision` / `selection_revision_by_tab`,
  `src/app/update/mod.rs`; published via
  `publish_selection_changed_versioned` in `src/plugin/v4_support.rs`), so
  a plugin that already saw revision `N` can skip work entirely. Handles
  are fetched lazily via `HostApi::selection` at dispatch time — where a
  real host reference exists (`on_notification` has none).
- **Per-plugin routing** (`ProcessManager::broadcast_for_api` +
  `broadcast_selection_changed`, `crates/ocs_plugin_api/src/process/manager.rs`):
  every selection boundary fans out ONE notification chosen PER PLUGIN by
  its manifest API major:

  | Plugin API | Selection event |
  |------------|-----------------|
  | 22 and newer | `SelectionChangedDigest {tab_id, revision, count}` |
  | 4 ..= 21 | `SelectionChangedV4 {tab_id, handles}` (tab-tagged handle list — unchanged) |
  | older than 4 | `SelectionChanged {handles}` (plain, tab-less — unchanged) |

  No endpoint receives a variant twice; legacy streams stay byte-identical,
  with the same deferral/boot-window and best-effort error semantics as
  `broadcast_notification`.
- **Structured panel values** (additive; legacy `kind` debug strings kept):
  `Checkbox`/`Choice`/`Color`/`Label` each carry a typed `value` next to
  `kind` in state reads — `bool`, `{index, text}` plus `options` for
  Choice, `[r,g,b]` for Color, the label text for Label. Automation reads
  typed state without parsing Rust debug output (closes the v21-era
  debug-stringification gap).
- **`panel_action` MCP op** (`PANEL_ACTION` in
  `crates/ocs_mcp/src/mcp_ops.rs`, armed on
  the plugin_panel control deed; `panel_control` is a recursive
  control-type finder, `panel_action` dispatches): fires ONE control's
  real GUI interaction without a window — `click` on an action-less
  button, or a typed `change` on Checkbox (boolean), Choice
  (`{index, text?}` — text defaults to `options[index]`), Text/Number
  (plain string/number) drafts; Color is picker-only (color drafts reach
  the plugin through `update_panel` or the picker itself):

  ```json
  {"op":"panel_action","panel_id":"epl_panel","control_id":"epl_button_ping","action":"click"}
  ```

  The same Message the rendered widget would send; records, geometry, and
  undo stay untouched. Complements `panel_input` (typed draft edits) and
  `panel_button` (declared-action buttons only).
- Plugin side (example panel, `schoeller.example_panel` v0.3.0): panel
  writes ride the thread-safe plugin request line
  (`plugin_request_sender` → `PluginRequest::UpdatePanel`) behind a 16 ms
  gate — newest state wins, one request per gate window, explicit actions
  bypass. Apply/Revert roundtrip through the host: one
  `UpdateEntitiesTransaction` undo group per direction, exact-state
  conflict detection on revert (external edits/deletes reported, never
  clobbered), selection restored via `set_selection`.
- Benchmarks (digest-vs-handle payloads, burst coalescing, apply/revert
  timings) live in the v22 addition's session notes and the table below.

## API v27 — document delta

- `notification_api_version` is **27** (`API_VERSION` moved 26→27,
  `crates/ocs_plugin_api/src/manifest.rs`). The runner ABI gate is
  unchanged: manifests report their own `api_version`, and the host streams
  each plugin the event shapes it understands.
- **`DocumentChangedDelta`** (discriminant 15, ser+deser) is what an API-27+
  plugin receives at every document boundary INSTEAD of
  `DocumentChangedRegions`: `{tab_id, version, added, modified, deleted,
  records, snapshot, full_refresh_required}` — categorized entity handles
  of the boundary (added / modified / deleted, folded per handle,
  deduplicated and ascending), the same (entity, app-name) XDATA/XRecord
  touch `records` pairs the v13 Regions event carried, an optional
  `DocumentDeltaSnapshot { version, generation }` correlating the boundary
  with the tab's V4 snapshot store (versions match the
  `DocumentChangedV4` event for the same boundary; `generation` increments
  when the backing file mapping is replaced, so versions from different
  generations are never comparable — re-fetch the store path and re-open;
  `snapshot: None` = no V4 store open for the tab, legitimate, not a
  failure), and `full_refresh_required` (the honesty flag: `true` = the
  host cannot prove the lists are complete and the plugin MUST
  resynchronize the whole document; `false` with all lists empty = an EXACT
  "nothing relevant changed", not the legacy empty-set-unknown). See
  [plugin-architecture.md](plugin-architecture.md) for the delta section.
- Legacy plugins (below API 27) keep the byte-identical
  `DocumentChangedRegions` stream — per-plugin routing means no endpoint
  receives both variants.

## Benchmarks (v22 digest vs legacy selection events)

Wire payload = `bincode::serialize(&HostNotification)` bytes (fixed-int LE,
bincode 1.x — the exact bytes the host pipes to a runner; the protocol's
`Serialize` impl embeds the discriminant tag). Selection size `N`:

| N | `SelectionChangedDigest` (22+) | `SelectionChangedV4` (4..21) | `SelectionChanged` (<4) |
|---|--------------------------------|------------------------------|--------------------------|
| 1 | **33 B** | 33 B | 25 B |
| 10 | **33 B** | 105 B | 97 B |
| 256 | **33 B** | 2 073 B | 2 065 B |
| 10 000 | **33 B** | 80 025 B | 80 017 B |
| 50 000 | **33 B** | 400 025 B | 400 017 B |

The digest row is constant (tag + discriminant tag + three `u64`); the
legacy rows are `~8·N + 25` — at 50 000 entities the digest is a
**12 100×** smaller wire payload, and no per-handle clone/serialize work
happens on the host at the selection boundary (the tab-tagged handle list
rows also serialize/copy O(N) host-side, which the digest eliminates).

16 ms gate coalescing (plugin-side `PANEL_WRITE_MIN_GAP`, back-to-back
burst hitting the gate with newest-state-wins semantics): bursts of
100 / 1 000 / 10 000 notifications each collapse to **1** panel write per
gate window (100×–10 000× fewer host roundtrips; under load the gate
sustains at most one write per 16 ms window = a 62.5 writes/s ceiling per
panel, with each write carrying the newest draft values). Measured in the
`digest-bench` wall-clock simulation of the gate logic shipped with the
example plugin's unit tests.

Live-host roundtrip (`schoeller.example_panel` 0.3.0 on the v22 build,
2026-11-14 session, 3 entities: 2 Lines + 1 Circle, digest revision seen
climbing 1→7 across the run):

| Operation | Wall time (single automation roundtrip) | Result |
|-----------|------------------------------------------|--------|
| `EPL_APPLY_SELECTION` | 0.94 s | all 3 entities at `Rgb{46,125,50}` (#2E7D32 draft green), one undo group |
| `EPL_REVERT_SELECTION` | 0.93 s | untampered handles restored to ByLayer; a foreign `entities_set` recolor (`Rgb{10,10,10}`) survives as a reported conflict, never clobbered |
| digest → gated label write | immediate (≤16 ms window) | summary label tracked `sel 3 rev 2 … rev 7` newest-wins |
| host Undo/Redo | ≤2 ops | entity colours follow the host stack with NO plugin re-apply and no clobbering |

(A pure no-op re-apply on an already-green selection writes nothing —
"nothing to apply" and no journal — so a later revert honestly reports
"nothing to revert"; this was verified and initially misread as a restore
bug.)

## Host lifecycle on a developer machine

- The plugin runner holds the cdylib (`LoadLibrary`) — **the host must be
  stopped before the dll can be replaced** (`: install-plugin-windows.sh`).
- A freshly rebuilt host exe is AV-scanned synchronously on first launches:
  the process may sit silent for MINUTES before its control listener binds
  (this masquerades as "the build boot hangs"). Do not kill live boots; wait
  for the descriptor (`automation/<session_id>.json` = port + token), not
  the window.
- `automation/gui.log` is SHARED across instances with no instance marker;
  read it for content (wire-schema refusals, spawn lines, engine stderr),
  not for instance identity.
