//! Declarative dialog specification and response types for Open CAD Studio plugins.
//!
//! Plugins define dialogs using serializable data structures: rows of controls
//! such as text inputs, numeric inputs, checkboxes, dropdown choices, color pickers,
//! and file pickers. The host renders these natively in its own UI theme and returns
//! user-entered values upon submission.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::ribbon::owned::OwnedIconKind;

/// Horizontal alignment / justification for rows, columns, and controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum HorizontalAlign {
    #[default]
    Left,
    Center,
    Right,
}

/// Vertical alignment for controls within rows or columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum VerticalAlign {
    Top,
    #[default]
    Middle,
    Bottom,
}

/// Emphasis of a [`DialogControl::StyledText`] (API v19).
///
/// The host maps each style onto its theme (font weight, size and the theme's
/// success/warning/danger colours), so plugins state intent, not colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TextStyle {
    /// Regular body text at full contrast.
    #[default]
    Normal,
    /// De-emphasised secondary text (the look of [`DialogControl::InfoText`]).
    Muted,
    /// Bold body text, e.g. a key figure.
    Strong,
    /// A larger bold heading that introduces a group of controls.
    Heading,
    /// A positive state ("check passed"), bold in the theme's success colour.
    Success,
    /// A state that needs attention, bold in the theme's warning colour.
    Warning,
    /// A failed state, bold in the theme's danger colour.
    Danger,
}

/// Look of a [`DialogControl::StyledButton`] (API v36).
///
/// The host draws each style the way it draws its own buttons, so plugins
/// state intent, not colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ButtonStyle {
    /// An ordinary button, as [`DialogControl::Button`].
    #[default]
    Normal,
    /// The emphasised button, in the theme's primary colour, as the host
    /// draws a dialog's confirm button: the default action of a form, or the
    /// selected one of a row of buttons (a tab strip).
    Primary,
}

/// Maximum nesting depth accepted when decoding dialog/panel UI data. Real
/// dialogs nest a handful of rows/fields deep; a hostile frame that nests
/// `Row`/`Fields` controls tens of thousands deep previously overflowed the
/// decoding thread's stack (which aborts the host/runner process). The cap is
/// well above every legitimate layout and far below any stack limit.
pub(crate) const MAX_DIALOG_NESTING: usize = 64;

/// Maximum total control/value nodes accepted per top-level decoded dialog
/// value, bounding allocation and CPU magnification from shared sub-blocks.
pub(crate) const MAX_DIALOG_NODES: usize = 10_000;

/// Per-thread `DialogControl`/`DialogValue` decode budget. `depth` is the
/// current recursion depth (0 outside a decode); `nodes` counts total dialog
/// nodes decoded within the current frame (re-zeroed by
/// [`dialog_decode_frame_begin`] at each frame boundary).
#[derive(Clone, Copy)]
struct DialogDecodeBudget {
    depth: usize,
    nodes: usize,
}

thread_local! {
    static DIALOG_DECODE_BUDGET: std::cell::Cell<DialogDecodeBudget> =
        const { std::cell::Cell::new(DialogDecodeBudget { depth: 0, nodes: 0 }) };
}

/// Reset the per-thread decode budget at a frame boundary: call this right
/// before decoding one whole wire frame so the node budget applies per frame
/// rather than accumulating across frames.
///
/// The production callers (the wire transports) only exist in the `host`
/// feature build; the feature-less data-contract build keeps the helper behind
/// the same gate (review finding 15) while tests still reference it.
#[cfg(any(feature = "host", test))]
pub(crate) fn dialog_decode_frame_begin() {
    DIALOG_DECODE_BUDGET.with(|budget| {
        budget.set(DialogDecodeBudget { depth: 0, nodes: 0 });
    });
}

/// Enter one dialog node during a decode. Returns `Err` when the payload
/// exceeds the nesting or node budget; the error aborts the decode before the
/// next level of recursion can consume stack.
fn dialog_decode_enter() -> Result<(), String> {
    DIALOG_DECODE_BUDGET.with(|budget| {
        let mut budget = budget.get();
        budget.depth += 1;
        budget.nodes += 1;
        DIALOG_DECODE_BUDGET.set(budget);
        if budget.depth > MAX_DIALOG_NESTING {
            return Err(format!(
                "dialog control nesting exceeds the decoder depth budget ({MAX_DIALOG_NESTING})"
            ));
        }
        if budget.nodes > MAX_DIALOG_NODES {
            return Err(format!(
                "dialog value exceeds the decoder node budget ({MAX_DIALOG_NODES})"
            ));
        }
        Ok(())
    })
}

/// Leave one dialog node (restores the depth budget even on decode failure).
fn dialog_decode_exit() {
    DIALOG_DECODE_BUDGET.with(|budget| {
        let mut budget = budget.get();
        budget.depth = budget.depth.saturating_sub(1);
        DIALOG_DECODE_BUDGET.set(budget);
    });
}

struct DialogDecodeGuard;

impl Drop for DialogDecodeGuard {
    fn drop(&mut self) {
        dialog_decode_exit();
    }
}

/// Charge `count` decoded dialog nodes against the frame node budget.
fn dialog_decode_add_nodes(count: usize) -> Result<(), String> {
    DIALOG_DECODE_BUDGET.with(|budget| {
        let mut budget = budget.get();
        budget.nodes = budget.nodes.saturating_add(count);
        DIALOG_DECODE_BUDGET.set(budget);
        if budget.nodes > MAX_DIALOG_NODES {
            Err(format!(
                "dialog value exceeds the decoder node budget ({MAX_DIALOG_NODES})"
            ))
        } else {
            Ok(())
        }
    })
}

/// Bounded deserialize helper for the recursive `Vec<DialogControl>` carriers
/// (`Row`, `Column`, `Fields` and `DialogRow`). Charges one nesting level and
/// the decoded element total against the frame budget: a payload past the
/// budget refuses before the next level recurses, so the decoding stack stays
/// bounded. The wire layout is unchanged.
fn budgeted_controls<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<DialogControl>, D::Error> {
    dialog_decode_enter().map_err(<D::Error as serde::de::Error>::custom)?;
    let _guard = DialogDecodeGuard;
    let controls = Vec::<DialogControl>::deserialize(deserializer)?;
    dialog_decode_add_nodes(controls.len()).map_err(<D::Error as serde::de::Error>::custom)?;
    Ok(controls)
}

/// Bounded deserialize helper for the recursive `DialogValue::Fields` map.
fn budgeted_dialog_value_map<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<HashMap<String, DialogValue>, D::Error> {
    dialog_decode_enter().map_err(<D::Error as serde::de::Error>::custom)?;
    let _guard = DialogDecodeGuard;
    let map = HashMap::<String, DialogValue>::deserialize(deserializer)?;
    dialog_decode_add_nodes(map.len()).map_err(<D::Error as serde::de::Error>::custom)?;
    Ok(map)
}

/// A single interactive control inside a dialog row.
///
/// Deserialization is bounded (see [`MAX_DIALOG_NESTING`]): the wire layout is
/// unchanged, but a payload whose `Row`/`Column`/`Fields` nesting passes the
/// decoder budget is rejected instead of overflowing the stack.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum DialogControl {
    /// Informational / descriptive static text.
    InfoText {
        text: String,
        #[serde(default)]
        align_h: Option<HorizontalAlign>,
    },
    /// Single-line text input field.
    Text {
        id: String,
        label: String,
        default: String,
    },
    /// Numeric floating-point or integer input field with optional bounds and step.
    Number {
        id: String,
        label: String,
        default: f64,
        min: Option<f64>,
        max: Option<f64>,
        step: Option<f64>,
    },
    /// Boolean checkbox toggle.
    Checkbox {
        id: String,
        label: String,
        default: bool,
    },
    /// Dropdown / pick-list choice.
    Choice {
        id: String,
        label: String,
        options: Vec<String>,
        default_index: usize,
    },
    /// Color picker (RGB [0..255]).
    Color {
        id: String,
        label: String,
        default: [u8; 3],
    },
    /// File picker button and path entry.
    FilePicker {
        id: String,
        label: String,
        default_path: String,
        filter_name: String,
        extensions: Vec<String>,
        save: bool,
    },
    /// Grouped property fields section with aligned 2-column key-value layout.
    Fields {
        id: String,
        title: Option<String>,
        #[serde(deserialize_with = "budgeted_controls")]
        controls: Vec<DialogControl>,
        #[serde(default)]
        collapsed: bool,
    },
    /// Interactive tabular data grid with column headers and editable cells.
    ///
    /// A press on a row, outside a cell that takes the press itself (an
    /// editable text cell or a dropdown), reports `"select"`, and a second
    /// press on the same row within the double-click time `"activate"`, as
    /// a host-paged table reports its rows (API v58). The value is a
    /// [`DialogValue::Choice`]: the row's index in the rows the plugin sent
    /// and its first cell.
    Table {
        id: String,
        label: Option<String>,
        headers: Vec<String>,
        rows: Vec<Vec<String>>,
        #[serde(default = "default_true")]
        allow_add: bool,
        #[serde(default = "default_true")]
        allow_delete: bool,
    },
    /// Action button (useful in panels and custom forms).
    Button {
        id: String,
        label: String,
        #[serde(default)]
        action: Option<String>,
        #[serde(default)]
        align_h: Option<HorizontalAlign>,
        #[serde(default)]
        width: Option<f32>,
    },
    /// A horizontal row grouping of controls.
    Row {
        #[serde(deserialize_with = "budgeted_controls")]
        controls: Vec<DialogControl>,
        #[serde(default)]
        align_h: Option<HorizontalAlign>,
        #[serde(default)]
        align_v: Option<VerticalAlign>,
    },
    /// A vertical column grouping of controls.
    Column {
        #[serde(deserialize_with = "budgeted_controls")]
        controls: Vec<DialogControl>,
        #[serde(default)]
        align_h: Option<HorizontalAlign>,
        #[serde(default)]
        align_v: Option<VerticalAlign>,
    },
    /// Static text with an id, so a later `update_panel` / dialog update can
    /// rewrite it in place (API v17). Plain `InfoText` stays id-less.
    Label {
        id: String,
        text: String,
        #[serde(default)]
        align_h: Option<HorizontalAlign>,
    },
    /// Static text with an emphasis [`TextStyle`] (API v19): headings, key
    /// figures and pass/fail states. Appended so older variants keep their
    /// wire index; a v18 host cannot decode it, so a plugin that sends it
    /// declares v19.
    StyledText {
        text: String,
        #[serde(default)]
        style: TextStyle,
        #[serde(default)]
        align_h: Option<HorizontalAlign>,
    },
    /// A static SVG image (API v19), e.g. a chart the plugin renders itself.
    /// `svg` is the complete document text; it is scaled to the available
    /// width keeping its aspect ratio, or to `height` logical pixels when
    /// given. External references are not loaded. Appended for the same wire
    /// reason as [`DialogControl::StyledText`].
    Svg {
        id: String,
        svg: String,
        #[serde(default)]
        height: Option<f32>,
    },
    /// Folder picker (API v32): a path entry with a Browse button that opens
    /// the system's folder dialog. Its value is a [`DialogValue::FilePath`];
    /// it reports `"change"` for typed text and `"pick"` for a picked folder,
    /// as [`DialogControl::FilePicker`] does. Appended for the same wire
    /// reason as [`DialogControl::StyledText`]: a v31 host cannot decode it,
    /// so a plugin that sends it declares v32.
    FolderPicker {
        id: String,
        label: String,
        default_path: String,
    },
    /// Date field (API v33): a text field with a calendar button beside it.
    /// The button opens a month calendar under the field; a click on a day
    /// writes the date into the field as `format` lays it out (`DD` day,
    /// `MM` month, `YYYY` year, anything else as written; empty: `YYYY-MM-DD`).
    /// The value is the field's text, a [`DialogValue::Text`]; typing reports
    /// `"change"` and a day picked in the calendar `"pick"`. Appended for the
    /// same wire reason as [`DialogControl::StyledText`]: a v32 host cannot
    /// decode it, so a plugin that sends it declares v33.
    Date {
        id: String,
        label: String,
        default: String,
        #[serde(default)]
        format: String,
    },
    /// Action button with a [`ButtonStyle`] (API v36): the same as
    /// [`DialogControl::Button`] – it reports `"click"` with its `action` –
    /// drawn in the given style, e.g. the selected tab of a row of buttons
    /// as [`ButtonStyle::Primary`]. Appended for the same wire reason as
    /// [`DialogControl::StyledText`]: a v35 host cannot decode it, so a
    /// plugin that sends it declares v36.
    StyledButton {
        id: String,
        label: String,
        #[serde(default)]
        style: ButtonStyle,
        #[serde(default)]
        action: Option<String>,
        #[serde(default)]
        align_h: Option<HorizontalAlign>,
        #[serde(default)]
        width: Option<f32>,
    },
    /// Bounded numeric slider with live value readout (API v37).
    /// Its value is a [`DialogValue::Number`]; dragging reports `"change"`.
    /// Appended at the wire tail (tag 18); requires API v37.
    Slider {
        id: String,
        label: String,
        default: f64,
        min: f64,
        max: f64,
        #[serde(default)]
        step: Option<f64>,
    },
    /// Mutually exclusive radio button group, laid out vertically or
    /// horizontally (API v37). Its value is a [`DialogValue::Choice`];
    /// selection reports `"change"`. Appended at the wire tail (tag 19).
    RadioGroup {
        id: String,
        label: String,
        options: Vec<String>,
        default_index: usize,
        #[serde(default)]
        horizontal: bool,
    },
    /// Scrollable selectable list supporting single- or multi-selection and
    /// double-click activation (API v37). When `multi_select` is false its
    /// value is [`DialogValue::Choice`]; when true its value is
    /// [`DialogValue::MultiChoice`]. Clicking reports `"change"` and
    /// double-clicking a row reports `"double_click"`. A right-click reports
    /// `"right_click"` (API v90), always with the one row it hit as
    /// [`DialogValue::Choice`]: a list without `multi_select` also marks that
    /// row as its value, one with it keeps its checks. In a list shown as a
    /// tree ([`ListTreeRow`], API v90) a click on a row's triangle reports
    /// `"toggle"` with that row and changes no value; it does so on a
    /// disabled row too. Wire tail (tag 20).
    ///
    /// A single row is disabled by its [`list_row_id`] (API v78), in the
    /// def's `disabled` list or by an [`DialogValue::Enabled`] update: it
    /// stays in place, greyed, and a click on it neither selects it nor
    /// reports anything.
    ListBox {
        id: String,
        label: String,
        options: Vec<String>,
        #[serde(default)]
        default_selected: Vec<usize>,
        #[serde(default)]
        multi_select: bool,
        #[serde(default)]
        height: Option<f32>,
    },
    /// Masked single-line password input field (API v37). Its value is a
    /// [`DialogValue::Text`]; typing reports `"change"`. Wire tail (tag 21).
    Password {
        id: String,
        label: String,
        default: String,
    },
    /// Clickable SVG image button with optional text label (API v37). Clicking
    /// behaves like [`DialogControl::Button`], reporting `action` or `"click"`.
    /// Wire tail (tag 22).
    ImageButton {
        id: String,
        #[serde(default)]
        label: Option<String>,
        svg: String,
        #[serde(default)]
        height: Option<f32>,
        #[serde(default)]
        action: Option<String>,
    },
    /// A host-paged table (API v51, stage S08): the plugin declares the
    /// binding once and the HOST serves the rows in bounded pages — no row
    /// of the bound data ever crosses IPC to the plugin. Appended at the
    /// wire tail (tag 23); a v49 host cannot decode it, so a plugin that
    /// sends it declares v51.
    ///
    /// The binding names a read op of the host's operation registry
    /// (`entity.list@1` or `entity.page@1` in this version) and the item
    /// arguments each page fetch carries, as JSON text. Columns name the
    /// fields the cells show and how the host formats them. `key_column`
    /// names the column whose value is the row's stable key — a
    /// provider-stable row identity (an object's handle text for
    /// `entity.list@1`), never a visible row number. With `tree`, a row can
    /// expand to child rows the host serves the same way. A column with a
    /// direct cell binding ([`HostTableColumn::write`]) is written by the
    /// host itself: the commit becomes an `entity.update@1` write under the
    /// panel owner's rights, with one undo step per commit, and no round
    /// trip to the plugin. A column with a `read` path
    /// ([`HostTableColumn::read`]) shows the stored value at it — or the
    /// element its `index` names — which the host reads with the one
    /// bounded `entity.get@1` per page that already serves the write
    /// columns; an edit of such a read-only cell writes nothing and
    /// reaches no plugin.
    ///
    /// The reads the host serves for the table are the plugin's own
    /// budget reads: the binding names the read grant the plugin
    /// acquired with `entity.read_grant@1`, and every page, child-row
    /// and cell read spends that grant's rows and answer bytes exactly
    /// like a read the plugin ran itself.
    HostPagedTable {
        id: String,
        label: Option<String>,
        /// The read op that serves pages, of the form `family.name@major`.
        op: String,
        /// The item arguments each page fetch carries, as a JSON object in
        /// text form, at most [`MAX_OP_JSON_BYTES`] bytes.
        args_json: String,
        #[serde(deserialize_with = "budgeted_host_table_columns")]
        columns: Vec<HostTableColumn>,
        /// The id of the column whose value is the row's stable key.
        key_column: String,
        /// Whether rows can expand to child rows the host serves.
        tree: bool,
        /// The id of the read grant the panel owner acquired with
        /// `entity.read_grant@1`: the page, child-row and cell reads the
        /// host serves for this table carry it and spend the owner's
        /// budget. A binding that names no grant, or one the host does
        /// not hold for the owner on this drawing, refuses the
        /// registration.
        #[serde(default)]
        grant_id: Option<String>,
        /// The page source of a row's child rows (tree rows). Its argument
        /// template may name the text `"$row_key"` as its `handle`, which
        /// the host replaces with the expanded row's key when that key is
        /// a handle. Absent when the rows carry no children.
        #[serde(default)]
        child: Option<HostTableChild>,
    },
    /// A [`DialogControl::Table`] whose columns each have a kind (API v55):
    /// free text, read-only, or one of a fixed list of values picked from a
    /// dropdown. Right-click an editable cell and choose "Copy to the whole
    /// column" to fill it with that value. Appended at the wire tail (tag 24): a
    /// v54 host cannot decode it, so a plugin that sends it declares v55.
    /// Its value is a [`DialogValue::Table`], as for a `Table`; a read-only
    /// cell comes back as it was sent. Its rows report presses as a
    /// `Table`'s do (API v58); a read-only cell passes a press to its row.
    TypedTable {
        id: String,
        label: Option<String>,
        headers: Vec<String>,
        rows: Vec<Vec<String>>,
        allow_add: bool,
        allow_delete: bool,
        /// One kind per column; a column past the list's end is free text.
        columns: Vec<TableColumnKind>,
    },
    /// Tabs (API v57): a strip of tab buttons over pages, one page per
    /// label; only the selected tab's page shows. A page is any control,
    /// usually a [`DialogControl::Column`]. Every page's controls stay part
    /// of the form whichever tab shows, so their values come back as from a
    /// `Row` or `Column`. Its own value is a [`DialogValue::Choice`] naming
    /// the selected tab; picking a tab reports `"change"`, like a
    /// [`DialogControl::RadioGroup`], and a `Choice` update selects one.
    /// Appended at the wire tail (tag 25): a v56 host cannot decode it, so a
    /// plugin that sends it declares v57.
    ///
    /// At the end of a panel in the [`PanelStyle::Palette`] style the strip
    /// stays in sight while its page scrolls, and so do the controls above it
    /// and a [`DialogControl::Text`] without a label, a search field, at the
    /// top of a page that is a `Column`.
    Tabs {
        id: String,
        labels: Vec<String>,
        #[serde(deserialize_with = "budgeted_controls")]
        pages: Vec<DialogControl>,
        #[serde(default)]
        default_index: usize,
    },
    /// A name picked from one of the drawing's named tables (API v61): its
    /// layers, linetypes or text styles, listed by the host from the
    /// drawing the user works in, with the host's own searchable list. Its
    /// value is a [`DialogValue::Text`] with the name; a `Text` update
    /// selects one. Appended at the wire tail (tag 26): a plugin that sends
    /// it declares v61.
    HostPicker {
        id: String,
        label: String,
        table: HostTable,
        default: String,
    },
    /// A colour as the drawing stores one (API v61), with the host's own
    /// colour field: by layer, by block, an index or a true colour. Its
    /// value is a [`DialogValue::CadColor`]; picking a colour reports
    /// `"change"`, and a `CadColor` update sets one. Appended at the wire
    /// tail (tag 27).
    CadColorPicker {
        id: String,
        label: String,
        default: CadColor,
    },
    /// A text field of several lines (API v62), `lines` tall (at least
    /// one); a longer text scrolls. Its value is a [`DialogValue::Text`],
    /// lines joined with `\n`; each edit reports `"change"`, like a
    /// [`DialogControl::Text`], and a `Text` update replaces the text. A
    /// hint (`placeholders`) shows while it is empty. Appended at the wire
    /// tail (tag 28): a plugin that sends it declares v62.
    TextArea {
        id: String,
        label: String,
        default: String,
        lines: u16,
    },
    /// A small drawing (API v64): `width` by `height` logical pixels of
    /// lines, polylines, arcs and text the host draws from the list alone,
    /// with no call back to the plugin while it shows. A
    /// [`DialogValue::Sketch`] update replaces the whole drawing. It is
    /// display, no form value. Appended at the wire tail (tag 29): a plugin
    /// that sends it declares v64.
    Sketch {
        id: String,
        width: f32,
        height: f32,
        #[serde(deserialize_with = "budgeted_sketch_items")]
        items: Vec<SketchItem>,
    },
    /// A control that opens a popup of controls (API v79). The first of
    /// `controls` is the trigger and shows in place, usually an
    /// [`DialogControl::ImageButton`] or a [`DialogControl::Button`]: a
    /// click on it opens or closes the popup instead of reaching the plugin.
    /// The others show in the popup, anchored under the trigger (above it
    /// when there is no room) over the panel, `width` logical pixels wide
    /// (240 when absent). They keep their ids and work as in the panel
    /// itself: the same actions, updates, `disabled` and `tooltips` entries
    /// and snapshot values. A click outside the popup or Escape closes it,
    /// and opening one popup closes the panel's other ones. Its own value is
    /// a [`DialogValue::Bool`], whether it is open: opening or closing
    /// reports `"change"`, and a `Bool` update opens or closes it, so a
    /// plugin can close it after a pick. A popup inside a popup is refused
    /// at the decoder. Appended at the wire tail (tag 30): a plugin that
    /// sends it declares v79.
    Popup {
        id: String,
        #[serde(deserialize_with = "budgeted_popup_controls")]
        controls: Vec<DialogControl>,
        width: Option<f32>,
    },
    /// A column of controls with a width of its own (API v84, #5418): a
    /// fixed width in pixels, or a share of the width its `Row` has left
    /// after its other children (`Fill(1)` beside `Fill(2)` takes a third).
    /// Wrap one control in it to size that control.
    Sized {
        #[serde(deserialize_with = "budgeted_controls")]
        controls: Vec<DialogControl>,
        width: ControlWidth,
    },
    /// One row of a list as a control of its own (API v92), for a list whose
    /// rows hold more than a text, or that has other controls between them.
    /// It is drawn as the host's own palettes draw theirs: no frame, lit
    /// under the pointer, and rows that follow one another touch. From left
    /// to right: the triangle of `tree`, the `mark`, the `title`, the muted
    /// `note` and the `button`; under the title the `detail`, in
    /// `detail_style`. In a panel a title beside no note wraps; otherwise a
    /// title or note without room is cut with "…" and whole in a tooltip. The
    /// detail wraps.
    ///
    /// `button` is the caption of the button. With an `icon` the button shows
    /// that instead, flat until the pointer is on it, and the caption in a
    /// tooltip. `tree` means what it does in a [`DialogControl::ListBox`]: the
    /// depth moves all but the note and the button to the right, six levels
    /// at most. A row that `heads_group` has a larger, bold title.
    ///
    /// The plugin hears `"click"` for the row, `"toggle"` for its triangle,
    /// `"change"` for the mark and `"button"` for the button; one press is
    /// one of these. The plugin keeps what is open and puts the controls that
    /// belong under the row after it.
    ///
    /// The value of a row with a mark is a [`DialogValue::Bool`], which a
    /// `Bool` update sets; a row without one has no value. A row in
    /// `disabled` is greyed and only its triangle still works. Appended at
    /// the wire tail (tag 32): a plugin that sends it declares v92.
    ListRow {
        id: String,
        title: String,
        #[serde(default)]
        detail: Option<String>,
        #[serde(default)]
        detail_style: TextStyle,
        #[serde(default)]
        mark: Option<RowMark>,
        #[serde(default)]
        note: Option<String>,
        #[serde(default)]
        button: Option<String>,
        #[serde(default)]
        icon: Option<RowIcon>,
        #[serde(default)]
        tree: ListTreeRow,
        #[serde(default)]
        heads_group: bool,
    },
    /// A web map (API v95), `height` logical pixels tall and as wide as the
    /// dialog. The host drags it and zooms it with the wheel about the
    /// cursor by itself; it asks the plugin for the pictures and shows them
    /// as they arrive, 256 pixels in the usual web map grid (`{z}/{x}/{y}`).
    /// The host does no networking and knows no map service.
    /// `credit` stands in the corner of the map for as long as it shows.
    /// `area` is a quadrangle in ring order drawn on the map, empty for none;
    /// the user moves its sides and corners.
    ///
    /// The plugin hears `"tiles"` with a [`DialogValue::MapTiles`], the
    /// pictures the view lacks in the order to fetch them, the middle first; a
    /// later list replaces an earlier one. It hears `"click"` with one point, and `"resize"` while
    /// a side moves and `"resized"` when it is let go with the four corners,
    /// each a [`DialogValue::MapPoints`]. A [`DialogValue::Map`] update
    /// brings pictures, moves the view or replaces the area. It is no form
    /// value, and shows in a dialog only. Appended at the wire tail (tag
    /// 33): a plugin that sends it declares v95.
    Map {
        id: String,
        height: f32,
        view: MapView,
        #[serde(deserialize_with = "budgeted_map_points")]
        area: Vec<LonLat>,
        credit: String,
    },
    /// A column of controls that scrolls (API v109, #6132): as tall as its
    /// controls, at most `max_height` logical pixels; when they are taller it
    /// scrolls with the mouse wheel and a scrollbar. Hidden controls take no
    /// room. In a [`DialogControl::Popup`] the controls beside it stay in
    /// place, such as a search field above a list, and it starts at its top
    /// each time the popup opens. Appended at the wire tail (tag 34): a plugin
    /// that sends it declares v109.
    Scroll {
        #[serde(deserialize_with = "budgeted_controls")]
        controls: Vec<DialogControl>,
        max_height: f32,
    },
}

