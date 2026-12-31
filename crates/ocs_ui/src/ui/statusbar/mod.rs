//! Bottom status bar — Model/Layout tabs + OSNAP toggle + status info

pub mod spacemouse;
pub mod status_menu;
pub mod statusbar_config;
pub mod statusbar_menu;

use iced::widget::tooltip::Position as TipPos;
use iced::widget::{button, container, mouse_area, row, text, text_input, tooltip};
use iced::{Background, Border, Color, Element, Length, Theme};
use iced_aw::ContextMenu;
use std::sync::Arc;

/// Scrollable id of the layout tabs while they stay on one row.
pub const LAYOUT_TABS_SCROLL_ID: &str = "statusbar-layout-tabs";

/// What the id of a layout's tab starts with, a colon and its name after it.
pub const LAYOUT_TAB_KEY: &str = "SB_LAYOUT_TAB";

/// As [`LAYOUT_TAB_KEY`], for the tab of a block being edited.
pub const BLOCK_TAB_KEY: &str = "SB_BLOCK_TAB";

/// The least width the one row of layout tabs keeps beside the pills; with
/// less room the pills go under it.
const MIN_TAB_STRIP_W: f32 = 240.0;

/// Widget id of the inline layout-rename text input, so the rename can grab
/// keyboard focus the moment it opens (issue #86).
pub const LAYOUT_RENAME_INPUT_ID: &str = "layout_rename_input";

use crate::ui::message::Message;
use crate::snap::Snapper;
use crate::t;
use crate::ui::statusbar::status_menu::Entry as StatusMenuEntry;
use crate::ui::window::drafting_settings::DraftingSettingsTab;
use crate::ui::statusbar::statusbar_config::{StatusBarConfig, StatusPill};
use crate::ui::wrap_bar::{WrapBar, WrapFlow};
use crate::ui::messages::LayoutMsg;
use crate::ui::messages::PluginMsg;
use crate::ui::messages::BlockEditMsg;
use crate::ui::messages::StatusBarMsg;
use crate::ui::messages::PanelsMsg;
use crate::ui::window::block_editor_settings::BlockEditorSettingsMsg;
use crate::ui::window::about::AboutMsg;
use crate::ui::messages::SpaceMsg;
use crate::ui::messages::ChromeMsg;
use crate::ui::window::drafting_settings::DraftingMsg;
use crate::ui::messages::ViewportMsg;

/// Height of one status-bar row. Matches the drawing-tab strip above it so the
/// three horizontal strips — tabs, status bar, command line — line up, and it
/// is also the reach a status-bar menu keeps around itself (see
/// `status_menu::menu_bar`).
pub const ROW_HEIGHT: f32 = 30.0;

const ST_ANNO_VISIBILITY: &[u8] = include_bytes!("../../../../../assets/icons/scale_list.svg");
const ST_ANNO_AUTO_ADD: &[u8] = include_bytes!("../../../../../assets/icons/add_scale.svg");
const ST_VP_SCALE_SYNC: &[u8] = include_bytes!("../../../../../assets/icons/sync.svg");

pub struct StatusMenuData<'a> {
    /// Cached layout names (shared `Arc`, moved in — never deep-cloned).
    pub layout_names: Arc<Vec<String>>,
    pub polar_custom_input: &'a str,
    pub viewport_scale_input: &'a str,
    pub scale_is_model: bool,
    pub current_scale_name: String,
    /// Cached scale picker list (shared `Arc`, moved in).
    pub scale_list: Arc<Vec<(String, f32, f64)>>,
    pub has_selection: bool,
    /// Entity-type names in the current layout (shared `Arc`, moved in).
    pub selection_types: Arc<Vec<String>>,
    pub selection_filter: &'a rustc_hash::FxHashSet<String>,
    /// The parts of objects a Ctrl+click picks (SELECTIONMODES).
    pub sub_object_picks: crate::scene::SubModes,
    pub tooltip_hidden: bool,
    /// The workspaces (name, title) and the one in use, for the Workspace
    /// Switching gear.
    pub workspaces: &'a [crate::ui::cui::SwitchItem],
    pub current_workspace: &'a str,
    /// The tallest a status-bar menu may grow before its rows scroll, over a
    /// bar of one row (see `StatusBar::menu_room`): the
    /// window height less the strips below and around the bar (#5529).
    pub menu_max_height: f32,
}

/// Drawing/layout inputs used to build the status bar's layout and scale controls.
pub struct StatusBarLayoutState<'a> {
    pub layouts: Arc<Vec<String>>,
    pub block_tabs: Vec<String>,
    pub current_layout: &'a str,
    pub active_block: Option<String>,
    pub is_start: bool,
    pub rename_state: Option<&'a (String, String)>,
    pub viewport_scale: Option<f64>,
    pub viewport_count: usize,
    pub in_mspace: bool,
    pub show_layout_tabs: bool,
    /// The layout tabs stay on one row and scroll, Model always on show.
    pub layout_tabs_one_row: bool,
    /// The layout that was current last, for the row's mark while Model is.
    pub last_layout: Option<&'a str>,
    pub annotation_scale: f32,
    pub scale_pill_enabled: bool,
    pub annotation_all_visible: bool,
    pub annotation_auto_add: bool,
    pub viewport_scale_synced: Option<bool>,
    /// Display lock of the entered or selected viewports, `None` without one.
    pub viewport_locked: Option<bool>,
    pub lineweight_display: bool,
    pub constraint_status: Option<bool>,
    /// A georeferenced drawing's coordinate system: its name and the
    /// tooltip's details (#2686). `None` hides the pill.
    pub geo_system: Option<(String, String)>,
    /// A plugin command that is about to run or running (#3650). `None`
    /// hides the pill.
    pub plugin_busy: Option<PluginBusy<'a>>,
    /// Background jobs that have been running long enough to be worth
    /// showing. `None` hides the pill.
    pub jobs_busy: Option<JobsBusy>,
    /// Text plugins show, one pill per slot.
    pub plugin_status: Vec<&'a str>,
}

/// A running plugin command as the status bar shows it.
#[derive(Debug, Clone, Copy)]
pub struct PluginBusy<'a> {
    pub command: &'a str,
    /// The progress the plugin reported, if any.
    pub percent: Option<u8>,
    /// The latest output line it reported, if any.
    pub line: Option<&'a str>,
    /// It runs beside the window and can be asked to stop; `Some(true)`
    /// once asked.
    pub cancel: Option<bool>,
}

/// The background jobs the status bar shows as running: every running job's
/// label (the pill only exists once one has run long enough to be seen) and
/// the progress of a single job that reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobsBusy {
    pub labels: Vec<String>,
    /// Percent done, only for a lone job that reports its progress.
    pub percent: Option<u8>,
}

impl JobsBusy {
    /// The pill's text: the job itself while there is one, a count when
    /// several run.
    pub fn pill_text(&self) -> String {
        crate::i18n::plain(match (self.labels.as_slice(), self.percent) {
            ([label], Some(percent)) => crate::tr!(
                "jobs-busy",
                "one-progress",
                label = label.clone(),
                percent = percent.to_string()
            ),
            ([label], None) => crate::tr!("jobs-busy", "one", label = label.clone()),
            (labels, _) => crate::tr!("jobs-busy", "many", count = labels.len().to_string()),
        })
    }

    /// The pill's tooltip: what it means, then one line per running job.
    pub fn tip_text(&self) -> String {
        let mut tip = crate::tr!("jobs-busy", "tip");
        for label in &self.labels {
            tip.push_str("\n- ");
            tip.push_str(label);
        }
        tip
    }
}

/// Drafting modes and document settings represented by status bar controls.
pub struct StatusBarModes {
    pub grid: bool,
    pub grid_snap: bool,
    pub ortho_mode: bool,
    pub polar_mode: bool,
    pub polar_increment_deg: f32,
    pub dyn_input: bool,
    pub otrack: bool,
    pub dynamic_ucs: bool,
    pub isometric_drafting: bool,
    pub iso_plane: crate::ui::prefs::IsoPlane,
    pub clean_screen: bool,
    pub linear_format: i16,
    pub isolation_active: bool,
    pub transparency_display: bool,
    pub quick_properties: bool,
    /// ROLLOVERTIPS.
    pub rollover_tips: bool,
    pub selection_filter_active: bool,
    pub selection_cycling: bool,
    /// LOCKUI is on: toolbars do not move (a lock shows; pressed, unlocks).
    pub toolbars_locked: bool,
    /// Press and drag selects with a lasso (PICKAUTO bit 4).
    pub lasso: bool,
    /// The visual style of the view the viewport controls bar would show,
    /// and the named style it is drawn as, if any (Realistic, ...).
    pub render_mode: document::entities::ViewportRenderMode,
    pub render_style_name: Option<String>,
    /// The standard view the current view looks from ("Top", "Custom", …);
    /// `None` on a layout with no viewport entered.
    pub view_direction: Option<&'static str>,
}

