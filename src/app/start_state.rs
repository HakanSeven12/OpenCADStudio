//! What each part of the app holds when it starts.

use super::*;

impl Lifecycle {
    pub(super) fn at_start() -> Self {
        Self {
            headless: false,
            read_only: false,
            update_notice_version: None,
            update_notice_body: None,
            update_notice_asset: None,
            update_notice_wait: false,
            update_progress: None,
            update_status: None,
            exit_requested: false,
            layout_not_saved_told: false,
            ribbon_hidden_synced: None,
            #[cfg(not(target_arch = "wasm32"))]
            terminating: false,
            #[cfg(not(target_arch = "wasm32"))]
            caught_panics: 0,
            failed_views: Default::default(),
            start: Instant::now(),
            last_saved_config: None,
        }
    }
}

impl ExtractionState {
    pub(super) fn at_start() -> Self {
        Self {
            extraction_outdated: None,
            extraction_checked: false,
        }
    }
}

impl MenuEditing {
    pub(super) fn at_start() -> Self {
        Self {
            context_menu_custom: Default::default(),
            object_menus: Vec::new(),
            menu_bar_open: None,
        }
    }
}

impl InteractionIndexState {
    pub(super) fn at_start() -> Self {
        Self {
            active_interaction_index: None,
            waiting_hover_since: None,
            layer_pick: None,
            queued_interaction_indices: std::collections::VecDeque::new(),
        }
    }
}

impl GpuState {
    pub(super) fn at_start() -> Self {
        Self {
            gpu_status: crate::scene::pipeline::GpuStatus::Unknown,
            gpu_status_generation: 0,
            #[cfg(not(target_arch = "wasm32"))]
            graphics_prefs: crate::gpu_backend::load_prefs(),
        }
    }
}

impl ColorPickerState {
    pub(super) fn at_start() -> Self {
        Self {
            color_picker: None,
            color_books: Default::default(),
            color_books_read: false,
            color_picker_window: None,
        }
    }
}

impl StyleDialogs {
    pub(super) fn at_start() -> Self {
        Self {
            mlstyle_selected: "Standard".to_string(),
            mlstyle_tab: 0,
            mlstyle_compare: String::new(),
            // MLeaderStyle dialog
            mleaderstyle_selected: "Standard".to_string(),
            mls: Default::default(),
            // DimStyle dialog
            dimstyle_selected: "Standard".to_string(),
            dsd: Default::default(),
        }
    }
}

impl SheetSets {
    pub(super) fn at_start() -> Self {
        Self {
            sheet_set: Default::default(),
            sheet_set_pending_layout: None,
            sheet_set_import_parent: None,
            #[cfg(not(target_arch = "wasm32"))]
            sheet_publish: None,
        }
    }
}

impl Palettes {
    pub(super) fn at_start() -> Self {
        Self {
            points_menu: Default::default(),
            traverse: Default::default(),
            parcel_layout: Default::default(),
            traverse_docs: Default::default(),
            traverse_owner: None,
            traverse_settings: None,
            traverse_notice: None,
            traverse_adjust: None,
            traverse_adjust_last: None,
            traverse_float_at: None,
            traverse_labels_wpp: 0.0,
            traverse_labels_target: None,
            traverse_adjust_settings: None,
            graphic_attributes: Default::default(),
            authoring_palette_tab: Default::default(),
            pc_manager: Default::default(),
            count_palette: Default::default(),
            geometry_cleanup: Default::default(),
            quick_profile: Default::default(),
            cloud_align: Default::default(),
            cloud_adjust: Default::default(),
            cloud_compare: Default::default(),
            cloud_weed: Default::default(),
            surface_explorer: Default::default(),
            surface_facts: Default::default(),
            named_selections: Default::default(),
            keynotes: Default::default(),
            bricscad_visibility: Default::default(),
            files_palette: Default::default(),
            quick_calc: Default::default(),
            assistant: Default::default(),
            cal_context: calc::CalcContext::default(),
        }
    }
}

impl DynInputUi {
    pub(super) fn at_start() -> Self {
        Self {
            dyn_user_reshaped: false,
            dyn_coord_absolute: false,
            dyn_coord_wcs: false,
            dyn_at_typed: false,
            dyn_at_first: false,
        }
    }
}

impl PointInput {
    pub(super) fn at_start() -> Self {
        Self {
            pre_cmd_tangent: None,
            last_pick: None,
            last_pick_groups: 0,
            last_entered_point: None,
            last_point_drawing: (0, 0),
            typed_window_corner: None,
            last_point: None,
            vp_snap_frame: None,
            accepted_snaps: Vec::new(),
            cont_anchor: None,
            drag_move: None,
            drag_right: false,
            drop: None,
            last_vp_click_time: None,
            last_vp_click_pos: None,
            layout_click: None,
        }
    }
}

