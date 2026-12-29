//! Reference Manager palette — list of external references with operations.
//!
//! Task 8b build: the toolbar's mutating affordances are wired to the same
//! engine fns the CLI uses, operating on the multi-selection with per-item
//! report lines. Session state (unloaded set, stat cache) lives per-tab on
//! `DocumentTab`; this panel only caches display rows plus text inputs.

use crate::io::xref::collect_entries_with_prev;
use crate::io::xref_model::{
    normalize_lexical, Pathtype, RefKind, RefStatus, RefType, ReferenceEntry,
};
use crate::ui::kit;
use crate::ui::kit::menu::{self, Item};
use crate::ui::message::Message;
use crate::ui::messages::AttachFileMsg;
use crate::ui::messages::ImageMsg;
use crate::ui::messages::PdfMsg;
use crate::ui::style::common::muted_style;
use crate::ui::style::text as ui_text;
use crate::ui::style::{chrome, kit_metrics as km};
use document::entities::UnderlayType;
use document::Document;
use iced::widget::{button, column, container, mouse_area, row, scrollable, text};
use iced::Padding;
use iced::{Background, Element, Fill, Length, Theme};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// `true` on web builds, where the filesystem and native file pickers do not
/// exist. Mutating affordances stay compiled but render disabled; the
/// read-only list renders everywhere.
const IS_WASM: bool = cfg!(target_arch = "wasm32");

/// Fixed table height so the details pane below keeps stable space.
const TABLE_H: f32 = 480.0;
/// Minimum table area height under split dragging.
const TABLE_MIN_H: f32 = 120.0;
/// Minimum table content width so columns stay readable in narrow docks.
const TABLE_MIN_W: f32 = 480.0;
/// Inter-column gutter shared by header, rows, and grab zones so columns align.
const COL_GUTTER: f32 = km::CELL_PAD_X;
/// Tree-mode text size: a step above the table cells, like the
/// industry tree.
/// Indent per tree depth level.
const INDENT_W: f32 = km::INDENT;
/// Height of a reference row, the grid's row.
const ROW_H: f32 = km::ROW_H;

/// Dashed vertical tree guide (one per ancestor level), stretched to the row.
const TREE_GUIDE_SVG: &[u8] = b"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 16 100\" preserveAspectRatio=\"none\"><line x1=\"8\" y1=\"0\" x2=\"8\" y2=\"100\" stroke=\"#808080\" stroke-width=\"1.5\" stroke-dasharray=\"4,4\"/></svg>";

/// Shared parsed handle for [`TREE_GUIDE_SVG`] (parsed once, not per row).
fn tree_guide_handle() -> iced::widget::svg::Handle {
    static HANDLE: std::sync::OnceLock<iced::widget::svg::Handle> = std::sync::OnceLock::new();
    HANDLE
        .get_or_init(|| iced::widget::svg::Handle::from_memory(TREE_GUIDE_SVG))
        .clone()
}

/// Indent cells for `depth` ancestor levels: dashed guides explaining the
/// hierarchy, same total width as the old blank indent.
fn tree_indent(depth: u32) -> iced::widget::Row<'static, crate::ui::message::Message> {
    let mut row = iced::widget::Row::new().spacing(0);
    for _ in 0..depth {
        row = row.push(
            container(
                iced::widget::svg(tree_guide_handle())
                    .width(Length::Fixed(INDENT_W))
                    .height(Fill),
            )
            .align_y(iced::Center),
        );
    }
    row
}
const TREE_FONT_SZ: f32 = ui_text::UI;
/// A row's side padding: its text a cell padding in.
const ROW_PAD: Padding = Padding {
    top: 0.0,
    bottom: 0.0,
    left: km::CELL_PAD_X,
    right: km::CELL_PAD_X,
};
/// A band of its own under the table (the missing-files notice).
const BAND_PAD: Padding = Padding {
    top: km::TOOL_GAP,
    bottom: km::TOOL_GAP,
    left: km::GRID_INSET_L,
    right: km::GRID_INSET_R,
};
/// The preview image's width and the preview field's height.
const PREVIEW_W: f32 = 220.0;
const PREVIEW_H: f32 = 120.0;

/// A table or tree row: `row_selected` when selected, the body otherwise.
fn row_style(selected: bool) -> impl Fn(&Theme) -> container::Style {
    move |theme: &Theme| container::Style {
        background: selected.then(|| Background::Color(chrome::row_selected(theme))),
        text_color: Some(chrome::text(theme)),
        ..Default::default()
    }
}
/// Longest edge of a preview image, in pixels.
const PREVIEW_MAX: u32 = 256;

/// One visible row in [`XrefManagerPanel::display_rows`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisplayRow {
    /// Index into [`XrefManagerPanel::entries`].
    pub index: usize,
    /// Tree depth (0 in list mode and for roots).
    pub depth: u32,
    /// True for entries enumerated from a nested file (never rendered).
    pub is_nested: bool,
}

/// Display-row index reserved for the host-drawing pseudo-row (list first
/// row, tree root). It addresses no entry: row rendering special-cases it
/// and selection ignores it.
pub const HOST_ROW: usize = usize::MAX;

pub const RENAME_INPUT: &str = "xref-reference-name";

pub fn can_rename(kind: RefKind, nested: bool) -> bool {
    !IS_WASM && !nested && matches!(kind, RefKind::DwgXref | RefKind::Image)
}

/// The id of the reference list (or tree: one shows at a time), to scroll
/// it to the row an arrow key reaches.
pub fn list_id() -> iced::widget::Id {
    iced::widget::Id::new("xref-manager-list")
}

fn on_list_scroll(viewport: iced::widget::scrollable::Viewport) -> Message {
    Message::Xref(XrefMsg::ManagerListScrolled(
        crate::ui::list_keys::ListView::from_viewport(viewport),
    ))
}

/// Palette state for the Reference Manager.
///
/// Session state (unloaded set, stat cache) lives per-tab on `DocumentTab`
/// and is passed into [`refresh`](XrefManagerPanel::refresh); this panel
/// only caches display rows, expansion, selection, and text inputs.
#[derive(Debug, Clone)]
pub struct XrefManagerPanel {
    pub ifc_details: Option<super::ifc_xref_details::IfcDetailsState>,
    /// Derived at refresh; rendering must never scan the whole drawing.
    ifc_choices_needed: HashSet<u64>,
    pub ifc_review_generation: u64,
    /// Cached [`collect_entries_with_prev`] output for the active drawing.
    pub entries: Vec<ReferenceEntry>,
    pub rename: Option<(XrefRowId, String)>,
    name_click: Option<(XrefRowId, iced::advanced::mouse::Click)>,
    filter: String,
    matches: HashSet<u64>,
    host_expanded: bool,
    before_search: Option<(bool, HashSet<u64>)>,
    /// Display name of the host drawing (first list row / tree root).
    pub host_name: String,
    /// Absolute path of the host drawing, if saved (host row Saved Path).
    pub host_path: String,
    /// Multi-selected entry indices — consumed by batch path ops.
    pub selected: HashSet<usize>,
    /// Anchor entry driving the details pane (last row clicked).
    pub anchor: Option<usize>,
    /// List (`false`) vs tree (`true`) presentation.
    pub tree: bool,
    /// Parent keys expanded in tree mode. Empty by default = collapsed.
    pub expanded: HashSet<u64>,
    /// Parent key → child entry indices, rebuilt on every refresh.
    pub children: HashMap<u64, Vec<usize>>,
    /// Entry indices enumerated from nested files (not the host drawing).
    pub nested: HashSet<usize>,
    /// Document tab id that produced `entries` (stale check).
    pub source_tab_id: Option<u64>,
    /// `edit_revision` that produced `entries` — the palette auto-rescans
    /// when the tab's revision moves (reuses the undo-snapshot counter, so
    /// CLI and palette mutations both trip it).
    pub source_edit_revision: u64,
    /// Reference-table column widths: Reference, Status, Size, Type, Date,
    /// Saved Path. Draggable via the header dividers (clamped).
    pub col_widths: [f32; 6],
    /// List-mode sort: column index (as `col_widths`) and ascending. `None`
    /// keeps the drawing's order. A header click sets or flips it.
    pub sort: Option<(usize, bool)>,
    /// Reference-table area height. Draggable via the split divider above
    /// the Details/Preview pane (clamped).
    pub table_h: f32,
    /// Open dropdown menus (one at a time; dismissed together).
    pub attach_open: bool,
    pub refresh_open: bool,
    pub path_open: bool,
    /// Which submenu of the row menu is open.
    pub row_flyout: RowFlyout,
    /// A click in the reference list gives it the keys (Delete detaches,
    /// Esc gives them back) until the drawing or the command line is used,
    /// as the Layer manager's table does.
    pub keys_active: bool,
    /// Where the reference list (or tree) is scrolled, as it last reported
    /// it.
    pub list_view: Option<crate::ui::list_keys::ListView>,
    /// Decoded preview images keyed by `(entry key, resolved path)` — rebuilt
    /// on every refresh for the anchor entry only, so the per-frame `view`
    /// stays pure and file I/O never happens during rendering.
    pub previews: HashMap<(u64, String), iced::widget::image::Handle>,
    /// The anchor entry's preview to decode on a worker; the app takes it
    /// ([`Self::take_preview_request`]).
    preview_request: Option<PreviewRequest>,
    /// Previews being decoded, so a selection asks for each one once.
    preview_pending: std::collections::HashSet<(u64, String)>,
    /// Counts the refreshes: a decode started before the last one is dropped.
    preview_generation: u64,
    /// Details (`false`) vs Preview (`true`) lower pane.
    pub show_preview: bool,
}

/// Only undecided historical IFC references need a method action. Read the
/// saved policy rather than the selected row's asynchronous inspection state.
fn ifc_choices_needed(doc: &Document) -> HashSet<u64> {
    use crate::io::xref::ifc_slice::{self, reload_policy};
    ifc_slice::view_requests(doc)
        .into_iter()
        .filter_map(|(block, view)| {
            (view.is_ok_and(|v| !v.is_tracked())
                && matches!(reload_policy::choice(doc, block), Ok(None)))
            .then_some(block.value())
        })
        .collect()
}

/// Default reference-table column widths: Reference, Status, Size, Type,
/// Date, Saved Path.
pub const DEFAULT_COL_WIDTHS: [f32; 6] = [150.0, 104.0, 76.0, 76.0, 96.0, 200.0];
/// Narrowest any reference-table column drags to.
pub const COL_MIN_W: f32 = 48.0;
/// Widest any reference-table column drags to.
pub const COL_MAX_W: f32 = 420.0;

impl Default for XrefManagerPanel {
    fn default() -> Self {
        Self {
            ifc_details: None,
            ifc_choices_needed: HashSet::new(),
            ifc_review_generation: 0,
            entries: Vec::new(),
            rename: None,
            name_click: None,
            filter: String::new(),
            matches: HashSet::new(),
            host_expanded: true,
            before_search: None,
            host_name: String::new(),
            host_path: String::new(),
            selected: HashSet::new(),
            anchor: None,
            tree: false,
            expanded: HashSet::new(),
            children: HashMap::new(),
            nested: HashSet::new(),
            source_tab_id: None,
            source_edit_revision: 0,
            col_widths: DEFAULT_COL_WIDTHS,
            sort: None,
            table_h: TABLE_H,
            attach_open: false,
            refresh_open: false,
            path_open: false,
            row_flyout: RowFlyout::None,
            keys_active: false,
            list_view: None,
            previews: HashMap::new(),
            preview_request: None,
            preview_pending: std::collections::HashSet::new(),
            preview_generation: 0,
            show_preview: false,
        }
    }
}

/// Row-pick modifier mode for [`XrefManagerPanel::click_select`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectExtend {
    /// Plain click: exactly one row selected.
    Single,
    /// Ctrl/Cmd-click: toggle one row.
    Toggle,
    /// Shift-click: contiguous range from the anchor.
    Range,
}

/// Selection-gated palette operation the toolbar offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum XrefPaletteOp {
    Open,
    Detach,
    Unload,
    Reload,
    Bind,
    Overlay,
    Attach,
    Pathtype(Pathtype),
    /// Change an attached drawing's reference type (row menu; `Attach`
    /// alone attaches another file there).
    SetRefType(crate::io::xref_model::RefType),
    /// Bind as BINDTYPE does, Bind (false) or Insert (true), whatever
    /// BINDTYPE holds.
    BindAs(bool),
}

/// The submenu of a row's right-click menu that is open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RowFlyout {
    #[default]
    None,
    ChangePath,
    RefType,
    Bind,
}

/// Stable row identity carried by row messages instead of the positional
/// display index (#49): a rescan/reorder between view and dispatch must not
/// retarget the row. Same `(key, saved_path)` pair `refresh` uses to preserve
/// selection (key alone can collide across host/nested scopes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct XrefRowId {
    pub key: u64,
    pub saved_path: String,
}

impl XrefRowId {
    pub fn of(key: u64, saved_path: &str) -> Self {
        Self {
            key,
            saved_path: saved_path.to_string(),
        }
    }
}

impl XrefManagerPanel {
    pub fn reveal_ifc_details(&mut self) {
        self.show_preview = false;
        self.table_h = self.table_h.min(TABLE_MIN_H);
    }
    /// Why Detach cannot run now (web, nothing selected, only nested
    /// references selected), or `None` when it can.
    pub fn detach_gate(&self) -> Option<String> {
        if IS_WASM {
            return Some(
                crate::t!(
                    "Reference changes are not available on web — the reference list is read-only."
                )
                .into_owned(),
            );
        }
        if self.selected.is_empty() {
            return Some(crate::t!("Select a reference first.").into_owned());
        }
        if self.selected.iter().all(|i| self.nested.contains(i)) {
            return Some(
                crate::t!("Nested references are read-only — edit them in their host drawing.")
                    .into_owned(),
            );
        }
        None
    }

    /// Rebuild `entries` from `doc` via [`collect_entries_with_prev`] and
    /// recompute the parent → children linkage for tree mode. Selection/anchor
    /// survive by `(key, saved_path)` identity; dead indices are dropped.
    ///
    /// `unloaded`/`prev` are the active tab's session sets, so CLI and
    /// palette agree. Returns fresh `(key, mtime)` baselines for every
    /// `Loaded` entry — the caller writes them into the tab's stat cache,
    /// which makes `Stale` detectable from the second refresh on.
    pub fn refresh(
        &mut self,
        doc: &Document,
        base_dir: &Path,
        unloaded: &HashSet<crate::io::xref_model::UnloadKey>,
        prev: &HashMap<u64, crate::io::xref_model::RefBaseline>,
        host_name: &str,
        host_path: &str,
    ) -> Vec<(u64, SystemTime)> {
        let entries = collect_entries_with_prev(doc, base_dir, unloaded, prev);
        self.refresh_entries(doc, entries, host_name, host_path)
    }

