// Ribbon — tab bar + 3-row tool area.
//
// Button sizes:
//   LargeTool / LargeDropdown  — full ribbon height (3 rows), icon + label [+ ▾]
//   MediumTool / MediumDropdown — half that height, 24 px icon, label optional
//   Tool / Dropdown            — 1-row height, icon only [+ ▾ on right]
//
// Small items within a group are collected into columns of 3 rows, medium
// ones into columns of 2.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;

use rustc_hash::FxHashMap as HashMap;

use document::types::{Color as AcadColor, LineWeight};
use iced::widget::{button, column, container, mouse_area, row, text, Space};
use iced::{Background, Border, Color, Element, Fill, Length, Padding, Theme};

use crate::modules::{CadModule, IconKind, RibbonGroup, RibbonItem, ToolDef};
use crate::ui::message::Message;
use crate::ui::properties::{
    acad_color_display, linetype_display_name, lw_options, LinetypeItem, LwItem,
};

mod draw_panel;
pub mod native;
mod user_panel;
mod user_tabs;
pub use widgets::{command_help, tool_tip};
pub use user_panel::{command_verb, tab_module_id, tool_label, PanelPick};
pub use user_tabs::tab_module_of;
pub mod widgets;
#[cfg(test)]
mod main_cui_tests;
pub mod extras;
mod color_dropdown;
mod context_tools;
mod visibility_panel;
pub use context_tools::{
    pdf_underlay_tools, point_cloud_tools, table_cell_alignments, table_cell_tools, xref_tools,
    UnderlayContext,
};
pub use widgets::{
    history_base, set_disabled_tools, tool_enabled, REDO_HISTORY_ID, UNDO_HISTORY_ID,
};
use widgets::{StyleContext, *};
mod app_menu;
mod collapse;
mod floating;
mod keytips;
pub use keytips::menu_title_anchor;
pub use keytips::text_width;
mod layout;
pub(crate) mod locate;
mod minimize;
mod panel_frame;
mod preview;
pub mod plugin_tools;
pub mod qat;
mod ribbon_menu;
mod search;
mod stretch_column;
pub mod hatch_tab;
pub mod image_tab;
pub mod layout_tab;
pub mod text_editor;
mod wheel;
use crate::t;
use crate::ui::messages::HistoryMsg;
use crate::ui::messages::PanelsMsg;
use crate::ui::style::{chrome, ribbon_metrics as metrics, text as ui_text};
use crate::ui::user_commands::UserCommand;
use crate::ui::window::layers::LayerMsg;
use crate::ui::wrap_bar::{CenterSpan, PosReport, WrapBar, WrapFlow};
pub use app_menu::{works_without_drawing, APP_MENU_ID};
pub use collapse::CollapseMode;
use collapse::{CollapsePanels, Panel};
pub use draw_panel::SlideOutMsg;
pub use floating::FloatMsg;
pub use keytips::{
    active as keytips_active, clear_alt_alone as keytip_clear_alt_alone,
    key_pressed as keytip_key_pressed, key_released as keytip_key_released,
    note_command_finished as keytip_note_command_finished,
    note_focus_changed as keytip_note_focus_changed, pointer_pressed as keytip_pointer_pressed,
    KeyTipInput, KeyTipStep,
};
pub use layout::CustomPanel;
pub use layout::{
    default_qat, FloatingPanel, MinimizePref, QatBuiltin, QatItem, QatPosition, RibbonLayout,
    RibbonMinimize,
};
pub use minimize::{MinimizeMsg, Opener};
pub use qat::{list_source as qat_list_source, toolbar_list_id, workspace_actions, QAT_SWITCH_ID};
pub use qat::{QatMsg, QatOutcome};
pub use ribbon_menu::{MenuTarget, RibbonMenuMsg, Submenu};
pub use search::{results_scroll_id, SearchMsg, SearchOutcome, SEARCH_INPUT_ID};

fn hash_tool_layout(tool: &ToolDef, hasher: &mut impl Hasher) {
    tool.id.hash(hasher);
    crate::ui::popup::view_direction_popup::tool_label(tool.id, tool.label).as_ref().hash(hasher);
}

fn hash_item_layout(item: &RibbonItem, hasher: &mut impl Hasher) {
    match item {
        RibbonItem::Tool(tool) => {
            0u8.hash(hasher);
            hash_tool_layout(tool, hasher);
        }
        RibbonItem::LabeledTool(tool) => {
            1u8.hash(hasher);
            hash_tool_layout(tool, hasher);
        }
        RibbonItem::LargeTool(tool) => {
            2u8.hash(hasher);
            hash_tool_layout(tool, hasher);
        }
        RibbonItem::Dropdown { id, items, .. } => {
            3u8.hash(hasher);
            id.hash(hasher);
            items.len().hash(hasher);
            for (command, label, _) in items {
                command.hash(hasher);
                t!(*label).as_ref().hash(hasher);
            }
        }
        RibbonItem::LabeledDropdown {
            id, label, items, ..
        } => {
            4u8.hash(hasher);
            id.hash(hasher);
            t!(*label).as_ref().hash(hasher);
            items.len().hash(hasher);
            for (command, item_label, _) in items {
                command.hash(hasher);
                t!(*item_label).as_ref().hash(hasher);
            }
        }
        RibbonItem::LargeDropdown {
            id, label, items, ..
        } => {
            5u8.hash(hasher);
            id.hash(hasher);
            t!(*label).as_ref().hash(hasher);
            items.len().hash(hasher);
            for (command, item_label, _) in items {
                command.hash(hasher);
                t!(*item_label).as_ref().hash(hasher);
            }
        }
        RibbonItem::ToolGrid { columns } => {
            6u8.hash(hasher);
            columns.len().hash(hasher);
            for column in columns {
                column.len().hash(hasher);
                for tool in column {
                    hash_tool_layout(tool, hasher);
                }
            }
        }
        RibbonItem::LayerComboGroup { row2, row3 } => {
            7u8.hash(hasher);
            row2.len().hash(hasher);
            row3.len().hash(hasher);
            for tool in row2.iter().chain(row3) {
                hash_tool_layout(tool, hasher);
            }
        }
        RibbonItem::PropertiesGroup { match_prop } => {
            8u8.hash(hasher);
            hash_tool_layout(match_prop, hasher);
        }
        RibbonItem::StyleComboGroup {
            style_key,
            combo_id,
            rows,
            ..
        } => {
            9u8.hash(hasher);
            format!("{style_key:?}").hash(hasher);
            combo_id.hash(hasher);
            for row in rows {
                row.len().hash(hasher);
                for tool in row {
                    hash_tool_layout(tool, hasher);
                }
            }
        }
        RibbonItem::MediumTool { tool, show_label } => {
            10u8.hash(hasher);
            show_label.hash(hasher);
            hash_tool_layout(tool, hasher);
        }
        RibbonItem::MediumDropdown {
            id,
            label,
            items,
            show_label,
            ..
        } => {
            11u8.hash(hasher);
            show_label.hash(hasher);
            id.hash(hasher);
            t!(*label).as_ref().hash(hasher);
            items.len().hash(hasher);
            for (command, item_label, _) in items {
                command.hash(hasher);
                t!(*item_label).as_ref().hash(hasher);
            }
        }
    }
}

fn panel_measure_key(
    groups: &[&RibbonGroup],
    last_cmd: &HashMap<&'static str, &'static str>,
    style_ctx: &StyleContext<'_>,
    visibility: Option<&crate::ui::window::block_visibility::RibbonContext>,
) -> u64 {
    // Panel titles and labels are measured translated, so a language switch
    // has to measure them again.
    panel_measure_key_at(
        (
            crate::sys::ui_font::generation(),
            crate::i18n::language_generation(),
        ),
        groups,
        last_cmd,
        style_ctx,
        visibility,
    )
}

/// [`panel_measure_key`] under the given font and language generations.
fn panel_measure_key_at(
    generations: (u32, u64),
    groups: &[&RibbonGroup],
    last_cmd: &HashMap<&'static str, &'static str>,
    style_ctx: &StyleContext<'_>,
    visibility: Option<&crate::ui::window::block_visibility::RibbonContext>,
) -> u64 {
    let mut hasher = rustc_hash::FxHasher::default();
    generations.hash(&mut hasher);
    groups.len().hash(&mut hasher);
    for group in groups {
        group.title.hash(&mut hasher);
        group.tools.len().hash(&mut hasher);
        for item in &group.tools {
            hash_item_layout(item, &mut hasher);
        }
    }
    // Order-independent fold (wrapping add commutes): same set folds equal
    // whatever the map's iteration order, without allocating/sorting a Vec
    // of the whole command map per frame.
    last_cmd.len().hash(&mut hasher);
    let mut combined: u64 = 0;
    for (id, command) in last_cmd.iter() {
        let mut entry = rustc_hash::FxHasher::default();
        id.hash(&mut entry);
        command.hash(&mut entry);
        combined = combined.wrapping_add(entry.finish());
    }
    combined.hash(&mut hasher);
    for (names, active) in [
        (
            style_ctx.text_style_names,
            style_ctx.shown_for(crate::modules::StyleKey::TextStyle),
        ),
        (
            style_ctx.dim_style_names,
            style_ctx.shown_for(crate::modules::StyleKey::DimStyle),
        ),
        (
            style_ctx.mleader_style_names,
            style_ctx.shown_for(crate::modules::StyleKey::MLeaderStyle),
        ),
        (style_ctx.table_style_names, style_ctx.active_table_style),
    ] {
        names.hash(&mut hasher);
        active.hash(&mut hasher);
    }
    format!("{visibility:?}").hash(&mut hasher);
    hasher.finish()
}

/// The id the whole ribbon (with the Quick Access row below it) reports its
/// bounds under: floating panels snap to its bottom.
const RIBBON_ID: &str = "ribbon_whole";
/// The logo and the search box beside the tab row's quick-access and tabs
/// block, which report their widths so the tabs center in the whole row.
const TAB_ROW_LOGO_ID: &str = "ribbon_tab_row_logo";
const TAB_ROW_SEARCH_ID: &str = "ribbon_tab_row_search";
const TITLE_START_ID: &str = "ribbon_title_bar_start";
/// The Quick Access Toolbar in the app's title bar, to measure its width.
const TITLE_QAT_ID: &str = "ribbon_title_bar_qat";
/// The gap between the tab row's blocks, and the tab row's right padding.
const TAB_ROW_GAP: f32 = 6.0;
const TAB_BAR_PAD_RIGHT: f32 = 6.0;

/// The id the tool area of the tab on show reports its bounds under.
const TOOL_AREA_ID: &str = "ribbon_tool_area";

/// The id the panel `title` of module `module_id` reports its place in the
/// ribbon row under.
fn row_panel_id(module_id: &str, title: &str) -> String {
    format!("rowpanel:{module_id}/{title}")
}

/// The id a floating panel reports its bounds under.
fn floating_id(key: &str) -> String {
    format!("float:{key}")
}

/// Height of a tab, and of the tab row it stands at the bottom of.
const TAB_H: f32 = metrics::TAB_H;
const TAB_ROW_H: f32 = metrics::TAB_ROW_H;
const TAB_TEXT_SIZE: f32 = crate::ui::style::text::UI_LARGE;
/// The list of a ribbon dropdown: a large icon and the name on each row,
/// the room around a row and the gap between its parts.
const DD_LABEL: f32 = 13.0;
const DD_PAD: Padding = Padding {
    top: 3.0,
    right: 10.0,
    bottom: 3.0,
    left: 6.0,
};
const DD_GAP: f32 = 6.0;
/// Width of the accent outline of a contextual tab: a hairline, one
/// physical pixel like every other line.
fn tab_outline_w() -> f32 {
    crate::ui::style::kit_metrics::line()
}

/// The contextual tab, which the tool area's accent line leaves a gap
/// under.
const CONTEXTUAL_TAB_ID: &str = "ribbon_contextual_tab";

/// `tab` with an accent line along its top and sides.
fn tab_outline(tab: Element<'_, Message>) -> Element<'_, Message> {
    let line = |width: Length, height: Length| {
        container(iced::widget::Space::new().width(width).height(height)).style(|theme: &Theme| {
            container::Style {
                background: Some(Background::Color(chrome::accent(theme))),
                ..Default::default()
            }
        })
    };
    iced::widget::stack![
        tab,
        container(line(Fill, Length::Fixed(tab_outline_w())))
            .width(Fill)
            .height(Fill)
            .align_top(Fill),
        container(line(Length::Fixed(tab_outline_w()), Fill))
            .width(Fill)
            .height(Fill)
            .align_left(Fill),
        container(line(Length::Fixed(tab_outline_w()), Fill))
            .width(Fill)
            .height(Fill)
            .align_right(Fill),
    ]
    .into()
}

/// The Start tab has no drawing context: a theme-aware shield fades a tab,
/// the minimize button or the tool area toward `colour` and takes their
/// clicks. The application menu and Quick Access stay outside it.
fn start_shield<'a>(colour: fn(&Theme) -> Color) -> Element<'a, Message> {
    let shield = mouse_area(
        container(iced::widget::Space::new())
            .width(Fill)
            .height(Fill)
            .style(move |theme: &Theme| container::Style {
                background: Some(Background::Color(colour(theme).scale_alpha(0.6))),
                ..Default::default()
            }),
    )
    .on_press(Message::Panels(PanelsMsg::CloseRibbonDropdown))
    .interaction(iced::mouse::Interaction::Idle);
    let shield = crate::ui::kit::tooltip_gap(
        shield,
        t!("Open or create a drawing to use ribbon commands.").into_owned(),
        iced::widget::tooltip::Position::Bottom,
        crate::ui::style::ribbon_metrics::TIP_GAP,
    );
    iced::widget::opaque(shield)
}

/// The height of the tool area, with or without panel titles.
fn panel_height(titles: bool) -> f32 {
    if titles {
        TOOL_BAR_H
    } else {
        TOOL_BAR_H_UNTITLED
    }
}

// ── Ribbon state ───────────────────────────────────────────────────────────

pub struct Ribbon {
    modules: Vec<Box<dyn CadModule>>,
    /// The menu bar's menus, from the customization in effect.
    pub menu_set: crate::ui::menu_bar::MenuSet,
    active: usize,
    active_tool: Option<String>,
    pub wireframe: bool,
    pub ortho_mode: bool,
    /// The ribbon is closed (Classic workspace): floating panels are the
    /// toolbars then and have no ribbon to return to.
    pub closed: bool,
    /// ViewCube (NAVVCUBE) visibility — drives the View Cube button highlight.
    pub show_viewcube: bool,
    /// The workspaces (name, title) the Quick Access Toolbar's workspace
    /// list offers, and the one in use.
    pub workspaces: Vec<crate::ui::cui::SwitchItem>,
    pub current_workspace: String,
    /// UCS icon (UCSICON) visibility — drives the UCS Icon button highlight.
    pub show_ucs_icon: bool,
    /// VPHIGHLIGHT: the hovered Model viewport is outlined.
    pub show_viewport_highlight: bool,
    /// Properties panel (PROPERTIES) visibility — drives the Properties button highlight.
    pub show_properties: bool,
    /// The Count palette is open (View › Palettes › Count).
    pub show_count_palette: bool,
    /// Sheet Set Manager palette shown (SSMSTATE).
    pub show_sheet_set: bool,
    /// Graphic Attributes panel visibility — drives its ribbon button highlight.
    pub show_graphic_attributes: bool,
    pub show_tool_palettes: bool,
    pub show_authoring_palettes: bool,
    /// Parameters Manager visibility — drives its ribbon button highlight.
    pub show_parameters_manager: bool,
    /// File tabs (FILETAB) visibility — drives the File Tabs button highlight.
    pub show_file_tabs: bool,
    /// The command line is hidden (COMMANDLINEHIDE), for the Quick Access
    /// User Interface menu; the app's state, mirrored after each update.
    pub command_line_hidden: bool,
    /// The widths the customization file sets for the Quick Access
    /// Toolbar's lists, in its order ([`Ribbon::set_qat_widths`]).
    qat_widths: Vec<(QatBuiltin, Option<u16>)>,
    /// How much of the width set beyond their own those lists give up where
    /// the title bar is short of room: 0 none, 1 all.
    qat_give: std::cell::Cell<f32>,
    /// The status bar is hidden (STATUSBAR 0), mirrored like the above.
    pub status_bar_hidden: bool,
    /// Layout tabs (LAYOUTTAB) visibility — drives the Layout Tabs button highlight.
    pub show_layout_tabs: bool,
    /// The floating Table Cell panel — drives the Cell Panel button highlight.
    pub show_table_cell_panel: bool,
    /// PICKSTYLE group selection of the drawing — drives the Group Selection
    /// button highlight.
    pub group_selection: bool,
    /// GROUPDISPLAYMODE 2 — drives the Group Bounding Box button highlight.
    pub group_box: bool,
    /// CCONSTRAINTFORM 1: new dimensional constraints are annotational —
    /// drives which of the two constraint mode buttons is lit.
    pub constraint_annotational: bool,
    /// Which palettes of [`widgets::PALETTE_COMMANDS`] show, set by the app.
    pub palettes_on: [bool; widgets::PALETTE_COMMANDS.len()],
    /// SURFACEASSOCIATIVITY, for its button on the Surface tab.
    pub surface_associativity: bool,
    pub open_dropdown: Option<String>,
    /// Title of the collapsed or minimized panel whose peek is open, if any.
    pub collapsed_open: Option<String>,
    last_cmd: HashMap<&'static str, &'static str>,
    /// The user's own panels in effect, from the customization file.
    user_panels: Vec<crate::ui::cui::ribbon::RibbonPanelDef>,
    /// The user's own tabs on the ribbon, each holding at least one panel.
    user_tabs: Vec<crate::ui::cui::ribbon::RibbonTabDef>,
    /// How each tab's panels give way in a narrow row (see `user_tabs`).
    collapses: Collapses,
    /// Changes with every new set of user panels: their measured widths
    /// are kept until it does.
    user_generation: u64,
    /// The texts of the user's panels handed out as `'static`, each once
    /// for the whole run (see `user_panel`).
    user_names: std::cell::RefCell<std::collections::HashMap<String, &'static str>>,
    /// The split buttons whose face stays their first tool.
    no_follow: std::cell::RefCell<std::collections::HashSet<&'static str>>,
    /// The lists on the user's panels, with their id in the customization:
    /// one that shows a drawing setting follows it as OCS's own list does.
    list_ids: std::cell::RefCell<std::collections::HashMap<&'static str, &'static str>>,
    /// The items a split button's list draws a line above, by their place
    /// in it; only the lists that have such lines.
    list_breaks: std::cell::RefCell<std::collections::HashMap<&'static str, Vec<usize>>>,
    /// The states (DIESEL) of the user's toggle buttons, each once; a
    /// toggle's id carries its state's place here.
    toggle_states: std::cell::RefCell<Vec<String>>,
    /// Which of `toggle_states` gave `!.` (on), by place.
    toggles_on: Vec<bool>,
    /// The user's panels as the ribbon draws them, with their tab's id.
    user_built: Vec<(&'static str, user_panel::Built)>,
    /// The key tips the customization gives the tabs that come with OCS,
    /// their panels and buttons, by (scope, target) (`keytips::cui_codes`).
    shipped_codes: CodeMap,
    /// The tabs that come with OCS as the customization holds them, in its
    /// order (see `user_tabs::read_shipped_tabs`).
    shipped_cui: Vec<crate::ui::cui::ribbon::RibbonTabDef>,
    /// The tabs that come with OCS the user deleted, by alias.
    deleted_tabs: Vec<String>,
    /// The tabs shown only while each state holds (text being edited, table
    /// cells picked, a block open), by module id.
    context_tabs: Vec<(crate::ui::cui::ribbon::ContextRule, Vec<&'static str>)>,
    /// Layer displayed for the selection, or the creation default when empty.
    pub active_layer: String,
    /// Drawing creation default; selection changes must not move its tick.
    current_layer: String,
    pub layer_infos: Vec<LayerInfo>,
    /// Live filter for the layer dropdown's search box (#343). Cleared on
    /// close so the next open starts unfiltered.
    layer_filter: String,
    layer_matches: Vec<usize>,
    layer_list_offset: f32,
    layer_initial_row: Option<usize>,
    /// The drawing's saved layer states, restored from the layer dropdown.
    pub layer_states: Vec<String>,
    /// Active object color — ACI / ByLayer / ByBlock; `None` while the selected
    /// objects differ (shown as *VARIES*).
    pub active_color: Option<AcadColor>,
    /// Colour-book identity (`BOOK$NAME`) of a colour picked from a colour
    /// book, with the colour it was picked as; see `active_color_name`.
    pub active_color_book: Option<(AcadColor, String)>,
    /// Active linetype override ("ByLayer", "Continuous", …), or *VARIES*.
    pub active_linetype: String,
    /// Active lineweight; `None` while the selected objects differ.
    pub active_lineweight: Option<LineWeight>,
    /// Transparency of the selected objects or of new ones ("ByLayer", "50"),
    /// or *VARIES*.
    pub transparency: String,
    /// Their plot style with the ones to choose from (none in a drawing that
    /// plots by colour), or *VARIES*.
    pub plot_style: (String, Vec<String>),
    /// Linetypes loaded from the current document (with ASCII art).
    pub available_linetypes: Vec<LinetypeItem>,
    /// Whether the full ACI palette is expanded inside the color picker overlay.
    pub prop_color_palette_open: bool,
    // ── Style selector state ──────────────────────────────────────────────
    pub text_style_names: Vec<String>,
    pub active_text_style: String,
    pub dim_style_names: Vec<String>,
    pub active_dim_style: String,
    pub mleader_style_names: Vec<String>,
    pub active_mleader_style: String,
    /// The style of the selected objects, when all are of one kind that has
    /// one: its list shows it.
    pub property_style_selection: Option<(crate::modules::StyleKey, String)>,
    pub table_style_names: Vec<String>,
    pub active_table_style: String,
    /// Measured tab-bar height (28 on one row, 56 when tabs wrap). Written by
    /// the `WrapBar` widget during layout, read when anchoring dropdowns.
    tab_bar_h: Arc<AtomicU32>,
    /// The room the logo and the search box take beside the tab row's
    /// quick-access and tabs block, written while the row is laid out.
    tab_span: CenterSpan,
    /// The width the quick-access and tabs block needs on one row (`f32`
    /// bits), as last laid out; 0 before the first layout. The search box
    /// collapses when the row cannot also hold it.
    tab_flow_natural: Arc<AtomicU32>,
    /// The search box ends the tab row (no menu row), as last viewed.
    search_in_tab_row: AtomicBool,
    /// The width the title bar's logo and Quick Access Toolbar took (`f32`
    /// bits), as last laid out; NaN before the first layout.
    title_start_w: Arc<AtomicU32>,
    /// The start's width the name was last placed for (`f32` bits).
    title_start_used: AtomicU32,
    /// The width the Quick Access Toolbar takes in the title bar, its gap
    /// included (`f32` bits): 0 while it shows elsewhere, NaN before the
    /// first layout. The pull-down menus go beside it only if both fit.
    title_qat_w: Arc<AtomicU32>,
    /// Each Quick Access item's width in the title bar (`f32` bits), as last
    /// laid out; NaN for one never laid out there.
    qat_item_w: std::cell::RefCell<Vec<Arc<AtomicU32>>>,
    /// The toolbar in the title bar has no room for all its items: how many
    /// it shows, and the undo and redo counts the rest are drawn with in
    /// the customize menu.
    title_qat_overflow: std::cell::RefCell<Option<(usize, usize, usize)>>,
    /// The Quick Access Toolbar's lists the app fills from the drawing
    /// (views, UCSs, scales, visual and plot styles), set before each view.
    qat_lists: std::cell::RefCell<Vec<(crate::ui::toolbars::controls::ListControl, bool)>>,
    /// The app draws the main window's title bar, which holds the logo, the
    /// Quick Access Toolbar and the search box; the tab row holds the tabs.
    in_title_bar: bool,
    /// Whether the last view showed the search box as its magnifier
    /// (`narrow`), to see when the layout since has changed that.
    narrow_shown: AtomicBool,
    /// Measured tool-area height (TOOL_BAR_H at full density, shorter once every
    /// panel is collapsed). Written by `CollapsePanels`, read when anchoring
    /// dropdowns below the ribbon.
    tool_bar_h: Arc<AtomicU32>,
    /// Panel density: `Auto` sizes the panels to the window; tests pin one.
    collapse_mode: CollapseMode,
    /// Hidden tabs and panels, panel order and the like (persisted).
    layout: RibbonLayout,
    /// The right-click menu, while open.
    menu: Option<ribbon_menu::MenuState>,
    /// Popups of the minimized ribbon.
    min: minimize::MinState,
    /// Where the pointer is, for closing a slide-out.
    slide: draw_panel::SlideState,
    /// A list opened from inside the open slide-out (a layer or style
    /// list): it shows over the slide-out, which stays open.
    slide_list: Option<String>,
    /// The command search.
    search: search::SearchState,
    /// The window size, for the search box and its results.
    win_w: f32,
    win_h: f32,
    /// Set by `CollapsePanels` when the tool row is tight; the minimize
    /// button hides then to give the cramped tab row its space back.
    collapse_tight: Arc<AtomicBool>,
    /// The selected PDF underlay's switches while only underlays are selected.
    underlay_ctx: Option<UnderlayContext>,
    /// Only xrefs are selected.
    xref_ctx: bool,
    /// Only point clouds are selected: whether the first shows its crops.
    point_cloud_ctx: Option<bool>,
    /// A block editor session is open: the tab that was active before the
    /// Block Editor tab took over.
    block_editing: Option<usize>,
    /// While table cells are picked: the tab that was active before the
    /// Table Cell tab came up.
    table_cell_open: Option<usize>,
    /// The tab shown before the Text Editor tab opened, while a multiline
    /// text is edited.
    text_editor_open: Option<usize>,
    /// The tab shown before the Hatch tab opened, while a hatch is made or
    /// edited.
    hatch_open: Option<usize>,
    /// The tab shown before the Image tab opened, while only raster images
    /// are selected.
    image_open: Option<usize>,
    /// The tab on show before POWERDIM's came up.
    power_dim_open: Option<usize>,
    /// The tab shown before the Layout tab opened, while a layout is current.
    layout_open: Option<usize>,
    /// Plugin tabs (API v27) shown only while the selection matches them.
    plugin_contextual: rustc_hash::FxHashSet<&'static str>,
    /// The tabs that come with OCS the current workspace shows, when it
    /// lists them (`None`: all). Apart from the tabs the user hid, and
    /// never saved: the workspace sets it each time it becomes current.
    workspace_tabs: Option<Vec<String>>,
    /// Tabs (by module) the user showed that the workspace does not list,
    /// until they are in it (see [`Ribbon::take_added_tabs`]).
    added_tabs: Vec<String>,
    /// The plugin contextual tabs the selection matches now, and the tab
    /// that was active before the first of them showed.
    plugin_context_on: rustc_hash::FxHashSet<&'static str>,
    plugin_context_prev: Option<usize>,
    /// The loaded plugins' tools, for the Customize window.
    plugin_tools: Vec<plugin_tools::PluginBox>,
    block_testing: Option<usize>,
    /// XDWGFADECTL as the Reference slide-out shows it (negative = off).
    pub xref_fade: i32,
    /// Annotate > Text: the find box, the text height box (TEXTSIZE while it
    /// is not being typed in) and TEXTLAYER (empty: the current layer).
    pub text_find: String,
    pub text_height: String,
    pub text_height_editing: bool,
    pub text_layer: String,
    /// Annotate > Dimensions: DIMLAYER (empty: the current layer).
    pub dim_layer: String,
    /// Annotate > Leaders: MLEADERLAYER (empty: the current layer).
    pub mleader_layer: String,
    /// Annotate > Centerlines: CENTERLAYER (empty: the current layer).
    pub center_layer: String,
    /// The mouse wheel's count toward the next tab.
    wheel: wheel::WheelState,
    /// Open key tips (Alt).
    keytips: Option<keytips::State>,
    /// What each Quick Access command item is, worked out once.
    qat_cache: qat::QatLooks,
    /// The floating panels' moves and extra tools.
    float_ui: floating::FloatUi,
}

const LAYER_ROW_HEIGHT: f32 = 26.0;
const LAYER_LIST_HEIGHT: f32 = 420.0;

/// Per-layer display data shown in the ribbon layer dropdown.
#[derive(Clone, Debug)]
pub struct LayerInfo {
    pub name: String,
    pub color: Color,
    /// The colour as the layer stores it (index, true colour or book colour).
    pub stored_color: AcadColor,
    pub visible: bool,
    pub frozen: bool,
    pub locked: bool,
    /// Layout with an active viewport: (its Layer Manager column, frozen there).
    pub vp_frozen: Option<(usize, bool)>,
}

/// The colour of layer `name` in the ribbon's layer list.
pub(super) fn layer_color(layers: &[LayerInfo], name: &str) -> Option<Color> {
    layers
        .iter()
        .find(|layer| layer.name == name)
        .map(|layer| layer.color)
}

/// Full-screen backdrop for an open ribbon dropdown: closes the dropdown when
/// the user clicks outside the panel. (Cursor motion leaking to the viewport
/// beneath is blocked in `on_viewport_move`, not here — iced 0.14's mouse_area
/// can only capture button presses, never CursorMoved. #227.)
fn dropdown_backdrop<'a>(positioned: Element<'a, Message>) -> Element<'a, Message> {
    mouse_area(positioned)
        .on_press(Message::Panels(PanelsMsg::CloseRibbonDropdown))
        .into()
}

/// Position a ribbon dropdown `panel` in a full-window container just below its
/// widget, growing left or right per `align_right` (see [`Ribbon::dd_anchor`]).
fn position_ribbon_dropdown<'a>(
    panel: Element<'a, Message>,
    align_right: bool,
    h_pad: f32,
    top: f32,
) -> Element<'a, Message> {
    let pad = Padding {
        top,
        bottom: 0.0,
        left: if align_right { 0.0 } else { h_pad },
        right: if align_right { h_pad } else { 0.0 },
    };
    let c = container(panel)
        .align_top(Fill)
        .width(Fill)
        .height(Fill)
        .padding(pad);
    let c = if align_right {
        c.align_right(Fill)
    } else {
        c.align_left(Fill)
    };
    c.into()
}