/// Degrees east and north (WGS 84).
pub type LonLat = [f64; 2];

/// What a [`DialogControl::Map`] shows: the point in its middle, and the
/// zoom of a web map (0 shows the world in one tile, each whole step doubles
/// it; between steps is allowed).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MapView {
    pub center: LonLat,
    pub zoom: f64,
}

/// A place in a square grid that halves at every zoom, counted from the north
/// west: at 0 one tile covers it all. Which grid that is, and how many pixels
/// a tile has, is said where the id is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct MapTileId {
    pub zoom: u8,
    pub x: u32,
    pub y: u32,
}

/// The picture of one tile, a PNG or JPEG file's bytes. An empty one says that
/// there is nothing at its place, so that the host does not ask again.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MapTile {
    pub id: MapTileId,
    #[cfg_attr(feature = "host", serde(with = "serde_bytes"))]
    pub picture: Vec<u8>,
}

/// What changes on a [`DialogControl::Map`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MapUpdate {
    /// Pictures to add to those it has.
    #[serde(deserialize_with = "budgeted_map_tiles")]
    pub tiles: Vec<MapTile>,
    /// Where to move the view.
    pub view: Option<MapView>,
    /// The area to draw instead; empty for none.
    #[serde(deserialize_with = "budgeted_map_area")]
    pub area: Option<Vec<LonLat>>,
}

/// Most tiles one [`DialogValue`] may name or carry.
pub const MAX_MAP_TILES: usize = 512;
/// Most points one [`DialogValue::MapPoints`] or map area may carry.
pub const MAX_MAP_POINTS: usize = 64;

fn at_most<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    deserializer: D,
    most: usize,
) -> Result<Vec<T>, D::Error> {
    let list = Vec::<T>::deserialize(deserializer)?;
    if list.len() > most {
        return Err(serde::de::Error::custom(format!("the list carries more than {most} entries")));
    }
    Ok(list)
}

fn budgeted_preview_points<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<[f32; 2]>, D::Error> {
    at_most(deserializer, 2)
}

fn budgeted_map_tiles<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<T>, D::Error> {
    at_most(deserializer, MAX_MAP_TILES)
}

fn budgeted_map_points<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<LonLat>, D::Error> {
    at_most(deserializer, MAX_MAP_POINTS)
}

fn budgeted_map_area<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Vec<LonLat>>, D::Error> {
    let area = Option::<Vec<LonLat>>::deserialize(deserializer)?;
    if area.as_ref().is_some_and(|area| area.len() > MAX_MAP_POINTS) {
        return Err(serde::de::Error::custom(format!(
            "the area carries more than {MAX_MAP_POINTS} points"
        )));
    }
    Ok(area)
}

/// The switch in front of a [`DialogControl::ListRow`], and whether it
/// starts on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RowMark {
    /// A check box.
    Check(bool),
    /// Whether something shows in the drawing, as an open or closed eye.
    Eye(bool),
}

impl RowMark {
    pub fn is_on(self) -> bool {
        match self {
            Self::Check(on) | Self::Eye(on) => on,
        }
    }
}

/// What the button of a [`DialogControl::ListRow`] does, drawn as the host's
/// own icon for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RowIcon {
    /// Add it to the drawing.
    Add,
    /// Zoom the drawing to it.
    ZoomTo,
    /// Stop what is running.
    Stop,
    /// Do it once more.
    Again,
}

/// The width of a [`DialogControl::Sized`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum ControlWidth {
    /// This many pixels.
    Fixed(f32),
    /// This share (at least 1) of the width the enclosing row has left.
    Fill(u16),
}

/// Whether `controls` hold a [`DialogControl::Popup`], at any depth.
fn holds_popup(controls: &[DialogControl]) -> bool {
    controls.iter().any(|control| match control {
        DialogControl::Popup { .. } => true,
        DialogControl::Row { controls, .. }
        | DialogControl::Column { controls, .. }
        | DialogControl::Sized { controls, .. }
        | DialogControl::Scroll { controls, .. }
        | DialogControl::Fields { controls, .. }
        | DialogControl::Tabs {
            pages: controls, ..
        } => holds_popup(controls),
        _ => false,
    })
}

/// Bounded deserialize helper for a popup's trigger and content: as
/// [`budgeted_controls`], and refused when they hold another popup or no
/// trigger.
fn budgeted_popup_controls<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<DialogControl>, D::Error> {
    let controls = budgeted_controls(deserializer)?;
    if controls.is_empty() {
        return Err(serde::de::Error::custom("a popup needs a trigger control"));
    }
    if holds_popup(&controls) {
        return Err(serde::de::Error::custom("a popup cannot hold another popup"));
    }
    Ok(controls)
}

/// Most marks one [`DialogControl::Sketch`] holds: a payload past it
/// refuses at the decoder.
pub const MAX_SKETCH_ITEMS: usize = 4096;

/// One mark of a [`DialogControl::Sketch`] (API v64), in the drawing's own
/// units: logical pixels from its top-left corner, y down. A colour of
/// `None` is the window's text colour, so the drawing reads in light and
/// dark themes alike.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SketchItem {
    Line {
        from: [f32; 2],
        to: [f32; 2],
        color: Option<[u8; 3]>,
    },
    Polyline {
        points: Vec<[f32; 2]>,
        closed: bool,
        color: Option<[u8; 3]>,
    },
    /// From `start` to `end`, in degrees counter-clockwise from the +x
    /// direction as seen on screen, as a drawing measures angles.
    Arc {
        center: [f32; 2],
        radius: f32,
        start: f32,
        end: f32,
        color: Option<[u8; 3]>,
    },
    /// `text` with its top-left corner at `at`, `size` pixels tall.
    Text {
        at: [f32; 2],
        text: String,
        size: f32,
        color: Option<[u8; 3]>,
    },
}

/// Bounded deserialize helper for a sketch's marks: a list past
/// [`MAX_SKETCH_ITEMS`] refuses.
fn budgeted_sketch_items<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<SketchItem>, D::Error> {
    let items = Vec::<SketchItem>::deserialize(deserializer)?;
    if items.len() > MAX_SKETCH_ITEMS {
        return Err(serde::de::Error::custom(format!(
            "a sketch holds at most {MAX_SKETCH_ITEMS} items"
        )));
    }
    Ok(items)
}

/// What a [`DialogControl::Sketch`] or [`DialogControl::Svg`] reports of the
/// left mouse button (API v114). Each event carries
/// [`DialogValue::PreviewPoints`]:
///
/// - `"click"`: the place of a press that ended within 4 pixels of it;
/// - `"drag"`: where the drag began and where it is now, as it starts and then
///   some times a second;
/// - `"drop"`: where the drag began and where it ended, which can be outside
///   of the picture;
/// - `"drag_cancel"`: where the drag began that the user broke off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PointerUse {
    /// `"click"`.
    Click,
    /// `"click"` and `"drop"`.
    Drag,
    /// All of them. Take [`PointerUse::Drag`] when nothing has to change
    /// during a drag: a dialog waits for each answer, and the events of a panel
    /// wait for a slow plugin.
    Live,
}

/// The drawing's named table a [`DialogControl::HostPicker`] lists (API v61).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HostTable {
    Layer,
    Linetype,
    TextStyle,
}

/// A colour as the drawing stores one (API v61): the layer's, the block's,
/// an index colour (1 to 255) or a true colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CadColor {
    ByLayer,
    ByBlock,
    Index(u8),
    Rgb([u8; 3]),
}

/// `ByLayer`, `ByBlock`, the index (`7`) or the true colour (`255,128,0`),
/// as [`CadColor::from_str`](std::str::FromStr) reads it back.
impl std::fmt::Display for CadColor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ByLayer => f.write_str("ByLayer"),
            Self::ByBlock => f.write_str("ByBlock"),
            Self::Index(index) => write!(f, "{index}"),
            Self::Rgb([r, g, b]) => write!(f, "{r},{g},{b}"),
        }
    }
}

impl std::str::FromStr for CadColor {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, ()> {
        let text = text.trim();
        if text.eq_ignore_ascii_case("bylayer") {
            return Ok(Self::ByLayer);
        }
        if text.eq_ignore_ascii_case("byblock") {
            return Ok(Self::ByBlock);
        }
        let parts: Vec<&str> = text.split(',').map(str::trim).collect();
        match parts.as_slice() {
            [index] => index.parse().map(Self::Index).map_err(|_| ()),
            [r, g, b] => Ok(Self::Rgb([
                r.parse().map_err(|_| ())?,
                g.parse().map_err(|_| ())?,
                b.parse().map_err(|_| ())?,
            ])),
            _ => Err(()),
        }
    }
}

/// The kind of one column of a [`DialogControl::TypedTable`] (API v55).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub enum TableColumnKind {
    /// Free text, as every cell of a [`DialogControl::Table`].
    #[default]
    Text,
    /// Shown, not edited.
    ReadOnly,
    /// One of `options`, picked from a dropdown.
    Choice { options: Vec<String> },
}

/// The page source of a [`DialogControl::HostPagedTable`]'s child rows
/// (API v51, stage S08, tree rows): the same read-op rules as the table's
/// own binding, served one page per expanded row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostTableChild {
    /// The read op that serves the child page.
    pub op: String,
    /// The item arguments the child page fetch carries, as JSON text.
    pub args_json: String,
}

/// Most columns one [`DialogControl::HostPagedTable`] may declare. A wider
/// binding is refused at registration, not truncated.
pub const MAX_HOST_TABLE_COLUMNS: usize = 64;

/// One column of a [`DialogControl::HostPagedTable`] (API v51, stage S08).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostTableColumn {
    /// Stable column id the panel actions carry back.
    pub id: String,
    /// Header label.
    pub label: String,
    /// The field the cell shows: `ref` or `kind` (the row identity every
    /// `entity.list@1` page carries), the empty path (the row's own value,
    /// for a collection of plain numbers or text), or a `/`-path into the
    /// row's value.
    pub path: String,
    /// How the host formats the cell: `text` (the default), `number`,
    /// `station` or `unit`. The host formats; no formatted value crosses
    /// IPC from the plugin.
    pub format: String,
    /// A direct cell binding: when present, a committed edit is a host
    /// write-through to this field path — the path of a `/civil` field of
    /// the row's kind that the kind's catalog marks writable (an
    /// `entity.update@1` write the host serves). A column without one
    /// delivers its committed edit to the panel's owning plugin as a
    /// `table_edit` panel action instead.
    #[serde(default)]
    pub write: Option<String>,
    /// A read path: a `/civil` field path of the row's kind that the
    /// kind's catalog lists (any listed field, writable or not, a list
    /// field included). The cell shows the stored value there — or the
    /// element of it the [`HostTableColumn::index`] names — formatted by
    /// the column's `format`; a `null` value or a missing element shows as
    /// an empty cell. The host reads it with the one bounded
    /// `entity.get@1` per page that already serves the write columns, so
    /// the read spends the panel owner's read grant exactly as before. Only
    /// an object list serves read columns — a page-source binding names no
    /// kind, so its columns take no read path — and a column whose only
    /// binding is the read path takes no edit: a committed edit of it
    /// writes nothing and goes nowhere.
    #[serde(default, deserialize_with = "tolerant_host_table_read")]
    pub read: Option<String>,
    /// Which element of a list-valued [`HostTableColumn::read`] the cell
    /// shows, `0` the first. Without an `index` the whole value is shown;
    /// with one, a field that is no list — like an index past the list's
    /// length — shows as an empty cell.
    #[serde(default, deserialize_with = "tolerant_host_table_index")]
    pub index: Option<u32>,
}

