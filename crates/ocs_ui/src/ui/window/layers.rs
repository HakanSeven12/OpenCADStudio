//! Layer Manager — floating window.

use crate::modules::draw::layers::laytrans::{Mapping, TargetLayer};
use std::path::PathBuf;

use crate::ui::message::Message;
use crate::t;
use crate::ui::kit;
use crate::ui::kit::menu::{self, Item, Mark};
use crate::ui::properties::{LinetypeItem, LwItem, lw_options};
use crate::ui::style::common::muted_style;
use crate::ui::style::text as ui_text;
use crate::ui::style::{chrome, kit_metrics as km};
use document::Handle;
use document::tables::Table;
use document::tables::layer::Layer as DocLayer;
use document::types::{Color as AcadColor, LineWeight};
use iced::Padding;
use iced::widget::{
    button, checkbox, column, combo_box, container, mouse_area, row, scrollable, text, text_input,
};
use iced::{Background, Border, Color, Element, Fill, Length, Theme};
use std::borrow::Cow;
use std::collections::HashMap;
pub use crate::scene::ViewportLayers;

use super::layer_exceptions::{colour_cell_shows, marked};
use super::layer_table_rows::virtual_rows;
use ocs_session::view_templates::Property as Exception;

// ── Per-viewport column descriptor ───────────────────────────────────────────

#[derive(Clone, Debug)]
pub struct VpCol {
    pub handle: Handle,
    pub label: String,
}

/// Sortable column in the Layer Manager table. Clicking a header sorts by
/// that column; clicking the active header again flips the direction (#133).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum LayerSortCol {
    Name,
    On,
    Freeze,
    Lock,
    Plot,
    Color,
    Linetype,
    Lineweight,
    Transparency,
    /// The layer's named plot style (a colour-dependent drawing shows the
    /// colour's style, greyed).
    PlotStyle,
    Description,
    /// How many objects are on the layer, block contents included.
    Objects,
}

impl LayerSortCol {
    /// The name a column is saved under.
    fn key(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::On => "On",
            Self::Freeze => "Freeze",
            Self::Lock => "Lock",
            Self::Plot => "Plot",
            Self::Color => "Color",
            Self::Linetype => "Linetype",
            Self::Lineweight => "Lineweight",
            Self::Transparency => "Transparency",
            Self::PlotStyle => "PlotStyle",
            Self::Description => "Description",
            Self::Objects => "Objects",
        }
    }

    fn label(self) -> Cow<'static, str> {
        match self {
            Self::Name => t!("Name"),
            Self::On => t!("On"),
            Self::Freeze => t!("Freeze"),
            Self::Lock => t!("Lock"),
            Self::Plot => t!("Plot"),
            Self::Color => t!("Color"),
            Self::Linetype => t!("Linetype"),
            Self::Lineweight => t!("Lineweight"),
            Self::Transparency => t!("Transp."),
            Self::PlotStyle => t!("Plot Style"),
            Self::Description => t!("Description"),
            Self::Objects => t!("Objects"),
        }
    }

    fn width(self) -> f32 {
        match self {
            Self::Color => COL_COLOR,
            Self::Linetype => COL_LT,
            Self::Lineweight => COL_LW,
            Self::Transparency => COL_TRANS,
            Self::PlotStyle => COL_PSTYLE,
            Self::Description => COL_DESC,
            Self::Objects => COL_OBJECTS,
            _ => COL_ICON,
        }
    }
}

/// The columns after Name that can be moved and hidden, in their default
/// order.
const COLUMNS: [LayerSortCol; 11] = [
    LayerSortCol::On,
    LayerSortCol::Freeze,
    LayerSortCol::Lock,
    LayerSortCol::Plot,
    LayerSortCol::Color,
    LayerSortCol::Linetype,
    LayerSortCol::Lineweight,
    LayerSortCol::Transparency,
    LayerSortCol::PlotStyle,
    LayerSortCol::Objects,
    LayerSortCol::Description,
];

/// The pallet's width band: wide shows labelled toolbar buttons, medium and
/// narrow icon buttons with tooltips.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WidthBand {
    Wide,
    Medium,
    Narrow,
}

impl WidthBand {
    pub fn of(width: f32) -> Self {
        if width >= 760.0 {
            Self::Wide
        } else if width >= 420.0 {
            Self::Medium
        } else {
            Self::Narrow
        }
    }
}

/// The columns shown, in order. A narrow pallet keeps them all and the
/// table scrolls sideways, so Plot and the rest stay reachable (#4770);
/// the header's menu hides the ones not wanted.
fn shown_columns() -> Vec<LayerSortCol> {
    column_layout().into_iter().filter(|(_, shown)| *shown).map(|(col, _)| col).collect()
}

thread_local! {
    /// The columns' order and which show; a user preference (UI thread).
    static COLUMN_LAYOUT: std::cell::RefCell<Vec<(LayerSortCol, bool)>> =
        std::cell::RefCell::new(COLUMNS.iter().map(|&col| (col, true)).collect());
}

pub fn column_layout() -> Vec<(LayerSortCol, bool)> {
    COLUMN_LAYOUT.with(|layout| layout.borrow().clone())
}

/// The layout as saved: column names in order, a hidden one led by `-`.
pub fn column_layout_names() -> Vec<String> {
    column_layout()
        .into_iter()
        .map(|(col, shown)| format!("{}{}", if shown { "" } else { "-" }, col.key()))
        .collect()
}

/// The saved layout back; unknown names are skipped and columns the save
/// lacks come last, shown.
pub fn set_column_layout_names(names: &[String]) {
    let mut layout: Vec<(LayerSortCol, bool)> = names
        .iter()
        .filter_map(|name| {
            let (shown, key) = match name.strip_prefix('-') {
                Some(key) => (false, key),
                None => (true, name.as_str()),
            };
            COLUMNS
                .iter()
                .find(|col| col.key() == key)
                .map(|&col| (col, shown))
        })
        .collect();
    for col in COLUMNS {
        if !layout.iter().any(|(c, _)| *c == col) {
            layout.push((col, true));
        }
    }
    layout.dedup_by_key(|(col, _)| *col);
    COLUMN_LAYOUT.with(|current| *current.borrow_mut() = layout);
}

/// Show or hide `col`.
pub fn toggle_column(col: LayerSortCol) {
    COLUMN_LAYOUT.with(|layout| {
        if let Some(entry) = layout.borrow_mut().iter_mut().find(|(c, _)| *c == col) {
            entry.1 = !entry.1;
        }
    });
}

/// Move `col` to the other side of `past`, the column the header shows
/// next to it; the columns between them that the header does not show keep
/// their places.
pub fn move_column(col: LayerSortCol, past: LayerSortCol) {
    COLUMN_LAYOUT.with(|layout| {
        let mut layout = layout.borrow_mut();
        let (Some(at), Some(to)) = (
            layout.iter().position(|(c, _)| *c == col),
            layout.iter().position(|(c, _)| *c == past),
        ) else {
            return;
        };
        if at != to {
            let entry = layout.remove(at);
            layout.insert(to, entry);
        }
    });
}

/// Show every column again.
pub fn show_all_columns() {
    COLUMN_LAYOUT.with(|layout| {
        for entry in layout.borrow_mut().iter_mut() {
            entry.1 = true;
        }
    });
}

/// A node of the Layer manager's filter tree: which layers the table shows
/// (#2610).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum TreeNode {
    #[default]
    All,
    /// Layers with objects on them.
    Used,
    /// Layers without objects.
    Unused,
    /// Layers of the objects selected in the drawing.
    Selected,
    /// The drawing's own layers: none of an xref's (`name|layer`).
    Local,
    /// The layers of one xref (`name|layer`).
    Xref(String),
    /// Layers with a colour or freeze override in a layout viewport.
    ViewportOverrides,
    Group(String),
    /// A LAYERFILTER filter.
    Filter(String),
    /// The layers of what FILTER found, sent over from its result.
    Found,
}

impl TreeNode {
    pub fn label(&self) -> String {
        match self {
            Self::All => crate::tr!("layer-groups", "all-layers"),
            Self::Used => t!("Used layers").into_owned(),
            Self::Unused => t!("Unused layers").into_owned(),
            Self::Selected => t!("Layers of selected objects").into_owned(),
            Self::Local => t!("Layers of this drawing").into_owned(),
            Self::Xref(name) | Self::Group(name) | Self::Filter(name) => name.clone(),
            Self::ViewportOverrides => t!("Viewport overrides").into_owned(),
            Self::Found => t!("Layers of the filter result").into_owned(),
        }
    }
}

/// A part of the filter tree that opens and closes (#2610).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeSection {
    /// "All" and everything under it.
    All,
    Groups,
    /// The property (LAYERFILTER) filters.
    Filters,
    Xrefs,
}

impl TreeSection {
    pub fn label(self) -> String {
        match self {
            Self::All => crate::tr!("layer-groups", "all-layers"),
            Self::Groups => t!("Groups").into_owned(),
            Self::Filters => t!("Property filters").into_owned(),
            Self::Xrefs => t!("Xrefs").into_owned(),
        }
    }
}

/// A line of the filter tree: a section heading or a node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TreeRow {
    Section(TreeSection, u8),
    Node(TreeNode, u8),
}

/// What a filter tree node's right-click menu does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeAction {
    On,
    Off,
    Freeze,
    Thaw,
    Lock,
    Unlock,
    /// A LAYERFILTER filter: open it in FILTER's editor.
    Edit,
    /// A LAYERFILTER filter or a group: delete it; its layers stay.
    Delete,
    /// A group or a filter: rename it in the tree.
    Rename,
    /// "Unused layers": the Purge window with them ticked.
    Purge,
}

/// What a layer row's right-click menu does. The menu has one level: a
/// choice with options lists them under it, inside the menu (#2610).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayerMenuAction {
    SetCurrent,
    New,
    Rename,
    Delete,
    /// Select the drawing's objects on the selected layers.
    SelectObjects,
    NewGroup,
    /// Add the selected layers to the group, or take them out when they
    /// are all in it already (the item shows a tick then).
    AddToGroup(String),
    RemoveFromGroup,
    /// FILTER with this layer (the selected ones) as its condition.
    FilterObjects,
    /// Merge the other selected layers into this one (LAYMRG).
    MergeHere,
    /// Select every row shown, as Ctrl+A does.
    SelectAll,
    /// Select the rows shown that are not selected, and no others.
    InvertSelection,
    /// Turn off or lock every layer but the selected ones (LAYISO).
    Isolate,
}

/// Layers the Layer manager never deletes: "0", Defpoints, the current layer
/// and a layer that belongs to an xref (`XREF|name`).
pub fn layer_is_protected(name: &str, current: &str) -> bool {
    name == "0"
        || name.eq_ignore_ascii_case("Defpoints")
        || name.eq_ignore_ascii_case(current)
        || name.contains('|')
}

// ── Row-height-derived constants ─────────────────────────────────────────
use crate::ui::style::text::line as ui_line;
use crate::ui::messages::ColorWindowMsg;
/// SVG icon size inside a layer-table cell.
/// Height of a layer-table row, the grid's row (also the step that
/// scrolls a new layer into view).
pub const ROW_H: f32 = km::ROW_H;
const ICON_SZ: f32 = km::ROW_ICON;
const LINETYPE_MENU_W: f32 = 220.0;
/// Width of the toolbar's search field, wide and compact.
const SEARCH_W: f32 = 170.0;
const SEARCH_W_COMPACT: f32 = 120.0;
/// The toolbar band: the palette's insets, a tool gap above and below.
const TOOLBAR_PAD: Padding = Padding {
    top: km::TOP_INSET,
    bottom: km::TOOL_GAP,
    left: km::GRID_INSET_L,
    right: km::GRID_INSET_R,
};
/// Widget id for the layer-table scrollable, so a freshly created layer can be
/// scrolled into view after it is added (#271).
pub const LAYER_TABLE_SCROLL_ID: &str = "layer-manager-table-scroll";

// ── Layer data ────────────────────────────────────────────────────────────

#[derive(Clone, Debug)]
pub struct Layer {
    pub name: String,
    pub visible: bool,
    pub frozen: bool,
    pub locked: bool,
    pub plottable: bool,
    pub color: AcadColor,
    pub color_name: Option<String>,
    pub book_name: Option<String>,
    pub linetype: String,
    pub lineweight: LineWeight,
    pub transparency: i32,
    /// The layer's named plot style (its entry in ACAD_PLOTSTYLENAME).
    pub plot_style_handle: Handle,
    /// For a dependent layer, the plot style it has in its reference.
    pub xref_plot_style: Option<String>,
    pub description: String,
    /// Objects on the layer, and how many of them are inside blocks.
    pub objects: usize,
    pub in_blocks: usize,
    /// Freeze state per-viewport, indexed parallel to LayerPanel::vp_cols.
    pub vp_frozen: Vec<bool>,
    /// Colour override per-viewport, parallel to `vp_frozen`.
    pub vp_colors: Vec<Option<AcadColor>>,
    /// Any per-viewport property override (colour, linetype, lineweight,
    /// transparency — but not VP Freeze), parallel to `vp_frozen`.
    pub vp_overridden: Vec<bool>,
    /// Linetype, lineweight and transparency (percent) overrides
    /// per-viewport, parallel to `vp_frozen`.
    pub vp_linetypes: Vec<Option<String>>,
    pub vp_lineweights: Vec<Option<LineWeight>>,
    pub vp_transparency: Vec<Option<i32>>,
    /// What the viewport shows in another way than its view template, parallel
    /// to `vp_frozen`.
    pub vp_exceptions: Vec<Vec<Exception>>,
}

impl Layer {
    pub fn new(name: &str, color: AcadColor) -> Self {
        Self {
            name: name.to_string(),
            visible: true,
            frozen: false,
            locked: false,
            plottable: true,
            color,
            color_name: None,
            book_name: None,
            linetype: "Continuous".to_string(),
            lineweight: LineWeight::Default,
            transparency: 0,
            plot_style_handle: Handle::NULL,
            xref_plot_style: None,
            description: String::new(),
            objects: 0,
            in_blocks: 0,
            vp_frozen: vec![],
            vp_colors: vec![],
            vp_overridden: vec![],
            vp_linetypes: vec![],
            vp_lineweights: vec![],
            vp_transparency: vec![],
            vp_exceptions: vec![],
        }
    }
}

// ── Panel state ───────────────────────────────────────────────────────────