/// Cursor coordinate readout inputs.
pub struct StatusBarReadout {
    pub cursor_world: glam::DVec3,
    pub coords_mode: i16,
    pub last_point: Option<glam::DVec3>,
    pub picking: bool,
    /// MODEMACRO's value, shown at the bar's left end when not empty.
    pub modemacro: String,
}

#[derive(Clone, Default)]
pub struct StatusBar {
    #[allow(dead_code)]
    pub coord_display: String,
    /// The quad cursor menu's display flags, mirrored from the app per
    /// message (the bar has no other path to the app's settings).
    pub quad: crate::ui::popup::quad_status::QuadStatusFlags,
    /// Widest coordinate readout so far, in characters, and the mode it was
    /// measured in. The pill keeps that width so the bar does not reflow,
    /// and jump the layout tabs between one and two rows, as the cursor moves.
    coords_width: std::cell::Cell<(i16, usize)>,
    /// How high the bar was laid out last (bits of an `f32`): its rows grow
    /// with the layout tabs and take that room from its menus.
    height: Arc<std::sync::atomic::AtomicU32>,
}

impl StatusBar {
    pub fn new() -> Self {
        Self {
            coord_display: "MODEL".into(),
            quad: Default::default(),
            coords_width: std::cell::Cell::new((0, 0)),
            height: Default::default(),
        }
    }

    /// The room of a menu above the bar as it is now, `one_row` being that
    /// above a bar of one row.
    pub fn menu_room(&self, one_row: f32) -> f32 {
        let height = f32::from_bits(self.height.load(std::sync::atomic::Ordering::Relaxed));
        one_row - (height - ROW_HEIGHT).max(0.0)
    }

    /// The character width the coordinates pill reserves for `label`: the
    /// widest readout shown in this mode, so it only grows.
    fn coords_pill_chars(&self, mode: i16, label: &str) -> usize {
        let (last_mode, widest) = self.coords_width.get();
        let widest = if last_mode == mode { widest } else { 0 };
        let chars = label.chars().count().max(widest);
        self.coords_width.set((mode, chars));
        chars
    }

