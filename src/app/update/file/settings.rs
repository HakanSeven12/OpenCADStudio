use super::*;
use super::super::util::*;
use crate::ui::messages::PluginMsg;

impl OpenCADStudio {
    pub(in crate::app) fn sync_solid_models_for_save(&mut self, i: usize) {
        use document::EntityType;
        let scene = &mut self.tabs[i].scene;
        let targets: Vec<(document::Handle, bool)> = scene
            .session.document
            .entities()
            .filter_map(|entity| {
                let EntityType::Solid3D(solid) = entity else {
                    return None;
                };
                let h = solid.common.handle;
                (!solid.acis_data.has_data()).then_some((h, solid.wires.is_empty()))
            })
            .collect();
        for (h, needs_wires) in targets {
            let body = scene.models.solid_models.get(&h);
            let sat = body.and_then(crate::scene::convert::acis_export::solid_to_sat);
            let wires = needs_wires.then(|| {
                if let Some(body) = body {
                    return crate::scene::model::solid_model::edge_wires(body);
                }
                let Some(mesh) = scene.models.meshes.get(&h).or_else(|| scene.models.block_meshes.get(&h)) else {
                    return Vec::new();
                };
                mesh.edge_verts
                    .as_chunks::<2>().0.iter()
                    .enumerate()
                    .map(|(index, points)| {
                        let first_low = mesh
                            .edge_verts_low
                            .get(index * 2)
                            .copied()
                            .unwrap_or([0.0; 3]);
                        let second_low = mesh
                            .edge_verts_low
                            .get(index * 2 + 1)
                            .copied()
                            .unwrap_or([0.0; 3]);
                        document::entities::Wire::from_points(vec![
                            document::types::Vector3::new(
                                points[0][0] as f64 + first_low[0] as f64,
                                points[0][1] as f64 + first_low[1] as f64,
                                points[0][2] as f64 + first_low[2] as f64,
                            ),
                            document::types::Vector3::new(
                                points[1][0] as f64 + second_low[0] as f64,
                                points[1][1] as f64 + second_low[1] as f64,
                                points[1][2] as f64 + second_low[2] as f64,
                            ),
                        ])
                    })
                    .collect()
            });
            if let Some(EntityType::Solid3D(solid)) = scene.session.document.get_entity_mut(h) {
                if let Some(sat) = sat {
                    solid.set_sat_document(&sat);
                }
                if let Some(wires) = wires.filter(|wires| !wires.is_empty()) {
                    solid.wires = wires;
                }
            }
        }
    }

    /// Write a header variable on the active drawing and mark it modified.
    pub(in crate::app) fn set_drawing_var(
        &mut self,
        write: impl FnOnce(&mut document::document::HeaderVariables),
    ) {
        let i = self.active_tab;
        if let Some(tab) = self.tabs.get_mut(i) {
            write(&mut tab.scene.session.document.header);
            tab.dirty = true;
        }
    }

    /// Re-tessellate active-drawing solids after an ISOLINES change.
    pub(in crate::app) fn regenerate_meshes(&mut self) {
        let i = self.active_tab;
        if let Some(tab) = self.tabs.get_mut(i) {
            tab.scene.populate_meshes_from_document();
        }
    }

    /// Rebuild text geometry in every open drawing.
    ///
    /// `TEXTFILL` is a process-global, so a change to it invalidates the text
    /// in every tab. Doing only the active one leaves the others rendering the
    /// previous setting until some unrelated edit happens to rebuild them.
    pub(in crate::app) fn invalidate_text_everywhere(&mut self) {
        for tab in &mut self.tabs {
            tab.scene.invalidate_text_geometry_dependencies();
        }
    }

    /// Take into `prefs` the last-used values the commands keep for
    /// themselves (TRIM's mode, MEASUREGEOM's quick default, REVCLOUD's
    /// creation mode, the ATTDEF, TABLE and BLOCK defaults): a command changes
    /// them while it runs, so the application takes them after each command
    /// result and where its own dialogs change them.
    pub(in crate::app) fn absorb_command_settings(&mut self) {
        use crate::modules::insert::block_cmdline as bc;
        let block = *bc::defaults();
        let p = &mut self.prefs;
        p.trim_extend_quick = crate::modules::draw::modify::trim::quick_mode();
        p.measuregeom_quick = crate::modules::draw::inquiry::measuregeom::quick_default();
        p.revcloud_create_mode = crate::entities::revcloud::create_mode();
        p.attdef_on_screen = crate::modules::draw::draw::attdef::session().on_screen;
        p.table_insert = *crate::modules::annotate::table_cmd::session();
        p.block_base_on_screen = block.base_on_screen;
        p.block_objects_on_screen = block.objects_on_screen;
        p.block_object_mode = bc::mode_code(block.mode);
        p.block_allow_exploding = block.allow_exploding;
        p.block_open_in_editor = block.open_in_editor;
        p.wblock_object_mode = bc::mode_code(block.wblock_mode);
    }

    /// Snapshot the persisted UI preferences from live state.
    pub(in crate::app) fn current_settings(&self) -> crate::app::settings::UserSettings {
        crate::app::settings::UserSettings {
            aperture: self.snapper.osnap_radius_px,
            hatch_start_method: self.hatch_ui.hatch_prefs.method,
            hatch_draw_path: self.hatch_ui.hatch_prefs.path,
            hatch_path_width: self.hatch_ui.hatch_prefs.width,
            hatch_path_alignment: self.hatch_ui.hatch_prefs.alignment,
            layer_columns: crate::ui::window::layers::column_layout_names(),
            selection_cycling: self.selection_ui.selection_cycling > 0,
            selection_cycling_mode: Some(self.selection_ui.selection_cycling),
            mtext_editor: crate::app::mtext_editor::prefs::prefs(),
            otrack: self.snapper.otrack_enabled,
            disabled_plugins: {
                let mut v: Vec<String> = self.plugin_ui.disabled_plugins.iter().cloned().collect();
                v.sort();
                v
            },
            command_history_height: self.command_line.history_height,
            command_line_width: self.command_line.width,
            command_line_tools_hidden: self.command_line.tools_hidden,
            osmode: crate::app::settings::osmode_from_snaps(
                self.snapper.enabled.iter(),
                self.snapper.snap_enabled,
            ),
            osmode3d: crate::app::settings::osmode3d_from_snaps(
                |mode| self.snapper.enabled3d.contains(&mode),
                self.snapper.snap3d_enabled,
            ),
            cloud_snap_classes: self.snapper.cloud_classes.clone(),
            pick_drag_rect: self.pick_drag_mode != 0 && self.prefs.pick_auto & 4 == 0,
            pick_drag_mode: Some(self.pick_drag_mode),
            quick_properties_pos: [self.quick_properties_pos.x, self.quick_properties_pos.y],
            command_line_opacity: self.command_line.opacity_percent(),
            command_line_font: self.command_line.font_family().to_owned(),
            command_line_font_size: self.command_line.font_size(),
            block_recent: self.block_dialogs.block_palette.recent.clone(),
            collapsed_property_sections: {
                let mut v: Vec<String> = self.collapsed_property_sections.iter().cloned().collect();
                v.sort();
                v
            },
            block_favorites: self.block_dialogs.block_palette.favorites.clone(),
            block_libraries: self.block_dialogs.block_palette.libraries.clone(),
            xref_attach: self.xref_ui.xref_attach_defaults.clone(),
            block_palette_view: self.block_dialogs.block_palette.view as u8,
            block_palette_tab: self.block_dialogs.block_palette.tab.index(),
            block_library_folder: self
                .block_dialogs.block_palette
                .library_dir
                .as_ref()
                .filter(|dir| dir.is_dir())
                .or(self.block_dialogs.block_palette.library_resume.as_ref())
                .map(|dir| dir.display().to_string())
                .unwrap_or_default(),
            files_palette_folder: self
                .palettes.files_palette
                .folder
                .as_ref()
                .map(|dir| dir.display().to_string())
                .unwrap_or_default(),
            block_insert: self.block_dialogs.block_palette.options.clone(),
            count_color: self.palettes.count_palette.color,
            count_error_color: self.palettes.count_palette.error_color,
            count_service: self.palettes.count_palette.service,
            geometry_cleanup_zoom_pan: !self.palettes.geometry_cleanup.auto_zoom_off,
            count_invalid_area: self.palettes.count_palette.invalid_choice,
            sheet_set: self.sheet_sets.sheet_set.settings,
            quick_calc: self.palettes.quick_calc.settings(),
            tool_palettes: self.tool_ui.tool_palettes.to_persisted(),
            ..(*self.prefs).clone()
        }
    }