#[derive(Clone)]
pub struct LayerPanel {
    pub layers: Vec<Layer>,
    /// Anchor row: the last row clicked. Drives the editable combos and the
    /// Shift-range origin. Its layer is always part of `selected_multi`.
    pub selected: Option<usize>,
    /// All selected rows (Ctrl/Shift extend it). Bulk property changes and
    /// deletion act on every row here. Empty ⇔ nothing selected.
    pub selected_multi: Vec<usize>,
    /// Layer being renamed (row text-input open). Keyed by NAME so a
    /// rebuild/sort between start and commit cannot retarget it (#44);
    /// `selected`/`selected_multi` below stay index-based and are re-resolved.
    pub editing: Option<String>,
    pub edit_buf: String,
    /// New layer name and the current layer it stays below while editing.
    pub pending_new_layer: Option<(String, String)>,
    /// Transparency being typed: (layer name, text). Enter or leaving the
    /// field applies it as one undo step; Esc drops it.
    pub transparency_edit: Option<(String, String)>,
    /// Description being typed: (layer name, text), applied like the
    /// transparency.
    pub description_edit: Option<(String, String)>,
    /// Objects per layer (lower-case name → total, inside blocks), and what
    /// they were counted for, so they are counted again only after a change.
    pub counts: std::collections::HashMap<String, (usize, usize)>,
    pub counts_key: Option<(u64, u64)>,
    /// What the filter tree was last worked out from: the selection's layers,
    /// the layer table, the filters the drawing keeps and the ribbon setting.
    pub tree_key: Option<u64>,
    /// The last click was in the table, so ↑/↓, Ctrl+A, Del, F2 and Esc act
    /// on its rows. A click in the drawing or typing a command ends it.
    pub keys_active: bool,
    /// Where the table is scrolled, so ↑/↓ can keep the row in view.
    pub table_view: Option<crate::ui::list_keys::ListView>,
    pub current_layer: String,
    pub linetype_items: Vec<LinetypeItem>,
    /// Row whose color swatch is open. Name-keyed for the same reason (#44).
    pub color_picker_row: Option<String>,
    pub color_full_palette: bool,
    pub linetype_combo: combo_box::State<LinetypeItem>,
    pub lw_combo: combo_box::State<LwItem>,
    /// Per-viewport columns (only populated when in a paper layout with viewports).
    pub vp_cols: Vec<VpCol>,
    /// Active sort column, or `None` for document order.
    pub sort_col: Option<LayerSortCol>,
    /// Sort direction; `true` = ascending.
    pub sort_asc: bool,
    /// Live name filter from the search box; empty shows every layer (#343).
    pub filter: String,
    /// The drawing's layer groups by layer name.
    pub groups: Vec<(String, Vec<String>)>,
    /// The filter tree's node shown in the table.
    pub view: TreeNode,
    /// Show the layers the node leaves out instead.
    pub invert: bool,
    /// Layers (lower case) of the objects selected in the drawing.
    pub selected_object_layers: Vec<String>,
    /// LAYERFILTER filters with the layers each one matches.
    pub filters: Vec<(String, Vec<String>)>,
    /// How deep each of `filters` sits: 0 at the top, 1 under another…
    pub filter_depths: Vec<u8>,
    /// The layers of FILTER's last result sent here (the Found node).
    pub found_layers: Vec<String>,
    /// The layers whose eye is on: their objects are highlighted in the
    /// drawing, the selection kept.
    pub eye_layers: Vec<String>,
    /// How many objects the eyes light up.
    pub highlighted: usize,
    /// What the highlight was made for: geometry epoch and layer names.
    pub highlight_key: Option<(u64, Vec<String>)>,
    /// The tree's sections the user closed.
    pub closed_sections: Vec<TreeSection>,
    /// A group or filter being renamed in the tree, with the typed name.
    pub tree_rename: Option<(TreeNode, String)>,
    /// The last click was in the tree: F2 renames the node shown.
    pub tree_focus: bool,
    /// Rows pressed and possibly being dragged onto a group.
    pub dragging: bool,
    /// A plain press on a row of a multi-selection: unless the rows are
    /// dragged onto a group, the release leaves that row alone selected.
    pub collapse_on_release: Option<usize>,
    /// The group the dragged rows are over.
    pub drag_over: Option<String>,
    /// The compact toolbar's "…" menu is open.
    pub more_menu: bool,
    /// The compact toolbar's search field is open.
    pub search_open: bool,
    /// The ribbon's layer list follows the chosen node (mirrors the app's
    /// setting for the footer's box).
    pub ribbon_follows: bool,
}

impl Default for LayerPanel {
    fn default() -> Self {
        Self {
            layers: vec![Layer::new("0", AcadColor::Index(7))],
            selected: None,
            selected_multi: Vec::new(),
            editing: None,
            edit_buf: String::new(),
            pending_new_layer: None,
            transparency_edit: None,
            description_edit: None,
            counts: Default::default(),
            counts_key: None,
            tree_key: None,
            keys_active: false,
            table_view: None,
            current_layer: "0".to_string(),
            linetype_items: vec![LinetypeItem {
                name: "Continuous".into(),
                art: String::new(),
            }],
            color_picker_row: None,
            color_full_palette: false,
            linetype_combo: combo_box::State::new(vec![LinetypeItem {
                name: "Continuous".into(),
                art: String::new(),
            }]),
            lw_combo: combo_box::State::new(lw_options()),
            vp_cols: vec![],
            // Default to alphabetical (Name) order in both the Layer Manager
            // table and the ribbon's quick layer dropdown (#270). A header
            // click still re-sorts by any other column.
            sort_col: Some(LayerSortCol::Name),
            sort_asc: true,
            filter: String::new(),
            groups: Vec::new(),
            view: TreeNode::All,
            invert: false,
            selected_object_layers: Vec::new(),
            filters: Vec::new(),
            found_layers: Vec::new(),
            eye_layers: Vec::new(),
            highlighted: 0,
            highlight_key: None,
            filter_depths: Vec::new(),
            closed_sections: Vec::new(),
            tree_rename: None,
            tree_focus: false,
            dragging: false,
            collapse_on_release: None,
            drag_over: None,
            more_menu: false,
            search_open: false,
            ribbon_follows: false,
        }
    }
}

impl LayerPanel {
    /// Take the drawing's groups; a shown group that is gone shows all.
    pub fn set_groups(&mut self, groups: Vec<(String, Vec<String>)>) {
        if let Some(shown) = self.shown_group() {
            if !groups.iter().any(|(name, _)| name == shown) {
                self.view = TreeNode::All;
            }
        }
        self.groups = groups;
    }

    /// The group shown, if a group node is.
    pub fn shown_group(&self) -> Option<&String> {
        match &self.view {
            TreeNode::Group(name) => Some(name),
            _ => None,
        }
    }

    /// Show `group`, or every layer for `None`.
    pub fn set_group(&mut self, group: Option<String>) {
        self.view = group.map_or(TreeNode::All, TreeNode::Group);
    }

    /// The xrefs whose layers are in the drawing (`name|layer`).
    fn xref_counts(&self) -> Vec<(String, usize)> {
        let mut counts = rustc_hash::FxHashMap::default();
        for layer in &self.layers {
            if let Some((owner, _)) = layer.name.split_once('|') {
                *counts.entry(owner).or_insert(0) += 1;
            }
        }
        let mut owners: Vec<_> = counts.into_iter().collect();
        owners.sort_by_cached_key(|(name, _)| (name.to_ascii_lowercase(), *name));
        owners.dedup_by(|next, previous| {
            if next.0.eq_ignore_ascii_case(previous.0) {
                previous.1 += next.1;
                true
            } else {
                false
            }
        });
        owners.sort_by_cached_key(|(name, _)| name.to_lowercase());
        owners
            .into_iter()
            .map(|(name, n)| (name.to_owned(), n))
            .collect()
    }

    /// The tree's nodes in order, with how deep each sits.
    pub fn tree_nodes(&self) -> Vec<(TreeNode, u8)> {
        self.tree_nodes_with(&self.xref_counts())
    }

    fn tree_nodes_with(&self, xrefs: &[(String, usize)]) -> Vec<(TreeNode, u8)> {
        let mut nodes = vec![
            (TreeNode::All, 0),
            (TreeNode::Used, 1),
            (TreeNode::Unused, 1),
            (TreeNode::Selected, 1),
        ];
        if !xrefs.is_empty() {
            nodes.push((TreeNode::Local, 1));
        }
        nodes.extend(xrefs.iter().map(|(x, _)| (TreeNode::Xref(x.clone()), 1)));
        if !self.vp_cols.is_empty() {
            nodes.push((TreeNode::ViewportOverrides, 1));
        }
        nodes.extend(
            self.groups
                .iter()
                .map(|(g, _)| (TreeNode::Group(g.clone()), 1)),
        );
        nodes.extend(
            self.filters
                .iter()
                .map(|(f, _)| (TreeNode::Filter(f.clone()), 1)),
        );
        if !self.found_layers.is_empty() {
            nodes.push((TreeNode::Found, 1));
        }
        nodes
    }

    /// The layers `node` holds, by name.
    pub fn node_layers(&self, node: &TreeNode) -> Vec<String> {
        let matches = self.node_predicate(node);
        self.layers
            .iter()
            .filter(|layer| matches(layer))
            .map(|layer| layer.name.clone())
            .collect()
    }