use crate::ui::cui::ribbon::ContextRule;

/// By module id, then panel title: how the panel gives way.
type Collapses =
    std::collections::HashMap<String, std::collections::HashMap<String, crate::ui::cui::ribbon::Collapse>>;

/// Key tip codes by (scope, target), see `keytips::cui_codes`.
type CodeMap = HashMap<(String, String), String>;

impl Ribbon {
    /// What the colour list shows: the name and the swatch, which for ByLayer
    /// is the layer's colour and which *VARIES* does not have.
    fn color_label(
        active_color: Option<AcadColor>,
        layer_infos: &[LayerInfo],
        active_layer: &str,
    ) -> (String, Option<Color>) {
        let Some(color) = active_color else {
            return (crate::ui::properties::VARIES_LABEL.to_string(), None);
        };
        let swatch = layer_color(layer_infos, active_layer)
            .filter(|_| color == AcadColor::ByLayer)
            .unwrap_or_else(|| acad_color_display(color).0);
        (crate::ui::color_select::color_display_name(color), Some(swatch))
    }

    /// What the lineweight list shows.
    fn lineweight_label(active_lineweight: Option<LineWeight>) -> String {
        active_lineweight.map_or_else(
            || crate::ui::properties::VARIES_LABEL.to_string(),
            |lw| LwItem(lw).to_string(),
        )
    }

    /// The current layer's colour: what ByLayer looks like for new objects.
    pub fn active_layer_color(&self) -> Option<Color> {
        layer_color(&self.layer_infos, &self.active_layer)
    }

    /// The colour-book identity of the active colour, while the active colour
    /// is still the one picked from the book.
    pub fn active_color_name(&self) -> Option<String> {
        self.active_color_book
            .as_ref()
            .filter(|(color, _)| Some(*color) == self.active_color)
            .map(|(_, name)| name.clone())
    }

    /// The ribbon with the tabs that come with OCS only.
    pub fn new() -> Self {
        Self::with_modules(Vec::new())
    }

    /// The ribbon with the tabs of `main.cui`, then `modules`: the ones the
    /// host keeps in code (Layout) and those the loaded plugins contribute.
    pub fn with_modules(modules: Vec<Box<dyn CadModule>>) -> Self {
        let mut ribbon = Self::bare(modules);
        let main = crate::ui::cui::main_cui();
        ribbon.set_user_ribbon(&main.ribbon_tabs, &main.ribbon_panels, |_| true);
        ribbon.set_context_rules(&main.tab_rules);
        // The host's modules came first while the tabs were read: the first
        // tab comes up, not Layout's.
        ribbon.show_first_tab();
        ribbon
    }

    fn bare(modules: Vec<Box<dyn CadModule>>) -> Self {
        Self {
            modules,
            menu_set: Default::default(),
            active: 0,
            active_tool: None,
            wireframe: false,
            closed: false,
            ortho_mode: true,
            show_viewcube: true,
            workspaces: Vec::new(),
            current_workspace: String::new(),
            show_ucs_icon: true,
            show_viewport_highlight: true,
            show_properties: true,
            show_count_palette: false,
            show_sheet_set: false,
            show_graphic_attributes: false,
            show_tool_palettes: false,
            show_authoring_palettes: false,
            show_parameters_manager: false,
            show_file_tabs: true,
            command_line_hidden: false,
            qat_widths: Vec::new(),
            qat_give: std::cell::Cell::new(0.0),
            status_bar_hidden: false,
            show_layout_tabs: true,
            show_table_cell_panel: false,
            group_selection: true,
            group_box: true,
            constraint_annotational: false,
            palettes_on: [false; widgets::PALETTE_COMMANDS.len()],
            surface_associativity: true,
            open_dropdown: None,
            collapsed_open: None,
            last_cmd: HashMap::default(),
            user_panels: Vec::new(),
            user_tabs: Vec::new(),
            collapses: Default::default(),
            user_generation: 0,
            user_names: Default::default(),
            no_follow: Default::default(),
            list_ids: Default::default(),
            list_breaks: Default::default(),
            toggle_states: Default::default(),
            toggles_on: Vec::new(),
            user_built: Vec::new(),
            shipped_codes: CodeMap::default(),
            shipped_cui: Vec::new(),
            deleted_tabs: Vec::new(),
            context_tabs: Vec::new(),
            // Empty until a document is open — populated by sync_ribbon_layers.
            active_layer: String::new(),
            current_layer: String::new(),
            layer_infos: vec![],
            layer_filter: String::new(),
            layer_matches: Vec::new(),
            layer_list_offset: 0.0,
            layer_initial_row: None,
            layer_states: Vec::new(),
            active_color: Some(AcadColor::ByLayer),
            active_color_book: None,
            active_linetype: "ByLayer".to_string(),
            active_lineweight: Some(LineWeight::ByLayer),
            transparency: "ByLayer".to_string(),
            plot_style: ("ByColor".to_string(), Vec::new()),
            available_linetypes: vec![LinetypeItem {
                name: "Continuous".to_string(),
                art: String::new(),
            }],
            prop_color_palette_open: false,
            // Empty until a document is open — the Annotate style dropdowns
            // are populated from the active document by sync_ribbon_styles.
            text_style_names: vec![],
            active_text_style: String::new(),
            dim_style_names: vec![],
            active_dim_style: String::new(),
            mleader_style_names: vec![],
            active_mleader_style: String::new(),
            property_style_selection: None,
            table_style_names: vec![],
            active_table_style: String::new(),
            tab_bar_h: Arc::new(AtomicU32::new(TAB_ROW_H.to_bits())),
            tab_span: CenterSpan::default(),
            tab_flow_natural: Arc::new(AtomicU32::new(f32::NAN.to_bits())),
            search_in_tab_row: AtomicBool::new(true),
            // Tests choose the mode themselves (`set_in_title_bar`).
            in_title_bar: cfg!(not(test)) && crate::ui::title_bar::drawn(),
            title_start_w: Arc::new(AtomicU32::new(f32::NAN.to_bits())),
            title_start_used: AtomicU32::new(0f32.to_bits()),
            title_qat_w: Arc::new(AtomicU32::new(f32::NAN.to_bits())),
            qat_item_w: Default::default(),
            title_qat_overflow: Default::default(),
            qat_lists: Default::default(),
            narrow_shown: AtomicBool::new(false),
            tool_bar_h: Arc::new(AtomicU32::new(TOOL_BAR_H.to_bits())),
            collapse_mode: CollapseMode::default(),
            layout: RibbonLayout::default(),
            menu: None,
            min: minimize::MinState::default(),
            slide: draw_panel::SlideState::default(),
            slide_list: None,
            search: search::SearchState::default(),
            win_w: f32::INFINITY,
            win_h: f32::INFINITY,
            collapse_tight: Arc::new(AtomicBool::new(false)),
            underlay_ctx: None,
            xref_ctx: false,
            point_cloud_ctx: None,
            block_editing: None,
            table_cell_open: None,
            workspace_tabs: None,
            added_tabs: Vec::new(),
            text_editor_open: None,
            hatch_open: None,
            image_open: None,
            power_dim_open: None,
            layout_open: None,
            plugin_contextual: Default::default(),
            plugin_context_on: Default::default(),
            plugin_context_prev: None,
            plugin_tools: Vec::new(),
            block_testing: None,
            xref_fade: 70,
            text_find: String::new(),
            text_height: String::new(),
            text_height_editing: false,
            text_layer: String::new(),
            dim_layer: String::new(),
            center_layer: String::new(),
            wheel: wheel::WheelState::default(),
            mleader_layer: String::new(),
            keytips: None,
            qat_cache: qat::QatLooks::default(),
            float_ui: floating::FloatUi::default(),
        }
    }

    /// The tab row's height. Under the app's title bar the tabs need no room
    /// above them, which a system title bar asked for: the row is as high as
    /// a tab.
    pub(super) fn tab_row_h(&self) -> f32 {
        if self.in_title_bar {
            metrics::TAB_H
        } else {
            TAB_ROW_H
        }
    }