    pub fn view<'a>(
        &'a self,
        snapper: &'a Snapper,
        layout: StatusBarLayoutState<'a>,
        modes: StatusBarModes,
        readout: StatusBarReadout,
        // Which pills the user has chosen to show on the bar.
        config: &'a StatusBarConfig,
        menu_data: StatusMenuData<'a>,
        // Remaining degrees of freedom for the current parametric scope.
        // `None` when the scope
        // has no `ParametricConstraintSet` yet (nothing constrained), so the
        // badge stays invisible until it's actually relevant.
        parametric_dof: Option<usize>,
        // Number of redundant/conflicting constraints in the current scope.
        // Zero hides
        // the pill entirely, so an ordinarily/fully-constrained drawing sees
        // no new clutter.
        parametric_conflicts: usize,
        // What is drawing the scene. Only a degraded verdict shows anything.
        gpu_status: &'a crate::scene::pipeline::GpuStatus,
        spacemouse: Option<Element<'a, Message>>,
    ) -> Element<'a, Message> {
        let StatusBarLayoutState {
            layouts,
            block_tabs,
            current_layout,
            active_block,
            is_start,
            rename_state,
            viewport_scale,
            viewport_count,
            in_mspace,
            show_layout_tabs,
            layout_tabs_one_row,
            last_layout,
            annotation_scale,
            scale_pill_enabled,
            annotation_all_visible,
            annotation_auto_add,
            viewport_scale_synced,
            viewport_locked,
            lineweight_display,
            constraint_status,
            geo_system,
            plugin_busy,
            jobs_busy,
            plugin_status,
        } = layout;
        let StatusBarModes {
            grid,
            grid_snap,
            ortho_mode,
            polar_mode,
            polar_increment_deg,
            dyn_input,
            otrack,
            dynamic_ucs,
            isometric_drafting,
            iso_plane,
            clean_screen,
            linear_format,
            isolation_active,
            transparency_display,
            quick_properties,
            rollover_tips,
            selection_filter_active,
            selection_cycling,
            toolbars_locked,
            lasso,
            render_mode,
            render_style_name,
            view_direction,
        } = modes;
        let StatusBarReadout {
            cursor_world,
            coords_mode,
            last_point,
            picking,
            modemacro,
        } = readout;
        let StatusMenuData {
            layout_names,
            polar_custom_input,
            viewport_scale_input,
            scale_is_model,
            current_scale_name,
            scale_list,
            has_selection,
            selection_types,
            selection_filter,
            sub_object_picks,
            tooltip_hidden,
            workspaces,
            current_workspace,
            menu_max_height,
        } = menu_data;
        let menu_max_height = self.menu_room(menu_max_height);

        // Leftmost hamburger: opens a dropdown listing Model + every layout, so
        // a layout can be picked directly even when the tab strip is scrolled.
        let menu_icon = if is_start {
            crate::ui::icons::themed_disabled(crate::ui::icons::MENU, 16.0)
        } else {
            crate::ui::icons::themed_secondary(crate::ui::icons::MENU, 16.0)
        };
        let menu_button = button(menu_icon).style(button::subtle).padding([4, 8]);
        let (layout_rows, layout_menu_w) =
            statusbar_menu::layout_entries(
                &layout_names,
                current_layout,
                show_layout_tabs.then_some(layout_tabs_one_row),
                menu_max_height,
            );
        let menu_btn = if is_start {
            tip(
                menu_button.into(),
                t!("Open or create a drawing to manage layouts."),
            )
        } else {
            status_menu::menu_bar(
                menu_tip(
                    menu_button
                        .on_press(Message::Chrome(ChromeMsg::StatusMenuTooltipHidden(true)))
                        .into(),
                    t!("Model and layout list"),
                    tooltip_hidden,
                ),
                layout_rows,
                layout_menu_w,
            )
        };

        let add_button = button(text("+").size(12))
            .style(button::subtle)
            .padding([4, 8]);
        let add_btn = if is_start {
            tip(
                add_button.into(),
                t!("Open or create a drawing to add a layout."),
            )
        } else {
            add_button.on_press(Message::Layout(LayoutMsg::Create)).into()
        };

        // ── Right side ────────────────────────────────────────────────────
        let osnap_active = snapper.is_active();

        let vp_label = if viewport_count > 0 {
            t!("%{n} VP", n = viewport_count).into_owned()
        } else {
            String::new()
        };
        // Scale pill: opens the scale picker popup.
        // Model space: always interactive, shows annotation scale.
        // Paper space: interactive only when a viewport is active/selected.
        // Keep its text identical to the active drawing-defined scale. Rebuilding
        // the label from the numeric factor turns an architectural
        // `1/2" = 1'-0"` scale into `1:24`, mixing formats in the same control.
        let scale_label = if current_scale_name.is_empty() {
            active_scale_label(
                scale_is_model,
                annotation_scale,
                viewport_scale,
                &scale_list,
            )
            .unwrap_or_else(|| {
                if scale_is_model {
                    format_scale(Some(1.0 / annotation_scale as f64))
                } else {
                    format_scale(viewport_scale)
                }
            })
        } else {
            current_scale_name.clone()
        };
        let scale_element: Element<'_, Message> = if scale_pill_enabled {
            status_menu::menu_bar(
                menu_tip(
                    popup_pill(&scale_label),
                    t!("Annotation / Viewport Scale\nClick to change"),
                    tooltip_hidden,
                ),
                crate::ui::popup::scale_popup::menu_entries(
                    scale_is_model,
                    &current_scale_name,
                    viewport_scale,
                    &scale_list,
                    viewport_scale_input,
                ),
                if scale_is_model { 150.0 } else { 120.0 },
            )
        } else {
            status_pill(scale_label)
        };
        // Build the right-side pills, honouring the user's per-pill visibility.
        // They live in a flex-wrap flow (WrapFlow) so they spill onto extra rows
        // when the width can't hold them all on one line.
        let vis = |p: StatusPill| config.is_visible(p);
        let mut pills: Vec<Element<'_, Message>> = Vec::new();
        if !modemacro.is_empty() {
            pills.push(status_pill(modemacro));
        }
        // Not a `StatusPill` and not hideable: it is there only while a
        // plugin command runs, and leads so it is the first thing seen.
        if let Some(busy) = plugin_busy {
            let label = match busy.percent {
                Some(percent) => crate::tr!(
                    "plugin-busy",
                    "pill-progress",
                    command = busy.command.to_string(),
                    percent = percent.to_string()
                ),
                None => crate::tr!("plugin-busy", "pill", command = busy.command.to_string()),
            };
            pills.push(tip(
                busy_pill(crate::i18n::plain(label)),
                crate::tr!("plugin-busy", "pill-tip").into(),
            ));
            if let Some(line) = busy.line {
                pills.push(
                    container(
                        text(crate::ui::text_util::elide(line, BUSY_LINE_CHARS))
                            .size(12)
                            .style(|theme: &Theme| iced::widget::text::Style {
                                color: Some(crate::ui::style::readable::muted_text(theme)),
                            }),
                    )
                    .padding([4, 2])
                    .into(),
                );
            }
            match busy.cancel {
                Some(false) => pills.push(tip(
                    button(text(crate::tr!("plugin-busy", "cancel")).size(12))
                        .on_press(Message::Plugin(PluginMsg::RunCancel))
                        .padding([3, 8])
                        .into(),
                    crate::tr!("plugin-busy", "cancel-tip").into(),
                )),
                Some(true) => pills.push(busy_pill(crate::i18n::plain(crate::tr!(
                    "plugin-busy",
                    "cancel-asked"
                )))),
                None => {}
            }
        }
        // Work running off the UI thread: sits next to the plugin pill, has
        // no Cancel of its own.
        if let Some(jobs) = jobs_busy {
            let pill = match jobs.percent {
                Some(percent) => busy_progress_pill(jobs.pill_text(), percent),
                None => busy_pill(jobs.pill_text()),
            };
            pills.push(tip(pill, jobs.tip_text().into()));
        }
        for line in plugin_status {
            pills.push(status_pill(crate::ui::text_util::elide(line, BUSY_LINE_CHARS)));
        }
        if vis(StatusPill::SpaceMouse) {
            if let Some(pill) = spacemouse {
                pills.push(pill);
            }
        }
        // Not a `StatusPill` and not hideable: the scene is on a software
        // rasterizer or not drawn at all, and the popup that said so has been
        // dismissed. This stays for the session and reopens it. Many people
        // never read the command line, so this is the one place the fact
        // remains visible.
        if let Some(label) = gpu_pill_label(gpu_status) {
            let detail = match gpu_status {
                crate::scene::pipeline::GpuStatus::Software(adapter) => {
                    format!("{}\n{}", adapter.name, crate::tr!("gpu", "pill-tip"))
                }
                _ => crate::tr!("gpu", "pill-tip"),
            };
            pills.push(tip(
                warning_pill(label, Message::About(AboutMsg::GpuWarningOpen)),
                detail.into(),
            ));
        }
        if vis(StatusPill::Coords) {
            let coords_label = format_coords(cursor_world, last_point, coords_mode, picking);
            let chars = self.coords_pill_chars(coords_mode, &coords_label);
            pills.push(tip(
                fixed_width_pill(&coords_label, chars, Message::StatusBar(StatusBarMsg::CycleCoordsMode)),
                t!("Cursor coordinates ($COORDS)\nClick to cycle: static / live / polar"),
            ));
        }
        // Not a `StatusPill` (so not user-hideable yet): invisible until the
        // current scope actually has a ParametricConstraintSet, so a drawing
        // that never uses parametric constraints sees no new clutter.
        if let Some(dof) = parametric_dof {
            let pill = if dof == 0 {
                success_pill(crate::tf!("DOF: {dof}").into_owned())
            } else {
                status_pill(crate::tf!("DOF: {dof}").into_owned())
            };
            pills.push(tip(
                pill,
                if dof == 0 {
                    t!("Fully constrained — no remaining degrees of freedom")
                } else {
                    t!("Remaining degrees of freedom in the current parametric constraint scope")
                },
            ));
        }
        if let Some(enabled) = constraint_status {
            pills.push(tip(
                toggle_pill(
                    include_bytes!("../../../../../assets/icons/constrain/gc_fix.svg"),
                    enabled,
                    Message::BlockEditorSettings(BlockEditorSettingsMsg::ToggleBlockConstraintStatus),
                ),
                t!("Constraint status display (BCONSTATUSMODE)"),
            ));
        }
        // Each click removes one flagged constraint.
        if parametric_conflicts > 0 {
            pills.push(
                tip(
                    action_pill(
                        crate::tf!("⚠ {parametric_conflicts} conflicting").into_owned(),
                        Message::ResolveOneParametricConflict,
                    ),
                    t!("One or more parametric constraints conflict or are redundant\nClick to remove one and re-solve"),
                ),
            );
        }
        if vis(StatusPill::Grid) {
            pills.push(with_settings(
                tip(
                    toggle_pill(crate::ui::icons::GRID, grid, Message::StatusBar(StatusBarMsg::ToggleGrid)),
                    t!("Toggle Grid"),
                ),
                t!("Grid Settings..."),
                DraftingSettingsTab::SnapAndGrid,
            ));
        }
        if vis(StatusPill::Snap) {
            pills.push(with_settings(
                tip(
                    toggle_pill(crate::ui::icons::SNAP, grid_snap, Message::StatusBar(StatusBarMsg::ToggleGridSnap)),
                    t!("Toggle Grid Snap"),
                ),
                t!("Snap Settings..."),
                DraftingSettingsTab::SnapAndGrid,
            ));
        }
        if vis(StatusPill::Ortho) {
            pills.push(tip(
                toggle_pill(crate::ui::icons::ST_ORTHO, ortho_mode, Message::StatusBar(StatusBarMsg::ToggleOrtho)),
                t!("Orthogonal Mode\nF8"),
            ));
        }
        if vis(StatusPill::Lwt) {
            pills.push(tip(
                toggle_pill(
                    crate::ui::icons::ST_LWT,
                    lineweight_display,
                    Message::StatusBar(StatusBarMsg::ToggleLineweightDisplay),
                ),
                t!("Show Lineweight\nLWDISPLAY"),
            ));
        }
        if vis(StatusPill::Polar) {
            pills.push(polar_pill(
                polar_mode,
                polar_increment_deg,
                tooltip_hidden,
                crate::ui::popup::polar_popup::menu_entries(
                    polar_increment_deg,
                    polar_custom_input,
                ),
            ));
        }
        if vis(StatusPill::Dyn) {
            pills.push(with_settings(
                tip(
                    toggle_pill(crate::ui::icons::ST_DYN, dyn_input, Message::StatusBar(StatusBarMsg::ToggleDynInput)),
                    t!("Dynamic Input\nF12"),
                ),
                t!("Dynamic Input Settings..."),
                DraftingSettingsTab::DynamicInput,
            ));
        }
        if vis(StatusPill::Otrack) {
            pills.push(with_settings(
                tip(
                    toggle_pill(crate::ui::icons::ST_OTRACK, otrack, Message::StatusBar(StatusBarMsg::ToggleOTrack)),
                    t!("Object Snap Tracking\nF11"),
                ),
                t!("Object Snap Tracking Settings..."),
                DraftingSettingsTab::ObjectSnap,
            ));
        }
        if vis(StatusPill::Ducs) {
            pills.push(tip(
                toggle_pill(
                    crate::ui::icons::ST_DUCS,
                    dynamic_ucs,
                    Message::StatusBar(StatusBarMsg::ToggleDynamicUcs),
                ),
                t!("Dynamic UCS\nF6"),
            ));
        }
        if vis(StatusPill::Osnap) {
            pills.push(osnap_btn(
                osnap_active,
                snapper.snap_enabled,
                tooltip_hidden,
                crate::ui::popup::snap_popup::menu_entries(snapper, isometric_drafting, iso_plane),
            ));
        }
        // ── QUAD field (docs/quad-menu.md §3.6) ──────────────────────────
        // One mastertoggle left of the pill's caret opens the display-option
        // popup, both wired through `Message::Quad` / `Message::QuadOption`.
        // The mirrored flags live on `StatusBar` (refreshed per message by
        // the app). Hidden until turned on from the customization menu.
        if vis(StatusPill::Quad) {
            pills.push(quad_pill(
                self.quad.on,
                tooltip_hidden,
                crate::ui::popup::quad_status::menu_entries(self.quad),
            ));
        }
        if vis(StatusPill::Space) {
            pills.push(
                tip(
                    space_mode_btn(current_layout, in_mspace),
                    t!("PAPER: double-click viewport to enter MSPACE\nMODEL: click to switch to Model Space"),
                ),
            );
        }
        if vis(StatusPill::Scale) {
            pills.push(scale_element);
        }
        if vis(StatusPill::AnnoVisibility) {
            pills.push(tip(
                toggle_pill(
                    ST_ANNO_VISIBILITY,
                    annotation_all_visible,
                    Message::StatusBar(StatusBarMsg::ToggleAnnotationVisibility),
                ),
                t!("Show Annotation Objects"),
            ));
        }
        if vis(StatusPill::AnnoAutoAdd) {
            pills.push(tip(
                toggle_pill(
                    ST_ANNO_AUTO_ADD,
                    annotation_auto_add,
                    Message::StatusBar(StatusBarMsg::ToggleAnnotationAutoAdd),
                ),
                t!("Automatically Add Scales"),
            ));
        }
        if vis(StatusPill::VpScaleSync) {
            if let Some(synced) = viewport_scale_synced {
                pills.push(tip(
                    toggle_pill(
                        ST_VP_SCALE_SYNC,
                        synced,
                        Message::Viewport(ViewportMsg::SyncViewportAnnotationScale),
                    ),
                    t!("Viewport / Annotation Scale Sync"),
                ));
            }
        }
        if vis(StatusPill::VpLock) {
            if let Some(locked) = viewport_locked {
                pills.push(tip(
                    toggle_pill(crate::ui::icons::LOCK, locked, Message::StatusBar(StatusBarMsg::ToggleViewportLock)),
                    t!("Lock/Unlock Viewport"),
                ));
            }
        }
        if vis(StatusPill::Units) {
            pills.push(status_menu::menu_bar(
                menu_tip(
                    popup_pill(t!(crate::modules::draw::units::linear_format_short(
                        linear_format
                    ))),
                    t!("Units (LUNITS)\nHow lengths are written\nClick to change"),
                    tooltip_hidden,
                ),
                crate::ui::popup::units_popup::menu_entries(linear_format),
                140.0,
            ));
        }
        if vis(StatusPill::Geo) {
            if let Some((name, details)) = geo_system {
                pills.push(tip(popup_pill(name), details.into()));
            }
        }
        if vis(StatusPill::Transparency) {
            pills.push(tip(
                toggle_pill(
                    crate::ui::icons::ST_TRANSPARENCY,
                    transparency_display,
                    Message::StatusBar(StatusBarMsg::ToggleTransparencyDisplay),
                ),
                t!("Show Transparency\nForce opaque when off"),
            ));
        }
        if vis(StatusPill::Isolate) {
            pills.push(status_menu::menu_bar(
                menu_tip(
                    toggle_pill(
                        crate::ui::icons::ST_ISOLATE,
                        isolation_active,
                        Message::Chrome(ChromeMsg::StatusMenuTooltipHidden(true)),
                    ),
                    t!("Isolate Objects\nClick for Isolate / Hide / End"),
                    tooltip_hidden,
                ),
                crate::ui::popup::isolate_popup::menu_entries(has_selection, isolation_active),
                160.0,
            ));
        }
        if vis(StatusPill::QuickProps) {
            pills.push(with_settings(
                tip(
                    toggle_pill(
                        crate::ui::icons::ST_QUICKPROPS,
                        quick_properties,
                        Message::StatusBar(StatusBarMsg::ToggleQuickProperties),
                    ),
                    t!("Quick Properties\nFloating panel on selection"),
                ),
                t!("Quick Properties Settings..."),
                DraftingSettingsTab::QuickProperties,
            ));
        }
        if vis(StatusPill::RolloverTips) {
            pills.push(tip(
                toggle_pill(
                    crate::ui::icons::ST_ROLLOVERTIPS,
                    rollover_tips,
                    Message::StatusBar(StatusBarMsg::ToggleRolloverTips),
                ),
                crate::tr!("property-box", "button-tip").into(),
            ));
        }
        if vis(StatusPill::SelFilter) {
            pills.push(status_menu::menu_bar(
                menu_tip(
                    toggle_pill(
                        crate::ui::icons::ST_FILTER,
                        selection_filter_active,
                        Message::Chrome(ChromeMsg::StatusMenuTooltipHidden(true)),
                    ),
                    t!("Selection Filtering\nLimit which object types can be picked"),
                    tooltip_hidden,
                ),
                crate::ui::popup::selection_filter_popup::menu_entries(
                    &selection_types,
                    selection_filter,
                    sub_object_picks,
                ),
                180.0,
            ));
        }
        if vis(StatusPill::SelCycle) {
            pills.push(with_settings(
                tip(
                    toggle_pill(
                        crate::ui::icons::ST_SELCYCLE,
                        selection_cycling,
                        Message::StatusBar(StatusBarMsg::ToggleSelectionCycling),
                    ),
                    t!("Selection Cycling\nRepeat-click to step through overlapping objects"),
                ),
                t!("Selection Cycling Settings..."),
                DraftingSettingsTab::SelectionCycling,
            ));
        }
        if vis(StatusPill::Lasso) {
            pills.push(tip(
                toggle_pill(
                    crate::ui::icons::ST_LASSO,
                    lasso,
                    Message::StatusBar(StatusBarMsg::ToggleLasso),
                ),
                format!("{}\nPICKAUTO", t!("Allow Press and Drag for Lasso")).into(),
            ));
        }
        if vis(StatusPill::Vp) && !vp_label.is_empty() {
            pills.push(tip(
                status_pill(vp_label),
                t!("Viewport count in active layout"),
            ));
        }
        if toolbars_locked {
            pills.push(tip(
                toggle_pill(
                    crate::icon_assets::LOCK,
                    true,
                    Message::Toolbars(crate::ui::toolbars::Msg::Unlock),
                ),
                crate::tr!("toolbar", "statusbar-lockui").into(),
            ));
        }
        if let (true, Some(current)) = (vis(StatusPill::ViewDirection), view_direction) {
            pills.push(status_menu::menu_bar(
                menu_tip(
                    popup_pill(crate::ui::popup::view_direction_popup::view_name(current)),
                    format!("{}\n{} -VIEW", t!("View Direction"), t!("Command:")).into(),
                    tooltip_hidden,
                ),
                crate::ui::popup::view_direction_popup::menu_entries(current),
                160.0,
            ));
        }
        if vis(StatusPill::VisualStyle) {
            let label = render_style_name.unwrap_or_else(|| {
                t!(crate::modules::view::visual_style::label_for(render_mode)).into_owned()
            });
            pills.push(status_menu::menu_bar(
                menu_tip(
                    popup_pill(label),
                    format!("{}\n{} VSCURRENT", t!("Visual Style"), t!("Command:")).into(),
                    tooltip_hidden,
                ),
                crate::ui::popup::visual_style_popup::menu_entries(render_mode),
                180.0,
            ));
        }
        if vis(StatusPill::CleanScreen) {
            pills.push(tip(
                toggle_pill(
                    crate::ui::icons::ST_CLEANSCREEN,
                    clean_screen,
                    Message::Panels(PanelsMsg::ToggleCleanScreen),
                ),
                t!("Clean Screen\nHide ribbon and panels"),
            ));
        }
        if vis(StatusPill::Workspace) {
            let title = workspaces
                .iter()
                .find(|ws| ws.name.eq_ignore_ascii_case(current_workspace))
                .map_or_else(|| current_workspace.to_string(), |ws| ws.title.clone());
            pills.push(status_menu::menu_bar(
                menu_tip(
                    workspace_btn(config.workspace_label.then_some(title.clone())),
                    format!(
                        "{}\n{title}",
                        crate::tr!("toolbar", "workspace-switch")
                    )
                    .into(),
                    tooltip_hidden,
                ),
                statusbar_menu::workspace_entries(
                    workspaces,
                    current_workspace,
                    config.workspace_label,
                ),
                220.0,
            ));
        }
        // Customization handle: opens the pill show/hide menu. It sits
        // beside the pills, not among them: a pill shown or hidden from this
        // menu shifted its place in the list, which handed the open menu's
        // state to another widget and closed it after every click (#5089).
        let (custom_rows, custom_w) =
            statusbar_menu::customization_entries(config, menu_max_height);
        let customize = status_menu::menu_bar(
            menu_tip(
                customize_btn(),
                t!("Customization\nShow or hide status-bar items"),
                tooltip_hidden,
            ),
            custom_rows,
            custom_w,
        );
        // The handle stays at the right end of the bottom row, and the pills
        // fill that row from it leftwards; the ones that do not fit go to a
        // row above (#5520). It keeps the first child slot (#5089).
        let mut items = Vec::with_capacity(pills.len() + 1);
        items.push(customize);
        items.extend(pills);
        let right_status = WrapFlow::new(items)
            .spacing_x(2.0)
            .row_h(ROW_HEIGHT)
            .justify_end(true)
            .fill_from_bottom(true)
            .first_item_last(true);

        // Left area: hamburger menu + Model/layout tabs in a flex-wrap flow, so
        // they spill onto lower rows when narrow (no scroll arrows). The pills
        // use the remaining space on the final tab row when they fit; otherwise
        // WrapBar adds another right-aligned row.
        let mut left: Vec<Element<'_, Message>> = Vec::new();
        // A phone has no Escape key.
        if cfg!(target_os = "android") {
            left.push(
                button(text("ESC").size(14))
                    .on_press(Message::Shortcut(
                        crate::ui::window::shortcuts::ShortcutMsg::Pressed("ESCAPE".to_string()),
                    ))
                    .padding([4, 12])
                    .style(button::subtle)
                    .into(),
            );
        }
        left.push(menu_btn);
        // In one row: Model stays put, the other tabs scroll beside it.
        let mut strip: Vec<Element<'_, Message>> = Vec::new();
        if show_layout_tabs {
            // Paper layouts only: `layouts[0]` is always "Model". Derived once
            // from the shared `Arc` and cloned (cheap refcount bump) per tab.
            let reorderable_layouts: Arc<[String]> = Arc::from(layouts.get(1..).unwrap_or(&[]));
            // Shared once per frame: block tabs carry no reorder set, so reuse
            // one empty Arc (refcount bump) instead of allocating per tab.
            let empty_reorderable: Arc<[String]> = Arc::from([] as [String; 0]);
            let mut place = |tab: Element<'a, Message>, id: String, fixed: bool| {
                if fixed || !layout_tabs_one_row {
                    left.push(tab);
                } else {
                    strip.push(container(tab).id(iced::widget::Id::from(id)).into());
                }
            };
            for (index, name) in layouts.iter().enumerate() {
                let is_active = active_block.is_none() && name.as_str() == current_layout;
                let renaming = rename_state
                    .filter(|(orig, _)| orig.as_str() == name.as_str())
                    .map(|(_, edit)| edit.as_str());
                let switch_msg = Message::Layout(LayoutMsg::Switch(name.to_owned()));
                let tab = space_tab(
                    name.to_owned(),
                    is_active,
                    // The layout to go back to from Model.
                    layout_tabs_one_row
                        && current_layout == "Model"
                        && last_layout == Some(name.as_str()),
                    renaming,
                    !is_start,
                    reorderable_layouts.clone(),
                    layout_tabs_one_row,
                    switch_msg,
                    LAYOUT_TAB_KEY,
                );
                place(tab, format!("{LAYOUT_TAB_KEY}:{name}"), index == 0);
            }
            for name in block_tabs.iter() {
                let is_active = active_block.as_deref() == Some(name.as_str());
                let switch_msg = Message::BlockEdit(BlockEditMsg::Switch(name.to_owned()));
                let tab = space_tab(
                    name.to_owned(),
                    is_active,
                    false,
                    None,
                    !is_start,
                    empty_reorderable.clone(),
                    layout_tabs_one_row,
                    switch_msg,
                    BLOCK_TAB_KEY,
                );
                place(tab, format!("{BLOCK_TAB_KEY}:{name}"), false);
            }
            place(add_btn, String::new(), false);
        }
        let left_area = iced::widget::Row::with_children(left)
            .spacing(2.0)
            .align_y(iced::Center)
            .wrap()
            .vertical_spacing(0.0);

        let mut wrap = WrapBar::new(left_area.into(), right_status.into())
            .min_row_h(ROW_HEIGHT)
            .justify_end(true)
            .report_height(self.height.clone());
        if !strip.is_empty() {
            wrap = wrap.middle(tab_strip(strip)).min_middle(MIN_TAB_STRIP_W);
        }

        container(wrap)
            .style(|theme: &Theme| {
                let palette = theme.palette();
                container::Style {
                    background: Some(Background::Color(palette.background.base.color)),
                    border: Border {
                        color: palette.background.neutral.color,
                        width: 1.0,
                        radius: 0.0.into(),
                    },
                    ..Default::default()
                }
            })
            .width(Length::Fill)
            // One row matches the drawing (document) tab bar height so the three
            // horizontal strips — tabs, status bar, command line — line up.
            // WrapBar vertically centres every pill (issue #216) and grows to a
            // second row when the width can't hold both blocks.
            .padding([0, 4])
            .into()
    }
}