impl KeyState {
    pub(super) fn at_start() -> Self {
        Self {
            alt_down: false,
            shift_down: false,
            ctrl_down: false,
            held_override: None,
            axis_lock_dir: None,
            angle_override: None,
        }
    }
}

impl SaveWarnings {
    pub(super) fn at_start() -> Self {
        Self {
            aec_drop_acknowledged: false,
            aec_drop_count: 0,
            conversion_losses: Vec::new(),
            conversion_loss_allowed: false,
        }
    }
}

impl DialogStates {
    pub(super) fn at_start() -> Self {
        Self {
            drawing_units: None,
            rename_dialog: None,
            design_center: None,
            drawing_properties: None,
            geographic_location: None,
            parts_list: None,
            plan_sheets: None,
            review_note: None,
            view_templates: None,
            review_note_card_folded: None,
            purge_dialog: None,
            purge_only: None,
            select_similar_settings: None,
            visual_styles_crease: None,
            pc_section: None,
            view_background: None,
            image_adjust: None,
            refedit_dialog: None,
            dim_inspect_dialog: None,
            surface_dialogs: Default::default(),
            parcel_dialogs: Default::default(),
            feature_line_dialogs: Default::default(),
            grading_dialogs: Default::default(),
            underlay_layers: None,
            import_dialogs: Default::default(),
            wblock: None,
            geometric_tolerance: None,
            tool_form: None,
            total_length: Default::default(),
            picked_areas: Default::default(),
            measure_list: Default::default(),
            block_search: Default::default(),
            standards: Default::default(),
            layout_export: Default::default(),
            #[cfg(not(target_arch = "wasm32"))]
            dwg_convert: Default::default(),
            txt2mtxt_dialog: None,
            matchprop_dialog: None,
            qselect: None,
            filter_dialog: None,
            qselect_settings: None,
            qselect_live: None,
            qselect_input_pending: false,
            find_replace: FindReplaceState::default(),
            overkill_dialog: None,
            array_classic: None,
            conform_surface_dialog: None,
            composite_surface_dialog: None,
            surface_elevations_dialog: None,
            shrink_wrap_dialog: None,
            surface_offset_dialog: None,
            arch_styles_dialog: None,
            cutfill_map_dialog: None,
            change_elevation_dialog: None,
            change_elevation_job: None,
            corridor_properties_dialog: None,
            corridor_section_dialog: None,
            section_volumes_dialog: None,
            section_volumes_job: None,
            section_sheets_dialog: None,
            section_sheets_job: None,
            pointcloud_classify: Default::default(),
            stockpile_volume: Default::default(),
            conform_string_dialog: None,
            extend_grade_dialog: None,
            extend_grade_worked: None,
            alignment_report_dialog: None,
            conform_drainage_dialog: None,
            mc_export_dialog: None,
            conform_point_dialog: None,
        }
    }
}

impl AttributeDialogs {
    pub(super) fn at_start() -> Self {
        Self {
            attdef_dialog: None,
            insert_attr_dialog: None,
            attman: None,
            attdef_edit: None,
        }
    }
}

impl FieldDialogs {
    pub(super) fn at_start() -> Self {
        Self {
            field_dialog: None,
            field_formula_parent: None,
            field_number_format: Default::default(),
        }
    }
}

impl RenderModeMenu {
    pub(super) fn at_start() -> Self {
        Self {
            render_bar_w: std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0)),
            render_mode_menu_open: false,
            render_mode_preview: None,
        }
    }
}

impl UcsIconUi {
    pub(super) fn at_start() -> Self {
        Self {
            ucs_icon_hover: false,
            ucs_icon_selected: false,
            ucs_grip_drag: None,
        }
    }
}

impl ConstraintUi {
    pub(super) fn at_start() -> Self {
        Self {
            constraint_form_annotational: false,
            dim_constraint_last: "Aligned",
            geom_constraint_last: "Coincident",
            constraint_glyph_tooltip: None,
        }
    }
}

impl AppWindows {
    pub(super) fn at_start() -> Self {
        Self {
            main_maximized: true,
            main_free: None,
            title_bar_pressed: false,
            keyboard_tool: None,
            opening_tool: None,
            keyboard_panel: None,
            #[cfg(not(target_arch = "wasm32"))]
            os_windows: Vec::new(),
            #[cfg(not(target_arch = "wasm32"))]
            detached_tabs: std::collections::HashMap::new(),
            #[cfg(not(target_arch = "wasm32"))]
            main_window_tab_id: None,
            #[cfg(not(target_arch = "wasm32"))]
            tab_bar_drop_hover: None,
            #[cfg(not(target_arch = "wasm32"))]
            wayland_active_drag_tab: None,
            #[cfg(not(target_arch = "wasm32"))]
            focused_window: None,
            #[cfg(not(target_arch = "wasm32"))]
            main_window_at: None,
            #[cfg(not(target_arch = "wasm32"))]
            pointer_feed: None,
            main_window: None,
            #[cfg(not(target_arch = "wasm32"))]
            file_drop_hover_window: None,
            #[cfg(not(target_arch = "wasm32"))]
            wayland_toplevel_drag: false,
        }
    }
}