    /// Whether the app's title bar holds the logo, the Quick Access Toolbar
    /// and the search box (see [`Self::title_bar_start`]); set from
    /// `title_bar::drawn` when the ribbon is made.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn set_in_title_bar(&mut self, on: bool) {
        self.in_title_bar = on;
    }

    /// The window size changed.
    pub fn set_window_size(&mut self, (w, h): (f32, f32)) {
        // A wider window may show the peeked panel in full again.
        if w > self.win_w && self.layout.minimize == RibbonMinimize::Off {
            self.close_popup();
        }
        let was_narrow = self.narrow();
        self.win_w = w;
        self.win_h = h;
        self.layout.clamp_floating((w, h), Self::floating_size);
        self.search_resized(was_narrow);
    }

    /// Pin the tool panels to one density, so a test sees a known layout.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn set_collapse_mode(&mut self, mode: CollapseMode) {
        self.collapse_mode = mode;
    }

    /// Apply a saved layout. Persistence is handled by the caller via the
    /// consolidated app config (`save_config`).
    pub fn set_layout(&mut self, layout: RibbonLayout) {
        self.layout = layout;
        self.refresh_user_commands();
        // An item may repeat (each copy is drawn); stray separators go.
        self.layout.tidy_qat_separators();
        self.layout
            .clamp_floating((self.win_w, self.win_h), Self::floating_size);
        self.show_a_visible_tab();
    }

    /// The commands the user made.
    pub fn user_commands(&self) -> &[UserCommand] {
        &self.layout.user_commands
    }

    /// Change the user's commands and everything that shows them.
    pub fn set_user_commands(&mut self, commands: Vec<UserCommand>) {
        self.layout.user_commands = commands;
        self.refresh_user_commands();
    }

    /// The user's commands made known again to everything that shows a
    /// command by its name.
    fn refresh_user_commands(&mut self) {
        crate::ui::user_commands::publish(&self.layout.user_commands);
        self.forget_qat_looks();
    }

    /// The current layout (for saving into the app config).
    pub fn layout(&self) -> &RibbonLayout {
        &self.layout
    }

    /// Whether the ribbon shows its default layout: panel order, hidden tabs
    /// and panels, and panel titles.
    pub fn is_default_layout(&self) -> bool {
        self.layout.is_default(&self.modules)
            && crate::ui::cui::edit_ribbon::reordered_tabs(&self.shipped_cui).is_empty()
    }

    /// Center the tabs and panels, or keep them at the left edge.
    pub fn set_centered(&mut self, centered: bool) {
        self.layout.centered = centered;
    }

    /// Let the mouse wheel over the ribbon step through the tabs, or not.
    pub fn set_wheel_switches_tabs(&mut self, on: bool) {
        self.layout.wheel_switches_tabs = on;
        self.wheel = wheel::WheelState::default();
    }

    /// Play a command's preview in its tooltip, or show the text only.
    pub fn set_animated_tips(&mut self, on: bool) {
        self.layout.animated_tips = on;
    }

    /// Whether module `index` (with id `id`) has a tab on the tab row.
    fn tab_shows(&self, index: usize, id: &str) -> bool {
        !self.contextual_off(id) && !self.tab_hidden(index)
    }

    /// Whether tab `index` is left out of the tab row because the user hid
    /// it. The tab on show and the contextual tabs are never left out.
    fn tab_hidden(&self, index: usize) -> bool {
        index != self.active
            && self.modules.get(index).is_some_and(|module| {
                module.id() != "block_editor" && self.left_out(module.id())
            })
    }

    /// Whether tab `id` is left out: the user hid it, or the current
    /// workspace lists the tabs that come with OCS and not this one (a
    /// contextual tab or one of the user's is never left out that way).
    fn left_out(&self, id: &str) -> bool {
        // The Close panel of a tested block is on this one.
        if id == "draw" && self.block_testing.is_some() {
            return false;
        }
        self.layout.hidden_tabs.contains(id) || self.unlisted(id)
    }

    /// Whether the current workspace does not list tab `id`. One that lists
    /// none shows them all, but for those made for other workspaces.
    pub(super) fn unlisted(&self, id: &str) -> bool {
        match &self.workspace_tabs {
            None => native::is_workspace_tab(id),
            Some(tabs) => {
                !self.is_contextual(id)
                    && !user_tabs::is_user_tab(id)
                    && !tabs.iter().any(|tab| tab.eq_ignore_ascii_case(id))
            }
        }
    }

    /// The tabs that come with OCS the current workspace shows (`None`:
    /// all of them).
    pub fn set_workspace_tabs(&mut self, tabs: Option<Vec<String>>) {
        // A tab that comes with OCS is listed by its CUI ID (`rtDraw`); the
        // ribbon knows it by its module (`draw`).
        let tabs = tabs.map(|tabs| {
            tabs.into_iter()
                .map(|id| match native::tab_module(&id) {
                    Some(module) if self.modules.iter().any(|m| m.id() == module) => module,
                    _ => id,
                })
                .collect()
        });
        if self.workspace_tabs != tabs {
            self.workspace_tabs = tabs;
            self.show_a_visible_tab();
        }
    }

    /// The tabs (by module) the user showed that the workspace does not
    /// list yet, once.
    pub fn take_added_tabs(&mut self) -> Vec<String> {
        std::mem::take(&mut self.added_tabs)
    }

    /// Move off a tab the user hid onto the first one still shown.
    fn show_a_visible_tab(&mut self) {
        let hidden = |module: &dyn CadModule| self.left_out(module.id());
        if !self
            .modules
            .get(self.active)
            .is_some_and(|module| hidden(module.as_ref()))
        {
            return;
        }
        if let Some(index) = self.modules.iter().position(|module| {
            !hidden(module.as_ref())
                && module.id() != "block_editor"
                && !self.is_contextual(module.id())
        }) {
            self.active = index;
            self.show_first_tab();
        }
    }

    /// Current tab-bar height as last measured by the `WrapBar` widget.
    fn tab_bar_height(&self) -> f32 {
        f32::from_bits(self.tab_bar_h.load(Ordering::Relaxed))
    }

    /// Current tool-area height as last measured by the `DensitySwap` widget.
    fn tool_bar_height(&self) -> f32 {
        f32::from_bits(self.tool_bar_h.load(Ordering::Relaxed))
    }

    /// (align_right, horizontal_pad, top) to anchor the open dropdown `id`'s
    /// overlay just below its widget. It grows rightward from the widget's left
    /// edge, but flips to right-aligned (growing left) when a panel of `panel_w`
    /// would cross the right window edge `win_w`. Falls back to below the whole
    /// ribbon when the widget's position hasn't been recorded yet.
    fn dd_anchor(&self, id: &str, panel_w: f32, win_w: f32) -> (bool, f32, f32) {
        match crate::ui::wrap_bar::dropdown_bounds(id) {
            Some(b) => {
                let top = b.y + b.height;
                if b.x + panel_w > win_w - 2.0 {
                    (true, (win_w - (b.x + b.width)).max(4.0), top)
                } else {
                    (false, b.x.max(0.0), top)
                }
            }
            None => (false, 0.0, self.tab_bar_height() + self.tool_bar_height()),
        }
    }

    pub fn set_styles(
        &mut self,
        text: Vec<String>,
        active_text: &str,
        dim: Vec<String>,
        active_dim: &str,
        mleader: Vec<String>,
        active_mleader: &str,
        table: Vec<String>,
        active_table: &str,
    ) {
        self.text_style_names = text;
        self.active_text_style = active_text.to_string();
        self.dim_style_names = dim;
        self.active_dim_style = active_dim.to_string();
        self.mleader_style_names = mleader;
        self.active_mleader_style = active_mleader.to_string();
        self.table_style_names = table;
        self.active_table_style = active_table.to_string();
    }

    pub fn set_layers(&mut self, infos: Vec<LayerInfo>, active: &str) {
        self.active_layer = active.to_string();
        self.current_layer = active.to_string();
        self.layer_infos = infos;
        self.update_layer_matches();
    }

    fn update_layer_matches(&mut self) {
        self.layer_matches.clear();
        if self.layer_filter.is_empty() {
            self.layer_initial_row = self
                .layer_infos
                .iter()
                .position(|l| l.name == self.active_layer);
            return;
        }

        // Prefer prefixes. Keep substring matches only until the first prefix (#4875).
        let query = self.layer_filter.to_lowercase();
        let mut prefix = false;
        for (index, layer) in self.layer_infos.iter().enumerate() {
            let name = layer.name.to_lowercase();
            if name.starts_with(&query) {
                if !prefix {
                    self.layer_matches.clear();
                    prefix = true;
                }
                self.layer_matches.push(index);
            } else if !prefix && name.contains(&query) {
                self.layer_matches.push(index);
            }
        }
        self.layer_initial_row = (!self.layer_matches.is_empty()).then_some(0);
    }

    fn reset_layer_list_position(&mut self) {
        let bottom = (self.layer_initial_row.unwrap_or(0) + 1) as f32 * LAYER_ROW_HEIGHT;
        self.layer_list_offset = (bottom - LAYER_LIST_HEIGHT).max(0.0);
    }

    pub fn set_available_linetypes(&mut self, items: Vec<LinetypeItem>) {
        self.available_linetypes = items;
    }

    /// Show the Block Editor's tabs while a block is being edited, and
    /// return to the previous tab when the editing ends.
    pub fn set_block_editing(&mut self, editing: bool) {
        self.set_context(&ContextRule::BlockEdit, editing);
    }

    /// Show the Table Cell's tabs while table cells are picked, and return
    /// to the previous tab when the pick ends.
    pub fn set_table_cell_context(&mut self, picked: bool) {
        self.set_context(&ContextRule::TableCell, picked);
    }

    /// Show the Text Editor's tabs while a multiline text is edited, and
    /// return to the previous tab when the editor closes.
    pub fn set_text_editor_context(&mut self, editing: bool) {
        self.set_context(&ContextRule::TextEdit, editing);
    }

    /// Show the Hatch tab while a hatch is made, edited or selected, and
    /// return to the previous tab after it.
    pub fn set_hatch_context(&mut self, hatching: bool) {
        self.set_context(&ContextRule::HatchEdit, hatching);
    }

    /// Show POWERDIM's tab while it runs, and return to the previous tab
    /// after it.
    pub fn set_power_dim_context(&mut self, running: bool) {
        self.set_context(&ContextRule::PowerDim, running);
    }

    /// Show the Image tab while only raster images are selected, and return
    /// to the previous tab when the selection changes.
    pub fn set_image_context(&mut self, selected: bool) {
        self.set_context(&ContextRule::ImageSelect, selected);
    }

    /// The tab on show before `rule` came on, while it holds.
    fn context_slot(&mut self, rule: &ContextRule) -> Option<&mut Option<usize>> {
        match rule {
            ContextRule::TextEdit => Some(&mut self.text_editor_open),
            ContextRule::TableCell => Some(&mut self.table_cell_open),
            ContextRule::BlockEdit => Some(&mut self.block_editing),
            ContextRule::HatchEdit => Some(&mut self.hatch_open),
            ContextRule::PowerDim => Some(&mut self.power_dim_open),
            ContextRule::ImageSelect => Some(&mut self.image_open),
            ContextRule::LayoutOpen => Some(&mut self.layout_open),
            ContextRule::Other(_) => None,
        }
    }

    /// `rule` comes on (its first tab comes forward) or goes off (the tab
    /// shown before comes back, if one of its tabs is on show).
    fn set_context(&mut self, rule: &ContextRule, on: bool) {
        let Some(index) = self
            .modules
            .iter()
            .position(|module| self.in_context(rule, module.id()))
        else {
            return;
        };
        let active = self.active;
        let showing = self
            .modules
            .get(active)
            .is_some_and(|module| self.in_context(rule, module.id()));
        let last = self.modules.len().saturating_sub(1);
        // A selection's tab the user hid is not brought forward.
        let hidden = matches!(rule, ContextRule::ImageSelect | ContextRule::HatchEdit | ContextRule::PowerDim)
            && self
                .layout
                .hidden_tabs
                .contains(self.modules[index].id());
        let Some(slot) = self.context_slot(rule) else {
            return;
        };
        match (on, *slot) {
            (true, None) => {
                *slot = Some(active);
                if !hidden {
                    self.active = index;
                }
            }
            (false, Some(previous)) => {
                *slot = None;
                if showing {
                    self.active = previous.min(last);
                }
            }
            _ => {}
        }
    }

    /// Whether tab `id` shows while `rule` holds.
    fn in_context(&self, rule: &ContextRule, id: &str) -> bool {
        self.context_tabs
            .iter()
            .any(|(r, tabs)| r == rule && tabs.contains(&id))
    }

    /// Whether `rule` holds now.
    fn context_on(&self, rule: &ContextRule) -> bool {
        match rule {
            ContextRule::TextEdit => self.text_editor_open.is_some(),
            ContextRule::TableCell => self.table_cell_open.is_some(),
            ContextRule::BlockEdit => self.block_editing.is_some(),
            ContextRule::HatchEdit => self.hatch_open.is_some(),
            ContextRule::PowerDim => self.power_dim_open.is_some(),
            ContextRule::ImageSelect => self.image_open.is_some(),
            ContextRule::LayoutOpen => self.layout_open.is_some(),
            ContextRule::Other(_) => false,
        }
    }

    /// The tabs each state shows, as the customization's rules say (the
    /// tab aliases of `rules`); none at all: no tab waits for a state.
    pub fn set_context_rules(&mut self, rules: &[crate::ui::cui::ribbon::TabRule]) {
        // A tab the workspace lists that a rule OCS does not know names too
        // is an ordinary tab: such a rule never holds, so it would never show.
        let listed = |alias: &str| {
            let tabs = self.workspace_tabs.as_deref().unwrap_or_default();
            tabs.iter().any(|tab| tab.eq_ignore_ascii_case(alias))
        };
        self.context_tabs = rules
            .iter()
            .map(|rule| {
                let unknown = matches!(rule.rule, ContextRule::Other(_));
                let tabs = rule
                    .tabs
                    .iter()
                    .filter(|alias| !(unknown && listed(alias)))
                    .map(|alias| match user_tabs::shipped_module(alias) {
                        Some(id) => self.name(&id),
                        None => self.name(&user_panel::tab_module_id(alias)),
                    })
                    .collect();
                (rule.rule.clone(), tabs)
            })
            .collect();
    }

    /// The module the ribbon knows tab `alias` of the customization by:
    /// a tab that comes with OCS by its module (`rtDraw` → `draw`), one of
    /// the user's as `user:alias`, a plugin's by its own id.
    pub fn tab_module_name(&self, alias: &str) -> String {
        if self.modules.iter().any(|m| m.id() == alias) {
            return alias.to_string();
        }
        user_tabs::shipped_module(alias).unwrap_or_else(|| user_panel::tab_module_id(alias))
    }

    /// Whether a hatch being made brings a tab with its settings: the tab is
    /// not hidden and the ribbon is not minimized.
    pub fn offers_hatch_tab(&self) -> bool {
        self.layout.minimize == RibbonMinimize::Off
            && self.modules.iter().any(|module| {
                self.in_context(&ContextRule::HatchEdit, module.id()) && !self.left_out(module.id())
            })
    }

    /// Whether the Layout tab's panels are in view: the tab is the current one
    /// and the ribbon is not minimized.
    pub fn layout_panels_shown(&self) -> bool {
        self.layout_open.is_some()
            && self.layout.minimize == RibbonMinimize::Off
            && self
                .modules
                .get(self.active)
                .is_some_and(|module| self.in_context(&ContextRule::LayoutOpen, module.id()))
    }

    /// Show the Layout tab while a layout is current, and return to the
    /// previous tab when the drawing goes back to Model.
    pub fn set_layout_context(&mut self, in_layout: bool) {
        let own: Vec<usize> = (0..self.modules.len())
            .filter(|&at| self.in_context(&ContextRule::LayoutOpen, self.modules[at].id()))
            .collect();
        let Some(&index) = own.first() else {
            return;
        };
        match (in_layout, self.layout_open) {
            (true, None) => {
                // Another contextual tab may be gone by the time this one
                // closes: the tab it opened over is the one to return to.
                let lasts = |tab: &usize| {
                    self.modules.get(*tab).is_some_and(|m| !self.is_contextual(m.id()))
                };
                let previous = [
                    Some(self.active),
                    self.image_open,
                    self.power_dim_open,
                    self.hatch_open,
                    self.text_editor_open,
                    self.table_cell_open,
                    self.block_editing,
                    self.plugin_context_prev,
                ]
                .into_iter()
                .flatten()
                .find(lasts)
                .unwrap_or(0);
                self.layout_open = Some(previous);
                // A tab the user hid is not brought forward.
                if !self.layout.hidden_tabs.contains(self.modules[index].id()) {
                    self.active = index;
                }
            }
            (false, Some(previous)) => {
                self.layout_open = None;
                let previous = previous.min(self.modules.len().saturating_sub(1));
                // A tab opened over this one no longer returns to it.
                for back in [
                    &mut self.image_open,
                    &mut self.power_dim_open,
                    &mut self.hatch_open,
                    &mut self.text_editor_open,
                    &mut self.table_cell_open,
                    &mut self.block_editing,
                    &mut self.block_testing,
                    &mut self.plugin_context_prev,
                ] {
                    if back.is_some_and(|tab| own.contains(&tab)) {
                        *back = Some(previous);
                    }
                }
                if own.contains(&self.active) {
                    self.active = previous;
                }
            }
            _ => {}
        }
    }

    /// Whether the Text Editor tab is on show (the in-place editor then
    /// leaves out its own toolbar, MTEXTTOOLBAR 2).
    pub fn text_editor_tab_shown(&self) -> bool {
        self.text_editor_open.is_some()
            && self
                .modules
                .get(self.active)
                .is_some_and(|m| self.in_context(&ContextRule::TextEdit, m.id()))
    }

    /// The id of the tab shown now, and whether the tab `id` is in the bar.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn tab_state(&self, id: &str) -> (&'static str, bool) {
        let shown = self.modules.iter().any(|m| m.id() == id) && !self.contextual_off(id);
        (self.modules[self.active].id(), shown)
    }

    /// A contextual tab whose context is not on: it is not shown.
    fn contextual_off(&self, id: &str) -> bool {
        let mut rules = self
            .context_tabs
            .iter()
            .filter(|(_, tabs)| tabs.contains(&id))
            .peekable();
        (rules.peek().is_some() && !rules.any(|(rule, _)| self.context_on(rule)))
            || (self.plugin_contextual.contains(id) && !self.plugin_context_on.contains(id))
    }

    /// Whether module `id`'s tab is contextual: shown only while its context
    /// lasts (a block being edited, a plugin object selected).
    fn is_contextual(&self, id: &str) -> bool {
        self.context_tabs.iter().any(|(_, tabs)| tabs.contains(&id))
            || self.plugin_contextual.contains(id)
    }

    /// The plugin tabs that are contextual (API v27).
    pub fn set_plugin_contextual(&mut self, ids: rustc_hash::FxHashSet<&'static str>) {
        self.plugin_contextual = ids;
        self.plugin_context_on
            .retain(|id| self.plugin_contextual.contains(id));
    }

    /// Show the plugin contextual tabs `on` matches, bringing the first one
    /// forward when they appear, and return to the previous tab when the
    /// selection no longer matches any.
    pub fn set_plugin_context(&mut self, on: rustc_hash::FxHashSet<&'static str>) {
        if on == self.plugin_context_on {
            return;
        }
        let first = self
            .modules
            .iter()
            .position(|module| on.contains(module.id()) && !self.left_out(module.id()));
        let active_id = self.modules.get(self.active).map(|module| module.id());
        let active_was_on = active_id.is_some_and(|id| self.plugin_context_on.contains(id));
        match (first, self.plugin_context_prev) {
            (Some(index), None) => {
                self.plugin_context_prev = Some(self.active);
                self.active = index;
            }
            (Some(index), Some(_)) => {
                if active_id.is_some_and(|id| !on.contains(id)) && active_was_on {
                    self.active = index;
                }
            }
            (None, Some(previous)) => {
                self.plugin_context_prev = None;
                if active_was_on {
                    self.active = previous.min(self.modules.len().saturating_sub(1));
                }
            }
            (None, None) => {}
        }
        self.plugin_context_on = on;
    }

    pub fn set_block_testing(&mut self, testing: bool) {
        if testing != self.block_testing.is_some() {
            self.close_dropdown();
            let _ = self.hide_keytips();
        }
        let Some(index) = self.modules.iter().position(|module| module.id() == "draw") else {
            return;
        };
        match (testing, self.block_testing) {
            (true, None) => {
                self.block_testing = Some(self.active);
                self.active = index;
            }
            (false, Some(previous)) => {
                self.block_testing = None;
                if self.active == index {
                    self.active = previous.min(self.modules.len().saturating_sub(1));
                }
            }
            _ => {}
        }
    }

    /// The panels of tab `index` in the user's order, hidden ones included.
    /// Contextual panels share their normal tab with the drawing tools.
    fn ordered_groups(&self, index: usize) -> Vec<&RibbonGroup> {
        let testing = self.block_testing.is_some();
        let groups = self.modules.get(index).map(|module| {
            let groups = module
                .ribbon_groups()
                .iter()
                .filter(|group| module.id() != "draw" || group.title != "Close" || testing)
                .collect();
            self.layout.order(module.id(), groups)
        });
        groups.unwrap_or_default()
    }

    /// The panels of tab `index` as its ribbon row shows them: in the
    /// user's order, without the hidden and the floating ones.
    fn groups_for(&self, index: usize) -> impl Iterator<Item = &RibbonGroup> {
        let module_id = self.modules.get(index).map_or("", |module| module.id());
        let mut groups = self.ordered_groups(index);
        groups.retain(|group| {
            !self.layout.panel_hidden(module_id, group.title)
                && self.layout.floating_panel(module_id, group.title).is_none()
        });
        groups.into_iter()
    }

    /// The panels of tab `index` the user can reach: those in its ribbon row
    /// and those floating.
    fn shown_groups(&self, index: usize) -> impl Iterator<Item = &RibbonGroup> {
        let module_id = self.modules.get(index).map_or("", |module| module.id());
        let mut groups = self.ordered_groups(index);
        groups.retain(|group| !self.layout.panel_hidden(module_id, group.title));
        groups.into_iter()
    }

    /// The size panel `key` floated at when last drawn.
    fn floating_size(key: &str) -> Option<(f32, f32)> {
        crate::ui::wrap_bar::recent_bounds(&floating_id(key)).map(|b| (b.width, b.height))
    }

    /// Save the panels of module `module_id` in the order a drag left them.
    /// `titles` are the panels shown, in their new order; hidden panels keep
    /// their places.
    pub fn reorder_panels(&mut self, module_id: &str, titles: &[String]) {
        let Some(index) = self.modules.iter().position(|m| m.id() == module_id) else {
            return;
        };
        let mut order: Vec<&'static str> = self
            .ordered_groups(index)
            .iter()
            .map(|group| group.title)
            .collect();
        let slots: Vec<usize> = (0..order.len())
            .filter(|&i| titles.iter().any(|title| title == order[i]))
            .collect();
        let moved: Vec<&'static str> = titles
            .iter()
            .filter_map(|title| order.iter().find(|t| *t == title).copied())
            .collect();
        if moved.len() != slots.len() {
            return;
        }
        for (slot, title) in slots.into_iter().zip(moved) {
            order[slot] = title;
        }
        self.layout.panel_order.insert(
            module_id.to_string(),
            order
                .iter()
                .map(|title| extras::panel_key(module_id, title))
                .collect(),
        );
    }

    /// Height of the tool area at full density: shorter without panel titles.
    fn panel_h(&self) -> f32 {
        panel_height(self.layout.show_panel_titles)
    }

    pub fn select(&mut self, index: usize) {
        if index < self.modules.len() {
            self.active = index;
        }
    }

    /// Replace the tab list (e.g. after a plugin is enabled/disabled in the
    /// Plugin Manager). Clamps the active tab so it stays in range.
    pub fn set_modules(&mut self, modules: Vec<Box<dyn CadModule>>) {
        crate::ui::command_table::publish_loaded(&modules);
        self.modules = modules;
        self.push_user_modules();
        self.forget_qat_looks();
        if self.active >= self.modules.len() {
            self.active = self.modules.len().saturating_sub(1);
        }
        self.active_tool = None;
        self.open_dropdown = None;
        self.show_a_visible_tab();
    }
    pub fn activate_tool(&mut self, id: &str) {
        self.active_tool = Some(id.to_string());
    }
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn active_tool(&self) -> Option<&str> {
        self.active_tool.as_deref()
    }
    pub fn deactivate_tool(&mut self) {
        self.active_tool = None;
    }
    /// Clear `active_tool` only when it currently equals `id`. Used by the
    /// window-close path to deactivate the tool that owned a popup window
    /// without disturbing a different tool the user picked in the
    /// meantime. See #40.
    pub fn deactivate_tool_if(&mut self, id: &str) {
        if self.active_tool.as_deref() == Some(id) {
            self.active_tool = None;
        }
    }
    pub fn set_wireframe(&mut self, w: bool) {
        self.wireframe = w;
    }
    pub fn set_ortho(&mut self, ortho: bool) {
        self.ortho_mode = ortho;
    }
    pub fn set_viewcube(&mut self, on: bool) {
        self.show_viewcube = on;
    }
    pub fn set_ucs_icon(&mut self, on: bool) {
        self.show_ucs_icon = on;
    }
    pub fn set_properties(&mut self, on: bool) {
        self.show_properties = on;
    }
    pub fn set_count_palette(&mut self, on: bool) {
        self.show_count_palette = on;
    }
    pub fn set_sheet_set(&mut self, on: bool) {
        self.show_sheet_set = on;
    }
    pub fn set_graphic_attributes(&mut self, on: bool) {
        self.show_graphic_attributes = on;
    }
    pub fn set_file_tabs(&mut self, on: bool) {
        self.show_file_tabs = on;
    }
    pub fn set_layout_tabs(&mut self, on: bool) {
        self.show_layout_tabs = on;
    }
    pub fn set_table_cell_panel(&mut self, on: bool) {
        self.show_table_cell_panel = on;
    }
    /// Snapshot of every ribbon toggle's live state, for the render path.
    /// The Block Palette highlight is threaded in from the app's authoritative
    /// `show_block_palette` rather than a ribbon copy, so it can't drift from
    /// the panel's true visibility.
    fn toggle_state(&self, show_block_palette: bool) -> widgets::ToggleState<'_> {
        use widgets::ToggleState;
        ToggleState {
            ortho_mode: self.ortho_mode,
            show_viewcube: self.show_viewcube,
            show_ucs_icon: self.show_ucs_icon,
            show_viewport_highlight: self.show_viewport_highlight,
            show_properties: self.show_properties,
            show_count_palette: self.show_count_palette,
            show_graphic_attributes: self.show_graphic_attributes,
            show_tool_palettes: self.show_tool_palettes,
            show_authoring_palettes: self.show_authoring_palettes,
            show_parameters_manager: self.show_parameters_manager,
            show_block_palette,
            show_sheet_set: self.show_sheet_set,
            show_file_tabs: self.show_file_tabs,
            show_layout_tabs: self.show_layout_tabs,
            show_table_cell_panel: self.show_table_cell_panel,
            group_selection: self.group_selection,
            group_box: self.group_box,
            constraint_annotational: self.constraint_annotational,
            surface_associativity: self.surface_associativity,
            palettes_on: self.palettes_on,
            toggles_on: &self.toggles_on,
        }
    }

    /// The states of the user's toggle buttons, for the app to work out
    /// with DIESEL; [`Ribbon::set_toggles_on`] takes the answers back.
    pub fn toggle_states(&self) -> std::cell::Ref<'_, Vec<String>> {
        self.toggle_states.borrow()
    }

    /// Whether a toggle's state worked out to `value` is on: it starts
    /// with `!.`, as a menu item's tick does.
    pub fn toggle_is_on(value: &str) -> bool {
        value.trim_start().starts_with("!.")
    }

    /// Which of [`Ribbon::toggle_states`] are on (gave `!.`), in order.
    pub fn set_toggles_on(&mut self, on: impl IntoIterator<Item = bool>) {
        self.toggles_on.clear();
        self.toggles_on.extend(on);
    }

    /// The id of a toggle button of the user's with state `state` and
    /// command line `line`: it carries the state's place.
    pub(super) fn toggle_id(&self, state: &str, line: &str) -> &'static str {
        let place = {
            let mut states = self.toggle_states.borrow_mut();
            match states.iter().position(|s| s == state) {
                Some(place) => place,
                None => {
                    states.push(state.to_string());
                    states.len() - 1
                }
            }
        };
        self.name(&format!("{}{place}:{line}", widgets::TOGGLE_ID))
    }

    /// One panel in its four densities; `lead` adds controls before the
    /// group's own tools.
    fn panel<'a>(
        &'a self,
        module_id: &str,
        g: &'a RibbonGroup,
        ts: widgets::ToggleState<'a>,
        style_ctx: StyleContext<'a>,
    ) -> Panel<'a> {
        if let Some(built) = self.user_layout(module_id, g.title) {
            return self.user_ribbon_panel(module_id, built, ts, style_ctx);
        }
        let key = extras::panel_key(module_id, g.title);
        let button_key = key.clone();
        let strip = if self.layout.show_panel_titles {
            Strip::Titled
        } else {
            Strip::Thin
        };
        let look = self.slide_look(&key);
        let follow = self.follows_pointer();
        let group = move |compact: bool| {
            render_group(
                compact,
                g,
                &key,
                strip,
                look,
                follow,
                Vec::new(),
                self.lit_tool(),
                &self.open_dropdown,
                &self.last_cmd,
                ts,
                &self.layer_infos,
                &self.active_layer,
                self.active_color,
                &self.active_linetype,
                self.active_lineweight,
                &style_ctx,
            )
        };
        let button = move |tight: bool| {
            // The button lights while one of the panel's tools runs.
            let holds = self
                .lit_tool()
                .as_deref()
                .is_some_and(|id| locate::group_holds(&button_key, g, id));
            collapsed_button(
                g.title,
                first_tool_icon(g),
                self.layout.show_panel_titles,
                tight,
                self.collapsed_open.as_deref() == Some(g.title),
                holds,
            )
        };
        // The contextual tabs' panels and the test-block Close panel stay in
        // the ribbon.
        let floatable =
            !self.is_contextual(module_id) && !(module_id == "draw" && g.title == "Close");
        // Each form reports where it is, for docking a floating panel
        // between two.
        let row_id = row_panel_id(module_id, g.title);
        // A panel of one large button never folds into a title button: its
        // peek would hold only that button, one more click before the tool.
        let single = matches!(
            g.tools.as_slice(),
            [RibbonItem::LargeDropdown { .. } | RibbonItem::LargeTool(_)]
        );
        Panel::deferred(g.title, move |level| {
            let element = match level {
                collapse::Level::Full => group(false),
                collapse::Level::Compact => group(true),
                collapse::Level::Collapsed if single => group(false),
                collapse::Level::Tight if single => group(true),
                collapse::Level::Collapsed => button(false),
                collapse::Level::Tight => button(true),
            };
            PosReport::owned(row_id.clone(), element).into()
        })
        .floatable(floatable)
        .collapse(self.panel_collapse(module_id, g.title))
    }

    /// Float the panel `title` of module `module` with its top-left corner
    /// at (`x`, `y`), on top of the other floating panels. Returns whether
    /// the layout changed.
    pub fn float_panel(&mut self, module: &str, title: &str, x: f32, y: f32) -> bool {
        let Some(index) = self.modules.iter().position(|m| m.id() == module) else {
            return false;
        };
        let known = self
            .ordered_groups(index)
            .iter()
            .any(|group| group.title == title);
        if !known
            || self.is_contextual(module)
            || self.layout.floating_panel(module, title).is_some()
        {
            return false;
        }
        let z = self.top_float_z() + 1;
        self.layout.floating.push(FloatingPanel {
            key: extras::panel_key(module, title),
            module_id: module.to_string(),
            x,
            y,
            z,
            ..FloatingPanel::default()
        });
        self.close_popup();
        true
    }

    /// The highest stacking order among the floating panels, 0 for none.
    fn top_float_z(&self) -> u32 {
        self.layout
            .floating
            .iter()
            .map(|panel| panel.z)
            .max()
            .unwrap_or(0)
    }

    pub fn toggle_dropdown(&mut self, id: &str) {
        // A list inside the open slide-out opens over it; the slide-out
        // stays.
        if self.open_slide_out().is_some()
            && self.open_dropdown.as_deref() != Some(id)
            && !self.owns_dropdown(id)
            && self.user_slide_key(id).is_none()
        {
            self.slide_list = if self.slide_list.as_deref() == Some(id) {
                None
            } else {
                Some(id.to_string())
            };
            return;
        }
        self.slide_list = None;
        // The extra tools of a peek's panel open inside the peek.
        if self.peek_slide() == Some(id) {
            self.toggle_peek_extras();
            return;
        }
        if self.open_dropdown.as_deref() == Some(id) {
            self.open_dropdown = None;
        } else {
            self.open_dropdown = Some(id.to_string());
            if qat_list_source(id).unwrap_or(id) == widgets::LAYER_COMBO_ID {
                // A selection can change the displayed layer independently of CLAYER.
                self.layer_filter.clear();
                self.update_layer_matches();
                self.reset_layer_list_position();
            }
            // Another panel's slide-out closes the peek. The tool area of a
            // ribbon minimized to tabs holds the panel, so it stays open
            // under the slide-out (#5324).
            let in_tool_area = self.layout.minimize == RibbonMinimize::Tabs && self.popup_open();
            if !in_tool_area && self.owns_dropdown(id) {
                self.close_popup();
            }
        }
    }
    /// Escape: close an open dropdown (a colour or layer list, a
    /// slide-out); `false` when none is open.
    pub fn escape_dropdown(&mut self) -> bool {
        if self.open_dropdown.is_none() {
            return false;
        }
        self.close_inner_dropdown();
        true
    }

    /// Close the list open over a slide-out, else the open dropdown.
    pub fn close_inner_dropdown(&mut self) {
        if self.slide_list.take().is_none() {
            self.close_dropdown();
        }
    }

    /// Whether dropdown `id` is open, on its own or over a slide-out.
    pub(super) fn dropdown_open(&self, id: &str) -> bool {
        self.open_dropdown.as_deref() == Some(id) || self.slide_list.as_deref() == Some(id)
    }

    pub fn close_dropdown(&mut self) {
        self.slide_list = None;
        self.open_dropdown = None;
        self.collapsed_open = None;
        self.layer_filter.clear();
        self.layer_matches.clear();
        self.slide.closed();
    }

    /// Escape on the open slide-out: a list open over it closes first.
    pub fn escape_extension(&mut self) -> bool {
        if self.slide_list.take().is_some() {
            return true;
        }
        let Some(id) = self.open_dropdown.as_deref() else {
            return false;
        };
        if !self.owns_dropdown(id) {
            return false;
        }
        // In a peek, back to the peek.
        if self.collapsed_open.is_some() {
            self.open_dropdown = None;
        } else {
            self.close_dropdown();
        }
        true
    }

    /// Toggle the peek of a collapsed ribbon panel (identified by its title).
    pub fn toggle_collapsed_panel(&mut self, id: &str) {
        if self.collapsed_open.as_deref() == Some(id) {
            self.close_popup();
        } else {
            self.close_popup();
            self.collapsed_open = Some(id.to_string());
        }
    }

    pub fn select_dropdown_item(&mut self, dropdown_id: &'static str, cmd: &'static str) {
        // A split button of the user's that does not follow keeps its face,
        // and so does a list whose style manager at its foot was picked: it
        // opens its window (#5216).
        if !self.no_follow.borrow().contains(dropdown_id)
            && !matches!(cmd, "STYLE" | "DIMSTYLE" | "MLEADERSTYLE" | "DDPTYPE")
        {
            self.last_cmd.insert(dropdown_id, cmd);
        }
        self.close_dropdown();
    }

    /// Show `cmd` as the current item of a dropdown that mirrors a drawing
    /// setting, without running it.
    pub fn set_dropdown_current(&mut self, dropdown_id: &'static str, cmd: &'static str) {
        if self.last_cmd.get(dropdown_id) != Some(&cmd) {
            self.last_cmd.insert(dropdown_id, cmd);
        }
        // The same list on a panel of the user's or of a loaded file.
        for (list, _) in self
            .list_ids
            .get_mut()
            .iter()
            .filter(|(_, id)| **id == dropdown_id)
        {
            if self.last_cmd.get(list) != Some(&cmd) {
                self.last_cmd.insert(list, cmd);
            }
        }
    }

    // ── View ──────────────────────────────────────────────────────────────

    /// The ribbon. With `menu_row` (MENUBAR 1) the large logo spans the
    /// menu row and the tab row; without it a compact logo starts the tab
    /// row. A `closed` ribbon (RIBBONCLOSE) keeps the Quick Access buttons,
    /// the logo and the search box, without the tabs and the tool area.
    #[allow(clippy::too_many_arguments)]
    pub fn view<'a>(
        &'a self,
        menu_row: Option<Element<'a, Message>>,
        closed: bool,
        is_paper: bool,
        is_start: bool,
        undo_count: usize,
        redo_count: usize,
        show_block_palette: bool,
        visibility: Option<crate::ui::window::block_visibility::RibbonContext>,
    ) -> Element<'a, Message> {
        preview::set_enabled(self.layout.animated_tips);
        // ── Quick Access Toolbar, one flow ───────────────────────────────
        // Below the ribbon it has a row of its own, except while the ribbon
        // is closed, when it comes back to the top row. Before the tabs it
        // leads the tab row; in the title bar it leads the tab row only
        // where the app draws no title bar of its own.
        let placement = self.qat_placement(closed);
        let qat_below = placement == Some(QatPosition::BelowRibbon);
        let qat_leads = match placement {
            Some(QatPosition::BeforeTabs) => true,
            Some(QatPosition::TitleBar) => !self.in_title_bar,
            _ => false,
        };
        let lead: Element<'_, Message> = if qat_leads {
            self.qat_row(is_start, undo_count, redo_count)
        } else {
            Space::new().into()
        };

        // The quick-access flow and the tabs flow each flex-wrap; WrapBar stacks
        // them so a wrapped tab never shares a row with a quick-access button.

        // A running command whose button is on another tab tints that tab's
        // header with a faint wash of the button's blue, pointing at where the
        // button lives without competing with the selected tab's outline.
        let holding_tab = self.tab_holding_active_tool();
        // The Layout module has no ribbon tab: its paper-space tools live in
        // the right-edge side toolbar (see ui::side_toolbar).
        let tab_items =
            self.shown_tabs()
                .into_iter()
                .fold(Vec::<Element<'_, Message>>::new(), |mut acc, i| {
                    let module = &self.modules[i];

                    let is_active = i == self.active;
                    let is_contextual = self.is_contextual(module.id());
                    let holds_tool = holding_tab == Some(i);
                    let tab = button(
                        container(
                            text(crate::i18n::ribbon_module_title(
                                module.id(),
                                module.title(),
                            ))
                            .size(TAB_TEXT_SIZE)
                            .line_height(crate::ui::style::text::large_line())
                            .wrapping(iced::widget::text::Wrapping::None),
                        )
                        .center_y(Fill)
                        .padding(Padding {
                            bottom: metrics::TAB_TEXT_RAISE,
                            ..Padding::ZERO
                        }),
                    )
                    .on_press(Message::Ribbon(RibbonMsg::SelectTab(i)))
                    .style(move |theme: &Theme, status| {
                        let hovered =
                            matches!(status, button::Status::Hovered | button::Status::Pressed);
                        let background = if is_active || hovered {
                            Some(chrome::panel(theme))
                        } else if holds_tool {
                            Some(chrome::lit(theme))
                        } else {
                            None
                        };
                        button::Style {
                            background: background.map(Background::Color),
                            text_color: if is_active || hovered || holds_tool {
                                chrome::strong(theme)
                            } else {
                                chrome::tab_text(theme)
                            },
                            ..Default::default()
                        }
                    })
                    .height(TAB_H)
                    .padding([0, 9]);
                    // The active tab shares the tool area's colour and opens into
                    // it. A contextual tab is outlined on three sides, also while
                    // another tab is on show, so it is easy to find again.
                    let tab: Element<'_, Message> = if is_contextual {
                        // The tool area's accent line leaves a gap under it.
                        PosReport::new(CONTEXTUAL_TAB_ID, tab_outline(tab.into())).into()
                    } else {
                        tab.into()
                    };
                    // On the Start tab each tab fades like the tool area: the
                    // active one toward the colour the tool area fades to, the
                    // others toward the tab row's.
                    let tab: Element<'_, Message> = if is_start {
                        let colour: fn(&Theme) -> Color =
                            if is_active { chrome::page } else { chrome::bar };
                        iced::widget::stack![tab, start_shield(colour)].into()
                    } else {
                        tab
                    };
                    // Tabs stand on the bottom of the tab row, on the tool area.
                    let row_h = self.tab_row_h();
                    let btn = container(tab).height(row_h).align_bottom(row_h);
                    // Minimized to tabs, resting on a tab opens its tool area.
                    let btn: Element<'_, Message> = if self.layout.minimize == RibbonMinimize::Tabs
                    {
                        mouse_area(btn)
                            .on_enter(Message::RibbonMinimize(MinimizeMsg::EnterOpener(
                                Opener::Tab(i),
                            )))
                            .on_exit(Message::RibbonMinimize(MinimizeMsg::LeaveOpener(
                                Opener::Tab(i),
                            )))
                            .into()
                    } else {
                        btn.into()
                    };
                    // Right-clicked, Customize opens on this tab.
                    let menu = ribbon_menu::MenuTarget::Tab(module.id());
                    let btn = ribbon_menu::menu_on_right_press(menu, btn);
                    acc.push(keytips::anchor_with(|| format!("tab:{}", module.id()), btn));
                    acc
                });
        let mut tab_items = tab_items;
        // A minimized ribbon has no tool row to be tight.
        if self.layout.minimize != RibbonMinimize::Off
            || !self.collapse_tight.load(Ordering::Relaxed)
        {
            let minimize = self.minimize_button();
            tab_items.push(if is_start {
                iced::widget::stack![minimize, start_shield(chrome::bar)].into()
            } else {
                minimize
            });
        }

        // Tabs may squeeze their gaps to fit before wrapping: from the normal 6px
        // down to -12px on a narrow (e.g. phone) tab row, tucking neighbours into
        // each other's 14px side padding without overlapping the labels. When the
        // row has room the gap stays 6px, so wide/desktop layouts are unchanged.
        if closed {
            tab_items.clear();
        }
        let tabs = WrapFlow::new(tab_items)
            .spacing_x(metrics::TAB_GAP)
            .min_spacing_x(-6.0)
            .row_h(self.tab_row_h())
            .center(self.layout.centered);

        // Centered, the tabs sit in the middle of the whole ribbon, not of
        // the room the logo and the search box leave them. Both have a fixed
        // width, so they are laid out before the tabs block, and report how
        // much room they take in the same pass: a search box that collapses
        // or opens moves the tabs at once. With the menu row the large logo
        // starts the ribbon and the tab row ends at its right padding.
        let span = self.tab_span.clone();
        if menu_row.is_some() || self.in_title_bar {
            span.after()
                .store(TAB_BAR_PAD_RIGHT.to_bits(), Ordering::Relaxed);
        }
        if self.in_title_bar {
            span.before().store(0f32.to_bits(), Ordering::Relaxed);
        }
        // In the title bar the logo and the search box are not the tab row's.
        let own_ends = menu_row.is_none() && !self.in_title_bar;
        self.search_in_tab_row.store(own_ends, Ordering::Relaxed);
        self.narrow_shown.store(self.narrow(), Ordering::Relaxed);
        let mut tab_row = row![].spacing(TAB_ROW_GAP).align_y(iced::Center);
        if own_ends {
            // As far from the window's edge as the large logo's artwork; the
            // button's 1 px border sits inside that.
            let logo = container(self.logo_button(false)).padding(Padding {
                left: app_menu::LOGO_PAD - 1.0,
                ..Padding::ZERO
            });
            tab_row = tab_row.push(
                PosReport::new(TAB_ROW_LOGO_ID, logo).report_width(span.before(), TAB_ROW_GAP),
            );
        }
        tab_row = tab_row.push(
            container(
                // Under the app's title bar the tabs keep the same margin from
                // the window's edge whether the toolbar is above or below.
                WrapBar::new(lead, tabs.into())
                    .spacing(if qat_leads { 6.0 } else { 0.0 })
                    .center_trail(self.layout.centered)
                    .center_span(span.clone())
                    .report_natural_width(self.tab_flow_natural.clone())
                    .min_row_h(self.tab_row_h())
                    .report_height(self.tab_bar_h.clone()),
            )
            .width(Length::Fill),
        );
        // Without the menu row the search box ends the tab row.
        if own_ends {
            tab_row = tab_row.push(
                PosReport::new(TAB_ROW_SEARCH_ID, self.search_and_settings())
                    .report_width(span.after(), TAB_ROW_GAP + TAB_BAR_PAD_RIGHT),
            );
        }

        let tab_bar = container(tab_row)
            .style(|theme: &Theme| container::Style {
                background: Some(Background::Color(chrome::bar(theme))),
                ..Default::default()
            })
            .padding(Padding {
                right: TAB_BAR_PAD_RIGHT,
                ..Padding::ZERO
            })
            .width(Length::Fill);

        // Right-clicked, the tab row also offers where the toolbar shows.
        let tab_bar = ribbon_menu::menu_on_right_press(ribbon_menu::MenuTarget::TabRow, tab_bar);
        let tab_bar = PosReport::new(minimize::TAB_BAR_ID, tab_bar);
        let top: Element<'a, Message> = match menu_row {
            // The title bar holds the logo and the search box: the menu row
            // runs the full width over the tabs.
            // Closed, only the menu row is left under the title bar.
            Some(menu_row) if self.in_title_bar && closed => container(menu_row)
                .style(|theme: &Theme| container::Style {
                    background: Some(Background::Color(chrome::bar(theme))),
                    ..Default::default()
                })
                .width(Fill)
                .into(),
            Some(menu_row) if self.in_title_bar => column![
                container(menu_row)
                    .style(|theme: &Theme| container::Style {
                        background: Some(Background::Color(chrome::bar(theme))),
                        ..Default::default()
                    })
                    .width(Fill),
                tab_bar
            ]
            .into(),
            // Closed, the tab row has nothing left to show.
            None if self.in_title_bar && closed => Space::new().into(),
            Some(menu_row) => row![
                PosReport::new(
                    TAB_ROW_LOGO_ID,
                    container(self.logo_button(true)).style(|theme: &Theme| container::Style {
                        background: Some(Background::Color(crate::ui::style::chrome::bar(theme))),
                        ..Default::default()
                    }),
                )
                .report_width(span.before(), 0.0),
                column![self.with_search_box(menu_row), tab_bar].width(Fill),
            ]
            .into(),
            None => tab_bar.into(),
        };
        let mut ribbon = column![top];
        match self.layout.minimize {
            _ if closed => {}
            RibbonMinimize::Off => {
                ribbon = ribbon.push(self.tool_area(
                    is_paper,
                    is_start,
                    show_block_palette,
                    visibility,
                    self.collapse_mode,
                ));
            }
            // The tab's tool area opens over the drawing (`minimized_popup`).
            RibbonMinimize::Tabs => {}
            RibbonMinimize::PanelTitles | RibbonMinimize::PanelButtons => {
                ribbon = ribbon.push(self.minimized_row(is_start));
            }
        }
        if qat_below {
            // The tool area and the minimized rows end with a line of their
            // own; under the bare tab row the toolbar's row draws it.
            let line = self.layout.minimize == RibbonMinimize::Tabs;
            ribbon = ribbon.push(self.qat_below_row(is_start, undo_count, redo_count, line));
        }
        // The wheel steps through the tabs; a closed ribbon has none. A
        // toolbar or tabs that changed width without a resize may have
        // changed the room for the search box: the redraw asks for a view
        // that knows.
        let wheel_on = !closed && self.layout.wheel_switches_tabs;
        keytips::ribbon_area(ribbon_menu::menu_on_right_press(ribbon_menu::MenuTarget::Ribbon, PosReport::new(
            RIBBON_ID,
            wheel::WheelTabs::new(ribbon, wheel_on).refit_when(|| self.search_fit_stale()),
        )))
    }

    /// The search box and the Interface Settings button after it, as they
    /// stand in the title bar, for a window whose title bar the app does not
    /// draw (a tiling desktop, the web).
    fn search_and_settings(&self) -> Element<'_, Message> {
        row![self.search_box(), self.interface_settings_button()]
            .spacing(search::SETTINGS_GAP)
            .align_y(iced::Center)
            .into()
    }

    /// The menu row with the search box and the Interface Settings button at
    /// its right end.
    pub fn with_search_box<'a>(&'a self, menu_row: Element<'a, Message>) -> Element<'a, Message> {
        // The box sits in the menu row now, also when the app shows that row
        // without the ribbon's own view.
        self.search_in_tab_row.store(false, Ordering::Relaxed);
        container(
            row![
                container(menu_row).width(Fill),
                container(self.search_and_settings()).padding([0, 6]),
            ]
            .align_y(iced::Center),
        )
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(crate::ui::style::chrome::bar(theme))),
            ..Default::default()
        })
        .into()
    }

    /// Where the Quick Access Toolbar shows, `None` while it is hidden. A
    /// `closed` ribbon (RIBBONCLOSE, or a clean screen) keeps it in the
    /// title bar, whatever the chosen place; the choice stays for later.
    pub fn qat_placement(&self, closed: bool) -> Option<QatPosition> {
        if self.layout.qat_hidden {
            return None;
        }
        Some(if closed {
            QatPosition::TitleBar
        } else {
            self.layout.qat_position
        })
    }

    /// The start of the app's title bar: the compact logo and, while it
    /// shows there, the Quick Access Toolbar.
    ///
    /// `menus`: the pull-down menus, which follow the toolbar when the user
    /// wants them there and they fit (see [`Self::menus_fit_title_bar`]).
    pub fn title_bar_start<'a>(
        &'a self,
        closed: bool,
        is_start: bool,
        undo_count: usize,
        redo_count: usize,
        menus: Option<Element<'a, Message>>,
    ) -> Element<'a, Message> {
        let logo = PosReport::new(TAB_ROW_LOGO_ID, self.logo_button(false));
        let mut own = row![logo].spacing(TAB_ROW_GAP).align_y(iced::Center);
        *self.title_qat_overflow.borrow_mut() = None;
        if self.qat_placement(closed) == Some(QatPosition::TitleBar) {
            // Short of room the last items go behind an overflow button,
            // and with no room even for that the toolbar leaves the bar.
            // The menus beside it ask for its full width.
            let (shown, natural) = self.title_qat_fit();
            self.title_qat_w
                .store((natural + TAB_ROW_GAP).to_bits(), Ordering::Relaxed);
            if let Some(shown) = shown {
                own = own.push(PosReport::new(
                    TITLE_QAT_ID,
                    self.qat_title_row(is_start, undo_count, redo_count, shown),
                ));
            }
        } else {
            // Not there: unmeasured again for when it comes back.
            self.title_qat_w
                .store(f32::NAN.to_bits(), Ordering::Relaxed);
            // Its own row wraps, so its lists have the width set for them,
            // as far as the window has it.
            self.qat_give.set(self.qat_row_give(self.win_w - 80.0));
        }
        // Right-clicked, the logo and the toolbar offer where the toolbar
        // shows, as the tab row does; the menus keep their own presses.
        let mut start = row![ribbon_menu::menu_on_right_press(
            ribbon_menu::MenuTarget::TabRow,
            own
        )]
        .spacing(TAB_ROW_GAP)
        .align_y(iced::Center);
        if let Some(menus) = menus {
            start = start.push(menus);
        }
        // Its width tells the name and the search box how much room is left.
        PosReport::new(TITLE_START_ID, start)
            .report_width(self.title_start_w.clone(), 0.0)
            .into()
    }

    /// Whether the pull-down menus, which the user wants in the app's title
    /// bar, go there: as long as the window holds them beside the logo, the
    /// Quick Access Toolbar when it shows there too, the search magnifier,
    /// the window buttons and a little of the drawing's name. Otherwise they
    /// keep a row of their own.
    pub fn menus_fit_title_bar(&self, closed: bool, is_start: bool) -> bool {
        if !self.in_title_bar {
            return false;
        }
        let qat = if self.qat_placement(closed) == Some(QatPosition::TitleBar) {
            // Unmeasured, the menus keep their row for now: once the
            // toolbar is laid out, the start's new width asks for a fresh
            // view that knows whether both fit.
            let w = f32::from_bits(self.title_qat_w.load(Ordering::Relaxed));
            if w.is_nan() {
                return false;
            }
            w
        } else {
            0.0
        };
        let start = app_menu::COMPACT_W
            + TAB_ROW_GAP
            + qat
            + crate::ui::menu_bar::menus_width(&self.menu_set, is_start);
        crate::ui::title_bar::name_room(self.win_w, start, search::MAGNIFIER_W)
            >= metrics::TITLE_NAME_MIN
    }

    /// The widths around the drawing's name in the app's title bar. The
    /// start's width is remembered as used, so a view that measures it
    /// differently asks for a fresh one (see [`Self::title_room_stale`]).
    pub fn title_bar_room(&self) -> crate::ui::title_bar::Room {
        let start = f32::from_bits(self.title_start_w.load(Ordering::Relaxed));
        let start = if start.is_nan() { 0.0 } else { start };
        self.title_start_used
            .store(start.to_bits(), Ordering::Relaxed);
        crate::ui::title_bar::Room {
            start,
            search: self.search_rest_width(),
            window: self.win_w,
        }
    }

    /// Whether the title bar's start was laid out at another width than the
    /// name was placed for (the toolbar or the menus came or went).
    fn title_room_stale(&self) -> bool {
        let measured = f32::from_bits(self.title_start_w.load(Ordering::Relaxed));
        let used = f32::from_bits(self.title_start_used.load(Ordering::Relaxed));
        !measured.is_nan() && (measured - used).abs() > 0.5
    }

    /// The search box for the end of the app's title bar. Like the ribbon,
    /// it asks for a fresh view when the room it was sized for changed
    /// without a resize (a toolbar that grew), also on a clean screen,
    /// where the ribbon is not built.
    pub fn title_bar_search(&self) -> Element<'_, Message> {
        self.search_in_tab_row.store(false, Ordering::Relaxed);
        self.narrow_shown.store(self.narrow(), Ordering::Relaxed);
        let search = PosReport::new(TAB_ROW_SEARCH_ID, self.search_box());
        wheel::WheelTabs::new(search, false)
            .refit_when(|| self.search_fit_stale() || self.title_room_stale())
            .into()
    }

    /// The style lists the style combos show.
    fn style_context(&self) -> StyleContext<'_> {
        StyleContext {
            property_style_selection: self.property_style_selection.as_ref(),
            text_style_names: &self.text_style_names,
            active_text_style: &self.active_text_style,
            dim_style_names: &self.dim_style_names,
            active_dim_style: &self.active_dim_style,
            mleader_style_names: &self.mleader_style_names,
            active_mleader_style: &self.active_mleader_style,
            table_style_names: &self.table_style_names,
            active_table_style: &self.active_table_style,
            text_find: &self.text_find,
            text_height: &self.text_height,
            dim_layer: &self.dim_layer,
            dim_layer_color: self.dim_layer_color(),
            mleader_layer: &self.mleader_layer,
            mleader_layer_color: self.layer_color(&self.mleader_layer),
        }
    }

    /// The tool area of the tab on show: its panels, sized by `mode`.
    fn tool_area(
        &self,
        is_paper: bool,
        is_start: bool,
        show_block_palette: bool,
        visibility: Option<crate::ui::window::block_visibility::RibbonContext>,
        mode: CollapseMode,
    ) -> Element<'_, Message> {
        // ── Tool area ─────────────────────────────────────────────────────
        let effective_active = if !is_paper
            && self
                .modules
                .get(self.active)
                .map(|m| m.id() == "layout")
                .unwrap_or(false)
        {
            0
        } else {
            self.active
        };
        let tool_area: Element<'_, Message> = if self.modules.get(effective_active).is_some() {
            let groups: Vec<_> = self.groups_for(effective_active).collect();
            let style_ctx = self.style_context();

            // Adaptive tool area: panels sit on one row; when they don't all
            // fit they degrade from the right — a panel's large buttons first
            // shrink to compact icon columns and its small ones lose their
            // names, then it collapses to a ▾ flyout
            // button. See `CollapsePanels`.
            let ts = self.toggle_state(show_block_palette);
            let measure_key = if mode == CollapseMode::Auto {
                // Panels without titles are shorter: measure them afresh.
                let mut hasher = DefaultHasher::new();
                panel_measure_key(&groups, &self.last_cmd, &style_ctx, visibility.as_ref())
                    .hash(&mut hasher);
                self.layout.show_panel_titles.hash(&mut hasher);
                hasher.finish()
            } else {
                0
            };
            let panels: Vec<Panel<'_>> = groups
                .into_iter()
                .map(|g| {
                    if self.modules[effective_active].id() == "block_editor"
                        && g.title == "Visibility"
                    {
                        visibility_panel::panel(
                            visibility.clone(),
                            self.layout.show_panel_titles,
                            self.collapsed_open.as_deref() == Some(g.title),
                        )
                    } else {
                        self.panel(self.modules[effective_active].id(), g, ts, style_ctx)
                    }
                })
                .collect();
            // Panels drag by their title strips, thin without titles.
            let module = self.modules[effective_active].id();
            let strip = if self.layout.show_panel_titles {
                PANEL_TITLE_H
            } else {
                metrics::THIN_STRIP_H
            };
            let collapse = CollapsePanels::new(panels, self.panel_h())
                .draggable(strip, move |titles| {
                    Message::Ribbon(RibbonMsg::ReorderPanels { module, titles })
                })
                .on_float(move |title, at| {
                    Message::Ribbon(RibbonMsg::FloatPanel {
                        module,
                        title,
                        x: at.x,
                        y: at.y,
                    })
                })
                .measure_key(measure_key)
                .report_height(self.tool_bar_h.clone())
                .report_tight(self.collapse_tight.clone())
                .mode(mode)
                .centered(self.layout.centered);
            // A floating panel dropped on it docks here.
            PosReport::new(TOOL_AREA_ID, collapse).into()
        } else {
            text("").into()
        };

        // The tool area, with a line of `page` under it.
        let tool_bar: Element<'_, Message> = column![
            container(tool_area)
                .style(|theme: &Theme| container::Style {
                    background: Some(Background::Color(chrome::panel(theme))),
                    ..Default::default()
                })
                .width(Length::Fill),
            container(
                iced::widget::Space::new()
                    .width(Fill)
                    .height(crate::ui::icons::hairline())
            )
            .style(|theme: &Theme| {
                container::Style {
                    background: Some(Background::Color(chrome::page(theme))),
                    ..Default::default()
                }
            }),
        ]
        .into();
        // A contextual tab's tool area has an accent line along its top,
        // drawn over the area's own border so its height stays. It meets the
        // tab's outline and leaves a gap under the tab, which opens into the
        // area.
        let tool_bar = if self
            .modules
            .get(effective_active)
            .is_some_and(|module| self.is_contextual(module.id()))
        {
            let line = |width: Length| {
                container(
                    iced::widget::Space::new()
                        .width(width)
                        .height(tab_outline_w()),
                )
                .style(|theme: &Theme| container::Style {
                    background: Some(Background::Color(chrome::accent(theme))),
                    ..Default::default()
                })
            };
            let line: Element<'_, Message> =
                match crate::ui::wrap_bar::recent_bounds(CONTEXTUAL_TAB_ID) {
                    Some(tab) => row![
                        line(Length::Fixed((tab.x + tab_outline_w()).max(0.0))),
                        iced::widget::Space::new()
                            .width(Length::Fixed((tab.width - 2.0 * tab_outline_w()).max(0.0))),
                        line(Fill),
                    ]
                    .into(),
                    None => line(Fill).into(),
                };
            iced::widget::stack![tool_bar, line].into()
        } else {
            tool_bar
        };

        if is_start {
            iced::widget::stack![tool_bar, start_shield(chrome::page)].into()
        } else {
            tool_bar
        }
    }

    // ── Dropdown overlay ──────────────────────────────────────────────────

    /// Place `panel` (`w` wide) under dropdown `id`, closing on a click
    /// outside it.
    pub fn place_dropdown<'a>(
        &self,
        id: &str,
        panel: Element<'a, Message>,
        w: f32,
        win_w: f32,
    ) -> Element<'a, Message> {
        let (align_right, h_pad, top) = self.dd_anchor(id, w, win_w);
        dropdown_backdrop(position_ribbon_dropdown(panel, align_right, h_pad, top))
    }

    /// A popover `panel` hanging under the button `id`, its right edge
    /// lined up with the button's; without the button (no title bar of the
    /// app's own), under the search box. A press outside it closes it.
    pub fn place_popover<'a>(
        &self,
        id: &str,
        panel: Element<'a, Message>,
        win_w: f32,
    ) -> Element<'a, Message> {
        let bounds = crate::ui::wrap_bar::dropdown_bounds(id)
            .or_else(|| crate::ui::wrap_bar::dropdown_bounds(TAB_ROW_SEARCH_ID));
        let (right, top) = match bounds {
            Some(b) => ((win_w - (b.x + b.width)).max(0.0), b.y + b.height),
            None => (0.0, self.tab_bar_height()),
        };
        dropdown_backdrop(position_ribbon_dropdown(panel, true, right, top))
    }

    pub fn dropdown_overlay(
        &self,
        undo_labels: &[String],
        redo_labels: &[String],
        win: (f32, f32),
        is_start: bool,
        recent_colors: &[AcadColor],
        recent_files: &[std::path::PathBuf],
        recent_pinned: usize,
        drawings: &[(usize, String, bool)],
    ) -> Option<Element<'_, Message>> {
        let open_id = self.open_dropdown.as_deref()?;
        let overlay = |id: &str| {
            self.overlay_for(
                id,
                undo_labels,
                redo_labels,
                win,
                is_start,
                recent_colors,
                recent_files,
                recent_pinned,
                drawings,
            )
        };
        let base = overlay(open_id)?;
        // A list opened inside the slide-out shows over it.
        match self.slide_list.as_deref().and_then(overlay) {
            Some(list) => Some(
                iced::widget::stack([base, list])
                    .width(iced::Fill)
                    .height(iced::Fill)
                    .into(),
            ),
            None => Some(base),
        }
    }

    /// The overlay of dropdown `open_id`.
    #[allow(clippy::too_many_arguments)]
    fn overlay_for(
        &self,
        open_id: &str,
        undo_labels: &[String],
        redo_labels: &[String],
        win: (f32, f32),
        is_start: bool,
        recent_colors: &[AcadColor],
        recent_files: &[std::path::PathBuf],
        recent_pinned: usize,
        drawings: &[(usize, String, bool)],
    ) -> Option<Element<'_, Message>> {
        if open_id == APP_MENU_ID {
            return Some(self.app_menu(recent_files, recent_pinned, win));
        }
        if let Some(menu) = self.qat_overlay(open_id, win, is_start, drawings) {
            return Some(menu);
        }
        // The minimize button belongs to the tab row, which the Start tab
        // keeps; the tools' dropdowns need a drawing.
        if open_id == minimize::MINIMIZE_MENU_ID {
            return Some(self.minimize_menu(win));
        }
        if is_start {
            return None;
        }

        if self.owns_dropdown(open_id) {
            return Some(draw_panel::overlay(self, open_id, win));
        }
        if let Some(overlay) = self.user_slide_overlay(open_id, win) {
            return Some(overlay);
        }

        let history = widgets::history_base(open_id);
        if history == UNDO_HISTORY_ID || history == REDO_HISTORY_ID {
            let is_undo = history == UNDO_HISTORY_ID;
            let labels = if is_undo { undo_labels } else { redo_labels };
            return self.history_overlay(open_id, is_undo, labels, win);
        }

        // A list on the Quick Access Toolbar opens its ribbon list's
        // dropdown, under itself.
        let list = qat::list_source(open_id).unwrap_or(open_id);

        if list == LAYER_COMBO_ID {
            return self.layer_combo_overlay(open_id, win);
        }
        if let Some(target) = open_id.strip_prefix("LAYER_COLOR:") {
            let (anchor, layer_name) = target
                .split_once(':')
                .unwrap_or((target, self.active_layer.as_str()));
            let layer = self.layer_infos.iter().find(|l| l.name == layer_name)?;
            let color = layer.stored_color;
            let panel = color_dropdown::layer_color_dropdown_panel(
                color,
                recent_colors,
                layer.name.clone(),
            );
            let (right, pad, top) = self.dd_anchor(anchor, color_dropdown::PANEL_W, win.0);
            return Some(dropdown_backdrop(position_ribbon_dropdown(
                panel, right, pad, top,
            )));
        }

        if list == widgets::DIM_LAYER_COMBO {
            return Some(self.annotation_layer_overlay(
                open_id,
                &self.dim_layer,
                |v0| Message::Ribbon(RibbonMsg::DimLayer(v0)),
                win,
            ));
        }
        if list == widgets::TEXT_LAYER_COMBO {
            return Some(self.annotation_layer_overlay(
                open_id,
                &self.text_layer,
                |v0| Message::Ribbon(RibbonMsg::TextLayer(v0)),
                win,
            ));
        }
        if list == widgets::CENTER_LAYER_COMBO {
            return Some(self.annotation_layer_overlay(
                open_id,
                &self.center_layer,
                |v0| Message::Ribbon(RibbonMsg::CenterLayer(v0)),
                win,
            ));
        }
        if list == widgets::MLEADER_LAYER_COMBO {
            return Some(self.annotation_layer_overlay(
                open_id,
                &self.mleader_layer,
                |v0| Message::Ribbon(RibbonMsg::MLeaderLayer(v0)),
                win,
            ));
        }

        if list == PROP_COLOR_ID {
            return self.prop_color_overlay(open_id, win, recent_colors);
        }
        if list == PROP_LINETYPE_ID {
            return self.prop_linetype_overlay(open_id, win);
        }
        if list == PROP_LW_ID {
            return self.prop_lw_overlay(open_id, win);
        }

        // Style combo dropdowns (annotate tab) float as overlays so the list
        // isn't clipped by the fixed ribbon-row height, the way the Draw-tab
        // dropdowns already are. (#153)
        if let Some(ov) = self.style_combo_overlay(list, open_id, win) {
            return Some(ov);
        }

        self.tool_dropdown_list(open_id, win)
    }

    /// The undo or redo history list under its split button: a press on a
    /// row undoes or redoes every step down to it.
    fn history_overlay(
        &self,
        open_id: &str,
        is_undo: bool,
        labels: &[String],
        win: (f32, f32),
    ) -> Option<Element<'_, Message>> {
        if labels.is_empty() {
            return None;
        }

        use crate::ui::dropdown_list::{DropdownList, DropdownRow};
        let rows: Vec<DropdownRow<Message>> = labels
            .iter()
            .enumerate()
            .map(|(idx, label)| {
                let step = idx + 1;
                let msg = if is_undo {
                    Message::History(HistoryMsg::UndoMany(step))
                } else {
                    Message::History(HistoryMsg::RedoMany(step))
                };
                let btn = button(text(label.clone()).size(ui_text::UI))
                    .on_press(msg.clone())
                    .style(crate::ui::kit::dropdown_row_style)
                    .width(Fill)
                    .padding([5, 10]);
                DropdownRow::item(btn, label.clone(), msg)
            })
            .collect();

        let list = DropdownList::new(rows)
            .selected(Some(0))
            .on_escape(Message::Panels(PanelsMsg::CloseRibbonDropdown));
        let panel = container(list)
            .style(crate::ui::kit::menu::frame_style)
            .width(Length::Fixed(170.0));

        let (align_right, h_pad, top) = self.dd_anchor(open_id, 170.0, win.0);
        let positioned = position_ribbon_dropdown(panel.into(), align_right, h_pad, top);

        Some(dropdown_backdrop(positioned))
    }

    /// Remember where the list of split button `id` draws its lines.
    fn keep_breaks(&self, id: &'static str, breaks: &[usize]) {
        let mut kept = self.list_breaks.borrow_mut();
        if breaks.is_empty() {
            kept.remove(id);
        } else {
            kept.insert(id, breaks.to_vec());
        }
    }

    /// The items the list of split button `id` draws a line above.
    fn breaks_of(&self, id: &str) -> Vec<usize> {
        self.list_breaks
            .borrow()
            .get(id)
            .cloned()
            .unwrap_or_default()
    }

    /// The list of the tool dropdown `open_id` of the tab on show or of a
    /// floating panel, under it.
    pub(super) fn tool_dropdown_list(
        &self,
        open_id: &str,
        win: (f32, f32),
    ) -> Option<Element<'_, Message>> {
        // The tab's panels, and the floating ones, whose dropdowns open from
        // any tab.
        let floating = self.floating_groups();
        let tools = self
            .groups_for(self.active)
            .chain(floating.iter().map(|(_, group, _)| *group))
            .flat_map(|group| &group.tools)
            .chain(self.slide_out_lists());
        let mut items_list: Option<Vec<(&'static str, &'static str, IconKind)>> = None;
        let mut dd_default = "";
        let mut dd_id: &'static str = "";

        for item in tools {
            let (id, items, default) = match item {
                RibbonItem::Dropdown {
                    id, items, default, ..
                }
                | RibbonItem::LabeledDropdown {
                    id, items, default, ..
                }
                | RibbonItem::LargeDropdown {
                    id, items, default, ..
                }
                | RibbonItem::MediumDropdown {
                    id, items, default, ..
                } => (*id, items, *default),
                _ => continue,
            };
            if id == open_id {
                items_list = Some(items.clone());
                dd_default = default;
                dd_id = id;
                break;
            }
        }
        let items = items_list?;
        // A list whose face does not follow the choice lights no item.
        let last_cmd = match dd_default {
            "" => "",
            _ if self.no_follow.borrow().contains(dd_id) => "",
            _ => self.last_cmd.get(dd_id).copied().unwrap_or(dd_default),
        };

        let (panel, panel_w) =
            dropdown_list(dd_id, &items, &self.breaks_of(dd_id), last_cmd, |cmd| {
                Message::DropdownSelectItem {
                    dropdown_id: dd_id,
                    cmd,
                }
            });
        let (align_right, h_pad, top) = self.dd_anchor(open_id, panel_w, win.0);
        Some(dropdown_backdrop(position_ribbon_dropdown(
            panel,
            align_right,
            h_pad,
            top,
        )))
    }

    /// The colour of the DIMLAYER layer, `None` for Use Current.
    fn dim_layer_color(&self) -> Option<iced::Color> {
        self.layer_color(&self.dim_layer)
    }

    /// The colour of the CENTERLAYER layer, `None` for Use Current.
    pub(super) fn center_layer_color(&self) -> Option<iced::Color> {
        self.layer_color(&self.center_layer)
    }

    /// The colour of layer `name`, `None` for Use Current (empty).
    pub(super) fn layer_color(&self, name: &str) -> Option<iced::Color> {
        if name.is_empty() {
            return None;
        }
        self.layer_infos
            .iter()
            .find(|info| info.name.eq_ignore_ascii_case(name))
            .map(|info| info.color)
    }

    /// An Annotate layer list (`id`, Dimensions or Leaders): Use Current,
    /// then the drawing's layers; a pick sends `pick`.
    fn annotation_layer_overlay(
        &self,
        id: &str,
        current: &str,
        pick: fn(String) -> Message,
        win: (f32, f32),
    ) -> Element<'_, Message> {
        use crate::ui::dropdown_list::{DropdownList, DropdownRow};
        const W: f32 = 220.0;
        let current = current.to_string();
        let entry = |value: String, label: String, color: Option<iced::Color>| {
            let on = value.eq_ignore_ascii_case(&current);
            let swatch: Element<'_, Message> = match color {
                Some(color) => container(text(""))
                    .width(10)
                    .height(10)
                    .style(move |_: &Theme| container::Style {
                        background: Some(color.into()),
                        border: Border {
                            color: iced::Color::from_rgba(0.0, 0.0, 0.0, 0.5),
                            width: crate::ui::icons::hairline(),
                            radius: 2.0.into(),
                        },
                        ..Default::default()
                    })
                    .into(),
                None => iced::widget::Space::new().width(10).height(10).into(),
            };
            let msg = pick(value);
            let item: Element<'_, Message> = button(
                row![
                    crate::ui::icons::themed_check_cell(on),
                    swatch,
                    crate::ui::kit::one_line_middle(text(label.clone())).size(ui_text::UI)
                ]
                .spacing(6)
                .align_y(iced::Center),
            )
            .on_press(msg.clone())
            .style(crate::ui::kit::dropdown_row_style)
            .width(Fill)
            .padding([3, 8])
            .into();
            (on, DropdownRow::item(item, label, msg))
        };
        let mut initial_selected: Option<usize> = None;
        let mut rows: Vec<DropdownRow<'_, Message>> =
            Vec::with_capacity(self.layer_infos.len() + 1);
        let (on_cur, first_row) = entry(String::new(), t!("Use Current").into_owned(), None);
        if on_cur {
            initial_selected = Some(0);
        }
        rows.push(first_row);
        for info in &self.layer_infos {
            let (on, row) = entry(info.name.clone(), info.name.clone(), Some(info.color));
            if on && initial_selected.is_none() {
                initial_selected = Some(rows.len());
            }
            rows.push(row);
        }
        let list_height = ((self.layer_infos.len() + 1) as f32 * 24.0).min(260.0);
        let list =
            DropdownList::with_options(rows, Length::Fixed(list_height), Length::Fill, 1.0, 0.0)
                .selected(initial_selected)
                .on_escape(Message::Panels(PanelsMsg::CloseRibbonDropdown));
        let panel = container(list)
            .style(crate::ui::kit::menu::frame_style)
            .padding(2)
            .width(Length::Fixed(W));
        let (align_right, h_pad, top) = self.dd_anchor(id, W, win.0);
        dropdown_backdrop(position_ribbon_dropdown(
            panel.into(),
            align_right,
            h_pad,
            top,
        ))
    }

    /// The layer list under the layer combo `id` (the ribbon's or the Quick
    /// Access Toolbar's).
    fn layer_combo_overlay(&self, id: &str, win: (f32, f32)) -> Option<Element<'_, Message>> {
        use crate::ui::dropdown_list::DropdownList;
        // Each layer icon is its own button so state toggles and colour edits
        // do not bubble up to the row's make-active handler (#133).
        let icon_btn = |bytes: &'static [u8], msg: Message| -> Element<'_, Message> {
            button(crate::ui::icons::tool(bytes, SMALL_ICON))
                .on_press(msg)
                .style(crate::ui::kit::dropdown_row_style)
                .padding([2, 4])
                .into()
        };
        let filtered = !self.layer_filter.is_empty();
        let count = if filtered {
            self.layer_matches.len()
        } else {
            self.layer_infos.len()
        };
        let info_at = move |idx: usize| {
            let source = if filtered {
                self.layer_matches[idx]
            } else {
                idx
            };
            &self.layer_infos[source]
        };
        let row = |idx| {
            let info = info_at(idx);
            let lc = info.color;
            let lv = info.visible;
            let lf = info.frozen;
            let ll = info.locked;

            let swatch = container(text(""))
                .style(move |theme: &Theme| container::Style {
                    background: Some(Background::Color(lc)),
                    border: Border {
                        color: chrome::border(theme),
                        width: crate::ui::icons::hairline(),
                        radius: 1.0.into(),
                    },
                    ..Default::default()
                })
                .width(12)
                .height(12);
            let color = button(container(swatch).center(Length::Fixed(SMALL_ICON)))
                .on_press(Message::Panels(PanelsMsg::ToggleRibbonDropdown(format!(
                    "LAYER_COLOR:{id}:{}",
                    info.name
                ))))
                .style(crate::ui::kit::dropdown_row_style)
                .padding([2, 4]);

            let vis = icon_btn(
                crate::ui::icons::layer_visible(lv),
                Message::Layer(LayerMsg::ToggleVisible(info.name.clone())),
            );
            let freeze = icon_btn(
                crate::ui::icons::layer_freeze(lf),
                Message::Layer(LayerMsg::ToggleFreeze(info.name.clone())),
            );
            let lock = icon_btn(
                crate::ui::icons::layer_lock(ll),
                Message::Layer(LayerMsg::ToggleLock(info.name.clone())),
            );
            // Freeze in the current viewport only (#1466).
            let vp_freeze = info.vp_frozen.map(|(column, frozen)| {
                icon_btn(
                    crate::ui::icons::layer_vp_freeze(frozen),
                    Message::Layer(LayerMsg::ToggleVpFreeze(info.name.clone(), column)),
                )
            });
            // The tick marks the drawing's current layer; the list opens on
            // the displayed one (the selection's layer).
            let checkmark: Element<'_, Message> =
                crate::ui::icons::themed_check_cell(info.name == self.current_layer);
            let label = crate::ui::kit::one_line_middle(text(&info.name)).size(ui_text::UI);

            // The label area selects the layer as active; the
            // icon buttons above handle their own toggles.
            let select = button(label)
                .on_press(Message::Ribbon(RibbonMsg::LayerChanged(info.name.clone())))
                .style(crate::ui::kit::dropdown_row_style)
                .width(Fill)
                .padding([4, 4]);

            let row_el: Element<'_, Message> = container(
                // The tick sits after the name, so the state icons line up
                // with the closed combo's (#5080).
                row![
                    row![vis, freeze].push(vp_freeze).push(lock).push(color).align_y(iced::Center),
                    select,
                    checkmark
                ]
                .spacing(5)
                .align_y(iced::Center),
            )
            .padding([0, 4])
            .height(LAYER_ROW_HEIGHT)
            .align_y(iced::Center)
            .into();
            (info.name.as_str(), row_el)
        };

        // Preserve the full scroll extent, including rows outside the visible window.
        let list_h = (count.max(1) as f32 * LAYER_ROW_HEIGHT).min(LAYER_LIST_HEIGHT);
        // Search box (#343): filters the list live as the user types.
        // ArrowUp / ArrowDown move the highlight through matches; Enter picks
        // the highlighted layer (defaulting to the first match when filtering).
        let search = iced::widget::text_input(t!("Search layers…").as_ref(), &self.layer_filter)
            .id(iced::widget::Id::new(widgets::LAYER_SEARCH_ID))
            .on_input(|v0| Message::Ribbon(RibbonMsg::LayerFilterChanged(v0)))
            .size(ui_text::UI)
            .padding([4, 6]);
        let list = DropdownList::windowed(
            count,
            LAYER_ROW_HEIGHT,
            list_h,
            self.layer_list_offset,
            &self.layer_filter,
            row,
            move |idx| Message::Ribbon(RibbonMsg::LayerChanged(info_at(idx).name.clone())),
            |offset| Message::Ribbon(RibbonMsg::LayerListScrolled(offset)),
        )
        .selected(self.layer_initial_row)
        .on_escape(Message::Panels(PanelsMsg::CloseRibbonDropdown));
        // Saved layer states restore with one click, as the manager's
        // Restore does.
        let states = column(self.layer_states.iter().map(|name| {
            button(crate::ui::kit::one_line_middle(text(name)).size(ui_text::UI))
                .on_press(Message::Ribbon(RibbonMsg::LayerStateRestore(name.clone())))
                .style(crate::ui::kit::dropdown_row_style)
                .width(Fill)
                .padding([4, 26])
                .into()
        }));
        let panel = container(
            column![
                container(search).padding([4, 4]),
                list,
                states,
            ]
            .spacing(2),
        )
        .style(crate::ui::kit::menu::frame_style)
        .width(Length::Fixed(300.0));

        let (align_right, h_pad, top) = self.dd_anchor(id, 300.0, win.0);
        let positioned = position_ribbon_dropdown(panel.into(), align_right, h_pad, top);

        Some(dropdown_backdrop(positioned))
    }

    /// Floating popup for a ribbon style combo (text / dimension /
    /// multileader / table style). Returns `None` when `open_id` is not a
    /// style combo. Built as an overlay — like the layer combo and the
    /// Draw-tab dropdowns — so the list grows to fit its entries instead of
    /// being clipped to the ribbon-row height. (#153)
    /// `anchor` is the combo it opens under: the ribbon's, or its copy on
    /// the Quick Access Toolbar, which opens it from any tab.
    fn style_combo_overlay(
        &self,
        open_id: &str,
        anchor: &str,
        win: (f32, f32),
    ) -> Option<Element<'_, Message>> {
        // The style list `open_id` names, wherever it is drawn: a panel's
        // list, a toolbar's or the Quick Access Toolbar's copy.
        let found = [
            crate::ui::cui::ControlKind::TextStyle,
            crate::ui::cui::ControlKind::DimStyle,
            crate::ui::cui::ControlKind::MleaderStyle,
            crate::ui::cui::ControlKind::TableStyle,
        ]
        .into_iter()
        .filter_map(native::style_combo)
        .find(|(_, combo_id, _)| *combo_id == open_id)
        .map(|(style_key, _, manager)| (style_key, Some(manager)));
        let (style_key, manager_cmd) = found?;

        let ctx = self.style_context();
        let active = ctx.shown_for(style_key);

        use crate::ui::dropdown_list::{DropdownList, DropdownRow};
        let mut initial_selected: Option<usize> = None;
        let mut rows: Vec<DropdownRow<Message>> = ctx
            .names_for(style_key)
            .iter()
            .enumerate()
            .map(|(idx, name)| {
                let is_sel = name.eq_ignore_ascii_case(active);
                if is_sel && initial_selected.is_none() {
                    initial_selected = Some(idx);
                }
                let n = name.clone();
                let msg = Message::Ribbon(RibbonMsg::StyleChanged {
                    key: style_key,
                    name: n,
                });
                let checkmark: Element<Message> = crate::ui::icons::themed_check_cell(is_sel);
                let btn = button(
                    row![checkmark, text(name.clone()).size(ui_text::UI),]
                        .spacing(4)
                        .align_y(iced::Center),
                )
                .on_press(msg.clone())
                .style(crate::ui::kit::dropdown_row_style)
                .width(Fill)
                .padding([4, 10]);
                DropdownRow::item(btn, name.clone(), msg)
            })
            .collect();

        if let Some(mgr) = manager_cmd {
            let label = t!("Manage…").into_owned();
            let msg = Message::Command(mgr.to_string());
            rows.push(DropdownRow::item(
                button(text(label.clone()).size(ui_text::UI))
                    .on_press(msg.clone())
                    .style(crate::ui::kit::dropdown_row_style)
                    .width(Fill)
                    .padding([4, 10]),
                label,
                msg,
            ));
        }

        let list = DropdownList::new(rows)
            .selected(initial_selected)
            .on_escape(Message::Panels(PanelsMsg::CloseRibbonDropdown));
        let panel = container(list)
            .style(crate::ui::kit::menu::frame_style)
            .width(Length::Fixed(LARGE_W * 2.3));

        let (align_right, h_pad, top) = self.dd_anchor(anchor, LARGE_W * 2.3, win.0);
        Some(dropdown_backdrop(position_ribbon_dropdown(
            panel.into(),
            align_right,
            h_pad,
            top,
        )))
    }

    fn prop_color_overlay(
        &self,
        anchor: &str,
        win: (f32, f32),
        recent_colors: &[AcadColor],
    ) -> Option<Element<'_, Message>> {
        let panel = color_dropdown::color_dropdown_panel(
            self.active_color,
            recent_colors,
            self.active_layer_color(),
        );

        let (align_right, h_pad, top) = self.dd_anchor(anchor, color_dropdown::PANEL_W, win.0);
        Some(dropdown_backdrop(position_ribbon_dropdown(
            panel,
            align_right,
            h_pad,
            top,
        )))
    }

    fn prop_linetype_overlay(&self, anchor: &str, win: (f32, f32)) -> Option<Element<'_, Message>> {
        let active_lt = &self.active_linetype;

        let mut items: Vec<LinetypeItem> = vec![
            LinetypeItem {
                name: "ByLayer".to_string(),
                art: String::new(),
            },
            LinetypeItem {
                name: "ByBlock".to_string(),
                art: String::new(),
            },
        ];
        for lt in &self.available_linetypes {
            if lt.name != "ByLayer" && lt.name != "ByBlock" {
                items.push(lt.clone());
            }
        }

        use crate::ui::dropdown_list::{DropdownList, DropdownRow};
        let mut initial_selected: Option<usize> = None;
        let rows: Vec<DropdownRow<Message>> = items
            .into_iter()
            .enumerate()
            .map(|(idx, lt)| {
                let is_cur = lt.name == *active_lt;
                if is_cur && initial_selected.is_none() {
                    initial_selected = Some(idx);
                }
                let check: Element<'_, Message> = crate::ui::icons::themed_check_cell(is_cur);
                let disp = linetype_display_name(&lt.name);
                let name_col = text(disp.clone())
                    .size(ui_text::UI)
                    .width(Length::Fixed(90.0));
                let art_col = text(lt.art.clone()).size(9).style(muted_text_style);
                let msg = Message::Ribbon(RibbonMsg::LinetypeChanged(lt.name));
                let btn = button(
                    row![check, name_col, art_col]
                        .spacing(4)
                        .align_y(iced::Center),
                )
                .on_press(msg.clone())
                .style(crate::ui::kit::dropdown_row_style)
                .width(Fill)
                .padding([4, 6]);
                DropdownRow::item(btn, disp, msg)
            })
            .collect();

        let dd_list =
            DropdownList::with_options(rows, Length::Fixed(200.0), Length::Fill, 0.0, 0.0)
                .selected(initial_selected)
                .on_escape(Message::Panels(PanelsMsg::CloseRibbonDropdown));
        let list = container(dd_list)
            .style(crate::ui::kit::menu::frame_style)
            .width(Length::Fixed(220.0));

        let (align_right, h_pad, top) = self.dd_anchor(anchor, 220.0, win.0);
        Some(dropdown_backdrop(position_ribbon_dropdown(
            list.into(),
            align_right,
            h_pad,
            top,
        )))
    }

    fn prop_lw_overlay(&self, anchor: &str, win: (f32, f32)) -> Option<Element<'_, Message>> {
        use crate::ui::dropdown_list::{DropdownList, DropdownRow};
        let active_lw = self.active_lineweight;
        let mut initial_selected: Option<usize> = None;
        let rows: Vec<DropdownRow<Message>> = lw_options()
            .into_iter()
            .enumerate()
            .map(|(idx, item)| {
                let is_cur = Some(item.0) == active_lw;
                if is_cur && initial_selected.is_none() {
                    initial_selected = Some(idx);
                }
                let label = item.to_string();
                let check: Element<'_, Message> = crate::ui::icons::themed_check_cell(is_cur);
                let msg = Message::Ribbon(RibbonMsg::LineweightChanged(item.0));
                let btn = button(
                    row![check, text(label.clone()).size(ui_text::UI)]
                        .spacing(5)
                        .align_y(iced::Center),
                )
                .on_press(msg.clone())
                .style(crate::ui::kit::dropdown_row_style)
                .width(Fill)
                .padding([4, 8]);
                DropdownRow::item(btn, label, msg)
            })
            .collect();

        let list = DropdownList::new(rows)
            .selected(initial_selected)
            .on_escape(Message::Panels(PanelsMsg::CloseRibbonDropdown));
        let panel = container(list)
            .style(crate::ui::kit::menu::frame_style)
            .width(Length::Fixed(140.0));

        let (align_right, h_pad, top) = self.dd_anchor(anchor, 140.0, win.0);
        Some(dropdown_backdrop(position_ribbon_dropdown(
            panel.into(),
            align_right,
            h_pad,
            top,
        )))
    }
}