    /// Build the tree after the session has supplied its final reference rows.
    /// The scanner already identifies each occurrence and its immediate owner.
    pub fn refresh_entries(
        &mut self,
        doc: &Document,
        entries: Vec<ReferenceEntry>,
        host_name: &str,
        host_path: &str,
    ) -> Vec<(u64, SystemTime)> {
        self.ifc_choices_needed = ifc_choices_needed(doc);
        self.host_name = host_name.to_string();
        self.host_path = host_path.to_string();
        let old = std::mem::take(&mut self.entries);
        let sel_ids: HashSet<(u64, String)> = self
            .selected
            .iter()
            .filter_map(|&i| old.get(i))
            .map(|e| (e.key, e.saved_path.clone()))
            .collect();
        let anchor_id: Option<(u64, String)> = self
            .anchor
            .and_then(|i| old.get(i))
            .map(|e| (e.key, e.saved_path.clone()));

        let live_keys: HashSet<u64> = entries.iter().map(|e| e.key).collect();
        let mut nested = HashSet::new();
        let mut children: HashMap<u64, Vec<usize>> = HashMap::new();
        for (index, entry) in entries.iter().enumerate() {
            if let Some(parent) = entry.parent_key {
                nested.insert(index);
                if live_keys.contains(&parent) {
                    children.entry(parent).or_default().push(index);
                }
            }
        }

        self.entries = entries;
        self.nested = nested;
        self.children = children;
        self.selected = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| sel_ids.contains(&(e.key, e.saved_path.clone())))
            .map(|(i, _)| i)
            .collect();
        self.anchor = anchor_id.and_then(|(k, p)| {
            self.entries
                .iter()
                .position(|e| e.key == k && e.saved_path == p)
        });
        // Previews decode on a worker, asked for here and on selection change
        // (view stays pure): the anchor entry only, and only under single
        // selection. A decode started before this refresh is dropped.
        self.previews.clear();
        self.preview_request = None;
        self.preview_pending.clear();
        self.preview_generation += 1;
        self.ensure_preview_for_anchor();
        self.expanded.retain(|k| live_keys.contains(k));
        self.entries
            .iter()
            .filter(|e| e.status == RefStatus::Loaded)
            .filter_map(|e| e.modified.map(|m| (e.key, m)))
            .collect()
    }

    /// Resolve a row id to its current display index (entries reorder on
    /// every rescan). `None` = row gone meanwhile; callers no-op (#49).
    /// Up or Down after a click in the list: selects the one reference
    /// above or below the anchor, in the order shown, and stops at the first
    /// and the last. The host drawing's row is passed over: a click does not
    /// select it either. Gives the display row reached and the count of
    /// display rows, to scroll to it.
    pub fn arrow(&mut self, direction: crate::ui::messages::ArrowKey) -> Option<(usize, usize)> {
        use crate::ui::messages::ArrowKey;
        if !matches!(direction, ArrowKey::Up | ArrowKey::Down) {
            return None;
        }
        let rows = self.display_rows();
        // Display rows that hold a reference, in the order shown: all but
        // the host row.
        let picks: Vec<usize> = (0..rows.len())
            .filter(|&r| rows[r].index != HOST_ROW)
            .collect();
        let at = self
            .anchor
            .and_then(|anchor| picks.iter().position(|&r| rows[r].index == anchor));
        let to = picks[crate::ui::list_keys::step(at, picks.len(), 1, direction)?];
        let index = rows[to].index;
        self.selected.clear();
        self.selected.insert(index);
        self.anchor = Some(index);
        self.ensure_preview_for_anchor();
        Some((to, rows.len()))
    }

    pub fn row_index(&self, id: &XrefRowId) -> Option<usize> {
        self.entries
            .iter()
            .position(|e| e.key == id.key && e.saved_path == id.saved_path)
    }

    /// Click handling for row picks with normal GUI list semantics:
    /// - plain click selects exactly one row (previous selection clears);
    /// - Ctrl/Cmd-click toggles one row;
    /// - Shift-click extends a contiguous range from the anchor (or the
    ///   clicked row when there is no anchor yet).
    /// Tree mode always single-selects per spec, whatever the modifiers.
    pub fn click_select(&mut self, id: &XrefRowId, extend: SelectExtend) {
        let Some(index) = self.row_index(id) else {
            return;
        };
        if index == HOST_ROW || index >= self.entries.len() {
            return;
        }
        self.rename = None;
        if self.tree {
            // Tree view selects a single file reference at a time.
            if self.selected.contains(&index) {
                return;
            }
            self.selected.clear();
            self.selected.insert(index);
            self.anchor = Some(index);
            self.ensure_preview_for_anchor();
            return;
        }
        match extend {
            SelectExtend::Single => {
                self.selected.clear();
                self.selected.insert(index);
                self.anchor = Some(index);
            }
            SelectExtend::Toggle => {
                if !self.selected.remove(&index) {
                    self.selected.insert(index);
                    self.anchor = Some(index);
                } else if self.anchor == Some(index) {
                    self.anchor = self.selected.iter().copied().max();
                }
            }
            SelectExtend::Range => {
                // The anchor stays fixed across extends: each Shift-click
                // re-ranges from the original anchor (plain click moves it).
                // Moving it every time collapsed the range and dropped rows.
                let rows = self.display_rows();
                let position = |i| rows.iter().position(|row| row.index == i);
                let Some(to) = position(index) else { return };
                let from = self.anchor.and_then(position).unwrap_or(to);
                self.anchor = Some(rows[from].index);
                self.selected.clear();
                self.selected.extend(
                    rows[from.min(to)..=from.max(to)].iter().map(|row| row.index),
                );
            }
        }
        self.ensure_preview_for_anchor();
    }

    /// Legacy toggle entry point: Ctrl-style toggle in list mode, single
    /// select in tree mode. Kept for tests and non-pointer callers.
    pub fn toggle_select(&mut self, index: usize) {
        let Some(id) = self
            .entries
            .get(index)
            .map(|e| XrefRowId::of(e.key, &e.saved_path))
        else {
            return;
        };
        self.click_select(&id, SelectExtend::Toggle);
    }

    /// Right-click selection: select the row alone when it is not already
    /// selected (standard right-click behavior — the menu then acts on the
    /// selection, which now includes this row). Keeps multi-selections when
    /// right-clicking inside them.
    pub fn right_click_select(&mut self, id: &XrefRowId) {
        let Some(index) = self.row_index(id) else {
            return;
        };
        if index == HOST_ROW || index >= self.entries.len() {
            return;
        }
        if !self.selected.contains(&index) {
            self.click_select(id, SelectExtend::Single);
        } else {
            self.ensure_preview_for_anchor();
        }
    }

    /// Flip list/tree presentation.
    pub fn toggle_tree(&mut self) {
        self.tree = !self.tree;
        self.update_filter();
    }

    fn ensure_preview_for_anchor(&mut self) {
        if self.selected.len() > 1 {
            return;
        }
        let Some(a) = self.anchor.and_then(|i| self.entries.get(i)) else {
            return;
        };
        let Some(found) = a.found_at.clone() else {
            return;
        };
        let key = (a.key, found.clone());
        if self.previews.contains_key(&key) || self.preview_pending.contains(&key) {
            return;
        }
        self.preview_pending.insert(key.clone());
        self.preview_request = Some(PreviewRequest {
            generation: self.preview_generation,
            key,
            entry: a.clone(),
        });
    }

    /// The preview to decode on a worker ([`read_preview`]), if a selection
    /// or a refresh asked for one.
    pub fn take_preview_request(&mut self) -> Option<PreviewRequest> {
        self.preview_request.take()
    }

    /// A decode ended: its preview goes into the cache, unless the panel
    /// was refreshed after the decode started. `None`: the file has no
    /// preview, and the placeholder shows.
    pub fn preview_read(
        &mut self,
        generation: u64,
        key: (u64, String),
        preview: Option<iced::widget::image::Handle>,
    ) {
        if generation != self.preview_generation {
            return;
        }
        self.preview_pending.remove(&key);
        if let Some(preview) = preview {
            self.previews.insert(key, preview);
        }
    }

    /// Decode the asked-for preview here, as the app's worker does.
    #[cfg(test)]
    fn read_preview_now(&mut self) {
        if let Some(request) = self.take_preview_request() {
            let preview = read_preview(&request.entry);
            self.preview_read(request.generation, request.key, preview);
        }
    }

    /// Total table content width: column widths plus inter-column gutters.
    /// Header, rows, and grab zones all share this geometry so columns align.
    pub fn table_content_width(&self) -> f32 {
        (self.col_widths.iter().sum::<f32>() + COL_GUTTER * 5.0).max(TABLE_MIN_W)
    }

    /// Apply a horizontal divider drag to column `i` (clamped). Called from
    /// the dock drag handler with the pointer delta.
    pub fn drag_col_by(&mut self, i: usize, dx: f32) {
        if let Some(w) = self.col_widths.get_mut(i) {
            *w = (*w + dx).clamp(COL_MIN_W, COL_MAX_W);
        }
    }

    /// Apply a vertical split-divider drag to the table area height
    /// (clamped). Called with the pointer delta.
    pub fn drag_table_by(&mut self, dy: f32) {
        self.table_h = (self.table_h + dy).clamp(TABLE_MIN_H, 1200.0);
    }

    /// Keep the user's expansion separate from folds made during a search.
    pub fn set_filter(&mut self, value: String) {
        self.filter = value;
        self.keys_active = false;
        self.rename = None;
        self.name_click = None;
        if self.filter.trim().is_empty() {
            if let Some((host, expanded)) = self.before_search.take() {
                self.host_expanded = host;
                self.expanded = expanded;
            }
        } else {
            if self.before_search.is_none() {
                self.before_search = Some((self.host_expanded, std::mem::take(&mut self.expanded)));
            }
            self.host_expanded = true;
            self.expanded = self.children.keys().copied().collect();
        }
        self.update_filter();
    }

    /// Recompute matches after a refresh, a mode change or a new query.
    /// Walk up from each hit once so a search in the tree retains its context.
    pub fn update_filter(&mut self) {
        self.matches.clear();
        if self.before_search.is_some() {
            let query = self.filter.trim().to_lowercase();
            let parents: HashMap<_, _> = self.entries.iter().map(|e| (e.key, e.parent_key)).collect();
            for entry in &self.entries {
                if !entry.name.to_lowercase().contains(&query) {
                    continue;
                }
                let mut key = Some(entry.key);
                while let Some(k) = key {
                    if !self.matches.insert(k) || !self.tree {
                        break;
                    }
                    key = parents.get(&k).copied().flatten();
                }
            }
        }
        self.keep_visible_selection();
    }

    fn keep_visible_selection(&mut self) {
        if self.selected.is_empty() && self.anchor.is_none() && self.rename.is_none() {
            return;
        }
        let visible: HashSet<_> = self.display_rows().into_iter().map(|r| r.index).collect();
        self.selected.retain(|i| visible.contains(i));
        if self.anchor.is_some_and(|i| !visible.contains(&i)) {
            self.anchor = self.selected.iter().copied().min();
            self.ensure_preview_for_anchor();
        }
        if let Some((id, _)) = &self.rename {
            if self.anchor.is_none() || self.row_index(id) != self.anchor {
                self.rename = None;
            }
        }
    }

    // The selectable Details input consumes presses. Observe releases
    // so dragging to copy part of the name continues to work.
    pub fn name_double_click(&mut self, id: &XrefRowId, point: iced::Point) -> bool {
        use iced::advanced::mouse::{click, Button, Click};
        let previous = self.name_click.take().filter(|(row, _)| row == id);
        let click = Click::new(point, Button::Left, previous.map(|(_, click)| click));
        if click.kind() == click::Kind::Double {
            return true;
        }
        self.name_click = Some((id.clone(), click));
        false
    }

    /// A handle and path may be identical in two open drawings.
    pub fn set_source_tab(&mut self, id: u64) {
        if self.source_tab_id.is_some_and(|old| old != id) {
            self.selected.clear();
            self.anchor = None;
            self.set_filter(String::new());
            self.host_expanded = true;
            self.expanded.clear();
        }
        self.source_tab_id = Some(id);
    }

    pub fn toggle_host(&mut self) {
        self.host_expanded = !self.host_expanded;
        self.keep_visible_selection();
    }

    /// Expand/collapse one tree parent (no-op for unknown keys).
    pub fn toggle_expand(&mut self, parent_key: u64) {
        if !self.expanded.remove(&parent_key) && self.children.contains_key(&parent_key) {
            self.expanded.insert(parent_key);
        }
        self.keep_visible_selection();
    }

    /// True when the selection includes at least one nested row. Nested rows
    /// stay read-only — every mutating button disables with a reason then.
    pub fn selection_has_nested(&self) -> bool {
        self.selected.iter().any(|i| self.nested.contains(i))
    }

    /// Selected entry indices that are directly actionable (nested rows
    /// excluded — they have no host definition to mutate).
    pub fn actionable_selection(&self) -> Vec<usize> {
        let mut out: Vec<usize> = self
            .selected
            .iter()
            .copied()
            .filter(|i| *i < self.entries.len() && !self.nested.contains(i))
            .collect();
        out.sort_unstable();
        out
    }

    /// Flat render order for the current mode. Each occurrence in the tree
    /// belongs to one branch, even when two parents use the same file.
    pub fn display_rows(&self) -> Vec<DisplayRow> {
        if self.before_search.is_some() && self.matches.is_empty() {
            return Vec::new();
        }
        let mut rows = self.unfiltered_rows();
        if self.before_search.is_some() {
            rows.retain(|row| {
                row.index == HOST_ROW || self.matches.contains(&self.entries[row.index].key)
            });
        }
        rows
    }

    fn unfiltered_rows(&self) -> Vec<DisplayRow> {
        // The host drawing leads in both modes (list first row, tree root).
        let host = DisplayRow {
            index: HOST_ROW,
            depth: 0,
            is_nested: false,
        };
        if self.tree && !self.host_expanded {
            return vec![host];
        }
        if !self.tree {
            let mut order: Vec<usize> = (0..self.entries.len()).collect();
            if let Some((col, asc)) = self.sort {
                let e = &self.entries;
                // Stable, so equal keys keep the drawing's order.
                order.sort_by(|&a, &b| {
                    let (a, b) = (&e[a], &e[b]);
                    let o = match col {
                        1 => status_text(a.status).cmp(&status_text(b.status)),
                        2 => a.size_bytes.cmp(&b.size_bytes),
                        3 => type_text(a).cmp(&type_text(b)),
                        4 => a.modified.cmp(&b.modified),
                        5 => a.saved_path.to_lowercase().cmp(&b.saved_path.to_lowercase()),
                        _ => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                    };
                    if asc { o } else { o.reverse() }
                });
            }
            let mut rows = vec![host];
            rows.extend(order.into_iter().map(|index| DisplayRow {
                index,
                depth: 0,
                is_nested: self.nested.contains(&index),
            }));
            return rows;
        }

        let mut rows = vec![host];
        let mut direct_paths = HashSet::new();
        let mut pending = Vec::new();
        for (index, entry) in self.entries.iter().enumerate() {
            if self.nested.contains(&index) {
                // A missing owner leaves the row visible but still read-only.
                if entry
                    .parent_key
                    .is_none_or(|p| self.children.contains_key(&p))
                {
                    continue;
                }
            } else if !claim_path(&mut direct_paths, &entry.saved_path, &entry.name) {
                continue;
            }
            pending.push((index, 1));
        }
        pending.reverse();

        // Visit each row once. A repeated path under a different parent has
        // its own index and its own session unload action.
        let mut visited = vec![false; self.entries.len()];
        while let Some((index, depth)) = pending.pop() {
            let Some(entry) = self.entries.get(index) else {
                continue;
            };
            if std::mem::replace(&mut visited[index], true) {
                continue;
            }
            rows.push(DisplayRow {
                index,
                depth,
                is_nested: self.nested.contains(&index),
            });
            if self.expanded.contains(&entry.key) {
                if let Some(children) = self.children.get(&entry.key) {
                    pending.extend(children.iter().rev().map(|&child| (child, depth + 1)));
                }
            }
        }
        rows
    }

    /// Render the palette as a docked side panel (EXTERNALREFERENCES).
    ///
    /// `missing` is the active tab's open-time NotFound count — a neutral
    /// notice renders while non-zero. Mirrors the block palette's dock
    /// chrome (title, pin, close) and sizing conventions.
    pub fn view<'a>(
        &'a self,
        width: f32,
        chrome: crate::ui::dock::Chrome,
        missing: usize,
        doc: &'a Document,
    ) -> Element<'a, Message> {
        use crate::ui::dock::PanelId;
        let title_bar = crate::ui::dock::title_bar(
            PanelId::ExternalReferences,
            format!(
                "{} ({})",
                crate::t!("External References").as_ref(),
                self.entries.len()
            ),
            chrome,
        );
        // Table content width: column widths plus gutters, stretched to the
        // dock when wider so rows fill the panel; narrower docks sidescroll.
        let choices_needed = &self.ifc_choices_needed;
        let mut col_widths = self.col_widths;
        if !choices_needed.is_empty() {
            col_widths[1] = col_widths[1].max(180.);
        }
        let table_w = (width - km::GRID_INSET_L - km::GRID_INSET_R - 2.0 * km::CELL_PAD_X)
            .max((col_widths.iter().sum::<f32>() + COL_GUTTER * 5.).max(TABLE_MIN_W));
        // ── Toolbar: split-button groups per spec ───────────────────────
        // Attach ▾ (default any drawing), Refresh ▾ (default Refresh), Change
        // Path ▾. The main button runs the default; the triangle opens a menu
        // with one row per kind of file. Coordination models have no attach
        // command and are omitted, not dead.
        let attach = if IS_WASM {
            toolbar_btn(
                crate::t!("Attach").into_owned(),
                Some(Message::AttachFile(AttachFileMsg::XAttachPick)),
            )
        } else {
            split_button(
                crate::t!("Attach").into_owned(),
                Some(Message::AttachFile(AttachFileMsg::XAttachPick)),
                self.attach_open,
                Message::Xref(XrefMsg::ManagerAttachMenu),
                vec![
                    menu_item(
                        crate::t!("Attach DWG").into_owned(),
                        Some(Message::AttachFile(AttachFileMsg::XAttachPickType("dwg"))),
                        None,
                    ),
                    menu_item(
                        crate::t!("Attach DXF").into_owned(),
                        Some(Message::AttachFile(AttachFileMsg::XAttachPickType("dxf"))),
                        None,
                    ),
                    menu_item(
                        crate::t!("Attach Image").into_owned(),
                        Some(Message::Image(ImageMsg::Pick)),
                        None,
                    ),
                    menu_item(
                        crate::t!("Embed Image (in drawing)").into_owned(),
                        Some(Message::Image(ImageMsg::EmbedPick)),
                        None,
                    ),
                    menu_item(
                        crate::t!("Attach DWF").into_owned(),
                        Some(Message::AttachFile(AttachFileMsg::UnderlayAttachPick(UnderlayType::Dwf))),
                        None,
                    ),
                    menu_item(
                        crate::t!("Attach DGN").into_owned(),
                        Some(Message::AttachFile(AttachFileMsg::UnderlayAttachPick(UnderlayType::Dgn))),
                        None,
                    ),
                    menu_item(
                        crate::t!("Attach PDF").into_owned(),
                        Some(Message::Pdf(PdfMsg::AttachPick)),
                        None,
                    ),
                    menu_item(
                        crate::t!("Attach Point Cloud").into_owned(),
                        Some(Message::AttachFile(AttachFileMsg::PointCloudAttachPick)),
                        None,
                    ),
                ],
            )
        };
        let refresh = if IS_WASM {
            toolbar_btn(
                crate::t!("Refresh").into_owned(),
                Some(Message::Xref(XrefMsg::ManagerReloadAll)),
            )
        } else {
            split_button(
                crate::t!("Refresh").into_owned(),
                Some(Message::Xref(XrefMsg::ManagerRefresh)),
                self.refresh_open,
                Message::Xref(XrefMsg::ManagerRefreshMenu),
                vec![menu_item(
                    crate::t!("Reload All References").into_owned(),
                    Some(Message::Xref(XrefMsg::ManagerReloadAll)),
                    None,
                )],
            )
        };
        // List / Tree view buttons with active-state coloring: the current
        // mode renders in the primary accent (blue), the other is clickable.
        let mode_btn = |label: String, active: bool| -> Element<'static, Message> {
            // The mode shown sends nothing (it stays on), but stays enabled
            // so it reads as the active one, not a disabled one.
            let msg = if active {
                Message::Noop
            } else {
                Message::Xref(XrefMsg::ManagerToggleTree)
            };
            kit::text_button(label, Some(msg), active)
        };
        let list_btn = mode_btn(crate::t!("List").into_owned(), !self.tree);
        let tree_btn = mode_btn(crate::t!("Tree").into_owned(), self.tree);
        // Reference operations (Unload/Reload/Bind/Overlay/Attach) live in
        // the per-row right-click menu. Detach, the way to remove a
        // reference, is in the toolbar too (and on Delete after a click in
        // the list), so it is not only found by right-clicking.
        // Change Path group: greyed until a reference whose path can change
        // (a direct, non-nested row) is selected. Each option carries its own
        // gate so non-executable choices render greyed with the reason.
        let has_direct = self
            .entries
            .iter()
            .enumerate()
            .any(|(i, _)| self.selected.contains(&i) && !self.nested.contains(&i));
        let single_direct_anchor = self.anchor.is_some_and(|a| {
            self.selected.len() == 1 && self.entries.get(a).is_some() && !self.nested.contains(&a)
        });
        let host_saved = !self.host_path.is_empty();
        let web_readonly: Option<String> = IS_WASM.then(|| {
            crate::t!(
                "Reference changes are not available on web — the reference list is read-only."
            )
            .into_owned()
        });
        let path_group_gate: Option<String> = web_readonly.clone().or_else(|| {
            if has_direct {
                None
            } else if self.selected.is_empty() {
                Some(crate::t!("Select a reference first.").into_owned())
            } else {
                Some(
                    crate::t!("Nested references are read-only — edit them in their host drawing.")
                        .into_owned(),
                )
            }
        });
        let change_path = match path_group_gate {
            Some(reason) => toolbar_tip(crate::t!("Change Path").into_owned(), reason),
            None => {
                let relative_gate = if host_saved {
                    None
                } else {
                    Some(
                        crate::t!("XREF  Save the drawing first to resolve relative XREF paths.")
                            .into_owned(),
                    )
                };
                let new_path_gate = if single_direct_anchor {
                    None
                } else {
                    Some(crate::t!("Select a single reference first.").into_owned())
                };
                split_button(
                    crate::t!("Change Path").into_owned(),
                    Some(Message::Xref(XrefMsg::ManagerPathMenu)),
                    self.path_open,
                    Message::Xref(XrefMsg::ManagerPathMenu),
                    vec![
                        menu_item(
                            crate::t!("Make Absolute").into_owned(),
                            Some(Message::Xref(XrefMsg::ManagerOp(XrefPaletteOp::Pathtype(
                                Pathtype::Full,
                            )))),
                            None,
                        ),
                        menu_item(
                            crate::t!("Make Relative").into_owned(),
                            Some(Message::Xref(XrefMsg::ManagerOp(XrefPaletteOp::Pathtype(
                                Pathtype::Relative,
                            )))),
                            relative_gate,
                        ),
                        menu_item(
                            crate::t!("Remove Path").into_owned(),
                            Some(Message::Xref(XrefMsg::ManagerOp(XrefPaletteOp::Pathtype(
                                Pathtype::None,
                            )))),
                            None,
                        ),
                        menu_item(
                            crate::t!("Select New Path").into_owned(),
                            Some(Message::Xref(XrefMsg::PathPick)),
                            new_path_gate,
                        ),
                        menu_item(
                            crate::t!("Find and Replace").into_owned(),
                            Some(Message::Xref(XrefMsg::FindReplacePrompt)),
                            None,
                        ),
                    ],
                )
            }
        };
        // Help opens a modal window explaining the manager (and its web
        // shortcomings): the old disabled tip could never be clicked, and
        // an anchored dropdown squeezes the text into the toolbar's width.
        let detach = match self.detach_gate() {
            Some(reason) => toolbar_tip(crate::t!("Detach").into_owned(), reason),
            None => kit::tooltip(
                kit::text_button(
                    crate::t!("Detach").into_owned(),
                    Some(Message::Xref(XrefMsg::ManagerOp(XrefPaletteOp::Detach))),
                    false,
                ),
                crate::tr!("insert", "xref-detach-tip"),
                kit::TipPosition::Bottom,
            ),
        };
        let help = toolbar_btn(
            crate::t!("Help").into_owned(),
            Some(Message::Xref(XrefMsg::HelpOpen)),
        );
        let toolbar = kit::toolbar(vec![attach, refresh, change_path, detach, help]);

        // ── File References pane title ──────────────────────────────────
        // List / Tree live on this row, right-aligned.
        let table_title: Element<'_, Message> = kit::band(
            row![
                text(crate::t!("File References"))
                    .size(ui_text::UI)
                    .line_height(crate::ui::style::text::line())
                    .font(kit::SEMIBOLD)
                    .width(Fill),
                list_btn,
                tree_btn,
            ]
            .spacing(km::TOOL_GAP)
            .align_y(iced::Center),
        );
        // Each divider between header cells grabs for a width drag
        // (`XrefColGrab(i)` resizes column `i`); mirrors the Layers
        // Name-column divider.
        let mut header_row = row![].spacing(0).align_y(iced::Center);
        let headers = [
            crate::t!("Reference").into_owned(),
            crate::t!("Status").into_owned(),
            crate::t!("Size").into_owned(),
            crate::t!("Type").into_owned(),
            crate::t!("Date").into_owned(),
            crate::t!("Saved Path").into_owned(),
        ];
        for (i, label) in headers.into_iter().enumerate() {
            // A header click sorts the list by that column, a second one
            // flips the order (as the Layer manager's headers).
            let mut cell = row![kit::one_line(text(label))
                .size(ui_text::UI)
                .line_height(crate::ui::style::text::line())
                .font(kit::SEMIBOLD)]
            .spacing(km::TOOL_GAP)
            .align_y(iced::Center);
            if let Some((_, asc)) = self.sort.filter(|(c, _)| *c == i && !self.tree) {
                cell = cell.push(crate::ui::icons::themed_arrow_toggle(asc, km::CARET));
            }
            header_row = header_row.push(
                button(container(cell).clip(true))
                    .on_press(Message::Xref(XrefMsg::Sort(i)))
                    // Tab passes over the column titles.
                    .focusable(false)
                    .style(|theme: &Theme, status| button::Style {
                        background: matches!(status, button::Status::Hovered | button::Status::Pressed)
                            .then(|| Background::Color(chrome::hover(theme))),
                        text_color: chrome::text(theme),
                        ..Default::default()
                    })
                    .padding(0)
                    .height(Length::Fixed(ROW_H))
                    .width(Length::Fixed(col_widths[i])),
            );
            if i + 1 < self.col_widths.len() {
                let grab = mouse_area(
                    container(
                        container(iced::widget::Space::new().width(km::line()).height(Fill)).style(
                            |theme: &Theme| container::Style {
                                background: Some(Background::Color(chrome::surface(theme))),
                                ..Default::default()
                            },
                        ),
                    )
                    .center_x(Length::Fixed(COL_GUTTER))
                    .height(Length::Fixed(ROW_H)),
                )
                .on_press(Message::Xref(XrefMsg::ColGrab(i)))
                .interaction(iced::mouse::Interaction::ResizingHorizontally);
                header_row = header_row.push(grab);
            }
        }
        let col_header: Element<'_, Message> = mouse_area(
            container(header_row.width(Length::Fixed(table_w)))
                .style(|theme: &Theme| container::Style {
                    background: Some(Background::Color(chrome::surface_raised(theme))),
                    ..Default::default()
                })
                .height(Length::Fixed(ROW_H))
                .padding(ROW_PAD)
                .width(Fill),
        )
        .on_move(|v0| Message::Xref(XrefMsg::ColMove(v0)))
        .on_release(Message::Xref(XrefMsg::ColRelease))
        .into();

        // ── Reference table: header + rows scroll together. A horizontal
        // outer scrollable carries a fixed-width column; the inner vertical
        // scrollable pages rows. (A single Both-direction scrollable renders
        // blank content in this iced rev — verified by screenshot — so the
        // axes stay split across nested scrollables.)
        let table_rows: Element<'_, Message> = if self.entries.is_empty() {
            container(kit::empty_state(crate::t!(
                "XREF  No external references in this drawing."
            )))
            .width(Fill)
            .height(Length::Fixed(self.table_h))
            .into()
        } else if self.before_search.is_some() && self.matches.is_empty() {
            container(kit::empty_state(crate::t!("No matches")))
                .width(Fill)
                .height(Length::Fixed(self.table_h))
                .into()
        } else if self.tree {
            // Tree view replaces the table: icon + name rows in nesting
            // order, no columns. Single-select still applies.
            let mut tree_col = column![].spacing(0);
            for display in self.display_rows() {
                if display.index == HOST_ROW {
                    tree_col = tree_col.push(tree_host_row(display, &self.host_name, self.host_expanded));
                    continue;
                }
                let Some(entry) = self.entries.get(display.index) else {
                    continue;
                };
                let is_sel = self.selected.contains(&display.index);
                let kids = self.children.get(&entry.key);
                let has_children = kids.is_some_and(|children| {
                    children.iter().any(|&i| {
                        self.before_search.is_none() || self.matches.contains(&self.entries[i].key)
                    })
                });
                let is_expanded = has_children && self.expanded.contains(&entry.key);
                tree_col = tree_col.push(tree_row(
                    display,
                    entry,
                    is_sel,
                    has_children,
                    is_expanded,
                    self.row_flyout,
                    !display.is_nested && choices_needed.contains(&entry.key),
                ));
            }
            scrollable(tree_col)
                .id(list_id())
                .on_scroll(on_list_scroll)
                .style(kit::scroll_style)
                .height(Length::Fixed(self.table_h))
                .into()
        } else {
            // Only list view needs the table widgets.
            let mut rows_col = column![].spacing(0);
            for display in self.display_rows() {
                if display.index == HOST_ROW {
                    rows_col = rows_col.push(host_row(
                        display,
                        &self.host_name,
                        &self.host_path,
                        table_w,
                        &col_widths,
                    ));
                    continue;
                }
                let Some(entry) = self.entries.get(display.index) else {
                    continue;
                };
                let is_sel = self.selected.contains(&display.index);
                rows_col = rows_col.push(xref_row(
                    display,
                    entry,
                    is_sel,
                    table_w,
                    &col_widths,
                    self.row_flyout,
                    !display.is_nested && choices_needed.contains(&entry.key),
                ));
            }
            scrollable(
                column![
                    col_header,
                    scrollable(rows_col)
                        .id(list_id())
                        .on_scroll(on_list_scroll)
                        .style(kit::scroll_style)
                        .height(Length::Fixed(self.table_h)),
                ]
                .width(Length::Fixed(table_w)),
            )
            .direction(iced::widget::scrollable::Direction::Horizontal(
                iced::widget::scrollable::Scrollbar::new()
                    .width(km::SCROLL_THUMB_W)
                    .scroller_width(km::SCROLL_THUMB_W),
            ))
            .style(kit::scroll_style)
            .height(Length::Fixed(self.table_h))
            .into()
        };
        // Thin external padding + darkest surface around the table, like the
        // properties panel content.
        let table_rows: Element<'_, Message> = container(table_rows)
            .padding(Padding {
                top: km::TOOL_GAP,
                bottom: 0.0,
                left: km::GRID_INSET_L,
                right: km::GRID_INSET_R,
            })
            .width(Fill)
            .into();

        // ── Missing-on-open notice + details pane ─────────────────────────
        let notice: Option<Element<'_, Message>> = if missing > 0 {
            Some(
                container(text(crate::tf!(
                    "{} reference(s) not found — open the reference manager with EXTERNALREFERENCES.",
                    missing
                )))
                .padding(BAND_PAD)
                .width(Fill)
                .into(),
            )
        } else {
            None
        };
        // ── Details / Preview lower pane ────────────────────────────────
        // Toggle buttons mirror the spec's Details/Preview switch. Preview is
        // a placeholder in v1 (no thumbnail pipeline): a grey field, or
        // "Preview not available" — never a broken image control.
        // The tab shown sends nothing: pressing it again keeps it.
        let flip = |shown: bool| {
            if shown {
                Message::Noop
            } else {
                Message::Xref(XrefMsg::ManagerTogglePreview)
            }
        };
        let pane_tabs = kit::tabs(
            vec![
                (crate::t!("Details").into_owned(), flip(!self.show_preview)),
                (crate::t!("Preview").into_owned(), flip(self.show_preview)),
            ],
            usize::from(self.show_preview),
        );
        let lower: Element<'_, Message> = if self.show_preview {
            // Single selection → the decoded image, or "Preview not
            // available" (DXF/PDF/unresolvable). Anything else → the spec's
            // solid grey field.
            let single = self.anchor.and_then(|i| {
                (self.selected.len() <= 1)
                    .then(|| self.entries.get(i))
                    .flatten()
            });
            let preview_body: Element<'_, Message> = match single {
                Some(e) => {
                    let cached = e
                        .found_at
                        .as_deref()
                        .and_then(|found| self.previews.get(&(e.key, found.to_string())));
                    match cached {
                        Some(handle) => container(
                            iced::widget::image(handle.clone()).width(Length::Fixed(PREVIEW_W)),
                        )
                        .center_x(Fill)
                        .center_y(Fill)
                        .width(Fill)
                        .height(Length::Fixed(PREVIEW_H))
                        .into(),
                        None => container(
                            column![
                                text(e.name.as_str()).size(crate::ui::style::text::UI),
                                text(crate::t!("Preview not available"))
                                    .size(crate::ui::style::text::UI)
                                    .style(muted_style),
                            ]
                            .spacing(km::TOOL_GAP)
                            .align_x(iced::Center),
                        )
                        .center_x(Fill)
                        .center_y(Fill)
                        .width(Fill)
                        .height(Length::Fixed(PREVIEW_H))
                        .into(),
                    }
                }
                None => container(
                    text("—")
                        .size(crate::ui::style::text::UI)
                        .style(muted_style),
                )
                .center_x(Fill)
                .center_y(Fill)
                .width(Fill)
                .height(Length::Fixed(PREVIEW_H))
                .style(|theme: &Theme| container::Style {
                    background: Some(Background::Color(chrome::surface_raised(theme))),
                    ..Default::default()
                })
                .into(),
            };
            column![pane_tabs, kit::band(preview_body)].into()
        } else {
            let entry = self.anchor.and_then(|i| self.entries.get(i));
            let extra = self.ifc_details.as_ref().filter(|state| {
                entry
                    .is_some_and(|e| e.key == state.row.key && e.saved_path == state.row.saved_path)
                    && super::ifc_xref_details::has_content(state)
            });
            // Preserve the usual file-property order. IFC-specific drawing
            // controls follow in the same scrolling Details pane; pending
            // method actions remain visible in the footer and reference row.
            let mut details = column![kit::band(details_pane(entry, self.rename.as_ref(), doc))];
            if let Some(state) = extra {
                details = details.push(kit::band(super::ifc_xref_details::content(state)));
            }
            let mut pane = column![pane_tabs, container(kit::scroll_area(details)).height(Fill)];
            if let Some(state) = extra {
                pane = pane.push(super::ifc_xref_details::footer(state));
            }
            pane.height(Fill).into()
        };

        // Horizontal split divider between the table and the lower pane:
        // grabs vertically to give the table more (or less) height.
        let split = mouse_area(
            iced::widget::canvas(crate::ui::dock::SplitterGrip { active: false })
                .width(Fill)
                .height(Length::Fixed(km::SPLITTER_H)),
        )
        .on_press(Message::Xref(XrefMsg::SplitGrab))
        .interaction(iced::mouse::Interaction::ResizingVertically);
        // The toolbar band keeps a tool gap above it; the rest of the top
        // inset puts it as far from the title bar as from the left.
        let top_inset =
            iced::widget::Space::new().height(Length::Fixed(km::TOP_INSET - km::TOOL_GAP));
        let mut content = column![
            title_bar,
            top_inset,
            toolbar,
            table_title,
            kit::band(kit::search_field(
                &crate::tr!("xref-palette", "filter"),
                &self.filter,
                |value| Message::Xref(XrefMsg::FilterChanged(value))
            )),
            table_rows,
            split
        ];
        if let Some(notice) = notice {
            content = content.push(notice);
        }
        content = content.push(lower);
        // Panel-wide move/release tracking for the split drag (mirrors the
        // header divider tracking for columns).
        let content: Element<'_, Message> = mouse_area(content.spacing(0))
            .on_move(|v0| Message::Xref(XrefMsg::SplitMove(v0)))
            .on_release(Message::Xref(XrefMsg::SplitRelease))
            .into();
        // Fixed to the dock width like the block palette: the panel never
        // sizes itself from its (wider) table content, so the dock width
        // setting — and resize — actually takes effect.
        container(content)
            .style(|theme: &Theme| container::Style {
                background: Some(Background::Color(chrome::surface(theme))),
                ..Default::default()
            })
            .width(Length::Fixed(width))
            .height(Fill)
            .into()
    }
}