/// A host-paged table column's trailing `read` path, appended after the
/// shapes earlier bindings serialized. Its decode is tolerant of every
/// failure: bincode 1 cannot tell an absent trailing field apart from a
/// field that fails to decode mid-stream, so either way — an older payload
/// that ends immediately before it, or a stream that stops partway into
/// the field — the field settles at none.
fn tolerant_host_table_read<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<String>::deserialize(deserializer).or(Ok(None))
}

/// The trailing element `index` of a host-paged table column, decoded the
/// same tolerant way as its `read` path.
fn tolerant_host_table_index<'de, D>(deserializer: D) -> Result<Option<u32>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<u32>::deserialize(deserializer).or(Ok(None))
}

/// Bounded deserialize helper for a [`DialogControl::HostPagedTable`]'s
/// column list: a payload past [`MAX_HOST_TABLE_COLUMNS`] refuses at the
/// decoder instead of allocating past the cap. The wire layout is unchanged.
fn budgeted_host_table_columns<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<HostTableColumn>, D::Error> {
    let columns = Vec::<HostTableColumn>::deserialize(deserializer)?;
    if columns.len() > MAX_HOST_TABLE_COLUMNS {
        return Err(serde::de::Error::custom(format!(
            "a host-paged table declares at most {MAX_HOST_TABLE_COLUMNS} columns"
        )));
    }
    Ok(columns)
}

/// Most characters of one text field of a host-paged table binding (ids,
/// labels, the op id, paths, formats): the same plugin-supplied text cap
/// the op frames use, restated here because the op frames are host-side
/// and this module also compiles for the web.
pub const MAX_HOST_TABLE_TEXT_LEN: usize = 200;

/// Most bytes of the JSON argument template of a host-paged table binding:
/// the same cap one op item's arguments carry.
pub const MAX_HOST_TABLE_ARGS_BYTES: usize = 64 * 1024;

impl HostTableColumn {
    /// Whether the column's texts fit their caps; the reason names the
    /// field when one does not.
    fn check(&self) -> Result<(), String> {
        for (name, text) in [
            ("a column id", self.id.as_str()),
            ("a column label", self.label.as_str()),
            ("a column path", self.path.as_str()),
            ("a column format", self.format.as_str()),
            ("a column read path", self.read.as_deref().unwrap_or("")),
        ] {
            if text.chars().count() > MAX_HOST_TABLE_TEXT_LEN {
                return Err(format!(
                    "{name} is longer than {MAX_HOST_TABLE_TEXT_LEN} characters"
                ));
            }
        }
        Ok(())
    }
}

/// Checks one [`DialogControl::HostPagedTable`] binding against the caps
/// that need no host state: field lengths, the column count, unique column
/// ids, the JSON size of the argument template and that `key_column` names
/// a column. The host runs this at registration and refuses the panel with
/// a reason when it fails.
pub fn check_host_paged_table(
    id: &str,
    label: Option<&String>,
    op: &str,
    args_json: &str,
    columns: &[HostTableColumn],
    key_column: &str,
    grant_id: Option<&String>,
) -> Result<(), String> {
    let over = |name: &str, text: &str| {
        (text.chars().count() > MAX_HOST_TABLE_TEXT_LEN)
            .then(|| format!("{name} is longer than {MAX_HOST_TABLE_TEXT_LEN} characters"))
    };
    if id.is_empty() {
        return Err("the table carries no id".to_owned());
    }
    for (name, text) in [
        ("the table id", id),
        ("the table label", label.map(String::as_str).unwrap_or("")),
        ("the op id", op),
        ("the key column id", key_column),
        ("the grant id", grant_id.map(String::as_str).unwrap_or("")),
    ] {
        if let Some(message) = over(name, text) {
            return Err(message);
        }
    }
    if args_json.len() > MAX_HOST_TABLE_ARGS_BYTES {
        return Err(format!(
            "the argument template is {} bytes, more than {}",
            args_json.len(),
            MAX_HOST_TABLE_ARGS_BYTES
        ));
    }
    if columns.is_empty() {
        return Err("the table declares no column".to_owned());
    }
    let mut seen = std::collections::HashSet::new();
    for column in columns {
        column.check()?;
        if !seen.insert(column.id.as_str()) {
            return Err(format!("the column id {:?} appears twice", column.id));
        }
    }
    if !columns.iter().any(|column| column.id == key_column) {
        return Err(format!(
            "the key column {key_column:?} is not one of the table's columns"
        ));
    }
    Ok(())
}

/// The id of row `row` of the `ListBox` `list` (API v78), for
/// disabling that one row: in a def's `disabled` list, or as the key of a
/// [`DialogValue::Enabled`] update. It also keys `row_colors` and
/// [`DialogValue::RowAccent`] (API v85), and `italic_rows` and
/// [`DialogValue::RowItalic`] (API v119), and a row's own entry in `tooltips`
/// and [`DialogValue::RowTooltip`] (API v120). A row's id follows its index, so a
/// [`DialogValue::ChoiceOptions`] update that moves rows needs new ones.
pub fn list_row_id(list: &str, row: usize) -> String {
    format!("{list}#{row}")
}

/// How a tree shows one row of a `ListBox` (API v90): indented by its depth,
/// with a triangle when it has rows under it. The plugin keeps what is open:
/// a click on the triangle reports `"toggle"` with the row, and the plugin
/// answers with the new options and tree rows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListTreeRow {
    /// 0 for the outermost rows.
    pub depth: u16,
    /// Whether the rows under it are shown; `None` for a row without any.
    pub expanded: Option<bool>,
}

fn default_true() -> bool {
    true
}

/// Decodes a trailing field, or its default when an older payload ends
/// before it (bincode 1 then reports `UnexpectedEof`).
fn deserialize_tail_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    T::deserialize(deserializer).or_else(|_| Ok(T::default()))
}

fn deserialize_bool_default<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: serde::Deserializer<'de>,
{
    // bincode 1 reports UnexpectedEof when decoding an older payload that ends
    // immediately before a newly appended trailing bool field.
    bool::deserialize(deserializer).or(Ok(false))
}

impl DialogControl {
    pub fn id(&self) -> Option<&str> {
        match self {
            Self::InfoText { .. }
            | Self::StyledText { .. }
            | Self::Row { .. }
            | Self::Column { .. }
            | Self::Sized { .. }
            | Self::Scroll { .. } => None,
            Self::Label { id, .. }
            | Self::Svg { id, .. }
            | Self::Text { id, .. }
            | Self::Number { id, .. }
            | Self::Checkbox { id, .. }
            | Self::Choice { id, .. }
            | Self::Color { id, .. }
            | Self::FilePicker { id, .. }
            | Self::FolderPicker { id, .. }
            | Self::Date { id, .. }
            | Self::Slider { id, .. }
            | Self::RadioGroup { id, .. }
            | Self::ListBox { id, .. }
            | Self::Password { id, .. }
            | Self::ImageButton { id, .. }
            | Self::HostPagedTable { id, .. }
            | Self::Fields { id, .. }
            | Self::Table { id, .. }
            | Self::TypedTable { id, .. }
            | Self::Tabs { id, .. }
            | Self::HostPicker { id, .. }
            | Self::CadColorPicker { id, .. }
            | Self::TextArea { id, .. }
            | Self::Sketch { id, .. }
            | Self::Popup { id, .. }
            | Self::ListRow { id, .. }
            | Self::Map { id, .. }
            | Self::Button { id, .. }
            | Self::StyledButton { id, .. } => Some(id.as_str()),
        }
    }

    /// The column kinds of a table control: a [`DialogControl::Table`]'s
    /// columns, like any column past a `TypedTable`'s list, are free text.
    pub fn table_column_kinds(&self) -> &[TableColumnKind] {
        match self {
            Self::TypedTable { columns, .. } => columns,
            _ => &[],
        }
    }

    pub fn row(controls: Vec<DialogControl>) -> Self {
        Self::Row {
            controls,
            align_h: None,
            align_v: None,
        }
    }

    pub fn column(controls: Vec<DialogControl>) -> Self {
        Self::Column {
            controls,
            align_h: None,
            align_v: None,
        }
    }

    /// `controls` in a column of `width` (see [`Self::Sized`]).
    pub fn sized(width: ControlWidth, controls: Vec<DialogControl>) -> Self {
        Self::Sized { controls, width }
    }

    /// `controls` in a column that scrolls past `max_height` (see
    /// [`Self::Scroll`]).
    pub fn scroll(max_height: f32, controls: Vec<DialogControl>) -> Self {
        Self::Scroll { controls, max_height }
    }
}

/// A horizontal row of controls inside a dialog.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DialogRow {
    #[serde(deserialize_with = "budgeted_controls")]
    pub controls: Vec<DialogControl>,
    #[serde(default)]
    pub align_h: Option<HorizontalAlign>,
    #[serde(default)]
    pub align_v: Option<VerticalAlign>,
}

impl DialogRow {
    pub fn new(controls: Vec<DialogControl>) -> Self {
        Self {
            controls,
            align_h: None,
            align_v: None,
        }
    }

    pub fn single(control: DialogControl) -> Self {
        Self {
            controls: vec![control],
            align_h: None,
            align_v: None,
        }
    }

    pub fn with_align_h(mut self, align_h: HorizontalAlign) -> Self {
        self.align_h = Some(align_h);
        self
    }

    pub fn with_align_v(mut self, align_v: VerticalAlign) -> Self {
        self.align_v = Some(align_v);
        self
    }
}

/// The `control_id` of a dialog's confirm button, in the event that
/// [`DialogDef::validate_on_submit`] sends and in [`DialogDef::person_only`].
pub const CONFIRM_ID: &str = "accept";

/// Definition of a modal dialog requested by a plugin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DialogDef {
    /// Window title.
    pub title: String,
    /// Vertical sequence of rows.
    pub rows: Vec<DialogRow>,
    /// Label for the confirmation button (defaults to "OK").
    pub submit_label: String,
    /// Label for the cancel button (defaults to "Cancel").
    pub cancel_label: String,
    /// Optional dialog window width in logical pixels.
    #[serde(default)]
    pub width: Option<f32>,
    /// When true (API v37), clicking the submit (`OK`) button first dispatches
    /// a `DialogEvent` (`control_id: "accept"`, `action: "submit"`) to the
    /// plugin's interactive callback instead of closing immediately. The
    /// callback closes the dialog by returning `DialogActionResponse::Submit`
    /// (or `Close`), or keeps it open by returning `UpdateValues` / `None`.
    #[serde(default, deserialize_with = "deserialize_bool_default")]
    pub validate_on_submit: bool,
    /// Ids of the controls that open disabled (API v56): shown but not
    /// editable until a [`DialogValue::Enabled`]`(true)` update turns them on.
    /// A disabled text-entry control reads as off (greyed). Empty by default,
    /// so every control opens enabled as before. A [`list_row_id`] here opens
    /// that one `ListBox` row disabled (API v78).
    ///
    /// A trailing field rather than a field of each control: a field added to
    /// a control variant would shift every control after it in an older
    /// plugin's bincode stream, while an older payload that ends here decodes
    /// as empty.
    #[serde(default, deserialize_with = "deserialize_tail_default")]
    pub disabled: Vec<String>,
    /// Hint text a text-entry control (`Text`, `Number`, `Password`, `Date`,
    /// `FilePicker`, `FolderPicker`) shows while it is empty, by control id
    /// (API v56). It is never a value: an empty control still answers empty.
    #[serde(default, deserialize_with = "deserialize_tail_default")]
    pub placeholders: HashMap<String, String>,
    /// Tooltip text, by control id (API v59): shown when the pointer rests
    /// on the control, its label included.
    #[serde(default, deserialize_with = "deserialize_tail_default")]
    pub tooltips: HashMap<String, String>,
    /// The ids of the `Choice` controls whose list the user can filter by
    /// typing (API v60).
    #[serde(default, deserialize_with = "deserialize_tail_default")]
    pub searchable: Vec<String>,
    /// The relative width of each column of a table, by table id (API
    /// v63): a column `2` is twice as wide as a column `1`; a column past
    /// the list, like a table not listed, takes `1`.
    #[serde(default, deserialize_with = "deserialize_tail_default")]
    pub column_widths: HashMap<String, Vec<u16>>,
    /// The ids of the tables whose rows the user sorts by a header click
    /// (API v63). The sort is the host's, for display only: every row keeps
    /// its index in the rows the plugin sent, in each event and value.
    #[serde(default, deserialize_with = "deserialize_tail_default")]
    pub sortable_tables: Vec<String>,
    /// Optional RGB accents for list rows, keyed by [`list_row_id`] (API v85).
    /// A row keeps its selection and enabled state independently of the accent.
    #[serde(default, deserialize_with = "deserialize_tail_default")]
    pub row_colors: HashMap<String, [u8; 3]>,
    /// The `ListBox` controls that show their rows as a tree, by list id
    /// (API v90): a [`ListTreeRow`] for each option, in the same order. A
    /// row past the list, like a list not named, shows plain.
    #[serde(default, deserialize_with = "deserialize_tail_default")]
    pub list_trees: HashMap<String, Vec<ListTreeRow>>,
    /// Ids of the one-line text fields that report the Enter key (API v94): a
    /// [`DialogEvent`] with the action `"submit"` and the text of the field.
    /// In every other field Enter does nothing. Escape first empties such a
    /// field, reported as its `"change"`, and then closes the dialog.
    #[serde(default, deserialize_with = "deserialize_tail_default")]
    pub submits: Vec<String>,
    /// Ids of the controls that open hidden (API v96), until a
    /// [`DialogValue::Visible`]`(true)` update shows them. The dialog's window
    /// takes its size from what shows.
    #[serde(default, deserialize_with = "deserialize_tail_default")]
    pub hidden: Vec<String>,
    /// The numbers the mouse wheel walks over in a `Text` or `Number`
    /// control, by control id (API v97): from small to large, written as the
    /// field is to show them. The wheel turns while the field has the focus.
    #[serde(default, deserialize_with = "deserialize_tail_default")]
    pub steps: HashMap<String, Vec<String>>,
    /// The `Sketch` and `Svg` controls that report the pointer, by id (API
    /// v114). A preview not listed is a picture only.
    #[serde(default, deserialize_with = "deserialize_tail_default")]
    pub pointer: HashMap<String, PointerUse>,
    /// When true (API v115), the main window is dimmed and takes no clicks or
    /// keys while the dialog is open. A press there brings the dialog to the
    /// front. For a dialog that a running command cannot go on without.
    #[serde(default, deserialize_with = "deserialize_bool_default")]
    pub blocking: bool,
    /// Ids of the controls that only the person at the screen can use (API
    /// v115), such as a button that gives permission: the host refuses them to
    /// a client of the automation API. [`CONFIRM_ID`] is the dialog's
    /// confirm button. It holds for the control itself, not for those in it.
    #[serde(default, deserialize_with = "deserialize_tail_default")]
    pub person_only: Vec<String>,
    /// When true (API v115), the dialog's window takes this definition's own
    /// size where it follows another one: through
    /// [`DialogActionResponse::ReplaceDialog`], or as the next dialog of the
    /// same answer. A size the user dragged is lost, so set it for a new page
    /// and not for the same dialog with other rows.
    #[serde(default, deserialize_with = "deserialize_bool_default")]
    pub fit_window: bool,
    /// The rows of `ListBox` controls written in italics, by [`list_row_id`]
    /// (API v119), also in a tree. It changes only how the row looks.
    #[serde(default, deserialize_with = "deserialize_tail_default")]
    pub italic_rows: Vec<String>,
}

impl DialogDef {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            rows: Vec::new(),
            submit_label: "OK".to_string(),
            cancel_label: "Cancel".to_string(),
            width: None,
            validate_on_submit: false,
            disabled: Vec::new(),
            placeholders: HashMap::new(),
            tooltips: HashMap::new(),
            searchable: Vec::new(),
            column_widths: HashMap::new(),
            sortable_tables: Vec::new(),
            row_colors: HashMap::new(),
            list_trees: HashMap::new(),
            submits: Vec::new(),
            hidden: Vec::new(),
            steps: HashMap::new(),
            pointer: HashMap::new(),
            blocking: false,
            person_only: Vec::new(),
            fit_window: false,
            italic_rows: Vec::new(),
        }
    }

    pub fn with_row(mut self, row: DialogRow) -> Self {
        self.rows.push(row);
        self
    }

    pub fn with_control(mut self, control: DialogControl) -> Self {
        self.rows.push(DialogRow::single(control));
        self
    }

    pub fn submit_label(mut self, label: impl Into<String>) -> Self {
        self.submit_label = label.into();
        self
    }

    pub fn cancel_label(mut self, label: impl Into<String>) -> Self {
        self.cancel_label = label.into();
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    pub fn validate_on_submit(mut self, validate: bool) -> Self {
        self.validate_on_submit = validate;
        self
    }

    /// Opens the control `id` disabled (API v56).
    pub fn disabled(mut self, id: impl Into<String>) -> Self {
        self.disabled.push(id.into());
        self
    }

    /// Shows `hint` in the empty text-entry control `id` (API v56).
    pub fn placeholder(mut self, id: impl Into<String>, hint: impl Into<String>) -> Self {
        self.placeholders.insert(id.into(), hint.into());
        self
    }

    /// Shows `tip` when the pointer rests on the control `id` (API v59).
    pub fn tooltip(mut self, id: impl Into<String>, tip: impl Into<String>) -> Self {
        self.tooltips.insert(id.into(), tip.into());
        self
    }

    /// Lets the user filter the `Choice` control `id` by typing (API v60).
    pub fn searchable(mut self, id: impl Into<String>) -> Self {
        self.searchable.push(id.into());
        self
    }

    /// Gives the columns of the table `id` these relative widths (API v63).
    pub fn column_widths(mut self, id: impl Into<String>, widths: Vec<u16>) -> Self {
        self.column_widths.insert(id.into(), widths);
        self
    }

    /// Lets the user sort the rows of the table `id` by a header click, for
    /// display only (API v63).
    pub fn sortable_table(mut self, id: impl Into<String>) -> Self {
        self.sortable_tables.push(id.into());
        self
    }

    /// Adds an RGB accent to the row identified by [`list_row_id`] (API v85).
    pub fn row_color(mut self, id: impl Into<String>, rgb: [u8; 3]) -> Self {
        self.row_colors.insert(id.into(), rgb);
        self
    }

    /// Writes the row identified by [`list_row_id`] in italics (API v119).
    pub fn italic_row(mut self, id: impl Into<String>) -> Self {
        self.italic_rows.push(id.into());
        self
    }

    /// Shows the rows of the `ListBox` `id` as a tree (API v90).
    pub fn list_tree(mut self, id: impl Into<String>, rows: Vec<ListTreeRow>) -> Self {
        self.list_trees.insert(id.into(), rows);
        self
    }

    /// Lets the text field `id` report Enter as `"submit"` (API v94).
    pub fn submits(mut self, id: impl Into<String>) -> Self {
        self.submits.push(id.into());
        self
    }

    /// Opens the control `id` hidden (API v96).
    pub fn hidden(mut self, id: impl Into<String>) -> Self {
        self.hidden.push(id.into());
        self
    }

    /// Lets the mouse wheel walk over `steps` in the text field `id` (API
    /// v97).
    pub fn wheel_steps<S: Into<String>>(
        mut self,
        id: impl Into<String>,
        steps: impl IntoIterator<Item = S>,
    ) -> Self {
        self.steps
            .insert(id.into(), steps.into_iter().map(Into::into).collect());
        self
    }

    /// The preview `id` reports the pointer (API v114).
    pub fn pointer(mut self, id: impl Into<String>, on: PointerUse) -> Self {
        self.pointer.insert(id.into(), on);
        self
    }

    /// Blocks the main window while the dialog is open (API v115).
    pub fn blocking(mut self, blocking: bool) -> Self {
        self.blocking = blocking;
        self
    }

    /// Only the person at the screen can use the control `id` (API v115), or
    /// the dialog's confirm button with [`CONFIRM_ID`].
    pub fn person_only(mut self, id: impl Into<String>) -> Self {
        self.person_only.push(id.into());
        self
    }

    /// Fits the window to this dialog where it follows another one (API v115).
    pub fn fit_window(mut self, fit_window: bool) -> Self {
        self.fit_window = fit_window;
        self
    }
}