impl StartFeeds {
    pub(super) fn at_start() -> Self {
        Self {
            patrons: Vec::new(),
            videos: Vec::new(),
            video_thumbs: std::collections::HashMap::new(),
            videos_loading: false,
            discussions: Vec::new(),
            discussions_loading: false,
        }
    }
}

impl DocTabsUi {
    pub(super) fn at_start() -> Self {
        Self {
            hovered_doc_tab: None,
            doc_tab_menu: false,
            doc_tab_layouts: None,
            doc_tab_hover_gen: 0,
            file_tabs_above_docks: false,
            file_tabs_above_ribbon: false,
        }
    }
}

impl FileJobs {
    pub(super) fn at_start() -> Self {
        Self {
            opening: None,
            #[cfg(not(target_arch = "wasm32"))]
            recover: None,
            open_job_serial: 0,
            recovery_report: None,
            recovery_copies: Vec::new(),
            recovery_drawings: Vec::new(),
            #[cfg(not(target_arch = "wasm32"))]
            active_save_jobs: std::collections::HashMap::new(),
            #[cfg(not(target_arch = "wasm32"))]
            autosave_jobs: std::collections::HashSet::new(),
            #[cfg(not(target_arch = "wasm32"))]
            saves_after_autosave: std::collections::HashMap::new(),
            #[cfg(not(target_arch = "wasm32"))]
            close_when_saved: std::collections::HashSet::new(),
            #[cfg(not(target_arch = "wasm32"))]
            quit_when_saved: false,
            import_window_read: 0,
            pending_image_reads: 0,
            #[cfg(not(target_arch = "wasm32"))]
            deferred_meshes: Vec::new(),
            drawing_views: Vec::new(),
        }
    }
}

impl ThemeState {
    pub(super) fn at_start() -> Self {
        Self {
            default_bg_color: None,
            default_paper_bg_color: None,
            // Color scheme (default: Oxocarbon)
            active_theme: Theme::Oxocarbon,
            ui_theme: config::UiThemeConfig::default(),
            theme_color_inputs: config::UiThemePalette::default().hex_values(),
            model_space: config::ModelSpaceThemeConfig::default(),
            model_bg_input: String::new(),
            paper_bg_input: String::new(),
            desk_bg_input: String::new(),
            saved_custom_palette: None,
        }
    }
}

impl ScriptRunner {
    pub(super) fn at_start() -> Self {
        Self {
            script_queue: std::collections::VecDeque::new(),
            script_running: false,
            script_paused: false,
            waits_for_user: false,
            user_runs: Vec::new(),
            escape_keeps_rows: false,
            note_rows: false,
            recording: None,
        }
    }
}

impl MissingFontsUi {
    pub(super) fn at_start() -> Self {
        Self {
            font_source_input: String::new(),
            missing_fonts: None,
            missing_fonts_path: None,
            missing_fonts_downloading: false,
            missing_fonts_silence: false,
            suppressed_missing_fonts: rustc_hash::FxHashSet::default(),
        }
    }
}

impl PlotStylePanel {
    pub(super) fn at_start() -> Self {
        Self {
            plotstyle_parent_plot_geometry: None,
            // Plot style
            active_plot_style: crate::io::plot_style::PlotStyleTable::load_named(
                crate::io::plot_style::DEFAULT_PLOT_STYLE,
            )
            .or_else(|_| {
                crate::io::plot_style::PlotStyleTable::builtin(
                    crate::io::plot_style::DEFAULT_PLOT_STYLE,
                )
            })
            .ok(),
            plotstyle_panel_baseline: None,
            plotstyle_panel_aci: 1,
            plotstyle_keys_active: false,
            plotstyle_list_view: None,
            plotstyle_panel_named: None,
            ps_new_style_buf: String::new(),
            ps_color_buf: String::new(),
            ps_lineweight_buf: "255".to_string(),
            ps_screening_buf: "100".to_string(),
        }
    }
}

impl ClipboardState {
    pub(super) fn at_start() -> Self {
        Self {
            clipboard: Vec::new(),
            oops_cache: Vec::new(),
            clipboard_base: glam::DVec3::ZERO,
            clipboard_ucs: None,
            clipboard_deps: ClipboardDeps::default(),
            clipboard_source_tab: None,
            system_clipboard_hash: None,
            own_copy: Default::default(),
            table_cells: None,
        }
    }
}