/// Preserve the existing suppression of duplicate host definitions. Separate
/// occurrences in nested drawings are identified by their owner instead.
fn claim_path(seen: &mut HashSet<(String, String)>, saved_path: &str, name: &str) -> bool {
    if saved_path.is_empty() {
        return true;
    }
    seen.insert((normalize_lexical(saved_path), name.to_string()))
}

// ── Text helpers ──────────────────────────────────────────────────────────

pub fn status_text(status: RefStatus) -> std::borrow::Cow<'static, str> {
    match status {
        RefStatus::Loaded => crate::t!("Loaded"),
        RefStatus::Unloaded => crate::t!("Unloaded"),
        RefStatus::NotFound => crate::t!("Not found"),
        // Unreadable file: the industry palette term is Unresolved.
        RefStatus::Failed => crate::t!("Unresolved"),
        RefStatus::Stale => crate::t!("Stale"),
        RefStatus::Circular => crate::t!("Circular reference"),
        RefStatus::Orphaned => crate::t!("Orphaned"),
        RefStatus::Unreferenced => crate::t!("Unreferenced"),
    }
}

/// Status icon for the list view: one distinct glyph + theme color per
/// lifecycle state, drawn from the shared monochrome chrome set so the
/// artwork stays font-independent on the web build.
fn status_icon(status: RefStatus) -> Element<'static, Message> {
    use crate::ui::icons;
    let (bytes, tone) = status_icon_key(status);
    match tone {
        StatusTone::Success => icons::themed_success(bytes, 12.0),
        StatusTone::Secondary => icons::themed_secondary(bytes, 12.0),
        StatusTone::Warning => icons::themed_warning(bytes, 12.0),
        StatusTone::Danger => icons::themed_danger(bytes, 12.0),
    }
}