    /// Whether `layer` is in the node chosen in the tree (inverted when the
    /// tree is): what the ribbon's list follows with LM-25 on.
    pub fn chosen_node_predicate(&self) -> impl Fn(&Layer) -> bool + '_ {
        let matches = self.node_predicate(&self.view);
        move |layer| matches(layer) != self.invert
    }

    pub fn in_chosen_node(&self, layer: &Layer) -> bool {
        self.chosen_node_predicate()(layer)
    }

    fn node_predicate<'a>(&'a self, node: &'a TreeNode) -> impl Fn(&Layer) -> bool + 'a {
        // Build name membership once per query, including for large saved groups.
        let members = match node {
            TreeNode::Selected => Some(&self.selected_object_layers),
            TreeNode::Group(group) => self.groups.iter().find(|(g, _)| g == group).map(|(_, m)| m),
            TreeNode::Filter(filter) => self
                .filters
                .iter()
                .find(|(f, _)| f.eq_ignore_ascii_case(filter))
                .map(|(_, m)| m),
            TreeNode::Found => Some(&self.found_layers),
            _ => None,
        };
        let fold = if matches!(node, TreeNode::Selected) {
            str::to_lowercase
        } else {
            str::to_ascii_lowercase
        };
        let names: rustc_hash::FxHashSet<String> =
            members.into_iter().flatten().map(|n| fold(n)).collect();
        move |layer| match node {
            TreeNode::All => true,
            TreeNode::Used => layer.objects > 0,
            TreeNode::Unused => layer.objects == 0,
            TreeNode::Local => !layer.name.contains('|'),
            TreeNode::Xref(xref) => layer
                .name
                .split_once('|')
                .is_some_and(|(owner, _)| owner.eq_ignore_ascii_case(xref)),
            TreeNode::ViewportOverrides => layer.vp_overridden.iter().any(|overridden| *overridden),
            TreeNode::Selected | TreeNode::Group(_) | TreeNode::Found | TreeNode::Filter(_) => {
                !names.is_empty() && names.contains(&fold(&layer.name))
            }
        }
    }

    /// Whether the layer's eye is on.
    pub fn eye_on(&self, name: &str) -> bool {
        self.eye_layers.iter().any(|l| l.eq_ignore_ascii_case(name))
    }

    /// Opens or closes a section of the tree.
    pub fn toggle_section(&mut self, section: TreeSection) {
        if let Some(at) = self.closed_sections.iter().position(|s| *s == section) {
            self.closed_sections.remove(at);
        } else {
            self.closed_sections.push(section);
        }
    }

    fn section_open(&self, section: TreeSection) -> bool {
        !self.closed_sections.contains(&section)
    }

    /// The tree's lines as drawn: "All" with the built-in nodes under it,
    /// then Groups, Property filters and Xrefs, each opening and closing.
    pub fn tree_rows(&self) -> Vec<TreeRow> {
        self.tree_rows_with(&self.xref_counts())
    }

    fn tree_rows_with(&self, xrefs: &[(String, usize)]) -> Vec<TreeRow> {
        let mut rows = vec![TreeRow::Section(TreeSection::All, 0)];
        if !self.section_open(TreeSection::All) {
            return rows;
        }
        rows.extend(
            [TreeNode::Used, TreeNode::Unused, TreeNode::Selected]
                .into_iter()
                .map(|node| TreeRow::Node(node, 1)),
        );
        // With xrefs attached, one click hides their layers (#3446).
        if !xrefs.is_empty() {
            rows.push(TreeRow::Node(TreeNode::Local, 1));
        }
        let section = |rows: &mut Vec<TreeRow>, section: TreeSection, nodes: Vec<TreeNode>| {
            rows.push(TreeRow::Section(section, 1));
            if self.section_open(section) {
                for node in nodes {
                    // A filter under another sits one deeper (#2610).
                    let extra = match &node {
                        TreeNode::Filter(name) => self
                            .filters
                            .iter()
                            .position(|(f, _)| f == name)
                            .and_then(|at| self.filter_depths.get(at).copied())
                            .unwrap_or(0),
                        _ => 0,
                    };
                    rows.push(TreeRow::Node(node, 2 + extra));
                }
            }
        };
        section(
            &mut rows,
            TreeSection::Groups,
            self.groups
                .iter()
                .map(|(g, _)| TreeNode::Group(g.clone()))
                .collect(),
        );
        section(
            &mut rows,
            TreeSection::Filters,
            self.filters
                .iter()
                .map(|(f, _)| TreeNode::Filter(f.clone()))
                .collect(),
        );
        if !xrefs.is_empty() {
            section(
                &mut rows,
                TreeSection::Xrefs,
                xrefs.iter().map(|(name, _)| TreeNode::Xref(name.clone())).collect(),
            );
        }
        if !self.vp_cols.is_empty() {
            rows.push(TreeRow::Node(TreeNode::ViewportOverrides, 1));
        }
        if !self.found_layers.is_empty() {
            rows.push(TreeRow::Node(TreeNode::Found, 1));
        }
        rows
    }

    /// How many layers a node holds.
    pub fn node_count(&self, node: &TreeNode) -> usize {
        match node {
            TreeNode::All => self.layers.len(),
            TreeNode::Selected if self.selected_object_layers.is_empty() => 0,
            _ => {
                let matches = self.node_predicate(node);
                self.layers.iter().filter(|layer| matches(layer)).count()
            }
        }
    }

    fn tree_count(&self, node: &TreeNode, xrefs: &[(String, usize)]) -> usize {
        match node {
            TreeNode::Local => self.layers.len() - xrefs.iter().map(|(_, n)| n).sum::<usize>(),
            TreeNode::Xref(owner) => xrefs
                .iter()
                .find(|(name, _)| name == owner)
                .map_or(0, |(_, n)| *n),
            other => self.node_count(other),
        }
    }

    /// The filter tree beside the table on a wide pallet: flat lines, the
    /// chosen one in the selection colour, each with its layer count.
    fn tree(&self) -> Element<'_, Message> {
        let mut list = column![].spacing(0);
        let xrefs = self.xref_counts();
        let highlighted: rustc_hash::FxHashSet<_> = self.eye_layers
            .iter()
            .map(|name| name.to_ascii_lowercase())
            .collect();
        for line in self.tree_rows_with(&xrefs) {
            let (depth, toggle, icon, label, count, chosen, on_press) = match &line {
                TreeRow::Section(section, depth) => {
                    let (count, chosen, on_press) = if *section == TreeSection::All {
                        (
                            Some(self.layers.len()),
                            self.view == TreeNode::All,
                            Message::Layer(LayerMsg::Show(TreeNode::All)),
                        )
                    } else {
                        (None, false, Message::Layer(LayerMsg::TreeSection(*section)))
                    };
                    let icon = match section {
                        TreeSection::Groups => Some(crate::ui::icons::FOLDER_OPEN),
                        TreeSection::Filters => Some(crate::ui::icons::ST_FILTER),
                        TreeSection::Xrefs => Some(crate::ui::icons::DOC),
                        TreeSection::All => None,
                    };
                    (
                        *depth,
                        Some(*section),
                        icon,
                        section.label(),
                        count,
                        chosen,
                        on_press,
                    )
                }
                TreeRow::Node(node, depth) => {
                    let icon = match node {
                        TreeNode::Group(_) => Some(crate::ui::icons::FOLDER_OPEN),
                        TreeNode::Filter(_) => Some(crate::ui::icons::ST_FILTER),
                        TreeNode::Xref(_) => Some(crate::ui::icons::DOC),
                        _ => None,
                    };
                    (
                        *depth,
                        None,
                        icon,
                        node.label(),
                        Some(self.tree_count(node, &xrefs)),
                        self.view == *node,
                        Message::Layer(LayerMsg::Show(node.clone())),
                    )
                }
            };
            // The open/close arrow, a button of its own: on "All" the label
            // shows the node.
            let arrow: Element<'_, Message> = match toggle {
                Some(section) => button(
                    container(if self.section_open(section) {
                        crate::ui::icons::themed_arrow_down(km::CARET)
                    } else {
                        crate::ui::icons::themed_arrow_right(km::CARET)
                    })
                    .center(Length::Fill),
                )
                .on_press(Message::Layer(LayerMsg::TreeSection(section)))
                .style(button::text)
                .padding(0)
                .width(km::INDENT)
                .height(km::ROW_H)
                .into(),
                None => iced::widget::Space::new().width(km::INDENT).into(),
            };
            let icon: Element<'_, Message> = match icon {
                Some(bytes) => container(crate::ui::icons::themed_secondary(bytes, km::ROW_ICON))
                    .padding(Padding::ZERO.right(km::TOOL_GAP))
                    .into(),
                None => iced::widget::Space::new().width(0).into(),
            };
            let no_selection = matches!(&line, TreeRow::Node(TreeNode::Selected, _))
                && self.selected_object_layers.is_empty();
            let member_count = count;
            let count: Element<'_, Message> = match member_count {
                _ if no_selection => text("—")
                    .size(ui_text::UI)
                    .line_height(ui_line())
                    .style(muted_style)
                    .into(),
                Some(n) => text(n.to_string())
                    .size(ui_text::UI)
                    .line_height(ui_line())
                    .style(move |theme: &Theme| text::Style {
                        color: Some(if chosen {
                            chrome::text(theme)
                        } else {
                            crate::ui::style::readable::muted_text(theme)
                        }),
                    })
                    .into(),
                None => iced::widget::Space::new().width(0).into(),
            };
            let label = text(label)
                .size(ui_text::UI)
                .line_height(ui_line())
                .wrapping(iced::widget::text::Wrapping::None)
                .width(Fill);
            let label = if no_selection {
                label.style(muted_style)
            } else {
                label
            };
            let entry = button(
                row![label, count]
                    .spacing(km::TOOL_GAP)
                    .align_y(iced::Center)
                    .height(Length::Fill),
            )
            .on_press(on_press)
            .style(move |theme: &Theme, status| tree_line_style(theme, status, chosen))
            .padding(Padding::ZERO.left(km::CELL_PAD_X).right(km::CELL_PAD_X))
            .height(km::ROW_H)
            .width(Fill);
            let entry: Element<'_, Message> = match &line {
                // Renaming in place: a field instead of the line.
                TreeRow::Node(node, _)
                    if self.tree_rename.as_ref().is_some_and(|(n, _)| n == node) =>
                {
                    let typed = self.tree_rename.as_ref().map_or("", |(_, t)| t.as_str());
                    text_input("", typed)
                        .id(tree_rename_input_id())
                        .on_input(|v0| Message::Layer(LayerMsg::TreeRenameEdit(v0)))
                        .on_submit(Message::Layer(LayerMsg::TreeRenameCommit))
                        .size(ui_text::UI)
                        .line_height(ui_line())
                        .padding(kit::FIELD_PAD)
                        .width(Fill)
                        .style(kit::field_style)
                        .into()
                }
                TreeRow::Node(node, _) => {
                    let menu_node = node.clone();
                    let entry = iced_aw::ContextMenu::new(entry, move || tree_menu(&menu_node));
                    let mut area = mouse_area(entry);
                    if let TreeNode::Group(group) = node {
                        // Dragged rows drop onto a group (#2610).
                        area = area
                            .on_enter(Message::Layer(LayerMsg::DragOver(Some(group.clone()))))
                            .on_exit(Message::Layer(LayerMsg::DragOver(None)))
                            .on_release(Message::Layer(LayerMsg::Drop(group.clone())));
                    }
                    if matches!(node, TreeNode::Group(_) | TreeNode::Filter(_)) {
                        area = area.on_double_click(Message::Layer(LayerMsg::TreeAction(
                            node.clone(),
                            TreeAction::Rename,
                        )));
                    }
                    let dropping = matches!(node, TreeNode::Group(g)
                        if self.dragging && self.drag_over.as_deref() == Some(g.as_str()));
                    container(area)
                        .style(move |theme: &Theme| container::Style {
                            border: Border {
                                color: if dropping {
                                    chrome::accent(theme)
                                } else {
                                    Color::TRANSPARENT
                                },
                                width: km::line(),
                                radius: 0.0.into(),
                            },
                            ..Default::default()
                        })
                        .into()
                }
                TreeRow::Section(..) => entry.into(),
            };
            // The node's eye: all its layers' objects lit in the drawing.
            let eye: Element<'_, Message> = match &line {
                TreeRow::Node(node, _) if self.tree_rename.is_none() => {
                    let on = member_count.is_some_and(|n| n > 0 && n <= highlighted.len()) && {
                        let matches = self.node_predicate(node);
                        self.layers.iter().filter(|layer| matches(layer))
                            .all(|layer| highlighted.contains(&layer.name.to_ascii_lowercase()))
                    };
                    let eye = button(if on {
                        crate::ui::icons::themed_primary(crate::ui::icons::EYE, km::BAR_ICON)
                    } else {
                        crate::ui::icons::themed_secondary(crate::ui::icons::EYE, km::BAR_ICON)
                    })
                    .on_press(Message::Layer(LayerMsg::NodeEye(node.clone())))
                    .focusable(false)
                    .style(button::text)
                    .padding((km::BAR_BUTTON - km::BAR_ICON) / 2.0);
                    // Shown while on, or under the pointer: the tree stays
                    // quiet as in the mockup.
                    if on {
                        eye.into()
                    } else {
                        iced::widget::hover(
                            iced::widget::Space::new()
                                .width(km::BAR_BUTTON)
                                .height(km::BAR_BUTTON),
                            eye,
                        )
                    }
                }
                _ => iced::widget::Space::new().width(km::BAR_BUTTON).into(),
            };
            list = list.push(
                row![
                    iced::widget::Space::new().width(f32::from(depth) * km::INDENT),
                    arrow,
                    icon,
                    entry,
                    eye
                ]
                .height(km::ROW_H)
                .align_y(iced::Center),
            );
        }
        container(kit::scroll_area(list))
            .width(Length::Fixed(TREE_W))
            .height(Length::Fill)
            .padding(Padding::ZERO.left(km::GRID_INSET_L).top(km::TOOL_GAP))
            .into()
    }

    /// Under the table: invert the node, what the eyes light, the current
    /// layer and the node shown with its counts.
    fn tree_footer(&self, shown: usize, selected: usize) -> Element<'_, Message> {
        let ribbon_follows = self.ribbon_follows;
        let node = match &self.view {
            TreeNode::Group(name) => crate::tf!("Group “{}”", name).into_owned(),
            TreeNode::Filter(name) => crate::tf!("Filter “{}”", name).into_owned(),
            other => other.label(),
        };
        let mut summary = format!(
            "{} · {}",
            node,
            crate::tf!("{} of {} layers shown", shown, self.layers.len())
        );
        if selected > 0 {
            summary.push_str(" · ");
            summary.push_str(&crate::tf!("{} selected", selected));
        }
        let lit: Element<'_, Message> = if self.eye_layers.is_empty() {
            iced::widget::Space::new().width(0).into()
        } else {
            row![
                crate::ui::icons::themed(crate::ui::icons::EYE, km::BAR_ICON),
                text(crate::tf!(
                    "Highlighting {} objects of {}. Selection unchanged.",
                    self.highlighted,
                    self.eye_layers.join(", ")
                ))
                .size(ui_text::UI)
                .line_height(ui_line()),
            ]
            .spacing(km::TOOL_GAP)
            .align_y(iced::Center)
            .into()
        };
        kit::footer(
            row![
                checkbox(self.invert)
                    .label(t!("Invert filter"))
                    .text_size(ui_text::UI)
                    .size(km::CHECK)
                    .on_toggle(|v0| Message::Layer(LayerMsg::Invert(v0))),
                lit,
                iced::widget::Space::new().width(Length::Fill),
                checkbox(ribbon_follows)
                    .label(t!("Ribbon list follows the tree"))
                    .text_size(ui_text::UI)
                    .size(km::CHECK)
                    .on_toggle(|v0| Message::Layer(LayerMsg::RibbonFollows(v0))),
                text(format!("{}:", t!("Current layer")))
                    .size(ui_text::UI)
                    .line_height(ui_line())
                    .style(muted_style),
                text(self.current_layer.as_str())
                    .size(ui_text::UI)
                    .line_height(ui_line()),
                text(summary)
                    .size(ui_text::UI)
                    .line_height(ui_line())
                    .style(muted_style),
            ]
            .spacing(km::GRID_INSET_L)
            .align_y(iced::Center),
        )
    }

    /// Visit the affected rows in one pass, even after Select All.
    pub fn rows_named_mut<'a>(
        &'a mut self,
        names: &'a [String],
    ) -> impl Iterator<Item = &'a mut Layer> {
        let names: rustc_hash::FxHashSet<_> = names.iter().collect();
        self.layers
            .iter_mut()
            .filter(move |row| names.contains(&row.name))
    }

    /// The selected rows' layer names.
    pub fn selected_names(&self) -> Vec<String> {
        let mut rows = self.selected_multi.clone();
        rows.extend(self.selected);
        rows.sort_unstable();
        rows.dedup();
        rows.into_iter()
            .filter_map(|row| self.layers.get(row).map(|layer| layer.name.clone()))
            .collect()
    }

    /// Marks in the viewport column `column` what its viewport shows in another
    /// way than its view template.
    pub fn mark_exceptions(
        &mut self,
        column: usize,
        doc_layers: &Table<DocLayer>,
        exceptions: &[(Handle, Exception)],
    ) {
        let mut by_layer: HashMap<Handle, Vec<Exception>> = HashMap::new();
        for (layer, exception) in exceptions {
            by_layer.entry(*layer).or_default().push(*exception);
        }
        for row in &mut self.layers {
            let Some(cell) = row.vp_exceptions.get_mut(column) else {
                continue;
            };
            // Most viewports follow no template: no name to look up then.
            *cell = if by_layer.is_empty() {
                Vec::new()
            } else {
                let layer = doc_layers.get(&row.name).map(|layer| layer.handle);
                layer
                    .and_then(|layer| by_layer.remove(&layer))
                    .unwrap_or_default()
            };
        }
    }

    /// Sync layers + update per-viewport freeze columns.
    /// `vp_info`: list of (vp_handle, vp_label, frozen_layer_handles) from scene.
    pub fn sync_with_viewports(
        &mut self,
        doc_layers: &Table<DocLayer>,
        vp_info: Vec<ViewportLayers>,
    ) {
        // The rebuild below re-indexes rows, so capture the selection by name
        // first and re-resolve it after (indices alone would go stale).
        let anchor_name = self
            .selected
            .and_then(|i| self.layers.get(i))
            .map(|l| l.name.clone());
        let multi_names: Vec<String> = self
            .selected_multi
            .iter()
            .filter_map(|&i| self.layers.get(i).map(|l| l.name.clone()))
            .collect();

        self.vp_cols = vp_info
            .iter()
            .map(|vp| VpCol {
                handle: vp.handle,
                label: vp.label.clone(),
            })
            .collect();

        self.layers = doc_layers
            .iter()
            // The reference's hidden system layers (`*ADSK_CONSTRAINTS`) stay out.
            .filter(|l| !l.name.starts_with('*'))
            .map(|l| {
                let layer_handle = l.handle;
                let vp_frozen = vp_info
                    .iter()
                    .map(|vp| vp.frozen.contains(&layer_handle))
                    .collect();
                let vp_colors = vp_info
                    .iter()
                    .map(|vp| {
                        vp.colors
                            .iter()
                            .find(|(layer, _)| *layer == layer_handle)
                            .map(|(_, color)| *color)
                    })
                    .collect();
                let vp_overridden = vp_info
                    .iter()
                    .map(|vp| vp.overridden.contains(&layer_handle))
                    .collect();
                fn of<T: Clone>(list: &[(Handle, T)], layer: Handle) -> Option<T> {
                    list.iter().find(|(h, _)| *h == layer).map(|(_, v)| v.clone())
                }
                let vp_linetypes = vp_info.iter().map(|vp| of(&vp.linetypes, layer_handle)).collect();
                let vp_lineweights = vp_info.iter().map(|vp| of(&vp.lineweights, layer_handle)).collect();
                let vp_transparency = vp_info.iter().map(|vp| of(&vp.transparencies, layer_handle)).collect();
                Layer {
                    name: l.name.clone(),
                    visible: !l.flags.off,
                    frozen: l.flags.frozen,
                    locked: l.flags.locked,
                    plottable: l.is_plottable,
                    color: l.color,
                    color_name: l.color_name.clone(),
                    book_name: l.book_name.clone(),
                    linetype: if l.line_type.is_empty() {
                        "Continuous".to_string()
                    } else {
                        l.line_type.clone()
                    },
                    lineweight: l.line_weight,
                    transparency: (l.transparency.as_percent() * 100.0).round() as i32,
                    plot_style_handle: l.plotstyle_handle,
                    xref_plot_style: l
                        .flags
                        .xref_dependent
                        .then(|| {
                            crate::io::xref::xref_layer_plot_style(
                                l.xref_block_record_handle,
                                &l.name,
                            )
                        })
                        .flatten(),
                    description: l.description.clone(),
                    objects: 0,
                    in_blocks: 0,
                    vp_frozen,
                    vp_colors,
                    vp_overridden,
                    vp_linetypes,
                    vp_lineweights,
                    vp_transparency,
                    vp_exceptions: vec![Vec::new(); vp_info.len()],
                }
            })
            .collect();
        for (column, vp) in vp_info.iter().enumerate() {
            self.mark_exceptions(column, doc_layers, &vp.exceptions);
        }

        self.apply_counts();
        // Re-resolve the selection against the rebuilt rows by name.
        self.restore_selected_layers(anchor_name, multi_names);

        self.apply_sort();
    }

    /// Take the drawing's object counts per layer (see `counts`).
    pub fn set_counts(
        &mut self,
        counts: std::collections::HashMap<String, (usize, usize)>,
        key: (u64, u64),
    ) {
        self.counts = counts;
        self.counts_key = Some(key);
        self.apply_counts();
        if self.sort_col == Some(LayerSortCol::Objects) {
            self.apply_sort();
        }
    }

    fn apply_counts(&mut self) {
        for layer in &mut self.layers {
            let (objects, in_blocks) = self
                .counts
                .get(&layer.name.to_lowercase())
                .copied()
                .unwrap_or_default();
            layer.objects = objects;
            layer.in_blocks = in_blocks;
        }
    }

    /// Set/flip the sort column from a header click, then re-sort.
    pub fn sort_by(&mut self, col: LayerSortCol) {
        if self.sort_col == Some(col) {
            self.sort_asc = !self.sort_asc;
        } else {
            self.sort_col = Some(col);
            self.sort_asc = true;
        }
        self.apply_sort();
    }

    pub fn refresh_sort(&mut self) {
        self.apply_sort();
    }

    /// Reorder `self.layers` by the active sort column, preserving the current
    /// selection by name. No-op in document order (`sort_col == None`).
    fn apply_sort(&mut self) {
        let Some(col) = self.sort_col else {
            self.pin_new_layer_below_current();
            return;
        };
        let asc = self.sort_asc;
        let sel_name = self
            .selected
            .and_then(|i| self.layers.get(i))
            .map(|l| l.name.clone());
        // Sort reorders rows, so the multi-selection (stored as indices) must
        // be re-resolved by name afterward or it would point at the wrong rows.
        let multi_names: Vec<String> = self
            .selected_multi
            .iter()
            .filter_map(|&i| self.layers.get(i).map(|l| l.name.clone()))
            .collect();

        #[derive(PartialEq, Eq, PartialOrd, Ord)]
        enum Value {
            Number(i128),
            Text(String),
        }
        let key = |l: &Layer| {
            use Value::{Number, Text};
            let value = match col {
                LayerSortCol::Name => Number(0),
                LayerSortCol::On => Number(l.visible.into()),
                LayerSortCol::Freeze => Number(l.frozen.into()),
                LayerSortCol::Lock => Number(l.locked.into()),
                LayerSortCol::Plot => Number(l.plottable.into()),
                LayerSortCol::Color => Number(color_sort_key(l.color).into()),
                LayerSortCol::Linetype => Text(l.linetype.to_lowercase()),
                LayerSortCol::Lineweight => Number(l.lineweight.value().into()),
                LayerSortCol::Transparency => Number(l.transparency.into()),
                LayerSortCol::PlotStyle => Number(l.plot_style_handle.value() as i128),
                LayerSortCol::Description => Text(l.description.to_lowercase()),
                LayerSortCol::Objects => Number(l.objects as i128),
            };
            (value, l.name.to_lowercase())
        };
        if asc {
            self.layers.sort_by_cached_key(key);
        } else {
            self.layers
                .sort_by_cached_key(|layer| std::cmp::Reverse(key(layer)));
        }

        self.restore_selected_layers(sel_name, multi_names);
        self.pin_new_layer_below_current();
    }

    fn pin_new_layer_below_current(&mut self) {
        let Some((pending, anchor)) = self.pending_new_layer.as_ref() else {
            return;
        };
        let Some(new_idx) = self.layers.iter().position(|layer| &layer.name == pending) else {
            self.pending_new_layer = None;
            return;
        };
        if !self.layers.iter().any(|layer| &layer.name == anchor) {
            return;
        }
        let selected = self.selected.and_then(|i| self.layers.get(i)).map(|l| l.name.clone());
        let selected_multi = self.selected_multi.iter()
            .filter_map(|&i| self.layers.get(i).map(|l| l.name.clone()))
            .collect();
        let layer = self.layers.remove(new_idx);
        let anchor_idx = self.layers.iter().position(|row| &row.name == anchor).unwrap();
        self.layers.insert(anchor_idx + 1, layer);
        self.restore_selected_layers(selected, selected_multi);
    }

    fn restore_selected_layers(&mut self, anchor: Option<String>, names: Vec<String>) {
        self.selected = anchor.and_then(|name| self.layers.iter().position(|l| l.name == name));
        self.selected_multi.clear();
        if names.is_empty() {
            return;
        }
        let rows: rustc_hash::FxHashMap<_, _> = self
            .layers
            .iter()
            .enumerate()
            .map(|(i, layer)| (layer.name.as_str(), i))
            .collect();
        self.selected_multi.extend(
            names
                .iter()
                .filter_map(|name| rows.get(name.as_str()).copied()),
        );
    }

    pub fn sync_linetypes(&mut self, items: Vec<LinetypeItem>) {
        self.linetype_combo = combo_box::State::new(items.clone());
        self.linetype_items = items;
    }

    /// Row indices passing the live name filter — the rows the view actually
    /// draws. Index math over "what the user sees" (shift-ranges) must use
    /// these; raw `selected_multi` ranges would sweep in hidden rows (#50).
    pub fn visible_indices(&self) -> Vec<usize> {
        let filter = self.filter.to_lowercase();
        let matches = self.chosen_node_predicate();
        self.layers
            .iter()
            .enumerate()
            .filter(|(_, layer)| {
                // A row whose name is being typed stays, whatever is searched.
                self.editing.as_ref() == Some(&layer.name)
                    || self.pending_new_layer.as_ref().is_some_and(|(pending, anchor)| {
                    layer.name == *pending || layer.name == *anchor
                }) || (matches(layer)
                    && (filter.is_empty() || layer.name.to_lowercase().contains(&filter)))
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// Selects every row shown, or with `invert` those of them that are not
    /// selected yet. A row the search or the tree hides is never taken along.
    pub fn select_shown(&mut self, invert: bool) {
        let mut rows = self.visible_indices();
        if invert {
            let selected: rustc_hash::FxHashSet<_> = self
                .selected_multi
                .iter()
                .copied()
                .chain(self.selected)
                .collect();
            rows.retain(|row| !selected.contains(row));
        }
        if !self.selected.is_some_and(|row| rows.contains(&row)) {
            self.selected = rows.first().copied();
        }
        self.selected_multi = rows;
        self.tree_focus = false;
        self.collapse_on_release = None;
    }

    /// The Layer Manager as a dock pallet: its title bar, the toolbar across
    /// the pallet (search box on the right), then the table, at least as wide
    /// as the pallet and scrolling sideways when the pallet is narrower.
    /// `active_vp`: the layout viewport being worked in, whose columns are
    /// then the only ones shown.
    /// `plot_styles` are the drawing's named plot styles, `None` when it
    /// plots by colour.
    pub fn view_panel<'a>(
        &'a self,
        name_col_w: f32,
        col_w: &HashMap<LayerSortCol, f32>,
        width: f32,
        chrome: crate::ui::dock::Chrome,
        active_vp: Option<Handle>,
        plot_styles: Option<&'a [(String, Handle)]>,
    ) -> Element<'a, Message> {
        use crate::ui::dock::PanelId;
        let title_bar = crate::ui::dock::title_bar(
            PanelId::Layers,
            crate::tr!("modal", "layer-manager"),
            chrome,
        );
        // No border of its own: docked it runs up to the strip and the
        // drawing as every palette does; floating, its frame draws one.
        let body = self.view_content(name_col_w, col_w, width, active_vp, plot_styles);
        container(column![title_bar, body])
            .width(Length::Fixed(width))
            .height(Length::Fill)
            .style(|theme: &Theme| container::Style {
                background: Some(Background::Color(chrome::surface(theme))),
                ..Default::default()
            })
            .into()
    }

    /// Toolbar and table for a pallet `inner_w` wide.
    fn view_content<'a>(
        &'a self,
        name_col_w: f32,
        col_w: &HashMap<LayerSortCol, f32>,
        inner_w: f32,
        active_vp: Option<Handle>,
        plot_styles: Option<&'a [(String, Handle)]>,
    ) -> Element<'a, Message> {
        // A viewport the columns do not list yet shows them all.
        let active_vp = active_vp.filter(|h| self.vp_cols.iter().any(|vp| vp.handle == *h));
        let band = WidthBand::of(inner_w);
        let compact = band != WidthBand::Wide;
        let columns = shown_columns();
        // Delete is off when every selected layer is one that can't go;
        // Set Current is off for the current layer and a frozen one (#2610).
        let selected = self.selected_names();
        let can_delete = selected
            .iter()
            .any(|name| !layer_is_protected(name, &self.current_layer));
        let can_set_current = self
            .selected
            .and_then(|i| self.layers.get(i))
            .is_some_and(|layer| layer.name != self.current_layer && !layer.frozen);

        // In a layout with viewports, a new layer can start frozen in all of
        // them, so it shows only in the viewports that thaw it.
        let new_vp_frozen: Element<'_, Message> = if self.vp_cols.is_empty() {
            iced::widget::Space::new().width(0).into()
        } else {
            toolbar_btn(
                crate::ui::icons::PLUS,
                t!("New, frozen in every viewport"),
                Message::Layer(LayerMsg::NewVpFrozen),
                compact,
            )
        };

        // ── Toolbar ───────────────────────────────────────────────────────
        let toolbar: Element<'_, Message> = if compact {
            self.compact_toolbar(can_delete, can_set_current)
        } else {
            self.wide_toolbar(
                can_delete,
                can_set_current,
                !selected.is_empty(),
                new_vp_frozen,
            )
        };

        // The room the table has: beside the tree on a wide pallet.
        let table_w = if band == WidthBand::Wide {
            (inner_w - TREE_W - km::LINE).max(0.0)
        } else {
            inner_w
        };

        // ── Column header ─────────────────────────────────────────────────
        let sc = self.sort_col;
        let sa = self.sort_asc;
        // A right-click anywhere on the header opens the column menu; on a
        // column that can move, the menu also moves it.
        let mut header_row = row![
            with_column_menu(
                text(t!("Status"))
                    .size(ui_text::UI)
                    .line_height(ui_line())
                    .font(kit::SEMIBOLD)
                    .wrapping(iced::widget::text::Wrapping::None)
                    .width(COL_STATUS)
                    .into(),
                None,
            ),
            // Its divider sizes the Name column (#359), as each column's
            // divider sizes that column.
            with_column_menu(
                header_cell(
                    sortable_header(t!("Name"), LayerSortCol::Name, Fill, sc, sa),
                    name_col_w,
                    Message::Layer(LayerMsg::NameColGrab),
                ),
                None,
            ),
            // Over the rows' eye buttons, right after the name (#4269).
            with_column_menu(
                iced::widget::Space::new()
                    .width(COL_EYE)
                    .height(Fill)
                    .into(),
                None,
            ),
        ]
        .spacing(km::TOOL_GAP)
        .align_y(iced::Center);
        let mut vp_headers: Vec<Element<'_, Message>> = self
            .vp_cols
            .iter()
            .filter(|vp| active_vp.is_none_or(|h| h == vp.handle))
            .map(|vp| {
                with_column_menu(
                    text(vp.label.as_str())
                        .size(ui_text::UI)
                        .line_height(ui_line())
                        .font(kit::SEMIBOLD)
                        .wrapping(iced::widget::text::Wrapping::None)
                        .width(Length::Fixed(vp_group_width(active_vp.is_some())))
                        .into(),
                    None,
                )
            })
            .collect();
        // In an active viewport its overrides are what the palette is opened
        // for, so they sit right after the name (#4055).
        if active_vp.is_some() {
            for cell in vp_headers.drain(..) {
                header_row = header_row.push(cell);
            }
        }
        // Where each column's header is, for dragging one past the others.
        let mut x = 0.0;
        let places: std::sync::Arc<[(LayerSortCol, f32, f32)]> = columns
            .iter()
            .map(|&col| {
                let (at, w) = (x, column_width(col_w, col));
                x += w + km::TOOL_GAP;
                (col, at, w)
            })
            .collect();
        for (n, col) in columns.iter().enumerate() {
            // Its neighbours as the header shows them, which the menu moves
            // it past.
            let left = n.checked_sub(1).map(|i| columns[i]);
            let right = columns.get(n + 1).copied();
            header_row = header_row.push(with_column_menu(
                header_cell(
                    crate::ui::wrap_bar::ReorderTab::layer_column(
                        *col,
                        places.clone(),
                        sortable_header(col.label(), *col, Fill, sc, sa),
                    )
                    .into(),
                    column_width(col_w, *col),
                    Message::Layer(LayerMsg::ColGrab(*col)),
                ),
                Some((*col, left, right)),
            ));
        }

        for cell in vp_headers {
            header_row = header_row.push(cell);
        }
        // The same filler the rows end with.
        header_row = header_row.width(Fill).push(with_column_menu(
            iced::widget::Space::new().width(Fill).height(Fill).into(),
            None,
        ));

        let col_header = container(header_row)
            .style(|theme: &Theme| container::Style {
                background: Some(Background::Color(chrome::surface_raised(theme))),
                ..Default::default()
            })
            .height(km::ROW_H)
            .padding(Padding::ZERO.left(km::CELL_PAD_X).right(km::CELL_PAD_X))
            .width(Length::Fill);

        let visible = self.visible_indices();
        let shown = visible.len();
        // The header and table are as wide as the wider of their columns and
        // the pallet, so the header's grey band and borders always run to the
        // pallet's edge, and columns past the edge scroll the table sideways
        // while the toolbar stays put. The width is worked out, not left to
        // `Fill`: inside the sideways scrollable a filling row measured as
        // wide as the pallet, the columns past it were cut off and there was
        // nothing to scroll.
        // The table sits inside the palette's insets, as the bands above it
        // do.
        let shown_vps = self
            .vp_cols
            .iter()
            .filter(|vp| active_vp.is_none_or(|h| h == vp.handle))
            .count();
        let content_w = table_content_width(name_col_w, col_w, &columns, shown_vps)
            .max((table_w - km::GRID_INSET_L - km::GRID_INSET_R).max(0.0));

        // The actual table height is only known at layout time. Reuse the
        // scroll position tracked for arrow navigation in a dock or a window.
        let widths = col_w.clone();
        let table = iced::widget::responsive(move |size| {
            let offset = self.table_view.map_or(0.0, |view| view.offset);
            let content = virtual_rows(shown, offset, size.height, |position| {
                let i = visible[position];
                (
                    self.layers[i].name.as_str(),
                    self.table_row(i, name_col_w, &widths, &columns, active_vp, plot_styles),
                )
            });
            scrollable(content)
                .id(iced::advanced::widget::Id::new(LAYER_TABLE_SCROLL_ID))
                .on_scroll(|viewport| {
                    Message::Layer(LayerMsg::TableScrolled(
                        crate::ui::list_keys::ListView::from_viewport(viewport),
                    ))
                })
                .width(Fill)
                .height(Fill)
        });
        let grid = column![col_header, table]
            .width(Length::Fixed(content_w))
            .height(Length::Fill);
        let grid = scrollable(grid)
            .direction(iced::widget::scrollable::Direction::Horizontal(
                iced::widget::scrollable::Scrollbar::new()
                    .width(km::SCROLL_THUMB_W)
                    .scroller_width(km::SCROLL_THUMB_W),
            ))
            .style(kit::scroll_style)
            .width(Length::Fill)
            .height(Length::Fill);
        let grid = container(grid)
            .padding(Padding::ZERO.left(km::GRID_INSET_L).right(km::GRID_INSET_R))
            .width(Length::Fill)
            .height(Length::Fill);
        if band == WidthBand::Wide {
            column![
                toolbar,
                row![
                    self.tree(),
                    container(iced::widget::Space::new().width(km::line()).height(Fill))
                        .style(|theme: &Theme| container::Style {
                            background: Some(Background::Color(chrome::border(theme))),
                            ..Default::default()
                        }),
                    grid
                ].height(Fill),
                self.tree_footer(shown, selected.len()),
            ].height(Fill).into()
        } else {
            column![toolbar, grid, self.compact_footer(shown)].height(Fill).into()
        }
    }

    fn table_row<'a>(
        &'a self,
        i: usize,
        name_col_w: f32,
        col_w: &HashMap<LayerSortCol, f32>,
        columns: &[LayerSortCol],
        active_vp: Option<Handle>,
        plot_styles: Option<&'a [(String, Handle)]>,
    ) -> Element<'a, Message> {
        let layer = &self.layers[i];
        // Highlight every selected row; show the editable combos only on the
        // anchor (a single shared combo state can't drive several rows).
        let is_anchor = self.selected == Some(i);
        let is_sel = is_anchor || self.selected_multi.contains(&i);
        let is_current = layer.name == self.current_layer;
        let is_editing = self.editing.as_deref() == Some(layer.name.as_str());
        let color_open = self.color_picker_row.as_deref() == Some(layer.name.as_str());
        let desc_buf = self
            .description_edit
            .as_ref()
            .filter(|(name, _)| *name == layer.name)
            .map(|(_, typed)| typed.as_str());
        let trans_buf = self
            .transparency_edit
            .as_ref()
            .filter(|(name, _)| *name == layer.name)
            .map(|(_, typed)| typed.as_str());

        let (ltc, lwc) = if is_anchor {
            (Some(&self.linetype_combo), Some(&self.lw_combo))
        } else {
            (None, None)
        };

        let row = layer_row(
            layer,
            is_sel,
            is_current,
            is_editing,
            &self.edit_buf,
            color_open,
            trans_buf,
            desc_buf,
            ltc,
            lwc,
            &self.vp_cols,
            active_vp,
            &self.linetype_items,
            name_col_w,
            col_w,
            columns,
            self.eye_on(&layer.name),
            plot_styles,
            is_anchor,
        );
        let (name, groups, in_group) = (
            layer.name.clone(),
            self.groups
                .iter()
                .map(|(g, members)| {
                    let ticked = members.iter().any(|m| m.eq_ignore_ascii_case(&layer.name));
                    (g.clone(), ticked)
                })
                .collect::<Vec<_>>(),
            self.shown_group().is_some(),
        );
        iced_aw::ContextMenu::new(row, move || row_menu(&name, &groups, in_group)).into()
    }

    /// A wide pallet's toolbar: labelled buttons as in the mockup.
    fn wide_toolbar<'a>(
        &'a self,
        can_delete: bool,
        can_set_current: bool,
        has_selection: bool,
        new_vp_frozen: Element<'a, Message>,
    ) -> Element<'a, Message> {
        let compact = false;
        container(
            row![
                toolbar_btn(
                    crate::ui::icons::PLUS,
                    t!("New"),
                    Message::Layer(LayerMsg::New),
                    compact
                ),
                new_vp_frozen,
                toolbar_btn_cond(
                    crate::ui::icons::TRASH,
                    t!("Delete"),
                    Message::Layer(LayerMsg::Delete),
                    can_delete,
                    compact,
                ),
                toolbar_btn_cond(
                    crate::ui::icons::CHECK,
                    t!("Set Current"),
                    Message::Layer(LayerMsg::SetCurrent),
                    can_set_current,
                    compact,
                ),
                toolbar_divider(),
                // A property filter, made with FILTER's rows.
                toolbar_btn(
                    crate::ui::icons::ST_FILTER,
                    t!("New Filter"),
                    Message::Layer(LayerMsg::FilterEdit(Some(String::new()))),
                    compact,
                ),
                // A group from the selected layers.
                toolbar_btn_cond(
                    crate::ui::icons::FOLDER_OPEN,
                    crate::tr!("layer-groups", "new-group").into(),
                    Message::Layer(LayerMsg::GroupNew),
                    has_selection,
                    compact,
                ),
                toolbar_divider(),
                toolbar_btn(
                    crate::ui::icons::LIST,
                    t!("Layer States"),
                    Message::Layer(LayerMsg::MoreRun(Box::new(Message::Command("LAYERSTATE".into())))),
                    compact,
                ),
                // LAYERP: the last layer-property change undone (#2610).
                toolbar_btn(
                    crate::ui::icons::UNDO,
                    t!("Previous"),
                    Message::Command("LAYERP".into()),
                    compact,
                ),
                // Layers from another drawing (#2610).
                toolbar_btn(
                    crate::ui::icons::IMPORT,
                    t!("Import..."),
                    Message::Layer(LayerMsg::MoreRun(Box::new(Message::LayerImport(
                        crate::ui::messages::LayerImportMsg::Pick,
                    )))),
                    compact,
                ),
                iced::widget::Space::new().width(Length::Fill),
                // Search box: filters rows by name as the user types (#343).
                kit::search_field(
                    t!("Search…").as_ref(),
                    &self.filter,
                    |v0| Message::Layer(LayerMsg::ManagerFilterChanged(v0))
                )
                .width(Length::Fixed(if compact {
                    SEARCH_W_COMPACT
                } else {
                    SEARCH_W
                })),
                // The search text kept as a property filter (LM-22a).
                if self.filter.trim().is_empty() {
                    Element::from(iced::widget::Space::new().width(0))
                } else {
                    toolbar_text_btn(t!("Save as filter"), Message::Layer(LayerMsg::SaveSearch))
                },
            ]
            .spacing(km::TOOL_GAP)
            .align_y(iced::Center),
        )
        .width(Length::Fill)
        .padding(TOOLBAR_PAD)
        .into()
    }

    /// A medium or narrow pallet's top (#2610 mockup, Narrow and Docked):
    /// New, Delete, Set Current, Previous and a "…" menu opening below with
    /// the rest; a search icon that opens the field; under them the tree as
    /// a list with the node's count.
    fn compact_toolbar(&self, can_delete: bool, can_set_current: bool) -> Element<'_, Message> {
        let more_items: Vec<Item> = vec![
            more_item(
                t!("New Filter"),
                Message::Layer(LayerMsg::FilterEdit(Some(String::new()))),
            ),
            more_item(
                crate::tr!("layer-groups", "new-group").into(),
                Message::Layer(LayerMsg::GroupNew),
            ),
            more_item(t!("Layer States"), Message::Command("LAYERSTATE".into())),
            more_item(
                t!("Import..."),
                Message::LayerImport(crate::ui::messages::LayerImportMsg::Pick),
            ),
        ];
        let more_head = button(kit::tool_icon(crate::ui::icons::MORE))
            .on_press(Message::Layer(LayerMsg::MoreMenu(!self.more_menu)))
            .style(kit::flat_button_style(self.more_menu))
            .width(km::TOOL_H)
            .height(km::TOOL_H)
            .padding((km::TOOL_H - km::ROW_ICON) / 2.0);
        // The overlay takes the "…" button's width unless it is given one,
        // and iced_aw's BottomStart opens it beside the button, not below.
        let more_w = menu::width(&more_items);
        let more = iced_aw::DropDown::new(more_head, menu::view(more_items), self.more_menu)
            .width(Length::Fixed(more_w))
            .alignment(iced_aw::drop_down::Alignment::Bottom)
            .offset(2.0)
            .on_dismiss(Message::Layer(LayerMsg::MoreMenu(false)));
        let search_btn = button(kit::tool_icon(crate::ui::icons::SEARCH))
            .on_press(Message::Layer(LayerMsg::SearchOpen(!self.search_open)))
            .style(kit::flat_button_style(self.search_open))
            .width(km::TOOL_H)
            .height(km::TOOL_H)
            .padding((km::TOOL_H - km::ROW_ICON) / 2.0);
        let tools = row![
            toolbar_btn(crate::ui::icons::PLUS, t!("New"), Message::Layer(LayerMsg::New), true),
            toolbar_btn_cond(
                crate::ui::icons::TRASH,
                t!("Delete"),
                Message::Layer(LayerMsg::Delete),
                can_delete,
                true
            ),
            toolbar_btn_cond(
                crate::ui::icons::CHECK,
                t!("Set Current"),
                Message::Layer(LayerMsg::SetCurrent),
                can_set_current,
                true,
            ),
            toolbar_btn(
                crate::ui::icons::UNDO,
                t!("Previous"),
                Message::Command("LAYERP".into()),
                true,
            ),
            more,
            iced::widget::Space::new().width(Length::Fill),
            with_tip(search_btn, t!("Search…"), true),
        ]
        .spacing(km::TOOL_GAP)
        .align_y(iced::Center);
        // The tree's nodes as a list opening below, each with its count.
        let xrefs = self.xref_counts();
        let nodes: Vec<TreeNode> = self.tree_nodes_with(&xrefs)
            .into_iter()
            .map(|(node, _)| node)
            .collect();
        let counts: Vec<(TreeNode, usize)> = nodes
            .iter()
            .map(|n| (n.clone(), self.tree_count(n, &xrefs)))
            .collect();
        let picker = crate::ui::dropdown_list::pick_list(
            Some(self.view.clone()),
            nodes,
            move |n: &TreeNode| {
                let count = counts.iter().find(|(c, _)| c == n).map_or(0, |(_, k)| *k);
                format!("{}  ·  {count}", n.label())
            },
        )
        .on_select(|v0| Message::Layer(LayerMsg::Show(v0)))
        .text_size(ui_text::UI)
        .padding(kit::BOX_PAD)
        .width(Length::Fill);
        let mut top = column![tools, picker].spacing(km::TOOL_GAP);
        if self.search_open || !self.filter.is_empty() {
            top = top.push(kit::search_field(
                t!("Search…").as_ref(),
                &self.filter,
                |v0| Message::Layer(LayerMsg::ManagerFilterChanged(v0)),
            ));
        }
        container(top)
            .width(Length::Fill)
            .padding(TOOLBAR_PAD)
            .into()
    }

    /// A compact pallet's footer, one line: the current layer and how many
    /// layers the node shows.
    fn compact_footer(&self, shown: usize) -> Element<'_, Message> {
        kit::footer(
            row![
                text(format!("{}:", t!("Current layer")))
                    .size(ui_text::UI)
                    .line_height(ui_line())
                    .style(muted_style),
                text(self.current_layer.as_str())
                    .size(ui_text::UI)
                    .line_height(ui_line())
                    .wrapping(iced::widget::text::Wrapping::None),
                text(format!(
                    "· {}",
                    crate::tf!(
                        "{} of {} layers shown",
                        shown,
                        self.layers.len()
                    )
                ))
                .size(ui_text::UI)
                .line_height(ui_line())
                .style(muted_style)
                .wrapping(iced::widget::text::Wrapping::None),
            ]
            .spacing(km::TOOL_GAP)
            .align_y(iced::Center)
            .clip(true),
        )
    }
}