// ── Coordinate readout ────────────────────────────────────────────────────

/// The readout, in the drawing's own linear units.
///
/// Lengths went out at four decimal places whatever the drawing asked for, so a
/// drawing set to architectural units read its coordinates in decimals, and one
/// asking for two places got four. `format_length` is the same helper the
/// properties panel formats through, so both now say a length the same way.
fn format_coords(
    cursor: glam::DVec3,
    last: Option<glam::DVec3>,
    mode: i16,
    picking: bool,
) -> String {
    use crate::entities::common::format_length as len;
    let abs = |p: glam::DVec3| format!("{}, {}, {}", len(p.x), len(p.y), len(p.z));
    match mode {
        // Static: show the last picked point; the readout freezes between picks.
        0 => abs(last.unwrap_or(cursor)),
        // Polar: distance < angle relative to the last point while a command is
        // prompting for a point; absolute otherwise.
        2 => match (picking, last) {
            (true, Some(l)) => {
                let d = cursor - l;
                let dist = (d.x * d.x + d.y * d.y).sqrt();
                // A bearing, so it is counted from the drawing's zero and runs
                // the way the drawing says — and comes back out in the same
                // form the polar input accepts.
                let ang = d.y.atan2(d.x);
                format!(
                    "{} < {}",
                    len(dist),
                    crate::entities::common::format_direction(ang)
                )
            }
            _ => abs(cursor),
        },
        // 1 (default) and anything else: live absolute.
        _ => abs(cursor),
    }
}