/// Icon tone: which theme color a status glyph renders in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum StatusTone {
    Success,
    Secondary,
    Warning,
    Danger,
}

/// Pure status → (glyph bytes, tone) mapping behind [`status_icon`].
/// Every lifecycle state resolves to a distinct pair.
fn status_icon_key(status: RefStatus) -> (&'static [u8], StatusTone) {
    use crate::ui::icons;
    use StatusTone as T;
    match status {
        RefStatus::Loaded => (icons::CHECK, T::Success),
        RefStatus::Unloaded => (icons::MINUS, T::Secondary),
        RefStatus::Stale => (icons::DIRTY_DOT, T::Warning),
        RefStatus::NotFound => (icons::CLOSE, T::Danger),
        RefStatus::Failed => (icons::DOT, T::Danger),
        RefStatus::Circular => (icons::DOT, T::Warning),
        RefStatus::Orphaned => (icons::DOT, T::Warning),
        RefStatus::Unreferenced => (icons::DOC, T::Secondary),
    }
}

fn type_text(entry: &ReferenceEntry) -> std::borrow::Cow<'static, str> {
    match entry.kind {
        RefKind::DwgXref => match entry.ref_type {
            RefType::Attach => crate::t!("Attach"),
            RefType::Overlay => crate::t!("Overlay"),
        },
        // Raster images display their file format (spec: type column shows
        // the image format); unknown extensions fall back to Image.
        RefKind::Image => image_format(&entry.saved_path),
        RefKind::Underlay => {
            let ext = std::path::Path::new(&entry.saved_path.replace('\\', "/"))
                .extension()
                .map(|e| e.to_string_lossy().to_ascii_uppercase())
                .unwrap_or_default();
            match ext.as_str() {
                "DWF" | "DWFX" => crate::t!("DWF"),
                "DGN" => crate::t!("DGN"),
                _ => crate::t!("PDF"),
            }
        }
        // The file's own kind: RCP (project), RCS (scan), LAS or LAZ.
        RefKind::PointCloud => {
            let ext = std::path::Path::new(&entry.saved_path.replace('\\', "/"))
                .extension()
                .map(|e| e.to_string_lossy().to_ascii_uppercase())
                .unwrap_or_default();
            match ext.as_str() {
                "RCS" | "LAS" | "LAZ" => ext.into(),
                _ => "RCP".into(),
            }
        }
    }
}

/// Uppercase file extension of an image path (`plan.BMP` → `BMP`).
/// Extensionless or overlong suffixes fall back to `Image`.
fn image_format(saved_path: &str) -> std::borrow::Cow<'static, str> {
    let file = saved_path.rsplit(['/', '\\']).next().unwrap_or("");
    let ext = file
        .rsplit('.')
        .next()
        .filter(|_| file.contains('.'))
        .unwrap_or("");
    if ext.is_empty() || ext.len() > 5 {
        crate::t!("Image")
    } else {
        std::borrow::Cow::Owned(ext.to_ascii_uppercase())
    }
}

fn format_size(size_bytes: Option<u64>) -> String {
    match size_bytes {
        None => "—".to_string(),
        Some(b) if b < 1024 => format!("{b} B"),
        Some(b) if b < 1024 * 1024 => format!("{:.1} KB", b as f64 / 1024.0),
        Some(b) if b < 1024 * 1024 * 1024 => format!("{:.1} MB", b as f64 / 1_048_576.0),
        Some(b) => format!("{:.1} GB", b as f64 / 1_073_741_824.0),
    }
}

/// Calendar date (`YYYY-MM-DD`) for a file modification time. Hand-rolled
/// civil-from-days so no date crate joins the dependency tree.
fn format_date(modified: Option<SystemTime>) -> String {
    let Some(t) = modified else {
        return "—".to_string();
    };
    let secs = t
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let z = secs.div_euclid(86_400) + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy as i64 - (153 * mp + 2) as i64 / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as i64;
    format!("{:04}-{:02}-{:02}", if m <= 2 { y + 1 } else { y }, m, d)
}

// ── Widget helpers (layers.rs conventions) ────────────────────────────────

fn toolbar_btn(label: String, msg: Option<Message>) -> Element<'static, Message> {
    kit::text_button(label, msg, false)
}

/// Disabled toolbar affordance with an explanatory tooltip (gated
/// operations, nested-selection blocks, or web-gated mutations).
fn toolbar_tip(label: String, tip: String) -> Element<'static, Message> {
    kit::tooltip(
        kit::text_button(label, None, false),
        tip,
        kit::TipPosition::Bottom,
    )
}

/// Split button: a default action plus a caret that opens the rest in the
/// kit menu (spec toolbar: Attach ▾, Refresh ▾, Change Path ▾).
///
/// `main_msg` runs the default action; `toggle` flips this menu (closing the
/// others is handled at the message site); `items` are the menu's items.
/// Dismissal (Escape / outside click) funnels to
/// [`Message::Xref(XrefMsg::ManagerDismissMenus)`].
fn split_button(
    main_label: String,
    main_msg: Option<Message>,
    menu_open: bool,
    toggle: Message,
    items: Vec<Item>,
) -> Element<'static, Message> {
    let main = kit::text_button(main_label, main_msg, false);
    let caret = button(container(crate::ui::icons::dropdown_arrow()).center(Length::Fill))
        .on_press(toggle)
        .style(kit::flat_button_style(menu_open))
        .width(Length::Fixed(km::BAR_BUTTON))
        .height(Length::Fixed(km::TOOL_H))
        .padding(0);
    let head = row![main, caret].spacing(km::LINE).align_y(iced::Center);
    let width = menu::width(&items);
    iced_aw::DropDown::new(head, menu::view(items), menu_open)
        .width(Length::Fixed(width))
        .alignment(iced_aw::drop_down::Alignment::Bottom)
        .offset(km::LINE * 2.0)
        .on_dismiss(Message::Xref(XrefMsg::ManagerDismissMenus))
        .into()
}

/// One dropdown-menu item: pressable when the option can execute,
/// otherwise greyed with the reason as its tooltip. Picking it closes the menu.
fn menu_item(label: String, msg: Option<Message>, gate: Option<String>) -> Item {
    match (msg, gate) {
        (Some(m), None) => Item::new(label, Message::Xref(XrefMsg::ManagerMenuPick(Box::new(m)))),
        (_, reason) => Item::disabled(label, reason.unwrap_or_default()),
    }
}

/// Per-row right-click menu, the kit menu: universal tools, then, for an
/// attached drawing (`dwg_type`, its reference type), Reference Type and
/// Bind, then path tools. The submenus open beside the menu on hover.
/// Nested drawings and images can be unloaded and reloaded for this session.
/// `current` is the path type the reference already has, which
/// its flyout greys.
fn row_menu_for(
    id: XrefRowId,
    flyout: RowFlyout,
    nested: bool,
    current: Pathtype,
    dwg_type: Option<crate::io::xref_model::RefType>,
    kind: RefKind,
) -> Element<'static, Message> {
    let op = |label: &str, op: XrefPaletteOp| {
        let enabled = !nested
            || matches!(op, XrefPaletteOp::Open)
            || (matches!(kind, RefKind::DwgXref | RefKind::Image)
                && matches!(op, XrefPaletteOp::Unload | XrefPaletteOp::Reload));
        Item::new(label, Message::Xref(XrefMsg::RowOp(id.clone(), op))).enabled(enabled)
    };
    let pathtype = |label: &str, pt: Pathtype| {
        Item::new(
            label,
            Message::Xref(XrefMsg::RowOp(id.clone(), XrefPaletteOp::Pathtype(pt))),
        )
        .enabled(pt != current)
    };
    let mut items = vec![
        op(&crate::t!("Open"), XrefPaletteOp::Open),
        op(&crate::t!("Attach..."), XrefPaletteOp::Attach),
        if nested {
            op(&crate::t!("Unload for this session"), XrefPaletteOp::Unload)
        } else {
            op(&crate::t!("Unload"), XrefPaletteOp::Unload)
        },
        op(&crate::t!("Reload"), XrefPaletteOp::Reload),
        op(&crate::t!("Detach"), XrefPaletteOp::Detach),
        Item::new(
            crate::tr!("xref-palette", "rename"),
            Message::Xref(XrefMsg::RenameStart(id.clone())),
        )
        .enabled(can_rename(kind, nested)),
    ];
    // An attached drawing: its reference type and Bind (#5417).
    if let Some(ref_type) = dwg_type {
        use crate::io::xref_model::RefType;
        let ref_type_item = |label: &str, t: RefType| {
            Item::new(
                label,
                Message::Xref(XrefMsg::RowOp(id.clone(), XrefPaletteOp::SetRefType(t))),
            )
            .mark(menu::Mark::Radio(t == ref_type))
            .enabled(t != ref_type)
        };
        let bind = |label: &str, insert: bool| {
            Item::new(
                label,
                Message::Xref(XrefMsg::RowOp(id.clone(), XrefPaletteOp::BindAs(insert))),
            )
        };
        items.extend([
            Item::Separator,
            Item::submenu(
                crate::t!("Reference Type"),
                Message::Xref(XrefMsg::RowFlyoutEnter(RowFlyout::RefType)),
                vec![
                    ref_type_item(&crate::t!("Attach"), RefType::Attach),
                    ref_type_item(&crate::t!("Overlay"), RefType::Overlay),
                ],
            )
            .open(flyout == RowFlyout::RefType)
            .enabled(!nested),
            Item::submenu(
                crate::t!("Bind"),
                Message::Xref(XrefMsg::RowFlyoutEnter(RowFlyout::Bind)),
                vec![
                    bind(&crate::t!("Bind"), false),
                    bind(&crate::t!("Insert"), true),
                ],
            )
            .open(flyout == RowFlyout::Bind)
            .enabled(!nested),
        ]);
    }
    items.extend([
        Item::Separator,
        Item::submenu(
            crate::t!("Change Path Type"),
            Message::Xref(XrefMsg::RowFlyoutEnter(RowFlyout::ChangePath)),
            vec![
                pathtype(&crate::t!("Make Absolute"), Pathtype::Full),
                pathtype(&crate::t!("Make Relative"), Pathtype::Relative),
                pathtype(&crate::t!("Remove Path"), Pathtype::None),
            ],
        )
        .open(flyout == RowFlyout::ChangePath)
        .enabled(!nested),
        Item::Separator,
        Item::new(
            crate::t!("Select New Path"),
            Message::Xref(XrefMsg::RowPathPick(id.clone())),
        )
        .enabled(!nested),
        Item::new(
            crate::t!("Find and Replace..."),
            Message::Xref(XrefMsg::RowFindReplacePrompt(id.clone())),
        )
        .enabled(!nested),
    ]);
    if matches!(kind, RefKind::DwgXref | RefKind::Image | RefKind::Underlay) {
        let move_rows = |label: &str, front| {
            Item::new(
                label,
                Message::Xref(XrefMsg::RowDrawOrder(id.clone(), front)),
            )
            .enabled(!IS_WASM && !nested)
        };
        items.extend([
            Item::Separator,
            move_rows(&crate::t!("Bring to Front"), true),
            move_rows(&crate::t!("Send to Back"), false),
        ]);
    }
    menu::with_submenus(items, Message::Xref(XrefMsg::RowChangePathLeave))
}