impl PluginUi {
    pub(super) fn at_start() -> Self {
        Self {
            suppress_plugin_dispatch: false,
            panel_widget_ui: std::collections::BTreeMap::new(),
            panel_table_ui: std::collections::BTreeMap::new(),
            disabled_plugins: rustc_hash::FxHashSet::default(),
            #[cfg(not(target_arch = "wasm32"))]
            selection_properties: std::collections::BTreeMap::new(),
            #[cfg(not(target_arch = "wasm32"))]
            last_plugin_selection: None,
            #[cfg(not(target_arch = "wasm32"))]
            last_plugin_document: None,
            #[cfg(not(target_arch = "wasm32"))]
            settling: false,
            #[cfg(not(target_arch = "wasm32"))]
            last_plugin_tab_in_front: None,
            #[cfg(not(target_arch = "wasm32"))]
            last_plugin_layers: None,
            #[cfg(not(target_arch = "wasm32"))]
            plugin_panels_on_screen: std::collections::BTreeSet::new(),
            external_plugins: Vec::new(),
            loaded_plugin_ids: rustc_hash::FxHashSet::default(),
            tab_owners: rustc_hash::FxHashMap::default(),
            repo_release_tags: rustc_hash::FxHashMap::default(),
            repo_selected_tag: rustc_hash::FxHashMap::default(),
            selected_plugin_repo: None,
            marketplace_status: String::new(),
        }
    }
}

impl PointerPulses {
    pub(super) fn at_start() -> Self {
        Self {
            hover_move_seq: 0,
            hover_dwell: None,
            hover_pick_due: iced::time::Instant::now(),
            move_owed: None,
            box_preview_pending: None,
            properties_refresh_pending: None,
            box_preview_due: None,
            box_preview_cache: None,
            move_pass_due: None,
            move_withheld: 0,
        }
    }
}

impl ObjectTracking {
    pub(super) fn at_start() -> Self {
        Self {
            otrack_active: None,
            otrack_cross: None,
            otrack_kind: None,
        }
    }
}

impl DraftingSettingsUi {
    pub(super) fn at_start() -> Self {
        Self {
            drafting_settings_state: None,
            drafting_settings_saved: None,
            drafting_settings_close_confirm: false,
            rect_suppressed_ortho: false,
            ortho_mode: false,
            spacing: crate::scene::ViewSpacing::default(),
            dynamic_ucs_restore: None,
        }
    }
}

impl StatusUi {
    pub(super) fn at_start() -> Self {
        Self {
            polar_popup_open: false,
            polar_custom_input: String::new(),
            viewport_scale_input: String::new(),
            statusbar_menu_open: false,
            units_popup_open: false,
            isolate_popup_open: false,
            status_menu_tooltip_hidden: false,
            statusbar_config: crate::ui::statusbar::statusbar_config::StatusBarConfig::default(),
            cycle_point: None,
            cycle_hits: Vec::new(),
            cycle_vertices: Vec::new(),
            cycle_parts: Vec::new(),
            cycle_vertices_at: (0, 0),
            perf_hud: false,
            modemacro: String::new(),
        }
    }
}

impl StartPageUi {
    pub(super) fn at_start() -> Self {
        Self {
            start_section: StartSection::default(),
            start_action_w: std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0)),
            start_templates: None,
            calendar_dismissed: None,
        }
    }
}

impl WebState {
    pub(super) fn at_start() -> Self {
        Self {
            #[cfg(target_arch = "wasm32")]
            web_autosave_in_flight: false,
            #[cfg(target_arch = "wasm32")]
            web_autosave_warned: false,
            #[cfg(target_arch = "wasm32")]
            web_autosave_pending: Vec::new(),
            #[cfg(target_arch = "wasm32")]
            web_autosave_restore_all_remaining: 0,
            #[cfg(target_arch = "wasm32")]
            web_session_focus_pending: false,
            #[cfg(target_arch = "wasm32")]
            web_session: None,
            #[cfg(target_arch = "wasm32")]
            web_autosave_consumed: None,
            #[cfg(target_arch = "wasm32")]
            web_autosave_clear_after: Vec::new(),
        }
    }
}

impl PointUi {
    pub(super) fn at_start() -> Self {
        Self {
            point_cloud_attach: None,
            point_cloud_prompt_read: None,
            held_clouds: Default::default(),
            point_cloud_color_map: None,
            point_tools: Default::default(),
            point_name: Default::default(),
            point_size_buf: String::new(),
            point_style_tab_id: None,
            point_mode_buf: None,
            point_style_keys_active: false,
            point_size_relative: true,
        }
    }
}

impl CommandLineUi {
    pub(super) fn at_start() -> Self {
        Self {
            command_history_resizing: false,
            command_history_drag_last: None,
            command_line_moving: false,
            command_line_width_resizing: false,
            command_text_color_input: String::new(),
            command_mtext_input: false,
            history_content: iced::widget::text_editor::Content::new(),
            recent_contents: Vec::new(),
            lit_history_object: None,
        }
    }
}

impl MtextUi {
    pub(super) fn at_start() -> Self {
        Self {
            mtext_dialog: None,
            mtext_find_prefs: None,
            mtext_click_time: None,
            mtext_click_off: 0,
            mtext_click_count: 0,
            mtext_clipboard: None,
        }
    }
}