// ── Customization handle ──────────────────────────────────────────────────

/// The Workspace Switching gear, with the workspace's name when it is
/// shown.
fn workspace_btn(label: Option<String>) -> Element<'static, Message> {
    let mut content = iced::widget::Row::new()
        .push(crate::ui::icons::themed_secondary(crate::ui::icons::GEAR, 16.0))
        .spacing(4.0)
        .align_y(iced::Center);
    if let Some(label) = label {
        content = content.push(text(label).size(11));
    }
    button(content)
        .on_press(Message::Chrome(ChromeMsg::StatusMenuTooltipHidden(true)))
        .style(button::subtle)
        .padding([4, 8])
        .into()
}

fn customize_btn() -> Element<'static, Message> {
    button(crate::ui::icons::themed_secondary(
        crate::ui::icons::MENU,
        16.0,
    ))
    .on_press(Message::Chrome(ChromeMsg::StatusMenuTooltipHidden(true)))
    .style(button::subtle)
    .padding([4, 8])
    .into()
}

// ── Tooltip helper ────────────────────────────────────────────────────────

fn tip<'a>(
    content: Element<'a, Message>,
    label: std::borrow::Cow<'static, str>,
) -> Element<'a, Message> {
    tip_node(content, text(label).size(11).into())
}

/// A menu root shows its tooltip until clicked. Moving from the root into the
/// opened menu resets suppression for the next hover without covering the menu.
fn menu_tip<'a>(
    content: Element<'a, Message>,
    label: std::borrow::Cow<'static, str>,
    hidden: bool,
) -> Element<'a, Message> {
    let content = if hidden { content } else { tip(content, label) };

    mouse_area(content)
        .on_exit(Message::Chrome(ChromeMsg::StatusMenuTooltipHidden(false)))
        .into()
}

/// Like [`tip`] but the tooltip body is any element — used to embed an SVG
/// glyph (e.g. the dropdown caret) instead of a Unicode character that renders
/// as tofu on the web. (#138)
fn tip_node<'a>(content: Element<'a, Message>, body: Element<'a, Message>) -> Element<'a, Message> {
    tooltip(
        content,
        container(body)
            .style(container::bordered_box)
            .padding([4, 8]),
        TipPos::Top,
    )
    .into()
}

// ── Simple toggle pill ────────────────────────────────────────────────────