/// How a panel shows its title strip.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Strip {
    /// The title strip, with the title.
    Titled,
    /// Panel titles are off: a thin strip without text.
    Thin,
    /// A collapsed or minimized panel's peek: the thin strip, whose click
    /// shows the extra tools inside the peek.
    Peek,
    /// No strip: a peek's panel while its extra tools show under it.
    Bare,
}

/// The list of the ribbon dropdown `dd_id`: each of `items` with its large
/// icon and name, `current` lit, a line above those at `breaks`. Returns
/// the list and its width, as wide as the longest name.
fn dropdown_list<'a>(
    dd_id: &'static str,
    items: &[(&'static str, &'static str, IconKind)],
    breaks: &[usize],
    current: &str,
    pick: impl Fn(&'static str) -> Message,
) -> (Element<'a, Message>, f32) {
    use crate::ui::dropdown_list::{DropdownList, DropdownRow};
    let last_cmd = current;
    let mut rows: Vec<DropdownRow<Message>> = Vec::with_capacity(items.len() + 1);
    let mut initial_selected: Option<usize> = None;
    // Each item: its large icon and its name, the current one lit.
    for (index, (cmd, label, item_icon)) in items.iter().enumerate() {
        if index > 0 && breaks.contains(&index) {
            rows.push(DropdownRow::header(crate::ui::kit::menu::entry(
                crate::ui::kit::menu::Item::Separator,
            )));
        }
        let is_current = *cmd == last_cmd;
        let disabled = widgets::is_disabled_item(cmd);
        // A setting the item switches shows a check mark while it is on.
        let item_icon = if text_editor::lit(cmd) || hatch_tab::lit(cmd) || image_tab::lit(cmd) {
            IconKind::Glyph("✓")
        } else {
            *item_icon
        };
        let icon_el: Element<Message> = container(make_icon(item_icon, LARGE_ICON))
            .width(Length::Fixed(LARGE_ICON))
            .into();
        let translated = t!(*label).into_owned();
        let label_el = text(translated.clone())
            .size(DD_LABEL)
            .wrapping(iced::advanced::text::Wrapping::None)
            .style(move |theme: &Theme| iced::widget::text::Style {
                color: disabled.then_some(chrome::muted(theme)),
            });
        let label_el = keytips::label_anchor(
            || keytips::label_id(&keytips::item_anchor(dd_id, cmd)),
            label_el,
        );
        let msg = (!disabled).then(|| pick(cmd));
        let item = button(
            row![icon_el, label_el]
                .spacing(DD_GAP)
                .align_y(iced::Center),
        )
        .on_press_maybe(msg.clone())
        .style(move |theme: &Theme, status| {
            if is_current && !matches!(status, button::Status::Hovered) {
                crate::ui::kit::dropdown_row_style(theme, button::Status::Hovered)
            } else {
                crate::ui::kit::dropdown_row_style(theme, status)
            }
        })
        .width(Fill)
        .padding(DD_PAD);
        // An item says its name itself; one with a preview shows it beside
        // the list, under its full tooltip.
        let item: Element<Message> = if preview::plays(cmd) {
            preview::tooltip(
                item,
                widgets::tool_tip_text(&translated, cmd),
                cmd,
                crate::ui::kit::TipPosition::Right,
                metrics::TIP_GAP,
            )
        } else {
            item.into()
        };
        let anchored = keytips::anchor_with(|| keytips::item_anchor(dd_id, cmd), item);
        if let Some(msg) = msg {
            if is_current && initial_selected.is_none() {
                initial_selected = Some(rows.len());
            }
            rows.push(DropdownRow::item(anchored, translated, msg));
        } else {
            rows.push(DropdownRow::header(anchored));
        }
    }
    // As wide as the longest name, as the right-click menus are.
    let longest = items
        .iter()
        .map(|(_, label, _)| crate::ui::style::text_metrics::width(&t!(*label), DD_LABEL, false))
        .fold(0.0, f32::max);
    let panel_w = DD_PAD.left + LARGE_ICON + DD_GAP + longest + DD_PAD.right + 2.0;

    let list = DropdownList::new(rows)
        .selected(initial_selected)
        .on_escape(Message::Panels(PanelsMsg::CloseRibbonDropdown));
    let panel = container(list)
        .style(crate::ui::kit::menu::frame_style)
        .width(Length::Fixed(panel_w));
    (panel.into(), panel_w)
}