impl BlockDialogs {
    pub(super) fn at_start() -> Self {
        Self {
            block_picker_dismissed: false,
            block_definition: None,
            block_definition_open_editor: None,
            block_edit_picker: None,
            block_save_as: None,
            block_visibility: None,
            block_lookup: None,
            block_properties_table: None,
            block_visibility_mode: false,
            block_editor_settings: None,
            block_cycle_order: None,
            block_dependency_cache: std::cell::RefCell::new(None),
            #[cfg(not(target_arch = "wasm32"))]
            block_usage_last_persist: None,
            block_palette: Default::default(),
            visibility_popup: None,
            library_read_ticket: 0,
            external_block_read_ticket: 0,
        }
    }
}

impl PanelsShown {
    pub(super) fn at_start() -> Self {
        Self {
            show_grid: false,
            show_properties: true,
            show_layers: false,
            show_graphic_attributes: false,
            show_command_history: false,
            show_block_palette: false,
            show_tool_palettes: false,
            show_authoring_palettes: false,
            show_parameters_manager: false,
            show_node_graph: false,
            show_external_references: false,
            show_browser: false,
            show_file_tabs: true,
            show_layout_tabs: true,
            layout_tabs_one_row: false,
            show_table_cell_panel: false,
        }
    }
}

impl PendingWork {
    pub(super) fn at_start() -> Self {
        Self {
            pending_setvar: None,
            massprop_report: Default::default(),
            #[cfg(not(target_arch = "wasm32"))]
            pending_plugin_grips_rearm: Default::default(),
            pending_click_snap: None,
            #[cfg(not(target_arch = "wasm32"))]
            pending_native_thumbnail_save: None,
            #[cfg(target_arch = "wasm32")]
            pending_web_thumbnail_save: None,
            pending_startup_modals: std::collections::VecDeque::new(),
            pending_conversion_save: None,
            pending_ifccad_alpha_save: None,
            pending_plugin_approvals: Vec::new(),
            pending_command_editor_text: None,
            pending_opens: std::collections::VecDeque::new(),
            pending_startup_script_lines: Vec::new(),
            pending_close: None,
            quit_list: QuitList::default(),
            pending_tab_closes: std::collections::VecDeque::new(),
            pending_block_close: None,
            #[cfg(not(target_arch = "wasm32"))]
            pending_save_leases: std::collections::HashMap::new(),
            #[cfg(not(target_arch = "wasm32"))]
            pending_save_failure: None,
            #[cfg(not(target_arch = "wasm32"))]
            pending_external_change: None,
            chspace_pending: None,
            alignspace_pending: None,
            isolines_awaiting_regen: false,
            awaiting_vports: false,
        }
    }
}

impl DataLinks {
    pub(super) fn at_start() -> Self {
        Self {
            data_link_cell_target: false,
            data_link_manager: Default::default(),
            data_link_parent_table: false,
            data_extraction: Default::default(),
        }
    }
}

pub(super) fn table_style_manager() -> TableStyleManager {
    TableStyleManager {
        tablestyle_parent_table: false,
        tablestyle_in_use_only: false,
        // TableStyle dialog
        tablestyle_selected: "Standard".to_string(),
        tablestyle_tab: 0,
        tablestyle_compare: String::new(),
    }
}

pub(super) fn mline_style_dialog() -> MlineStyleDialog {
    MlineStyleDialog {
        mln_description: String::new(),
        mln_start_angle: "90".to_string(),
        mln_end_angle: "90".to_string(),
        mln_fill_color: "256".to_string(),
        mln_elements: Vec::new(),
    }
}

impl SaveDialogState {
    pub(super) fn at_start() -> Self {
        Self {
            preview: Default::default(),
            cad_version: "2018".into(),
            #[cfg(target_arch = "wasm32")]
            save_plain_reuse_fs_handle: false,
            #[cfg(not(target_arch = "wasm32"))]
            save_job_serial: 0,
            save_dialog_format: crate::io::DEFAULT_SAVE_FORMAT.to_string(),
            ifccad_storage: ocs_save::NEW_IFCCAD_STORAGE,
            #[cfg(target_arch = "wasm32")]
            pending_storage: Default::default(),
            save_dialog_filename: "drawing.dwg".to_string(),
            save_dialog_for_unsaved: false,
        }
    }
}

impl ToolWindowUi {
    pub(super) fn at_start() -> Self {
        Self {
            tool_palettes: Default::default(),
            tool_windows: Vec::new(),
            tool_focus: None,
            #[cfg(not(target_arch = "wasm32"))]
            tool_window_to_raise: None,
            tool_drag: None,
        }
    }
}

impl AutoConstrainDialog {
    pub(super) fn at_start() -> Self {
        Self {
            auto_constrain_saved: None,
            auto_constrain_selected_row: 0,
            auto_constrain_distance_input: "0.05".to_string(),
            auto_constrain_angle_input: "1".to_string(),
        }
    }
}