    /// Apply restored preferences to live state.
    pub(in crate::app) fn apply_settings(&mut self, s: &crate::app::settings::UserSettings) {
        let language_in_use = self.prefs.language;
        *self.prefs = s.clone();
        // A layout saved mid-drag can hold empty rows.
        for layout in self.prefs.toolbar_layouts.values_mut() {
            layout.tidy();
        }
        self.set_dyn_input(s.dyn_input);
        crate::app::view::set_keypad_decimal_point(s.keypad_decimal_point);
        crate::entities::entry::set_entry_conventions(s.typed_numbers);
        self.prefs.ui_scale_percent = crate::app::settings::clamp_ui_scale(s.ui_scale_percent);
        self.prefs.zoom_factor = crate::app::settings::clamp_zoom_factor(s.zoom_factor);
        // Like the drafting-rotation field below, the Options field edits a
        // buffer rather than the value, so it is reseeded whenever the value
        // is restored from behind it — a start-up, or the Options window's
        // own Close putting a change back.
        self.options_dialog.zoom_factor_input = self.prefs.zoom_factor.to_string();
        self.prefs.cursor_size = s.cursor_size.clamp(1, 100);
        self.prefs.pick_box = s.pick_box.clamp(0, 50);
        self.snapper.osnap_radius_px = if s.aperture.is_finite() {
            s.aperture.clamp(
                crate::snap::MIN_OSNAP_RADIUS_PX,
                crate::snap::MAX_OSNAP_RADIUS_PX,
            )
        } else {
            crate::snap::DEFAULT_OSNAP_RADIUS_PX
        };
        let max_gap = crate::modules::draw::draw::hatch::MAX_GAP_TOLERANCE;
        if !(0.0..=max_gap).contains(&self.prefs.hatch_gap_tolerance) {
            self.prefs.hatch_gap_tolerance = 0.0;
        }
        self.hatch_ui.hatch_prefs = crate::modules::draw::draw::hatch::HatchPrefs {
            method: s.hatch_start_method.min(2),
            path: s.hatch_draw_path,
            width: if s.hatch_path_width.is_finite() && s.hatch_path_width > 0.0 {
                s.hatch_path_width
            } else {
                0.25
            },
            alignment: s.hatch_path_alignment.min(2),
        };
        crate::ui::window::layers::set_column_layout_names(&s.layer_columns);
        // These four drive real features with commands and status-bar pills,
        // but they lived only on the app struct: turning the ViewCube off and
        // restarting brought it straight back.
        self.prefs.navvcube_opacity = s.navvcube_opacity.min(100);
        // The ribbon's toggles keep their own copy of both.
        self.ribbon.set_viewcube(self.prefs.show_viewcube);
        self.ribbon.set_ucs_icon(self.prefs.show_ucs_icon);
        self.selection_ui.selection_cycling = s
            .selection_cycling_mode
            .filter(|mode| (-2..=2).contains(mode))
            .unwrap_or(if s.selection_cycling { 2 } else { 0 });
        self.prefs.select_similar_mode = s.select_similar_mode & 255;
        self.prefs.right_click_hold_ms =
            crate::app::settings::clamp_right_click_hold_ms(s.right_click_hold_ms);
        self.prefs.input_search_delay_ms = s.input_search_delay_ms.clamp(100, 10_000);
        self.prefs.autocomplete = s.autocomplete;
        self.command_line.set_suggest_commands(s.autocomplete);
        self.prefs.command_descriptions = s.command_descriptions;
        self.command_line.set_show_descriptions(s.command_descriptions);
        self.prefs.suggestion_kinds_hidden = s.suggestion_kinds_hidden;
        self.command_line.set_hidden_kinds(s.suggestion_kinds_hidden);
        self.prefs.quad_width = crate::app::settings::clamp_quad_width(s.quad_width);
        self.prefs.quad_hover_delay_ms =
            crate::app::settings::clamp_quad_hover_delay_ms(s.quad_hover_delay_ms);
        self.prefs.grip_object_limit = s.grip_object_limit.clamp(0, 32767);
        self.prefs.image_frame = s.image_frame.clamp(0, 2);
        crate::modules::draw::draw::attdef::session().on_screen = s.attdef_on_screen;
        *crate::modules::annotate::table_cmd::session() = s.table_insert;
        {
            use crate::modules::insert::block_cmdline as bc;
            let mut remembered = bc::defaults();
            remembered.base_on_screen = s.block_base_on_screen;
            remembered.objects_on_screen = s.block_objects_on_screen;
            remembered.mode = bc::mode_from_code(s.block_object_mode);
            remembered.allow_exploding = s.block_allow_exploding;
            remembered.open_in_editor = s.block_open_in_editor;
            remembered.wblock_mode = bc::mode_from_code(s.wblock_object_mode);
        }
        self.apply_command_settings(s);
        self.apply_interface_settings(s);
        self.apply_saved_drafting_settings(s);
        self.quick_properties_pos = iced::Point::new(
            s.quick_properties_pos[0].max(0.0),
            s.quick_properties_pos[1].max(0.0),
        );
        // A language that cannot be set leaves the one in use.
        if crate::i18n::set_language(s.language).is_err() {
            self.prefs.language = language_in_use;
        }
        self.prefs.cliprompt_lines = crate::app::settings::clamp_clipromptlines(s.cliprompt_lines);
        self.command_line
            .set_cliprompt_lines(self.prefs.cliprompt_lines.clamp(0, 50) as u8);
        self.command_line
            .set_opacity_percent(s.command_line_opacity);
        self.command_line
            .set_font(&s.command_line_font, s.command_line_font_size);
        self.prefs.commandline_fade_ms =
            crate::app::settings::clamp_commandline_fade_ms(s.commandline_fade_ms);
        self.command_line
            .set_commandline_fade_ms(self.prefs.commandline_fade_ms.clamp(0, 60000) as u32);
        self.apply_palette_settings(s);
        // Push restored display defaults onto every drawing tab that exists now.
        // Tabs created later pick them up at their construction site.
        for idx in 0..self.tabs.len() {
            self.apply_display_defaults(idx);
        }
        self.rebuild_ribbon_modules();
    }