fn xref_row<'a>(
    display: DisplayRow,
    entry: &'a ReferenceEntry,
    is_selected: bool,
    table_w: f32,
    cw: &[f32; 6],
    flyout: RowFlyout,
    choice_needed: bool,
) -> Element<'a, Message> {
    let mut name = entry.name.clone();
    if display.is_nested {
        name.push_str(&crate::t!(" (nested)"));
    }
    let mut name_cell = row![].align_y(iced::Center);
    if display.depth > 0 {
        name_cell = name_cell
            .push(iced::widget::Space::new().width(Length::Fixed(INDENT_W * display.depth as f32)));
    }
    let name_text: Element<'_, Message> = kit::one_line(text(name))
        .size(ui_text::UI)
        .line_height(crate::ui::style::text::line())
        .width(Fill)
        .into();
    name_cell = name_cell
        .push(container(crate::ui::icons::themed_secondary(kind_icon(entry.kind), km::ROW_ICON)).align_y(iced::Center))
        .push(name_text)
        .spacing(km::TOOL_GAP);
    let gutter = || iced::widget::Space::new().width(Length::Fixed(COL_GUTTER));
    let status_cell: Element<'_, Message> = row![
        container(status_icon(entry.status)).align_y(iced::Center),
        kit::one_line(text(if choice_needed {
            format!(
                "{} · {}",
                status_text(entry.status),
                crate::tr!("ifc-xref", "choice-needed")
            )
        } else {
            status_text(entry.status).into_owned()
        }))
        .size(ui_text::UI)
        .line_height(crate::ui::style::text::line())
        .width(Fill),
    ]
    .spacing(km::TOOL_GAP)
    .align_y(iced::Center)
    .width(Length::Fixed(cw[1]))
    .into();
    let row_id = XrefRowId::of(entry.key, &entry.saved_path);
    let type_label = kit::one_line(text(type_text(entry)))
        .size(ui_text::UI)
        .line_height(crate::ui::style::text::line())
        .width(Length::Fixed(cw[3]));
    let type_cell: Element<'a, Message> =
        if !IS_WASM && !display.is_nested && entry.kind == RefKind::DwgXref {
            mouse_area(type_label)
                .on_press(Message::Xref(XrefMsg::ManagerSelect(row_id.clone())))
                .on_double_click(Message::Xref(XrefMsg::ToggleRowType(row_id.clone())))
                .interaction(iced::mouse::Interaction::Pointer)
                .into()
        } else {
            type_label.into()
        };
    let content = row![
        name_cell.width(Length::Fixed(cw[0])),
        gutter(),
        status_cell,
        gutter(),
        kit::one_line(text(format_size(entry.size_bytes)))
            .size(ui_text::UI)
            .line_height(crate::ui::style::text::line())
            .width(Length::Fixed(cw[2])),
        gutter(),
        type_cell,
        gutter(),
        kit::one_line(text(format_date(entry.modified)))
            .size(ui_text::UI)
            .line_height(crate::ui::style::text::line())
            .width(Length::Fixed(cw[4])),
        gutter(),
        kit::one_line(text(entry.saved_path.clone()))
            .size(ui_text::UI)
            .line_height(crate::ui::style::text::line())
            .width(Length::Fixed(cw[5])),
    ]
    .spacing(0)
    .width(Length::Fixed(table_w))
    .align_y(iced::Center);

    // #49: messages carry stable identity.
    let row = mouse_area(
        container(content)
            .style(row_style(is_selected))
            .padding(ROW_PAD)
            .height(Length::Fixed(ROW_H))
            .width(Fill),
    )
    .on_press(Message::Xref(XrefMsg::ManagerSelect(row_id.clone())));
    let (nested, current) = (
        display.is_nested,
        crate::io::xref_model::pathtype_of(&entry.saved_path),
    );
    let dwg_type = (entry.kind == crate::io::xref_model::RefKind::DwgXref).then_some(entry.ref_type);
    let kind = entry.kind;
    let cm = iced_aw::ContextMenu::new(row, {
        let row_id = row_id.clone();
        move || row_menu_for(row_id.clone(), flyout, nested, current, dwg_type, kind)
    });
    kit::press_first(
        cm,
        iced::mouse::Button::Right,
        Message::Xref(XrefMsg::RowRightClick(row_id)),
    )
}

/// The reference's kind as an icon beside its name: a drawing, an image, an
/// underlay (PDF, DGN, DWF) or a point cloud.
fn kind_icon(kind: RefKind) -> &'static [u8] {
    match kind {
        RefKind::DwgXref => crate::ui::icons::DOC,
        RefKind::Image => crate::ui::icons::IMAGE,
        RefKind::Underlay => include_bytes!("../../../../../assets/icons/underlay_frames.svg"),
        RefKind::PointCloud => include_bytes!("../../../../../assets/icons/pc_attach.svg"),
    }
}

fn fold_button(expanded: bool, action: XrefMsg) -> Element<'static, Message> {
    button(
        container(if expanded {
            crate::ui::icons::themed_arrow_down(km::CARET)
        } else {
            crate::ui::icons::themed_arrow_right(km::CARET)
        })
        .center(Length::Fill),
    )
    .on_press(Message::Xref(action))
    .focusable(false)
    .style(kit::cell_button_style)
    .width(Length::Fixed(km::INDENT))
    .height(Length::Fixed(ROW_H))
    .padding(0)
    .into()
}

/// One tree-mode row: indent + optional expand arrow + file icon + name.
/// Same selection highlight and right-click menu as table rows.
fn tree_row(
    display: DisplayRow,
    entry: &ReferenceEntry,
    is_selected: bool,
    show_expand: bool,
    is_expanded: bool,
    flyout: RowFlyout,
    choice_needed: bool,
) -> Element<'_, Message> {
    let mut cells = row![].align_y(iced::Center);
    cells = cells.push(tree_indent(display.depth));
    if show_expand {
        cells = cells.push(fold_button(is_expanded, XrefMsg::ManagerToggleExpand(entry.key)));
    }
    cells = cells.push(
        container(crate::ui::icons::themed_secondary(
            kind_icon(entry.kind),
            km::ROW_ICON,
        ))
        .align_y(iced::Center),
    );
    cells = cells.push(
        kit::one_line(text(if choice_needed {
            format!(
                "{} · {}",
                entry.name,
                crate::tr!("ifc-xref", "choice-needed")
            )
        } else {
            entry.name.clone()
        }))
        .size(TREE_FONT_SZ)
        .line_height(crate::ui::style::text::line())
        .width(Fill),
    );
    // #49: messages carry stable identity.
    let row_id = XrefRowId::of(entry.key, &entry.saved_path);
    let row = mouse_area(
        container(cells.spacing(km::TOOL_GAP).width(Fill))
            .style(row_style(is_selected))
            .padding(ROW_PAD)
            .height(Length::Fixed(ROW_H))
            .width(Fill),
    )
    .on_press(Message::Xref(XrefMsg::ManagerSelect(row_id.clone())));
    let (nested, current) = (
        display.is_nested,
        crate::io::xref_model::pathtype_of(&entry.saved_path),
    );
    let dwg_type = (entry.kind == crate::io::xref_model::RefKind::DwgXref).then_some(entry.ref_type);
    let kind = entry.kind;
    let cm = iced_aw::ContextMenu::new(row, {
        let row_id = row_id.clone();
        move || row_menu_for(row_id.clone(), flyout, nested, current, dwg_type, kind)
    });
    kit::press_first(
        cm,
        iced::mouse::Button::Right,
        Message::Xref(XrefMsg::RowRightClick(row_id)),
    )
}

/// Tree-mode host root: home icon + name with the current-drawing marker.
/// Never selectable, like its table counterpart.
fn tree_host_row(display: DisplayRow, host_name: &str, expanded: bool) -> Element<'_, Message> {
    let mut name = if host_name.is_empty() {
        crate::t!("Untitled").into_owned()
    } else {
        host_name.to_string()
    };
    name.push('*');
    let mut cells = row![].align_y(iced::Center);
    cells = cells.push(tree_indent(display.depth));
    cells = cells.push(fold_button(expanded, XrefMsg::ToggleHost));
    cells =
        cells.push(container(crate::ui::icons::themed_home(km::ROW_ICON)).align_y(iced::Center));
    cells = cells.push(
        kit::one_line(text(name))
            .size(TREE_FONT_SZ)
            .line_height(crate::ui::style::text::line())
            .width(Fill),
    );
    container(cells.spacing(km::TOOL_GAP).width(Fill))
        .style(row_style(false))
        .padding(ROW_PAD)
        .height(Length::Fixed(ROW_H))
        .width(Fill)
        .into()
}
fn host_row<'a>(
    display: DisplayRow,
    host_name: &'a str,
    host_path: &'a str,
    table_w: f32,
    cw: &[f32; 6],
) -> Element<'a, Message> {
    let name = if host_name.is_empty() {
        crate::t!("Untitled").into_owned()
    } else {
        host_name.to_string()
    };
    let saved = if host_path.is_empty() {
        "—"
    } else {
        host_path
    };
    let mut name_cell = row![].align_y(iced::Center);
    if display.depth > 0 {
        name_cell = name_cell
            .push(iced::widget::Space::new().width(Length::Fixed(INDENT_W * display.depth as f32)));
    }
    name_cell = name_cell.push({
        let name_text: Element<'_, Message> = kit::one_line(text(name))
            .size(ui_text::UI)
            .line_height(crate::ui::style::text::line())
            .width(Fill)
            .into();
        name_text
    });
    let gutter = || iced::widget::Space::new().width(Length::Fixed(COL_GUTTER));
    let content = row![
        name_cell.width(Length::Fixed(cw[0])),
        gutter(),
        kit::one_line(text(crate::t!("Opened")))
            .size(ui_text::UI)
            .line_height(crate::ui::style::text::line())
            .width(Length::Fixed(cw[1])),
        gutter(),
        kit::one_line(text("—"))
            .size(ui_text::UI)
            .line_height(crate::ui::style::text::line())
            .width(Length::Fixed(cw[2])),
        gutter(),
        kit::one_line(text(crate::t!("Current")))
            .size(ui_text::UI)
            .line_height(crate::ui::style::text::line())
            .width(Length::Fixed(cw[3])),
        gutter(),
        kit::one_line(text("—"))
            .size(ui_text::UI)
            .line_height(crate::ui::style::text::line())
            .width(Length::Fixed(cw[4])),
        gutter(),
        kit::one_line(text(saved))
            .size(ui_text::UI)
            .line_height(crate::ui::style::text::line())
            .width(Length::Fixed(cw[5])),
    ]
    .spacing(0)
    .width(Length::Fixed(table_w))
    .align_y(iced::Center);
    container(content)
        .style(row_style(false))
        .padding(ROW_PAD)
        .height(Length::Fixed(ROW_H))
        .width(Fill)
        .into()
}

fn reference_name_detail<'a>(
    entry: &'a ReferenceEntry,
    rename: Option<&'a (XrefRowId, String)>,
) -> Element<'a, Message> {
    let id = XrefRowId::of(entry.key, &entry.saved_path);
    let value = if let Some((_, draft)) = rename.filter(|(target, _)| *target == id) {
        row![
            kit::search_field("", draft, |s| Message::Xref(XrefMsg::RenameInput(s)))
                .id(iced::widget::Id::new(RENAME_INPUT))
                .on_submit(Message::Xref(XrefMsg::RenameApply(id.clone()))),
            kit::text_button(
                crate::t!("OK").into_owned(),
                Some(Message::Xref(XrefMsg::RenameApply(id))),
                false
            ),
            kit::text_button(
                crate::t!("Cancel").into_owned(),
                Some(Message::Xref(XrefMsg::RenameCancel)),
                false
            ),
        ]
        .into()
    } else {
        let cell = detail_value_cell(entry.name.clone(), None);
        if !can_rename(entry.kind, entry.parent_key.is_some()) {
            cell
        } else {
            mouse_area(cell)
                .on_release(Message::Xref(XrefMsg::NameReleased(id)))
                .interaction(iced::mouse::Interaction::Text)
                .into()
        }
    };
    kit::row_view(
        kit::name_text(crate::t!("Reference").into_owned()),
        value,
        false,
        None,
    )
}

fn details_pane<'a>(
    entry: Option<&'a ReferenceEntry>,
    rename: Option<&'a (XrefRowId, String)>,
    doc: &'a Document,
) -> Element<'a, Message> {
    let inner: Element<'_, Message> = match entry {
        None => kit::value_text(crate::t!("Select a reference to inspect its details"), true),
        Some(e) => {
            let found = e.found_at.as_deref().unwrap_or("—");
            let saved = if e.saved_path.is_empty() {
                "—"
            } else {
                e.saved_path.as_str()
            };
            let size = format_size(e.size_bytes);
            let date = format_date(e.modified);
            let mut rows = column![
                reference_name_detail(e, rename),
                detail_row(crate::t!("Status"), status_text(e.status)),
                detail_row(crate::t!("Size"), size),
                detail_row(crate::t!("Type"), type_text(e)),
                detail_row(crate::t!("Date"), date),
                detail_path_row(crate::t!("Found At"), found, e.found_at.as_deref()),
                detail_path_row(crate::t!("Saved Path"), saved, e.found_at.as_deref()),
            ];
            // Image-specific properties (read-only). The file format exposes
            // pixel dimensions and resolution units; color system / color
            // depth are not stored by the format and are omitted deliberately.
            if e.kind == RefKind::Image {
                if let Some(def) = find_image_def(doc, e.key) {
                    rows = rows
                        .push(detail_row(
                            crate::t!("Pixel Width"),
                            format!("{}", def.size_in_pixels.0),
                        ))
                        .push(detail_row(
                            crate::t!("Pixel Height"),
                            format!("{}", def.size_in_pixels.1),
                        ))
                        .push(detail_row(
                            crate::t!("Resolution Unit"),
                            format!("{:?}", def.resolution_unit),
                        ));
                }
                if let Some((w, h)) = find_image_display_size(doc, e.key) {
                    rows = rows
                        .push(detail_row(crate::t!("Display Width"), format!("{:.2}", w)))
                        .push(detail_row(crate::t!("Display Height"), format!("{:.2}", h)));
                }
            }
            rows.into()
        }
    };
    container(inner).width(Fill).into()
}