/// Render a single ribbon panel (tools + group label), fixed `TOOL_BAR_H` tall.
/// When `compact`, large tools/dropdowns are drawn as small icon columns and
/// the small ones without their names.
#[allow(clippy::too_many_arguments)]
fn render_group<'a>(
    compact: bool,
    group: &RibbonGroup,
    key: &str,
    strip: Strip,
    look: draw_panel::SlideLook,
    follow: bool,
    lead: Vec<Element<'a, Message>>,
    active_tool: &Option<String>,
    open_dd: &Option<String>,
    last_cmd: &HashMap<&'static str, &'static str>,
    state: widgets::ToggleState<'_>,
    layer_infos: &'a [LayerInfo],
    active_layer: &'a str,
    active_color: Option<AcadColor>,
    active_linetype: &'a str,
    active_lineweight: Option<LineWeight>,
    style_ctx: &StyleContext<'_>,
) -> Element<'a, Message> {
    let mut items_row: Vec<Element<Message>> = lead;
    let mut small_buf: Vec<Element<Message>> = Vec::new();
    let mut medium_buf: Vec<Element<Message>> = Vec::new();

    let ctx = widgets::RenderCtx {
        active_tool,
        open_dd,
        last_cmd,
        state,
        layer_infos,
        active_layer,
        active_color,
        active_linetype,
        active_lineweight,
        style_ctx,
        compact,
    };

    let mut tools = group.tools.iter().peekable();
    while let Some(item) = tools.next() {
        // Medium buttons stand in columns of two; a compact panel draws them
        // small, as its large ones.
        let is_medium = !compact
            && matches!(
                item,
                RibbonItem::MediumTool { .. } | RibbonItem::MediumDropdown { .. }
            );
        if is_medium {
            flush_small_col(&mut small_buf, &mut items_row);
            medium_buf.push(widgets::render_medium(
                item,
                active_tool,
                open_dd,
                last_cmd,
                state,
            ));
            if medium_buf.len() == 2 {
                flush_small_col(&mut medium_buf, &mut items_row);
            }
            continue;
        }
        flush_small_col(&mut medium_buf, &mut items_row);
        // Dimensions: the small tools after the style / layer lists are their
        // bottom row (Linear, Quick, Continue), not a column of their own.
        if !compact
            && matches!(
                item,
                RibbonItem::StyleComboGroup {
                    style_key: crate::modules::StyleKey::DimStyle,
                    ..
                }
            )
        {
            flush_small_col(&mut small_buf, &mut items_row);
            let mut below = Vec::new();
            while let Some(next) = tools.next_if(|next| {
                matches!(
                    next,
                    RibbonItem::LabeledTool(_) | RibbonItem::LabeledDropdown { .. }
                )
            }) {
                below.push(widgets::render_row_item(
                    next,
                    active_tool,
                    open_dd,
                    last_cmd,
                    state,
                ));
            }
            items_row.push(widgets::render_large_with(item, &ctx, below));
            continue;
        }
        let is_large = match item {
            RibbonItem::LargeTool(_) | RibbonItem::LargeDropdown { .. } => !compact,
            RibbonItem::ToolGrid { .. }
            | RibbonItem::LayerComboGroup { .. }
            | RibbonItem::PropertiesGroup { .. }
            | RibbonItem::StyleComboGroup { .. } => true,
            _ => false,
        };

        if is_large {
            flush_small_col(&mut small_buf, &mut items_row);
            items_row.push(render_large(item, &ctx));
        } else {
            // A compact panel drops the names before it folds into a button.
            let short = compact.then(|| widgets::without_name(item));
            small_buf.push(render_small(
                short.as_ref().unwrap_or(item),
                active_tool,
                open_dd,
                last_cmd,
                state,
            ));
            if small_buf.len() == 3 {
                flush_small_col(&mut small_buf, &mut items_row);
            }
        }
    }
    flush_small_col(&mut medium_buf, &mut items_row);
    flush_small_col(&mut small_buf, &mut items_row);
    // The Text Editor's Style and Formatting panels, and the Hatch tab's,
    // end with lists and boxes drawn from the open editor or command.
    if let Some(trail) = text_editor::trail(key)
        .or_else(|| hatch_tab::trail(key))
        .or_else(|| image_tab::trail(key))
    {
        items_row.push(trail);
    }

    let tools_el = items_row.into_iter().fold(
        row![]
            .spacing(2)
            .height(Length::Fixed(LARGE_H))
            .align_y(iced::Top),
        |r, e| r.push(e),
    );

    // The tools sit as far from the tool area's top edge as from the title
    // strip's top line, within a pixel.
    let body = container(tools_el).padding(Padding {
        top: metrics::CONTENT_PAD_TOP,
        right: metrics::CONTENT_PAD_SIDE,
        bottom: metrics::CONTENT_PAD_BOTTOM,
        left: metrics::CONTENT_PAD_SIDE,
    });
    let body = body.height(metrics::CONTENT_H);
    let strip_h = match strip {
        Strip::Titled => PANEL_TITLE_H,
        Strip::Thin | Strip::Peek => metrics::THIN_STRIP_H,
        Strip::Bare => 0.0,
    };
    let (title, launcher, press) = if strip_h > 0.0 {
        let title = draw_panel::group_title(group.title, key, look, strip != Strip::Titled);
        (Some(title.row), title.launcher, title.press)
    } else {
        (None, None, None)
    };
    let panel = panel_frame::PanelFrame::new(body.into(), strip_h, launcher)
        .title(title)
        .lit(look == draw_panel::SlideLook::Open)
        .on_press(press);
    // A peek shows the extra tools inside itself.
    if matches!(strip, Strip::Peek | Strip::Bare) {
        return panel.into();
    }
    let Some(extras) = draw_panel::panel_for_group(key) else {
        return panel.into();
    };
    // A panel with a slide-out reports its body, which the slide-out opens
    // under, and where the pointer is, which closes it. While it is open
    // and not pinned, the panel is lit like the slide-out.
    let panel = container(panel).style(move |theme: &Theme| container::Style {
        background: (look == draw_panel::SlideLook::Open)
            .then(|| Background::Color(crate::ui::style::chrome::open_panel(theme))),
        ..Default::default()
    });
    let panel = draw_panel::told_of_pointer(panel, extras.key, follow);
    PosReport::owned(draw_panel::panel_box_id(key), panel).into()
}

