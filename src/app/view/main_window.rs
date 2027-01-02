//! The main window: title bar, ribbon, docks, viewport, status bar and the
//! dialogs over them.

use super::*;
use iced::widget::column;

/// When each section of a frame's widget tree began, while PERF is on.
struct BuildMarks {
    started: Option<iced::time::Instant>,
    marks: std::cell::RefCell<Vec<(&'static str, f64)>>,
}

impl BuildMarks {
    fn start() -> Self {
        Self {
            started: crate::perf::enabled().then(iced::time::Instant::now),
            marks: std::cell::RefCell::new(Vec::with_capacity(8)),
        }
    }

    fn mark(&self, name: &'static str) {
        if let Some(t0) = self.started {
            self.marks
                .borrow_mut()
                .push((name, t0.elapsed().as_secs_f64() * 1000.0));
        }
    }

    /// Which part of the widget tree the frame went into. Reported as a
    /// breakdown rather than one number, because a first switch to a paper
    /// layout spends seconds here and `view` alone cannot say where.
    fn report(&self) {
        let Some(t0) = self.started else {
            return;
        };
        self.mark("end");
        let total = t0.elapsed().as_secs_f64() * 1000.0;
        if total >= 1.0 {
            let marks = self.marks.borrow();
            // A mark opens a section; the following mark closes it, so a
            // section's cost is the gap to its successor. The first mark
            // is preceded by the preamble, reported as `head`.
            let mut detail = String::new();
            if let Some((_, first)) = marks.first() {
                let _ =
                    std::fmt::Write::write_fmt(&mut detail, format_args!(" head={first:.1}"));
            }
            for pair in marks.windows(2) {
                let _ = std::fmt::Write::write_fmt(
                    &mut detail,
                    format_args!(" {}={:.1}", pair[0].0, pair[1].1 - pair[0].1),
                );
            }
            crate::perf_record!("[perf] view-detail total={total:.1}ms{detail}");
        }
    }
}

impl OpenCADStudio {
    /// The primary window: viewport, ribbon, tab bar, status bar. Split out of
    /// `view` so the single-window web build can render it directly, bypassing
    /// the multi-window id dispatch above (the web build has no extra windows).
    pub fn view_main(&self) -> Element<'_, Message> {
        let marks = BuildMarks::start();
        let mark = |name: &'static str| marks.mark(name);

        let main_idx = self.main_window_tab_index();
        let viewport_stack = self.build_document_viewport(main_idx, &mark);

        // Ribbon, dock panels, title bar and status bar always track `active_tab`
        // (whether docked in the main window or focused in a detached drawing window).
        let tab = &self.tabs[self.active_tab];
        let is_paper = tab.scene.session.current_layout != "Model";
        let center_stack = self.workspace_row(main_idx, tab, viewport_stack);

        // A plugin's greyed tools belong to the drawing it greyed them in.
        crate::ui::ribbon::set_disabled_tools(&self.tabs[self.active_tab].plugin_disabled_tools);
        // Stage S07: the declared commands' buttons follow the same
        // drawing's selection — the refresh rebuilds the whole disabled
        // set (greyed tools included), so the ribbon never shows a stale
        // selection state.
        #[cfg(not(target_arch = "wasm32"))]
        crate::plugin::bindings::refresh_declared_command_tools(self);
        self.ribbon.set_qat_lists(self.qat_app_lists());
        let main_ui = self.main_column(main_idx, tab, center_stack, &mark);
        mark("overlays");

        let composed = self.with_ribbon_layers(main_ui, is_paper);
        let modal_underlay = self.with_plot_parent(composed);

        // Open tool dialogs float over the drawing without blocking it; a
        // modal dialog below then covers them too.
        let modal_underlay = self.with_tool_windows(modal_underlay);