impl HatchUi {
    pub(super) fn at_start() -> Self {
        Self {
            hatch_drafts: Default::default(),
            hatch_prefs: Default::default(),
            hatch_dash_start: false,
            hatch_panel_shown: false,
            hatch_boundary_warning: None,
        }
    }
}

pub(super) fn xref_ui() -> XrefUi {
    XrefUi {
        xref_attach: None,
        xref_attach_defaults: None,
        xref_manager: Default::default(),
        ifc_method_review: None,
        xref_col_drag: None,
        xref_col_last: None,
        xref_split_drag: false,
    }
}

impl CleanScreenSaved {
    pub(super) fn at_start() -> Self {
        Self {
            clean_screen_properties: false,
            clean_screen_layers: false,
            clean_screen_parameters_manager: false,
            clean_screen_authoring_palettes: false,
            clean_screen_tool_palettes: false,
            clean_screen: false,
        }
    }
}

impl LayoutUi {
    pub(super) fn at_start() -> Self {
        Self {
            layout_list_open: false,
            layout_rename_state: None,
            layout_settling: false,
            // Layout Manager
            layout_manager_selected: "Model".to_string(),
            layout_manager_rename_buf: String::new(),
            layout_manager_keys: Default::default(),
            pane_move_from: None,
            pane_button_down: false,
        }
    }
}

impl AnnotationScaleUi {
    pub(super) fn at_start() -> Self {
        Self {
            anno_scale_prompt: None,
            anno_scale_asked: false,
            anno_scale_after_first_point: false,
            anno_object_scale_target: None,
            anno_object_scale_extra: Vec::new(),
            anno_object_scale: Default::default(),
            annotation_auto_scale: -4,
        }
    }
}

impl SnapUi {
    pub(super) fn at_start() -> Self {
        Self {
            snap_popup_open: false,
            snap_marker_color_input: String::new(),
            snap_angle_input: "0".to_string(),
            snap_dwell: None,
        }
    }
}

impl PlotUi {
    pub(super) fn at_start() -> Self {
        Self {
            plot_preview: None,
            plot_preview_fit: 0,
            plot_preview_alone: false,
            plot_window: None,
            plot_paper: crate::io::paper_catalog::default_paper().clone(),
            plot_orientation: crate::io::paper_catalog::Orientation::Landscape,
            plot_dialog: crate::ui::window::plot::PlotDialogState::default(),
            plot_prev: None,
            plot_prev_context: None,
            plot_context_setup: None,
            plot_reconcile_printer_media: None,
            plot_setup_template: None,
            setup_layouts: None,
        }
    }
}

impl SelectionUi {
    pub(super) fn at_start() -> Self {
        Self {
            selection_filter_popup_open: false,
            selection_cycling: 0,
            selection_reprompt: false,
            clicked_parts: Vec::new(),
            selection_report: None,
            selection_undo: (0, Vec::new()),
            selection_undoing: false,
            selection_group_pending: false,
            selection_named_set_pending: false,
            selection_group_named: false,
            selection_subobject: None,
            #[cfg(not(target_arch = "wasm32"))]
            selection_revision_by_tab: rustc_hash::FxHashMap::default(),
            select_remove_mode: false,
            cycle_candidates: None,
            lit_cycle: None,
            add_selected_restore: None,
            transparent_select: None,
        }
    }
}

impl TableEditUi {
    pub(super) fn at_start() -> Self {
        Self {
            table_cell_borders: None,
            table_cell_contents: None,
            table_cell_block: None,
            table_cell_format: None,
            table_cell_warning: None,
            table_cell_entry: None,
            table_cell_entry_typed: false,
            table_popup: None,
            table_cell_editor: None,
            table_edit_command_line: false,
            table_insert: Default::default(),
        }
    }
}

impl LayerManagerUi {
    pub(super) fn at_start() -> Self {
        Self {
            layer_filters: Vec::new(),
            layer_translator: None,
            layer_import: None,
            #[cfg(not(target_arch = "wasm32"))]
            layer_import_read_ticket: 0,
            layer_delete_pending: None,
            layer_name_col_w: 130.0,
            layer_col_w: std::collections::HashMap::new(),
            layer_walk_col_w: crate::ui::window::layer_walk::DEFAULT_COL_W,
            layer_state: Default::default(),
            last_layer_translation: None,
            restoring_layer_previous: false,
        }
    }
}

impl PdfDialogs {
    pub(super) fn at_start() -> Self {
        Self {
            pdf_attach: None,
            pdf_password: None,
            pdf_shx_dialog: None,
            pdf_import_settings: None,
            pdf_import_file: None,
        }
    }
}

impl StyleManager {
    pub(super) fn at_start() -> Self {
        Self {
            // TextStyle font browser
            style_rename: None,
            style_rename_buf: String::new(),
            style_rename_kind: None,
            style_stage: None,
            style_parent_stage: None,
            style_import: None,
            list_keys: Default::default(),
        }
    }
}

