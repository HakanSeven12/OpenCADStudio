//! The program-wide dialogs: titles and contents.

use super::{automatic_flow, sized_flow};
use crate::app::{Message, ModalKind as K, OpenCADStudio};
#[cfg(target_arch = "wasm32")]
use iced::widget::container;
use iced::widget::Space;
use iced::Element;

impl OpenCADStudio {
    /// Title of the program-wide dialog `kind`.
    pub(super) fn program_dialog_title(&self, kind: K) -> String {
        match kind {
            K::About => crate::tr!("modal", "about"),
            K::XrefHelp => crate::t!("Reference Manager Help").into_owned(),
            K::Options => crate::tr!("action", "options"),
            K::DraftingSettings => crate::t!("Drafting Settings").into_owned(),
            K::AutoConstrainSettings => crate::t!("Constraint Settings").into_owned(),
            K::PluginManager => crate::tr!("modal", "plugin-manager"),
            K::PluginDialog => self
                .plugins.plugin_dialog_state
                .as_ref()
                .map(|s| s.title())
                .unwrap_or_else(|| "Plugin Dialog".to_string()),
            K::Cui => crate::tr!("cui", "title"),
            _ => String::new(),
        }
    }

    /// Content of the program-wide dialog `kind`, `None` when it has nothing to show.
    pub(super) fn program_dialog_content<'s>(
        &'s self,
        kind: K,
        ex: iced::Vector,
    ) -> Option<Element<'s, Message>> {
        Some(match kind {
            K::About => {
                automatic_flow(ex, |sizing| {
                    crate::ui::window::about::view_window(sizing, &crate::BUILD_INFO)
                })
            }
            K::XrefHelp => {
                automatic_flow(ex, crate::ui::window::xref_help::view_window)
            }
            K::Options => self.options_dialog_content(ex),
            K::DraftingSettings => {
                let state = self.drafting_settings.drafting_settings_state.as_ref();
                let dirty = self.drafting_settings_dirty();
                let confirm = self.drafting_settings.drafting_settings_close_confirm;
                sized_flow(ex, 1000, 600, |flow| {
                    if let Some(state) = state {
                        crate::ui::window::drafting_settings::view_window(
                            state, dirty, confirm, flow,
                        )
                    } else {
                        iced::widget::Space::new().into()
                    }
                })
            }
            K::AutoConstrainSettings => sized_flow(ex, 620, 610, |flow| {
                crate::ui::window::auto_constrain_settings::view_window(
                    &self.prefs.auto_constrain,
                    self.auto_constrain.auto_constrain_selected_row,
                    &self.auto_constrain.auto_constrain_distance_input,
                    &self.auto_constrain.auto_constrain_angle_input,
                    flow,
                )
            }),
            K::PluginManager => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    sized_flow(ex, 940, 600, |flow| {
                        crate::ui::window::plugin_manager::view_window(
                            &self.plugin_ui.disabled_plugins,
                            &self.plugin_ui.external_plugins,
                            &self.plugin_ui.loaded_plugin_ids,
                            &self.plugins.plugin_load_errors,
                            self.plugin_market(),
                            &self.theme.active_theme,
                            flow,
                        )
                    })
                }
                #[cfg(target_arch = "wasm32")]
                {
                    automatic_flow(ex, |flow| {
                        container(crate::ui::window::plugin_manager::view_web_notice())
                            .width(flow.width)
                            .height(flow.height)
                            .into()
                    })
                }
            }
            K::PluginDialog => {
                let state = self.plugins.plugin_dialog_state.as_ref()?;
                automatic_flow(ex, |flow| state.view_sized(flow))
            }
            K::Cui => {
                use crate::ui::window::cui_editor::{view_window, HEIGHT, WIDTH};
                // Its size is fixed: an empty box measures it, where a copy
                // of the window would make every one of its rows twice.
                crate::ui::modal::intrinsic_with_min(
                    Space::new().width(WIDTH).height(HEIGHT),
                    view_window(self.cui_ctx()?),
                    iced::Size::new(WIDTH, HEIGHT),
                    ex,
                    iced::Size::new(WIDTH, 0.0),
                )
            }
            _ => return None,
        })
    }

    /// Dialog content: Options.
    fn options_dialog_content<'s>(&'s self, ex: iced::Vector) -> Element<'s, Message> {
        let dirty = self.options_dirty();
        let (default_save_format, save_format_plugin) = self.new_drawing_format();
        let restore_confirm = self.options_dialog.options_restore_confirm;
        sized_flow(ex, 1100, 760, |flow| {
            crate::ui::window::options::view_window(
                crate::ui::window::options::OptionsValues {
                    default_save_format,
                    save_format_plugin,
                    file_assoc_enabled: self.prefs.file_assoc_enabled,
                    show_constraint_values: self.prefs.show_constraint_values,
                    ui_theme: &self.theme.ui_theme,
                    theme_color_inputs: &self.theme.theme_color_inputs,
                    language: self.prefs.language,
                    active_tab: self.prefs.options_tab,
                    search: &self.options_dialog.search,
                    cursor_size: self.prefs.cursor_size,
                    selection: crate::ui::window::options::SelectionPrefs {
                        pick_box: self.prefs.pick_box,
                        aperture: self.snapper.osnap_radius_px.round() as i32,
                        pick_add: self.prefs.pick_add,
                        pick_drag_mode: self.pick_drag_mode,
                        scale_pick_mode: crate::modules::draw::defaults::get_scale_pick_mode(),
                        pick_auto: self.prefs.pick_auto,
                        pick_first: self.prefs.pick_first,
                        grip_object_limit: self.prefs.grip_object_limit,
                        selection_cycling: self.selection_ui.selection_cycling > 0,
                        rollover: crate::ui::window::options::RolloverPrefs {
                            on: self.prefs.rollover_tips,
                            opacity: self.prefs.rollover_opacity,
                            selection_set: self.prefs.rollover_selection_set,
                            params: self.prefs.rollover_params,
                        },
                    },
                    prefs: self.options_app_prefs(),
                    snap_angle_input: &self.snap_ui.snap_angle_input,
                    zoom_factor_input: &self.options_dialog.zoom_factor_input,
                    drawing_prefs: self.options_drawing_prefs(),
                    folders: self.options_folders(),
                    qnew_template: &self.prefs.qnew_template,
                    review_note_name: &self.prefs.review_note_name,
                    cursor_type: self.prefs.cursor_type,
                    marker_colors: crate::ui::window::options::MarkerColors {
                        crosshair_color: self.prefs.crosshair_color,
                        crosshair_color_input: &self.options_dialog.crosshair_color_input,
                        snap_marker_color: self.prefs.snap_marker_color,
                        snap_marker_color_input: &self.snap_ui.snap_marker_color_input,
                        command_text_color: self.prefs.command_text_color,
                        command_text_color_input: &self.command_line_ui.command_text_color_input,
                    },
                    lineweight_display_scale: self.prefs.lineweight_display_scale,
                    lineweight_display: self.tabs
                        .get(self.active_tab)
                        .is_some_and(|t| t.scene.session.document.header.lineweight_display),
                    line_smoothing: self.prefs.line_smoothing,
                    lineweights_always: self.prefs.lineweights_always,
                    model_space: &self.theme.model_space,
                    model_bg_input: &self.theme.model_bg_input,
                    paper_bg_input: &self.theme.paper_bg_input,
                    desk_bg_input: &self.theme.desk_bg_input,
                    dirty,
                    restore_confirm,
                },
                crate::ui::window::options::spacemouse::view(
                    self.prefs.spacemouse,
                    self.space_mouse.spacemouse.status(),
                    self.space_mouse.spacemouse_paused,
                    self.space_mouse.spacemouse_details,
                    self.plan_locked(self.active_tab),
                ),
                {
                    #[cfg(not(target_arch = "wasm32"))]
                    let page = crate::ui::window::options::graphics::view(
                        self.gpu.graphics_prefs,
                        crate::gpu_backend::active_gpu(),
                    );
                    #[cfg(target_arch = "wasm32")]
                    let page = Vec::new();
                    page
                },
                flow,
            )
        })
    }

    /// The application settings Options shows.
    fn options_app_prefs(&self) -> crate::ui::window::options::AppPrefs {
        crate::ui::window::options::AppPrefs {
            savetime_min: self.prefs.savetime_min,
            backup_on_save: self.prefs.backup_on_save,
            check_missing_fonts: self.prefs.check_missing_fonts,
            check_updates_at_startup: self.prefs.check_updates_at_startup,
            remember_window: self.prefs.remember_window,
            install_updates_automatically: self
                .prefs
                .install_updates_automatically,
            app_menu_recent: self.prefs.app_menu_recent,
            start_recent: self.prefs.start_recent,
            start_recent_centre: self.prefs.start_recent_centre,
            start_tutorials: self.prefs.start_tutorials,
            start_discussions: self.prefs.start_discussions,
            transmittal_layout: self.prefs.transmittal_layout,
            page_setup_on_new_layout: self.plot_ui.plot_dialog.page_setup_on_new_layout,
            textfill: self.prefs.textfill,
            cliprompt_lines: self.prefs.cliprompt_lines,
            commandline_fade_ms: self.prefs.commandline_fade_ms,
            xref_fade: self.ribbon.xref_fade,
            autocomplete: self.prefs.autocomplete,
            command_descriptions: self.prefs.command_descriptions,
            suggestions_at_command_line: self.prefs.suggestions_at_command_line,
            suggestion_kinds_hidden: self.prefs.suggestion_kinds_hidden,
            command_line_follow_active_tab: self.prefs.command_line_follow_active_tab,
            command_line_opacity: self.command_line.opacity_percent(),
            command_line_font: self.command_line.font_family().to_owned(),
            command_line_font_size: self.command_line.font_size(),
            show_menu_bar: self.prefs.show_menu_bar,
            menu_bar_position: self.prefs.menu_bar_position,
            show_ribbon: !self.prefs.ribbon_closed,
            qat_position: self.ribbon.layout().qat_position,
            show_status_bar: !self.prefs.status_bar_hidden,
            ribbon_centered: self.ribbon.layout().centered,
            ribbon_wheel_tabs: self.ribbon.layout().wheel_switches_tabs,
            animated_tips: self.ribbon.layout().animated_tips,
            hatch_associative: self.prefs.hatch_associative,
            insunits_def_source: self.prefs.insunits_def_source,
            insunits_def_target: self.prefs.insunits_def_target,
            zoom_wheel_reversed: self.prefs.zoom_wheel_reversed,
            plan_lock: self.prefs.plan_lock,
            allow_all_servers: self.prefs.allow_all_servers,
            trusted_servers: self.prefs.trusted_servers.clone(),
            server_input: self.options_dialog.server_input.clone(),
            navigation_style: self.prefs.navigation_style,
            touchpad_pan: self.prefs.touchpad_pan,
            keypad_decimal_point: self.prefs.keypad_decimal_point,
            typed_numbers: self.prefs.typed_numbers,
            ui_scale_percent: self.prefs.ui_scale_percent,
            zoom_factor: self.prefs.zoom_factor,
            texteditmode: self.prefs.texteditmode,
            dimension_continue_mode: self.prefs.dimension_continue_mode,
            qdim_snap_priority: self.prefs.quick_dimension_snap_priority,
            annotation_auto_scale: self.anno_scale.annotation_auto_scale,
            polar_increment_deg: self.prefs.polar_increment_deg,
            autosnap_magnet: self.prefs.autosnap_magnet,
            show_viewcube: self.prefs.show_viewcube,
            viewcube_follows_ucs: self.prefs.viewcube_follows_ucs,
            show_ucs_icon: self.prefs.show_ucs_icon,
            ucs_icon_at_origin: self.prefs.ucs_icon_at_origin,
            right_click_mode: self.prefs.right_click_mode,
            right_click_hold_ms: self.prefs.right_click_hold_ms,
            context_submenus_beside: self.prefs.context_submenus_beside,
            // Quad display options (docs/quad-menu.md §3.7);
            // wired in update/context_menu.rs.
            quad_on: self.prefs.quad,
            quad_on_hover: self.prefs.quad_on_hover,
            quad_on_select: self.prefs.quad_on_select,
            quad_on_right_click: self.prefs.quad_on_right_click,
            quad_suppress_hover_when_selection: self
                .prefs.quad_suppress_hover_when_selection,
            quad_width: self.prefs.quad_width,
            quad_command_launch: self.prefs.quad_command_launch,
            quad_hover_delay_ms: self.prefs.quad_hover_delay_ms,
        }
    }

    /// The settings of the current drawing Options shows.
    fn options_drawing_prefs(&self) -> crate::ui::window::options::DrawingPrefs {
        let header = self
            .tabs
            .get(self.active_tab)
            .map(|tab| &tab.scene.session.document.header);
        crate::ui::window::options::DrawingPrefs {
            available: header.is_some(),
            isolines: header.map_or(4, |h| h.isolines),
            display_silhouette: header.is_some_and(|h| h.display_silhouette),
            surface_u: header.map_or(6, |h| h.surface_u_density),
            surface_v: header.map_or(6, |h| h.surface_v_density),
            surface_type: header.map_or(6, |h| h.surface_type),
            record_solid_history: header
                .is_some_and(|h| h.record_solid_history),
            show_solid_history: header.map_or(1, |h| h.show_solid_history),
        }
    }

    /// The program's folders, as Options lists them.
    fn options_folders(&self) -> crate::ui::window::options::Folders {
        #[cfg(not(target_arch = "wasm32"))]
        {
            crate::ui::window::options::Folders {
                config: crate::config::config_dir()
                    .map(|p| p.display().to_string()),
                plot_styles: crate::io::plot_style::plot_styles_dir()
                    .ok()
                    .map(|p| p.display().to_string()),
                plugins: crate::plugin::external::plugins_dir()
                    .map(|p| p.display().to_string()),
                autosave: Some(self.save_file_folder().display().to_string()),
                fonts: crate::io::font_repo::fonts_dir()
                    .map(|p| p.display().to_string()),
                color_books: crate::ui::color_select::book::folder()
                    .map(|p| p.display().to_string()),
                fonts_moved: crate::io::font_repo::fonts_folder().is_some(),
                plot_styles_moved: crate::io::plot_style::plot_styles_folder()
                    .is_some(),
                support: crate::io::font_repo::support_folders()
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect(),
                templates: crate::config::templates_dir()
                    .map(|p| p.display().to_string()),
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            crate::ui::window::options::Folders::default()
        }
    }
}