/// A line of the compact toolbar's "…" menu: runs its message and closes.
fn more_item(label: Cow<'static, str>, msg: Message) -> Item {
    Item::new(label, Message::Layer(LayerMsg::MoreRun(Box::new(msg))))
}

/// The movable column right-clicked, with the columns the header shows to its
/// left and right.
type ClickedColumn = (LayerSortCol, Option<LayerSortCol>, Option<LayerSortCol>);

/// `header` with the column menu on a right-click. `clicked`: the movable
/// column right-clicked, which the menu can move.
fn with_column_menu<'a>(
    header: Element<'a, Message>,
    clicked: Option<ClickedColumn>,
) -> Element<'a, Message> {
    iced_aw::ContextMenu::new(header, move || column_menu(clicked)).into()
}

/// The header's right-click menu, a kit menu like every other: Move Left and
/// Move Right for the column clicked, a tick for every movable column to show
/// or hide it, and Show All. A press runs the item and closes the menu.
fn column_menu(clicked: Option<ClickedColumn>) -> Element<'static, Message> {
    let layout = column_layout();
    let mut items: Vec<Item> = Vec::new();
    if let Some((col, left, right)) = clicked {
        // Each move goes past the neighbour the header shows, so it always
        // changes what is seen; a narrow pallet hides some columns.
        let step = |label: Cow<'static, str>, past: Option<LayerSortCol>| match past {
            Some(past) => Item::new(label, Message::Layer(LayerMsg::ColumnMove(col, past))),
            None => Item::new(label, Message::Layer(LayerMsg::ColumnMove(col, col))).enabled(false),
        };
        items.push(step(t!("Move Left"), left));
        items.push(step(t!("Move Right"), right));
        items.push(Item::Separator);
    }
    let all_shown = layout.iter().all(|(_, shown)| *shown);
    for (col, shown) in layout {
        items
            .push(Item::new(col.label(), Message::Layer(LayerMsg::ColumnToggle(col))).mark(Mark::Check(shown)));
    }
    items.push(Item::Separator);
    items.push(Item::new(t!("Show All"), Message::Layer(LayerMsg::ColumnsShowAll)).enabled(!all_shown));
    menu::view(items)
}