impl OptionsDialog {
    pub(super) fn at_start() -> Self {
        Self {
            options_parent: None,
            options_child: None,
            options_saved: None,
            options_restore_confirm: false,
            zoom_factor_input: 60.to_string(),
            server_input: String::new(),
            crosshair_color_input: String::new(),
            search: String::new(),
        }
    }
}

impl ModalFrame {
    pub(super) fn at_start() -> Self {
        Self {
            modal_offset: iced::Vector::ZERO,
            modal_drag_last: None,
            modal_dragging: false,
            modal_resize: iced::Vector::ZERO,
            modal_content_size: None,
            modal_resizing: false,
        }
    }
}

impl NavigationInput {
    pub(super) fn at_start() -> Self {
        Self {
            nav_held: Default::default(),
            nav_pending: None,
            nav_claimed: Default::default(),
            nav_drag_by_button: false,
            nav_middle_press: None,
            nav_right_press: None,
            nav_zoom_latched: false,
            nav_replay: false,
            touch: Default::default(),
            touch_offset: None,
            #[cfg(target_os = "android")]
            pinch_anchor: None,
        }
    }
}

impl GripEditing {
    pub(super) fn at_start() -> Self {
        Self {
            grip_hover: None,
            grip_popup: None,
            grip_pending: None,
            grip_add_provisional: None,
            grip_ctrl_cycle: None,
            grip_mode_cycle: None,
            grip_preview_handles: Vec::new(),
            grip_originals: Vec::new(),
            grip_history_originals: Vec::new(),
            grip_dirty_before: None,
            grip_engage_press: None,
            grip_held: false,
            grip_left_start: false,
            grip_point_override: None,
            grip_reference_wires: Vec::new(),
            grip_snap_cache: None,
            grip_text_verts: Vec::new(),
            grip_text_slide: false,
            grip_rigid_translate: false,
            grip_rigid_deferred: false,
            grip_rigid_doc_world: glam::DVec3::ZERO,
            grip_rigid_hatches: std::sync::Arc::new(Vec::new()),
        }
    }
}

impl ScaleListDialog {
    pub(super) fn at_start() -> Self {
        Self {
            scale_popup_open: false,
            scale_manager_selected: String::new(),
            scale_manager_paper_buf: String::new(),
            scale_manager_drawing_buf: String::new(),
            scale_rename: None,
            scale_edit_adding: false,
            scale_edit_error: None,
            scale_manager_multi: Vec::new(),
            scale_delete_asking: false,
            scale_reset_asking: false,
            scale_rename_buf: String::new(),
            scale_stage: None,
        }
    }
}

impl RecentFiles {
    pub(super) fn at_start() -> Self {
        Self {
            // Populated from the consolidated config after construction
            // (`apply_config`); default empty here.
            recent_files: Vec::new(),
            recent_pinned: 0,
            recent_limit: recent::RECENT_DEFAULT,
            recent_limit_input: recent::RECENT_DEFAULT.to_string(),
            recent_view: RecentView::default(),
        }
    }
}

impl AttributeEditor {
    pub(super) fn at_start() -> Self {
        Self {
            attr_editor_handle: None,
            attr_editor_block: String::new(),
            attr_editor_rows: Vec::new(),
            attr_editor_tab: crate::ui::window::attribute_editor::AttrTab::Attribute,
            attr_editor_selected: 0,
            attr_editor_caret: None,
            attr_editor_session: None,
            attr_editor_error: None,
            attr_editor_asking: false,
            attr_editor_editing: None,
            attr_editor_list_keys: Default::default(),
        }
    }
}

impl TextStyleManager {
    pub(super) fn at_start() -> Self {
        Self {
            textstyle_selected: "Standard".to_string(),
            textstyle_counts: Default::default(),
            textstyle_in_use_only: false,
            textstyle_usage_open: false,
            textstyle_sample: String::new(),
            textstyle_compare: String::new(),
            textstyle_draft: Default::default(),
            textstyle_card: None,
            textstyle_context: None,
            textstyle_font_picker: Default::default(),
            textstyle_bigfont_picker: Default::default(),
            textstyle_users: Default::default(),
        }
    }
}

pub(super) fn table_style_dialog() -> TableStyleDialog {
    TableStyleDialog {
        ts_description: String::new(),
        ts_cell: document::objects::DATA_CELL_STYLE.to_string(),
        ts_cell_height: String::new(),
        ts_cell_angle: String::new(),
        ts_cell_hmargin: String::new(),
        ts_cell_vmargin: String::new(),
        ts_border: Default::default(),
        ts_cards: Default::default(),
        ts_format_return: false,
        ts_text_return: false,
        ts_color_open: None,
    }
}

impl HyperlinkDialog {
    pub(super) fn at_start() -> Self {
        Self {
            hyperlink_editor_handles: Vec::new(),
            hyperlink_editor_block: None,
            hyperlink_editor_url: String::new(),
            hyperlink_editor_description: String::new(),
            hyperlink_editor_mixed: false,
            hyperlink_editor_dirty: false,
            hyperlink_options: Default::default(),
        }
    }
}