/// The icon of a panel's first tool-like item, which its collapsed button and
/// minimized panel button show; digs into the composite groups so
/// Layers/Properties/Styles panels still get an icon.
fn first_tool_icon(group: &RibbonGroup) -> Option<IconKind> {
    group.tools.iter().find_map(|it| match it {
        RibbonItem::Tool(t)
        | RibbonItem::LabeledTool(t)
        | RibbonItem::LargeTool(t)
        | RibbonItem::MediumTool { tool: t, .. } => Some(t.icon),
        RibbonItem::Dropdown { icon, .. }
        | RibbonItem::LabeledDropdown { icon, .. }
        | RibbonItem::LargeDropdown { icon, .. }
        | RibbonItem::MediumDropdown { icon, .. } => Some(*icon),
        RibbonItem::PropertiesGroup { match_prop } => Some(match_prop.icon),
        RibbonItem::LayerComboGroup { row2, .. } => row2.first().map(|t| t.icon),
        RibbonItem::StyleComboGroup { rows, .. } => {
            rows.first().and_then(|r| r.first()).map(|t| t.icon)
        }
        RibbonItem::ToolGrid { columns } => columns
            .first()
            .and_then(|column| column.first())
            .map(|tool| tool.icon),
    })
}

/// An auto-collapsed panel: one large button with the icon of the panel's
/// first tool, its title and a ▾, as high as the tool area. A click, or the
/// pointer resting on it, opens the panel's peek under it (`minimized_popup`).
/// In the `tight` step the title wraps onto two lines, so the button is
/// narrower. With panel `titles` the title sits in the strip under the
/// button instead, as on the other panels, and the button keeps its icon
/// and ▾. It lights while one of the panel's tools runs (`holds`) and
/// shows hovered while its peek is `open`.
pub(super) fn collapsed_button<'a>(
    title: &'static str,
    icon: Option<IconKind>,
    titles: bool,
    tight: bool,
    open: bool,
    holds: bool,
) -> Element<'a, Message> {
    let localized_title = t!(title).into_owned();
    let icon: Element<'_, Message> = match icon {
        Some(icon) => make_icon(icon, LARGE_ICON),
        None => Space::new().width(LARGE_ICON).height(LARGE_ICON).into(),
    };
    let label = keytips::label_anchor(
        || keytips::label_id(&keytips::collapsed_anchor(title)),
        text(localized_title.clone())
            .size(PANEL_TITLE_SIZE)
            .align_x(iced::Center)
            .wrapping(if tight {
                iced::advanced::text::Wrapping::Word
            } else {
                iced::advanced::text::Wrapping::None
            }),
    );
    let opener = minimize::Opener::Panel(title);
    let (content, height, strip) = if titles {
        let content = column![icon, crate::ui::icons::dropdown_arrow()];
        // The title opens the peek too, as it did inside the button.
        let strip = mouse_area(container(label).center_y(PANEL_TITLE_H)).on_press(
            Message::RibbonMinimize(minimize::MinimizeMsg::Click(opener)),
        );
        (content, LARGE_H, Some(strip))
    } else {
        let content = column![icon, label, crate::ui::icons::dropdown_arrow()];
        (content, metrics::COLLAPSED_UNTITLED_H, None)
    };
    let content = content.align_x(iced::Center).spacing(metrics::GAP);
    let face = button(content)
        .on_press(Message::RibbonMinimize(minimize::MinimizeMsg::Click(
            opener,
        )))
        .style(move |theme: &Theme, status| {
            let status = if open && !holds {
                button::Status::Hovered
            } else {
                status
            };
            tool_btn_style(theme, holds, status)
        })
        .height(height)
        .padding(Padding {
            top: metrics::LARGE_PAD_TOP,
            ..Padding::from([0.0, metrics::CONTENT_PAD_SIDE])
        });
    let face = if tight && !titles {
        // Narrow: as wide as the title's longest word.
        face.into()
    } else {
        // The title is drawn on one line, so the button is as wide as that
        // line; measured as a wrapping label it overlapped its neighbour.
        automatic_one_line_button(localized_title, face.into())
    };
    let face = mouse_area(face)
        .on_enter(Message::RibbonMinimize(minimize::MinimizeMsg::EnterOpener(
            opener,
        )))
        .on_exit(Message::RibbonMinimize(minimize::MinimizeMsg::LeaveOpener(
            opener,
        )));
    let face: Element<'a, Message> = match strip {
        Some(strip) => {
            let body = container(face).padding(Padding {
                top: metrics::CONTENT_PAD_TOP,
                right: metrics::CONTENT_PAD_SIDE,
                bottom: metrics::CONTENT_PAD_BOTTOM,
                left: metrics::CONTENT_PAD_SIDE,
            });
            let body = body.height(metrics::CONTENT_H).into();
            panel_frame::PanelFrame::new(body, PANEL_TITLE_H, None)
                .title(Some(strip.into()))
                .into()
        }
        None => face.into(),
    };
    keytips::anchor_with(
        || keytips::collapsed_anchor(title),
        PosReport::owned(minimize::opener_id(title), face),
    )
}