/// A status-bar toggle, drawn as a tinted icon (issue #216: the old size-10
/// text labels were too small to read). The name lives in the tooltip each
/// call site already wraps it with.
/// `pill` with a right-click menu of one row, `label`, that opens Drafting
/// Settings on `tab`.
fn with_settings<'a>(
    pill: Element<'a, Message>,
    label: std::borrow::Cow<'static, str>,
    tab: DraftingSettingsTab,
) -> Element<'a, Message> {
    ContextMenu::new(pill, move || {
        crate::ui::kit::menu::view(vec![crate::ui::kit::menu::Item::new(
            label.clone(),
            Message::Drafting(DraftingMsg::OpenDraftingSettings(tab)),
        )])
    })
    .into()
}

fn toggle_pill(icon: &'static [u8], active: bool, msg: Message) -> Element<'static, Message> {
    let icon = if active {
        crate::ui::icons::themed_primary_weak_text(icon, 17.0)
    } else {
        crate::ui::icons::themed_secondary(icon, 17.0)
    };
    button(icon)
        .on_press(msg)
        .style(move |theme: &Theme, status| {
            let mut style = button::subtle(theme, status);
            if active {
                let palette = theme.palette();
                style.background = Some(Background::Color(palette.primary.weak.color));
                style.text_color = palette.primary.weak.text;
                style.border.color = match status {
                    button::Status::Hovered => palette.primary.strong.color,
                    _ => palette.primary.base.color,
                };
                style.border.width = 1.0;
            }
            style
        })
        .padding([4, 7])
        .into()
}

// ── Split pill (toggle + dropdown caret) ──────────────────────────────────
//
// Shared chrome for every status-bar pill that pairs a toggle with a picker
// popup (OSNAP, POLAR, …): one outer border wraps the caller's `main` region
// and a dropdown caret, so both halves read as a single integrated control and
// the border / background / caret / sizing live in exactly ONE place.

/// Wrap a caller-built, already-click-wired `main` element together with its
/// menu-bearing dropdown caret.
fn split_pill<'a>(
    main: Element<'static, Message>,
    caret: Element<'a, Message>,
    active: bool,
) -> Element<'a, Message> {
    container(row![main, caret].spacing(3).align_y(iced::Center))
        .style(move |theme: &Theme| {
            let palette = theme.palette();
            container::Style {
                background: Some(Background::Color(if active {
                    palette.primary.weak.color
                } else {
                    palette.background.weakest.color
                })),
                border: Border {
                    color: if active {
                        palette.primary.base.color
                    } else {
                        palette.background.neutral.color
                    },
                    width: 1.0,
                    radius: 2.0.into(),
                },
                ..Default::default()
            }
        })
        .padding([4, 6])
        .into()
}

// ── Polar tracking pill ───────────────────────────────────────────────────
//
// Main: left-click toggles polar on/off; right-click cycles the increment.
// Caret: opens the angle picker.

fn polar_pill<'a>(
    active: bool,
    increment_deg: f32,
    tooltip_hidden: bool,
    entries: Vec<StatusMenuEntry<'a>>,
) -> Element<'a, Message> {
    let angle = crate::ui::popup::polar_popup::angle_label(increment_deg);
    let tooltip_text = t!(
        "Polar Tracking (%{angle})\nF10 — left-click on/off\nRight-click cycles · ▾ picks angle",
        angle = angle,
    );

    // Right-click quick-cycles through the same increments the picker lists.
    const CYCLE: &[f32] = &[90.0, 45.0, 30.0, 22.5, 18.0, 15.0, 10.0, 5.0, 1.0];
    let next_angle = match CYCLE.iter().position(|&a| (a - increment_deg).abs() < 1e-3) {
        Some(i) => CYCLE[(i + 1) % CYCLE.len()],
        None => 45.0,
    };

    let polar_icon = if active {
        crate::ui::icons::themed_primary_weak_text(crate::ui::icons::ST_POLAR, 17.0)
    } else {
        crate::ui::icons::themed_secondary(crate::ui::icons::ST_POLAR, 17.0)
    };
    let main = mouse_area(
        row![
            polar_icon,
            text(angle).size(11).style(move |theme: &Theme| {
                let palette = theme.palette();
                text::Style {
                    color: Some(if active {
                        palette.primary.weak.text
                    } else {
                        crate::ui::style::readable::muted_text(theme)
                    }),
                }
            }),
        ]
        .spacing(2)
        .align_y(iced::Center),
    )
    .on_press(Message::StatusBar(StatusBarMsg::TogglePolar))
    .on_right_press(Message::StatusBar(StatusBarMsg::SetPolarAngle(next_angle)));
    let main = tooltip(
        main,
        container(text(tooltip_text).size(11))
            .style(container::bordered_box)
            .padding([4, 8]),
        TipPos::Top,
    );

    let caret = status_menu::menu_bar(
        menu_tip(
            mouse_area(
                container(if active {
                    crate::ui::icons::themed_primary_weak_arrow_down(9.0)
                } else {
                    crate::ui::icons::themed_secondary_arrow_down(9.0)
                })
                .padding([4, 7]),
            )
            .on_press(Message::Chrome(ChromeMsg::StatusMenuTooltipHidden(true)))
            .into(),
            t!("Polar angle\nClick to choose"),
            tooltip_hidden,
        ),
        entries,
        120.0,
    );

    split_pill(main.into(), caret, active)
}

// ── OSNAP pill ─────────────────────────────────────────────────────────────
//
// Main: toggles the global snap on/off. Caret: opens the snap-type dropdown.

// ── Quad toggle pill ───────────────────────────────────────────────────
//
// Main: toggles the quad cursor menu on/off (`Message::Quad(Toggle)`,
// docs/quad-menu.md §3.6). Caret: the display-option popup
// (`quad_status::menu_entries` → `Message::QuadOption`). No SVG: the pills
// with text labels (PAPER, scale) set the precedent, and the quad has no
// dedicated icon file.

fn quad_pill<'a>(
    on: bool,
    tooltip_hidden: bool,
    entries: Vec<StatusMenuEntry<'a>>,
) -> Element<'a, Message> {
    let label = text(t!("QUAD")).size(11).style(move |theme: &Theme| {
        let palette = theme.palette();
        text::Style {
            color: Some(if on {
                palette.primary.weak.text
            } else {
                crate::ui::style::readable::muted_text(theme)
            }),
        }
    });
    let main = mouse_area(container(label).padding([2, 0]))
        .on_press(Message::Quad(crate::ui::popup::quad_menu::QuadMsg::Toggle));
    let main = tooltip(
        main,
        container(text(t!("Quad cursor menu\nClick to toggle on/off")).size(11))
            .style(container::bordered_box)
            .padding([4, 8]),
        TipPos::Top,
    );

    let caret = status_menu::menu_bar(
        menu_tip(
            mouse_area(
                container(if on {
                    crate::ui::icons::themed_primary_weak_arrow_down(9.0)
                } else {
                    crate::ui::icons::themed_secondary_arrow_down(9.0)
                })
                .padding([4, 7]),
            )
            .on_press(Message::Chrome(ChromeMsg::StatusMenuTooltipHidden(true)))
            .into(),
            t!("Quad display options\nClick to choose"),
            tooltip_hidden,
        ),
        entries,
        crate::ui::popup::quad_status::menu_width(),
    );

    split_pill(main.into(), caret, on)
}

fn osnap_btn<'a>(
    active: bool,
    snap_enabled: bool,
    tooltip_hidden: bool,
    entries: Vec<StatusMenuEntry<'a>>,
) -> Element<'a, Message> {
    let on = active || snap_enabled;
    let snap_icon = if on {
        crate::ui::icons::themed_primary_weak_text(crate::ui::icons::ST_OSNAP, 17.0)
    } else {
        crate::ui::icons::themed_secondary(crate::ui::icons::ST_OSNAP, 17.0)
    };
    let main = tip(
        mouse_area(snap_icon)
            .on_press(Message::StatusBar(StatusBarMsg::ToggleSnapEnabled))
            .into(),
        t!("Object Snap: toggle on/off\nF3"),
    );

    let caret = status_menu::menu_bar(
        menu_tip(
            mouse_area(
                container(if on {
                    crate::ui::icons::themed_primary_weak_arrow_down(9.0)
                } else {
                    crate::ui::icons::themed_secondary_arrow_down(9.0)
                })
                .padding([4, 7]),
            )
            .on_press(Message::Chrome(ChromeMsg::StatusMenuTooltipHidden(true)))
            .into(),
            t!("Object Snap list\nClick to choose snap types"),
            tooltip_hidden,
        ),
        entries,
        210.0,
    );

    split_pill(main, caret, on)
}

// ── Helpers ───────────────────────────────────────────────────────────────