// ── Sorting helpers ─────────────────────────────────────────────────────────

/// Packed RGB key for ordering colours deterministically by hue-ish bytes.
fn color_sort_key(c: AcadColor) -> u32 {
    let c = iced_color_from_acad(&c);
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    (q(c.r) << 16) | (q(c.g) << 8) | q(c.b)
}

/// A clickable column header that sorts the table by `col`. Shows an up/down
/// SVG arrow when it is the active sort column (#133).
fn sortable_header<'a>(
    label: Cow<'static, str>,
    col: LayerSortCol,
    width: Length,
    active: Option<LayerSortCol>,
    asc: bool,
) -> Element<'a, Message> {
    let mut content = row![
        kit::one_line(text(label))
            .size(ui_text::UI)
            .line_height(ui_line())
            .font(kit::SEMIBOLD)
    ]
    .spacing(km::TOOL_GAP)
    .align_y(iced::Center);
    if active == Some(col) {
        content = content.push(crate::ui::icons::themed_arrow_toggle(asc, km::CARET));
    }
    // Cut at the column: a long translated label ran into the next one.
    button(container(content).clip(true))
        .on_press(Message::Layer(LayerMsg::Sort(col)))
        // Tab passes over the column titles.
        .focusable(false)
        .style(|theme: &Theme, status| button::Style {
            background: matches!(status, button::Status::Hovered | button::Status::Pressed)
                .then(|| Background::Color(chrome::hover(theme))),
            text_color: chrome::text(theme),
            ..Default::default()
        })
        .padding(Padding::ZERO.left(km::CELL_PAD_X).right(km::CELL_PAD_X))
        .height(km::ROW_H)
        .width(width)
        .into()
}

// ── Toolbar buttons ───────────────────────────────────────────────────────

/// An icon-only toolbar button names itself in a tooltip; a labelled one
/// needs none (#2610).
fn with_tip<'a>(
    content: impl Into<Element<'a, Message>>,
    label: Cow<'static, str>,
    compact: bool,
) -> Element<'a, Message> {
    if compact {
        crate::ui::kit::tooltip(content, label, crate::ui::kit::TipPosition::Bottom)
    } else {
        content.into()
    }
}

fn toolbar_btn<'a>(
    icon: &'static [u8],
    label: Cow<'static, str>,
    msg: Message,
    compact: bool,
) -> Element<'a, Message> {
    let mut content = row![crate::ui::icons::themed(icon, km::ROW_ICON)]
        .spacing(km::TOOL_GAP)
        .align_y(iced::Center);
    if !compact {
        content = content.push(text(label.clone()).size(crate::ui::style::text::UI));
    }
    let b = button(content)
        .on_press(msg)
        .style(kit::flat_button_style(false))
        .height(km::TOOL_H)
        .padding([
            0.0,
            if compact {
                km::LINE * 3.0
            } else {
                km::CELL_PAD_X
            },
        ]);
    with_tip(b, label, compact)
}

/// A thin upright line between toolbar groups.
fn toolbar_divider<'a>() -> Element<'a, Message> {
    container(
        container(
            iced::widget::Space::new()
                .width(km::line())
                .height(km::ROW_H),
        )
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(chrome::border(theme))),
            ..Default::default()
        }),
    )
    .padding([0.0, km::LINE * 3.0])
    .into()
}

/// A toolbar button with only a label.
fn toolbar_text_btn<'a>(label: Cow<'static, str>, msg: Message) -> Element<'a, Message> {
    button(text(label).size(crate::ui::style::text::UI))
        .on_press(msg)
        .style(kit::flat_button_style(false))
        .height(km::TOOL_H)
        .padding([0.0, km::CELL_PAD_X])
        .into()
}

fn toolbar_btn_cond<'a>(
    icon: &'static [u8],
    label: Cow<'static, str>,
    msg: Message,
    enabled: bool,
    compact: bool,
) -> Element<'a, Message> {
    let mut content = row![if enabled {
        crate::ui::icons::themed(icon, km::ROW_ICON)
    } else {
        crate::ui::icons::themed_disabled(icon, km::ROW_ICON)
    }]
    .spacing(km::TOOL_GAP)
    .align_y(iced::Center);
    if !compact {
        content = content.push(if enabled {
            text(label.clone()).size(crate::ui::style::text::UI)
        } else {
            text(label.clone())
                .size(crate::ui::style::text::UI)
                .style(|theme: &Theme| iced::widget::text::Style {
                    color: Some(chrome::muted(theme)),
                })
        });
    }
    let mut b = button(content)
        .style(kit::flat_button_style(false))
        .height(km::TOOL_H)
        .padding([
            0.0,
            if compact {
                km::LINE * 3.0
            } else {
                km::CELL_PAD_X
            },
        ]);
    if enabled {
        b = b.on_press(msg);
    }
    with_tip(b, label, compact)
}

// ── Layer row ─────────────────────────────────────────────────────────────

/// A column header cell `width` wide: its title, then the line to the
/// next column with a grip sending `grab` to size it.
fn header_cell<'a>(title: Element<'a, Message>, width: f32, grab: Message) -> Element<'a, Message> {
    container(row![title, kit::column_divider(Some(grab))].height(Fill))
        .width(Length::Fixed(width))
        .height(Length::Fixed(km::ROW_H))
        .into()
}

/// The description field being typed in; leaving it applies the text.
pub fn description_input_id() -> iced::widget::Id {
    iced::widget::Id::new("layer-description-input")
}

/// The layer-name field while a rename is open; a click that moves focus
/// elsewhere commits the typed name.
pub fn rename_input_id() -> iced::widget::Id {
    iced::widget::Id::new("layer-rename-input")
}