    /// What the palettes remember: blocks, counts, sheet sets, tools, files.
    fn apply_palette_settings(&mut self, s: &crate::app::settings::UserSettings) {
        // Block usage: clone but cap to sane sizes (MRU 20, freq map 200)
        self.prefs.block_mru = s.block_mru.iter().take(20).cloned().collect();
        self.prefs.block_freq = s
            .block_freq
            .iter()
            .take(200)
            .map(|(k, v)| (k.clone(), *v))
            .collect();
        self.prefs.block_mru_list = s.block_mru_list.min(100);
        self.prefs.block_redefine_mode = s.block_redefine_mode.min(2);
        self.prefs.xfadectl = s.xfadectl.min(90);
        self.sync_display_options();
        self.palettes.count_palette.color = s.count_color;
        self.palettes.count_palette.error_color = s.count_error_color;
        self.palettes.count_palette.service = s.count_service;
        self.palettes.geometry_cleanup.auto_zoom_off = !s.geometry_cleanup_zoom_pan;
        self.palettes.count_palette.invalid_choice = s.count_invalid_area.min(2);
        self.sheet_sets.sheet_set.settings = s.sheet_set;
        self.palettes.quick_calc.apply_settings(&s.quick_calc);
        self.tool_ui.tool_palettes.apply_persisted(s.tool_palettes.clone());
        self.refresh_tool_palettes();
        self.block_dialogs.block_palette.recent = s.block_recent.clone();
        self.collapsed_property_sections = s.collapsed_property_sections.iter().cloned().collect();
        self.block_dialogs.block_palette.favorites = s.block_favorites.clone();
        self.block_dialogs.block_palette.libraries = s.block_libraries.clone();
        self.xref_ui.xref_attach_defaults = s.xref_attach.clone();
        self.block_dialogs.block_palette.view =
            crate::ui::window::block_palette::ViewMode::from_u8(s.block_palette_view);
        self.block_dialogs.block_palette.tab =
            crate::ui::window::block_palette::Tab::from_u8(s.block_palette_tab);
        self.block_dialogs.block_palette.library_resume = Some(std::path::PathBuf::from(&s.block_library_folder))
            .filter(|dir| !s.block_library_folder.is_empty() && dir.is_dir());
        self.palettes.files_palette.folder = Some(std::path::PathBuf::from(&s.files_palette_folder))
            .filter(|dir| !s.files_palette_folder.is_empty() && dir.is_dir());
        self.files_palette_restore();
        self.block_dialogs.block_palette.set_options(s.block_insert.clone());
        self.trim_recent_blocks();
    }

    /// Object snaps, constraints, selection and the defaults of new drawings.
    fn apply_saved_drafting_settings(&mut self, s: &crate::app::settings::UserSettings) {
        let (modes, snap_enabled) = crate::app::settings::snaps_from_osmode(s.osmode);
        self.snapper.enabled = modes.into_iter().collect();
        self.snapper.snap_enabled = snap_enabled;
        let (modes, snap_enabled) = crate::app::settings::snaps_from_osmode3d(s.osmode3d);
        self.snapper.enabled3d = modes.into_iter().collect();
        self.snapper.snap3d_enabled = snap_enabled;
        self.snapper.cloud_classes = s.cloud_snap_classes.clone();
        self.prefs.quick_dimension_snap_priority = s.quick_dimension_snap_priority.min(1);
        self.prefs.dimension_continue_mode = s.dimension_continue_mode.clamp(0, 1);
        self.prefs.delete_objects = s.delete_objects.clamp(0, 3);
        crate::scene::text::sdf_atlas::set_textfill(s.textfill);
        self.prefs.auto_constrain.sanitize();
        self.auto_constrain.auto_constrain_distance_input =
            format!("{}", self.prefs.auto_constrain.distance_tolerance);
        self.auto_constrain.auto_constrain_angle_input =
            format!("{}", self.prefs.auto_constrain.angle_tolerance_deg);
        self.prefs.constraint_bar_display = s.constraint_bar_display.clamp(0, 3);
        self.prefs.constraint_bar_mode = s.constraint_bar_mode.clamp(0, 4095);
        self.prefs.default_save_format =
            crate::io::canonical_save_format(&s.default_save_format).to_string();
        // Profiles from before the flag: any format but the standard one was picked.
        self.prefs.default_save_format_chosen = s.default_save_format_chosen
            || self.prefs.default_save_format != crate::io::DEFAULT_SAVE_FORMAT;
        self.prefs.pick_add_retains = s.pick_add && s.pick_add_retains;
        let pick_drag_mode = s.pick_drag_mode.filter(|&mode| mode <= 2);
        self.pick_drag_mode = pick_drag_mode.unwrap_or(2);
        self.prefs.pick_auto = if pick_drag_mode.is_none() && s.pick_drag_rect {
            // Older profiles used a rectangle for both click-click and drag.
            3
        } else {
            s.pick_auto & 7
        };
        self.prefs.scale_pick_mode = s.scale_pick_mode.min(1);
        crate::modules::draw::defaults::set_scale_pick_mode(s.scale_pick_mode);
        crate::modules::draw::defaults::set_insunits_def_source(s.insunits_def_source);
        crate::modules::draw::defaults::set_insunits_def_target(s.insunits_def_target);
        self.prefs.insunits_def_source = crate::modules::draw::defaults::get_insunits_def_source();
        self.prefs.insunits_def_target = crate::modules::draw::defaults::get_insunits_def_target();
    }

    /// Colours, the snap angle, servers, plugins and the command line's size.
    fn apply_interface_settings(&mut self, s: &crate::app::settings::UserSettings) {
        self.options_dialog.crosshair_color_input = s
            .crosshair_color
            .map(crate::app::config::rgb_to_hex)
            .unwrap_or_default();
        self.snap_ui.snap_marker_color_input = s
            .snap_marker_color
            .map(crate::app::config::rgb_to_hex)
            .unwrap_or_default();
        self.command_line_ui.command_text_color_input = s
            .command_text_color
            .map(crate::app::config::rgb_to_hex)
            .unwrap_or_default();
        crate::ui::command_line::set_text_color(s.command_text_color);
        self.prefs.lineweight_display_scale = s.lineweight_display_scale.clamp(25, 200);
        self.prefs.snap_angle_deg = if s.snap_angle_deg.is_finite() {
            s.snap_angle_deg.rem_euclid(360.0)
        } else {
            0.0
        };
        // The Options field edits a buffer rather than the value, so it has to
        // be reseeded whenever the value is restored from behind it.
        self.snap_ui.snap_angle_input = crate::app::settings::format_snap_angle(self.prefs.snap_angle_deg);
        // Ortho + running OSNAP are per-drawing (adopted from the header on
        // open / tab switch), not app-global, so they are not applied here.
        self.snapper.otrack_enabled = s.otrack;
        self.missing_fonts_ui.font_source_input = s.font_source_url.clone();
        crate::servers::set_saved(s.trusted_servers.iter().cloned(), s.allow_all_servers);
        self.plugin_ui.disabled_plugins = s.disabled_plugins.iter().cloned().collect();
        self.command_line.history_height = if s.command_history_height.is_finite() {
            s.command_history_height.clamp(
                crate::ui::command_line::HISTORY_HEIGHT_MIN,
                crate::ui::command_line::HISTORY_HEIGHT_MAX,
            )
        } else {
            crate::ui::command_line::HISTORY_HEIGHT_DEFAULT
        };
        self.command_line.width = if s.command_line_width.is_finite() {
            s.command_line_width.clamp(
                crate::ui::command_line::WIDTH_MIN,
                crate::ui::command_line::WIDTH_MAX,
            )
        } else {
            crate::ui::command_line::WIDTH_DEFAULT
        };
        self.command_line.tools_hidden = s.command_line_tools_hidden;
    }