/// The switch between layout tabs that wrap and tabs in one row.
fn one_row_item(one_row: bool) -> crate::ui::kit::menu::Item {
    crate::ui::kit::menu::Item::new(
        crate::tr!("layout-tabs", "one-row"),
        Message::Panels(PanelsMsg::ToggleLayoutTabsOneRow),
    )
    .mark(crate::ui::kit::menu::Mark::Check(one_row))
}

/// The layout tabs' one row: what does not fit scrolls sideways, with the
/// wheel too, and the ☰ menu lists all of them.
fn tab_strip(tabs: Vec<Element<'_, Message>>) -> Element<'_, Message> {
    use iced::widget::scrollable::{Direction, Scrollbar};
    let tabs = iced::widget::Row::with_children(tabs)
        .spacing(2.0)
        .align_y(iced::Center);
    // Inside the scrollable, which takes no upright wheel for a sideways row
    // and swallows the next turn once it was scrolled from outside.
    let tabs = mouse_area(tabs).on_scroll(|delta| {
        let dx = match delta {
            iced::mouse::ScrollDelta::Lines { x, y } => -60.0 * (x + y),
            iced::mouse::ScrollDelta::Pixels { x, y } => -(x + y),
        };
        Message::Chrome(ChromeMsg::ScrollLayoutTabs(dx))
    });
    iced::widget::scrollable(tabs)
        .id(LAYOUT_TABS_SCROLL_ID)
        .direction(Direction::Horizontal(
            Scrollbar::new().width(0.0).scroller_width(0.0),
        ))
        .width(Length::Fill)
        .into()
}

/// Scrolls the row of layout tabs until the tab `key` ([`LAYOUT_TAB_KEY`] or
/// [`BLOCK_TAB_KEY`], a colon and its name) is in view.
pub fn show_layout_tab<T: 'static>(key: String) -> impl iced::advanced::widget::Operation<T> {
    crate::ui::show_in_strip::show_in_strip(LAYOUT_TABS_SCROLL_ID.into(), key.into())
}

fn layout_tab_context_menu(name: String, one_row: bool) -> Element<'static, Message> {
    use crate::ui::kit::menu::{view as menu, Item};
    // Model can't be copied, renamed or deleted.
    if name == "Model" {
        return menu(vec![
            Item::new(t!("New Layout"), Message::Layout(LayoutMsg::Create)),
            Item::Separator,
            one_row_item(one_row),
        ]);
    }
    menu(vec![
        Item::new(t!("New Layout"), Message::Layout(LayoutMsg::Create)),
        Item::new(t!("Copy"), Message::Layout(LayoutMsg::Copy(name.clone()))),
        Item::new(t!("Rename"), Message::Layout(LayoutMsg::RenameStart(name.clone()))),
        Item::new(t!("Delete"), Message::Layout(LayoutMsg::Delete(name.clone()))),
        Item::new(t!("Page Setup"), Message::Layout(LayoutMsg::PageSetup(name.clone()))),
        Item::new(t!("Plot"), Message::Layout(LayoutMsg::Plot(name.clone()))),
        Item::new(t!("Export Layout to Model..."), Message::Layout(LayoutMsg::Export(name))),
        Item::new(t!("Publish..."), Message::Command("PUBLISH".to_string())),
        Item::Separator,
        one_row_item(one_row),
    ])
}

/// A layout tab button.
///
/// When `rename_edit` is `Some(value)` the tab shows an inline text input
/// instead of the normal button.  The tab is not renameable when it is the
/// "Model" tab (callers simply never pass `Some` for that name).
/// `is_last` outlines the tab of the layout that was current before Model.
#[allow(clippy::too_many_arguments)]
fn space_tab<'a>(
    label: String,
    is_active: bool,
    is_last: bool,
    rename_edit: Option<&'a str>,
    enabled: bool,
    reorderable_layouts: Arc<[String]>,
    one_row: bool,
    switch_msg: Message,
    report_key_prefix: &'static str,
) -> Element<'a, Message> {
    let tab_style = move |theme: &Theme| {
        let palette = theme.palette();
        let text_color = if !enabled {
            palette.background.base.text.scale_alpha(0.42)
        } else if is_active {
            palette.primary.weak.text
        } else {
            crate::ui::style::readable::muted_text(theme)
        };
        container::Style {
            background: is_active.then_some(Background::Color(palette.primary.weak.color)),
            border: Border {
                color: if is_active {
                    palette.primary.base.color
                } else if is_last {
                    palette.background.strong.color
                } else {
                    Color::TRANSPARENT
                },
                width: if is_active || is_last { 1.0 } else { 0.0 },
                radius: 2.0.into(),
            },
            text_color: Some(text_color),
            ..Default::default()
        }
    };

    if !enabled {
        let display = container(text(label.clone()).size(12))
            .style(tab_style)
            .padding([4, 10]);
        crate::ui::wrap_bar::PosReport::owned(
            format!("{report_key_prefix}:{label}"),
            tip(
                display.into(),
                t!("Open or create a drawing to switch layouts."),
            ),
        )
        .into()
    } else if let Some(edit_val) = rename_edit {
        // Inline rename text input with a cancel (✕) button.
        let input = text_input("", edit_val)
            .id(iced::widget::Id::new(LAYOUT_RENAME_INPUT_ID))
            .on_input(|v0| Message::Layout(LayoutMsg::RenameEdit(v0)))
            .on_submit(Message::Layout(LayoutMsg::RenameCommit))
            .size(12)
            .padding([3, 6])
            .width(Length::Fixed(90.0));

        let cancel_btn = button(crate::ui::icons::themed_secondary(
            crate::ui::icons::CLOSE,
            10.0,
        ))
        .on_press(Message::Layout(LayoutMsg::RenameCancel))
        .style(button::subtle)
        .padding([4, 4]);

        row![input, cancel_btn]
            .spacing(0)
            .align_y(iced::Center)
            .into()
    } else {
        // Normal clickable tab — left click switches. Paper-layout tabs are
        // wrapped in `ContextMenu`, which owns right-click handling.
        let display = container(text(label.clone()).size(12))
            .style(tab_style)
            .padding([4, 10]);

        let reorders = reorderable_layouts.contains(&label);
        let has_context_menu = report_key_prefix == LAYOUT_TAB_KEY;
        let report_key = format!("{report_key_prefix}:{label}");
        let tab = mouse_area(display).on_press(switch_msg);
        let tab: Element<'a, Message> = if reorders {
            crate::ui::wrap_bar::ReorderTab::layout(label.clone(), reorderable_layouts, tab).into()
        } else {
            tab.into()
        };

        let tab = if has_context_menu {
            ContextMenu::new(tab, move || layout_tab_context_menu(label.clone(), one_row)).into()
        } else {
            tab
        };
        crate::ui::wrap_bar::PosReport::owned(report_key, tab).into()
    }
}

/// Space-mode toggle button in the status bar.
///
/// - Model tab            → "MODEL"  (non-clickable, informational)
/// - Layout, PSPACE       → "PAPER"  (click → MspaceCommand: enter MSPACE)
/// - Layout, MSPACE       → "MODEL"  (click → ExitViewport: return to PSPACE)
fn space_mode_btn(current_layout: &str, in_mspace: bool) -> Element<'static, Message> {
    let is_model_tab = current_layout == "Model";

    // Labels and styling follow the conventional drafting layout:
    //   PAPER = currently in paper-space editing
    //   MODEL = currently in model-space editing (either the Model tab or MSPACE)
    let (label, active, on_press) = if is_model_tab {
        (t!("MODEL"), false, None::<Message>)
    } else if in_mspace {
        (t!("MODEL"), true, Some(Message::Space(SpaceMsg::ExitViewport)))
    } else {
        (t!("PAPER"), false, Some(Message::Space(SpaceMsg::MspaceCommand)))
    };

    let clickable = on_press.is_some();
    let mut btn = button(text(label).size(12))
        .style(move |theme: &Theme, status| {
            let mut style = button::subtle(theme, status);
            if active {
                let palette = theme.palette();
                style.background = Some(Background::Color(match status {
                    button::Status::Hovered if clickable => palette.primary.base.color,
                    _ => palette.primary.weak.color,
                }));
                style.text_color = palette.primary.weak.text;
                style.border.color = palette.primary.base.color;
                style.border.width = 1.0;
            }
            style
        })
        .padding([4, 7]);

    if let Some(msg) = on_press {
        btn = btn.on_press(msg);
    }

    btn.into()
}

fn status_pill(label: impl Into<String>) -> Element<'static, Message> {
    container(text(label.into()).size(12))
        .style(container::bordered_box)
        .padding([4, 8])
        .into()
}