/// Decode one entry's preview image (`None` = placeholder territory).
///
/// Sources mirror what the formats actually carry: DWG files embed a preview
/// (read header-only via `dwg_thumbnailer`, no full parse — DXF has none, so
/// it resolves to no preview); raster images decode through the `image`
/// crate and downscale; PDFs have no rasterizer in this build. Only
/// Loaded/Stale rows resolve — Unloaded/NotFound show the placeholder by
/// design. Web builds skip filesystem decoding entirely.
fn reference_preview(entry: &ReferenceEntry) -> Option<image::RgbaImage> {
    if IS_WASM {
        return None;
    }
    // Any entry whose file resolves decodes — including Unloaded and
    // Unreferenced rows — so previews don't depend on load state. Missing
    // files fail the decode below and fall back to the placeholder.
    let found = entry.found_at.as_deref().filter(|s| !s.is_empty())?;
    match entry.kind {
        RefKind::DwgXref => {
            let ext = found
                .rsplit(['/', '\\'])
                .next()
                .and_then(|f| f.rsplit('.').next())
                .unwrap_or("")
                .to_ascii_lowercase();
            if ext != "dwg" {
                return None;
            }
            dwg_thumbnailer::extract(std::path::Path::new(found), PREVIEW_MAX)
        }
        RefKind::Image => {
            let img = image::open(found).ok()?;
            Some(img.thumbnail(PREVIEW_MAX, PREVIEW_MAX).to_rgba8())
        }
        RefKind::Underlay | RefKind::PointCloud => None,
    }
}

/// A preview for the app to decode on a worker: the panel's refresh count
/// when it was asked for, the cache key, and the entry.
#[derive(Debug, Clone)]
pub struct PreviewRequest {
    pub generation: u64,
    pub key: (u64, String),
    pub entry: ReferenceEntry,
}

/// Decodes an entry's preview ([`read_preview`]).
pub type PreviewReader = fn(&ReferenceEntry) -> Option<iced::widget::image::Handle>;

/// Decode `entry`'s preview into an image for the panel (run on a worker
/// thread).
pub fn read_preview(entry: &ReferenceEntry) -> Option<iced::widget::image::Handle> {
    let img = reference_preview(entry)?;
    let (w, h) = (img.width(), img.height());
    Some(iced::widget::image::Handle::from_rgba(w, h, img.into_raw()))
}

/// Image definition backing a [`RefKind::Image`] entry, looked up by the
/// entry key (definition-object handle) for the Details pane extras.
fn find_image_def(doc: &Document, key: u64) -> Option<&document::objects::ImageDefinition> {
    doc.objects
        .get(&document::types::Handle::from(key))
        .and_then(|o| match o {
            document::objects::ObjectType::ImageDefinition(def) => Some(def),
            _ => None,
        })
}

fn find_image_display_size(doc: &Document, key: u64) -> Option<(f64, f64)> {
    let handle = document::types::Handle::from(key);
    for entity in doc.entities() {
        if let document::EntityType::RasterImage(img) = entity {
            if img.definition_handle == Some(handle) {
                let w = (img.u_vector.x.powi(2) + img.u_vector.y.powi(2) + img.u_vector.z.powi(2))
                    .sqrt();
                let h = (img.v_vector.x.powi(2) + img.v_vector.y.powi(2) + img.v_vector.z.powi(2))
                    .sqrt();
                return Some((w, h));
            }
        }
    }
    None
}

fn detail_value_style(
    theme: &Theme,
    _status: iced::widget::text_input::Status,
) -> iced::widget::text_input::Style {
    iced::widget::text_input::Style {
        background: Background::Color(iced::Color::TRANSPARENT),
        border: iced::Border::default(),
        icon: chrome::muted(theme),
        placeholder: chrome::muted(theme),
        value: chrome::text(theme),
        selection: chrome::row_selected(theme),
    }
}

fn detail_value_cell<'a>(value: String, location: Option<&str>) -> Element<'a, Message> {
    if value.trim().is_empty() || value == "—" {
        return kit::value_cell(value, false);
    }
    // A controlled value permits selection and Ctrl+C without editing the drawing.
    let cell = iced::widget::text_input("", &value)
        .on_input(|_| Message::Xref(XrefMsg::DetailReadOnly))
        .size(ui_text::UI)
        .line_height(crate::ui::style::text::line())
        .padding(Padding::ZERO.left(km::CELL_PAD_X).right(km::CELL_PAD_X))
        .width(Fill)
        .style(detail_value_style);
    let location = location.filter(|path| !path.is_empty()).map(str::to_owned);
    iced_aw::ContextMenu::new(cell, move || {
        let mut items = vec![Item::new(
            crate::t!("Copy to Clipboard").into_owned(),
            Message::Xref(XrefMsg::DetailCopy(value.clone())),
        )];
        if let Some(path) = &location {
            items.push(
                Item::new(
                    crate::t!("Open File Location").into_owned(),
                    Message::Xref(XrefMsg::DetailOpenLocation(path.clone())),
                )
                .enabled(!IS_WASM),
            );
        }
        menu::view(items)
    })
    .into()
}

fn detail_row<'a>(
    label: impl Into<std::borrow::Cow<'a, str>>,
    value: impl Into<std::borrow::Cow<'a, str>>,
) -> Element<'a, Message> {
    detail_path_row(label, value, None)
}

fn detail_path_row<'a>(
    label: impl Into<std::borrow::Cow<'a, str>>,
    value: impl Into<std::borrow::Cow<'a, str>>,
    location: Option<&str>,
) -> Element<'a, Message> {
    kit::row_view(
        kit::name_text(label.into().into_owned()),
        detail_value_cell(value.into().into_owned(), location),
        false,
        None,
    )
}