    /// Settings of commands and entities: fades, text editor, folders, imports.
    fn apply_command_settings(&mut self, s: &crate::app::settings::UserSettings) {
        self.prefs.xref_fade = s.xref_fade.clamp(-90, 90);
        self.prefs.layer_lock_fade = s.layer_lock_fade.clamp(-90, 90);
        self.sync_display_options();
        self.ribbon.xref_fade = self.display_options.xref;
        crate::sys::set_file_dia(s.file_dia);
        self.prefs.ole_hide = s.ole_hide.clamp(0, 3);
        self.sync_display_options();
        self.prefs.ole_quality = s.ole_quality.clamp(0, 3);
        self.prefs.mtext_toolbar = s.mtext_toolbar.clamp(0, 2);
        crate::app::mtext_editor::prefs::set_prefs(s.mtext_editor.clone());
        self.set_group_display_mode(s.group_display_mode.clamp(0, 2));
        self.set_selection_anno_display(s.selection_anno_display);
        self.set_anno_monitor(s.anno_monitor);
        self.set_viewport_areas(s.viewport_areas);
        // The log's folder and mode are process-wide, and every test that builds
        // an app comes through here beside the one test that turns the log on.
        if !cfg!(test) {
            crate::app::commands::set_log_file_folder(&s.log_file_path);
            crate::app::commands::set_log_file_mode(s.log_file_mode);
        }
        self.prefs.offset_gap_type = s.offset_gap_type.min(2);
        crate::modules::draw::modify::offset::set_gap_type(s.offset_gap_type);
        crate::modules::draw::modify::trim::set_quick_mode(s.trim_extend_quick);
        crate::entities::match_props::set_match_mode(s.match_mode);
        crate::modules::draw::inquiry::measuregeom::set_quick_default(s.measuregeom_quick);
        crate::entities::revcloud::set_create_mode(s.revcloud_create_mode);
        self.absorb_command_settings();
        crate::entities::revcloud::set_arc_variance(s.revcloud_arc_variance);
        crate::entities::revcloud::set_grips_on(s.revcloud_grips);
        #[cfg(not(target_arch = "wasm32"))]
        {
            crate::io::font_repo::set_fonts_folder(s.fonts_folder.as_ref().map(Into::into));
            crate::io::plot_style::set_plot_styles_folder(
                s.plot_styles_folder.as_ref().map(Into::into),
            );
            crate::io::font_repo::set_support_folders(
                s.support_folders.iter().map(Into::into).collect(),
            );
            crate::io::set_backup_folder(s.backup_folder.as_ref().map(Into::into));
        }
        self.set_surface_associativity(s.surface_associativity);
        crate::modules::view::view_cmd::set_ucs_view(s.ucs_view);
        self.set_layout_create_viewport(s.layout_create_viewport);
        self.set_pick_locked(s.pick_locked);
        crate::modules::insert::pdf_shx_text::set_settings(s.pdf_shx_text.clone());
        crate::modules::insert::dgn_import::set_settings(s.dgn_import);
        self.prefs.pdf_shx_text = crate::modules::insert::pdf_shx_text::settings();
        self.prefs.dgn_import = crate::modules::insert::dgn_import::settings();
    }