/// Visual layout style for a [`PanelDef`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PanelStyle {
    /// Compact 2-column Properties-palette grid style (`ui::kit`).
    #[default]
    Palette,
    /// Dialog-like form style matching modal plugin dialogs (`ui::style::form`).
    #[serde(alias = "dialog")]
    Form,
}

fn deserialize_panel_style<'de, D>(deserializer: D) -> Result<PanelStyle, D::Error>
where
    D: serde::Deserializer<'de>,
{
    // bincode 1 reports UnexpectedEof when decoding an older PanelDef payload
    // that ends immediately before this trailing field.
    PanelStyle::deserialize(deserializer).or(Ok(PanelStyle::Palette))
}

/// Definition of a persistent dockable side panel / palette.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PanelDef {
    /// Unique identifier for the dock panel (e.g. "sample_tool").
    pub id: String,
    /// Title displayed in the dock header bar and rail tab.
    pub title: String,
    /// Sequential list of controls inside the panel.
    pub controls: Vec<DialogControl>,
    /// Optional default width in logical pixels.
    #[serde(default)]
    pub width: Option<f32>,
    /// Optional command to open / toggle this panel from the CAD command prompt.
    #[serde(default)]
    pub command: Option<String>,
    /// Visual layout style (`Palette` by default; `Form` for dialog-like layout).
    #[serde(default, deserialize_with = "deserialize_panel_style")]
    pub style: PanelStyle,
    /// Ids of the controls that open disabled (API v56): shown but not
    /// editable until a [`DialogValue::Enabled`]`(true)` update turns them on.
    /// A disabled text-entry control reads as off (greyed). Empty by default,
    /// so every control opens enabled as before. A [`list_row_id`] here opens
    /// that one `ListBox` row disabled (API v78).
    ///
    /// A trailing field rather than a field of each control: a field added to
    /// a control variant would shift every control after it in an older
    /// plugin's bincode stream, while an older payload that ends here decodes
    /// as empty.
    #[serde(default, deserialize_with = "deserialize_tail_default")]
    pub disabled: Vec<String>,
    /// Hint text a text-entry control (`Text`, `Number`, `Password`, `Date`,
    /// `FilePicker`, `FolderPicker`) shows while it is empty, by control id
    /// (API v56). It is never a value: an empty control still answers empty.
    #[serde(default, deserialize_with = "deserialize_tail_default")]
    pub placeholders: HashMap<String, String>,
    /// Tooltip text, by control id (API v59): shown when the pointer rests
    /// on the control, its label included.
    #[serde(default, deserialize_with = "deserialize_tail_default")]
    pub tooltips: HashMap<String, String>,
    /// The ids of the `Choice` controls whose list the user can filter by
    /// typing (API v60).
    #[serde(default, deserialize_with = "deserialize_tail_default")]
    pub searchable: Vec<String>,
    /// The relative width of each column of a table, by table id (API
    /// v63): a column `2` is twice as wide as a column `1`; a column past
    /// the list, like a table not listed, takes `1`.
    #[serde(default, deserialize_with = "deserialize_tail_default")]
    pub column_widths: HashMap<String, Vec<u16>>,
    /// The ids of the tables whose rows the user sorts by a header click
    /// (API v63). The sort is the host's, for display only: every row keeps
    /// its index in the rows the plugin sent, in each event and value.
    #[serde(default, deserialize_with = "deserialize_tail_default")]
    pub sortable_tables: Vec<String>,
    /// Optional RGB accents for list rows, keyed by [`list_row_id`] (API v85).
    /// A row keeps its selection and enabled state independently of the accent.
    #[serde(default, deserialize_with = "deserialize_tail_default")]
    pub row_colors: HashMap<String, [u8; 3]>,
    /// The `ListBox` controls that show their rows as a tree, by list id
    /// (API v90): a [`ListTreeRow`] for each option, in the same order. A
    /// row past the list, like a list not named, shows plain.
    #[serde(default, deserialize_with = "deserialize_tail_default")]
    pub list_trees: HashMap<String, Vec<ListTreeRow>>,
    /// How many of the last `controls` stand at the bottom edge of the panel,
    /// under the part that scrolls (API v91).
    #[serde(default, deserialize_with = "deserialize_tail_default")]
    pub footer: u16,
    /// The `ListBox` controls that take the height the panel has left, by id,
    /// each with its least height in logical pixels (API v91). Several share
    /// it equally. A panel too low for them scrolls. It holds for a list that
    /// is a control of the panel itself, above the footer; one inside another
    /// control keeps its own height.
    #[serde(default, deserialize_with = "deserialize_tail_default")]
    pub fill_heights: HashMap<String, f32>,
    /// The panel's icon at the edge of the window, in the + menu and on the
    /// title bar of a floating panel (API v94): SVG art by the rules of the
    /// ribbon's, drawn in the one colour of the icons beside it. Without one,
    /// or with a glyph, the panel has the host's plugin panel icon.
    #[serde(default, deserialize_with = "deserialize_tail_default")]
    pub icon: Option<OwnedIconKind>,
    /// The numbers the mouse wheel walks over in a `Text` or `Number`
    /// control, by control id (API v97): from small to large, written as the
    /// field is to show them. The wheel turns while the field has the focus.
    #[serde(default, deserialize_with = "deserialize_tail_default")]
    pub steps: HashMap<String, Vec<String>>,
    /// The `Sketch` and `Svg` controls that report the pointer, by id (API
    /// v114). A preview not listed is a picture only.
    #[serde(default, deserialize_with = "deserialize_tail_default")]
    pub pointer: HashMap<String, PointerUse>,
    /// Ids of the controls that only the person at the screen can use (API
    /// v115), such as a button that gives permission: the host refuses them to
    /// a client of the automation API. It holds for the control itself,
    /// not for those in it.
    #[serde(default, deserialize_with = "deserialize_tail_default")]
    pub person_only: Vec<String>,
    /// The rows of `ListBox` controls written in italics, by [`list_row_id`]
    /// (API v119), also in a tree. It changes only how the row looks.
    #[serde(default, deserialize_with = "deserialize_tail_default")]
    pub italic_rows: Vec<String>,
}

impl PanelDef {
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            controls: Vec::new(),
            width: None,
            command: None,
            style: PanelStyle::default(),
            disabled: Vec::new(),
            placeholders: HashMap::new(),
            tooltips: HashMap::new(),
            searchable: Vec::new(),
            column_widths: HashMap::new(),
            sortable_tables: Vec::new(),
            row_colors: HashMap::new(),
            list_trees: HashMap::new(),
            footer: 0,
            fill_heights: HashMap::new(),
            icon: None,
            steps: HashMap::new(),
            pointer: HashMap::new(),
            person_only: Vec::new(),
            italic_rows: Vec::new(),
        }
    }

    pub fn with_control(mut self, control: DialogControl) -> Self {
        let footer = self.body().len();
        self.controls.insert(footer, control);
        self
    }

    /// Adds a control at the bottom edge of the panel, in view whatever the
    /// rest is scrolled to (API v91).
    pub fn with_footer(mut self, control: DialogControl) -> Self {
        self.controls.push(control);
        self.footer += 1;
        self
    }

    /// Gives the `ListBox` `id` the height the panel has left, `least` or
    /// more (API v91).
    pub fn with_fill_height(mut self, id: impl Into<String>, least: f32) -> Self {
        self.fill_heights.insert(id.into(), least);
        self
    }

    /// The controls that scroll, without the footer.
    pub fn body(&self) -> &[DialogControl] {
        &self.controls[..self.controls.len().saturating_sub(self.footer.into())]
    }

    /// The least height of the list `id` when it takes the height left.
    pub fn fill_height(&self, id: &str) -> Option<f32> {
        let least = self.fill_heights.get(id)?;
        let is_list = |c: &DialogControl| matches!(c, DialogControl::ListBox { id: own, .. } if own == id);
        self.body().iter().any(is_list).then(|| if least.is_finite() { least.clamp(48.0, 2000.0) } else { 48.0 })
    }

    pub fn with_width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    pub fn with_command(mut self, command: impl Into<String>) -> Self {
        self.command = Some(command.into());
        self
    }

    /// Gives the panel an icon of its own (API v94), as a ribbon tool has
    /// one: `IconKind::Svg(include_bytes!("panel.svg"))`.
    pub fn with_icon(mut self, icon: impl Into<OwnedIconKind>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    pub fn with_style(mut self, style: PanelStyle) -> Self {
        self.style = style;
        self
    }

    /// Opens the control `id` disabled (API v56).
    pub fn with_disabled(mut self, id: impl Into<String>) -> Self {
        self.disabled.push(id.into());
        self
    }

    /// Shows `hint` in the empty text-entry control `id` (API v56).
    pub fn with_placeholder(mut self, id: impl Into<String>, hint: impl Into<String>) -> Self {
        self.placeholders.insert(id.into(), hint.into());
        self
    }

    /// Shows `tip` when the pointer rests on the control `id` (API v59).
    pub fn with_tooltip(mut self, id: impl Into<String>, tip: impl Into<String>) -> Self {
        self.tooltips.insert(id.into(), tip.into());
        self
    }

    /// Lets the user filter the `Choice` control `id` by typing (API v60).
    pub fn with_searchable(mut self, id: impl Into<String>) -> Self {
        self.searchable.push(id.into());
        self
    }

    /// Gives the columns of the table `id` these relative widths (API v63).
    pub fn with_column_widths(mut self, id: impl Into<String>, widths: Vec<u16>) -> Self {
        self.column_widths.insert(id.into(), widths);
        self
    }

    /// Lets the user sort the rows of the table `id` by a header click, for
    /// display only (API v63).
    pub fn with_sortable_table(mut self, id: impl Into<String>) -> Self {
        self.sortable_tables.push(id.into());
        self
    }

    /// Adds an RGB accent to the row identified by [`list_row_id`] (API v85).
    pub fn with_row_color(mut self, id: impl Into<String>, rgb: [u8; 3]) -> Self {
        self.row_colors.insert(id.into(), rgb);
        self
    }

    /// Writes the row identified by [`list_row_id`] in italics (API v119).
    pub fn with_italic_row(mut self, id: impl Into<String>) -> Self {
        self.italic_rows.push(id.into());
        self
    }

    /// Shows the rows of the `ListBox` `id` as a tree (API v90).
    pub fn with_list_tree(mut self, id: impl Into<String>, rows: Vec<ListTreeRow>) -> Self {
        self.list_trees.insert(id.into(), rows);
        self
    }

    /// Lets the mouse wheel walk over `steps` in the text field `id` (API
    /// v97).
    pub fn with_wheel_steps<S: Into<String>>(
        mut self,
        id: impl Into<String>,
        steps: impl IntoIterator<Item = S>,
    ) -> Self {
        self.steps
            .insert(id.into(), steps.into_iter().map(Into::into).collect());
        self
    }

    /// The preview `id` reports the pointer (API v114).
    pub fn with_pointer(mut self, id: impl Into<String>, on: PointerUse) -> Self {
        self.pointer.insert(id.into(), on);
        self
    }

    /// Only the person at the screen can use the control `id` (API v115).
    pub fn with_person_only(mut self, id: impl Into<String>) -> Self {
        self.person_only.push(id.into());
        self
    }
}

// ── Quad cursor menu panels (API v15, append-only) ──────────────────────────

/// Declarative quad cursor menu panel contributed by a plugin (API v15).
///
/// The wire shape is owned end to end, exactly like [`PanelDef`]: a plugin
/// declares the panel once at registration (`PluginRequest::
/// RegisterQuadPanels`) and every later quad open reads the host-side session
/// copy — no per-hover traffic, the host resolves `applies_to` at quad-open
/// time. The icon rides [`OwnedIconKind`] (the ribbon tools' proven SVG-on-IPC
/// encoding); an [`crate::ribbon::IconKind`] authoring value converts with
/// `Into`.
///
/// Identity law: the host exposes the panel as `plugin:<plugin_id>:<panel_id>`
/// (the namespacing guard), so plugin panels can never collide with the
/// host's builtin quad panels; one plugin owns a raw `panel_id` at a time and
/// a batch registration replaces it per-panel for the same owner only.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuadPanelDef {
    /// Raw panel id as the plugin names it (e.g. "align_tools").
    pub panel_id: String,
    /// Title shown as the quad tab strip label.
    pub title: String,
    /// Host entity type keys this panel's tab is offered for (`entity_type_name()`
    /// vocabulary, e.g. "LWPOLYLINE"), or the plugin's own declared class ids;
    /// `"*"` (and an empty list) mean universal.
    #[serde(default)]
    pub applies_to: Vec<String>,
    /// The panel's items in declared order.
    #[serde(default)]
    pub items: Vec<QuadItemDef>,
}

/// One item in a plugin quad panel (API v15).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuadItemDef {
    /// Raw control id (e.g. "flip"); unique inside the panel by registration
    /// contract (duplicates are refused).
    pub control_id: String,
    /// Label shown on the tile tooltip.
    pub label: String,
    /// Icon source; [`OwnedIconKind::Svg`] carries raw `<svg>` bytes
    /// (≤ 8 KiB is the registration budget — an oversized or unparseable
    /// icon degrades to a glyph tile instead of refusing the item).
    pub icon: OwnedIconKind,
    /// What picking the item does.
    pub action: QuadActionDef,
}

/// A quad item's action (API v15).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum QuadActionDef {
    /// Launch the verb through the host's ordinary command path (undo,
    /// interactivity and prompt handling are the host's, per API v7's
    /// panel-toggle precedent).
    Command(String),
    /// A plugin callback: the host routes the pick to the OWNING plugin as
    /// `HostNotification::QuadAction` and the plugin responds however it
    /// wants (fetching context via `selection()` / `entities_batch()` — no
    /// streaming).
    Callback,
}

impl QuadPanelDef {
    pub fn new(panel_id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            panel_id: panel_id.into(),
            title: title.into(),
            applies_to: Vec::new(),
            items: Vec::new(),
        }
    }

    /// Restrict the panel to specific entity type keys (see the field docs;
    /// `"*"` or an empty list is universal).
    pub fn with_applies_to(mut self, applies_to: Vec<String>) -> Self {
        self.applies_to = applies_to;
        self
    }

    pub fn with_item(mut self, item: QuadItemDef) -> Self {
        self.items.push(item);
        self
    }
}