impl Default for Ribbon {
    fn default() -> Self {
        Self::new()
    }
}

/// The ribbon: its tabs, panels, quick access toolbar and controls: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum RibbonMsg {
    /// Options: show the ribbon (RIBBON / RIBBONCLOSE).
    VisibleChanged(bool),
    /// Options: center the ribbon's tabs and panels.
    CenteredChanged(bool),
    /// Options: the mouse wheel over the ribbon steps through its tabs.
    WheelTabsChanged(bool),
    AnimatedTipsChanged(bool),
    /// Select a ribbon module tab by index.
    SelectTab(usize),
    /// The mouse wheel turned over the ribbon: step through its tabs.
    Wheel(iced::mouse::ScrollDelta),
    /// The ribbon's layout changed what its last view was built on (the
    /// room for the search box): view it anew.
    Refit,
    /// Time for a ribbon popup or slide-out to open or close.
    Tick,
    /// Panels of a ribbon tab dropped in a new order: the shown panels'
    /// titles, in that order.
    ReorderPanels {
        module: &'static str,
        titles: Vec<String>,
    },
    /// A ribbon panel dropped off the ribbon: it floats with its top-left
    /// corner at (`x`, `y`).
    FloatPanel {
        module: &'static str,
        title: String,
        x: f32,
        y: f32,
    },
    /// A ribbon tool button was clicked — highlights the tool and dispatches its event.
    ToolClick {
        tool_id: String,
        event: crate::modules::ModuleEvent,
    },
    /// Put this command on the My Tools tab, or take it off the user's
    /// panels (handled by the app: the customization file changes).
    MyToolsToggle(String),
    /// Put this list on the My Tools tab, or take it off the user's panels.
    MyToolsControl(crate::ui::cui::ControlKind),
    /// Restore a saved layer state picked in the ribbon's layer dropdown.
    LayerStateRestore(String),
    // ── Ribbon ────────────────────────────────────────────────────────────
    /// User selected a layer from the layer combobox in the ribbon.
    LayerChanged(String),
    /// Live text of the ribbon layer dropdown's search box (#343).
    LayerFilterChanged(String),
    LayerListScrolled(f32),
    /// User changed the active color in the Properties toolbar.
    ColorChanged(AcadColor),
    LayerColorChanged {
        layer: String,
        color: AcadColor,
    },
    /// Toggle the full ACI palette inside the ribbon color picker.
    ColorPaletteToggle,
    /// User changed the active linetype in the Properties toolbar.
    LinetypeChanged(String),
    /// User changed the active lineweight in the Properties toolbar.
    LineweightChanged(LineWeight),
    /// User selected a style from a style combobox in the ribbon: the
    /// selected objects it is for take it, else it becomes current.
    StyleChanged {
        key: crate::modules::StyleKey,
        name: String,
    },
    /// Open Customize User Interface (CUI).
    CustomizeOpen,
    /// Annotate > Text: the find box changed / was submitted.
    TextFind(String),
    TextFindSubmit,
    /// Annotate > Text: the text height box changed / was submitted / is
    /// focused by its key tip.
    TextHeight(String),
    TextHeightSubmit,
    TextHeightFocus,
    /// The menu bar's `n`th menu opens under its title, from its key tip.
    OpenMenuBarMenu(usize),
    /// Annotate > Text slide-out: TEXTLAYER picked (empty: Use Current).
    TextLayer(String),
    /// Annotate > Dimensions: DIMLAYER picked (empty: Use Current).
    DimLayer(String),
    /// Annotate > Leaders: MLEADERLAYER picked (empty: Use Current).
    MLeaderLayer(String),
    /// Annotate > Centerlines: CENTERLAYER picked (empty: Use Current).
    CenterLayer(String),
    /// Ribbon key tips: Alt, typed codes and Esc.
    KeyTip(KeyTipInput),
    /// Image tab: a brightness, contrast or fade slider moved.
    ImageAdjust(image_tab::ImageAdjust, u8),
    /// Image tab: the slider let go; its value goes to the images.
    ImageAdjustDone,
}

#[cfg(test)]
mod tests {
    use super::widgets::is_active_tool;
    use super::{panel_measure_key_at, QatPosition, Ribbon, RibbonLayout, StyleContext};
    use crate::modules::{IconKind, ModuleEvent, RibbonGroup, RibbonItem, ToolDef};
    use crate::ui::messages::PanelsMsg;
    use crate::ui::ribbon::RibbonMsg;
    use rustc_hash::FxHashMap;