    pub(crate) fn record_block_insert(&mut self, name: &str) {
        self.tabs[self.active_tab].insname = name.to_string();
        self.note_recent_block(name);
        let key = name.to_ascii_uppercase();
        *self.prefs.block_freq.entry(key).or_insert(0) += 1;
        self.prefs.block_mru.retain(|n| !n.eq_ignore_ascii_case(name));
        self.prefs.block_mru.insert(0, name.to_string());
        if self.prefs.block_mru.len() > 20 {
            self.prefs.block_mru.truncate(20);
        }
        // Cap freq map to 200 most frequent to bound persistence size.
        if self.prefs.block_freq.len() > 200 {
            let mut items: Vec<(String, u32)> = self
                .prefs.block_freq
                .iter()
                .map(|(k, v)| (k.clone(), *v))
                .collect();
            items.sort_by_key(|item| std::cmp::Reverse(item.1));
            items.truncate(200);
            self.prefs.block_freq = items.into_iter().collect();
        }
        // Debounce disk writes: at most once per second (2.4) to avoid thrash
        // during rapid scripting/batch inserts. Immediate first write ensures
        // crash recovery. Wasm has no `std::time::Instant` guarantee, so persist
        // immediately there.
        #[cfg(not(target_arch = "wasm32"))]
        {
            let now = std::time::Instant::now();
            let should_persist = match self.block_dialogs.block_usage_last_persist {
                None => true,
                Some(t) => now.duration_since(t).as_secs_f32() >= 1.0,
            };
            if should_persist {
                self.block_dialogs.block_usage_last_persist = Some(now);
                self.persist_settings_if_changed();
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            self.persist_settings_if_changed();
        }
    }

    pub(crate) fn block_usage_snapshot(&self) -> rustc_hash::FxHashMap<String, (u32, usize)> {
        let mut out = rustc_hash::FxHashMap::default();
        for (idx, name) in self.prefs.block_mru.iter().enumerate() {
            let up = name.to_ascii_uppercase();
            let freq = self.prefs.block_freq.get(&up).copied().unwrap_or(0);
            out.insert(up, (freq, idx));
        }
        // Ensure every freq entry has at least an entry (for blocks not in MRU)
        for (up, freq) in &self.prefs.block_freq {
            out.entry(up.clone()).or_insert((*freq, usize::MAX));
        }
        out
    }

    pub(crate) fn ranked_block_names(&self, names: &[String]) -> Vec<String> {
        let mut scored: Vec<(&String, u32, usize)> = names
            .iter()
            .map(|n| {
                let up = n.to_ascii_uppercase();
                let f = self.prefs.block_freq.get(&up).copied().unwrap_or(0);
                let m = self
                    .prefs.block_mru
                    .iter()
                    .position(|x| x.eq_ignore_ascii_case(n))
                    .unwrap_or(usize::MAX);
                (n, f, m)
            })
            .collect();
        scored.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| a.2.cmp(&b.2))
                .then_with(|| a.0.cmp(b.0))
        });
        scored.into_iter().map(|(n, _, _)| n.clone()).collect()
    }

    /// Adopt the per-drawing sysvars stored in tab `i`'s document header —
    /// Ortho (`$ORTHOMODE`) and the running object-snap set (`$OSMODE`) — into
    /// the live app state, so each drawing keeps its own. Called when a drawing
    /// becomes active (open, tab switch). The app-settings values seed the boot
    /// default; the per-file header overrides it here.
    pub(in crate::app) fn adopt_header_sysvars(&mut self, i: usize) {
        if self.tabs[i].is_start {
            return;
        }
        let (ortho, osmode) = {
            let h = &self.tabs[i].scene.session.document.header;
            (h.ortho_mode, h.object_snap_mode)
        };
        // Header dimension variables that differ from the current style are
        // its overrides.
        self.tabs[i].scene.annotation_edits.dim_overrides =
            crate::scene::creation_style::header_dim_overrides(&self.tabs[i].scene.session.document);
        self.drafting_settings.ortho_mode = ortho;
        // Ortho and Polar are mutually exclusive (ToggleOrtho clears Polar).
        if ortho {
            self.prefs.polar = false;
        }
        // OSMODE has no file slot in modern DWG (R2000+ moved it to the
        // registry), so a header value of 0 just means "absent" — keep the
        // user's app-level set instead of wiping it. Only a legacy R13/R14 or
        // DXF file that really carries a nonzero mask overrides.
        if osmode != 0 {
            self.adopt_osmode(osmode);
        }
    }

    /// Make `osmode` the running object snaps.
    pub(in crate::app) fn adopt_osmode(&mut self, osmode: i32) {
        let (modes, snap_enabled) = crate::app::settings::snaps_from_osmode(osmode);
        self.snapper.enabled = modes.into_iter().collect();
        self.snapper.snap_enabled = snap_enabled;
    }

    /// The running object snaps as OSMODE writes them. The drawing's header
    /// only follows them when [`Self::stamp_drafting_aids`] runs.
    fn running_osmode(&self) -> i32 {
        crate::app::settings::osmode_from_snaps(self.snapper.enabled.iter(), self.snapper.snap_enabled)
    }

    /// OSMODE or ORTHOMODE as the status bar shows it.
    pub(in crate::app) fn live_drafting_aid(&self, name: &str) -> Option<i32> {
        match name.to_ascii_uppercase().as_str() {
            "OSMODE" => Some(self.running_osmode()),
            "ORTHOMODE" => Some(self.drafting_settings.ortho_mode.into()),
            _ => None,
        }
    }

    /// Write Ortho and the running object snaps, which the keys and the status
    /// bar change, into tab `i`'s header: before a save, and before anything
    /// reads them there.
    pub(in crate::app) fn stamp_drafting_aids(&mut self, i: usize) {
        let osmode = self.running_osmode();
        let header = &mut self.tabs[i].scene.session.document.header;
        header.ortho_mode = self.drafting_settings.ortho_mode;
        header.object_snap_mode = osmode;
    }

    /// Stamp the live per-drawing sysvars (Ortho, running OSNAP) onto tab `i`'s
    /// document header just before it is written to disk (or before switching
    /// away from it), so they persist with the drawing.
    pub(in crate::app) fn stamp_header_sysvars(&mut self, i: usize) {
        if self.tabs[i].is_start {
            return;
        }
        self.stamp_drafting_aids(i);
        // The header's dimension variables are the current style with its
        // overrides, so the overrides stay with the drawing.
        let scene = &mut self.tabs[i].scene;
        crate::scene::creation_style::stamp_header_dim_overrides(
            &mut scene.session.document,
            scene.annotation_edits.dim_overrides.as_ref(),
        );
    }

    /// Apply persisted viewport display defaults to tab `idx`.
    pub(in crate::app) fn apply_display_defaults(&mut self, idx: usize) {
        let bg = self.theme.default_bg_color;
        let paper_bg = self.theme.default_paper_bg_color;
        let tab = &mut self.tabs[idx];
        if tab.is_start {
            return;
        }
        tab.scene.display_settings.model_lineweight_scale = self.prefs.lineweight_display_scale as f32 / 100.0;
        tab.scene.display_settings.line_smoothing = self.prefs.line_smoothing;
        tab.scene.display_settings.lineweights_always = self.prefs.lineweights_always;
        tab.scene.display_settings.selection_color = self.theme.model_space.resolve_selection_color();
        ocs_render::scene::WireModel::set_hover(self.theme.model_space.resolve_hover_rgb());
        ocs_render::scene::WireModel::set_remove(self.theme.model_space.resolve_trim_rgb());
        tab.scene.display_settings.selection_effect = self.theme.model_space.selection_effect;
        tab.scene.display_settings.selection_widen = f32::from(self.theme.model_space.selection_highlight_widen.min(6));
        tab.scene.display_settings.selection_halo = f32::from(self.theme.model_space.selection_halo_width.min(14));
        tab.scene.display_settings.selection_anno_display = self.prefs.selection_anno_display;
        tab.scene.display_settings.anno_monitor = self.prefs.anno_monitor;
        tab.scene.display_settings.viewport_areas = self.prefs.viewport_areas;
        tab.scene.display_settings.pick_locked = self.prefs.pick_locked;
        tab.scene.display_settings.display_options = self.display_options;
        tab.scene.set_edge_smooth(self.theme.model_space.edge_smooth);
        tab.scene.layout_setup.create_viewport = self.prefs.layout_create_viewport;
        tab.scene.view_state.desk_bg_color = self.theme.model_space.resolve_desk_bg();
        if bg.is_none() && paper_bg.is_none() {
            return;
        }
        if let Some(c) = bg {
            tab.bg_color = Some(c);
            tab.scene.view_state.bg_color = c;
        }
        if let Some(c) = paper_bg {
            tab.paper_bg_color = Some(c);
            tab.scene.view_state.paper_bg_color = c;
        }
        tab.scene.recolor_meshes();
        tab.scene.bump_geometry();
    }

    /// Check if a suspended command exists on the active tab and resume it
    /// with the outcome of the text editor.
    pub(in crate::app) fn post_editor_closed(&mut self, committed: bool) -> Task<Message> {
        self.reset_modal_geometry();
        let i = self.active_tab;
        if let Some(mut cmd) = self.tabs[i].suspended_cmd.take() {
            if committed {
                if let Some(value) = self.pending.pending_command_editor_text.take() {
                    if let Some(c) = cmd.text_editing_mut() { c.on_editor_text(value) }
                }
            } else {
                self.pending.pending_command_editor_text = None;
            }
            let res = cmd.on_editor_closed(committed);
            self.tabs[i].active_cmd = Some(cmd);
            self.apply_cmd_result(res)
        } else {
            self.focus_cmd_input()
        }
    }

    /// Rebuild the ribbon's tab list from the registry, dropping the tabs of any
    /// disabled plugins. Call after `disabled_plugins` changes.
    pub(in crate::app) fn rebuild_ribbon_modules(&mut self) {
        let modules = crate::plugin::ribbon_modules_enabled(&self.plugin_ui.disabled_plugins);
        self.ribbon.set_modules(modules);
        self.plugin_ui.tab_owners = crate::plugin::plugin_tab_owners(&self.plugin_ui.disabled_plugins);
        let tools = crate::plugin::plugin_tools(&self.plugin_ui.disabled_plugins);
        self.ribbon.set_plugin_tools(tools);
        // The workspaces list the plugins' tabs as they are now. At start
        // the customization file is read later, and learns them then.
        if self.cui.has_shipped_tabs() {
            self.publish_shipped_tabs();
            self.show_user_ribbon();
        }
        // Stage S07: with the tabs rebuilt, the declared commands' buttons
        // take their selection state again (fresh modules start enabled;
        // commands with `applies_to` kinds follow the live selection).
        #[cfg(not(target_arch = "wasm32"))]
        crate::plugin::bindings::refresh_declared_command_tools(self);
        // Refresh the command-line autocomplete pool so a newly enabled plugin's
        // commands become typeable (and a disabled one's drop out). This runs on
        // startup load, settings reload, and every enable/disable toggle (#272).
        let mut cmds = crate::plugin::plugin_command_names(&self.plugin_ui.disabled_plugins);
        for state in self.plugin_panels.values() {
            if let Some(ref c) = state.def.command {
                let cu = c.to_uppercase();
                if !cmds.contains(&cu) {
                    cmds.push(cu);
                }
            }
            let id_u = state.def.id.to_uppercase();
            if !cmds.contains(&id_u) {
                cmds.push(id_u);
            }
        }
        for name in &self.command_line.registered_commands {
            if !cmds.contains(name) {
                cmds.push(name.clone());
            }
        }
        crate::ui::runnable::publish_registered(&cmds);
        self.command_line.dynamic_commands = cmds;
    }

    /// A plugin builds its manifest, ribbon, dialogs and messages in the UI
    /// language its runner started with (`OCS_LANGUAGE`). After a language
    /// change, start the loaded plugins again — once no plugin command or
    /// dialog is open, since those belong to the running runner — and fold
    /// their new tabs into the ribbon.
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn restart_plugins_when_idle(&mut self) {
        if !self.plugins.plugin_restart_pending {
            return;
        }
        let plugin_command = |command: &Option<Box<dyn crate::command::CadCommand>>| {
            command
                .as_ref()
                .is_some_and(|command| command.plugin_command().and_then(|c| c.owner_plugin_id()).is_some())
        };
        let busy = self.plugins.plugin_dialog_state.is_some()
            || self
                .tabs
                .iter()
                .any(|tab| plugin_command(&tab.active_cmd) || plugin_command(&tab.suspended_cmd));
        if busy {
            return;
        }
        self.plugins.plugin_restart_pending = false;
        for (id, result) in crate::plugin::external::restart_plugins(self) {
            match result {
                Ok(()) => {
                    self.plugins.plugin_load_errors.remove(&id);
                }
                Err(e) => {
                    self.command_line
                        .push_error(crate::tf!("Plugin '{id}' failed to load: {e}").as_ref());
                    self.plugins.plugin_load_errors.insert(id, e);
                }
            }
        }
        self.plugin_ui.loaded_plugin_ids = crate::plugin::external::loaded_ids().into_iter().collect();
        // The new runners know nothing yet: tell them again which drawing is
        // in front and which panels are on screen.
        self.plugin_ui.last_plugin_tab_in_front = None;
        self.plugin_ui.plugin_panels_on_screen.clear();
        self.rebuild_ribbon_modules();
    }

    /// Snapshot of disabled plugin ids — lets the registry skip them while it
    /// holds a `&mut` borrow of the app via `HostSession`.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn disabled_plugin_ids(&self) -> rustc_hash::FxHashSet<String> {
        self.plugin_ui.disabled_plugins.clone()
    }

    /// Background task: fetch the curated plugin registry.
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn fetch_registry_task(&self) -> Task<Message> {
        Task::perform(
            async {
                on_worker_thread(crate::plugin::marketplace::fetch_registry)
                    .await
                    .unwrap_or_else(|| Err("registry fetch thread died".into()))
            },
            |v0| Message::Plugin(PluginMsg::RegistryFetched(v0)),
        )
    }

    /// Background task: fetch `owner/repo`'s installable releases and their
    /// manifest API versions.
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn fetch_releases_task(&mut self, repo: String) -> Task<Message> {
        self.plugins.plugin_releases_loading.insert(repo.clone());
        let label = repo.clone();
        Task::perform(
            async move {
                on_worker_thread(move || crate::plugin::marketplace::fetch_release_info(&repo))
                    .await
                    .unwrap_or_else(|| Err("release fetch thread died".into()))
            },
            move |res| Message::Plugin(PluginMsg::ReleasesFetched(label, res)),
        )
    }

    #[cfg(target_arch = "wasm32")]
    pub(in crate::app) fn fetch_releases_task(&mut self, repo: String) -> Task<Message> {
        Task::done(Message::Plugin(PluginMsg::ReleasesFetched(
            repo,
            Err("External plugins are available in the desktop app.".to_string()),
        )))
    }

    /// Background task: fetch a repository README from its default branch.
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn fetch_plugin_readme_task(&self, repo: String) -> Task<Message> {
        let label = repo.clone();
        Task::perform(
            async move {
                on_worker_thread(move || crate::plugin::marketplace::fetch_readme(&repo))
                    .await
                    .unwrap_or_else(|| Err("README fetch thread died".into()))
            },
            move |result| Message::Plugin(PluginMsg::ReadmeFetched(label, result)),
        )
    }

    #[cfg(target_arch = "wasm32")]
    pub(in crate::app) fn fetch_plugin_readme_task(&self, repo: String) -> Task<Message> {
        Task::done(Message::Plugin(PluginMsg::ReadmeFetched(
            repo,
            Err("Plugin details are available in the desktop app.".to_string()),
        )))
    }

    /// Background task: download and install the `tag` release of `owner/repo`.
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn install_task(&self, repo: String, tag: String) -> Task<Message> {
        let label = repo.clone();
        let expected_sha256 = self
            .plugins.plugin_registry
            .iter()
            .find(|entry| entry.repo == repo)
            .map(|entry| entry.sha256.clone())
            .filter(|hashes| !hashes.is_empty());
        Task::perform(
            async move {
                on_worker_thread(move || {
                    let releases = crate::plugin::marketplace::fetch_releases(&repo)?;
                    let rel = releases
                        .into_iter()
                        .find(|r| r.tag == tag)
                        .ok_or_else(|| format!("release {tag} not found"))?;
                    crate::plugin::marketplace::install_verified(
                        &rel,
                        &repo,
                        expected_sha256.as_ref(),
                    )
                })
                .await
                .unwrap_or_else(|| Err("install thread died".into()))
            },
            move |result| Message::Plugin(PluginMsg::Installed(label, result)),
        )
    }

    #[cfg(target_arch = "wasm32")]
    pub(in crate::app) fn install_task(&self, repo: String, _tag: String) -> Task<Message> {
        Task::done(Message::Plugin(PluginMsg::Installed(
            repo,
            Err("External plugins are available in the desktop app.".to_string()),
        )))
    }

    /// Gather the full persisted config (all sections) from live app state.
    pub(in crate::app) fn current_config(&self) -> crate::app::config::AppConfig {
        crate::app::config::AppConfig {
            settings: self.current_settings(),
            theme: self.theme.ui_theme.clone(),
            recent: crate::app::config::RecentConfig {
                files: self
                    .recent.recent_files
                    .iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect(),
                pinned: self.recent.recent_pinned,
                limit: self.recent.recent_limit,
                view: self.recent.recent_view,
            },
            start: crate::app::config::StartConfig {
                section: self.start_page.start_section,
            },
            statusbar: self.status_ui.statusbar_config.clone(),
            dock: {
                let mut dock = self.dock_ui.dock.clone();
                dock.plugin_panels
                    .extend(self.plugins.plugin_panel_ids.iter().map(|(id, n)| (id.clone(), *n)));
                dock.ensure_settings();
                dock.reopen = self.dock_reopen_state();
                dock
            },
            show_graphic_attributes: self.panels_shown.show_graphic_attributes,
            show_tool_palettes: self.panels_shown.show_tool_palettes,
            show_command_history: self.panels_shown.show_command_history,
            geometry_cleanup: self.palettes.geometry_cleanup.settings.clone(),
            geometry_cleanup_file: self.palettes.geometry_cleanup.settings_file.clone(),
            geometry_cleanup_kept: self.palettes.geometry_cleanup.kept.clone(),
            show_layers: self.panels_shown.show_layers,
            show_block_palette: self.panels_shown.show_block_palette,
            show_files_palette: self.palettes.files_palette.show,
            show_external_references: self.panels_shown.show_external_references,
            show_file_tabs: self.panels_shown.show_file_tabs,
            file_tabs_above_docks: self.doc_tabs_ui.file_tabs_above_docks,
            file_tabs_above_ribbon: self.doc_tabs_ui.file_tabs_above_ribbon,
            show_layout_tabs: self.panels_shown.show_layout_tabs,
            layout_tabs_one_row: self.panels_shown.layout_tabs_one_row,
            show_table_cell_panel: self.panels_shown.show_table_cell_panel,
            graphic_fills_on_current_layer: self.palettes.graphic_attributes.fill_on_current_layer,
            annotation_auto_scale: self.anno_scale.annotation_auto_scale,
            ribbon: crate::app::config::RibbonConfig {
                layout: self.ribbon.layout().clone(),
            },
            plot: self.plot_ui.plot_dialog.clone(),
            context_menu: self.menus.context_menu_custom.clone(),
            mcp_enabled: self.control.start_enabled,
            main_window: self.prefs.remember_window.then_some(crate::app::config::MainWindow {
                maximized: self.windows.main_maximized,
                free: self.windows.main_free,
            }),
            shortcuts: crate::app::config::ShortcutConfig {
                // The customization file keeps its commands' keys.
                bindings: self
                    .shortcut_editor.shortcut_bindings
                    .iter()
                    .filter(|(key, command)| {
                        self.shortcut_editor.cui_bindings.get(*key) != Some(*command)
                    })
                    .chain(self.shortcut_editor.replaced_keys.iter().filter(|(key, _)| {
                        self.shortcut_editor.shortcut_bindings.get(*key)
                            == self.shortcut_editor.cui_bindings.get(*key)
                    }))
                    .map(|(key, command)| (key.clone(), command.clone()))
                    .collect(),
                keys_in_cui: self.shortcut_editor.keys_in_cui,
                // Loading offered every default (see `apply_config`).
                known_defaults: self.known_default_keys(),
            },
            model_space: self.theme.model_space.clone(),
        }
    }

    /// Distribute a loaded config into live app state (called once at startup).
    pub(in crate::app) fn apply_config(&mut self, cfg: crate::app::config::AppConfig) {
        self.apply_settings(&cfg.settings);
        self.theme.ui_theme = cfg.theme.clone();
        // A saved `System` scheme re-resolves at boot: the stored palette is
        // whatever the last resolution produced, so refresh it alongside the
        // live theme (COLORSCHEME SYSTEM documents this boot-time read).
        if self.theme.ui_theme.name.eq_ignore_ascii_case("System") {
            self.theme.ui_theme.palette = crate::app::config::UiThemePalette::from_iced(
                crate::app::config::resolve_system_theme().seed(),
            );
        }
        self.theme.active_theme = self.theme.ui_theme.to_iced();
        self.theme.theme_color_inputs = self.theme.ui_theme.palette.hex_values();
        self.theme.model_space = cfg.model_space;
        self.theme.model_bg_input = self
            .theme.model_space
            .custom_bg
            .map(crate::app::config::rgb_to_hex)
            .unwrap_or_default();
        self.theme.paper_bg_input = self
            .theme.model_space
            .custom_paper_bg
            .map(crate::app::config::rgb_to_hex)
            .unwrap_or_default();
        self.theme.desk_bg_input = self
            .theme.model_space
            .custom_desk_bg
            .map(crate::app::config::rgb_to_hex)
            .unwrap_or_default();
        self.sync_model_space_theme(false);
        self.recent.recent_files = cfg
            .recent
            .files
            .iter()
            .map(std::path::PathBuf::from)
            .collect();
        self.recent.recent_limit = cfg.recent.limit.clamp(
            crate::app::recent::RECENT_MIN,
            crate::app::recent::RECENT_MAX,
        );
        self.recent.recent_pinned = cfg.recent.pinned.min(self.recent.recent_files.len());
        self.recent.recent_files.truncate(self.recent.recent_pinned + self.recent.recent_limit);
        self.recent.recent_limit_input = self.recent.recent_limit.to_string();
        self.recent.recent_view = cfg.recent.view;
        // Thumbnails are decoded by a background task queued at boot
        // (`refresh_recent_thumbs`) — never here on the boot path.
        self.start_page.start_section = cfg.start.section;
        self.status_ui.statusbar_config = cfg.statusbar;
        let mut dock = cfg.dock;
        dock.ensure_settings();
        self.dock_ui.dock = dock;
        self.dock_restore_reopened();
        self.panels_shown.show_graphic_attributes = cfg.show_graphic_attributes;
        self.panels_shown.show_tool_palettes = cfg.show_tool_palettes;
        self.ribbon.show_tool_palettes = self.panels_shown.show_tool_palettes;
        self.panels_shown.show_command_history = cfg.show_command_history;
        self.palettes.geometry_cleanup.settings = cfg.geometry_cleanup.clone();
        self.palettes.geometry_cleanup.settings_file = cfg.geometry_cleanup_file.clone();
        self.palettes.geometry_cleanup.kept = cfg.geometry_cleanup_kept.clone();
        if self.panels_shown.show_command_history {
            self.sync_command_history_panel();
        }
        // The pallets and tabs come back as they were left (#2616).
        self.panels_shown.show_layers = cfg.show_layers && self.dock_ui.dock.is_placed(crate::ui::dock::PanelId::Layers);
        self.panels_shown.show_block_palette =
            cfg.show_block_palette && self.dock_ui.dock.is_placed(crate::ui::dock::PanelId::BlockPalette);
        self.palettes.files_palette.show =
            cfg.show_files_palette && self.dock_ui.dock.is_placed(crate::ui::dock::PanelId::Files);
        self.files_palette_restore();
        self.panels_shown.show_external_references = cfg.show_external_references
            && self.dock_ui.dock.is_placed(crate::ui::dock::PanelId::ExternalReferences);
        self.panels_shown.show_file_tabs = cfg.show_file_tabs;
        self.control.start_enabled = cfg.mcp_enabled;
        // Settings read later do not move the window that is open.
        if self.windows.main_window.is_none() {
            let left = cfg.main_window.filter(|_| self.prefs.remember_window);
            self.windows.main_maximized = left.is_none_or(|left| left.maximized);
            self.windows.main_free = left.and_then(|left| left.free).filter(|free| free.is_usable());
        }
        self.doc_tabs_ui.file_tabs_above_docks = cfg.file_tabs_above_docks;
        self.doc_tabs_ui.file_tabs_above_ribbon = cfg.file_tabs_above_ribbon;
        self.ribbon.set_file_tabs(self.panels_shown.show_file_tabs);
        self.panels_shown.show_layout_tabs = cfg.show_layout_tabs;
        self.panels_shown.layout_tabs_one_row = cfg.layout_tabs_one_row;
        self.ribbon.set_layout_tabs(self.panels_shown.show_layout_tabs);
        self.panels_shown.show_table_cell_panel = cfg.show_table_cell_panel;
        self.ribbon
            .set_table_cell_panel(self.panels_shown.show_table_cell_panel);
        self.palettes.graphic_attributes.fill_on_current_layer = cfg.graphic_fills_on_current_layer;
        if self.panels_shown.show_graphic_attributes {
            self.dock_ui.dock
                .dock_below_properties(crate::ui::dock::PanelId::GraphicAttributes);
        }
        self.ribbon
            .set_graphic_attributes(self.panels_shown.show_graphic_attributes);
        self.anno_scale.annotation_auto_scale = cfg.annotation_auto_scale.clamp(-4, 4);
        self.ribbon.set_layout(cfg.ribbon.layout);
        self.plot_ui.plot_dialog = cfg.plot;
        self.menus.context_menu_custom = cfg.context_menu;
        self.apply_shortcut_config(cfg.shortcuts);
    }

    /// The keys of the settings, with the defaults shipped since they were
    /// saved and the ones the customization file holds.
    fn apply_shortcut_config(&mut self, shortcuts: crate::app::config::ShortcutConfig) {
        // Once at start: settings applied again have nothing left to move.
        let moved = self.shortcut_editor.keys_in_cui && shortcuts.keys_in_cui;
        self.shortcut_editor.removed_keys = if moved {
            Default::default()
        } else {
            crate::app::shortcuts::keys_taken_out(&shortcuts)
        };
        let known = shortcuts.known_defaults;
        self.shortcut_editor.keys_in_cui = shortcuts.keys_in_cui;
        self.shortcut_editor.cui_bindings.clear();
        self.shortcut_editor.replaced_keys.clear();
        self.shortcut_editor.shortcut_bindings = shortcuts.bindings.into_iter().collect();
        // The key of Quick Properties ran an action of its own before it ran
        // the command.
        for action in self.shortcut_editor.shortcut_bindings.values_mut() {
            if action == "QPTOGGLE" {
                *action = "QUICKPROPERTIES".into();
            }
        }
        // The customization file says whether it has its own keys.
        let in_cui = if shortcuts.keys_in_cui {
            crate::app::shortcuts::defaults_in_cui()
        } else {
            Default::default()
        };
        // A default shipped after the table was saved (Ctrl+9, Shift+F12 …)
        // is added once; a default the user removed is not brought back.
        for (key, action) in crate::app::shortcuts::default_bindings() {
            if !known.contains(&key) && !in_cui.contains_key(&key) {
                self.shortcut_editor.shortcut_bindings.entry(key).or_insert(action);
            }
        }
        // The settings had a key for Ctrl+right-click; taken out there, the
        // button is cleared as it moves into the customization file (see
        // `migrate_mouse`). Shift+right-click opened the snap menu anyway.
        let ctrl_right = "CTRL+RIGHTCLICK";
        if known.contains(ctrl_right) {
            self.shortcut_editor
                .shortcut_bindings
                .entry(ctrl_right.to_string())
                .or_default();
        }
        // Cmd+W was selection cycling before it closed the drawing (#4113);
        // a table still holding that old default moves it to Ctrl+W.
        #[cfg(target_os = "macos")]
        {
            let b = &mut self.shortcut_editor.shortcut_bindings;
            if b.get("CMD+W").map(String::as_str) == Some("TOGGLESELECTIONCYCLING") {
                b.insert("CMD+W".into(), "CLOSE".into());
                b.entry("CTRL+W".into())
                    .or_insert_with(|| "TOGGLESELECTIONCYCLING".into());
            }
        }
        // The customization file's keys of its commands join them.
        self.refresh_cui_bindings();
    }

    /// Write the config only when it changed since the last write, so a toggle
    /// persists immediately without thrashing native or browser storage.
    pub(in crate::app) fn save_config(&mut self) {
        // The Customize window's working copy is written once applied.
        if self.cui_drafting() {
            return;
        }
        // A QAT edit on the ribbon goes into the customization file.
        self.sync_qat_into_cui();
        // A ribbon tab or panel hidden, or panels moved, too.
        self.sync_ribbon_into_cui();
        let cur = self.current_config();
        let Some(prev) = self.lifecycle.last_saved_config.as_ref() else {
            cur.save();
            self.lifecycle.last_saved_config = Some(cur);
            return;
        };
        if *prev == cur {
            return;
        }
        // This runs after every message. A value that never equals itself (a
        // NaN width or weight) makes the structs differ forever, and the file
        // was then rewritten on every pointer move (#3392). What lands on disk
        // is the JSON, so that decides.
        let same_on_disk = matches!(
            (serde_json::to_string(prev), serde_json::to_string(&cur)),
            (Ok(a), Ok(b)) if a == b
        );
        if !same_on_disk {
            cur.save();
        }
        self.lifecycle.last_saved_config = Some(cur);
    }

    /// Back-compat name for the many "a preference changed, persist it" sites.
    pub(in crate::app) fn persist_settings_if_changed(&mut self) {
        // Keep resize feedback live without writing settings on every pointer
        // move. The release message saves the final height once.
        if !self.command_line_ui.command_history_resizing {
            self.save_config();
        }
    }

    /// Sync the active theme and model space configuration into all open tabs
    /// and the application default background settings.
    pub(in crate::app) fn sync_model_space_theme(&mut self, geometry_changed: bool) {
        // VSEDGESMOOTH: meshes draw their edges again when the angle changes.
        let smooth = self.theme.model_space.edge_smooth;
        for tab in &mut self.tabs {
            tab.scene.set_edge_smooth(smooth);
        }
        let model_bg = self.theme.model_space.resolve_model_bg(&self.theme.active_theme);
        let paper_bg = self.theme.model_space.resolve_paper_bg();
        let desk_bg = self.theme.model_space.resolve_desk_bg();
        let sel_color = self.theme.model_space.resolve_selection_color();
        ocs_render::scene::WireModel::set_hover(self.theme.model_space.resolve_hover_rgb());
        ocs_render::scene::WireModel::set_remove(self.theme.model_space.resolve_trim_rgb());
        let sel_effect = self.theme.model_space.selection_effect;
        let sel_widen = f32::from(self.theme.model_space.selection_highlight_widen.min(6));
        let sel_halo = f32::from(self.theme.model_space.selection_halo_width.min(14));
        self.theme.default_bg_color = Some(model_bg);
        self.theme.default_paper_bg_color = Some(paper_bg);

        for tab in &mut self.tabs {
            let old_bg = tab.scene.view_state.bg_color;
            let old_paper = tab.scene.view_state.paper_bg_color;
            let old_desk = std::mem::replace(&mut tab.scene.view_state.desk_bg_color, desk_bg);
            let old_sel_color = tab.scene.display_settings.selection_color;
            let old_sel_effect = tab.scene.display_settings.selection_effect;
            tab.scene.view_state.bg_color = model_bg;
            tab.scene.view_state.paper_bg_color = paper_bg;
            tab.scene.display_settings.selection_color = sel_color;
            tab.scene.display_settings.selection_effect = sel_effect;
            let old_sel_widen = std::mem::replace(&mut tab.scene.display_settings.selection_widen, sel_widen);
            let old_sel_halo = std::mem::replace(&mut tab.scene.display_settings.selection_halo, sel_halo);
            tab.scene.display_settings.edge_color = self.theme.model_space.edge_color;
            tab.scene.display_settings.occluded_edges = self.theme.model_space.occluded_edges;
            tab.bg_color = Some(model_bg);
            tab.paper_bg_color = Some(paper_bg);

            if old_sel_color != sel_color
                || old_sel_effect != sel_effect
                || old_sel_widen != sel_widen
                || old_sel_halo != sel_halo
            {
                tab.scene.session.selection_set.selection_generation = tab.scene.session.selection_set.selection_generation.wrapping_add(1);
            }

            if geometry_changed
                || old_bg != model_bg
                || old_paper != paper_bg
                || old_desk != desk_bg
            {
                tab.scene.recolor_meshes();
                tab.scene.bump_geometry();
            }
            tab.scene
                .request_refresh(crate::scene::ViewportRefreshScope::All);
        }
    }

    /// Record that the one-time default-association prompt has been answered and
    /// flush it to disk, so the dialog never reappears on later launches.
    pub(in crate::app) fn mark_assoc_prompted(&mut self) {
        self.prefs.default_assoc_prompted = true;
        self.persist_settings_if_changed();
    }

}