/// The transparency field being typed in; leaving it applies the value.
pub fn transparency_input_id() -> iced::widget::Id {
    iced::widget::Id::new("layer-transparency-input")
}

#[allow(clippy::too_many_arguments)]
fn layer_row<'a>(
    layer: &'a Layer,
    is_selected: bool,
    is_current: bool,
    is_editing: bool,
    edit_buf: &'a str,
    color_picker_open: bool,
    trans_buf: Option<&'a str>,
    desc_buf: Option<&'a str>,
    lt_combo: Option<&'a combo_box::State<LinetypeItem>>,
    lw_combo_state: Option<&'a combo_box::State<LwItem>>,
    vp_cols: &'a [VpCol],
    active_vp: Option<Handle>,
    linetype_items: &'a [LinetypeItem],
    name_col_w: f32,
    col_w: &HashMap<LayerSortCol, f32>,
    columns: &[LayerSortCol],
    eye_on: bool,
    plot_styles: Option<&'a [(String, Handle)]>,
    is_anchor: bool,
) -> Element<'a, Message> {
    let w = |col: LayerSortCol| Length::Fixed(column_width(col_w, col));
    // #22: messages carry the layer name (resolved at dispatch time) so a
    // resort between view() and the handler cannot mistarget the row.
    let lname = layer.name.clone();
    let svg_btn = |bytes: &'static [u8], on_press: Message| -> Element<'a, Message> {
        button(crate::ui::icons::semantic(bytes, ICON_SZ))
            .on_press(on_press)
            // Every layer has these buttons, so Tab passes over them and
            // stops only on the fields of a row.
            .focusable(false)
            .style(kit::cell_button_style)
            .padding(Padding::ZERO.left(km::CELL_PAD_X).right(km::CELL_PAD_X))
            .height(Length::Fixed(ROW_H))
            .into()
    };

    let vis_svg = crate::ui::icons::layer_visible(layer.visible);
    let frz_svg = crate::ui::icons::layer_freeze(layer.frozen);
    let lck_svg = crate::ui::icons::layer_lock(layer.locked);
    let plot_icon: Element<'_, Message> = if layer.plottable {
        crate::ui::icons::themed(crate::ui::icons::PRINT, ICON_SZ)
    } else {
        // The cross lies on the printer's corner: beside it, it pushed the
        // printer out of the column's middle.
        iced::widget::stack![
            crate::ui::icons::themed(crate::ui::icons::PRINT, ICON_SZ),
            container(crate::ui::icons::themed_danger(crate::ui::icons::CLOSE, ICON_SZ * 0.65))
                .align_right(ICON_SZ)
                .align_bottom(ICON_SZ),
        ]
        .into()
    };

    let plot_btn: Element<'_, Message> = button(plot_icon)
        .on_press(Message::Layer(LayerMsg::TogglePlot(lname.clone())))
        .focusable(false)
        .style(kit::cell_button_style)
        .padding(Padding::ZERO.left(km::CELL_PAD_X).right(km::CELL_PAD_X))
        .height(Length::Fixed(ROW_H))
        .into();

    // Current: a tick; with objects: a dot; empty: a ring (#2610).
    let status_dot: Element<'_, Message> = if is_current {
        crate::ui::icons::themed(crate::ui::icons::CHECK, km::BAR_ICON)
    } else {
        let filled = layer.objects > 0;
        container(
            iced::widget::Space::new()
                .width(km::DIRTY_DOT)
                .height(km::DIRTY_DOT),
        )
        .style(move |theme: &Theme| {
            let ink = chrome::muted(theme);
            container::Style {
                background: filled.then_some(Background::Color(ink)),
                border: Border {
                    color: ink,
                    width: km::line(),
                    radius: (km::DIRTY_DOT / 2.0).into(),
                },
                ..Default::default()
            }
        })
        .into()
    };

    // Name cell
    let name_cell: Element<'_, Message> = if is_editing {
        text_input("", edit_buf)
            .id(rename_input_id())
            .on_input(|v0| Message::Layer(LayerMsg::RenameEdit(v0)))
            .on_submit(Message::Layer(LayerMsg::RenameCommit))
            .size(ui_text::UI)
            .line_height(ui_line())
            .padding(kit::FIELD_PAD)
            .style(kit::field_style)
            .width(Length::Fixed(name_col_w))
            .into()
    } else {
        // Roughly the characters that fit the column (~6 px a glyph): a
        // longer name gets its full text as a tooltip.
        let name_budget = ((name_col_w / 6.0) as usize).max(8);
        // One line, cut with "…" in the middle: a wrapped name spilled into
        // the rows below (#2251), and names that differ only at the end
        // still read apart.
        // A click selects the row like the rest of it (Ctrl/Shift extend);
        // a double click or F2 renames (#2610).
        let name_btn = mouse_area(
            container(
                kit::one_line_middle(text(layer.name.as_str()))
                    .size(ui_text::UI)
                    .line_height(ui_line())
                    .width(Fill),
            )
            .clip(true)
            .padding(kit::FIELD_PAD)
            .height(Length::Fixed(ROW_H))
            .width(Length::Fixed(name_col_w)),
        )
        .on_press(Message::Layer(LayerMsg::Select(lname.clone())))
        .on_double_click(Message::Layer(LayerMsg::RenameStart(lname.clone())));
        // When the name is truncated, reveal the full text on hover so the
        // user can still read it without widening the column.
        if layer.name.chars().count() > name_budget {
            crate::ui::kit::tooltip(
                name_btn,
                layer.name.clone(),
                crate::ui::kit::TipPosition::FollowCursor,
            )
        } else {
            name_btn.into()
        }
    };

    // Color cell — looks like a combo_box input; click opens swatch dropdown below row.
    // Shared colour selector. Layers carry a concrete colour (no ByLayer /
    // ByBlock); true colours stay RGB instead of being collapsed to ACI 7.
    let color_cell: Element<'_, Message> =
        container(crate::ui::color_select::color_selector_with_name(
            layer.color,
            layer.color_name.as_deref(),
            color_picker_open,
            crate::ui::color_select::ColorExtras {
                by_layer: false,
                by_block: false,
                flat: true,
                ..Default::default()
            },
            |v0| Message::Layer(LayerMsg::ColorSet(v0)),
            Message::Layer(LayerMsg::ColorPickerToggle(lname.clone())),
            Message::ColorWindow(ColorWindowMsg::OpenColorWindow(
                crate::ui::messages::ColorPickTarget::Layer(lname.clone()),
                layer.color,
            )),
        ))
        .width(w(LayerSortCol::Color))
        .into();

    // Linetype cell — uses LinetypeItem (with ASCII art) same as Properties panel
    let cur_lt_item = LinetypeItem {
        name: layer.linetype.clone(),
        art: String::new(), // art comes from combo state items; just match by name
    };
    let lt_cell: Element<'_, Message> = if let Some(state) = lt_combo {
        crate::ui::wide_menu::wide_menu(
            combo_box(
                state,
                t!("linetype").as_ref(),
                Some(&cur_lt_item),
                |item: LinetypeItem| Message::Layer(LayerMsg::LinetypeSet(item.name)),
            )
            .size(ui_text::UI)
            .line_height(ui_line())
            .padding(kit::FIELD_PAD)
            .width(w(LayerSortCol::Linetype))
            .input_style(cell_field_style)
            .menu_style(kit::pick_menu_style),
            LINETYPE_MENU_W,
        )
    } else {
        mouse_area(
            kit::one_line(text(layer.linetype.as_str()))
                .size(ui_text::UI)
                .line_height(ui_line())
                .style(muted_style)
                .width(w(LayerSortCol::Linetype)),
        )
        .on_press(Message::Layer(LayerMsg::SelectToEdit(lname.clone())))
        .into()
    };

    // Lineweight cell
    let cur_lw_item = LwItem(layer.lineweight);
    let lw_cell: Element<'_, Message> = if let Some(state) = lw_combo_state {
        combo_box(
            state,
            t!("lineweight").as_ref(),
            Some(&cur_lw_item),
            |item: LwItem| Message::Layer(LayerMsg::LineweightSet(item.0)),
        )
        .size(ui_text::UI)
        .line_height(ui_line())
        .padding(kit::FIELD_PAD)
        .width(w(LayerSortCol::Lineweight))
        .input_style(cell_field_style)
        .menu_style(kit::pick_menu_style)
        .into()
    } else {
        mouse_area(
            kit::one_line(text(cur_lw_item.to_string()))
                .size(ui_text::UI)
                .line_height(ui_line())
                .style(muted_style)
                .width(w(LayerSortCol::Lineweight)),
        )
        .on_press(Message::Layer(LayerMsg::SelectToEdit(lname.clone())))
        .into()
    };

    // Transparency cell: typing only fills the field; Enter or leaving it
    // applies the value as one undo step.
    let trans_str = trans_buf.map_or_else(|| layer.transparency.to_string(), str::to_owned);
    let lname_trans = lname.clone();
    let mut trans_cell = text_input("0", &trans_str)
        .on_input(move |s| Message::Layer(LayerMsg::TransparencyEdit(lname_trans.clone(), s)))
        .on_submit(Message::Layer(LayerMsg::TransparencyCommit))
        .size(ui_text::UI)
        .line_height(ui_line())
        .padding(kit::FIELD_PAD)
        .style(cell_field_style)
        .width(w(LayerSortCol::Transparency));
    if trans_buf.is_some() {
        trans_cell = trans_cell.id(transparency_input_id());
    }

    // Description: typed like the transparency, applied on Enter or leaving.
    let desc_str = desc_buf.unwrap_or(layer.description.as_str());
    let lname_desc = lname.clone();
    let mut desc_cell = text_input("—", desc_str)
        .on_input(move |s| Message::Layer(LayerMsg::DescriptionEdit(lname_desc.clone(), s)))
        .on_submit(Message::Layer(LayerMsg::DescriptionCommit))
        .size(ui_text::UI)
        .line_height(ui_line())
        .padding(kit::FIELD_PAD)
        .style(cell_field_style)
        .width(w(LayerSortCol::Description));
    if desc_buf.is_some() {
        desc_cell = desc_cell.id(description_input_id());
    }

    // Objects: the count, and how many sit inside blocks when some do.
    let objects_text = kit::one_line(text(layer.objects.to_string()))
        .size(ui_text::UI)
        .line_height(ui_line())
        .width(w(LayerSortCol::Objects))
        .align_x(iced::alignment::Horizontal::Right);
    let objects_cell: Element<'_, Message> = if layer.in_blocks > 0 {
        crate::ui::kit::tooltip(
            objects_text,
            crate::tf!("{} of them in blocks", layer.in_blocks),
            crate::ui::kit::TipPosition::FollowCursor,
        )
    } else {
        objects_text.into()
    };

    // The eye: this layer's objects lit in the drawing, the selection kept.
    let eye = button(if eye_on {
        crate::ui::icons::themed_primary(crate::ui::icons::EYE, km::BAR_ICON)
    } else {
        crate::ui::icons::themed_disabled(crate::ui::icons::EYE, km::BAR_ICON)
    })
    .on_press(Message::Layer(LayerMsg::Eye(lname.clone())))
    .focusable(false)
    .width(km::BAR_BUTTON)
    .height(km::BAR_BUTTON)
    .padding((km::BAR_BUTTON - km::BAR_ICON) / 2.0)
    .style(kit::flat_button_style(eye_on));
    let mut row_content = row![
        // A double click on the status makes the layer current.
        mouse_area(
            container(status_dot)
                .width(COL_STATUS)
                .height(Length::Fixed(ROW_H))
                .align_x(iced::Center)
                .align_y(iced::Center),
        )
        .on_double_click(Message::Layer(LayerMsg::SetCurrent)),
        name_cell,
        container(eye).width(COL_EYE).align_x(iced::Center),
    ]
    .spacing(km::TOOL_GAP)
    .width(Fill)
    .align_y(iced::Center);
    // The movable columns, in the chosen order.
    let mut cells: Vec<(LayerSortCol, Element<'a, Message>)> = vec![
        (
            LayerSortCol::On,
            container(svg_btn(vis_svg, Message::Layer(LayerMsg::ToggleVisible(lname.clone()))))
                .width(w(LayerSortCol::On))
                .align_x(iced::Center)
                .into(),
        ),
        (
            LayerSortCol::Freeze,
            container(svg_btn(frz_svg, Message::Layer(LayerMsg::ToggleFreeze(lname.clone()))))
                .width(w(LayerSortCol::Freeze))
                .align_x(iced::Center)
                .into(),
        ),
        (
            LayerSortCol::Lock,
            container(svg_btn(lck_svg, Message::Layer(LayerMsg::ToggleLock(lname.clone()))))
                .width(w(LayerSortCol::Lock))
                .align_x(iced::Center)
                .into(),
        ),
        (
            LayerSortCol::Plot,
            container(plot_btn)
                .width(w(LayerSortCol::Plot))
                .align_x(iced::Center)
                .into(),
        ),
        (LayerSortCol::Color, color_cell),
        (LayerSortCol::Linetype, lt_cell),
        (LayerSortCol::Lineweight, lw_cell),
        (LayerSortCol::Transparency, trans_cell.into()),
        (
            LayerSortCol::PlotStyle,
            plot_style_cell(layer, plot_styles, is_anchor, w(LayerSortCol::PlotStyle)),
        ),
        (LayerSortCol::Description, desc_cell.into()),
        (LayerSortCol::Objects, objects_cell),
    ];
    // Per-viewport freeze columns
    let mut vp_groups: Vec<Element<'a, Message>> = Vec::new();
    for (vp_idx, vp_col) in vp_cols.iter().enumerate() {
        if active_vp.is_some_and(|h| h != vp_col.handle) {
            continue;
        }
        let is_vp_frozen = layer.vp_frozen.get(vp_idx).copied().unwrap_or(false);
        let vp_frz_svg = crate::ui::icons::layer_vp_freeze(is_vp_frozen);
        // The viewport's colour for this layer: its override, else the layer's.
        let vp_color = layer.vp_colors.get(vp_idx).copied().flatten();
        let shown = vp_color.unwrap_or(layer.color);
        let vp_color_btn = button(crate::ui::color_select::swatch(iced_color_from_acad(
            &shown,
        )))
        .on_press(Message::ColorWindow(ColorWindowMsg::OpenColorWindow(
            crate::ui::messages::ColorPickTarget::LayerViewport(lname.clone(), vp_col.handle),
            shown,
        )))
        .focusable(false)
        .padding(km::LINE * 2.0)
        .style(button::text);
        let exceptions = layer
            .vp_exceptions
            .get(vp_idx)
            .map_or(&[][..], Vec::as_slice);
        let mut group = row![
            container(marked(
                svg_btn(
                    vp_frz_svg,
                    Message::Layer(LayerMsg::ToggleVpFreeze(lname.clone(), vp_idx)),
                ),
                exceptions,
                &[Exception::Frozen],
            ))
            .width(Length::Fixed(COL_ICON))
            .align_x(iced::Center),
            container(marked(
                vp_color_btn,
                exceptions,
                colour_cell_shows(active_vp.is_some()),
            ))
            .width(Length::Fixed(COL_ICON))
            .align_x(iced::Center),
        ]
        .spacing(km::TOOL_GAP)
        .align_y(iced::Center);
        // In the active viewport: its linetype, lineweight and transparency
        // for the layer, the layer's own where it has no override.
        if active_vp.is_some() {
            let (n1, n2, n3) = (lname.clone(), lname.clone(), lname.clone());
            let lt = layer.vp_linetypes.get(vp_idx).cloned().flatten().unwrap_or_else(|| layer.linetype.clone());
            let names: Vec<String> = linetype_items
                .iter()
                .map(|i| i.name.clone())
                .filter(|n| !n.is_empty() && !n.eq_ignore_ascii_case("ByLayer") && !n.eq_ignore_ascii_case("ByBlock"))
                .collect();
            let lw = layer.vp_lineweights.get(vp_idx).copied().flatten().unwrap_or(layer.lineweight);
            let weights: Vec<LwItem> = lw_options()
                .into_iter()
                .filter(|i| !matches!(i.0, LineWeight::ByLayer | LineWeight::ByBlock))
                .collect();
            let tr = layer.vp_transparency.get(vp_idx).copied().flatten().unwrap_or(layer.transparency);
            let amounts: Vec<i32> = (0..=90).step_by(10).collect();
            group = group
                .push(marked(
                    crate::ui::dropdown_list::pick_list(Some(lt), names, |n: &String| n.clone())
                        .on_select(move |n| Message::Layer(LayerMsg::VpLinetypeSet(n1.clone(), vp_idx, n)))
                        .text_size(ui_text::UI)
                        .padding(kit::FIELD_PAD)
                        .width(Length::Fixed(VP_LINETYPE_W)),
                    exceptions,
                    &[Exception::Linetype],
                ))
                .push(marked(
                    crate::ui::dropdown_list::pick_list(Some(LwItem(lw)), weights, |i: &LwItem| i.to_string())
                        .on_select(move |i: LwItem| Message::Layer(LayerMsg::VpLineweightSet(n2.clone(), vp_idx, i.0)))
                        .text_size(ui_text::UI)
                        .padding(kit::FIELD_PAD)
                        .width(Length::Fixed(VP_LINEWEIGHT_W)),
                    exceptions,
                    &[Exception::Lineweight],
                ))
                .push(marked(
                    crate::ui::dropdown_list::pick_list(Some(tr), amounts, |v: &i32| v.to_string())
                        .on_select(move |v| Message::Layer(LayerMsg::VpTransparencySet(n3.clone(), vp_idx, v)))
                        .text_size(ui_text::UI)
                        .padding(kit::FIELD_PAD)
                        .width(Length::Fixed(VP_TRANSPARENCY_W)),
                    exceptions,
                    &[Exception::Transparency],
                ));
        }
        vp_groups.push(group.into());
    }
    // In an active viewport its overrides come right after the name, as the
    // header has them (#4055).
    if active_vp.is_some() {
        for group in vp_groups.drain(..) {
            row_content = row_content.push(group);
        }
    }
    for col in columns {
        if let Some(at) = cells.iter().position(|(c, _)| c == col) {
            let (_, cell) = cells.swap_remove(at);
            row_content = row_content.push(cell);
        }
    }
    for group in vp_groups {
        row_content = row_content.push(group);
    }

    row_content = row_content.push(iced::widget::Space::new().width(Fill));

    mouse_area(
        container(row_content)
            .style(move |theme: &Theme| container::Style {
                background: is_selected.then(|| Background::Color(chrome::row_selected(theme))),
                text_color: Some(chrome::text(theme)),
                ..Default::default()
            })
            .padding(Padding::ZERO.left(km::CELL_PAD_X).right(km::CELL_PAD_X))
            .height(Length::Fixed(ROW_H))
            .width(Fill),
    )
    .on_press(Message::Layer(LayerMsg::Select(lname)))
    .on_release(Message::Layer(LayerMsg::DragEnd))
    .into()
}