/// Value returned by an interactive control.
///
/// Compatibility rule: new variants MUST be appended at the end so existing
/// plugins keep their bincode discriminant indices (`0..=7`). Deserialization
/// is bounded (see [`MAX_DIALOG_NESTING`]): the wire layout is unchanged, but
/// a payload whose nested `Fields` maps pass the decoder budget is rejected
/// instead of overflowing the stack.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum DialogValue {
    Text(String),
    Number(f64),
    Bool(bool),
    Choice {
        index: usize,
        text: String,
    },
    Color([u8; 3]),
    FilePath(String),
    Fields(#[serde(deserialize_with = "budgeted_dialog_value_map")] HashMap<String, DialogValue>),
    Table(Vec<Vec<String>>),
    /// Dynamically replaces the options list and selected index of a Choice control.
    ChoiceOptions {
        options: Vec<String>,
        selected_index: usize,
    },
    /// Dynamically enables or disables a control in an open dialog or panel.
    Enabled(bool),
    /// Dynamically shows or hides a control in an open dialog or panel.
    Visible(bool),
    /// Multi-selection indices and labels for a [`DialogControl::ListBox`]
    /// with `multi_select: true` (API v37, wire tag 11).
    MultiChoice {
        indices: Vec<usize>,
        texts: Vec<String>,
    },
    /// The colour of a [`DialogControl::CadColorPicker`] (API v61, wire
    /// tag 12).
    CadColor(CadColor),
    /// A new drawing for a [`DialogControl::Sketch`] (API v64, wire tag
    /// 13), replacing the one it shows.
    Sketch(#[serde(deserialize_with = "budgeted_sketch_items")] Vec<SketchItem>),
    /// Sets the RGB accent of a [`list_row_id`] or clears it with `None`
    /// (API v85, wire tag 14). This is a display update only.
    RowAccent(Option<[u8; 3]>),
    /// The tree rows of a `ListBox` (API v90, wire tag 15), in place of the
    /// ones it has; an empty list shows the rows plain. Its key is the list's
    /// id with `:tree` after it, so one update carries it together with the
    /// [`DialogValue::ChoiceOptions`] it belongs to. A display update only.
    ListTree(Vec<ListTreeRow>),
    /// Pictures, a view or an area for a [`DialogControl::Map`] (API v95,
    /// wire tag 16).
    Map(MapUpdate),
    /// The tiles a [`DialogControl::Map`] lacks (API v95, wire tag 17).
    MapTiles(#[serde(deserialize_with = "budgeted_map_tiles")] Vec<MapTileId>),
    /// Points of a [`DialogControl::Map`] (API v95, wire tag 18).
    MapPoints(#[serde(deserialize_with = "budgeted_map_points")] Vec<LonLat>),
    /// Marks a text, number, date, path or choice field with a red border, or
    /// takes the mark off (API v103, wire tag 19). Its key is the field's id,
    /// also with `:invalid` after it, so one update can carry the field's
    /// value too. A display update only: the field and OK work as before.
    Invalid(bool),
    /// Scrolls a [`DialogControl::ListBox`] as little as possible to show
    /// this row of it, counted from 0 (API v103, wire tag 20). Its key is the
    /// list's id, also with `:scroll` after it, so one update can carry the
    /// list's new options too. A row in view, or one the list does not have,
    /// moves nothing.
    ScrollToRow(usize),
    /// Where the pointer was on a preview that reports it (API v114, wire tag
    /// 21): one or two points, see [`PointerUse`]. On a
    /// [`DialogControl::Sketch`] they are in the units of its marks. On a
    /// [`DialogControl::Svg`], which the host scales, they are parts of the
    /// picture: `[0, 0]` its top left and `[1, 1]` its bottom right corner.
    PreviewPoints(#[serde(deserialize_with = "budgeted_preview_points")] Vec<[f32; 2]>),
    /// Writes a row of a `ListBox` in italics, or upright again (API v119,
    /// wire tag 22). Its key is the row's [`list_row_id`], also with
    /// `:italic` after it, so one update can carry the row's accent too. A
    /// display update only.
    RowItalic(bool),
    /// Gives a row of a `ListBox` a tooltip of its own, or takes it away
    /// (API v120, wire tag 23). Its key is the row's [`list_row_id`], also
    /// with `:tooltip` after it. A row without one shows the list's. A
    /// display update only.
    RowTooltip(Option<String>),
}

// ── Panel values with the direct-edit fields (API v51, stage S08) ───────────

/// Most entries one of the two direct-edit lists of an
/// [`UpdatePanelValues`] may carry: the same summary-list cap the op
/// frames use, restated here because the op frames are host-side. A
/// longer list is refused, not truncated.
pub const MAX_PANEL_VALUE_ENTRIES: usize = 64;

/// One failed direct cell commit, as the host or the plugin surfaces it in
/// a panel (API v51, stage S08): the field path the commit targeted, the
/// machine-readable reason and its text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelCellError {
    pub path: String,
    pub code: String,
    pub message: String,
}

/// One key figure of an applied commit's summary, shown with the table it
/// belongs to (API v51, stage S08): a label and the figure in display form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelKpi {
    pub label: String,
    pub value: String,
}

/// The payload of the new `UpdatePanelValues` request (API v51): the control
/// values the v7 request carries, plus the two optional direct-edit fields
/// `cell_errors` and `kpis`. The v7 `UpdatePanel` request keeps its bare
/// value map — its bytes never changed — and the new request is appended at
/// the enum's tail, so an older plugin's payloads decode unchanged.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpdatePanelValues {
    pub values: HashMap<String, DialogValue>,
    /// Field-level reasons of the op a cell commit ran; shown with the
    /// table the commit belongs to. Empty when there is nothing to show.
    #[serde(default, deserialize_with = "budgeted_panel_value_entries")]
    pub cell_errors: Vec<PanelCellError>,
    /// Key figures of an applied op summary; shown with the table. Empty
    /// when there is nothing to show.
    #[serde(default, deserialize_with = "budgeted_panel_value_entries")]
    pub kpis: Vec<PanelKpi>,
}

/// Bounded deserialize helper for the two direct-edit lists: a payload past
/// [`MAX_PANEL_VALUE_ENTRIES`] refuses at the decoder instead of
/// allocating past the cap. The wire layout is unchanged.
fn budgeted_panel_value_entries<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    // bincode 1 reports UnexpectedEof when decoding an older payload that
    // ends immediately before a newly appended trailing list field.
    let entries = Vec::<T>::deserialize(deserializer).or(Ok(Vec::new()))?;
    if entries.len() > MAX_PANEL_VALUE_ENTRIES {
        return Err(serde::de::Error::custom(format!(
            "the list carries more than {MAX_PANEL_VALUE_ENTRIES} entries"
        )));
    }
    Ok(entries)
}

impl Default for UpdatePanelValues {
    fn default() -> Self {
        Self {
            values: HashMap::new(),
            cell_errors: Vec::new(),
            kpis: Vec::new(),
        }
    }
}

impl UpdatePanelValues {
    /// Builds the payload from the v7 value map alone, with both
    /// direct-edit fields empty.
    pub fn from_values(
        values: HashMap<String, DialogValue>,
    ) -> Self {
        Self {
            values,
            cell_errors: Vec::new(),
            kpis: Vec::new(),
        }
    }

    /// Checks the payload against its caps: text lengths and the entry
    /// counts of both direct-edit lists. The host refuses an over-cap
    /// payload with a reason instead of clipping it.
    pub fn check(&self) -> Result<(), String> {
        let cap = MAX_HOST_TABLE_TEXT_LEN;
        let over = |name: &str, text: &str| {
            (text.chars().count() > cap)
                .then(|| format!("{name} is longer than {cap} characters"))
        };
        if self.cell_errors.len() > MAX_PANEL_VALUE_ENTRIES {
            return Err(format!(
                "cell_errors carries {} entries, more than {MAX_PANEL_VALUE_ENTRIES}",
                self.cell_errors.len()
            ));
        }
        if self.kpis.len() > MAX_PANEL_VALUE_ENTRIES {
            return Err(format!(
                "kpis carries {} entries, more than {MAX_PANEL_VALUE_ENTRIES}",
                self.kpis.len()
            ));
        }
        for error in &self.cell_errors {
            for (name, text) in [
                ("a cell error path", error.path.as_str()),
                ("a cell error code", error.code.as_str()),
                ("a cell error message", error.message.as_str()),
            ] {
                if let Some(message) = over(name, text) {
                    return Err(message);
                }
            }
        }
        for kpi in &self.kpis {
            for (name, text) in [
                ("a kpi label", kpi.label.as_str()),
                ("a kpi value", kpi.value.as_str()),
            ] {
                if let Some(message) = over(name, text) {
                    return Err(message);
                }
            }
        }
        Ok(())
    }
}

/// An interaction event emitted by a control inside an open dialog.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DialogEvent {
    /// Identifier of the control that triggered the event.
    pub control_id: String,
    /// Action verb: "click", "pick", "change", "toggle", "submit", "add_row", "remove_row".
    pub action: String,
    /// New or associated value, if any.
    pub value: Option<DialogValue>,
    /// Snapshot of all current dialog values at the moment the event occurred.
    pub current_values: HashMap<String, DialogValue>,
}

/// The plugin's response to a [`DialogEvent`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum DialogActionResponse {
    /// Keep dialog open; update controls with new values in-place with zero flicker.
    UpdateValues(HashMap<String, DialogValue>),
    /// Keep dialog open; replace layout with a new DialogDef.
    ReplaceDialog(Box<DialogDef>),
    /// Close dialog and submit current values (as if user clicked OK).
    Submit,
    /// Close dialog without submitting (as if user clicked Cancel / Esc).
    Close,
    /// No changes to the dialog.
    None,
}

/// Current UI form contents of a registered persistent panel (API v18, additive).
///
/// This is UI input only: it is neither document authority nor a document revision.
/// In particular, it does not establish that a record or entity targeted by a later
/// write still exists or is unchanged. The host attaches [`tab_id`](Self::tab_id) so
/// the panel read remains bound to the document tab that served it.
///
/// Typed values have the same shapes as [`DialogResponse::Submitted`]:
///
/// - [`DialogControl::Text`], [`DialogControl::Password`], and [`DialogControl::Date`]
///   produce [`DialogValue::Text`].
/// - [`DialogControl::Number`] and [`DialogControl::Slider`] produce [`DialogValue::Number`]
///   when their current text is a valid finite number. Partial or otherwise malformed numeric
///   text is retained in [`raw_text`](Self::raw_text) and reported in [`errors`](Self::errors),
///   rather than being replaced by a default or a normalized value.
/// - [`DialogControl::Checkbox`] and a [`DialogControl::ListRow`] with a mark produce
///   [`DialogValue::Bool`].
/// - [`DialogControl::Choice`] and [`DialogControl::RadioGroup`] produce [`DialogValue::Choice`],
///   carrying both the selected `index` and its current `text`.
/// - [`DialogControl::ListBox`] produces [`DialogValue::Choice`] when `multi_select` is false
///   and [`DialogValue::MultiChoice`] when `multi_select` is true.
/// - [`DialogControl::Color`] produces [`DialogValue::Color`].
/// - [`DialogControl::FilePicker`] and [`DialogControl::FolderPicker`] produce
///   [`DialogValue::FilePath`].
/// - [`DialogControl::Table`] and [`DialogControl::TypedTable`] produce [`DialogValue::Table`] with every current row
///   and cell string; table cells do not have separate `raw_text` entries.
/// - [`DialogControl::Fields`] produces [`DialogValue::Fields`], whose map is built by
///   recursively reading its child controls. [`DialogControl::Row`] and
///   [`DialogControl::Column`] are transparent containers and are recursively read at
///   their location without producing values of their own.
/// - [`DialogControl::Tabs`] produces [`DialogValue::Choice`] for the selected tab, and
///   every page is read at its location like a `Column`, whichever tab shows.
/// - [`DialogControl::InfoText`], [`DialogControl::StyledText`], [`DialogControl::Svg`],
///   [`DialogControl::Button`], [`DialogControl::StyledButton`] and
///   [`DialogControl::ImageButton`] have no form value.
///   Button activation remains a panel action, not a snapshot entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PanelSnapshot {
    /// Identifier of the registered panel that was read.
    pub panel_id: String,
    /// Host-authenticated identity of the plugin that registered this panel.
    /// This is assigned by the host, never accepted from the form.
    pub plugin_id: String,
    /// Host-attached identifier of the document tab owning the panel session.
    pub tab_id: u64,
    /// Complete typed values for all readable value-bearing controls, keyed by the
    /// declared control id. Nested `Fields` use nested maps as described above.
    ///
    /// An unreadable value is omitted only with a corresponding entry in `errors`;
    /// the host never silently supplies the panel declaration's default instead.
    pub values: HashMap<String, DialogValue>,
    /// Exact current text of every `Text`, `Number`, `Date`, `FilePicker` and
    /// `FolderPicker` control, keyed by control id, including controls reached
    /// through nested containers. Number text is preserved verbatim even when it is partial or
    /// malformed.
    pub raw_text: HashMap<String, String>,
    /// Read-back problems, including duplicate or missing fields, values whose shape
    /// does not match the declared control, and malformed input. An empty vector is a
    /// clean read. Plugins must reject a snapshot with any errors rather than write
    /// from a partial or ambiguous form.
    pub errors: Vec<String>,
}