impl SpaceMouseState {
    pub(super) fn at_start() -> Self {
        Self {
            spacemouse_paused: false,
            spacemouse_focused: false,
            spacemouse_details: false,
            spacemouse_was_moving: false,
            spacemouse_pivot: None,
            spacemouse_selection: navigation::SelectionCache::default(),
            spacemouse: {
                let service = crate::input::spacemouse::Service::default();
                service.set_actions(navigation::actions());
                service
            },
        }
    }
}

impl QuadMenu {
    pub(super) fn at_start() -> Self {
        Self {
            quad_panels: Vec::new(),
            quad_hover_since: None,
            quad_dwell_pick: None,
            quad_mru: crate::ui::popup::quad_menu::QuadMru::new(),
            quad_open_target: None,
        }
    }
}

impl DockInteraction {
    pub(super) fn at_start() -> Self {
        Self {
            dock_peek: None,
            dock_hover_pending: None,
            dock_hover_gen: 0,
            dock_float_menu: None,
            #[cfg(not(target_arch = "wasm32"))]
            dock_window_menu: None,
            #[cfg(not(target_arch = "wasm32"))]
            dock_workspace_origin: None,
            #[cfg(not(target_arch = "wasm32"))]
            dock_tear_undo: None,
            #[cfg(not(target_arch = "wasm32"))]
            wayland_drag_origin: None,
            dock_float_pointer: iced::Point::ORIGIN,
            dock_float_menu_at: iced::Point::ORIGIN,
            dock_drag: None,
            dock_drag_last: None,
            dock_fold_on_release: None,
            dock_drag_window: None,
            dock_title_hover: None,
            dock_edge_menu: None,
            dock_edge_menu_y: None,
            dock_strip_pointer_y: 0.0,
            dock_strip_scroll: (0.0, 0.0),
            dock_grip_hover: None,
            dock_grip_lit: None,
            dock_grip_gen: 0,
            dock_icon_hover: None,
            dock: Default::default(),
        }
    }
}

impl PluginHost {
    pub(super) fn at_start() -> Self {
        Self {
            plugin_request_active: false,
            #[cfg(not(target_arch = "wasm32"))]
            plugin_grip_hover: None,
            #[cfg(not(target_arch = "wasm32"))]
            plugin_grip_deliveries: Default::default(),
            #[cfg(not(target_arch = "wasm32"))]
            plugin_grip_pump_armed: false,
            #[cfg(not(target_arch = "wasm32"))]
            plugin_grip_live_originals: Vec::new(),
            #[cfg(not(target_arch = "wasm32"))]
            plugin_grip_descriptor_drag: None,
            #[cfg(not(target_arch = "wasm32"))]
            plugin_grip_settle_watchdog: crate::app::update::SETTLE_WATCHDOG,
            #[cfg(not(target_arch = "wasm32"))]
            plugin_grip_settle_strikes: Default::default(),
            plugin_dialog_state: None,
            last_list_click: None,
            plugin_panel_ids: std::collections::HashMap::new(),
            plugin_panel_by_num: std::collections::HashMap::new(),
            #[cfg(not(target_arch = "wasm32"))]
            plugin_tools: rustc_hash::FxHashMap::default(),
            plugin_load_errors: rustc_hash::FxHashMap::default(),
            plugin_lockfile_error: None,
            plugin_restart_pending: false,
            plugin_registry: Vec::new(),
            plugin_registry_loading: false,
            plugin_registry_error: None,
            plugin_registry_error_details_open: false,
            plugin_repo_input: String::new(),
            plugin_search_input: String::new(),
            plugin_list_keys: Default::default(),
            plugin_readmes: rustc_hash::FxHashMap::default(),
            plugin_readme_loading: rustc_hash::FxHashSet::default(),
            plugin_releases_loading: rustc_hash::FxHashSet::default(),
            plugin_updates_due: rustc_hash::FxHashSet::default(),
            plugin_installing: rustc_hash::FxHashSet::default(),
            plugin_installed_now: rustc_hash::FxHashMap::default(),
            plugin_frame: None,
            plugin_frame_drawn: false,
            plugin_frame_stalled: false,
            plugin_frame_pass: false,
            plugin_run: None,
            #[cfg(not(target_arch = "wasm32"))]
            sheet_questions: Default::default(),
            plugin_serving: false,
            #[cfg(not(target_arch = "wasm32"))]
            pending_embed_pictures: Vec::new(),
            #[cfg(not(target_arch = "wasm32"))]
            embed_picture_reader: plugin_host::read_plugin_embed_picture,
            #[cfg(not(target_arch = "wasm32"))]
            published_command: None,
            #[cfg(not(target_arch = "wasm32"))]
            dispatched_command: None,
        }
    }
}