/// A table cell's field: plain text until hovered or typed in (#2610
/// mockup), then a field.
fn cell_field_style(theme: &Theme, status: text_input::Status) -> text_input::Style {
    let mut style = kit::field_style(theme, status);
    style.background = Background::Color(Color::TRANSPARENT);
    if matches!(
        status,
        text_input::Status::Active | text_input::Status::Disabled
    ) {
        style.border.color = Color::TRANSPARENT;
    }
    style
}

/// The tree's rename field, focused when a rename starts.
pub fn tree_rename_input_id() -> iced::widget::Id {
    iced::widget::Id::new("layer-tree-rename")
}

/// A tree line: flat, the chosen one in the selection colour, a light
/// hover.
fn tree_line_style(theme: &Theme, status: button::Status, chosen: bool) -> button::Style {
    let pair = if chosen {
        Some((chrome::row_selected(theme), chrome::text(theme)))
    } else if matches!(status, button::Status::Hovered) {
        Some((chrome::hover(theme), chrome::text(theme)))
    } else {
        None
    };
    button::Style {
        background: pair.map(|p| Background::Color(p.0)),
        text_color: pair.map_or(chrome::text(theme), |p| p.1),
        ..Default::default()
    }
}

/// A filter tree node's right-click menu: one level (#2610).
fn tree_menu(node: &TreeNode) -> Element<'static, Message> {
    let entry = |label: Cow<'static, str>, action: TreeAction| {
        Item::new(label, Message::Layer(LayerMsg::TreeAction(node.clone(), action)))
    };
    let mut items: Vec<Item> = Vec::new();
    match node {
        TreeNode::Filter(_) => {
            items.push(entry(t!("Edit…"), TreeAction::Edit));
            items.push(entry(t!("Rename"), TreeAction::Rename).shortcut("F2"));
            items.push(entry(t!("Delete"), TreeAction::Delete));
            items.push(Item::Separator);
        }
        TreeNode::Group(_) => {
            items.push(entry(t!("Rename"), TreeAction::Rename).shortcut("F2"));
            items.push(entry(
                crate::tr!("layer-groups", "delete").into(),
                TreeAction::Delete,
            ));
            items.push(Item::Separator);
        }
        TreeNode::Unused => {
            items.push(entry(t!("Delete with Purge…"), TreeAction::Purge));
            items.push(Item::Separator);
        }
        _ => {}
    }
    items.extend([
        entry(t!("Turn all on"), TreeAction::On),
        entry(t!("Turn all off"), TreeAction::Off),
        entry(t!("Freeze all"), TreeAction::Freeze),
        entry(t!("Thaw all"), TreeAction::Thaw),
        entry(t!("Lock all"), TreeAction::Lock),
        entry(t!("Unlock all"), TreeAction::Unlock),
    ]);
    menu::view(items)
}

/// A layer row's right-click menu, as in the mockup. One level: the groups
/// open under "Add to group", inside the menu, ticked where the layer is in
/// one; "New group" closes that list.
fn row_menu(name: &str, groups: &[(String, bool)], in_group: bool) -> Element<'static, Message> {
    let entry = |label: Cow<'static, str>, action: LayerMenuAction| {
        Item::new(label, Message::Layer(LayerMsg::Menu(name.to_string(), action)))
    };
    let mut items: Vec<Item> = vec![
        entry(t!("Set Current"), LayerMenuAction::SetCurrent),
        entry(t!("New"), LayerMenuAction::New),
        entry(t!("Rename"), LayerMenuAction::Rename).shortcut("F2"),
        entry(t!("Delete"), LayerMenuAction::Delete).shortcut("Del"),
        Item::Separator,
        entry(t!("Select Objects"), LayerMenuAction::SelectObjects),
        entry(t!("Filter objects..."), LayerMenuAction::FilterObjects),
        entry(t!("Merge selected layers here"), LayerMenuAction::MergeHere),
        entry(t!("Isolate Layer"), LayerMenuAction::Isolate),
        Item::Separator,
        entry(t!("Select All"), LayerMenuAction::SelectAll).shortcut(
            if cfg!(target_os = "macos") {
                "Cmd+A"
            } else {
                "Ctrl+A"
            },
        ),
        entry(t!("Invert Selection"), LayerMenuAction::InvertSelection),
        Item::Separator,
        Item::Heading(crate::tr!("layer-groups", "add-to")),
    ];
    // The groups, ticked where the layer is in one.
    for (group, ticked) in groups {
        items.push(
            entry(
                Cow::Owned(group.clone()),
                LayerMenuAction::AddToGroup(group.clone()),
            )
            .mark(Mark::Check(*ticked)),
        );
    }
    items.push(entry(
        crate::tr!("layer-groups", "new-group").into(),
        LayerMenuAction::NewGroup,
    ));
    if in_group {
        items.push(entry(
            crate::tr!("layer-groups", "remove").into(),
            LayerMenuAction::RemoveFromGroup,
        ));
    }
    menu::view(items)
}

// ── Display helpers ───────────────────────────────────────────────────────

/// The Plot Style cell: the layer's named style, a list of the drawing's
/// styles on the anchor row, or in a colour-dependent drawing the colour's
/// style, greyed. A dependent layer whose style differs from its reference's
/// is marked overridden.
fn plot_style_cell<'a>(
    layer: &'a Layer,
    plot_styles: Option<&'a [(String, Handle)]>,
    is_anchor: bool,
    width: Length,
) -> Element<'a, Message> {
    let Some(styles) = plot_styles else {
        let label = match layer.color {
            AcadColor::Index(index) => format!("Color_{index}"),
            _ => String::new(),
        };
        return kit::one_line(text(label))
            .size(ui_text::UI)
            .line_height(ui_line())
            .style(muted_style)
            .width(width)
            .into();
    };
    let current = styles
        .iter()
        .find(|(_, handle)| *handle == layer.plot_style_handle)
        .map_or("Normal", |(name, _)| name.as_str());
    let overridden = layer
        .xref_plot_style
        .as_deref()
        .is_some_and(|own| !own.eq_ignore_ascii_case(current));
    let cell: Element<'a, Message> = if is_anchor {
        let mut names: Vec<String> = styles.iter().map(|(name, _)| name.clone()).collect();
        if !names.iter().any(|name| name == "Normal") {
            names.insert(0, "Normal".to_string());
        }
        crate::ui::dropdown_list::pick_list(Some(current.to_string()), names, |name| name.clone())
            .on_select(|name: String| Message::Layer(LayerMsg::PlotStyleSet(name)))
            .text_size(ui_text::UI)
            .padding(kit::FIELD_PAD)
            .width(width)
            .into()
    } else {
        let label = if overridden {
            format!("{current} *")
        } else {
            current.to_string()
        };
        mouse_area(
            kit::one_line(text(label))
                .size(ui_text::UI)
                .line_height(ui_line())
                .width(width),
        )
        .on_press(Message::Layer(LayerMsg::SelectToEdit(layer.name.clone())))
        .into()
    };
    if overridden {
        crate::ui::kit::tooltip(
            cell,
            t!("Overridden in this drawing"),
            crate::ui::kit::TipPosition::Bottom,
        )
    } else {
        cell
    }
}

pub fn iced_color_from_acad(c: &AcadColor) -> Color {
    match c {
        AcadColor::Index(_) | AcadColor::Rgb { .. } => {
            crate::ui::properties::acad_color_display(*c).0
        }
        _ => Color::WHITE,
    }
}

// ── Column widths ─────────────────────────────────────────────────────────

// Name column width is user-adjustable via the header divider drag (#359);
// the app passes the current width into `view_window`.
const COL_ICON: f32 = 36.0;
const VP_LINETYPE_W: f32 = 110.0;
const VP_LINEWEIGHT_W: f32 = 84.0;
const VP_TRANSPARENCY_W: f32 = 56.0;

/// The width of a viewport's column group: VP Freeze and VP Color, and in
/// the active viewport also VP Linetype, VP Lineweight and VP Transparency.
fn vp_group_width(active: bool) -> f32 {
    let base = COL_ICON * 2.0 + km::TOOL_GAP;
    if active {
        base + VP_LINETYPE_W + VP_LINEWEIGHT_W + VP_TRANSPARENCY_W + km::TOOL_GAP * 3.0
    } else {
        base
    }
}
/// The narrowest a column can be dragged.
pub const COL_MIN_W: f32 = 24.0;

/// The width the table's rows need: the status and Name columns, the
/// eye, the `columns` shown and `viewports` viewport columns, with the
/// gaps and the row's side padding between and around them.
fn table_content_width(
    name_col_w: f32,
    widths: &HashMap<LayerSortCol, f32>,
    columns: &[LayerSortCol],
    viewports: usize,
) -> f32 {
    let gap = km::TOOL_GAP;
    let movable: f32 = columns
        .iter()
        .map(|col| gap + column_width(widths, *col))
        .sum();
    let vps = viewports as f32 * (gap + COL_ICON * 2.0 + gap);
    // The eye and the closing filler are cells of their own, so two gaps.
    km::CELL_PAD_X * 2.0 + COL_STATUS + gap + name_col_w + movable + vps + gap * 2.0 + COL_EYE
}

/// Width of column `col`: the user's, else its default.
pub fn column_width(widths: &HashMap<LayerSortCol, f32>, col: LayerSortCol) -> f32 {
    widths.get(&col).copied().unwrap_or_else(|| col.width())
}
const COL_COLOR: f32 = 90.0;
const COL_LT: f32 = 100.0;
const COL_LW: f32 = 80.0;
const COL_TRANS: f32 = 56.0;
const COL_PSTYLE: f32 = 90.0;
const COL_DESC: f32 = 200.0;
/// The filter tree beside the table.
const TREE_W: f32 = 210.0;
const COL_OBJECTS: f32 = 60.0;
/// The status column (current, used, empty).
const COL_STATUS: f32 = 36.0;
/// The eye button right after the layer name.
const COL_EYE: f32 = 30.0;
/// What goes on when the files are read.
#[derive(Clone, Debug)]
pub enum LayerFileJob {
    /// LAYERSTATE IMPORT: store the state.
    LayerStateImport,
    /// LAYTRANS <standards>: translate the layers named alike.
    TranslateSame,
    /// -LAYTRANS <standards> [FROM=TO …]: translate these pairs, or the
    /// layers named alike when there are none.
    TranslatePairs(Vec<Mapping>),
    /// -LAYTRANS LOAD <file> [<standards>]: translate the list.
    TranslateList,
    /// -LAYTRANS LIST <standards>: show the target layers.
    ListTargets,
    /// The Layer Translator window's standards file.
    WindowStandards,
    /// The Layer Translator window's mapping list.
    WindowMappings,
}

/// The files to read.
#[derive(Clone, Debug, Default)]
pub struct LayerFiles {
    /// A `.las` layer state.
    pub layer_state: Option<PathBuf>,
    /// A mapping list.
    pub mappings: Option<PathBuf>,
    /// A standards drawing.
    pub standards: Option<PathBuf>,
}

/// What the reads gave; each is `None` when that file was not asked for.
#[derive(Clone, Debug, Default)]
pub struct LayerFilesRead {
    pub layer_state: Option<Result<document::layer_state::LayerState, String>>,
    pub mappings: Option<Result<Vec<Mapping>, String>>,
    pub targets: Option<Result<Vec<TargetLayer>, String>>,
}

/// The end of a read: the drawing it was started for, the job, the files
/// and what they gave.
#[derive(Clone, Debug)]
pub struct LayerFileRead {
    pub tab_id: u64,
    pub generation: u64,
    pub job: LayerFileJob,
    pub files: LayerFiles,
    pub read: LayerFilesRead,
}

#[cfg(test)]
mod column_layout_tests {
    use super::*;

    /// #2180: columns hide, move, and come back from their saved names.
    #[test]
    fn columns_hide_move_and_round_trip() {
        set_column_layout_names(&[]);
        toggle_column(LayerSortCol::Plot);
        // Left past Lock, the column the header shows before it: the hidden
        // Plot between them keeps its place.
        move_column(LayerSortCol::Color, LayerSortCol::Lock);
        let names = column_layout_names();
        assert_eq!(names[..5], ["On", "Freeze", "Color", "Lock", "-Plot"]);
        // And right again past Lock.
        move_column(LayerSortCol::Color, LayerSortCol::Lock);
        let names = column_layout_names();
        assert_eq!(names[..5], ["On", "Freeze", "Lock", "Color", "-Plot"]);
        show_all_columns();
        assert!(column_layout().iter().all(|(_, shown)| *shown));
        set_column_layout_names(&["-Lock".into(), "Transparency".into(), "bogus".into()]);
        let layout = column_layout();
        assert_eq!(layout[0], (LayerSortCol::Lock, false));
        assert_eq!(layout[1], (LayerSortCol::Transparency, true));
        assert_eq!(layout.len(), COLUMNS.len());
    }
}

#[cfg(test)]
mod width_band_tests {
    use super::*;