    #[test]
    fn ribbon_layer_list_scrolls_and_selects_across_a_large_filtered_drawing() {
        use crate::ui::message::Message;
        use iced::keyboard::key::Named;
        use iced_test::simulator::Simulator;

        let id = super::widgets::LAYER_COMBO_ID;
        let mut ribbon = Ribbon::new();
        ribbon.set_layers(
            (0..21_036)
                .map(|i| super::LayerInfo {
                    name: format!("Survey|Layer-{i:05}"),
                    color: iced::Color::WHITE,
                    stored_color: document::types::Color::Index(7),
                    visible: true,
                    frozen: false,
                    locked: false,
                    vp_frozen: None,
                })
                .collect(),
            "Survey|Layer-00000",
        );
        fn panel(r: &Ribbon) -> Simulator<'_, Message> {
            Simulator::new(
                r.layer_combo_overlay(super::widgets::LAYER_COMBO_ID, (1024., 768.))
                    .unwrap(),
            )
        }
        ribbon.toggle_dropdown(id);
        let end_offset = {
            let mut list = panel(&ribbon);
            list.tap_key(Named::ArrowUp);
            list.simulate([iced::Event::Window(iced::window::Event::RedrawRequested(
                iced::time::Instant::now(),
            ))]);
            list.into_messages()
                .filter_map(|m| match m {
                    Message::Ribbon(RibbonMsg::LayerListScrolled(y)) => Some(y),
                    _ => None,
                })
                .last()
                .expect("ArrowUp wraps from the first row to the last row")
        };
        ribbon.edit(RibbonMsg::LayerListScrolled(end_offset));
        assert!(panel(&ribbon).find("Survey|Layer-21035").is_ok());
        ribbon.close_dropdown();
        ribbon.active_layer = "Survey|Layer-21035".into();
        ribbon.toggle_dropdown(id);
        {
            let mut list = panel(&ribbon);
            assert!(list.find("Survey|Layer-21035").is_ok());
            assert!(list.find("Survey|Layer-21000").is_err());
            list.tap_key(Named::ArrowDown);
            list.tap_key(Named::Enter);
            assert!(list.into_messages().any(|m| matches!(m,
                Message::Ribbon(RibbonMsg::LayerChanged(name)) if name == "Survey|Layer-00000"
            )));
        }
        ribbon.edit(RibbonMsg::LayerListScrolled(
            17_000.0 * super::LAYER_ROW_HEIGHT,
        ));
        {
            let mut list = panel(&ribbon);
            assert!(list.find("Survey|Layer-17000").is_ok());
            assert!(list.find("Survey|Layer-00000").is_err());
            assert!(list.find("Survey|Layer-21035").is_err());
        }
        ribbon.edit(RibbonMsg::LayerFilterChanged("lAyEr-1567".into()));
        {
            let mut list = panel(&ribbon);
            assert!(list.find("Survey|Layer-15670").is_ok());
            list.tap_key(Named::ArrowUp);
            list.tap_key(Named::Enter);
            assert!(list.into_messages().any(|m| matches!(m,
                Message::Ribbon(RibbonMsg::LayerChanged(name)) if name == "Survey|Layer-15679"
            )));
        }
        ribbon.edit(RibbonMsg::LayerFilterChanged("no such layer".into()));
        let mut empty = panel(&ribbon);
        empty.tap_key(Named::Enter);
        assert!(!empty
            .into_messages()
            .any(|m| matches!(m, Message::Ribbon(RibbonMsg::LayerChanged(_)))));
    }

    #[test]
    fn layer_search_prefers_prefixes_and_rebuilds_matches_after_a_layer_edit() {
        let layers = |names: &[&str]| {
            names
                .iter()
                .map(|name| super::LayerInfo {
                    name: (*name).into(),
                    color: iced::Color::WHITE,
                    stored_color: document::types::Color::Index(7),
                    visible: true,
                    frozen: false,
                    locked: false,
                    vp_frozen: None,
                })
                .collect()
        };
        let mut ribbon = Ribbon::new();
        ribbon.set_layers(layers(&["Outer-Wall", "Wall", "Door", "Walls"]), "Door");
        ribbon.toggle_dropdown(super::qat::QAT_LAYER_COMBO_ID);
        ribbon.edit(RibbonMsg::LayerFilterChanged("WaLl".into()));
        assert_eq!(ribbon.layer_matches, [1, 3]);
        ribbon.set_layers(layers(&["Door", "Outer-Wall"]), "Door");
        assert_eq!(ribbon.layer_matches, [1]);
        ribbon.close_dropdown();
        ribbon.toggle_dropdown(super::widgets::LAYER_COMBO_ID);
        assert!(ribbon.layer_filter.is_empty());
        assert_eq!(ribbon.layer_initial_row, Some(0));
    }

    #[test]
    fn ribbon_layer_list_keeps_a_long_name_on_one_line() {
        use iced_test::simulator::Simulator;

        const LONG: &str = "Site-Plan$0$Level-2-North-Wing-Annotations-10";
        let mut ribbon = Ribbon::new();
        ribbon.set_layers(
            ["Walls", LONG]
                .into_iter()
                .map(|name| super::LayerInfo {
                    name: name.into(),
                    color: iced::Color::WHITE,
                    stored_color: document::types::Color::Index(7),
                    visible: true,
                    frozen: false,
                    locked: false,
                    vp_frozen: None,
                })
                .collect(),
            "Walls",
        );
        let mut ui = Simulator::new(
            ribbon
                .layer_combo_overlay(super::widgets::LAYER_COMBO_ID, (1024., 768.))
                .unwrap(),
        );
        let short = ui.find("Walls").unwrap().bounds();
        let long = ui.find(LONG).unwrap().bounds();
        assert_eq!(
            long.height, short.height,
            "a long layer name must stay on one line, as tall as a short one"
        );
    }

    #[test]
    fn ribbon_layer_color_list_swatch_targets_its_row_without_selecting_it() {
        use crate::ui::message::Message;
        use crate::ui::messages::ColorPickTarget;
        use document::types::Color as AcadColor;
        use iced_test::simulator::Simulator;

        for (id, vp_frozen) in [
            (super::widgets::LAYER_COMBO_ID, None),
            (super::qat::QAT_LAYER_COMBO_ID, Some((0, false))),
        ] {
            let mut ribbon = Ribbon::new();
            ribbon.set_layers(
                ["0", "Walls"]
                    .into_iter()
                    .map(|name| super::LayerInfo {
                        name: name.into(),
                        color: iced::Color::WHITE,
                        stored_color: if name == "0" {
                            AcadColor::Index(7)
                        } else {
                            AcadColor::Index(3)
                        },
                        visible: true,
                        frozen: false,
                        locked: false,
                        vp_frozen,
                    })
                    .collect(),
                "0",
            );
            let mut ui = Simulator::new(ribbon.layer_combo_overlay(id, (1024., 768.)).unwrap());
            let label = ui.find("Walls").unwrap().bounds();
            ui.point_at(iced::Point::new(label.x - 20., label.center_y()));
            ui.simulate(iced_test::simulator::click());
            let messages: Vec<_> = ui.into_messages().collect();
            let [Message::Panels(PanelsMsg::ToggleRibbonDropdown(target))] = messages.as_slice()
            else {
                panic!("The colour button must open only its own palette");
            };
            assert_eq!(target, &format!("LAYER_COLOR:{id}:Walls"));
            ribbon.open_dropdown = Some(target.clone());
            let palette = ribbon
                .dropdown_overlay(&[], &[], (1024., 768.), false, &[], &[], 0, &[])
                .unwrap();
            let mut ui = Simulator::new(palette);
            ui.click(crate::t!("Select Color...").as_ref()).unwrap();
            assert!(ui.into_messages().any(|message| matches!(
                message,
                Message::ColorWindow(crate::ui::messages::ColorWindowMsg::OpenColorWindow(ColorPickTarget::RibbonLayer(name), AcadColor::Index(3)))
                    if name == "Walls"
            )));
            assert_eq!(ribbon.active_layer, "0");

            let mut ui = Simulator::new(ribbon.layer_combo_overlay(id, (1024., 768.)).unwrap());
            ui.click("Walls").unwrap();
            assert!(ui.into_messages().any(|message| matches!(
                message,
                Message::Ribbon(RibbonMsg::LayerChanged(name)) if name == "Walls"
            )));
        }
    }

    fn measurement_key(tool_id: &'static str, selected_command: &'static str) -> u64 {
        // Fixed generations: other tests switch the UI font and language
        // while this one runs.
        measurement_key_at((0, 0), tool_id, selected_command)
    }

    fn measurement_key_at(
        generations: (u32, u64),
        tool_id: &'static str,
        selected_command: &'static str,
    ) -> u64 {
        let groups = [RibbonGroup {
            title: "Test",
            tools: vec![RibbonItem::LargeTool(ToolDef {
                id: tool_id,
                label: "Test Tool",
                icon: IconKind::Glyph("T"),
                event: ModuleEvent::Command("TEST".to_string()),
            })],
        }];
        let style_ctx = StyleContext {
            property_style_selection: None,
            text_style_names: &[],
            active_text_style: "",
            dim_style_names: &[],
            active_dim_style: "",
            mleader_style_names: &[],
            active_mleader_style: "",
            table_style_names: &[],
            active_table_style: "",
            text_find: "",
            text_height: "",
            dim_layer: "",
            dim_layer_color: None,
            mleader_layer: "",
            mleader_layer_color: None,
        };
        let groups: Vec<_> = groups.iter().collect();
        let mut last_cmd = FxHashMap::default();
        last_cmd.insert("TEST_DROPDOWN", selected_command);
        panel_measure_key_at(generations, &groups, &last_cmd, &style_ctx, None)
    }

    #[test]
    fn panel_measure_fingerprint_is_stable_and_tracks_panel_structure() {
        assert_eq!(
            measurement_key("TEST", "TEST"),
            measurement_key("TEST", "TEST")
        );
        assert_ne!(
            measurement_key("TEST", "TEST"),
            measurement_key("OTHER", "TEST")
        );
        assert_ne!(
            measurement_key("TEST", "TEST"),
            measurement_key("TEST", "OTHER")
        );
    }

    /// A collapsed panel draws its title on one line, so its button has to
    /// be at least as wide as that line or the title runs over the next one.
    #[test]
    fn collapsed_panel_button_is_as_wide_as_its_one_line_title() {
        use iced::advanced::{layout::Limits, widget::Tree};
        let _one = crate::ui::headless_ui_lock();
        let renderer = iced_test::futures::futures::executor::block_on(
            <iced::Renderer as iced_test::core::renderer::Headless>::new(
                iced_test::core::renderer::Settings::default(),
                std::env::var("ICED_TEST_BACKEND").ok().as_deref(),
            ),
        )
        .expect("headless renderer");
        let width = |mut element: iced::Element<'static, crate::ui::message::Message>| {
            let mut tree = Tree::new(element.as_widget());
            element.as_widget_mut().diff(&mut tree);
            element
                .as_widget_mut()
                .layout(
                    &mut tree,
                    &renderer,
                    &Limits::new(
                        iced::Size::ZERO,
                        iced::Size::new(f32::INFINITY, f32::INFINITY),
                    ),
                )
                .size()
                .width
        };
        let title = "Linking & Extraction";
        let line = width(
            iced::widget::text(title)
                .size(super::PANEL_TITLE_SIZE)
                .wrapping(iced::advanced::text::Wrapping::None)
                .into(),
        );
        let button = width(super::collapsed_button(
            title, None, true, false, false, false,
        ));
        assert!(button >= line, "button {button} < title line {line}");
    }

    /// Panel widths are measured with translated labels, so switching the
    /// language must not reuse the old measurements.
    #[test]
    fn panel_measure_fingerprint_changes_with_the_language() {
        let generations = || {
            (
                crate::sys::ui_font::generation(),
                crate::i18n::language_generation(),
            )
        };
        let before = generations();
        // Reloading English bumps the language generation like any switch,
        // without changing the locale other tests see.
        crate::i18n::set_language(crate::i18n::Language::EnUs)
            .expect("English locale must be available");
        assert_ne!(
            measurement_key_at(before, "TEST", "TEST"),
            measurement_key_at(generations(), "TEST", "TEST")
        );
    }

    #[test]
    fn the_ribbon_under_the_app_title_bar_builds_in_every_state() {
        let mut ribbon = Ribbon::default();
        ribbon.set_in_title_bar(true);
        let places = [
            (QatPosition::TitleBar, false),
            (QatPosition::BeforeTabs, false),
            (QatPosition::BelowRibbon, false),
            (QatPosition::TitleBar, true),
        ];
        for (qat_position, qat_hidden) in places {
            ribbon.set_layout(RibbonLayout {
                qat_position,
                qat_hidden,
                ..RibbonLayout::default()
            });
            for closed in [false, true] {
                std::hint::black_box(ribbon.title_bar_start(closed, false, 3, 1, None));
                let menus = iced::widget::text("File").into();
                std::hint::black_box(ribbon.title_bar_start(closed, false, 3, 1, Some(menus)));
                let qat_in_title = ribbon.qat_placement(closed) == Some(QatPosition::TitleBar);
                // The menus go up where the window holds them, beside the
                // toolbar when that is up there too.
                ribbon.set_window_size((1920.0, 1080.0));
                ribbon
                    .title_qat_w
                    .store(0f32.to_bits(), std::sync::atomic::Ordering::Relaxed);
                assert!(ribbon.menus_fit_title_bar(closed, false));
                ribbon
                    .title_qat_w
                    .store(1500f32.to_bits(), std::sync::atomic::Ordering::Relaxed);
                assert_eq!(ribbon.menus_fit_title_bar(closed, false), !qat_in_title);
                ribbon
                    .title_qat_w
                    .store(0f32.to_bits(), std::sync::atomic::Ordering::Relaxed);
                ribbon.set_window_size((640.0, 1080.0));
                assert!(!ribbon.menus_fit_title_bar(closed, false));
                // The Start tab's three menus fit where all twelve do not.
                assert!(ribbon.menus_fit_title_bar(closed, true));
                std::hint::black_box(ribbon.title_bar_search());
                std::hint::black_box(ribbon.view(None, closed, false, false, 3, 1, false, None));
                let menu_row = iced::widget::text("File").into();
                std::hint::black_box(ribbon.view(
                    Some(menu_row),
                    closed,
                    false,
                    false,
                    3,
                    1,
                    false,
                    None,
                ));
            }
        }
        // The search box is the title bar's, never the tab row's.
        assert!(!ribbon
            .search_in_tab_row
            .load(std::sync::atomic::Ordering::Relaxed));
    }

    #[test]
    fn a_search_open_for_a_moment_leaves_the_name_in_place() {
        let mut ribbon = Ribbon::default();
        ribbon.set_in_title_bar(true);
        ribbon.set_window_size((1600.0, 900.0));
        ribbon.set_layout(RibbonLayout {
            search_expanded: false,
            ..RibbonLayout::default()
        });
        let at_rest = ribbon.title_bar_room().search;
        ribbon.search.temp_open = true;
        assert_eq!(ribbon.title_bar_room().search, at_rest);
    }

    #[test]
    fn the_title_bar_keeps_the_full_search_box_while_it_has_room() {
        use std::sync::atomic::Ordering::Relaxed;
        let mut ribbon = Ribbon::default();
        ribbon.set_in_title_bar(true);
        // Before the title bar is laid out the window's width decides.
        ribbon.set_window_size((1024.0, 768.0));
        assert!(ribbon.narrow());
        // Logo and toolbar 200 px wide: the box shows while the name keeps
        // its room between the two ends, as the title bar places it.
        ribbon.title_start_w.store(200f32.to_bits(), Relaxed);
        let need = 200.0 + crate::ui::style::ribbon_metrics::TITLE_NAME_ROOM
            - crate::ui::title_bar::name_room(200.0, 200.0, super::search::BOX_W);
        ribbon.set_window_size((need, 768.0));
        assert!(!ribbon.narrow());
        ribbon.set_window_size((need - 1.0, 768.0));
        assert!(ribbon.narrow());
    }

    #[test]
    fn a_floating_panel_leaves_its_row_but_keeps_its_slot() {
        let mut ribbon = Ribbon::default();
        let draw = ribbon
            .modules
            .iter()
            .position(|module| module.id() == "draw")
            .unwrap();
        let before: Vec<_> = ribbon.groups_for(draw).map(|g| g.title).collect();
        let mut layout = RibbonLayout::default();
        layout.floating.push(super::FloatingPanel {
            key: "draw/Modify".into(),
            module_id: "draw".into(),
            ..super::FloatingPanel::default()
        });
        ribbon.set_layout(layout);
        let row: Vec<_> = ribbon.groups_for(draw).map(|g| g.title).collect();
        assert!(!row.contains(&"Modify"));
        assert_eq!(row.len() + 1, before.len());
        // It is still one of the tab's panels, in its place, and its tools
        // are still found.
        let shown: Vec<_> = ribbon.shown_groups(draw).map(|g| g.title).collect();
        assert_eq!(shown, before);
        assert!(ribbon.tool_for_command("TRIM").is_some());
    }

    #[test]
    fn a_dropped_panel_floats_on_top_once_and_contextual_ones_stay() {
        let mut ribbon = Ribbon::default();
        assert!(ribbon.float_panel("draw", "Draw", 300.0, 200.0));
        assert!(ribbon.float_panel("draw", "Modify", 500.0, 200.0));
        let z: Vec<u32> = ribbon.layout.floating.iter().map(|p| p.z).collect();
        assert_eq!(z, [1, 2]);
        let draw = &ribbon.layout.floating[0];
        assert_eq!(
            (draw.key.as_str(), draw.x, draw.y),
            ("draw/Draw", 300.0, 200.0)
        );
        // Not twice, not a panel that does not exist, not a contextual tab's.
        assert!(!ribbon.float_panel("draw", "Draw", 0.0, 0.0));
        assert!(!ribbon.float_panel("draw", "Gone", 0.0, 0.0));
        let block_editor = ribbon
            .modules
            .iter()
            .find(|module| module.id() == "block_editor")
            .and_then(|module| module.ribbon_groups().first())
            .map(|group| group.title);
        if let Some(title) = block_editor {
            assert!(!ribbon.float_panel("block_editor", title, 0.0, 0.0));
        }
        assert_eq!(ribbon.layout.floating.len(), 2);
    }

    #[test]
    fn block_test_close_panel_extends_draw_only_while_testing() {
        let mut ribbon = Ribbon::default();
        let draw = ribbon
            .modules
            .iter()
            .position(|module| module.id() == "draw")
            .unwrap();
        assert!(!ribbon
            .modules
            .iter()
            .any(|module| module.id() == "block_test"));
        let ordinary: Vec<_> = ribbon.groups_for(draw).map(|group| group.title).collect();
        assert!(!ordinary.contains(&"Close"));
        ribbon.set_block_editing(true);
        ribbon.set_block_editing(false);
        ribbon.set_block_testing(true);
        assert_eq!(ribbon.active, draw);
        let testing: Vec<_> = ribbon.groups_for(draw).map(|group| group.title).collect();
        assert_eq!(&testing[..ordinary.len()], ordinary.as_slice());
        assert_eq!(testing.last(), Some(&"Close"));
        ribbon.toggle_collapsed_panel("Close");
        ribbon.set_block_testing(false);
        assert!(ribbon.collapsed_open.is_none());
        assert_eq!(
            ribbon
                .groups_for(draw)
                .map(|group| group.title)
                .collect::<Vec<_>>(),
            ordinary
        );
        ribbon.set_block_editing(true);
        assert_eq!(ribbon.modules[ribbon.active].id(), "block_editor");
    }

    #[test]
    fn block_palette_highlight_follows_the_app_state_passed_to_the_view() {
        // The Block Palette button highlight is derived from the app's
        // authoritative `show_block_palette`, threaded into the view at render
        // time: the ribbon keeps no second copy that a BLOCKPALETTE / close
        // handler must remember to keep in sync.
        let ribbon = Ribbon::default();
        let on = ribbon.toggle_state(true);
        assert!(is_active_tool("BLOCKPALETTE", &None, &on));
        let off = ribbon.toggle_state(false);
        assert!(!is_active_tool("BLOCKPALETTE", &None, &off));
    }

    #[test]
    fn a_saved_layout_orders_and_hides_panels_and_tabs() {
        let mut ribbon = Ribbon::default();
        let index = |ribbon: &Ribbon, id: &str| {
            ribbon
                .modules
                .iter()
                .position(|module| module.id() == id)
                .unwrap()
        };
        let draw = index(&ribbon, "draw");
        let insert = index(&ribbon, "insert");
        let titles = |ribbon: &Ribbon, tab: usize| -> Vec<&'static str> {
            ribbon.groups_for(tab).map(|group| group.title).collect()
        };
        let default = titles(&ribbon, draw);
        assert_eq!(&default[..2], ["Draw", "Modify"]);
        assert!(ribbon.is_default_layout());

        let mut layout = RibbonLayout::default();
        layout.panel_order.insert(
            "draw".into(),
            vec!["draw/Modify".into(), "draw/Draw".into()],
        );
        layout.hidden_panels.insert("draw/Block".into());
        layout.hidden_tabs.insert("draw".into());
        ribbon.select(draw);
        ribbon.set_layout(layout);
        assert!(!ribbon.is_default_layout());

        // The hidden tab on show gives way to the first tab still shown.
        assert_ne!(ribbon.active, draw);
        assert!(ribbon.tab_hidden(draw));
        assert!(!ribbon.tab_hidden(insert));

        let arranged = titles(&ribbon, draw);
        assert_eq!(&arranged[..2], ["Modify", "Draw"]);
        assert!(!arranged.contains(&"Block"));
        assert_eq!(arranged.len(), default.len() - 1);
        // Insert's own Block panel is a different panel and stays.
        assert!(titles(&ribbon, insert).contains(&"Block"));
    }

    #[test]
    fn a_drop_saves_the_new_order_and_hidden_panels_keep_their_place() {
        let mut ribbon = Ribbon::default();
        let draw = ribbon
            .modules
            .iter()
            .position(|module| module.id() == "draw")
            .unwrap();
        let titles = |ribbon: &Ribbon| -> Vec<&'static str> {
            ribbon.groups_for(draw).map(|group| group.title).collect()
        };
        let default = titles(&ribbon);
        assert_eq!(&default[..3], ["Draw", "Modify", "Annotation"]);

        // Modify is hidden; Annotation is dropped before Draw.
        ribbon.layout.hidden_panels.insert("draw/Modify".into());
        let mut shown: Vec<String> = titles(&ribbon).iter().map(|t| t.to_string()).collect();
        let annotation = shown.remove(1);
        shown.insert(0, annotation);
        ribbon.reorder_panels("draw", &shown);

        let saved = &ribbon.layout.panel_order["draw"];
        assert_eq!(&saved[..3], ["draw/Annotation", "draw/Modify", "draw/Draw"]);
        assert_eq!(saved.len(), default.len());
        assert_eq!(&titles(&ribbon)[..2], ["Annotation", "Draw"]);

        ribbon.layout.hidden_panels.clear();
        assert_eq!(&titles(&ribbon)[..3], ["Annotation", "Modify", "Draw"]);
    }

    #[test]
    fn escape_returns_from_a_list_in_a_slide_out_then_closes_the_panel() {
        let mut ribbon = Ribbon::default();
        ribbon.toggle_dropdown("modify_extension");
        ribbon.toggle_dropdown("DRAWORDER_TYPES");
        assert!(ribbon.dropdown_open("DRAWORDER_TYPES"));

        assert!(ribbon.escape_extension());
        assert!(!ribbon.dropdown_open("DRAWORDER_TYPES"));
        assert_eq!(ribbon.open_dropdown.as_deref(), Some("modify_extension"));
        assert!(ribbon.escape_extension());
        assert_eq!(ribbon.open_dropdown, None);
    }
}

impl Ribbon {
    /// Applies a message that only changes the ribbon itself. Hands back the
    /// messages that reach the drawing or the settings, for the application.
    pub fn edit(&mut self, msg: RibbonMsg) -> Option<RibbonMsg> {
        match msg {
            RibbonMsg::Wheel(delta) => {
                self.on_wheel(delta, iced::time::Instant::now());
            }
            RibbonMsg::Refit => {
                self.refit();
            }
            RibbonMsg::Tick => {
                self.tick(iced::time::Instant::now());
            }
            RibbonMsg::TextFind(value) => self.text_find = value,
            RibbonMsg::TextHeight(value) => {
                self.text_height = value;
                self.text_height_editing = true;
            }
            RibbonMsg::ColorPaletteToggle => self.prop_color_palette_open ^= true,
            RibbonMsg::LayerFilterChanged(filter) => {
                if self.layer_filter != filter {
                    self.layer_filter = filter;
                    self.update_layer_matches();
                    self.reset_layer_list_position();
                }
            }
            RibbonMsg::LayerListScrolled(offset) => self.layer_list_offset = offset,
            other => return Some(other),
        }
        None
    }
}