/// The External References palette and the attach dialog: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum XrefMsg {
    IfcInspect(XrefRowId),
    IfcInspectSelection,
    IfcMethodChoice(XrefRowId, super::ifc_xref_details::DrawingMethod),
    IfcApplyMethod(XrefRowId),
    #[cfg(not(target_arch = "wasm32"))]
    IfcWorkReady(u64),
    IfcShowAffected(XrefRowId, bool),
    IfcDetailsToggle,
    IfcReviewReady {
        tab_id: u64,
        document_generation: u64,
        generation: u64,
        row: XrefRowId,
        result: Box<Result<crate::io::xref::ifc_slice::method_review::MethodReview, String>>,
    },
    /// Rescan the active drawing's references into the palette.
    ManagerRefresh,
    /// Toggle one palette row (stable row id) in the multi-selection set.
    ManagerSelect(XrefRowId),
    /// The reference list (or tree) scrolled.
    ManagerListScrolled(crate::ui::list_keys::ListView),
    /// Right-click on a palette row: single-select it when outside the
    /// selection (the context menu then acts on the selection).
    RowRightClick(XrefRowId),
    /// Flip the palette's list/tree presentation.
    ManagerToggleTree,
    ToggleHost,
    FilterChanged(String),
    NameReleased(XrefRowId),
    RenameStart(XrefRowId),
    RenameInput(String),
    RenameApply(XrefRowId),
    RenameCancel,
    DetailCopy(String),
    DetailReadOnly,
    /// The resolved location, including for a relative Saved Path.
    DetailOpenLocation(String),
    /// Sort the list by a column (index as `col_widths`); again flips it.
    Sort(usize),
    /// Start a reference-table column divider drag (column index).
    ColGrab(usize),
    /// Pointer moved (table header space) during a column drag.
    ColMove(iced::Point),
    /// Pointer released during a column drag.
    ColRelease,
    /// Start a table/lower-pane split divider drag.
    SplitGrab,
    /// Pointer moved (panel space) during a split drag.
    SplitMove(iced::Point),
    /// Pointer released during a split drag.
    SplitRelease,
    /// Flip the palette's details/preview lower pane.
    ManagerTogglePreview,
    /// The end of the worker that decoded an Xref Manager preview: the
    /// panel's refresh count when it was asked for, the cache key, and the
    /// preview (`None`: the file has none).
    PreviewRead(u64, (u64, String), Option<iced::widget::image::Handle>),
    /// Toggle the Attach dropdown menu.
    ManagerAttachMenu,
    /// Toggle the Refresh dropdown menu.
    ManagerRefreshMenu,
    /// Toggle the Change Path dropdown menu.
    ManagerPathMenu,
    /// Open the Reference Manager help window.
    HelpOpen,
    /// Close all palette dropdown menus (overlay dismissal).
    ManagerDismissMenus,
    /// A row of a toolbar menu was picked: close the menu, then send this.
    ManagerMenuPick(Box<Message>),
    /// Open the file picker for Select New Path (anchor entry).
    PathPick,
    /// Result of the Select New Path picker.
    PathPickResult(Result<std::path::PathBuf, String>),
    /// Reload every direct reference (toolbar Reload All).
    ManagerReloadAll,
    /// Expand/collapse one tree parent (block-record handle key).
    ManagerToggleExpand(u64),
    /// Selection-scoped palette operation (detach/unload/reload/overlay/pathtype).
    ManagerOp(XrefPaletteOp),
    /// Row-scoped palette operation: selects the row by stable id, then
    /// applies the operation to it.
    RowOp(XrefRowId, XrefPaletteOp),
    RowDrawOrder(XrefRowId, bool),
    ToggleRowType(XrefRowId),
    /// Prefill the command line for Find & Replace across references
    /// (`XREF Path Find <old> <new>`); the CLI parses and runs it.
    FindReplacePrompt,
    /// Pick a new path for a specific row (stable id).
    RowPathPick(XrefRowId),
    /// Prefill the command line for Find & Replace for a specific row id.
    RowFindReplacePrompt(XrefRowId),
    /// The pointer came onto a submenu row of the row menu.
    RowFlyoutEnter(RowFlyout),
    RowChangePathLeave,
    /// The Reference slide-out's xref fading: amount dragged, drag done,
    /// switch.
    FadeSlide(u8),
    FadeCommit,
    FadeToggle,
    /// An edit in the Attach External Reference dialog.
    Attach(crate::ui::window::xref_attach::XrefAttachMsg),
    /// Result of the dialog's Browse picker.
    AttachBrowseResult(Result<std::path::PathBuf, String>),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::xref_model::RefKind;

    #[test]
    fn nested_row_label_does_not_claim_geometry_is_hidden() {
        let _guard = crate::ui::headless_ui_lock();
        let entry = entry(1, "Detail", "detail.ifccad");
        let element = xref_row(
            DisplayRow {
                index: 0,
                depth: 0,
                is_nested: true,
            },
            &entry,
            false,
            1200.,
            &[400., 180., 100., 120., 100., 300.],
            RowFlyout::None,
            false,
        );
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), (1400., 900.), element);
        let expected = format!("Detail{}", crate::t!(" (nested)"));
        assert!(
            ui.find(expected.as_str()).is_ok(),
            "nested geometry must not be labelled not rendered"
        );
    }

    #[test]
    fn size_formats_without_deps() {
        assert_eq!(format_size(None), "—");
        assert_eq!(format_size(Some(0)), "0 B");
        assert_eq!(format_size(Some(900)), "900 B");
        assert_eq!(format_size(Some(2048)), "2.0 KB");
        assert_eq!(format_size(Some(5 * 1_048_576)), "5.0 MB");
    }

    #[test]
    fn date_formats_known_days() {
        assert_eq!(format_date(None), "—");
        let day = |days: u64| {
            format_date(Some(
                UNIX_EPOCH + std::time::Duration::from_secs(days * 86_400),
            ))
        };
        assert_eq!(day(0), "1970-01-01");
        assert_eq!(day(10957), "2000-01-01");
        assert_eq!(day(19723), "2024-01-01");
    }

    fn entry(key: u64, name: &str, saved: &str) -> ReferenceEntry {
        let mut e = ReferenceEntry::new(key, name, RefKind::DwgXref);
        e.saved_path = saved.to_string();
        e
    }

    /// The type column names the kind of file of a point cloud.
    #[test]
    fn a_point_cloud_says_its_kind_of_file() {
        for (saved, kind) in [("a.rcs", "RCS"), ("a.rcp", "RCP"), (r".\sites\a.LAS", "LAS"), ("a.laz", "LAZ")] {
            let mut cloud = entry(1, "A", saved);
            cloud.kind = RefKind::PointCloud;
            assert_eq!(type_text(&cloud), kind);
        }
    }

    #[test]
    fn select_toggles_anchor_and_set() {
        let mut panel = XrefManagerPanel::default();
        panel.entries = vec![entry(1, "A", "a.dwg"), entry(2, "B", "b.dwg")];
        panel.toggle_select(0);
        panel.toggle_select(1);
        assert!(panel.selected.contains(&0) && panel.selected.contains(&1));
        assert_eq!(panel.anchor, Some(1));
        panel.toggle_select(1);
        assert!(!panel.selected.contains(&1));
        assert_eq!(panel.anchor, Some(0));
        panel.toggle_select(9); // out of range: no-op
        assert_eq!(panel.selected.len(), 1);
    }

    #[test]
    fn tree_skips_repeat_paths() {
        let mut panel = XrefManagerPanel::default();
        panel.entries = vec![
            entry(1, "A", "a.dwg"),
            entry(2, "B", "b.dwg"),
            entry(3, "B2", "b.dwg"),
        ];
        panel.tree = true;
        // Host row leads; same file under two names renders twice; only
        // exact (path, name) repeats collapse.
        let rows = panel.display_rows();
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0].index, HOST_ROW);
        assert!(rows[1..].iter().all(|r| r.depth >= 1));
        panel.entries.push(entry(4, "B", "b.dwg"));
        assert_eq!(panel.display_rows().len(), 4);
        // Mark B2 nested under A: A claims (a.dwg, A), B2-as-child claims
        // (b.dwg, B2); the B root still renders as (b.dwg, B).
        panel.nested.insert(2);
        panel.children.insert(1, vec![2]);
        panel.expanded.insert(1);
        let rows = panel.display_rows();
        assert_eq!(rows.len(), 4); // host, A, B2-as-child-of-A, B
        assert!(rows.iter().any(|r| r.index == 2 && r.is_nested));
        // A second parent claiming the same child shows nothing twice.
        panel.entries.push(entry(5, "C", "c.dwg"));
        panel.children.insert(5, vec![2]);
        panel.expanded.insert(5);
        let count = panel.display_rows().iter().filter(|r| r.index == 2).count();
        assert_eq!(count, 1);
    }

    #[test]
    fn host_row_leads_and_ignores_selection() {
        let mut panel = XrefManagerPanel::default();
        panel.entries = vec![entry(1, "A", "a.dwg")];
        panel.host_name = "host".to_string();
        for tree in [false, true] {
            panel.tree = tree;
            let rows = panel.display_rows();
            assert_eq!(rows[0].index, HOST_ROW);
            assert_eq!(rows[0].depth, 0);
        }
        panel.toggle_select(HOST_ROW); // no-op, never selected
        assert!(panel.selected.is_empty());
        assert_eq!(panel.anchor, None);
    }

    #[test]
    fn tree_selects_single_reference() {
        let mut panel = XrefManagerPanel::default();
        panel.entries = vec![entry(1, "A", "a.dwg"), entry(2, "B", "b.dwg")];
        panel.tree = true;
        panel.toggle_select(0);
        panel.toggle_select(1);
        assert_eq!(panel.selected, HashSet::from([1]));
        assert_eq!(panel.anchor, Some(1));
        panel.tree = false;
        panel.toggle_select(0);
        assert_eq!(panel.selected, HashSet::from([0, 1]));
    }

    #[test]
    fn actionable_selection_skips_nested() {
        let mut panel = XrefManagerPanel::default();
        panel.entries = vec![entry(1, "A", "a.dwg"), entry(2, "B", "b.dwg")];
        panel.nested.insert(1);
        panel.toggle_select(0);
        panel.toggle_select(1);
        assert!(panel.selection_has_nested());
        // Only the direct row is actionable; the nested row stays read-only.
        assert_eq!(panel.actionable_selection(), vec![0]);
        panel.toggle_select(1);
        assert!(!panel.selection_has_nested());
    }

    #[test]
    fn column_drag_clamps_and_ignores_unknown() {
        let mut panel = XrefManagerPanel::default();
        assert_eq!(panel.col_widths, super::DEFAULT_COL_WIDTHS);
        panel.drag_col_by(0, 40.0);
        assert_eq!(panel.col_widths[0], super::DEFAULT_COL_WIDTHS[0] + 40.0);
        panel.drag_col_by(1, -1000.0);
        assert_eq!(panel.col_widths[1], super::COL_MIN_W);
        panel.drag_col_by(2, 10000.0);
        assert_eq!(panel.col_widths[2], super::COL_MAX_W);
        panel.drag_col_by(99, 10.0); // no-op, no panic
        assert_eq!(
            panel.table_content_width(),
            panel.col_widths.iter().sum::<f32>() + super::COL_GUTTER * 5.0
        );
    }

    #[test]
    fn status_icons_are_unique_per_status() {
        use super::{status_icon_key, RefStatus};
        let all = [
            RefStatus::Loaded,
            RefStatus::Unloaded,
            RefStatus::NotFound,
            RefStatus::Failed,
            RefStatus::Stale,
            RefStatus::Orphaned,
            RefStatus::Unreferenced,
        ];
        let mut seen = std::collections::HashSet::new();
        for status in all {
            let (bytes, tone) = status_icon_key(status);
            assert!(
                seen.insert((bytes.as_ptr(), tone)),
                "status {status:?} shares its icon with another state"
            );
        }
        assert_eq!(seen.len(), all.len());
    }

    #[test]
    fn image_format_reads_extension() {
        assert_eq!(image_format("C:/exa/plan.BMP"), "BMP");
        assert_eq!(image_format("a/b/c.png"), "PNG");
        assert_eq!(image_format("noext"), "Image");
        assert_eq!(image_format("toolong.abcdef"), "Image");
        assert_eq!(image_format(""), "Image");
    }

    #[test]
    fn click_select_single_then_range() {
        use super::SelectExtend;
        use super::XrefRowId;
        let id = |key: u64, saved: &str| XrefRowId::of(key, saved);
        let mut panel = XrefManagerPanel::default();
        panel.entries = vec![
            entry(1, "A", "a.dwg"),
            entry(2, "B", "b.dwg"),
            entry(3, "C", "c.dwg"),
        ];
        // Plain click selects exactly one row.
        panel.click_select(&id(1, "a.dwg"), SelectExtend::Single);
        panel.click_select(&id(3, "c.dwg"), SelectExtend::Single);
        assert_eq!(panel.selected, HashSet::from([2]));
        assert_eq!(panel.anchor, Some(2));
        // Shift-click extends a contiguous range from the anchor.
        panel.click_select(&id(3, "c.dwg"), SelectExtend::Single);
        panel.click_select(&id(1, "a.dwg"), SelectExtend::Range);
        assert_eq!(panel.selected, HashSet::from([0, 1, 2]));
        // Repeated extends keep the original anchor — rows are never lost.
        panel.entries.push(entry(4, "D", "d.dwg"));
        panel.entries.push(entry(5, "E", "e.dwg"));
        panel.click_select(&id(5, "e.dwg"), SelectExtend::Range);
        assert_eq!(panel.selected, HashSet::from([2, 3, 4]));
        assert_eq!(panel.anchor, Some(2));
        // Ctrl-click toggles one row.
        panel.click_select(&id(4, "d.dwg"), SelectExtend::Toggle);
        assert_eq!(panel.selected, HashSet::from([2, 4]));
        // Range with no anchor starts at the clicked row.
        let mut fresh = XrefManagerPanel::default();
        fresh.entries = vec![entry(1, "A", "a.dwg"), entry(2, "B", "b.dwg")];
        fresh.click_select(&id(2, "b.dwg"), SelectExtend::Range);
        assert_eq!(fresh.selected, HashSet::from([1]));
    }

    #[test]
    fn expand_collapses_by_default() {
        let mut panel = XrefManagerPanel::default();
        panel.entries = vec![entry(1, "A", "a.dwg"), entry(2, "B", "b.dwg")];
        panel.nested.insert(1);
        panel.children.insert(1, vec![1]);
        panel.tree = true;
        assert!(!panel.display_rows().iter().any(|r| r.is_nested));
        panel.toggle_expand(1);
        assert!(panel.display_rows().iter().any(|r| r.is_nested));
        panel.toggle_expand(1);
        assert!(!panel.display_rows().iter().any(|r| r.is_nested));
    }

    fn preview_doc2(dir: &std::path::Path) -> document::Document {
        // Two referenced images → genuine multi-select.
        use document::objects::{ImageDefinition, ObjectType};
        let mut doc = document::Document::new();
        for (i, name) in ["a.png", "b.png"].iter().enumerate() {
            let img = image::RgbaImage::from_pixel(8, 8, image::Rgba([9, 9, 9, 255]));
            img.save(dir.join(name)).unwrap();
            let path = dir.join(name).to_string_lossy().into_owned();
            let h = doc.allocate_handle();
            let mut def = ImageDefinition::with_dimensions(path.clone(), 8, 8);
            def.handle = h;
            doc.objects.insert(h, ObjectType::ImageDefinition(def));
            let mut ent = document::entities::RasterImage::new(
                &path,
                document::types::Vector3::ZERO,
                8.0 + i as f64,
                8.0,
            );
            ent.definition_handle = Some(h);
            doc.add_entity(document::EntityType::RasterImage(Box::new(ent)))
                .unwrap();
        }
        doc
    }

    fn preview_doc(dir: &std::path::Path, name: &str) -> document::Document {
        // Referenced 8x8 PNG under `dir`; the entry resolves Loaded.
        use document::objects::{ImageDefinition, ObjectType};
        let img = image::RgbaImage::from_pixel(8, 8, image::Rgba([9, 9, 9, 255]));
        img.save(dir.join(name)).unwrap();
        let img_path = dir.join(name).to_string_lossy().into_owned();
        let mut doc = document::Document::new();
        let h = doc.allocate_handle();
        let mut def = ImageDefinition::with_dimensions(img_path.clone(), 8, 8);
        def.handle = h;
        doc.objects.insert(h, ObjectType::ImageDefinition(def));
        let mut ent = document::entities::RasterImage::new(
            &img_path,
            document::types::Vector3::ZERO,
            8.0,
            8.0,
        );
        ent.definition_handle = Some(h);
        doc.add_entity(document::EntityType::RasterImage(Box::new(ent)))
            .unwrap();
        doc
    }

    #[test]
    fn preview_decodes_for_single_selection() {
        let dir = std::env::temp_dir().join(format!(
            "ocs_xref_preview_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let doc = preview_doc(&dir, "img.png");
        let mut panel = XrefManagerPanel::default();
        let empty = std::collections::HashSet::new();
        let no_prev = std::collections::HashMap::new();
        panel.refresh(&doc, &dir, &empty, &no_prev, "host", "");
        panel.read_preview_now();
        assert!(panel.previews.is_empty(), "nothing selected → no decode");
        panel.toggle_select(0);
        panel.refresh(&doc, &dir, &empty, &no_prev, "host", "");
        panel.read_preview_now();
        assert_eq!(panel.previews.len(), 1, "single anchor decodes once");
        let (handle, _) = panel.previews.iter().next().unwrap();
        assert!(panel.entries.iter().any(|e| e.key == handle.0));
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A selection asks for its preview once and decodes nothing itself; a
    /// decode that ends after a refresh is dropped.
    #[test]
    fn a_selection_asks_for_its_preview_and_a_stale_one_is_dropped() {
        let dir = std::env::temp_dir().join(format!("ocs_xref_preview_ask_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let doc = preview_doc(&dir, "img.png");
        let mut panel = XrefManagerPanel::default();
        let empty = std::collections::HashSet::new();
        let no_prev = std::collections::HashMap::new();
        panel.refresh(&doc, &dir, &empty, &no_prev, "host", "");
        panel.toggle_select(0);
        assert!(panel.previews.is_empty(), "no decode during the selection");
        let request = panel.take_preview_request().expect("a request");
        let id = XrefRowId::of(panel.entries[0].key, &panel.entries[0].saved_path);
        panel.click_select(&id, SelectExtend::Single);
        assert!(
            panel.take_preview_request().is_none(),
            "asked once while it decodes"
        );
        let preview = read_preview(&request.entry);
        assert!(preview.is_some());
        panel.refresh(&doc, &dir, &empty, &no_prev, "host", "");
        panel.preview_read(request.generation, request.key, preview);
        assert!(
            panel.previews.is_empty(),
            "a decode from before the refresh"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn preview_skipped_for_multi_selection() {
        // Spec: the preview pane shows an image for a single selected
        // reference only — multi-select decodes nothing (grey field).
        let dir = std::env::temp_dir().join(format!(
            "ocs_xref_preview_multi_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let doc = preview_doc2(&dir);
        let mut panel = XrefManagerPanel::default();
        let empty = std::collections::HashSet::new();
        let no_prev = std::collections::HashMap::new();
        panel.refresh(&doc, &dir, &empty, &no_prev, "host", "");
        // One image row exists; duplicate it as a second row to multi-select.
        panel.entries.push(panel.entries[0].clone());
        panel.toggle_select(0);
        panel.toggle_select(1);
        assert_eq!(panel.selected.len(), 2);
        panel.refresh(&doc, &dir, &empty, &no_prev, "host", "");
        panel.read_preview_now();
        assert!(
            panel.previews.is_empty(),
            "multi-select → grey field, no decode"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn preview_missing_without_embedded_data() {
        // A DWG reference whose file has no embedded preview resolves to no
        // preview (placeholder path), never an error.
        let dir = std::env::temp_dir().join(format!(
            "ocs_xref_preview_dwg_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("plan.dwg"), b"not-a-real-dwg").unwrap();
        let mut doc = document::Document::new();
        let mut br = document::tables::BlockRecord::new("PLAN");
        br.flags.is_xref = true;
        br.xref_path = dir.join("plan.dwg").to_string_lossy().into_owned();
        br.handle = doc.allocate_handle();
        doc.block_records.add(br).unwrap();
        let mut panel = XrefManagerPanel::default();
        let empty = std::collections::HashSet::new();
        let no_prev = std::collections::HashMap::new();
        panel.refresh(&doc, &dir, &empty, &no_prev, "host", "");
        panel.toggle_select(0);
        panel.refresh(&doc, &dir, &empty, &no_prev, "host", "");
        panel.read_preview_now();
        assert!(
            panel.previews.is_empty(),
            "undecodable file → placeholder, no cache entry"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn preview_decodes_unloaded_entry_with_file() {
        // Previews key off file resolvability, not load state: an Unloaded
        // image whose file exists still decodes.
        use crate::io::xref_model::UnloadKey;
        let dir = std::env::temp_dir().join(format!(
            "ocs_xref_preview_unloaded_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let doc = preview_doc(&dir, "img.png");
        let key = doc
            .objects
            .iter()
            .find_map(|(h, o)| match o {
                document::objects::ObjectType::ImageDefinition(_) => Some(h.value()),
                _ => None,
            })
            .unwrap();
        let mut unloaded = std::collections::HashSet::new();
        unloaded.insert(UnloadKey::Direct(key));
        let no_prev = std::collections::HashMap::new();
        let mut panel = XrefManagerPanel::default();
        panel.refresh(&doc, &dir, &unloaded, &no_prev, "host", "");
        panel.toggle_select(0);
        panel.refresh(&doc, &dir, &unloaded, &no_prev, "host", "");
        panel.read_preview_now();
        assert_eq!(panel.previews.len(), 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    // ── Headless click-delivery tests for the row context menu ──────────
    //
    // These drive the REAL iced runtime through the `iced_test` headless
    // simulator — including the `iced_aw::ContextMenu` overlay — and prove
    // that clicks on menu rows publish their messages.

    type MenuSimulator = iced_test::simulator::Simulator<'static, Message>;

    /// Builds the shipped row menu inside a real `ContextMenu` overlay and
    /// opens it with a synthetic right-click on the underlay, mirroring a
    /// user right-clicking a reference row.
    fn open_row_menu(flyout: RowFlyout) -> MenuSimulator {
        let row_id = XrefRowId::of(0, "");
        let mut ui = iced_test::simulator(iced_aw::ContextMenu::new(text("anchor"), move || {
            row_menu_for(
                row_id.clone(),
                flyout,
                false,
                Pathtype::Relative,
                None,
                RefKind::Image,
            )
        }));
        let anchor = ui.find("anchor").expect("anchor underlay present");
        let center = anchor.visible_bounds().expect("anchor visible").center();
        ui.point_at(center);
        ui.simulate([iced_core::Event::Mouse(iced::mouse::Event::ButtonPressed(
            iced::mouse::Button::Right,
        ))]);
        ui
    }

    fn published_ops(ui: MenuSimulator) -> Vec<(XrefRowId, XrefPaletteOp)> {
        let mut ops = Vec::new();
        for message in ui.into_messages() {
            if let Message::Xref(XrefMsg::RowOp(id, op)) = message {
                ops.push((id, op));
            }
        }
        ops
    }

    #[test]
    fn search_shows_parents_and_restores_folds_without_hidden_selection() {
        let mut panel = XrefManagerPanel::default();
        let mut mid = entry(3, "Middle", "mid.dwg");
        mid.parent_key = Some(1);
        let mut leaf = entry(4, "Mapa Łodzi", "leaf.dwg");
        leaf.parent_key = Some(3);
        panel.entries = vec![entry(1, "Site", "a.dwg"), entry(2, "Other", "b.dwg"), mid, leaf];
        panel.children = HashMap::from([(1, vec![2]), (3, vec![3])]);
        panel.nested = HashSet::from([2, 3]);
        panel.tree = true;
        panel.toggle_expand(1);
        panel.toggle_select(2);
        panel.toggle_host();
        assert_eq!(panel.display_rows().len(), 1);
        assert!(panel.selected.is_empty());
        panel.set_filter(" ŁODZI ".into());
        let visible = |p: &XrefManagerPanel| {
            p.display_rows().iter().map(|r| (r.index, r.depth)).collect::<Vec<_>>()
        };
        assert_eq!(visible(&panel), [(HOST_ROW, 0), (0, 1), (2, 2), (3, 3)]);
        panel.toggle_select(3);
        panel.toggle_expand(3);
        assert_eq!(panel.anchor, None);
        assert_eq!(visible(&panel), [(HOST_ROW, 0), (0, 1), (2, 2)]);
        panel.set_filter("absent".into());
        assert!(panel.display_rows().is_empty());
        panel.set_filter(String::new());
        assert_eq!(panel.display_rows().len(), 1);
        panel.toggle_host();
        assert_eq!(visible(&panel), [(HOST_ROW, 0), (0, 1), (2, 2), (1, 1)]);
    }

    #[test]
    fn filtered_ranges_follow_the_sorted_names_and_tab_changes_clear_them() {
        let mut panel = XrefManagerPanel::default();
        panel.set_source_tab(1);
        let first = entry(1, "Plan C", "a.dwg");
        panel.entries = vec![
            first,
            entry(2, "Other", "b.dwg"),
            entry(3, "Plan A", "c.dwg"),
            entry(4, "Plan B", "d.dwg"),
        ];
        panel.sort = Some((0, true));
        panel.set_filter("plan".into());
        let id = XrefRowId::of(1, "a.dwg");
        panel.click_select(&id, SelectExtend::Single);
        panel.click_select(&XrefRowId::of(3, "c.dwg"), SelectExtend::Range);
        assert_eq!(panel.actionable_selection(), [0, 2, 3]);
        panel.set_filter("plan c".into());
        assert_eq!(panel.actionable_selection(), [0]);
        panel.rename = Some((id, "Draft".into()));
        panel.set_source_tab(2);
        assert!(panel.rename.is_none());
        assert!(panel.selected.is_empty());
        assert_eq!(panel.display_rows().len(), 5);
    }

    #[test]
    fn xref_context_menu_and_double_click_start_the_same_name_editor() {
        let _guard = crate::ui::headless_ui_lock();
        let mut menu = open_row_menu(RowFlyout::None);
        menu.click(crate::tr!("xref-palette", "rename").as_str())
            .unwrap();
        assert!(menu
            .into_messages()
            .any(|msg| matches!(msg, Message::Xref(XrefMsg::RenameStart(_)))));

        let entry = entry(9, "Direct reference", "direct.dwg");
        let mut details = iced_test::simulator(reference_name_detail(&entry, None));
        details.click("Direct reference").unwrap();
        details.click("Direct reference").unwrap();
        let mut panel = XrefManagerPanel::default();
        let clicks: Vec<_> = details
            .into_messages()
            .filter_map(|msg| match msg {
                Message::Xref(XrefMsg::NameReleased(id)) if id.key == 9 => {
                    Some(panel.name_double_click(&id, iced::Point::ORIGIN))
                }
                _ => None,
            })
            .collect();
        assert_eq!(clicks, [false, true]);
        assert!(!can_rename(RefKind::Image, true));
        assert!(!can_rename(RefKind::DwgXref, true));
        assert!(!can_rename(RefKind::Underlay, false));
        assert!(!can_rename(RefKind::PointCloud, false));
    }

    #[test]
    fn xref_host_caret_accepts_a_pointer_click() {
        let _guard = crate::ui::headless_ui_lock();
        let mut ui = iced_test::simulator(tree_host_row(
            DisplayRow { index: HOST_ROW, depth: 0, is_nested: false },
            "Host",
            true,
        ));
        let y = ui
            .find("Host*")
            .unwrap()
            .visible_bounds()
            .unwrap()
            .center()
            .y;
        ui.point_at(iced::Point::new(km::CELL_PAD_X + km::INDENT * 0.5, y));
        ui.simulate([
            iced_core::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
            iced_core::Event::Mouse(iced::mouse::Event::ButtonReleased(
                iced::mouse::Button::Left,
            )),
        ]);
        assert!(ui
            .into_messages()
            .any(|msg| matches!(msg, Message::Xref(XrefMsg::ToggleHost))));
    }

    #[test]
    fn details_context_menu_copies_value_and_opens_file_location() {
        let _guard = crate::ui::headless_ui_lock();
        let path = "references/plan.dwg";
        let resolved = "/drawings/references/plan.dwg";
        let mut ui = iced_test::simulator(detail_path_row("Saved Path", path, Some(resolved)));
        let target = ui.find(path).expect("path input present");
        let center = target.visible_bounds().expect("path input visible").center();
        ui.point_at(center);
        ui.simulate([iced_core::Event::Mouse(iced::mouse::Event::ButtonPressed(
            iced::mouse::Button::Right,
        ))]);
        ui.click(crate::t!("Copy to Clipboard").as_ref())
            .expect("Copy to Clipboard item clickable");
        assert!(ui.into_messages().any(|msg| matches!(
            msg,
            Message::Xref(XrefMsg::DetailCopy(val)) if val == path
        )));

        let mut ui = iced_test::simulator(detail_path_row("Saved Path", path, Some(resolved)));
        let target = ui.find(path).expect("path input present");
        let center = target.visible_bounds().expect("path input visible").center();
        ui.point_at(center);
        ui.simulate([iced_core::Event::Mouse(iced::mouse::Event::ButtonPressed(
            iced::mouse::Button::Right,
        ))]);
        ui.click(crate::t!("Open File Location").as_ref())
            .expect("Open File Location item clickable");
        assert!(ui.into_messages().any(|msg| matches!(
            msg,
            Message::Xref(XrefMsg::DetailOpenLocation(val)) if val == resolved
        )));
    }

    #[test]
    fn xref_menu_draw_order_uses_the_clicked_identity() {
        let _guard = crate::ui::headless_ui_lock();
        for (label, front) in [
            (crate::t!("Bring to Front"), true),
            (crate::t!("Send to Back"), false),
        ] {
            let mut ui = open_row_menu(RowFlyout::None);
            ui.click(label.as_ref()).expect("draw order action");
            assert!(ui.into_messages().any(|message| matches!(
                message, Message::Xref(XrefMsg::RowDrawOrder(id, value))
                    if id == XrefRowId::of(0, "") && front == value
            )));
        }
    }

    #[test]
    fn context_menu_row_click_delivers_op() {
        let unload = crate::t!("Unload").into_owned();
        let mut ui = open_row_menu(RowFlyout::None);
        ui.click(unload.as_str())
            .expect("Unload row is clickable inside the overlay");
        assert!(
            published_ops(ui).contains(&(XrefRowId::of(0, ""), XrefPaletteOp::Unload)),
            "clicking Unload must publish XrefRowOp(row, Unload)"
        );
    }

    #[test]
    fn hover_change_path_row_requests_flyout() {
        // The "Change Path Type >" row reveals the second menu on hover.
        let label = crate::t!("Change Path Type").into_owned();
        let mut ui = open_row_menu(RowFlyout::None);
        let target = ui
            .find(label.as_str())
            .expect("Change Path Type row present in overlay");
        let center = target.visible_bounds().expect("row visible").center();
        ui.point_at(center);
        ui.simulate([iced_core::Event::Mouse(iced::mouse::Event::CursorMoved {
            position: center,
        })]);
        let mut saw_enter = false;
        for message in ui.into_messages() {
            if matches!(
                message,
                Message::Xref(XrefMsg::RowFlyoutEnter(RowFlyout::ChangePath))
            ) {
                saw_enter = true;
            }
        }
        assert!(
            saw_enter,
            "hovering Change Path Type must publish XrefRowChangePathEnter (opens the second menu)"
        );
    }

    /// An attached drawing's menu turns it into an overlay and binds it as
    /// an insert (#5417).
    #[test]
    fn dwg_row_menu_sets_reference_type_and_binds() {
        use crate::io::xref_model::RefType;
        let open = |flyout: RowFlyout| {
            let mut ui = iced_test::simulator(iced_aw::ContextMenu::new(text("anchor"), move || {
                row_menu_for(
                    XrefRowId::of(0, ""),
                    flyout,
                    false,
                    Pathtype::Relative,
                    Some(RefType::Attach),
                    RefKind::DwgXref,
                )
            }));
            let anchor = ui.find("anchor").expect("anchor underlay present");
            let center = anchor.visible_bounds().expect("anchor visible").center();
            ui.point_at(center);
            ui.simulate([iced_core::Event::Mouse(iced::mouse::Event::ButtonPressed(
                iced::mouse::Button::Right,
            ))]);
            ui
        };
        let mut ui = open(RowFlyout::RefType);
        ui.click(crate::t!("Overlay").as_ref())
            .expect("Overlay row is clickable");
        assert!(published_ops(ui).contains(&(
            XrefRowId::of(0, ""),
            XrefPaletteOp::SetRefType(RefType::Overlay)
        )));
        let mut ui = open(RowFlyout::Bind);
        ui.click(crate::t!("Insert").as_ref())
            .expect("Insert row is clickable");
        assert!(published_ops(ui).contains(&(XrefRowId::of(0, ""), XrefPaletteOp::BindAs(true))));
    }

    #[test]
    fn context_menu_flyout_click_delivers_pathtype_op() {
        let make_absolute = crate::t!("Make Absolute").into_owned();
        let mut ui = open_row_menu(RowFlyout::ChangePath);
        ui.click(make_absolute.as_str())
            .expect("flyout row is clickable inside the overlay");
        assert!(
            published_ops(ui).contains(&(
                XrefRowId::of(0, ""),
                XrefPaletteOp::Pathtype(Pathtype::Full)
            )),
            "clicking Make Absolute must publish the Full-pathtype op"
        );
    }

    #[test]
    fn context_menu_overlay_subtree_state_is_reset_every_view() {
        // Root-cause pin. `iced_aw::ContextMenu` keeps its overlay `Element`
        // in the WIDGET STRUCT (`overlay_instance`), which is rebuilt on every
        // `view()` — not in persistent widget `Tree` state. So `diff` takes
        // the `None` arm below on every app update cycle and wipes the whole
        // overlay subtree state:
        //
        //   match self.overlay_instance.as_mut() {
        //       Some(overlay) => tree.children[1].diff(overlay),
        //       None => tree.children[1] = Tree::empty(),   // <-- always hit
        //   }
        //
        // Consequence: a `button` inside the menu sets `is_pressed` on press
        // and only publishes on RELEASE — but any message in between (ticks,
        // hover, clock) rebuilds the view, wipes `is_pressed`, and the
        // release publishes nothing ("buttons do nothing"). Menu rows must
        // therefore publish on PRESS via a single `mouse_area` (see
        // `menu_row`), which needs no transient state. If this test ever
        // fails, iced_aw learned to persist overlay state and rows may use
        // buttons again.
        use iced_core::Widget;

        let mut menu = iced_aw::ContextMenu::new(text("anchor"), || {
            row_menu_for(
                XrefRowId::of(0, ""),
                RowFlyout::None,
                false,
                Pathtype::Relative,
                None,
                RefKind::Image,
            )
        });
        let mut tree = iced_core::widget::Tree::new(
            &menu as &dyn Widget<Message, iced::Theme, iced::Renderer>,
        );
        menu.diff(&mut tree);
        assert_eq!(tree.children.len(), 2);
        assert!(
            tree.children[1].children.is_empty(),
            "fresh ContextMenu widget must start with an empty overlay subtree"
        );
    }
}

/// The External References palette and attach.
pub struct XrefUi {
    /// Working copy of the Attach External Reference dialog; None while closed.
    pub xref_attach: Option<crate::ui::window::xref_attach::XrefAttachState>,
    /// What the Attach dialog opens with: the choices of its last Apply.
    pub xref_attach_defaults: Option<crate::ui::window::xref_attach::XrefAttachDefaults>,
    /// Reference-table column currently being width-resized (column index),
    /// with the last pointer position. Mirrors the Layers Name-column drag.
    pub xref_col_drag: Option<usize>,
    pub xref_col_last: Option<iced::Point>,
    /// Table/lower-pane split divider drag in progress.
    pub xref_split_drag: bool,
    /// Reference Manager palette state (display-only in Task 7).
    pub xref_manager: XrefManagerPanel,
    pub ifc_method_review: Option<(
        u64,
        u64,
        u64,
        XrefRowId,
        crate::io::xref::ifc_slice::method_review::MethodReview,
    )>,
}

impl XrefUi {
    /// Applies a message that only changes the Reference Manager's view
    /// (rows, menus, columns, the split, the preview). Hands back the rest.
    pub fn edit(&mut self, msg: XrefMsg) -> Option<XrefMsg> {
        match msg {
            XrefMsg::IfcMethodChoice(id, method) => {
                if let Some(state) = self
                    .xref_manager
                    .ifc_details
                    .as_mut()
                    .filter(|s| !s.applying && s.row.key == id.key && s.row.saved_path == id.saved_path)
                {
                    state.selected = Some(method);
                    return Some(XrefMsg::IfcMethodChoice(id, method));
                }
            }
            XrefMsg::IfcDetailsToggle => {
                if let Some(state) = &mut self.xref_manager.ifc_details {
                    state.details_open = !state.details_open;
                }
            }
            XrefMsg::RowRightClick(id) => {
                self.xref_manager.rename = None;
                self.xref_manager.row_flyout = RowFlyout::None;
                self.xref_manager.right_click_select(&id);
                self.xref_manager.keys_active = true;
                return Some(XrefMsg::IfcInspectSelection);
            }
            XrefMsg::ManagerToggleTree => self.xref_manager.toggle_tree(),
            XrefMsg::ManagerToggleExpand(key) => self.xref_manager.toggle_expand(key),
            XrefMsg::ToggleHost => self.xref_manager.toggle_host(),
            XrefMsg::FilterChanged(value) => self.xref_manager.set_filter(value),
            XrefMsg::RenameInput(value) => {
                if let Some((_, draft)) = &mut self.xref_manager.rename {
                    *draft = value;
                }
            }
            XrefMsg::RenameCancel => self.xref_manager.rename = None,
            XrefMsg::Sort(i) => {
                let m = &mut self.xref_manager;
                m.sort = Some((i, m.sort != Some((i, true))));
            }
            XrefMsg::ColGrab(i) => {
                // Start a table-column divider drag; moves arrive via the
                // header's mouse_area (XrefColMove), like the Layers
                // Name-column divider rides ModalDragMove.
                self.xref_col_drag = Some(i);
                self.xref_col_last = None;
            }
            XrefMsg::ColMove(p) => {
                if let Some(i) = self.xref_col_drag {
                    if let Some(last) = self.xref_col_last {
                        self.xref_manager.drag_col_by(i, p.x - last.x);
                    }
                    self.xref_col_last = Some(p);
                }
            }
            XrefMsg::ColRelease => {
                self.xref_col_drag = None;
                self.xref_col_last = None;
            }
            XrefMsg::SplitGrab => {
                self.xref_split_drag = true;
                self.xref_col_last = None;
            }
            XrefMsg::SplitMove(p) => {
                if self.xref_split_drag {
                    if let Some(last) = self.xref_col_last {
                        self.xref_manager.drag_table_by(p.y - last.y);
                    }
                    self.xref_col_last = Some(p);
                }
            }
            XrefMsg::SplitRelease => {
                self.xref_split_drag = false;
                self.xref_col_last = None;
            }
            XrefMsg::DetailReadOnly => {}
            XrefMsg::ManagerTogglePreview => {
                self.xref_manager.rename = None;
                self.xref_manager.show_preview ^= true;
            }
            XrefMsg::PreviewRead(generation, key, preview) => {
                self.xref_manager.preview_read(generation, key, preview);
            }
            XrefMsg::ManagerAttachMenu => {
                self.xref_manager.attach_open ^= true;
                self.xref_manager.refresh_open = false;
                self.xref_manager.path_open = false;
            }
            XrefMsg::ManagerRefreshMenu => {
                self.xref_manager.refresh_open ^= true;
                self.xref_manager.attach_open = false;
                self.xref_manager.path_open = false;
            }
            XrefMsg::ManagerPathMenu => {
                self.xref_manager.path_open ^= true;
                self.xref_manager.attach_open = false;
                self.xref_manager.refresh_open = false;
            }
            XrefMsg::ManagerDismissMenus => {
                self.xref_manager.attach_open = false;
                self.xref_manager.refresh_open = false;
                self.xref_manager.path_open = false;
                self.xref_manager.row_flyout = RowFlyout::None;
            }
            XrefMsg::RowFlyoutEnter(flyout) => {
                self.xref_manager.row_flyout = flyout;
            }
            XrefMsg::RowChangePathLeave => {
                self.xref_manager.row_flyout = RowFlyout::None;
            }
            other => return Some(other),
        }
        None
    }
}

#[cfg(test)]
#[path = "xref_manager_keys_tests.rs"]
mod xref_manager_keys_tests;

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "xref_manager_tree_tests.rs"]
mod xref_manager_tree_tests;