    /// #2610: labelled buttons only when wide. #4770: every shown column
    /// stays, Plot included, however narrow the pallet.
    #[test]
    fn width_bands_and_columns() {
        assert_eq!(WidthBand::of(900.0), WidthBand::Wide);
        assert_eq!(WidthBand::of(600.0), WidthBand::Medium);
        assert_eq!(WidthBand::of(300.0), WidthBand::Narrow);
        let shown = shown_columns();
        assert!(shown.contains(&LayerSortCol::Plot) && shown.contains(&LayerSortCol::Description));
    }
}

#[cfg(test)]
mod more_menu_tests {
    use super::*;
    use iced_test::Simulator;

    /// The search box needs no "Advanced…" beside it: FILTER is one click
    /// away under New Filter, and the button sat higher than the others.
    #[test]
    fn no_advanced_button_beside_search() {
        for (width, search_open) in [(1400.0, false), (360.0, true)] {
            let panel = LayerPanel {
                search_open,
                ..LayerPanel::default()
            };
            let mut ui = Simulator::with_size(
                iced::Settings::default(),
                iced::Size::new(width, 600.0),
                panel.view_content(140.0, &HashMap::new(), width, None, None),
            );
            assert!(
                ui.find("Advanced…".to_string()).is_err(),
                "Advanced… still shown at width {width}"
            );
        }
    }

    /// #2610: the narrow pallet's "…" menu opens below the button at its own
    /// width; it had taken the button's ~30 px and showed no items.
    #[test]
    fn more_menu_opens_below_at_full_width() {
        let panel = LayerPanel {
            more_menu: true,
            ..LayerPanel::default()
        };
        let mut ui = Simulator::with_size(
            iced::Settings::default(),
            iced::Size::new(360.0, 600.0),
            panel.view_content(140.0, &HashMap::new(), 360.0, None, None),
        );
        for label in ["New Filter", "Layer States", "Import..."] {
            let bounds = ui
                .find(label.to_string())
                .unwrap_or_else(|_| panic!("{label:?} is not in the menu"))
                .visible_bounds()
                .unwrap_or_else(|| panic!("{label:?} is not visible"));
            assert!(bounds.width > 40.0, "{label:?} is squeezed: {bounds:?}");
            assert!(
                bounds.y > 24.0,
                "{label:?} is not below the toolbar: {bounds:?}"
            );
        }
    }
}

#[cfg(test)]
mod table_scroll_tests {
    use super::*;
    use iced_test::Simulator;

    #[test]
    fn tree_counts_and_selection_survive_a_sort_with_nested_references() {
        let mut panel = LayerPanel::default();
        panel.layers = ["Z", "Plan|WALLS", "PLAN|Nested|Door", "A", "Site|Axes"]
            .map(|name| Layer::new(name, AcadColor::Index(7)))
            .into();
        panel.selected = Some(2);
        panel.selected_multi = vec![1, 2];
        panel.refresh_sort();
        assert_eq!(panel.layers[panel.selected.unwrap()].name, "PLAN|Nested|Door");
        let owners = panel.xref_counts();
        assert_eq!(owners.len(), 2);
        assert_eq!(panel.tree_count(&TreeNode::Local, &owners), 2);
        for (name, count) in &owners {
            let node = TreeNode::Xref(name.clone());
            assert_eq!(panel.node_layers(&node).len(), *count);
            assert_eq!(panel.tree_count(&node, &owners), *count);
        }
        panel.view = TreeNode::Xref("plan".into());
        assert_eq!(panel.visible_indices().len(), 2);
        assert_eq!(panel.selected_names(), ["PLAN|Nested|Door", "Plan|WALLS"]);
        panel.invert = true;
        assert_eq!(panel.visible_indices().len(), 3);
    }

    #[test]
    fn only_rows_near_the_viewport_are_built_after_scrolling_and_filtering() {
        let mut panel = LayerPanel::default();
        panel.layers = (0..21_000)
            .map(|n| Layer::new(&format!("row-{n:05}"), AcadColor::Index(7)))
            .collect();
        panel.table_view = Some(crate::ui::list_keys::ListView {
            offset: ROW_H * 17_000.0,
            height: 300.0,
            content: ROW_H * panel.layers.len() as f32,
        });
        let widths = HashMap::new();
        let ui = |panel: &LayerPanel| {
            let mut view = Simulator::with_size(
                iced::Settings::default(),
                iced::Size::new(700.0, 400.0),
                panel.view_content(140.0, &widths, 700.0, None, None),
            );
            assert!(view.find("row-17000").is_ok());
            assert!(view.find("row-00000").is_err());
            assert!(view.find("row-19000").is_err());
        };
        ui(&panel);
        panel.select_shown(false);
        assert_eq!(panel.selected_multi.len(), 21_000);
        panel.select_shown(true);
        assert!(panel.selected_multi.is_empty() && panel.selected.is_none());
        panel.filter = "row-00003".into();
        panel.select_shown(false);
        assert_eq!(panel.selected_multi, [3]);
        assert_eq!(panel.selected, Some(3));
        let mut filtered = Simulator::with_size(
            iced::Settings::default(),
            iced::Size::new(700.0, 400.0),
            panel.view_content(140.0, &widths, 700.0, None, None),
        );
        assert!(
            filtered
                .find("row-00003")
                .unwrap()
                .visible_bounds()
                .is_some()
        );
        assert!(filtered.find("row-17000").is_err());
    }

    fn ui_at(width: f32, widths: &HashMap<LayerSortCol, f32>) -> Simulator<'static, Message> {
        let panel = Box::leak(Box::new(LayerPanel {
            layers: vec![Layer::new("0", AcadColor::Index(7))],
            ..LayerPanel::default()
        }));
        Simulator::with_size(
            iced::Settings::default(),
            iced::Size::new(width, 400.0),
            panel.view_content(140.0, widths, width, None, None),
        )
    }

    /// Columns past the pallet's edge are laid out there and the table
    /// scrolls sideways to them. The table had measured as wide as the
    /// pallet, so there was nothing to scroll and they stayed cut off.
    #[test]
    fn columns_past_the_pallet_edge_scroll_sideways() {
        set_column_layout_names(&[]);
        let mut widths = HashMap::new();
        widths.insert(LayerSortCol::Description, 600.0);
        let mut ui = ui_at(500.0, &widths);
        let description = ui
            .find(LayerSortCol::Description.label().into_owned())
            .expect("the Description header is laid out");
        assert!(
            description.bounds().x > 500.0 && description.visible_bounds().is_none(),
            "it lies past the pallet's edge: {:?}",
            description.bounds()
        );
        // Over the header, which only the sideways scrollable takes.
        let name = ui
            .find(LayerSortCol::Name.label().into_owned())
            .expect("the Name header")
            .visible_bounds()
            .expect("Name is in view");
        ui.point_at(name.center());
        ui.simulate([iced::Event::Mouse(iced::mouse::Event::WheelScrolled {
            delta: iced::mouse::ScrollDelta::Pixels { x: -200.0, y: 0.0 },
        })]);
        let name_after = ui
            .find(LayerSortCol::Name.label().into_owned())
            .expect("the Name header")
            .visible_bounds();
        assert!(
            name_after.is_none(),
            "the table scrolls sideways, taking Name out at the left"
        );
    }

    /// #6055: a header dragged past others takes its column there; a plain
    /// click still sorts. Also with the table scrolled sideways, where the
    /// pointer and the headers have different origins.
    #[test]
    fn a_dragged_header_moves_its_column() {
        use iced::mouse::{Button, Event as Mouse};
        let widths = HashMap::new();
        let at = |ui: &mut Simulator<'static, Message>, col: LayerSortCol| {
            ui.find(col.label().into_owned())
                .expect("the header")
                .visible_bounds()
                .expect("in view")
                .center()
        };
        let mouse = |ui: &mut Simulator<'static, Message>, to: iced::Point, event: Mouse| {
            ui.point_at(to);
            ui.simulate([iced::Event::Mouse(event)]);
        };
        let layer_msgs = |ui: Simulator<'static, Message>| {
            ui.into_messages()
                .filter_map(|m| match m {
                    Message::Layer(m @ (LayerMsg::ColumnMove(..) | LayerMsg::Sort(_))) => Some(m),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        for scroll in [0.0, 150.0] {
            set_column_layout_names(&[]);
            let drag = |from: LayerSortCol, to: LayerSortCol, down: f32| {
                let mut ui = ui_at(700.0, &widths);
                if scroll > 0.0 {
                    let over = at(&mut ui, LayerSortCol::Color);
                    mouse(&mut ui, over, Mouse::WheelScrolled {
                        delta: iced::mouse::ScrollDelta::Pixels { x: -scroll, y: 0.0 },
                    });
                }
                let (a, b) = (at(&mut ui, from), at(&mut ui, to));
                let b = iced::Point::new(b.x, b.y + down);
                mouse(&mut ui, a, Mouse::ButtonPressed(Button::Left));
                mouse(&mut ui, b, Mouse::CursorMoved { position: b });
                mouse(&mut ui, b, Mouse::ButtonReleased(Button::Left));
                // A release over the header later is no click on it.
                mouse(&mut ui, a, Mouse::ButtonReleased(Button::Left));
                layer_msgs(ui)
            };
            use LayerSortCol::{Color, Linetype};
            let moved = drag(Color, Linetype, 0.0);
            assert!(matches!(moved[..], [LayerMsg::ColumnMove(Color, Linetype)]), "{moved:?}");
            let moved = drag(Linetype, Color, 10.0);
            assert!(matches!(moved[..], [LayerMsg::ColumnMove(Linetype, Color)]), "{moved:?}");
            assert!(drag(Color, Color, 10.0).is_empty(), "dropped on its own place");
            assert!(drag(Color, Linetype, 200.0).is_empty(), "dropped far below the header");

            let mut ui = ui_at(700.0, &widths);
            if scroll > 0.0 {
                let over = at(&mut ui, Color);
                mouse(&mut ui, over, Mouse::WheelScrolled {
                    delta: iced::mouse::ScrollDelta::Pixels { x: -scroll, y: 0.0 },
                });
            }
            let a = at(&mut ui, Color);
            let b = iced::Point::new(a.x + 1.0, a.y);
            mouse(&mut ui, a, Mouse::ButtonPressed(Button::Left));
            mouse(&mut ui, b, Mouse::CursorMoved { position: b });
            mouse(&mut ui, b, Mouse::ButtonReleased(Button::Left));
            let clicked = layer_msgs(ui);
            assert!(matches!(clicked[..], [LayerMsg::Sort(Color)]), "{clicked:?}");
        }
    }

    /// The worked-out width covers every cell of a row.
    #[test]
    fn the_table_is_as_wide_as_its_columns() {
        let mut widths = HashMap::new();
        widths.insert(LayerSortCol::Description, 600.0);
        let columns = [LayerSortCol::On, LayerSortCol::Description];
        let w = table_content_width(140.0, &widths, &columns, 1);
        let gap = km::TOOL_GAP;
        let expected = km::CELL_PAD_X * 2.0
            + COL_STATUS
            + gap
            + 140.0
            + (gap + COL_ICON)
            + (gap + 600.0)
            + (gap + COL_ICON * 2.0 + gap)
            + gap * 2.0
            + COL_EYE;
        assert_eq!(w, expected);
    }
}

/// The Layer Properties Manager and the layer controls: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum LayerMsg {
    /// The table was scrolled or resized.
    TableScrolled(crate::ui::list_keys::ListView),
    /// The end of a read of LAYERSTATE IMPORT's or LAYTRANS's files.
    FileRead(Box<LayerFileRead>),
    /// Start dragging the Layer Manager's Name-column divider.
    NameColGrab,
    /// Start dragging the divider after a Layer Manager column.
    ColGrab(LayerSortCol),
    /// Show every Layer Manager column again (the header's right-click menu).
    ColumnsShowAll,
    /// Show or hide a Layer Manager column.
    ColumnToggle(LayerSortCol),
    /// Move a Layer Manager column past the column the header shows next to
    /// it (the second).
    ColumnMove(
        LayerSortCol,
        LayerSortCol,
    ),
    ToggleVisible(String),
    ToggleLock(String),
    ToggleFreeze(String),
    TogglePlot(String),
    /// Sort the Layer Manager table by a clicked column header.
    Sort(LayerSortCol),
    /// Toggle per-viewport freeze: (layer_name, vp_col_index)
    ToggleVpFreeze(String, usize),
    /// A layer's linetype, lineweight or transparency (percent) in one
    /// viewport: (layer name, viewport column, value).
    VpLinetypeSet(String, usize, String),
    VpLineweightSet(String, usize, LineWeight),
    VpTransparencySet(String, usize, i32),
    New,
    /// Show a node of the Layer manager's filter tree.
    Show(TreeNode),
    /// The Layer manager tree's rename field: typed, Enter, Esc.
    TreeRenameEdit(String),
    TreeRenameCommit,
    TreeRenameCancel,
    /// A tree node's eye: all its layers lit, or none of them.
    NodeEye(TreeNode),
    /// The search text as a new property filter (#2610 LM-22a).
    SaveSearch,
    /// The ribbon's layer list follows the chosen node, or lists them all.
    RibbonFollows(bool),
    /// The compact Layer manager toolbar's "…" menu open or closed.
    MoreMenu(bool),
    /// An item of that menu: close it, then do this.
    MoreRun(Box<Message>),
    /// The compact toolbar's search field open or closed.
    SearchOpen(bool),
    /// Pressed rows released somewhere that takes no drop.
    DragEnd,
    /// The dragged rows are over this group (`None`: off it).
    DragOver(Option<String>),
    /// The dragged rows dropped onto this group.
    Drop(String),
    /// Open or close a section of the Layer manager's filter tree.
    TreeSection(TreeSection),
    /// Show the layers the node leaves out instead.
    Invert(bool),
    /// Turn a layer's eye on or off: its objects highlighted in the drawing.
    Eye(String),
    /// Open FILTER over the layers: a new filter from the search text
    /// (`None`), or the LAYERFILTER filter named.
    FilterEdit(Option<String>),
    /// A filter tree node's right-click menu.
    TreeAction(
        TreeNode,
        TreeAction,
    ),
    /// A new layer, frozen in every layout viewport.
    NewVpFrozen,
    /// A layer row's right-click menu: (the row's layer, what to do).
    Menu(String, LayerMenuAction),
    Delete,
    /// Confirm deleting a non-empty layer (erases its objects too).
    DeleteConfirm,
    SetCurrent,
    Select(String),
    /// A press on the linetype or lineweight of a row that does not show
    /// its fields: the row shows them and a selection it is part of stays,
    /// so the value picked there goes to every selected layer (#236).
    SelectToEdit(String),
    RenameStart(String),
    RenameEdit(String),
    ColorPickerToggle(String),
    ColorMorePalette,
    ColorSet(document::types::Color),
    LinetypeSet(String),
    LineweightSet(LineWeight),
    /// Give the selected layers a named plot style.
    PlotStyleSet(String),
    /// Typing in a layer's transparency field: (layer name, text).
    TransparencyEdit(String, String),
    /// Enter in the transparency field applies the typed value.
    TransparencyCommit,
    /// Typing in a layer's description: (layer name, text).
    DescriptionEdit(String, String),
    DescriptionCommit,
    /// The widget focused after a click while a description is being typed.
    DescriptionFocus(Option<iced::advanced::widget::Id>),
    /// The widget focused after a click while a transparency is being typed.
    TransparencyFocus(Option<iced::advanced::widget::Id>),
    RenameCommit,
    /// The widget focused after a click while a layer rename is open.
    RenameFocus(Option<iced::advanced::widget::Id>),
    /// Live text of the Layer Manager's search box (#343).
    ManagerFilterChanged(String),
    /// A new layer group from the selected layers.
    GroupNew,
    /// Add the selected layers to this group.
    GroupAdd(String),
    /// Take the selected layers out of the shown group.
    GroupRemove,
    /// Delete the shown group (its layers stay).
    GroupDelete,
}
