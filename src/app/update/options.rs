//! How the application handles `OptionsMsg`, the messages of `crate::ui::window::options`.

use super::*;
use crate::ui::window::options::OptionsMsg;

impl OpenCADStudio {
    pub(super) fn update_options(&mut self, msg: OptionsMsg) -> Task<Message> {
        match msg {
            OptionsMsg::Open => {
                self.options_open();
                Task::none()
            }
            OptionsMsg::Apply => {
                self.options_apply();
                Task::none()
            }
            OptionsMsg::RestoreDefaults => {
                self.options_restore_defaults();
                Task::none()
            }
            OptionsMsg::Ok => {
                self.options_apply();
                self.options_forget();
                self.close_active_modal();
                Task::none()
            }
            OptionsMsg::Close => {
                if !self.options_dialog.options_close_confirm && self.options_dirty() {
                    self.options_dialog.options_close_confirm = true;
                    return Task::none();
                }
                self.options_discard();
                self.close_active_modal();
                Task::none()
            }
            OptionsMsg::CloseDiscard => {
                self.options_discard();
                self.close_active_modal();
                Task::none()
            }
            OptionsMsg::CloseKeep => {
                self.options_dialog.options_close_confirm = false;
                Task::none()
            }
            OptionsMsg::TabChanged(tab) => {
                self.prefs.options_tab = tab;
                Task::none()
            }
            OptionsMsg::ThemeChanged(name) => {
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
            OptionsMsg::ThemeColorChanged(index, value) => {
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
            OptionsMsg::CursorSizeChanged(value) => {
                self.prefs.cursor_size = value.clamp(1, 100);
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::PickBoxChanged(value) => {
                self.prefs.pick_box = value.clamp(0, 50);
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::ApertureChanged(value) => {
                self.snapper.osnap_radius_px = (value as f32).clamp(
                    crate::snap::MIN_OSNAP_RADIUS_PX,
                    crate::snap::MAX_OSNAP_RADIUS_PX,
                );
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::DoubleClickBlockRefeditChanged(enabled) => {
                self.prefs.double_click_block_refedit = enabled;
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::DoubleClickBlockAtteditChanged(enabled) => {
                self.prefs.double_click_block_attedit = enabled;
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::CursorTypeChanged(value) => {
                self.prefs.cursor_type = value;
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::LineweightDisplayScaleChanged(value) => {
                self.prefs.lineweight_display_scale = value.clamp(25, 200);
                let scale = self.prefs.lineweight_display_scale as f32 / 100.0;
                for tab in &mut self.tabs {
                    tab.scene.display_settings.model_lineweight_scale = scale;
                }
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::LineSmoothingChanged(on) => {
                self.prefs.line_smoothing = on;
                for tab in &mut self.tabs {
                    tab.scene.display_settings.line_smoothing = on;
                }
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::CrosshairColorChanged(value) => {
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
            OptionsMsg::QnewTemplateChanged(path) => {
                self.prefs.qnew_template = path;
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::TransmittalLayoutChanged(layout) => {
                self.prefs.transmittal_layout = layout;
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::QnewTemplateBrowse => Task::perform(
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
            ),
            OptionsMsg::CommandTextColorChanged(value) => {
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
            OptionsMsg::DefaultSaveFormatChanged(format) => {
                self.prefs.default_save_format = crate::io::canonical_save_format(&format).to_string();
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::ModelSpaceModeChanged(mode) => {
                self.theme.model_space.mode = mode;
                self.sync_model_space_theme(true);
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::ModelSpaceBgChanged(hex) => {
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
            OptionsMsg::PaperSpaceBgChanged(hex) => {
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
            OptionsMsg::DeskSpaceBgChanged(hex) => {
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
            OptionsMsg::GridOpacityChanged(opacity) => {
                self.theme.model_space.grid_opacity = opacity.clamp(5, 100);
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::AutoSnapMagnetChanged(on) => {
                self.prefs.autosnap_magnet = on;
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::RestoreModelSpaceDisplayDefaults => {
                self.theme.model_space.mode = crate::app::config::ModelSpaceMode::MatchTheme;
                self.theme.model_space.custom_bg = None;
                self.theme.model_space.custom_paper_bg = None;
                self.theme.model_space.custom_desk_bg = None;
                self.theme.model_space.grid_opacity = 18;
                self.theme.model_bg_input.clear();
                self.theme.paper_bg_input.clear();
                self.theme.desk_bg_input.clear();
                self.sync_model_space_theme(true);
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::ShiftToAddToggled(shift_to_add) => {
                self.prefs.pick_add = !shift_to_add;
                self.prefs.pick_add_retains = !shift_to_add;
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::PageSetupOnNewLayoutChanged(enabled) => {
                self.plot_ui.plot_dialog.page_setup_on_new_layout = enabled;
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::BackupOnSaveChanged(enabled) => {
                self.prefs.backup_on_save = enabled;
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::CheckMissingFontsChanged(enabled) => {
                self.prefs.check_missing_fonts = enabled;
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::TextFillChanged(filled) => {
                self.prefs.textfill = filled;
                crate::scene::text::sdf_atlas::set_textfill(filled);
                self.invalidate_text_everywhere();
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::ClipromptLinesChanged(lines) => {
                let lines = crate::app::settings::clamp_clipromptlines(lines);
                self.prefs.cliprompt_lines = lines;
                self.command_line
                    .set_cliprompt_lines(lines.clamp(0, 50) as u8);
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::ZoomWheelReversedChanged(reversed) => {
                self.prefs.zoom_wheel_reversed = reversed;
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::NavigationStyleChanged(style) => {
                self.prefs.navigation_style = style;
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::MenuBarChanged(shown) => {
                self.prefs.show_menu_bar = shown;
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::MenuBarPositionChanged(position) => self.on_interface(
                crate::ui::interface_settings::InterfaceMsg::MenuBarPosition(position),
            ),
            OptionsMsg::QatPositionChanged(position) => self.on_interface(
                crate::ui::interface_settings::InterfaceMsg::QatPosition(position),
            ),
            OptionsMsg::StatusBarChanged(shown) => self.on_interface(
                crate::ui::interface_settings::InterfaceMsg::StatusBarShown(shown),
            ),
            OptionsMsg::HatchAssociativeChanged(associative) => {
                self.prefs.hatch_associative = associative;
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::TouchpadPanChanged(enabled) => {
                self.prefs.touchpad_pan = enabled;
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::KeypadDecimalPointChanged(enabled) => {
                self.prefs.keypad_decimal_point = enabled;
                crate::app::view::set_keypad_decimal_point(enabled);
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::UiScaleChanged(percent) => {
                self.prefs.ui_scale_percent = crate::app::settings::clamp_ui_scale(percent);
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::ZoomFactorChanged(factor) => {
                self.prefs.zoom_factor = crate::app::settings::clamp_zoom_factor(factor);
                // The field beside the slider reads the same value, so the
                // two never disagree about what the wheel is set to.
                self.options_dialog.zoom_factor_input = self.prefs.zoom_factor.to_string();
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::ZoomFactorInputChanged(value) => {
                self.options_dialog.zoom_factor_input = value;
                if let Ok(factor) = self.options_dialog.zoom_factor_input.trim().parse::<i32>() {
                    self.prefs.zoom_factor = crate::app::settings::clamp_zoom_factor(factor);
                    self.persist_settings_if_changed();
                }
                Task::none()
            }
            OptionsMsg::RightClickModeChanged(mode) => {
                self.prefs.right_click_mode = mode;
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::RightClickHoldMsChanged(ms) => {
                self.prefs.right_click_hold_ms = super::super::settings::clamp_right_click_hold_ms(ms);
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::TextEditModeChanged(single) => {
                self.prefs.texteditmode = single;
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::DimContinueModeChanged(inherit) => {
                self.prefs.dimension_continue_mode = i16::from(inherit);
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::QdimSnapPriorityChanged(priority) => {
                self.prefs.quick_dimension_snap_priority = priority.min(1);
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::AnnoAutoScaleChanged(mode) => {
                self.anno_scale.annotation_auto_scale = if mode == 0 {
                    -self.anno_scale.annotation_auto_scale.abs().max(1)
                } else {
                    mode.clamp(1, 4)
                };
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::PolarIncrementChanged(deg) => {
                if deg.is_finite() && deg > 0.0 {
                    self.prefs.polar_increment_deg = deg;
                    self.persist_settings_if_changed();
                }
                Task::none()
            }
            OptionsMsg::UcsIconAtOriginChanged(at_origin) => {
                self.prefs.ucs_icon_at_origin = at_origin;
                let i = self.active_tab;
                self.tabs[i]
                    .scene
                    .session.set_active_vport_ucs_icon(self.prefs.show_ucs_icon, at_origin);
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::IsolinesChanged(value) => {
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
            #[cfg(target_arch = "wasm32")]
            OptionsMsg::ChooseFolder(_) | OptionsMsg::FolderChosen(..) => Task::none(),
            #[cfg(not(target_arch = "wasm32"))]
            OptionsMsg::ChooseFolder(folder) => Task::perform(
                async {
                    rfd::AsyncFileDialog::new()
                        .pick_folder()
                        .await
                        .map(|handle| crate::sys::handle_path(&handle))
                },
                move |picked| match picked {
                    Some(path) => Message::Options(OptionsMsg::FolderChosen(folder, Some(path))),
                    None => Message::Noop,
                },
            ),
            #[cfg(not(target_arch = "wasm32"))]
            OptionsMsg::FolderChosen(folder, path) => {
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
                    MovableFolder::Support => {
                        self.prefs.support_folder = shown;
                        crate::io::font_repo::set_support_folder(path)
                    }
                }
                self.save_config();
                Task::none()
            }
            OptionsMsg::PickDragModeChanged(mode) => {
                self.pick_drag_mode = mode;
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::ScalePickModeChanged(mode) => {
                self.prefs.scale_pick_mode = mode;
                crate::modules::draw::defaults::set_scale_pick_mode(mode);
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::PickAutoBitToggled(bit, checked) => {
                self.prefs.pick_auto = (self.prefs.pick_auto & !bit) | if checked { bit } else { 0 };
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::PickFirstToggled(enabled) => {
                self.set_pick_first(enabled);
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::RestoreSelectionVisualDefaults => {
                self.theme.model_space.selection_area = true;
                self.theme.model_space.selection_opacity = 12;
                self.theme.model_space.selection_window_color = 0;
                self.theme.model_space.selection_crossing_color = 0;
                self.theme.model_space.selection_highlight_color = 0;
                self.theme.model_space.selection_effect = true;
                self.theme.model_space.selection_preview = 3;
                self.theme.model_space.selection_preview_limit = 20_000;
                self.theme.model_space.grip_size = 5;
                self.theme.model_space.grip_color = 0;
                self.theme.model_space.grip_hot = 0;
                self.theme.model_space.grip_hover = 0;
                // The button restores the *visual* defaults, which is why the
                // grip limit is here and PICKADD / PICKDRAG are not — those are
                // how selection behaves, not how it looks.
                self.prefs.grip_object_limit = crate::app::settings::DEFAULT_GRIP_OBJECT_LIMIT;
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::FileAssocChanged(enabled) => {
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
            OptionsMsg::ShowConstraintValuesChanged(enabled) => {
                self.prefs.show_constraint_values = enabled;
                self.persist_settings_if_changed();
                // The no-selection Properties page caches this flag in its
                // On/Off row; rebuild it so the button shows the new state
                // and its next press sends the opposite value.
                self.refresh_properties();
                Task::none()
            }
            OptionsMsg::LanguageChanged(language) => {
                if self.language == language {
                    return Task::none();
                }
                match crate::i18n::set_language(language) {
                    Ok(()) => {
                        self.language = language;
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
    }
}