/// A success-colored status pill used when no degrees of freedom remain.
/// The status-bar text for a degraded graphics verdict; `None` when there is
/// nothing to say, which is the case the bar must not clutter.
fn gpu_pill_label(status: &crate::scene::pipeline::GpuStatus) -> Option<String> {
    use crate::scene::pipeline::GpuStatus;
    match status {
        GpuStatus::Software(_) => Some(crate::tr!("gpu", "pill-software")),
        GpuStatus::NoRenderer => Some(crate::tr!("gpu", "pill-no-renderer")),
        GpuStatus::Unknown | GpuStatus::Hardware(_) => None,
    }
}

/// The most characters of a running plugin command's output line the status
/// bar shows.
const BUSY_LINE_CHARS: usize = 60;

/// A pill in the theme's primary colours: work is in progress, nothing to
/// click.
fn busy_pill(label: impl Into<String>) -> Element<'static, Message> {
    container(text(label.into()).size(12))
        .style(|theme: &Theme| {
            let palette = theme.palette();
            container::Style {
                background: Some(Background::Color(palette.primary.weak.color)),
                text_color: Some(palette.primary.weak.text),
                border: Border {
                    color: palette.primary.base.color,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            }
        })
        .padding([4, 8])
        .into()
}

/// Width of the bar under a busy pill's label.
const BUSY_BAR_WIDTH: f32 = 120.0;
/// Thickness of that bar.
const BUSY_BAR_HEIGHT: f32 = 3.0;

/// [`busy_pill`] with a bar under its label: how far the lone running job has
/// got, readable at a glance without the figure.
fn busy_progress_pill(label: impl Into<String>, percent: u8) -> Element<'static, Message> {
    use iced::widget::{column, stack, Space};
    let fill = BUSY_BAR_WIDTH * f32::from(percent.min(100)) / 100.0;
    let track = container(
        Space::new()
            .width(Length::Fixed(BUSY_BAR_WIDTH))
            .height(Length::Fixed(BUSY_BAR_HEIGHT)),
    )
    .style(|theme: &Theme| container::Style {
        background: Some(Background::Color(theme.palette().background.strong.color)),
        border: Border {
            radius: 1.5.into(),
            ..Default::default()
        },
        ..Default::default()
    });
    let done = container(
        Space::new()
            .width(Length::Fixed(fill))
            .height(Length::Fixed(BUSY_BAR_HEIGHT)),
    )
    .style(|theme: &Theme| container::Style {
        background: Some(Background::Color(theme.palette().primary.base.color)),
        border: Border {
            radius: 1.5.into(),
            ..Default::default()
        },
        ..Default::default()
    });
    let bar = stack![track, done]
        .width(Length::Fixed(BUSY_BAR_WIDTH))
        .height(Length::Fixed(BUSY_BAR_HEIGHT));
    container(column![text(label.into()).size(12), bar].spacing(2))
        .style(|theme: &Theme| {
            let palette = theme.palette();
            container::Style {
                background: Some(Background::Color(palette.primary.weak.color)),
                text_color: Some(palette.primary.weak.text),
                border: Border {
                    color: palette.primary.base.color,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            }
        })
        .padding([2, 8])
        .into()
}

/// A pill in the theme's warning colours: the only status-bar item that
/// means "something is wrong", so it must not look like a toggle.
fn warning_pill(label: impl Into<String>, msg: Message) -> Element<'static, Message> {
    button(text(label.into()).size(12))
        .on_press(msg)
        .style(button::warning)
        .padding([4, 8])
        .into()
}

fn success_pill(label: impl Into<String>) -> Element<'static, Message> {
    container(text(label.into()).size(12))
        .style(|theme: &Theme| {
            let palette = theme.palette();
            container::Style {
                background: Some(Background::Color(palette.success.weak.color)),
                text_color: Some(palette.success.weak.text),
                border: Border {
                    color: palette.success.base.color,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            }
        })
        .padding([4, 8])
        .into()
}

// ── Scale popup button ────────────────────────────────────────────────────

/// Shared visual root for labelled status-bar menus (units, scale, …).
fn popup_pill(label: impl Into<String>) -> Element<'static, Message> {
    action_pill(label, Message::Chrome(ChromeMsg::StatusMenuTooltipHidden(true)))
}

/// An action pill whose label area holds `chars` characters, so its width
/// does not follow a changing label (7 px per character of the 12 px text).
fn fixed_width_pill(label: &str, chars: usize, msg: Message) -> Element<'static, Message> {
    button(
        container(text(label.to_string()).size(12))
            .width(Length::Fixed(chars as f32 * 7.0))
            .align_x(iced::alignment::Horizontal::Center),
    )
    .on_press(msg)
    .style(button::subtle)
    .padding([4, 7])
    .into()
}

fn action_pill(label: impl Into<String>, msg: Message) -> Element<'static, Message> {
    let label = label.into();
    button(text(label).size(12))
        .on_press(msg)
        .style(button::subtle)
        .padding([4, 7])
        .into()
}

// ── Scale display ─────────────────────────────────────────────────────────

/// Formats a viewport scale factor as a human-readable ratio string.
///
/// - `None`  → "1:1"  (model space or no viewport yet)
/// - `1.0`   → "1:1"
/// - `0.02`  → "1:50"
/// - `2.0`   → "2:1"
fn format_scale(scale: Option<f64>) -> String {
    let s = match scale {
        None => return "1:1".to_string(),
        Some(v) if v <= 0.0 => return "1:1".to_string(),
        Some(v) => v,
    };

    // Try to express as a clean integer ratio.
    if s >= 1.0 {
        let n = s.round() as u32;
        if (s - n as f64).abs() < 0.01 * s {
            return if n == 1 {
                "1:1".to_string()
            } else {
                format!("{}:1", n)
            };
        }
    } else {
        let inv = (1.0 / s).round() as u32;
        if (s - 1.0 / inv as f64).abs() < 0.01 * s {
            return format!("1:{}", inv);
        }
    }

    // Fall back to a decimal string.
    format!("{:.4}", s)
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_string()
}

fn active_scale_label(
    is_model: bool,
    annotation_scale: f32,
    viewport_scale: Option<f64>,
    scales: &[(String, f32, f64)],
) -> Option<String> {
    scales
        .iter()
        .find(|(_, anno_scale, vp_scale)| {
            if is_model {
                (annotation_scale - *anno_scale).abs() < 0.001 * annotation_scale.max(0.001)
            } else {
                viewport_scale
                    .map(|current| (current - *vp_scale).abs() < 0.001 * vp_scale.max(0.001))
                    .unwrap_or(false)
            }
        })
        .map(|(label, _, _)| label.clone())
}

#[cfg(test)]
mod coords_width_tests {
    use super::*;

    #[test]
    fn coords_pill_width_only_grows_within_a_mode() {
        // The readout's length follows the cursor; the pill keeps the widest
        // so far, so the bar does not flip between one and two rows.
        let bar = StatusBar::new();
        assert_eq!(bar.coords_pill_chars(1, "1 5/16\", -9'-6 55/64\", 0\""), 25);
        assert_eq!(
            bar.coords_pill_chars(1, "302'-5 9/32\", -175'-9 27/64\", 0\""),
            32
        );
        assert_eq!(bar.coords_pill_chars(1, "1\", 2\", 0\""), 32);
        // Another mode measures afresh.
        assert_eq!(bar.coords_pill_chars(2, "10' < 45d"), 9);
    }
}

#[cfg(test)]
mod jobs_busy_tests {
    use super::*;

    fn jobs(labels: &[&str], percent: Option<u8>) -> JobsBusy {
        JobsBusy {
            labels: labels.iter().map(|l| l.to_string()).collect(),
            percent,
        }
    }

    #[test]
    fn a_lone_job_shows_its_own_label() {
        let text = jobs(&["Importing PDF page 2"], None).pill_text();
        assert!(text.contains("Importing PDF page 2"), "{text}");
    }

    #[test]
    fn a_lone_job_with_progress_shows_the_percent() {
        let text = jobs(&["Exporting"], Some(42)).pill_text();
        assert!(text.contains("Exporting") && text.contains("42"), "{text}");
    }

    #[test]
    fn several_jobs_show_a_count_not_the_labels() {
        let text = jobs(&["A job", "B job", "C job"], None).pill_text();
        assert!(text.contains('3'), "{text}");
        assert!(!text.contains("A job"), "{text}");
    }

    #[test]
    fn the_tip_lists_every_label() {
        let tip = jobs(&["A job", "B job"], None).tip_text();
        assert!(tip.contains("A job") && tip.contains("B job"), "{tip}");
    }
}