/// Response returned to the plugin after dialog interaction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum DialogResponse {
    /// The user closed or cancelled the dialog (e.g. Cancel button, Esc key).
    Cancelled,
    /// The user submitted the dialog with field values.
    Submitted(HashMap<String, DialogValue>),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dialog_def_row_construction_and_bincode_roundtrip() {
        let dialog = DialogDef::new("Beam Generator")
            .submit_label("Create Beam")
            .cancel_label("Abort")
            .with_row(DialogRow::new(vec![
                DialogControl::Number {
                    id: "width".to_string(),
                    label: "Width (mm):".to_string(),
                    default: 200.0,
                    min: Some(50.0),
                    max: Some(1000.0),
                    step: Some(10.0),
                },
                DialogControl::Number {
                    id: "height".to_string(),
                    label: "Height (mm):".to_string(),
                    default: 400.0,
                    min: Some(100.0),
                    max: Some(2000.0),
                    step: Some(10.0),
                },
            ]))
            .with_control(DialogControl::Choice {
                id: "material".to_string(),
                label: "Material:".to_string(),
                options: vec![
                    "Concrete".to_string(),
                    "Steel".to_string(),
                    "Timber".to_string(),
                ],
                default_index: 0,
            })
            .with_control(DialogControl::Checkbox {
                id: "reinforced".to_string(),
                label: "Reinforced:".to_string(),
                default: true,
            });

        assert_eq!(dialog.rows.len(), 3);
        assert_eq!(dialog.rows[0].controls.len(), 2);
        assert_eq!(dialog.rows[1].controls.len(), 1);

        // Bincode roundtrip
        let bytes = bincode::serialize(&dialog).expect("serialize dialog");
        let restored: DialogDef = bincode::deserialize(&bytes).expect("deserialize dialog");
        assert_eq!(dialog, restored);

        // Response roundtrip
        let mut values = HashMap::new();
        values.insert("width".to_string(), DialogValue::Number(200.0));
        values.insert("height".to_string(), DialogValue::Number(400.0));
        values.insert(
            "material".to_string(),
            DialogValue::Choice {
                index: 1,
                text: "Steel".to_string(),
            },
        );
        values.insert("reinforced".to_string(), DialogValue::Bool(true));
        let response = DialogResponse::Submitted(values);

        let resp_bytes = bincode::serialize(&response).expect("serialize response");
        let restored_resp: DialogResponse =
            bincode::deserialize(&resp_bytes).expect("deserialize response");
        assert_eq!(response, restored_resp);
    }

    /// API v56: `disabled` and `placeholders` trail a dialog and a panel, so
    /// an older plugin's payload, which ends before them, decodes with
    /// neither; a v56 payload carries both.
    #[test]
    fn open_state_trails_dialog_and_panel_definitions() {
        #[derive(Serialize)]
        struct DialogV55 {
            title: String,
            rows: Vec<DialogRow>,
            submit_label: String,
            cancel_label: String,
            width: Option<f32>,
            validate_on_submit: bool,
        }
        #[derive(Serialize)]
        struct PanelV55 {
            id: String,
            title: String,
            controls: Vec<DialogControl>,
            width: Option<f32>,
            command: Option<String>,
            style: PanelStyle,
        }
        let length = DialogControl::Text {
            id: "length".to_string(),
            label: "Length".to_string(),
            default: String::new(),
        };
        let old = DialogV55 {
            title: "Pipe".to_string(),
            rows: vec![DialogRow::single(length.clone())],
            submit_label: "OK".to_string(),
            cancel_label: "Cancel".to_string(),
            width: None,
            validate_on_submit: true,
        };
        let bytes = bincode::serialize(&old).expect("serialize v55 dialog");
        let decoded: DialogDef = bincode::deserialize(&bytes).expect("decode v55 dialog");
        assert!(decoded.validate_on_submit);
        assert!(decoded.disabled.is_empty() && decoded.placeholders.is_empty());

        let old = PanelV55 {
            id: "pipe".to_string(),
            title: "Pipe".to_string(),
            controls: vec![length.clone()],
            width: None,
            command: None,
            style: PanelStyle::Form,
        };
        let bytes = bincode::serialize(&old).expect("serialize v55 panel");
        let decoded: PanelDef = bincode::deserialize(&bytes).expect("decode v55 panel");
        assert_eq!(decoded.style, PanelStyle::Form);
        assert!(decoded.disabled.is_empty() && decoded.placeholders.is_empty());

        let dialog = DialogDef::new("Pipe")
            .with_control(length.clone())
            .disabled("length")
            .placeholder("length", "drawn length");
        let bytes = bincode::serialize(&dialog).expect("serialize dialog");
        assert_eq!(
            bincode::deserialize::<DialogDef>(&bytes).expect("decode"),
            dialog
        );
        let panel = PanelDef::new("pipe", "Pipe")
            .with_control(length)
            .with_disabled("length")
            .with_placeholder("length", "drawn length");
        let bytes = bincode::serialize(&panel).expect("serialize panel");
        assert_eq!(
            bincode::deserialize::<PanelDef>(&bytes).expect("decode"),
            panel
        );

        // API v63: so do the table column widths and sortable tables.
        let columns = DialogDef::new("Pipe")
            .column_widths("pipes", vec![1, 3])
            .sortable_table("pipes");
        let bytes = bincode::serialize(&columns).expect("serialize table columns");
        assert_eq!(
            bincode::deserialize::<DialogDef>(&bytes).expect("decode"),
            columns
        );
        let columns = PanelDef::new("pipe", "Pipe")
            .with_column_widths("pipes", vec![1, 3])
            .with_sortable_table("pipes");
        let bytes = bincode::serialize(&columns).expect("serialize panel columns");
        assert_eq!(
            bincode::deserialize::<PanelDef>(&bytes).expect("decode"),
            columns
        );

        // API v60: so do the searchable dropdowns.
        let search = DialogDef::new("Pipe").searchable("dn");
        let bytes = bincode::serialize(&search).expect("serialize searchable dialog");
        assert_eq!(
            bincode::deserialize::<DialogDef>(&bytes).expect("decode"),
            search
        );
        let search = PanelDef::new("pipe", "Pipe").with_searchable("dn");
        let bytes = bincode::serialize(&search).expect("serialize searchable panel");
        assert_eq!(
            bincode::deserialize::<PanelDef>(&bytes).expect("decode"),
            search
        );

        // API v59: the tooltips trail the placeholders the same way.
        let tipped = DialogDef::new("Pipe").tooltip("length", "Measured on site");
        let bytes = bincode::serialize(&tipped).expect("serialize tipped dialog");
        assert_eq!(
            bincode::deserialize::<DialogDef>(&bytes).expect("decode"),
            tipped
        );
        let tipped = PanelDef::new("pipe", "Pipe").with_tooltip("length", "Measured on site");
        let bytes = bincode::serialize(&tipped).expect("serialize tipped panel");
        assert_eq!(
            bincode::deserialize::<PanelDef>(&bytes).expect("decode"),
            tipped
        );

        let json = serde_json::json!({
            "title": "Pipe", "rows": [], "submit_label": "OK", "cancel_label": "Cancel"
        });
        let parsed: DialogDef = serde_json::from_value(json).expect("json without the fields");
        assert!(parsed.disabled.is_empty() && parsed.placeholders.is_empty());
    }

    #[test]
    fn styled_text_and_svg_roundtrip_and_are_appended_to_the_wire_enum() {
        // API v19: both variants ride at the enum tail, so every older
        // variant keeps its bincode tag and an older plugin's panels decode
        // unchanged on a v19 host.
        let tag = |control: &DialogControl| -> u32 {
            let bytes = bincode::serialize(control).expect("serialize control");
            u32::from_le_bytes(bytes[..4].try_into().expect("variant tag"))
        };
        let label = DialogControl::Label {
            id: "l".to_string(),
            text: "x".to_string(),
            align_h: None,
        };
        let styled = DialogControl::StyledText {
            text: "Check passed".to_string(),
            style: TextStyle::Success,
            align_h: Some(HorizontalAlign::Center),
        };
        let svg = DialogControl::Svg {
            id: "chart".to_string(),
            svg: "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 10 10\"/>".to_string(),
            height: Some(240.0),
        };
        assert_eq!(tag(&label), 12);
        assert_eq!(tag(&styled), 13);
        assert_eq!(tag(&svg), 14);
        assert_eq!(styled.id(), None);
        assert_eq!(svg.id(), Some("chart"));

        let panel = PanelDef::new("results", "Results")
            .with_control(styled)
            .with_control(svg);
        let bytes = bincode::serialize(&panel).expect("serialize panel");
        let restored: PanelDef = bincode::deserialize(&bytes).expect("deserialize panel");
        assert_eq!(panel, restored);

        // JSON (manifest/registry tooling) uses lowercase style names and
        // defaults a missing style to `Normal`.
        let json = serde_json::json!({ "StyledText": { "text": "t" } });
        let parsed: DialogControl = serde_json::from_value(json).expect("default style");
        assert_eq!(
            parsed,
            DialogControl::StyledText {
                text: "t".to_string(),
                style: TextStyle::Normal,
                align_h: None,
            }
        );
        assert_eq!(
            serde_json::to_value(TextStyle::Danger).expect("style json"),
            serde_json::json!("danger")
        );
    }

    #[test]
    fn folder_picker_roundtrips_and_is_appended_to_the_wire_enum() {
        // API v32: after the v19 tail, so every older variant keeps its tag.
        let folder = DialogControl::FolderPicker {
            id: "out".to_string(),
            label: "Folder".to_string(),
            default_path: "/plots".to_string(),
        };
        let bytes = bincode::serialize(&folder).expect("serialize control");
        assert_eq!(u32::from_le_bytes(bytes[..4].try_into().unwrap()), 15);
        assert_eq!(folder.id(), Some("out"));
        let dialog = DialogDef::new("Export").with_control(folder);
        let bytes = bincode::serialize(&dialog).expect("serialize dialog");
        let restored: DialogDef = bincode::deserialize(&bytes).expect("deserialize dialog");
        assert_eq!(dialog, restored);
    }

    #[test]
    fn date_field_roundtrips_and_is_appended_to_the_wire_enum() {
        // API v33: after FolderPicker (v32), so every older variant keeps its tag.
        let date = DialogControl::Date {
            id: "issued".to_string(),
            label: "Issued".to_string(),
            default: "26.11.2026".to_string(),
            format: "DD.MM.YYYY".to_string(),
        };
        let bytes = bincode::serialize(&date).expect("serialize control");
        assert_eq!(u32::from_le_bytes(bytes[..4].try_into().unwrap()), 16);
        assert_eq!(date.id(), Some("issued"));
        let dialog = DialogDef::new("Sheet").with_control(date);
        let bytes = bincode::serialize(&dialog).expect("serialize dialog");
        let restored: DialogDef = bincode::deserialize(&bytes).expect("deserialize dialog");
        assert_eq!(dialog, restored);
        // JSON tooling may leave the format out: the host's default applies.
        let json = serde_json::json!({ "Date": { "id": "d", "label": "D", "default": "" } });
        let parsed: DialogControl = serde_json::from_value(json).expect("format defaults");
        assert!(matches!(parsed, DialogControl::Date { ref format, .. } if format.is_empty()));
    }

    #[test]
    fn styled_button_roundtrips_and_is_appended_to_the_wire_enum() {
        // API v36: after Date (v33), so every older variant keeps its tag.
        let tab = DialogControl::StyledButton {
            id: "page_text".to_string(),
            label: "Text".to_string(),
            style: ButtonStyle::Primary,
            action: None,
            align_h: None,
            width: Some(140.0),
        };
        let bytes = bincode::serialize(&tab).expect("serialize control");
        assert_eq!(u32::from_le_bytes(bytes[..4].try_into().unwrap()), 17);
        assert_eq!(tab.id(), Some("page_text"));
        let dialog = DialogDef::new("Tabs").with_control(tab);
        let bytes = bincode::serialize(&dialog).expect("serialize dialog");
        let restored: DialogDef = bincode::deserialize(&bytes).expect("deserialize dialog");
        assert_eq!(dialog, restored);
        // JSON tooling may leave the optional fields out: a normal button.
        let json = serde_json::json!({ "StyledButton": { "id": "b", "label": "B" } });
        let parsed: DialogControl = serde_json::from_value(json).expect("fields default");
        assert!(matches!(
            parsed,
            DialogControl::StyledButton {
                style: ButtonStyle::Normal,
                action: None,
                ..
            }
        ));
        let json =
            serde_json::json!({ "StyledButton": { "id": "b", "label": "B", "style": "primary" } });
        let parsed: DialogControl = serde_json::from_value(json).expect("style by name");
        assert!(matches!(
            parsed,
            DialogControl::StyledButton {
                style: ButtonStyle::Primary,
                ..
            }
        ));
    }

    #[test]
    fn quad_panel_def_roundtrips_over_bincode() {
        // API v15: the quad wire shape (owned strings, OwnedIconKind icon)
        // rides the same serializable-data discipline as PanelDef above.
        let panel = QuadPanelDef::new("align_tools", "Align")
            .with_applies_to(vec![
                "LWPOLYLINE".to_string(),
                "PLUGIN_ALIGN_DISPLAY".to_string(),
            ])
            .with_item(QuadItemDef {
                control_id: "flip".to_string(),
                label: "Flip".to_string(),
                icon: crate::ribbon::IconKind::Glyph("F").into(),
                action: QuadActionDef::Command("FLIPALIGNED".to_string()),
            })
            .with_item(QuadItemDef {
                control_id: "report".to_string(),
                label: "Report".to_string(),
                icon: OwnedIconKind::Svg("<svg/>".into()),
                action: QuadActionDef::Callback,
            });

        assert_eq!(panel.items.len(), 2);
        let bytes = bincode::serialize(&panel).expect("serialize quad panel");
        let restored: QuadPanelDef = bincode::deserialize(&bytes).expect("deserialize quad panel");
        assert_eq!(panel, restored);
    }

    #[test]
    fn panel_snapshot_bincode_roundtrip_preserves_raw_text() {
        let mut fields = HashMap::new();
        fields.insert("name".to_string(), DialogValue::Text("Bracket".to_string()));

        let mut values = HashMap::new();
        values.insert("geometry".to_string(), DialogValue::Fields(fields));
        values.insert(
            "material".to_string(),
            DialogValue::Choice {
                index: 1,
                text: "Steel".to_string(),
            },
        );
        values.insert(
            "rows".to_string(),
            DialogValue::Table(vec![vec!["Bolt".to_string(), "8".to_string()]]),
        );

        let mut raw_text = HashMap::new();
        raw_text.insert("name".to_string(), "Bracket".to_string());
        raw_text.insert("quantity".to_string(), "-".to_string());

        let snapshot = PanelSnapshot {
            panel_id: "part_editor".to_string(),
            plugin_id: "example.part_editor".to_string(),
            tab_id: 42,
            values,
            raw_text,
            errors: vec!["field 'quantity': malformed number".to_string()],
        };
        let bytes = bincode::serialize(&snapshot).expect("serialize panel snapshot");
        let restored: PanelSnapshot =
            bincode::deserialize(&bytes).expect("deserialize panel snapshot");
        assert_eq!(snapshot, restored);
        assert_eq!(
            restored.raw_text.get("quantity").map(String::as_str),
            Some("-")
        );
    }

    #[test]
    fn fields_and_table_bincode_roundtrip() {
        let dialog = DialogDef::new("BOM Inspector")
            .width(600.0)
            .with_control(DialogControl::Fields {
                id: "geom".to_string(),
                title: Some("Geometry Properties".to_string()),
                controls: vec![
                    DialogControl::Number {
                        id: "length".to_string(),
                        label: "Length:".to_string(),
                        default: 100.0,
                        min: Some(0.0),
                        max: None,
                        step: None,
                    },
                    DialogControl::Text {
                        id: "name".to_string(),
                        label: "Part Name:".to_string(),
                        default: "Bracket".to_string(),
                    },
                ],
                collapsed: false,
            })
            .with_control(DialogControl::Table {
                id: "bom".to_string(),
                label: Some("Bill of Materials".to_string()),
                headers: vec![
                    "Item".to_string(),
                    "Qty".to_string(),
                    "Material".to_string(),
                ],
                rows: vec![
                    vec!["Bolt M6".to_string(), "8".to_string(), "Steel".to_string()],
                    vec!["Nut M6".to_string(), "8".to_string(), "Steel".to_string()],
                ],
                allow_add: true,
                allow_delete: true,
            });

        let bytes = bincode::serialize(&dialog).expect("serialize dialog");
        let restored: DialogDef = bincode::deserialize(&bytes).expect("deserialize dialog");
        assert_eq!(dialog, restored);

        let mut field_map = HashMap::new();
        field_map.insert("length".to_string(), DialogValue::Number(100.0));
        field_map.insert("name".to_string(), DialogValue::Text("Bracket".to_string()));

        let mut values = HashMap::new();
        values.insert("geom".to_string(), DialogValue::Fields(field_map));
        values.insert(
            "bom".to_string(),
            DialogValue::Table(vec![vec![
                "Bolt M6".to_string(),
                "10".to_string(),
                "Steel".to_string(),
            ]]),
        );
        let response = DialogResponse::Submitted(values);

        let resp_bytes = bincode::serialize(&response).expect("serialize response");
        let restored_resp: DialogResponse =
            bincode::deserialize(&resp_bytes).expect("deserialize response");
        assert_eq!(response, restored_resp);
    }

    #[test]
    fn dialog_event_and_action_response_bincode_roundtrip() {
        let mut current_values = HashMap::new();
        current_values.insert("count".to_string(), DialogValue::Number(42.0));
        current_values.insert(
            "category".to_string(),
            DialogValue::ChoiceOptions {
                options: vec!["A".to_string(), "B".to_string()],
                selected_index: 1,
            },
        );
        current_values.insert("btn".to_string(), DialogValue::Enabled(false));
        current_values.insert("section".to_string(), DialogValue::Visible(true));

        let event = DialogEvent {
            control_id: "pick_file".to_string(),
            action: "pick".to_string(),
            value: Some(DialogValue::FilePath("C:/scripts/test.lsp".to_string())),
            current_values: current_values.clone(),
        };

        let evt_bytes = bincode::serialize(&event).expect("serialize event");
        let restored_evt: DialogEvent =
            bincode::deserialize(&evt_bytes).expect("deserialize event");
        assert_eq!(event, restored_evt);

        let mut update_values = HashMap::new();
        update_values.insert(
            "startup_scripts".to_string(),
            DialogValue::Table(vec![vec!["C:/scripts/test.lsp".to_string()]]),
        );
        update_values.insert(
            "status_label".to_string(),
            DialogValue::Text("Script added".to_string()),
        );

        let action_resp = DialogActionResponse::UpdateValues(update_values);
        let resp_bytes = bincode::serialize(&action_resp).expect("serialize action response");
        let restored_resp: DialogActionResponse =
            bincode::deserialize(&resp_bytes).expect("deserialize action response");
        assert_eq!(action_resp, restored_resp);
    }

    #[test]
    fn dialog_value_and_info_text_bincode_wire_compatibility() {
        let cases: Vec<(u32, DialogValue)> = vec![
            (0, DialogValue::Text("hello".into())),
            (1, DialogValue::Number(1.5)),
            (2, DialogValue::Bool(true)),
            (
                3,
                DialogValue::Choice {
                    index: 0,
                    text: "A".into(),
                },
            ),
            (4, DialogValue::Color([255, 0, 128])),
            (5, DialogValue::FilePath("a.lsp".into())),
            (6, DialogValue::Fields(HashMap::new())),
            (7, DialogValue::Table(vec![])),
            (
                8,
                DialogValue::ChoiceOptions {
                    options: vec!["X".into()],
                    selected_index: 0,
                },
            ),
            (9, DialogValue::Enabled(false)),
            (10, DialogValue::Visible(true)),
            (19, DialogValue::Invalid(true)),
            (20, DialogValue::ScrollToRow(3)),
            (22, DialogValue::RowItalic(true)),
            (23, DialogValue::RowTooltip(Some("An object".into()))),
        ];

        for (expected_discriminant, val) in cases {
            let bytes = bincode::serialize(&val).expect("serialize DialogValue");
            let disc = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
            assert_eq!(
                disc, expected_discriminant,
                "DialogValue discriminant mismatch for {val:?}"
            );
        }

        // Old plugin's InfoText layout: discriminant 0u32 + String + Option<HorizontalAlign>
        let mut legacy_info_bytes = Vec::new();
        legacy_info_bytes.extend_from_slice(&0u32.to_le_bytes());
        legacy_info_bytes.extend_from_slice(&bincode::serialize(&"Hello".to_string()).unwrap());
        legacy_info_bytes
            .extend_from_slice(&bincode::serialize(&Some(HorizontalAlign::Center)).unwrap());

        let decoded: DialogControl =
            bincode::deserialize(&legacy_info_bytes).expect("decode legacy InfoText");
        assert_eq!(
            decoded,
            DialogControl::InfoText {
                text: "Hello".to_string(),
                align_h: Some(HorizontalAlign::Center),
            }
        );
    }

    /// A deeply nested `Row` chain still decodes under the budget unchanged.
    #[test]
    fn dialog_decode_accepts_nesting_within_budget() {
        let mut control = DialogControl::Text {
            id: "leaf".to_string(),
            label: String::new(),
            default: String::new(),
        };
        for _ in 0..MAX_DIALOG_NESTING - 1 {
            control = DialogControl::row(vec![control]);
        }
        dialog_decode_frame_begin();
        let bytes = bincode::serialize(&control).expect("serialize dialog control");
        let restored: DialogControl = bincode::deserialize(&bytes).expect("decode dialog control");
        assert_eq!(restored, control);
    }

    /// API v55: the typed table appends at the wire tail (tag 24) and
    /// round-trips over bincode with its column kinds.
    #[cfg(feature = "host")]
    #[test]
    fn typed_table_v55_wire_tail_is_pinned() {
        let table = DialogControl::TypedTable {
            id: "objects".to_owned(),
            label: None,
            headers: vec!["Name".to_owned(), "Size".to_owned(), "Note".to_owned()],
            rows: vec![vec!["P1".to_owned(), "DN50".to_owned(), String::new()]],
            allow_add: false,
            allow_delete: false,
            columns: vec![
                TableColumnKind::ReadOnly,
                TableColumnKind::Choice {
                    options: vec!["DN50".to_owned(), "DN80".to_owned()],
                },
            ],
        };
        let bytes = bincode::serialize(&table).expect("serialize control");
        assert_eq!(u32::from_le_bytes(bytes[..4].try_into().expect("variant tag")), 24);
        let back: DialogControl = bincode::deserialize(&bytes).expect("deserialize control");
        assert_eq!(back, table);
        assert_eq!(back.table_column_kinds().len(), 2);
    }

    /// API v57: tabs append at the wire tail (tag 25) and round-trip over
    /// bincode with their pages.
    #[cfg(feature = "host")]
    #[test]
    fn tabs_v57_wire_tail_is_pinned() {
        let page = |id: &str| {
            DialogControl::column(vec![DialogControl::Text {
                id: id.to_owned(),
                label: "Name".to_owned(),
                default: String::new(),
            }])
        };
        let tabs = DialogControl::Tabs {
            id: "kind".to_owned(),
            labels: vec!["Pipes".to_owned(), "Valves".to_owned()],
            pages: vec![page("pipe"), page("valve")],
            default_index: 1,
        };
        let bytes = bincode::serialize(&tabs).expect("serialize control");
        assert_eq!(
            u32::from_le_bytes(bytes[..4].try_into().expect("variant tag")),
            25
        );
        let back: DialogControl = bincode::deserialize(&bytes).expect("deserialize control");
        assert_eq!(back, tabs);
        assert_eq!(back.id(), Some("kind"));
    }

    /// API v61: the host pickers append at the wire tail (tags 26 and 27),
    /// the colour value at its own (tag 12); each round-trips over bincode.
    /// A colour's text form reads back as the same colour.
    #[cfg(feature = "host")]
    #[test]
    fn host_pickers_v61_wire_tail_is_pinned() {
        let tag = |bytes: &[u8]| u32::from_le_bytes(bytes[..4].try_into().expect("variant tag"));
        let layer = DialogControl::HostPicker {
            id: "layer".to_owned(),
            label: "Layer".to_owned(),
            table: HostTable::Layer,
            default: "0".to_owned(),
        };
        let color = DialogControl::CadColorPicker {
            id: "color".to_owned(),
            label: "Color".to_owned(),
            default: CadColor::ByLayer,
        };
        for (control, expected) in [(layer, 26), (color, 27)] {
            let bytes = bincode::serialize(&control).expect("serialize control");
            assert_eq!(tag(&bytes), expected);
            let back: DialogControl = bincode::deserialize(&bytes).expect("deserialize control");
            assert_eq!(back, control);
            assert!(back.id().is_some());
        }
        let value = DialogValue::CadColor(CadColor::Rgb([255, 128, 0]));
        let bytes = bincode::serialize(&value).expect("serialize value");
        assert_eq!(tag(&bytes), 12);
        assert_eq!(
            bincode::deserialize::<DialogValue>(&bytes).expect("deserialize value"),
            value
        );
        for color in [
            CadColor::ByLayer,
            CadColor::ByBlock,
            CadColor::Index(7),
            CadColor::Rgb([255, 128, 0]),
        ] {
            assert_eq!(color.to_string().parse::<CadColor>(), Ok(color));
        }
        assert!("8,8".parse::<CadColor>().is_err());
        assert!("256".parse::<CadColor>().is_err());
    }

    /// API v62: the multi-line text field appends at the wire tail (tag 28)
    /// and round-trips over bincode.
    #[cfg(feature = "host")]
    #[test]
    fn text_area_v62_wire_tail_is_pinned() {
        let area = DialogControl::TextArea {
            id: "note".to_owned(),
            label: "Note".to_owned(),
            default: "First line\nSecond line".to_owned(),
            lines: 4,
        };
        let bytes = bincode::serialize(&area).expect("serialize control");
        assert_eq!(
            u32::from_le_bytes(bytes[..4].try_into().expect("variant tag")),
            28
        );
        let back: DialogControl = bincode::deserialize(&bytes).expect("deserialize control");
        assert_eq!(back, area);
        assert_eq!(back.id(), Some("note"));
    }

    #[cfg(feature = "host")]
    #[test]
    fn list_row_accents_trail_v84_definitions_and_updates() {
        let id = list_row_id("objects", 1);
        let rgb = [16, 128, 255];
        let dialog = DialogDef::new("Objects").sortable_table("details");
        let panel = PanelDef::new("browse", "Objects").with_sortable_table("details");

        // A v84 payload ends after sortable_tables, before the map of the
        // accents and the one of the trees (v90).
        let empty = bincode::serialize(&(
            HashMap::<String, [u8; 3]>::new(),
            HashMap::<String, Vec<ListTreeRow>>::new(),
        ))
        .unwrap();
        let dialog_bytes = bincode::serialize(&dialog).unwrap();
        let panel_bytes = bincode::serialize(&panel).unwrap();
        // The fields that report Enter (API v94), the controls that open hidden
        // (API v96), the steps of the wheel (API v97), the previews that
        // report the pointer (API v114), the blocking window, the controls
        // only a person can use and the fitted window (API v115).
        let v92_dialog = dialog_bytes.strip_suffix(&[0; 8 + 8 + 8 + 8 + 1 + 8 + 1 + 8]).unwrap();
        assert_eq!(bincode::deserialize::<DialogDef>(v92_dialog).unwrap(), dialog);
        let old_dialog = v92_dialog.strip_suffix(empty.as_slice()).unwrap();
        let no_icon = bincode::serialize(&None::<OwnedIconKind>).unwrap();
        let v96_panel = panel_bytes.strip_suffix(&[0; 8 + 8 + 8 + 8]).unwrap();
        assert_eq!(bincode::deserialize::<PanelDef>(v96_panel).unwrap(), panel);
        let v92_panel = v96_panel.strip_suffix(no_icon.as_slice()).unwrap();
        assert_eq!(bincode::deserialize::<PanelDef>(v92_panel).unwrap(), panel);
        // The footer count and the fill heights (API v91).
        let v90_panel = v92_panel.strip_suffix(&[0; 2 + 8]).unwrap();
        let old_panel = v90_panel.strip_suffix(empty.as_slice()).unwrap();
        assert_eq!(bincode::deserialize::<DialogDef>(old_dialog).unwrap(), dialog);
        assert_eq!(bincode::deserialize::<PanelDef>(old_panel).unwrap(), panel);

        let dialog = dialog.row_color(&id, rgb).submits("name").hidden("note").wheel_steps("size", ["1", "2"]);
        let panel = panel
            .with_row_color(&id, rgb)
            .with_icon(crate::ribbon::IconKind::Svg(b"<svg/>"));
        assert_eq!(dialog.row_colors[&id], rgb);
        assert_eq!(panel.row_colors[&id], rgb);
        let bytes = bincode::serialize(&dialog).unwrap();
        assert_eq!(bincode::deserialize::<DialogDef>(&bytes).unwrap(), dialog);
        let bytes = bincode::serialize(&panel).unwrap();
        assert_eq!(bincode::deserialize::<PanelDef>(&bytes).unwrap(), panel);

        for update in [DialogValue::RowAccent(Some(rgb)), DialogValue::RowAccent(None)] {
            let bytes = bincode::serialize(&update).unwrap();
            assert_eq!(bytes[..4], 14u32.to_le_bytes());
            assert_eq!(bincode::deserialize::<DialogValue>(&bytes).unwrap(), update);
        }
    }

    #[cfg(feature = "host")]
    #[test]
    fn list_trees_trail_v89_definitions_and_updates() {
        let rows = vec![
            ListTreeRow { depth: 0, expanded: Some(true) },
            ListTreeRow { depth: 1, expanded: None },
        ];
        let panel = PanelDef::new("browse", "Objects").with_row_color("objects#0", [1, 2, 3]);
        let empty = bincode::serialize(&HashMap::<String, Vec<ListTreeRow>>::new()).unwrap();
        let bytes = bincode::serialize(&panel).unwrap();
        // The tree map, the footer count and the fill heights (API v91), the
        // icon (API v94), the steps of the wheel (API v97), the previews that
        // report the pointer (API v114) and the controls only a person can use
        // (API v115).
        let old = bytes
            .strip_suffix(
                [empty.as_slice(), &[0; 2], &[0; 8], &[0], &[0; 8 + 8 + 8 + 8]]
                    .concat()
                    .as_slice(),
            )
            .unwrap();
        assert_eq!(bincode::deserialize::<PanelDef>(old).unwrap(), panel);
        let panel = panel.with_list_tree("objects", rows.clone());
        let bytes = bincode::serialize(&panel).unwrap();
        assert_eq!(bincode::deserialize::<PanelDef>(&bytes).unwrap(), panel);
        let dialog = DialogDef::new("Objects").list_tree("objects", rows.clone());
        let bytes = bincode::serialize(&dialog).unwrap();
        assert_eq!(bincode::deserialize::<DialogDef>(&bytes).unwrap(), dialog);
        let update = DialogValue::ListTree(rows);
        let bytes = bincode::serialize(&update).unwrap();
        assert_eq!(bytes[..4], 15u32.to_le_bytes());
        assert_eq!(bincode::deserialize::<DialogValue>(&bytes).unwrap(), update);
    }

    #[cfg(feature = "host")]
    #[test]
    fn footer_and_fill_heights_trail_v90_panels() {
        let list = |id: &str| DialogControl::ListBox {
            id: id.to_owned(),
            label: String::new(),
            options: vec![],
            default_selected: vec![],
            multi_select: false,
            height: None,
        };
        let panel = PanelDef::new("browse", "Objects").with_control(list("tree"));
        let bytes = bincode::serialize(&panel).unwrap();
        // A v90 payload ends before the count, the empty map, the icon and the
        // steps of the wheel.
        let old = &bytes[..bytes.len() - 2 - 8 - 1 - 8];
        assert_eq!(bincode::deserialize::<PanelDef>(old).unwrap(), panel);
        let panel = panel
            .with_footer(list("fields"))
            .with_control(list("after"))
            .with_fill_height("tree", 5.0)
            .with_fill_height("fields", 100.0);
        let ids = |controls: &[DialogControl]| controls.iter().filter_map(|c| c.id().map(str::to_owned)).collect::<Vec<_>>();
        assert_eq!(ids(panel.body()), ["tree", "after"]);
        assert_eq!(ids(&panel.controls), ["tree", "after", "fields"]);
        assert_eq!((panel.fill_height("tree"), panel.fill_height("fields")), (Some(48.0), None));
        let bytes = bincode::serialize(&panel).unwrap();
        assert_eq!(bincode::deserialize::<PanelDef>(&bytes).unwrap(), panel);
    }

    /// API v84: a sized column appends at the control wire tail (tag 31)
    /// and round-trips over bincode.
    #[cfg(feature = "host")]
    #[test]
    fn sized_v84_wire_tail_is_pinned() {
        let tag = |bytes: &[u8]| u32::from_le_bytes(bytes[..4].try_into().expect("variant tag"));
        for width in [ControlWidth::Fixed(120.0), ControlWidth::Fill(2)] {
            let sized = DialogControl::sized(width, vec![DialogControl::row(vec![])]);
            let bytes = bincode::serialize(&sized).expect("serialize control");
            assert_eq!(tag(&bytes), 31);
            let back: DialogControl = bincode::deserialize(&bytes).expect("deserialize control");
            assert_eq!(back, sized);
            assert_eq!(back.id(), None);
        }
    }

    /// API v92: a list row appends at the control wire tail (tag 32) and
    /// round-trips over bincode; its marks and icons keep their tags.
    #[cfg(feature = "host")]
    #[test]
    fn list_row_v92_wire_tail_is_pinned() {
        let tag = |bytes: &[u8]| u32::from_le_bytes(bytes[..4].try_into().expect("variant tag"));
        for (mark, mark_tag) in [(RowMark::Check(true), 0), (RowMark::Eye(false), 1)] {
            assert_eq!(tag(&bincode::serialize(&mark).expect("serialize mark")), mark_tag);
            let row = DialogControl::ListRow {
                id: "roads".to_owned(),
                title: "Roads".to_owned(),
                detail: Some("No answer".to_owned()),
                detail_style: TextStyle::Danger,
                mark: Some(mark),
                note: Some("3".to_owned()),
                button: Some("Add".to_owned()),
                icon: Some(RowIcon::Add),
                tree: ListTreeRow { depth: 2, expanded: Some(true) },
                heads_group: true,
            };
            let bytes = bincode::serialize(&row).expect("serialize control");
            assert_eq!(tag(&bytes), 32);
            assert_eq!(bytes[bytes.len() - 5..], [2, 0, 1, 1, 1]);
            let back: DialogControl = bincode::deserialize(&bytes).expect("deserialize control");
            assert_eq!(back, row);
            assert_eq!(back.id(), Some("roads"));
        }
        let icons = [RowIcon::Add, RowIcon::ZoomTo, RowIcon::Stop, RowIcon::Again];
        for (icon, icon_tag) in icons.into_iter().zip(0..) {
            assert_eq!(tag(&bincode::serialize(&icon).expect("serialize icon")), icon_tag);
        }
    }

    /// API v95: a map appends at the control wire tail (tag 33), its values
    /// at the value tail (16 to 18), and all round-trip over bincode; a list
    /// of points past the cap is refused.
    #[cfg(feature = "host")]
    #[test]
    fn map_v95_wire_tail_is_pinned() {
        let tag = |bytes: &[u8]| u32::from_le_bytes(bytes[..4].try_into().expect("variant tag"));
        let view = MapView { center: [4.69, 51.81], zoom: 15.5 };
        let corners = vec![[4.68, 51.80], [4.70, 51.80], [4.70, 51.82], [4.68, 51.82]];
        let map = DialogControl::Map {
            id: "map".to_owned(),
            height: 400.0,
            view,
            area: corners.clone(),
            credit: "© someone".to_owned(),
        };
        let bytes = bincode::serialize(&map).expect("serialize control");
        assert_eq!(tag(&bytes), 33);
        let back: DialogControl = bincode::deserialize(&bytes).expect("deserialize control");
        assert_eq!(back, map);
        assert_eq!(back.id(), Some("map"));

        let id = MapTileId { zoom: 15, x: 16810, y: 10855 };
        let update = MapUpdate {
            tiles: vec![MapTile { id, picture: vec![137, 80, 78, 71] }],
            view: Some(view),
            area: Some(corners.clone()),
        };
        for (value, value_tag) in [
            (DialogValue::Map(update), 16),
            (DialogValue::MapTiles(vec![id]), 17),
            (DialogValue::MapPoints(corners), 18),
        ] {
            let bytes = bincode::serialize(&value).expect("serialize value");
            assert_eq!(tag(&bytes), value_tag);
            assert_eq!(bincode::deserialize::<DialogValue>(&bytes).expect("deserialize value"), value);
        }
        let many = vec![[0.0, 0.0]; MAX_MAP_POINTS + 1];
        let area = MapUpdate { area: Some(many.clone()), ..MapUpdate::default() };
        for value in [DialogValue::MapPoints(many), DialogValue::Map(area)] {
            let bytes = bincode::serialize(&value).expect("serialize value");
            assert!(bincode::deserialize::<DialogValue>(&bytes).is_err());
        }
    }

    /// API v79: the popup appends at the control wire tail (tag 30) and
    /// round-trips over bincode; one without a trigger, or holding another
    /// popup, is refused.
    #[cfg(feature = "host")]
    #[test]
    fn popup_v79_wire_tail_is_pinned() {
        let tag = |bytes: &[u8]| u32::from_le_bytes(bytes[..4].try_into().expect("variant tag"));
        let trigger = DialogControl::Button {
            id: "pick".to_owned(),
            label: "Objects".to_owned(),
            action: None,
            align_h: None,
            width: None,
        };
        let list = DialogControl::ListBox {
            id: "tree".to_owned(),
            label: String::new(),
            options: vec!["A".to_owned(), "B".to_owned()],
            default_selected: vec![],
            multi_select: false,
            height: Some(200.0),
        };
        let popup = DialogControl::Popup {
            id: "objects".to_owned(),
            controls: vec![trigger.clone(), list],
            width: Some(300.0),
        };
        let bytes = bincode::serialize(&popup).expect("serialize control");
        assert_eq!(tag(&bytes), 30);
        let back: DialogControl = bincode::deserialize(&bytes).expect("deserialize control");
        assert_eq!(back, popup);
        assert_eq!(back.id(), Some("objects"));

        let empty = DialogControl::Popup {
            id: "empty".to_owned(),
            controls: vec![],
            width: None,
        };
        let bytes = bincode::serialize(&empty).expect("serialize control");
        assert!(bincode::deserialize::<DialogControl>(&bytes).is_err());
        let nested = DialogControl::Popup {
            id: "outer".to_owned(),
            controls: vec![trigger, DialogControl::column(vec![popup])],
            width: None,
        };
        let bytes = bincode::serialize(&nested).expect("serialize control");
        assert!(bincode::deserialize::<DialogControl>(&bytes).is_err());
    }

    /// API v109: the scrolled column appends at the control wire tail (tag
    /// 34), and a popup in one inside a popup is still refused.
    #[cfg(feature = "host")]
    #[test]
    fn scroll_v109_wire_tail_is_pinned() {
        let scroll = DialogControl::scroll(300.0, vec![DialogControl::ListRow {
            id: "line".to_owned(),
            title: "DASHED".to_owned(),
            detail: None,
            detail_style: TextStyle::default(),
            mark: None,
            note: None,
            button: None,
            icon: None,
            tree: ListTreeRow::default(),
            heads_group: false,
        }]);
        let bytes = bincode::serialize(&scroll).expect("serialize control");
        assert_eq!(bytes[..4], 34u32.to_le_bytes());
        let back: DialogControl = bincode::deserialize(&bytes).expect("deserialize control");
        assert_eq!(back, scroll);
        let popup = |controls| DialogControl::Popup { id: "p".to_owned(), controls, width: None };
        let nested = popup(vec![scroll.clone(), DialogControl::scroll(9.0, vec![popup(vec![scroll])])]);
        let bytes = bincode::serialize(&nested).expect("serialize control");
        assert!(bincode::deserialize::<DialogControl>(&bytes).is_err());
    }

    /// API v64: the sketch appends at the control wire tail (tag 29), its
    /// update at the value tail (tag 13); both round-trip over bincode, and
    /// a drawing past the item cap is refused.
    #[cfg(feature = "host")]
    #[test]
    fn sketch_v64_wire_tail_is_pinned() {
        let tag = |bytes: &[u8]| u32::from_le_bytes(bytes[..4].try_into().expect("variant tag"));
        let items = vec![
            SketchItem::Line {
                from: [0.0, 0.0],
                to: [40.0, 20.0],
                color: None,
            },
            SketchItem::Polyline {
                points: vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]],
                closed: true,
                color: Some([255, 0, 0]),
            },
            SketchItem::Arc {
                center: [20.0, 20.0],
                radius: 5.0,
                start: 0.0,
                end: 90.0,
                color: None,
            },
            SketchItem::Text {
                at: [2.0, 2.0],
                text: "DN25".to_owned(),
                size: 12.0,
                color: None,
            },
        ];
        let sketch = DialogControl::Sketch {
            id: "riser".to_owned(),
            width: 120.0,
            height: 80.0,
            items: items.clone(),
        };
        let bytes = bincode::serialize(&sketch).expect("serialize control");
        assert_eq!(tag(&bytes), 29);
        let back: DialogControl = bincode::deserialize(&bytes).expect("deserialize control");
        assert_eq!(back, sketch);
        assert_eq!(back.id(), Some("riser"));

        let value = DialogValue::Sketch(items);
        let bytes = bincode::serialize(&value).expect("serialize value");
        assert_eq!(tag(&bytes), 13);
        assert_eq!(
            bincode::deserialize::<DialogValue>(&bytes).expect("deserialize value"),
            value
        );

        let line = SketchItem::Line {
            from: [0.0, 0.0],
            to: [1.0, 1.0],
            color: None,
        };
        let too_many = DialogValue::Sketch(vec![line; MAX_SKETCH_ITEMS + 1]);
        let bytes = bincode::serialize(&too_many).expect("serialize value");
        assert!(bincode::deserialize::<DialogValue>(&bytes).is_err());
    }

    /// API v114: the previews that report the pointer trail both definitions,
    /// and their points append at the value tail (tag 21).
    #[cfg(feature = "host")]
    #[test]
    fn preview_pointer_v114_wire_tail_is_pinned() {
        let dialog = DialogDef::new("Title block");
        let panel = PanelDef::new("sheet", "Sheet");
        let bytes = bincode::serialize(&dialog).unwrap();
        let old = bytes.strip_suffix(&[0; 8 + 1 + 8 + 1 + 8]).unwrap();
        assert_eq!(bincode::deserialize::<DialogDef>(old).unwrap(), dialog);
        let bytes = bincode::serialize(&panel).unwrap();
        let old = bytes.strip_suffix(&[0; 8 + 8]).unwrap();
        assert_eq!(bincode::deserialize::<PanelDef>(old).unwrap(), panel);
        assert!(dialog.pointer.is_empty() && panel.pointer.is_empty());

        for on in [PointerUse::Click, PointerUse::Drag, PointerUse::Live] {
            let dialog = dialog.clone().pointer("picture", on);
            let panel = panel.clone().with_pointer("picture", on);
            assert_eq!(
                (dialog.pointer["picture"], panel.pointer["picture"]),
                (on, on)
            );
            let bytes = bincode::serialize(&dialog).unwrap();
            assert_eq!(bincode::deserialize::<DialogDef>(&bytes).unwrap(), dialog);
            let bytes = bincode::serialize(&panel).unwrap();
            assert_eq!(bincode::deserialize::<PanelDef>(&bytes).unwrap(), panel);
        }

        let value = DialogValue::PreviewPoints(vec![[1.0, 2.0], [3.5, -4.0]]);
        let bytes = bincode::serialize(&value).unwrap();
        assert_eq!(bytes[..4], 21u32.to_le_bytes());
        assert_eq!(bincode::deserialize::<DialogValue>(&bytes).unwrap(), value);
        let three = bincode::serialize(&DialogValue::PreviewPoints(vec![[0.0; 2]; 3])).unwrap();
        assert!(bincode::deserialize::<DialogValue>(&three).is_err());
    }

    /// API v115: the controls only a person can use trail both definitions,
    /// in a dialog after the flag that blocks the window.
    #[cfg(feature = "host")]
    #[test]
    fn person_only_v115_wire_tail_is_pinned() {
        let dialog = DialogDef::new("Permission").pointer("picture", PointerUse::Click);
        let panel = PanelDef::new("sources", "Sources").with_pointer("picture", PointerUse::Click);
        let bytes = bincode::serialize(&dialog).unwrap();
        let v114 = bytes.strip_suffix(&[0; 1 + 8 + 1 + 8]).unwrap();
        assert_eq!(bincode::deserialize::<DialogDef>(v114).unwrap(), dialog);
        let bytes = bincode::serialize(&panel).unwrap();
        let v114 = bytes.strip_suffix(&[0; 8 + 8]).unwrap();
        assert_eq!(bincode::deserialize::<PanelDef>(v114).unwrap(), panel);

        let dialog = dialog.blocking(true).person_only(CONFIRM_ID);
        let panel = panel.with_person_only("allow");
        assert_eq!((&dialog.person_only[0][..], &panel.person_only[0][..]), ("accept", "allow"));
        let bytes = bincode::serialize(&dialog).unwrap();
        assert_eq!(bincode::deserialize::<DialogDef>(&bytes).unwrap(), dialog);
        let bytes = bincode::serialize(&panel).unwrap();
        assert_eq!(bincode::deserialize::<PanelDef>(&bytes).unwrap(), panel);
    }

    /// API v115: the flag that fits the window ends a dialog, after the
    /// controls only a person can use.
    #[cfg(feature = "host")]
    #[test]
    fn fit_window_v115_wire_tail_is_pinned() {
        let dialog = DialogDef::new("Place").person_only(CONFIRM_ID);
        let bytes = bincode::serialize(&dialog).unwrap();
        let older = bytes.strip_suffix(&[0; 1 + 8]).unwrap();
        assert_eq!(bincode::deserialize::<DialogDef>(older).unwrap(), dialog);

        let dialog = dialog.fit_window(true);
        let fitted = bincode::serialize(&dialog).unwrap();
        assert_eq!(fitted, [older, &[1], &[0; 8]].concat());
        assert_eq!(bincode::deserialize::<DialogDef>(&fitted).unwrap(), dialog);
    }

    /// API v119: the rows in italics end both definitions.
    #[cfg(feature = "host")]
    #[test]
    fn italic_rows_v119_wire_tail_is_pinned() {
        let id = list_row_id("objects", 1);
        let dialog = DialogDef::new("Objects").fit_window(true);
        let bytes = bincode::serialize(&dialog).unwrap();
        let v118 = bytes.strip_suffix(&[0; 8]).unwrap();
        assert_eq!(bincode::deserialize::<DialogDef>(v118).unwrap(), dialog);
        let panel = PanelDef::new("browse", "Objects").with_person_only("allow");
        let bytes = bincode::serialize(&panel).unwrap();
        let v118 = bytes.strip_suffix(&[0; 8]).unwrap();
        assert_eq!(bincode::deserialize::<PanelDef>(v118).unwrap(), panel);

        let (dialog, panel) = (dialog.italic_row(&id), panel.with_italic_row(&id));
        let bytes = bincode::serialize(&dialog).unwrap();
        assert_eq!(bincode::deserialize::<DialogDef>(&bytes).unwrap(), dialog);
        let bytes = bincode::serialize(&panel).unwrap();
        assert_eq!(bincode::deserialize::<PanelDef>(&bytes).unwrap(), panel);
        assert_eq!((&dialog.italic_rows[0], &panel.italic_rows[0]), (&id, &id));
    }

    /// API v51 (stage S08): the host-paged table binding appends at the
    /// wire tail (tag 23) without shifting any earlier variant, round-trips
    /// over bincode, and carries a bound child source. A column list past
    /// the cap is refused by the decoder.
    #[test]
    fn host_paged_table_v50_wire_tail_is_pinned() {
        let tag = |control: &DialogControl| -> u32 {
            let bytes = bincode::serialize(control).expect("serialize control");
            u32::from_le_bytes(bytes[..4].try_into().expect("variant tag"))
        };
        let table = DialogControl::HostPagedTable {
            id: "segments".to_owned(),
            label: Some("Segments".to_owned()),
            op: "entity.list@1".to_owned(),
            args_json: r#"{"kind":"cogo_point"}"#.to_owned(),
            columns: vec![
                crate::dialog::HostTableColumn {
                    id: "ref".to_owned(),
                    label: "Handle".to_owned(),
                    path: "ref".to_owned(),
                    format: "text".to_owned(),
                    ..Default::default()
                },
                crate::dialog::HostTableColumn {
                    id: "description".to_owned(),
                    label: "Description".to_owned(),
                    path: "kind".to_owned(),
                    format: "text".to_owned(),
                    write: Some("/civil/description".to_owned()),
                    ..Default::default()
                },
            ],
            key_column: "ref".to_owned(),
            tree: true,
            grant_id: Some("抽奖-OCSGR1-1".to_owned()),
            child: Some(crate::dialog::HostTableChild {
                op: "entity.page@1".to_owned(),
                args_json: r#"{"handle":"$row_key","collection":"/civil/point_numbers"}"#
                    .to_owned(),
            }),
        };
        assert_eq!(tag(&table), 23);
        let bytes = bincode::serialize(&table).expect("serialize");
        let restored: DialogControl = bincode::deserialize(&bytes).expect("decode");
        assert_eq!(restored, table);
        assert!(
            crate::dialog::check_host_paged_table(
                "segments",
                Some(&"Segments".to_owned()),
                "entity.list@1",
                r#"{"kind":"cogo_point"}"#,
                &[
                    crate::dialog::HostTableColumn {
                        id: "ref".to_owned(),
                        label: "Handle".to_owned(),
                        path: "ref".to_owned(),
                        format: "text".to_owned(),
                        ..Default::default()
                    },
                    crate::dialog::HostTableColumn {
                        id: "description".to_owned(),
                        label: "Description".to_owned(),
                        path: "kind".to_owned(),
                        format: "text".to_owned(),
                        write: Some("/civil/description".to_owned()),
                        ..Default::default()
                    },
                ],
                "ref",
                Some(&"抽奖-OCSGR1-1".to_owned()),
            )
            .is_ok(),
            "the pinned binding passes its checks"
        );
        // The earlier v37 tail keeps its tags.
        assert_eq!(
            tag(&DialogControl::Password {
                id: "pw".to_owned(),
                label: String::new(),
                default: String::new(),
            }),
            21
        );
        assert_eq!(
            tag(&DialogControl::ImageButton {
                id: "ib".to_owned(),
                label: None,
                svg: String::new(),
                height: None,
                action: None,
            }),
            22
        );
        assert_eq!(
            tag(&DialogControl::ImageButton {
                id: "ib".to_owned(),
                label: None,
                svg: String::new(),
                height: None,
                action: None,
            }),
            22
        );
        // A column list past the cap refuses at the decoder.
        let wide = DialogControl::HostPagedTable {
            id: "wide".to_owned(),
            label: None,
            op: "entity.list@1".to_owned(),
            args_json: "{}".to_owned(),
            columns: (0..=MAX_HOST_TABLE_COLUMNS)
                .map(|index| crate::dialog::HostTableColumn {
                    id: format!("c{index}"),
                    label: String::new(),
                    path: String::new(),
                    format: "text".to_owned(),
                    ..Default::default()
                })
                .collect(),
            key_column: "c0".to_owned(),
            tree: false,
            grant_id: None,
            child: None,
        };
        let bytes = bincode::serialize(&wide).expect("serialize");
        assert!(bincode::deserialize::<DialogControl>(&bytes).is_err());
    }

    /// The appended read columns (API v52): a column that names a read
    /// path and an element index round-trips over bincode with its tag
    /// unchanged, and a legacy column payload — one that ends after the
    /// fields the older bindings knew — decodes with the read path and
    /// index both absent.
    #[test]
    fn host_table_column_read_path_and_index_round_trip() {
        let column = crate::dialog::HostTableColumn {
            id: "easting".to_owned(),
            label: "Easting (X)".to_owned(),
            path: "ref".to_owned(),
            format: "number".to_owned(),
            read: Some("/civil/position".to_owned()),
            index: Some(0),
            ..Default::default()
        };
        let bytes = bincode::serialize(&column).expect("serialize column");
        let restored: crate::dialog::HostTableColumn =
            bincode::deserialize(&bytes).expect("decode column");
        assert_eq!(restored, column);

        // The older payload: the five fields a column serialized before the
        // read path existed, ending directly after them.
        let legacy = {
            let mut bytes = bincode::serialize(&"easting".to_string()).unwrap();
            bytes.extend_from_slice(&bincode::serialize(&"Easting (X)".to_string()).unwrap());
            bytes.extend_from_slice(&bincode::serialize(&"ref".to_string()).unwrap());
            bytes.extend_from_slice(&bincode::serialize(&"number".to_string()).unwrap());
            bytes.extend_from_slice(
                &bincode::serialize(&Some("/civil/number".to_string())).unwrap(),
            );
            bytes
        };
        let older: crate::dialog::HostTableColumn =
            bincode::deserialize(&legacy).expect("the older payload decodes");
        assert_eq!(older.read, None, "the older payload carries no read path");
        assert_eq!(older.index, None, "the older payload carries no index");
    }

    /// API v51 (stage S08): the v7 `UpdatePanel` request keeps its value-map
    /// payload and its discriminant byte-for-byte, and the two optional
    /// direct-edit fields (`cell_errors`, `kpis`) ride the new
    /// `UpdatePanelValues` request appended at the enum's tail. A payload
    /// that carries them decodes with them; a v51-shaped payload without
    /// them decodes with both empty; and [`UpdatePanelValues::check`]
    /// refuses an over-cap payload.
    #[test]
    fn update_panel_values_decode_legacy_payloads_and_carry_the_fields() {
        use crate::ipc::protocol::{PluginRequest, PluginResponse};
        let tag = |request: &PluginRequest| -> u32 {
            let bytes = bincode::serialize(request).expect("serialize request");
            u32::from_le_bytes(bytes[..4].try_into().expect("variant tag"))
        };
        let mut values = std::collections::HashMap::new();
        values.insert("length".to_owned(), DialogValue::Text("2.5".to_owned()));
        // The v7 request keeps its discriminant and its map payload.
        let plain: PluginRequest = PluginRequest::UpdatePanel {
            panel_id: "panel".to_owned(),
            values: values.clone(),
        };
        assert_eq!(tag(&plain), 52, "the request keeps its v7 discriminant");
        let restored: PluginRequest =
            bincode::deserialize(&bincode::serialize(&plain).unwrap()).expect("decode");
        match restored {
            PluginRequest::UpdatePanel { panel_id, values } => {
                assert_eq!(panel_id, "panel");
                assert_eq!(values.get("length"), Some(&DialogValue::Text("2.5".to_owned())));
            }
            other => panic!("the v7 request decodes as itself, got {other:?}"),
        }
        // A v7-shaped byte stream — the map alone, as every plugin since v7
        // encodes it — decodes exactly as the plugin sent it.
        let legacy_bytes = {
            let mut bytes = 52u32.to_le_bytes().to_vec();
            bytes.extend_from_slice(&bincode::serialize(&"panel".to_string()).unwrap());
            bytes.extend_from_slice(&bincode::serialize(&values).unwrap());
            bytes
        };
        match bincode::deserialize::<PluginRequest>(&legacy_bytes) {
            Ok(PluginRequest::UpdatePanel { values: decoded, .. }) => {
                assert_eq!(decoded, values);
            }
            other => panic!("a v7 payload decodes, got {other:?}"),
        }
        // The v51 request with the fields decodes with them.
        let with_fields = PluginRequest::UpdatePanelValues {
            panel_id: "panel".to_owned(),
            values: crate::dialog::UpdatePanelValues {
                values: values.clone(),
                cell_errors: vec![crate::dialog::PanelCellError {
                    path: "/civil/description".to_owned(),
                    code: "Conflict".to_owned(),
                    message: "stale revision".to_owned(),
                }],
                kpis: vec![crate::dialog::PanelKpi {
                    label: "rev".to_owned(),
                    value: "41".to_owned(),
                }],
            },
        };
        let bytes = bincode::serialize(&with_fields).expect("serialize");
        match bincode::deserialize::<PluginRequest>(&bytes) {
            Ok(PluginRequest::UpdatePanelValues { values: payload, .. }) => {
                assert_eq!(payload.values, values);
                assert_eq!(payload.cell_errors.len(), 1);
                assert_eq!(payload.kpis.len(), 1);
            }
            other => panic!("the v51 request decodes as itself, got {other:?}"),
        }
        // A v51 payload without the fields decodes with both empty: the
        // sender may omit them.
        let without_fields = PluginRequest::UpdatePanelValues {
            panel_id: "panel".to_owned(),
            values: crate::dialog::UpdatePanelValues::from_values(values.clone()),
        };
        let bytes = bincode::serialize(&without_fields).expect("serialize");
        match bincode::deserialize::<PluginRequest>(&bytes) {
            Ok(PluginRequest::UpdatePanelValues { values: payload, .. }) => {
                assert!(payload.cell_errors.is_empty() && payload.kpis.is_empty());
                assert_eq!(payload.check(), Ok(()));
            }
            other => panic!("the v51 request decodes as itself, got {other:?}"),
        }
        // The old method's payload is byte-identical to before the request.
        assert_eq!(
            bincode::serialize(&plain).unwrap(),
            legacy_bytes,
            "the v7 request encodes byte-for-byte as it always has"
        );
        // The caps: a payload past the entry cap is refused by the decoder
        // itself, and an over-long text by `check` with a reason.
        let over_cap = crate::dialog::UpdatePanelValues {
            values: values.clone(),
            cell_errors: (0..=crate::dialog::MAX_PANEL_VALUE_ENTRIES)
                .map(|index| crate::dialog::PanelCellError {
                    path: format!("p{index}"),
                    code: "Code".to_owned(),
                    message: String::new(),
                })
                .collect(),
            kpis: Vec::new(),
        };
        let bytes = bincode::serialize(&PluginRequest::UpdatePanelValues {
            panel_id: "panel".to_owned(),
            values: over_cap,
        })
        .expect("the frame carries the payload");
        assert!(
            bincode::deserialize::<PluginRequest>(&bytes).is_err(),
            "a payload past the entry cap is refused before it allocates"
        );
        let long = "x".repeat(MAX_HOST_TABLE_TEXT_LEN + 1);
        assert!(crate::dialog::UpdatePanelValues {
            values: std::collections::HashMap::new(),
            cell_errors: vec![crate::dialog::PanelCellError {
                path: long,
                code: "Code".to_owned(),
                message: String::new(),
            }],
            kpis: Vec::new(),
        }
        .check()
        .is_err());
        let _ = &PluginResponse::PanelUpdated(true);
    }

    /// A payload nesting past the budget is REFUSED instead of overflowing the
    /// decoding thread's stack (which aborts the whole host/runner process).
    #[test]
    fn dialog_decode_rejects_nesting_past_budget() {
        let mut control = DialogControl::Text {
            id: "leaf".to_string(),
            label: String::new(),
            default: String::new(),
        };
        for _ in 0..MAX_DIALOG_NESTING + 8 {
            control = DialogControl::row(vec![control]);
        }
        dialog_decode_frame_begin();
        let bytes = bincode::serialize(&control).expect("serialize dialog control");
        match bincode::deserialize::<DialogControl>(&bytes) {
            Ok(_) => panic!("over-budget dialog decoded"),
            Err(error) => assert!(
                error.to_string().contains("depth budget"),
                "expected the depth-budget rejection, got: {error}"
            ),
        }
    }

    /// A flat frame with more dialog nodes than the node budget (a wide
    /// dialogs/panels batch) is refused before decoding allocates for it.
    #[test]
    fn dialog_decode_rejects_node_budget_overflow() {
        let flat = DialogValue::Fields(
            (0..MAX_DIALOG_NODES + 1)
                .map(|i| (format!("field{i}"), DialogValue::Bool(true)))
                .collect(),
        );
        dialog_decode_frame_begin();
        let bytes = bincode::serialize(&flat).expect("serialize dialog value");
        match bincode::deserialize::<DialogValue>(&bytes) {
            Ok(_) => panic!("over-budget dialog value decoded"),
            Err(error) => assert!(
                error.to_string().contains("node budget"),
                "expected the node-budget rejection, got: {error}"
            ),
        }
    }

    #[test]
    fn panel_style_bincode_and_json_roundtrip() {
        let form_panel = PanelDef::new("form_p", "Form Panel")
            .with_style(PanelStyle::Form)
            .with_control(DialogControl::Text {
                id: "name".to_string(),
                label: "Name:".to_string(),
                default: "A".to_string(),
            });
        let bytes = bincode::serialize(&form_panel).expect("serialize form panel");
        let restored: PanelDef = bincode::deserialize(&bytes).expect("deserialize form panel");
        assert_eq!(restored.style, PanelStyle::Form);

        // Legacy bincode payload without trailing PanelStyle (4 bytes u32 enum tag omitted)
        let palette_panel = PanelDef::new("old_p", "Old Panel");
        let full_bytes = bincode::serialize(&palette_panel).expect("serialize palette panel");
        let legacy_bytes = &full_bytes[..full_bytes.len() - 4];
        let legacy_restored: PanelDef =
            bincode::deserialize(legacy_bytes).expect("legacy panel decodes cleanly");
        assert_eq!(legacy_restored.style, PanelStyle::Palette);

        // JSON supports "form", "dialog" alias, "palette", and omitted field
        let parsed_dialog: PanelDef = serde_json::from_value(serde_json::json!({
            "id": "p",
            "title": "P",
            "controls": [],
            "style": "dialog"
        }))
        .expect("dialog alias");
        assert_eq!(parsed_dialog.style, PanelStyle::Form);

        let parsed_default: PanelDef = serde_json::from_value(serde_json::json!({
            "id": "p",
            "title": "P",
            "controls": []
        }))
        .expect("default style");
        assert_eq!(parsed_default.style, PanelStyle::Palette);
    }

    #[test]
    fn api_v37_controls_and_validate_on_submit_roundtrip() {
        let tag = |control: &DialogControl| -> u32 {
            let bytes = bincode::serialize(control).expect("serialize control");
            u32::from_le_bytes(bytes[..4].try_into().expect("variant tag"))
        };
        let slider = DialogControl::Slider {
            id: "sl".to_string(),
            label: "Opacity".to_string(),
            default: 50.0,
            min: 0.0,
            max: 100.0,
            step: Some(5.0),
        };
        let radio = DialogControl::RadioGroup {
            id: "rg".to_string(),
            label: "Material".to_string(),
            options: vec!["Steel".into(), "Timber".into()],
            default_index: 1,
            horizontal: true,
        };
        let listbox = DialogControl::ListBox {
            id: "lb".to_string(),
            label: "Layers".to_string(),
            options: vec!["0".into(), "WALLS".into(), "DIMS".into()],
            default_selected: vec![0, 2],
            multi_select: true,
            height: Some(140.0),
        };
        let password = DialogControl::Password {
            id: "pw".to_string(),
            label: "Password".to_string(),
            default: String::new(),
        };
        let img_btn = DialogControl::ImageButton {
            id: "ib".to_string(),
            label: Some("Pick".to_string()),
            svg: "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 10 10\"/>".to_string(),
            height: Some(32.0),
            action: Some("pick_pt".to_string()),
        };

        // After StyledButton (17, API v36).
        assert_eq!(tag(&slider), 18);
        assert_eq!(tag(&radio), 19);
        assert_eq!(tag(&listbox), 20);
        assert_eq!(tag(&password), 21);
        assert_eq!(tag(&img_btn), 22);

        let val_multi = DialogValue::MultiChoice {
            indices: vec![0, 2],
            texts: vec!["0".into(), "DIMS".into()],
        };
        let val_bytes = bincode::serialize(&val_multi).expect("serialize MultiChoice");
        assert_eq!(u32::from_le_bytes(val_bytes[..4].try_into().unwrap()), 11);
        let restored_val: DialogValue = bincode::deserialize(&val_bytes).expect("decode MultiChoice");
        assert_eq!(restored_val, val_multi);

        let dlg = DialogDef::new("V36")
            .validate_on_submit(true)
            .with_control(slider)
            .with_control(radio)
            .with_control(listbox)
            .with_control(password)
            .with_control(img_btn);
        let bytes = bincode::serialize(&dlg).expect("serialize dialog");
        let restored: DialogDef = bincode::deserialize(&bytes).expect("decode dialog");
        assert_eq!(restored, dlg);
        assert!(restored.validate_on_submit);

        // Legacy bincode payload without trailing validate_on_submit bool (1 byte omitted)
        let plain = DialogDef::new("Old");
        let full_bytes = bincode::serialize(&plain).expect("serialize plain dialog");
        let legacy_bytes = &full_bytes[..full_bytes.len() - 1];
        let legacy_restored: DialogDef =
            bincode::deserialize(legacy_bytes).expect("legacy dialog decodes cleanly");
        assert!(!legacy_restored.validate_on_submit);
    }
}
