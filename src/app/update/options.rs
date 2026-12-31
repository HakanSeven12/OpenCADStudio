//! How the application handles `OptionsMsg`, the messages of `crate::ui::window::options`.

use super::*;
use crate::ui::window::options::OptionsMsg;

#[cfg(not(target_arch = "wasm32"))]
fn pick_settings() -> Task<Message> {
    Task::perform(
        async {
            let handle = crate::sys::file_dialog()
                .add_filter("JSON (*.json)", &["json"])
                .pick_file()
                .await?;
            let path = crate::sys::handle_path(&handle);
            Some(
                std::fs::read_to_string(&path)
                    .map(|text| (path.display().to_string(), text))
                    .map_err(|error| error.to_string()),
            )
        },
        |picked| Message::Options(OptionsMsg::SettingsPicked(picked)),
    )
}

impl OpenCADStudio {
    /// Export…: the settings without what belongs to this person or computer.
    #[cfg(not(target_arch = "wasm32"))]
    fn export_settings(&self) -> Task<Message> {
        let config = self.current_config().portable(&Default::default());
        let text = serde_json::to_string_pretty(&config).map_err(|error| error.to_string());
        Task::perform(
            async move {
                let handle = crate::sys::file_dialog()
                    .set_file_name("OpenCADStudio-settings.json")
                    .add_filter("JSON (*.json)", &["json"])
                    .save_file()
                    .await?;
                let path = crate::sys::handle_path(&handle);
                Some(text.and_then(|text| {
                    std::fs::write(&path, text)
                        .map(|()| path.display().to_string())
                        .map_err(|error| error.to_string())
                }))
            },
            |result| Message::Options(OptionsMsg::SettingsExported(result)),
        )
    }

    /// Import…: the settings of the file show at once and wait for Apply or
    /// OK. A file that cannot be read changes nothing.
    fn import_settings(&mut self, picked: Result<(String, String), String>) {
        let read = picked.and_then(|(path, text)| {
            crate::app::config::AppConfig::from_export(&text, &self.current_config())
                .map(|config| (path, config))
        });
        match read {
            Ok((path, config)) => {
                self.options_apply_config(config);
                if self.options_dialog.options_saved.is_none() {
                    // The window was closed while the file was picked.
                    self.save_config();
                }
                self.command_line
                    .push_output(&crate::tr!("options", "settings-imported", path = path));
            }
            Err(error) => self
                .command_line
                .push_error(&crate::tr!("options", "settings-import-failed", error = error)),
        }
    }