        // ── In-canvas modal dialogs (Plan B) ───────────────────────────────
        // Former pop-up windows render as overlays here, so they work on both
        // the native (single main window) and web builds.
        // A dialog in a window of its own is drawn there, also while it is
        // the active modal (the colour picker it opened holds it).
        let in_own_window = self.active_modal.is_some_and(|kind| {
            self.tool_ui.tool_windows
                .iter()
                .any(|tool| tool.kind == kind && !tool.in_canvas())
        });
        let shown_dialog = self.modal_content().filter(|_| !in_own_window);
        let (base, dialog_covers) = self.with_modal_dialog(modal_underlay, shown_dialog);
        // A dialog's backdrop covers the title bar (see `with_window_frame`).
        // So does the shade of a plugin dialog that blocks the window.
        let mut covered = self.plugin_dialog_blocks() || dialog_covers;
        marks.report();

        // Shared CAD colour picker. Indexed ACI colours use OpenCADStudio's own
        // dialog; True Color keeps the existing iced_aw gradient picker.
        let top: Element<'_, Message> = if let Some(picker) = self.colors.color_picker.as_ref() {
            // While the eyedropper is picking, the panel steps aside so the
            // whole window can be sampled.
            if let Some(eyedropper) = picker.eyedropper_view() {
                return iced::widget::stack![base, eyedropper].into();
            }
            if in_own_window {
                iced::widget::stack![base].into()
            } else {
                covered = true;
                crate::ui::modal::modal(
                    base,
                    t!("Select Color"),
                    picker.view(),
                    Message::ColorWindow(ColorWindowMsg::CloseColorPicker),
                    self.modal_frame.modal_offset,
                    crate::ui::modal::ModalOptions::NOTICE,
                )
            }
        } else {
            iced::widget::stack![base].into()
        };
        #[cfg(not(target_arch = "wasm32"))]
        let top = if self.windows.file_drop_hover_window.is_some()
            && self.windows.file_drop_hover_window == self.windows.main_window
        {
            iced::widget::stack![top, file_drop_overlay()].into()
        } else {
            iced::widget::stack![top].into()
        };
        self.with_window_frame(top, covered)
    }

    /// The docks with the drawing and its command line between them.
    fn workspace_row<'a>(
        &'a self,
        main_idx: usize,
        tab: &'a DocumentTab,
        viewport_stack: iced::widget::Stack<'a, Message>,
    ) -> Element<'a, Message> {
        // Docked pallets: each edge's icon strip and shown group (see
        // `app::dock`).
        let left_edge = self.build_edge_stack(crate::app::config::DockSide::Left, tab);
        let right_edge = self.build_edge_stack(crate::app::config::DockSide::Right, tab);

        // The workspace row is: left edge stack, viewport, right edge stack.
        let mut parts: Vec<Element<'_, Message>> = Vec::new();
        if let Some(e) = left_edge {
            parts.push(e);
        }
        let viewport: Element<'_, Message> =
            crate::ui::wrap_bar::PosReport::new(VIEWPORT_CAPTURE_BOUNDS_ID, viewport_stack).into();
        #[cfg(not(target_arch = "wasm32"))]
        let viewport: Element<'_, Message> = if main_idx != self.active_tab {
            let main_tab_id = self.tabs[main_idx].id;
            viewport.map(move |msg| Message::DocWindow(main_tab_id, Box::new(msg)))
        } else {
            viewport
        };
        // The drawing tabs sit over the drawing, between the docks, unless
        // they are set to run across the window above the palettes.
        let center: Element<'_, Message> = if self.doc_tabs_in_center() {
            column![
                doc_tab_bar(
                    &self.tabs,
                    main_idx,
                    self.doc_tabs_ui.hovered_doc_tab,
                    self.doc_tabs_ui.doc_tab_menu,
                    self.doc_tabs_ui.file_tabs_above_docks,
                    #[cfg(not(target_arch = "wasm32"))]
                    &self.windows.detached_tabs,
                    #[cfg(not(target_arch = "wasm32"))]
                    self.windows.tab_bar_drop_hover,
                ),
                viewport
            ]
            .width(Fill)
            .height(Fill)
            .into()
        } else {
            viewport
        };
        // Under a pallet docked along the bottom the command bar has a band
        // of its own below the drawing (`command_line_band`); one prompt
        // line floats over the drawing's bottom. When a detached tab owns the
        // command line, the main window renders neither the overlay nor its band.
        let show_cmd_line = !self.thumbnail_capture_clean && self.main_window_hosts_command_line();
        let band = if show_cmd_line && tab.dock_inset.is_some_and(|d| d.2 > 0.0) {
            self.command_line_band()
        } else {
            0.0
        };
        let center: Element<'_, Message> = if show_cmd_line {
            self.overlay_command_line(center, self.win_size.1, band)
        } else {
            center
        };
        // The docked toolbars have bands of their own round the drawing
        // area, inside the docked pallets.
        parts.push(self.with_toolbar_bands(center));
        if let Some(e) = right_edge {
            parts.push(e);
        }
        let center_stack: Element<'_, Message> = row(parts).width(Fill).height(Fill).into();
        // A pallet docked along the bottom (the Traverse Editor) takes its
        // height from the drawing: the drawing ends above it.
        let bottom = tab.dock_inset.map_or(0.0, |d| d.2) - band;
        let center_stack: Element<'_, Message> = if bottom > 0.0 {
            iced::widget::column![center_stack, iced::widget::Space::new().width(Fill).height(bottom)].width(Fill).height(Fill).into()
        } else {
            center_stack
        };
        // Floating pallets draw over the command line, so the bottom rows of
        // a tall one (Layer Manager with many layers) are not hidden by it.
        let center_stack = self.dock_overlay(center_stack, tab);

        self.wrap_command_line_drag(center_stack)
    }

    /// The window's rows from the title bar to the status bar.
    fn main_column<'a>(
        &'a self,
        main_idx: usize,
        tab: &'a DocumentTab,
        center_stack: Element<'a, Message>,
        mark: &dyn Fn(&'static str),
    ) -> iced::widget::Container<'a, Message> {
        let is_paper = tab.scene.session.current_layout != "Model";
        // Clean-screen mode drops the ribbon for a full-canvas view; the
        // menu bar and status bar stay so commands remain reachable and
        // the mode can be toggled back off.
        let mut col = column![];
        mark("ribbon");
        // The pull-down menus go in the title bar when the user put them
        // there and they fit; otherwise they keep a row of their own.
        let menus_in_title = self.prefs.show_menu_bar
            && self.prefs.menu_bar_position == crate::app::settings::MenuBarPosition::TitleBar
            && self.ribbon.menus_fit_title_bar(
                self.prefs.ribbon_closed || self.clean_screen_saved.clean_screen,
                self.tabs[self.active_tab].is_start,
            );
        if self.draws_title_bar() {
            col = col.push(self.main_title_bar(menus_in_title));
        }
        let tabs_above_ribbon =
            self.panels_shown.show_file_tabs && self.doc_tabs_ui.file_tabs_above_ribbon;
        if tabs_above_ribbon {
            col = col.push(doc_tab_bar(
                &self.tabs,
                main_idx,
                self.doc_tabs_ui.hovered_doc_tab,
                self.doc_tabs_ui.doc_tab_menu,
                true,
                #[cfg(not(target_arch = "wasm32"))]
                &self.windows.detached_tabs,
                #[cfg(not(target_arch = "wasm32"))]
                self.windows.tab_bar_drop_hover,
            ));
        }
        if self.clean_screen_saved.clean_screen {
            // Clean screen keeps the menu row, led by the compact logo;
            // under the app's title bar, which holds both, it is alone.
            if menus_in_title {
                // They went in the title bar.
            } else if self.prefs.show_menu_bar && self.draws_title_bar() {
                col = col.push(crate::ui::menu_bar::view(self.menu_context()));
            } else if self.prefs.show_menu_bar {
                col = col.push(
                    row![
                        container(self.ribbon.logo_button(false)).padding([0, 6]),
                        self.ribbon
                            .with_search_box(crate::ui::menu_bar::view(self.menu_context())),
                    ]
                    .align_y(iced::Center),
                );
            }
        } else {
            col = col.push(
                self.ribbon.view(
                    (self.prefs.show_menu_bar && !menus_in_title)
                        .then(|| crate::ui::menu_bar::view(self.menu_context())),
                    self.prefs.ribbon_closed,
                    is_paper,
                    self.tabs[self.active_tab].is_start,
                    self.tabs[self.active_tab].history.undo_stack.len(),
                    self.tabs[self.active_tab].history.redo_stack.len(),
                    self.panels_shown.show_block_palette,
                    self.block_visibility_context(),
                ),
            );
        }
        // The ribbon's own 1 px bottom line runs across the docks too.
        if self.panels_shown.show_file_tabs
            && self.doc_tabs_ui.file_tabs_above_docks
            && !tabs_above_ribbon
        {
            col = col.push(doc_tab_bar(
                &self.tabs,
                main_idx,
                self.doc_tabs_ui.hovered_doc_tab,
                self.doc_tabs_ui.doc_tab_menu,
                self.doc_tabs_ui.file_tabs_above_docks,
                #[cfg(not(target_arch = "wasm32"))]
                &self.windows.detached_tabs,
                #[cfg(not(target_arch = "wasm32"))]
                self.windows.tab_bar_drop_hover,
            ));
        }
        let col = col.push(center_stack);
        mark("statusbar");
        // STATUSBAR 0 hides the status bar.
        let col = if self.prefs.status_bar_hidden {
            col
        } else {
            col.push(self.status_bar_row(tab))
        };
        container(col.width(Fill).height(Fill))
            .style(|theme: &Theme| container::Style {
                background: Some(Background::Color(theme.palette().background.base.color)),
                ..Default::default()
            })
            .width(Fill)
            .height(Fill)
    }

    /// The app's own title bar heads the window, also on a clean
    /// screen: it is the only way left to move or close it.
    fn main_title_bar(&self, menus_in_title: bool) -> Element<'_, Message> {
        let tab = &self.tabs[self.active_tab];
        crate::ui::title_bar::view(
            self.ribbon.title_bar_start(
                self.prefs.ribbon_closed || self.clean_screen_saved.clean_screen,
                tab.is_start,
                tab.history.undo_stack.len(),
                tab.history.redo_stack.len(),
                menus_in_title
                    .then(|| crate::ui::menu_bar::view_inline(self.menu_context())),
            ),
            &tab.tab_display_name(),
            tab.dirty,
            self.ribbon.title_bar_search(),
            self.ribbon.interface_settings_button(),
            self.ribbon.title_bar_room(),
            self.windows.main_maximized,
            self.windows.title_bar_pressed,
        )
    }

    /// The status bar of the active drawing.
    fn status_bar_row<'a>(&'a self, tab: &'a DocumentTab) -> Element<'a, Message> {
        let is_model = tab.scene.session.current_layout == "Model";
        let scale_pill_enabled = is_model
            || tab.scene.session.active_viewport.is_some()
            || tab.scene.session.has_selected_viewport();
        // The cursor is tracked in local render space; re-add the
        // model-space world offset so the readout shows true
        // drawing coordinates (paper space carries no offset), then
        // report it in the active UCS — the readout follows the
        // user's coordinate system, not raw WCS (no-op without UCS).
        let to_readout = |p: glam::DVec3| {
            // The readout follows the active pane's UCS — model space
            // or inside a floating viewport (no-op without a UCS).
            if tab.editing_model_space() {
                tab.ucs_xform().to_ucs(p)
            } else {
                p
            }
        };
        let cursor_coord = to_readout(tab.last_cursor_world);
        // The last picked point (same UCS as the cursor) drives the
        // static ($COORDS 0) and polar ($COORDS 2) readouts.
        let last_coord = self.point_input.last_point.map(to_readout);
        let coords_mode = tab.scene.session.document.header.coords_mode;
        let picking = tab.active_cmd.is_some();
        // Cached Arcs are moved (refcount bump only), never deep-cloned:
        // `StatusBar::view` / `StatusMenuData` take ownership of the
        // `Arc`s and borrow them internally. `current_layout` is the
        // one true borrow — it anchors to `tab`, which outlives the
        // call — because a call-site slice over an `Arc` temporary
        // cannot outlive this block (E0515).
        let layout_names = tab.scene.cached_layout_names();
        let scale_list = tab.scene.cached_scale_picker_list();
        let selection_types = tab.scene.entity_type_names_in_layout();
        let current_scale_name = tab.scene.displayed_annotation_scale_name();
        // The coordinate readout formats through the same helper
        // the properties panel uses, so it has to see the drawing's
        // linear-unit settings. Properties happens to set this on
        // every refresh; the status bar redraws on its own schedule
        // and cannot rely on that having happened.
        crate::entities::common::set_unit_context(
            crate::entities::common::UnitContext::from_header(
                &tab.scene.session.document.header,
            ),
        );
        // The style the visual style pill shows: the one the view
        // is drawn with, an entered layout viewport's own or the tab's.
        let status_render_mode = if tab.scene.session.current_layout != "Model" {
            tab.scene
                .session
                .active_viewport_render_mode()
                .unwrap_or(tab.render_mode)
        } else {
            tab.render_mode
        };
        let status_menu_data = crate::ui::statusbar::StatusMenuData {
            layout_names: Arc::clone(&layout_names),
            polar_custom_input: &self.status_ui.polar_custom_input,
            viewport_scale_input: &self.status_ui.viewport_scale_input,
            scale_is_model: is_model,
            current_scale_name,
            scale_list,
            has_selection: !tab.scene.session.selection_set.selected.is_empty(),
            selection_types,
            selection_filter: &tab.scene.session.selection_set.selection_filter,
            sub_object_picks: self.prefs.sub_modes(),
            tooltip_hidden: self.status_ui.status_menu_tooltip_hidden,
            workspaces: &self.ribbon.workspaces,
            current_workspace: &self.ribbon.current_workspace,
            menu_max_height: self.win_size.1
                - 5.0 * crate::ui::statusbar::ROW_HEIGHT,
        };
        let state = crate::ui::statusbar::StatusBarState {
            layout: self.status_bar_layout_state(tab, layout_names, scale_pill_enabled),
            modes: self.status_bar_modes(tab, status_render_mode),
            readout: crate::ui::statusbar::StatusBarReadout {
                cursor_world: cursor_coord,
                coords_mode,
                last_point: last_coord,
                picking,
                modemacro: if self.status_ui.modemacro.is_empty() {
                    String::new()
                } else {
                    self.diesel(&self.status_ui.modemacro)
                },
            },
            menu_data: status_menu_data,
            parametric_dof: tab
                .scene
                .parametric_constraint_set(tab.current_parametric_scope())
                .and_then(|s| s.dof),
            parametric_conflicts: tab
                .scene
                .parametric_constraint_set(tab.current_parametric_scope())
                .map(|s| s.conflicts.len())
                .unwrap_or(0),
            gpu_status: &self.gpu.gpu_status,
            spacemouse: (self.space_mouse.spacemouse.visible()
                || self.prefs.spacemouse.mode
                    != crate::input::spacemouse::NavigationMode::default())
            .then(|| {
                crate::ui::statusbar::spacemouse::view(
                    self.prefs.spacemouse,
                    self.space_mouse.spacemouse.status(),
                    self.space_mouse.spacemouse_paused,
                    self.spacemouse_label(),
                    self.spacemouse_mode(),
                    self.spacemouse_sheet(),
                    self.plan_locked(self.active_tab),
                )
            }),
        };
        self.status_bar
            .view(&self.snapper, &self.status_ui.statusbar_config, state)
    }

    /// What the status bar's layout tabs and pills show of the drawing.
    fn status_bar_layout_state<'a>(
        &'a self,
        tab: &'a DocumentTab,
        layout_names: Arc<Vec<String>>,
        scale_pill_enabled: bool,
    ) -> crate::ui::statusbar::StatusBarLayoutState<'a> {
        let block_tabs: Vec<String> = tab
            .block_edits
            .iter()
            .map(|session| session.block_name.clone())
            .collect();
        let active_block = tab
            .active_block_edit_session()
            .map(|session| session.block_name.clone());
        let selected_layouts = tab.layout_selection.names(&layout_names).into();
        crate::ui::statusbar::StatusBarLayoutState {
            layouts: layout_names,
            block_tabs,
            current_layout: &tab.scene.session.current_layout,
            active_block,
            is_start: tab.is_start,
            rename_state: self.layout_ui.layout_rename_state.as_ref(),
            viewport_scale: tab.scene.first_viewport_scale(),
            viewport_count: tab.scene.viewport_count(),
            in_mspace: tab.scene.session.active_viewport.is_some(),
            show_layout_tabs: self.panels_shown.show_layout_tabs,
            layout_tabs_one_row: self.panels_shown.layout_tabs_one_row,
            last_layout: tab.last_layout.as_deref(),
            selected_layouts,
            annotation_scale: tab.scene.display_settings.annotation_scale,
            scale_pill_enabled,
            annotation_all_visible: tab.scene.annotation_all_visible(),
            annotation_auto_add: self.anno_scale.annotation_auto_scale > 0,
            viewport_scale_synced: tab.scene.viewport_annotation_scale_synced(),
            viewport_locked: tab.scene.viewports_display_locked(),
            lineweight_display: tab.scene.session.document.header.lineweight_display,
            constraint_status: tab
                .active_block_edit_session()
                .map(|_| tab.scene.block_edit.block_constraint_status_mode),
            geo_system: tab
                .scene
                .geo_data()
                .map(crate::entities::object_data::geo_system_label),
            plugin_busy: self.plugin_busy(),
            jobs_busy: crate::app::background_jobs::global()
                .view_at(iced::time::Instant::now())
                .map(|jobs| crate::ui::statusbar::JobsBusy {
                    labels: jobs.labels,
                    percent: jobs.percent,
                }),
            plugin_status: tab.plugin_status.values().map(String::as_str).collect(),
        }
    }

    /// Which drafting modes the status bar's buttons show as on.
    fn status_bar_modes(
        &self,
        tab: &DocumentTab,
        status_render_mode: document::entities::ViewportRenderMode,
    ) -> crate::ui::statusbar::StatusBarModes {
        crate::ui::statusbar::StatusBarModes {
            grid: self.panels_shown.show_grid,
            grid_snap: self.snapper.grid_snap(),
            ortho_mode: self.effective_ortho_mode(),
            polar_mode: self.prefs.polar,
            polar_increment_deg: self.prefs.polar_increment_deg,
            dyn_input: self.prefs.dyn_input,
            otrack: self.snapper.otrack_enabled,
            dynamic_ucs: self.prefs.dynamic_ucs,
            isometric_drafting: self.prefs.isometric_drafting,
            iso_plane: self.prefs.iso_plane,
            clean_screen: self.clean_screen_saved.clean_screen,
            linear_format: tab.scene.session.document.header.linear_unit_format,
            isolation_active: tab.scene.has_hidden_objects(),
            transparency_display: tab.scene.display_settings.transparency_display,
            quick_properties: self.prefs.quick_properties,
            rollover_tips: self.prefs.rollover_tips,
            selection_filter_active: tab.scene.session.selection_filter_active(),
            selection_cycling: self.selection_ui.selection_cycling > 0,
            toolbars_locked: self.prefs.lockui > 0,
            lasso: self.prefs.pick_auto & 4 != 0,
            render_mode: status_render_mode,
            render_style_name: named_visual_style(&tab.scene, status_render_mode),
            view_direction: (tab.scene.session.current_layout == "Model"
                || tab.scene.session.active_viewport.is_some())
            .then(|| {
                crate::ui::popup::view_direction_popup::label_for(
                    tab.scene.active_gaze_dir(),
                )
            }),
        }
    }

    /// The ribbon's popups and the progress notices over the main window.
    fn with_ribbon_layers<'a>(
        &'a self,
        main_ui: iced::widget::Container<'a, Message>,
        is_paper: bool,
    ) -> iced::widget::Stack<'a, Message> {
        let dropdown_layer = self.dropdown_layer();

        #[cfg(not(target_arch = "wasm32"))]
        let publishing = self.publish_progress();
        #[cfg(target_arch = "wasm32")]
        let publishing = None;
        let open_progress_layer: Element<'_, Message> = if let Some(p) = publishing {
            crate::ui::window::open_progress::publish_view(p)
        } else if let Some(p) = self
            .file_jobs.opening
            .as_ref()
            .filter(|progress| progress.recovery_error.is_none())
        {
            crate::ui::window::open_progress::view(p, iced::time::Instant::now())
        } else {
            iced::widget::Space::new().width(0).height(0).into()
        };

        // A save the user asked for shows while it writes (#5320).
        #[cfg(not(target_arch = "wasm32"))]
        let saving_layer: Element<'_, Message> = match self.manual_saves_running() {
            names if names.is_empty() => iced::widget::Space::new().width(0).height(0).into(),
            names => crate::ui::window::open_progress::saving_view(&names, iced::time::Instant::now()),
        };
        #[cfg(target_arch = "wasm32")]
        let saving_layer: Element<'_, Message> = iced::widget::Space::new().width(0).height(0).into();

        // A minimized ribbon's popup lies over the drawing, under dropdowns.
        let ribbon_popup_layer: Element<'_, Message> = if self.clean_screen_saved.clean_screen || self.prefs.ribbon_closed {
            None
        } else {
            self.ribbon.minimized_popup(
                is_paper,
                self.tabs[self.active_tab].is_start,
                self.panels_shown.show_block_palette,
                self.block_visibility_context(),
                self.win_size,
            )
        }
        .unwrap_or_else(|| iced::widget::Space::new().width(0).height(0).into());

        // Floating ribbon panels lie over the drawing and the palettes, under
        // the ribbon's popups and menus. With the ribbon closed they stay:
        // they are the classic toolbars then.
        let floating_layer: Element<'_, Message> =
            if self.clean_screen_saved.clean_screen || self.tabs[self.active_tab].is_start {
                None
            } else {
                self.ribbon.floating_layer(self.panels_shown.show_block_palette)
            }
            .unwrap_or_else(|| iced::widget::Space::new().width(0).height(0).into());

        // Pinned slide-outs hang under their panels, over the drawing.
        let pinned_layer: Element<'_, Message> = if self.clean_screen_saved.clean_screen || self.prefs.ribbon_closed {
            None
        } else {
            self.ribbon
                .pinned_slide_outs(self.tabs[self.active_tab].is_start, self.win_size)
        }
        .unwrap_or_else(|| iced::widget::Space::new().width(0).height(0).into());

        let search_layer: Element<'_, Message> = self
            .ribbon
            .search_layer()
            .unwrap_or_else(|| iced::widget::Space::new().width(0).height(0).into());

        let ribbon_menu_layer: Element<'_, Message> = self
            .ribbon
            .menu_overlay(self.win_size, self.prefs.show_menu_bar, self.prefs.ribbon_closed)
            .unwrap_or_else(|| iced::widget::Space::new().width(0).height(0).into());

        // Key tips: the hint bar under the dropdowns, the codes above all.
        let (keytip_bar, keytip_layer): (Element<'_, Message>, Element<'_, Message>) =
            self.ribbon.keytip_layers().unwrap_or_else(|| {
                (
                    iced::widget::Space::new().width(0).height(0).into(),
                    iced::widget::Space::new().width(0).height(0).into(),
                )
            });

        let doc_tab_layouts_layer = self.doc_tab_layouts_layer();
        let doc_tab_menu_layer = self.doc_tab_menu_layer();
        let toolbar_float_layer = self.toolbar_float_layer();
        stack![
            main_ui,
            floating_layer,
            toolbar_float_layer,
            pinned_layer,
            ribbon_popup_layer,
            keytip_bar,
            doc_tab_layouts_layer,
            doc_tab_menu_layer,
            dropdown_layer,
            search_layer,
            ribbon_menu_layer,
            saving_layer,
            open_progress_layer,
            keytip_layer,
        ]
    }

    /// The open dropdown, gallery or popover of the ribbon.
    fn dropdown_layer(&self) -> Element<'_, Message> {
        // History labels are built only when their dropdown is actually open;
        // otherwise an empty slice short-circuits the overlay gate
        // (`dropdown_overlay` returns `None` for empty labels anyway).
        let open_dropdown = self.ribbon.open_dropdown.as_deref();
        let open_history = open_dropdown.map(crate::ui::ribbon::history_base);
        let undo_labels: Vec<String> = if open_history == Some(crate::ui::ribbon::UNDO_HISTORY_ID)
        {
            let i = self.active_tab;
            history_dropdown_labels(&self.tabs[i].history.undo_stack, self.open_command_run(i))
        } else {
            Vec::new()
        };
        let redo_labels: Vec<String> = if open_history == Some(crate::ui::ribbon::REDO_HISTORY_ID)
        {
            let i = self.active_tab;
            history_dropdown_labels(&self.tabs[i].history.redo_stack, self.open_command_run(i))
        } else {
            Vec::new()
        };
        if self.block_gallery_open() {
            self.ribbon.place_dropdown(
                open_dropdown.unwrap_or(crate::modules::insert::insert_block::GALLERY_ID),
                crate::ui::window::block_palette::gallery(&self.block_dialogs.block_palette),
                crate::ui::window::block_palette::GALLERY_W,
                self.win_size.0,
            )
        } else if self.interface_settings_open() {
            self.ribbon.place_popover(
                crate::ui::interface_settings::INTERFACE_SETTINGS_ID,
                crate::ui::interface_settings::view(
                    &self.interface_settings,
                    &self.interface_snapshot(),
                ),
                self.win_size.0,
            )
        } else {
            self.ribbon
                .dropdown_overlay(crate::ui::ribbon::DropdownData {
                    undo_labels: &undo_labels,
                    redo_labels: &redo_labels,
                    win: self.win_size,
                    is_start: self.tabs[self.active_tab].is_start,
                    recent_colors: &self.tabs[self.active_tab].recent_colors,
                    recent_files: if self.prefs.app_menu_recent {
                        &self.recent.recent_files
                    } else {
                        &[]
                    },
                    recent_pinned: self.recent.recent_pinned,
                    drawings: &self.open_drawing_names(),
                })
                .or_else(|| {
                    // The Start tab has no drawing for the toolbar.
                    if self.tabs[self.active_tab].is_start {
                        return None;
                    }
                    self.ribbon.qat_customize_overlay(
                        self.win_size,
                        self.prefs.show_menu_bar,
                        self.prefs.ribbon_closed,
                    )
                })
                .unwrap_or_else(|| iced::widget::Space::new().width(0).height(0).into())
        }
    }

    /// If the Plot Style editor was launched from PLOT, keep the Plot dialog
    /// rendered underneath as its blocked parent.
    fn with_plot_parent<'a>(
        &'a self,
        composed: iced::widget::Stack<'a, Message>,
    ) -> Element<'a, Message> {
        if self.active_modal
            == Some(crate::app::ModalKind::Plotstyle)
        {
            if let Some((plot_offset, plot_resize)) = self.plot_style_panel.plotstyle_parent_plot_geometry.as_ref() {
                let plot_content = self.plot_modal_content(*plot_resize);

                crate::ui::modal::modal(
                    composed,
                    crate::tr!("modal", "plot"),
                    plot_content,
                    Message::CloseModal,
                    *plot_offset,
                    crate::ui::modal::ModalOptions::STANDARD,
                )
            } else {
                iced::widget::stack![composed].into()
            }
        } else {
            // A stack here and below, as `modal` makes one: a dialog that
            // opens or closes then keeps the state of all that lies under it.
            iced::widget::stack![composed].into()
        }
    }

    /// The active modal dialog over `modal_underlay`, and whether its
    /// backdrop covers the window.
    fn with_modal_dialog<'a>(
        &'a self,
        modal_underlay: Element<'a, Message>,
        shown_dialog: Option<Element<'a, Message>>,
    ) -> (Element<'a, Message>, bool) {
        match shown_dialog {
            Some(content) => {
                let modal_options = if cfg!(target_arch = "wasm32")
                    && matches!(self.active_modal, Some(crate::app::ModalKind::PluginManager))
                {
                    crate::ui::modal::ModalOptions::NOTICE
                } else if self.active_modal == Some(crate::app::ModalKind::Cui) {
                    // Customize is a kit window, as its Manage dialog is.
                    crate::ui::modal::ModalOptions::KIT
                } else {
                    crate::ui::modal::ModalOptions::STANDARD
                };
                // The id scopes Tab to this dialog (see `dialog_focus_step`).
                let content = match self.active_modal {
                    Some(kind) => crate::app::tool_windows::focus_scope(kind, content),
                    None => content,
                };
                let dialog = crate::ui::modal::modal(
                    modal_underlay,
                    self.modal_title(),
                    content,
                    Message::CloseModal,
                    self.modal_frame.modal_offset,
                    modal_options,
                );
                (dialog, true)
            }
            None => (iced::widget::stack![modal_underlay].into(), false),
        }
    }
}