    pub(super) fn update_options(&mut self, msg: OptionsMsg) -> Task<Message> {
        let Some(msg) = self.prefs.apply_option(msg) else {
            self.persist_settings_if_changed();
            return Task::none();
        };
        let msg = match self.update_options_window(msg) {
            Ok(task) => return task,
            Err(msg) => msg,
        };
        let msg = match self.update_options_colors(msg) {
            Ok(task) => return task,
            Err(msg) => msg,
        };
        let msg = match self.update_options_drawing(msg) {
            Ok(task) => return task,
            Err(msg) => msg,
        };
        match msg {
            OptionsMsg::PlanLockChanged(on) => {
                // Open documents keep their own state: see `plan_lock.rs`.
                self.prefs.plan_lock = on;
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::ApertureChanged(value) => self.on_options_aperture_changed(value),
            OptionsMsg::LineweightDisplayScaleChanged(value) => self.on_options_lineweight_display_scale_changed(value),
            OptionsMsg::LineweightsAlwaysChanged(on) => self.on_options_lineweights_always_changed(on),
            OptionsMsg::LineSmoothingChanged(on) => self.on_options_line_smoothing_changed(on),
            OptionsMsg::CrosshairColorChanged(value) => self.on_options_crosshair_color_changed(value),
            OptionsMsg::QnewTemplateBrowse => Self::on_options_qnew_template_browse(),
            OptionsMsg::CommandTextColorChanged(value) => self.on_options_command_text_color_changed(value),
            OptionsMsg::PageSetupOnNewLayoutChanged(enabled) => {
                self.plot_ui.plot_dialog.page_setup_on_new_layout = enabled;
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::TextFillChanged(filled) => self.on_options_text_fill_changed(filled),
            OptionsMsg::AutocompleteChanged(on) => {
                self.prefs.autocomplete = on;
                self.command_line.set_suggest_commands(on);
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::SuggestionsAtCommandLineChanged(on) => {
                self.prefs.suggestions_at_command_line = on;
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::CommandDescriptionsChanged(on) => {
                self.prefs.command_descriptions = on;
                self.command_line.set_show_descriptions(on);
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::SuggestionKindToggled(bit) => {
                self.prefs.suggestion_kinds_hidden ^= bit;
                self.command_line.set_hidden_kinds(self.prefs.suggestion_kinds_hidden);
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::CommandLineFollowActiveTabChanged(on) => {
                self.prefs.command_line_follow_active_tab = on;
                self.clear_command_line_drag_state();
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::ClipromptLinesChanged(lines) => self.on_options_cliprompt_lines_changed(lines),
            OptionsMsg::MenuBarPositionChanged(position) => self.on_interface(
                crate::ui::interface_settings::InterfaceMsg::MenuBarPosition(position),
            ),
            OptionsMsg::QatPositionChanged(position) => self.on_interface(
                crate::ui::interface_settings::InterfaceMsg::QatPosition(position),
            ),
            OptionsMsg::StatusBarChanged(shown) => self.on_interface(
                crate::ui::interface_settings::InterfaceMsg::StatusBarShown(shown),
            ),
            OptionsMsg::KeypadDecimalPointChanged(enabled) => {
                self.prefs.keypad_decimal_point = enabled;
                crate::app::view::set_keypad_decimal_point(enabled);
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::TypedNumbersChanged(conventions) => {
                self.prefs.typed_numbers = conventions;
                crate::entities::entry::set_entry_conventions(conventions);
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::ZoomFactorChanged(factor) => self.on_options_zoom_factor_changed(factor),
            OptionsMsg::AllowAllServersChanged(on) => {
                self.prefs.allow_all_servers = on;
                self.trusted_servers_changed();
                Task::none()
            }
            OptionsMsg::ServerInputChanged(text) => {
                self.options_dialog.server_input = text;
                Task::none()
            }
            OptionsMsg::AddServer => self.on_options_add_server(),
            OptionsMsg::RemoveServer(server) => self.on_options_remove_server(server),
            OptionsMsg::ZoomFactorInputChanged(value) => self.on_options_zoom_factor_input_changed(value),
            OptionsMsg::AnnoAutoScaleChanged(mode) => self.on_options_anno_auto_scale_changed(mode),
            OptionsMsg::UcsIconAtOriginChanged(at_origin) => self.on_options_ucs_icon_at_origin_changed(at_origin),
            #[cfg(target_arch = "wasm32")]
            OptionsMsg::ChooseFolder(_)
            | OptionsMsg::FolderChosen(..)
            | OptionsMsg::RemoveSupportFolder(_) => Task::none(),
            #[cfg(not(target_arch = "wasm32"))]
            OptionsMsg::ChooseFolder(folder) => Self::on_options_choose_folder(folder),
            #[cfg(not(target_arch = "wasm32"))]
            OptionsMsg::FolderChosen(folder, path) => self.on_options_folder_chosen(folder, path),
            #[cfg(not(target_arch = "wasm32"))]
            OptionsMsg::RemoveSupportFolder(index) => self.on_options_remove_support_folder(index),
            OptionsMsg::PickDragModeChanged(mode) => {
                self.pick_drag_mode = mode;
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::InsunitsDefSourceChanged(code) => self.on_options_insunits_def_source_changed(code),
            OptionsMsg::InsunitsDefTargetChanged(code) => self.on_options_insunits_def_target_changed(code),
            OptionsMsg::ScalePickModeChanged(mode) => {
                self.prefs.scale_pick_mode = mode;
                crate::modules::draw::defaults::set_scale_pick_mode(mode);
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::RolloverChanged(tips) => self.on_options_rollover_changed(tips),
            OptionsMsg::PickFirstToggled(enabled) => {
                self.set_pick_first(enabled);
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::FileAssocChanged(enabled) => self.on_options_file_assoc_changed(enabled),
            OptionsMsg::ShowConstraintValuesChanged(enabled) => self.on_options_show_constraint_values_changed(enabled),
            OptionsMsg::LanguageChanged(language) => self.on_options_language_changed(language),
            // `UserSettings::apply_option` applied the rest.
            _ => Task::none(),
        }
    }

    /// The window itself: its buttons, pages and search. Gives back any other message.
    fn update_options_window(&mut self, msg: OptionsMsg) -> Result<Task<Message>, OptionsMsg> {
        Ok(match msg {
            OptionsMsg::Open => {
                self.options_dialog.search.clear();
                self.options_open();
                Task::none()
            }
            OptionsMsg::Apply => {
                self.options_apply();
                Task::none()
            }
            OptionsMsg::RestoreAsk => {
                self.options_dialog.options_restore_confirm = true;
                Task::none()
            }
            OptionsMsg::RestoreDeny => {
                self.options_dialog.options_restore_confirm = false;
                Task::none()
            }
            OptionsMsg::RestoreDefaults => {
                self.options_dialog.options_restore_confirm = false;
                self.options_restore_defaults()
            }
            OptionsMsg::RestoreSection(section) => self.options_restore_section(section),
            #[cfg(not(target_arch = "wasm32"))]
            OptionsMsg::ExportSettings => self.export_settings(),
            #[cfg(not(target_arch = "wasm32"))]
            OptionsMsg::ImportSettings => pick_settings(),
            #[cfg(target_arch = "wasm32")]
            OptionsMsg::ExportSettings | OptionsMsg::ImportSettings => Task::none(),
            OptionsMsg::SettingsExported(result) => self.on_options_settings_exported(result),
            OptionsMsg::SettingsPicked(picked) => {
                if let Some(picked) = picked {
                    self.import_settings(picked);
                }
                Task::none()
            }
            OptionsMsg::Ok => {
                self.options_apply();
                self.options_forget();
                self.close_active_modal();
                Task::none()
            }
            // Cancel and the window's × put every change back and close,
            // without asking.
            OptionsMsg::Close => {
                self.options_discard();
                self.close_active_modal();
                Task::none()
            }
            OptionsMsg::TabChanged(tab) => {
                // Picking a page from the search results shows that page.
                self.options_dialog.search.clear();
                self.prefs.options_tab = tab;
                Task::none()
            }
            OptionsMsg::SearchChanged(query) => {
                self.options_dialog.search = query;
                Task::none()
            }
            other => return Err(other),
        })
    }

    /// The theme, the graphics backend and the colours of the drawing area. Gives back any other message.
    fn update_options_colors(&mut self, msg: OptionsMsg) -> Result<Task<Message>, OptionsMsg> {
        Ok(match msg {
            OptionsMsg::ThemeChanged(name) => self.on_options_theme_changed(name),
            OptionsMsg::ThemeColorChanged(index, value) => self.on_options_theme_color_changed(index, value),
            OptionsMsg::ExactIconColorsChanged(on) => {
                self.theme.ui_theme.exact_icon_colors = on;
                self.persist_settings_if_changed();
                Task::none()
            }
            #[cfg(not(target_arch = "wasm32"))]
            OptionsMsg::GraphicsBackendChanged(choice) => {
                self.gpu.graphics_prefs.backend = choice;
                crate::gpu_backend::save_prefs(self.gpu.graphics_prefs);
                Task::none()
            }
            #[cfg(not(target_arch = "wasm32"))]
            OptionsMsg::GraphicsCompatToggled(on) => {
                self.gpu.graphics_prefs.compat_renderer = on;
                crate::gpu_backend::save_prefs(self.gpu.graphics_prefs);
                Task::none()
            }
            #[cfg(not(target_arch = "wasm32"))]
            OptionsMsg::GraphicsLegacyGlToggled(on) => {
                self.gpu.graphics_prefs.legacy_gl = on;
                crate::gpu_backend::save_prefs(self.gpu.graphics_prefs);
                Task::none()
            }
            OptionsMsg::ModelSpaceModeChanged(mode) => {
                self.theme.model_space.mode = mode;
                self.sync_model_space_theme(true);
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::ModelSpaceBgChanged(hex) => self.on_options_model_space_bg_changed(hex),
            OptionsMsg::PaperSpaceBgChanged(hex) => self.on_options_paper_space_bg_changed(hex),
            OptionsMsg::DeskSpaceBgChanged(hex) => self.on_options_desk_space_bg_changed(hex),
            OptionsMsg::GridOpacityChanged(opacity) => {
                self.theme.model_space.grid_opacity = opacity.clamp(5, 100);
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::GridMajorOpacityChanged(opacity) => {
                self.theme.model_space.grid_major_opacity = Some(opacity.clamp(5, 100));
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::GridAxisOpacityChanged(opacity) => {
                self.theme.model_space.grid_axis_opacity = opacity.clamp(5, 100);
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }
            other => return Err(other),
        })
    }

    /// Settings that the drawing keeps. Gives back any other message.
    fn update_options_drawing(&mut self, msg: OptionsMsg) -> Result<Task<Message>, OptionsMsg> {
        Ok(match msg {
            OptionsMsg::IsolinesChanged(value) => self.on_options_isolines_changed(value),
            OptionsMsg::IsolinesReleased => {
                if std::mem::take(&mut self.pending.isolines_awaiting_regen) {
                    self.regenerate_meshes();
                }
                Task::none()
            }
            OptionsMsg::DispSilhChanged(on) => {
                self.set_drawing_var(|header| header.display_silhouette = on);
                Task::none()
            }
            OptionsMsg::SurfaceUChanged(value) => {
                self.set_drawing_var(|header| header.surface_u_density = value.clamp(0, 200));
                Task::none()
            }
            OptionsMsg::SurfaceVChanged(value) => {
                self.set_drawing_var(|header| header.surface_v_density = value.clamp(0, 200));
                Task::none()
            }
            OptionsMsg::SurfaceTypeChanged(value) => {
                self.set_drawing_var(|header| header.surface_type = value);
                Task::none()
            }
            OptionsMsg::SolidHistChanged(record) => {
                self.set_drawing_var(|header| header.record_solid_history = record);
                Task::none()
            }
            other => return Err(other),
        })
    }

    /// Set APERTURE (object-snap capture radius) from the Selection-page slider.
    fn on_options_aperture_changed(&mut self, value: i32) -> Task<Message> {
        self.snapper.osnap_radius_px = (value as f32).clamp(
            crate::snap::MIN_OSNAP_RADIUS_PX,
            crate::snap::MAX_OSNAP_RADIUS_PX,
        );
        self.persist_settings_if_changed();
        Task::none()
    }

    /// Set the model-space lineweight preview scale from Options.
    fn on_options_lineweight_display_scale_changed(&mut self, value: i32) -> Task<Message> {
        self.prefs.lineweight_display_scale = value.clamp(25, 200);
        let scale = self.prefs.lineweight_display_scale as f32 / 100.0;
        for tab in &mut self.tabs {
            tab.scene.display_settings.model_lineweight_scale = scale;
        }
        self.persist_settings_if_changed();
        Task::none()
    }

    fn on_options_lineweights_always_changed(&mut self, on: bool) -> Task<Message> {
        self.prefs.lineweights_always = on;
        for tab in &mut self.tabs {
            tab.scene.display_settings.lineweights_always = on;
        }
        self.persist_settings_if_changed();
        Task::none()
    }

    /// Set LINESMOOTHING from Options.
    fn on_options_line_smoothing_changed(&mut self, on: bool) -> Task<Message> {
        self.prefs.line_smoothing = on;
        for tab in &mut self.tabs {
            tab.scene.display_settings.line_smoothing = on;
        }
        self.persist_settings_if_changed();
        Task::none()
    }

    /// Edit the optional crosshair RGB value; blank restores automatic contrast.
    fn on_options_crosshair_color_changed(&mut self, value: String) -> Task<Message> {
        self.options_dialog.crosshair_color_input = value.clone();
        if value.trim().is_empty() {
            self.prefs.crosshair_color = None;
            self.persist_settings_if_changed();
        } else if let Some(rgb) = crate::app::config::parse_hex(&value) {
            self.prefs.crosshair_color = Some(rgb);
            self.persist_settings_if_changed();
        }
        Task::none()
    }

    /// Toggle filled TrueType glyphs (TEXTFILL).
    fn on_options_text_fill_changed(&mut self, filled: bool) -> Task<Message> {
        self.prefs.textfill = filled;
        crate::scene::text::sdf_atlas::set_textfill(filled);
        self.invalidate_text_everywhere();
        self.persist_settings_if_changed();
        Task::none()
    }

    /// Change how many prompt lines sit above the command window (CLIPROMPTLINES).
    fn on_options_cliprompt_lines_changed(&mut self, lines: i32) -> Task<Message> {
        let lines = crate::app::settings::clamp_clipromptlines(lines);
        self.prefs.cliprompt_lines = lines;
        self.command_line
            .set_cliprompt_lines(lines.clamp(0, 50) as u8);
        self.persist_settings_if_changed();
        Task::none()
    }

    /// Change how far one wheel notch zooms, from the Options slider
    /// (ZOOMFACTOR).
    fn on_options_zoom_factor_changed(&mut self, factor: i32) -> Task<Message> {
        self.prefs.zoom_factor = crate::app::settings::clamp_zoom_factor(factor);
        // The field beside the slider reads the same value, so the
        // two never disagree about what the wheel is set to.
        self.options_dialog.zoom_factor_input = self.prefs.zoom_factor.to_string();
        self.persist_settings_if_changed();
        Task::none()
    }

    /// Adds the typed server to the allowed ones.
    fn on_options_add_server(&mut self) -> Task<Message> {
        let typed = &mut self.options_dialog.server_input;
        if let Some(server) = crate::servers::entry(typed) {
            typed.clear();
            if !self.prefs.trusted_servers.contains(&server) {
                self.prefs.trusted_servers.push(server);
            }
            self.trusted_servers_changed();
        }
        Task::none()
    }

    fn on_options_remove_server(&mut self, server: String) -> Task<Message> {
        self.prefs.trusted_servers.retain(|other| *other != server);
        // Also an "Allow" of this session: the user takes it back.
        crate::servers::forget(&server);
        self.trusted_servers_changed();
        Task::none()
    }

    /// Change which annotative objects pick up a new scale (ANNOAUTOSCALE).
    fn on_options_anno_auto_scale_changed(&mut self, mode: i8) -> Task<Message> {
        self.anno_scale.annotation_auto_scale = if mode == 0 {
            -self.anno_scale.annotation_auto_scale.abs().max(1)
        } else {
            mode.clamp(1, 4)
        };
        self.persist_settings_if_changed();
        Task::none()
    }

    /// Toggle drawing the UCS icon at the origin (UCSICON ORigin).
    fn on_options_ucs_icon_at_origin_changed(&mut self, at_origin: bool) -> Task<Message> {
        self.prefs.ucs_icon_at_origin = at_origin;
        let i = self.active_tab;
        self.tabs[i]
            .scene
            .session.set_active_vport_ucs_icon(self.prefs.show_ucs_icon, at_origin);
        self.persist_settings_if_changed();
        Task::none()
    }

    /// Take the support folder at this place out of the list.
    #[cfg(not(target_arch = "wasm32"))]
    fn on_options_remove_support_folder(&mut self, index: usize) -> Task<Message> {
        if index < self.prefs.support_folders.len() {
            self.prefs.support_folders.remove(index);
            crate::io::font_repo::set_support_folders(
                self.prefs.support_folders.iter().map(Into::into).collect(),
            );
            self.save_config();
        }
        Task::none()
    }

    /// INSUNITSDEFSOURCE, an INSUNITS code.
    fn on_options_insunits_def_source_changed(&mut self, code: i16) -> Task<Message> {
        crate::modules::draw::defaults::set_insunits_def_source(code);
        self.prefs.insunits_def_source =
            crate::modules::draw::defaults::get_insunits_def_source();
        self.persist_settings_if_changed();
        Task::none()
    }

    /// INSUNITSDEFTARGET, an INSUNITS code.
    fn on_options_insunits_def_target_changed(&mut self, code: i16) -> Task<Message> {
        crate::modules::draw::defaults::set_insunits_def_target(code);
        self.prefs.insunits_def_target =
            crate::modules::draw::defaults::get_insunits_def_target();
        self.persist_settings_if_changed();
        Task::none()
    }

    fn on_options_rollover_changed(&mut self, tips: crate::ui::window::options::RolloverPrefs) -> Task<Message> {
        self.prefs.rollover_tips = tips.on;
        self.prefs.rollover_opacity = tips.opacity;
        self.prefs.rollover_selection_set = tips.selection_set;
        self.prefs.rollover_params = tips.params;
        self.persist_settings_if_changed();
        Task::none()
    }

    /// Toggle showing driven values/named-parameter names on constraint
    /// pills, from Options. See `show_constraint_values`'s doc comment.
    fn on_options_show_constraint_values_changed(&mut self, enabled: bool) -> Task<Message> {
        self.prefs.show_constraint_values = enabled;
        self.persist_settings_if_changed();
        // The no-selection Properties page caches this flag in its
        // On/Off row; rebuild it so the button shows the new state
        // and its next press sends the opposite value.
        self.refresh_properties();
        Task::none()
    }

    fn on_options_settings_exported(
        &mut self,
        result: Option<Result<String, String>>,
    ) -> Task<Message> {
        match result {
            Some(Ok(path)) => self
                .command_line
                .push_output(&crate::tr!("options", "settings-exported", path = path)),
            Some(Err(error)) => self
                .command_line
                .push_error(&crate::tr!("options", "settings-export-failed", error = error)),
            None => {}
        }
        Task::none()
    }

    /// Select one of Iced's built-in themes or the editable Custom theme.
    fn on_options_theme_changed(&mut self, name: String) -> Task<Message> {
        if self.theme.ui_theme.name == "Custom" && name != "Custom" {
            self.theme.saved_custom_palette = Some(self.theme.ui_theme.palette);
        }
        self.theme.ui_theme.name = name;
        if let Some(theme) = crate::app::config::builtin_theme(&self.theme.ui_theme.name) {
            self.theme.ui_theme.palette =
                crate::app::config::UiThemePalette::from_iced(theme.seed());
            self.theme.theme_color_inputs = self.theme.ui_theme.palette.hex_values();
            self.theme.active_theme = theme;
        } else {
            self.theme.ui_theme.name = "Custom".to_string();
            if let Some(saved) = self.theme.saved_custom_palette {
                self.theme.ui_theme.palette = saved;
                self.theme.theme_color_inputs = saved.hex_values();
            }
            self.theme.active_theme = self.theme.ui_theme.to_iced();
        }
        self.sync_model_space_theme(true);
        self.persist_settings_if_changed();
        Task::none()
    }

    /// Edit one of Custom theme's six base colours as #RRGGBB.
    fn on_options_theme_color_changed(&mut self, index: usize, value: String) -> Task<Message> {
        if index >= self.theme.theme_color_inputs.len() {
            return Task::none();
        }
        self.theme.theme_color_inputs[index] = value.clone();
        if self.theme.ui_theme.palette.set_hex(index, &value) {
            self.theme.ui_theme.name = "Custom".to_string();
            self.theme.active_theme = self.theme.ui_theme.to_iced();
            self.sync_model_space_theme(true);
            self.persist_settings_if_changed();
        }
        Task::none()
    }

    fn on_options_qnew_template_browse() -> Task<Message> {
        Task::perform(
            async {
                crate::sys::file_dialog()
                    .add_filter(
                        crate::t!("Drawing Template (*.dwt)").as_ref(),
                        &["dwt", "DWT", "dwg", "DWG", "dxf", "DXF"],
                    )
                    .pick_file()
                    .await
                    .map(|handle| crate::sys::handle_path(&handle).display().to_string())
            },
            |path| match path {
                Some(path) => Message::Options(OptionsMsg::QnewTemplateChanged(path)),
                None => Message::Noop,
            },
        )
    }

    fn on_options_command_text_color_changed(&mut self, value: String) -> Task<Message> {
        self.command_line_ui.command_text_color_input = value.clone();
        let color = if value.trim().is_empty() {
            None
        } else if let Some(rgb) = crate::app::config::parse_hex(&value) {
            Some(rgb)
        } else {
            return Task::none();
        };
        self.prefs.command_text_color = color;
        crate::ui::command_line::set_text_color(color);
        self.persist_settings_if_changed();
        Task::none()
    }

    /// Change Model Space custom background color as hex or empty for default.
    fn on_options_model_space_bg_changed(&mut self, hex: String) -> Task<Message> {
        self.theme.model_bg_input = hex.clone();
        if hex.trim().is_empty() {
            self.theme.model_space.custom_bg = None;
            self.theme.model_space.mode = crate::app::config::ModelSpaceMode::MatchTheme;
            self.sync_model_space_theme(true);
            self.persist_settings_if_changed();
        } else if let Some(rgb) = crate::app::config::parse_hex(&hex) {
            self.theme.model_space.custom_bg = Some(rgb);
            self.theme.model_space.mode = crate::app::config::ModelSpaceMode::Custom;
            self.sync_model_space_theme(true);
            self.persist_settings_if_changed();
        }
        Task::none()
    }

    /// Change Paper Space custom sheet background color as hex or empty for default.
    fn on_options_paper_space_bg_changed(&mut self, hex: String) -> Task<Message> {
        self.theme.paper_bg_input = hex.clone();
        if hex.trim().is_empty() {
            self.theme.model_space.custom_paper_bg = None;
            self.sync_model_space_theme(true);
            self.persist_settings_if_changed();
        } else if let Some(rgb) = crate::app::config::parse_hex(&hex) {
            self.theme.model_space.custom_paper_bg = Some(rgb);
            self.sync_model_space_theme(true);
            self.persist_settings_if_changed();
        }
        Task::none()
    }

    /// Change Paper Space desk surround background (#RRGGBB).
    fn on_options_desk_space_bg_changed(&mut self, hex: String) -> Task<Message> {
        self.theme.desk_bg_input = hex.clone();
        if hex.trim().is_empty() {
            self.theme.model_space.custom_desk_bg = None;
            self.sync_model_space_theme(false);
            self.persist_settings_if_changed();
        } else if let Some(rgb) = crate::app::config::parse_hex(&hex) {
            self.theme.model_space.custom_desk_bg = Some(rgb);
            self.sync_model_space_theme(false);
            self.persist_settings_if_changed();
        }
        Task::none()
    }

    /// Edit the Options zoom-factor field; committed when it holds a number,
    /// which is how a value above the system variable's own range is set
    /// (ZOOMFACTOR).
    fn on_options_zoom_factor_input_changed(&mut self, value: String) -> Task<Message> {
        self.options_dialog.zoom_factor_input = value;
        // A whole number of percent; arithmetic works (`=5*12`).
        let factor = crate::entities::entry::parse_entry(
            &self.options_dialog.zoom_factor_input,
            crate::entities::entry::EntryKind::Count,
        )
        .ok()
        .filter(|n| (f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(n));
        if let Some(factor) = factor {
            self.prefs.zoom_factor = crate::app::settings::clamp_zoom_factor(factor as i32);
            self.persist_settings_if_changed();
        }
        Task::none()
    }

    /// Change isolines per surface in the current drawing (ISOLINES).
    fn on_options_isolines_changed(&mut self, value: i16) -> Task<Message> {
        let value = value.max(0);
        let changed = self
            .tabs
            .get(self.active_tab)
            .is_some_and(|tab| tab.scene.session.document.header.isolines != value);
        if changed {
            self.set_drawing_var(|header| header.isolines = value);
            self.pending.isolines_awaiting_regen = true;
        }
        Task::none()
    }

    /// Choose another folder for fonts or plot styles (`None` result:
    /// cancelled).
    #[cfg(not(target_arch = "wasm32"))]
    fn on_options_choose_folder(
        folder: crate::ui::window::options::MovableFolder,
    ) -> Task<Message> {
        Task::perform(
            async {
                crate::sys::FileDialog::new()
                    .pick_folder()
                    .await
                    .map(|handle| crate::sys::handle_path(&handle))
            },
            move |picked| match picked {
                Some(path) => Message::Options(OptionsMsg::FolderChosen(folder, Some(path))),
                None => Message::Noop,
            },
        )
    }

    /// Use this folder, or the default one for `None`. A support folder
    /// joins the list; `None` empties it.
    #[cfg(not(target_arch = "wasm32"))]
    fn on_options_folder_chosen(
        &mut self,
        folder: crate::ui::window::options::MovableFolder,
        path: Option<std::path::PathBuf>,
    ) -> Task<Message> {
        use crate::ui::window::options::MovableFolder;
        let shown = path.as_ref().map(|p| p.display().to_string());
        match folder {
            MovableFolder::Fonts => {
                self.prefs.fonts_folder = shown;
                crate::io::font_repo::set_fonts_folder(path)
            }
            MovableFolder::PlotStyles => {
                self.prefs.plot_styles_folder = shown;
                crate::io::plot_style::set_plot_styles_folder(path)
            }
            // A chosen folder joins the end of the list; Default
            // empties it.
            MovableFolder::Support => {
                match shown {
                    Some(shown) if !self.prefs.support_folders.contains(&shown) => {
                        self.prefs.support_folders.push(shown)
                    }
                    Some(_) => {}
                    None => self.prefs.support_folders.clear(),
                }
                crate::io::font_repo::set_support_folders(
                    self.prefs.support_folders.iter().map(Into::into).collect(),
                )
            }
        }
        self.save_config();
        Task::none()
    }

    /// Register or unregister as the .dwg/.dxf handler, from Options. Same
    /// setting the FILEASSOC command carries.
    fn on_options_file_assoc_changed(&mut self, enabled: bool) -> Task<Message> {
        // The same two calls FILEASSOC makes, so the checkbox and the
        // command cannot leave the setting and the registration
        // disagreeing.
        self.prefs.file_assoc_enabled = enabled;
        self.persist_settings_if_changed();
        let outcome = if enabled {
            crate::io::file_association::register_as_handler()
        } else {
            crate::io::file_association::unregister_handler()
        };
        match outcome {
            Ok(()) => {
                let said = if enabled {
                    crate::t!("Registered as a .dwg/.dxf handler.")
                } else {
                    crate::t!("No longer registered as a file handler.")
                };
                self.command_line.push_output(said.as_ref());
            }
            Err(why) => {
                // The setting is what the user asked for; the
                // registration is what the system allowed. Put the
                // checkbox back rather than showing a state that is not
                // true.
                self.prefs.file_assoc_enabled = !enabled;
                self.persist_settings_if_changed();
                self.command_line
                    .push_error(crate::tf!("File association failed: {why}").as_ref());
            }
        }
        Task::none()
    }

    /// Switch the interface language and redraw localized views.
    fn on_options_language_changed(&mut self, language: crate::i18n::Language) -> Task<Message> {
        if self.prefs.language == language {
            return Task::none();
        }
        match crate::i18n::set_language(language) {
            Ok(()) => {
                self.prefs.language = language;
                self.persist_settings_if_changed();
                // Ribbon labels are built in the language they were
                // made in; rebuild them so no restart is needed.
                self.rebuild_ribbon_modules();
                // Plugins build theirs in the language their runner
                // started with: start them again in this one.
                #[cfg(not(target_arch = "wasm32"))]
                {
                    self.plugins.plugin_restart_pending =
                        crate::plugin::external::with_manager(|manager| {
                            !manager.ids().is_empty()
                        });
                    self.restart_plugins_when_idle();
                    // The UI font follows the language (Lao maps
                    // sans-serif to its own face), so map it again.
                    return Task::perform(
                        async { crate::sys::ui_font::detect() },
                        |system| {
                            Message::Platform(
                                crate::ui::messages::PlatformMsg::UiFontDetected(system),
                            )
                        },
                    );
                }
                #[cfg(target_arch = "wasm32")]
                {
                    let script = crate::scene::text::web_font::preload_language(
                        &crate::i18n::active_language_tag(),
                    );
                    return Task::batch([
                        Task::done(Message::Platform(crate::ui::messages::PlatformMsg::PollWebFonts)),
                        Task::done(Message::Platform(crate::ui::messages::PlatformMsg::ApplyWebFont(script))),
                    ]);
                }
            }
            Err(error) => self
                .command_line
                .push_error(crate::tf!("Unable to change UI language: {error}").as_ref()),
        }
        Task::none()
    }
}
