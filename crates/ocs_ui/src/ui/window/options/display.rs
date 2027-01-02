//! The Display page: theme, canvas colours, crosshair, lineweights and the
//! command line.

use super::*;

/// The theme and its colours, and the size of the interface.
pub(super) fn theme<'a>(
    ui_theme: &'a UiThemeConfig,
    theme_color_inputs: &'a [String; 6],
    prefs: &AppPrefs,
) -> Section<'a> {
    let theme_options = crate::ui::prefs::all_themes()
        .iter()
        .map(ToString::to_string)
        .chain(std::iter::once("Custom".to_string()))
        .map(|value| Labelled {
            label: match value.as_str() {
                "Light" => crate::t!("Light").into_owned(),
                "Dark" => crate::t!("Dark").into_owned(),
                "Custom" => crate::t!("Custom").into_owned(),
                _ => value.clone(),
            },
            value,
        })
        .collect::<Vec<_>>();
    let selected_theme = theme_options
        .iter()
        .find(|choice| choice.value == ui_theme.name)
        .cloned();
    let palette = ui_theme.palette.to_iced();
    let colors = [
        (
            crate::tr!("options", "color-background"),
            palette.background,
        ),
        (crate::tr!("options", "color-text"), palette.text),
        (crate::tr!("options", "color-primary"), palette.primary),
        (crate::tr!("options", "color-success"), palette.success),
        (crate::tr!("options", "color-warning"), palette.warning),
        (crate::tr!("options", "color-danger"), palette.danger),
    ];
    let mut theme_rows = vec![Setting::new(
        crate::tr!("options", "theme-label"),
        crate::ui::dropdown_list::pick_list(selected_theme, theme_options, |choice| {
            choice.label.clone()
        }).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
        .on_select(|choice| Message::Options(OptionsMsg::ThemeChanged(choice.value)))
        .width(CONTROL_WIDTH),
    )
    .desc(crate::tr!("options", "theme-help"))];
    for (index, (label, color)) in colors.into_iter().enumerate() {
        let [r, g, bl, _] = color.into_rgba8();
        let swatch = color_swatch(crate::ui::messages::UiColor::Theme(index), [r, g, bl]);
        theme_rows.push(Setting::new(
            label,
            color_control(
                swatch,
                text_input("#RRGGBB", theme_color_inputs[index].as_str()).style(crate::ui::style::panel_look::input_style).size(13).padding([6, 10]).on_input(
                    move |value| Message::Options(OptionsMsg::ThemeColorChanged(index, value)),
                ),
            ),
        ));
    }
    theme_rows.push(Setting::new(
        crate::tr!("options", "exact-icon-colors"),
        switch(ui_theme.exact_icon_colors)
            .on_toggle(|on| Message::Options(OptionsMsg::ExactIconColorsChanged(on))),
    ));
    // A list, not a slider: the dialog rescales under the cursor as the
    // value changes, which would drag a slider along with it.
    theme_rows.push(Setting::new(
        crate::t!("Interface scale"),
        crate::ui::dropdown_list::pick_list(
            Some(format!("{}%", prefs.ui_scale_percent)),
            (75u16..=200)
                .step_by(5)
                .map(|p| format!("{p}%"))
                .collect::<Vec<_>>(),
            |label: &String| label.clone(),
        ).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
        .on_select(|label: String| {
            Message::Options(OptionsMsg::UiScaleChanged(
                label.trim_end_matches('%').parse().unwrap_or(100),
            ))
        })
        .width(CONTROL_WIDTH),
    ));
    Section::new(crate::tr!("options", "theme-section"), theme_rows).restores(OptionsSection::Theme)
}

/// The colours of the canvas and its grid.
pub(super) fn model_space<'a>(
    model_space: &'a crate::ui::prefs::ModelSpaceThemeConfig,
    model_bg_input: &'a str,
    paper_bg_input: &'a str,
    desk_bg_input: &'a str,
) -> Section<'a> {
    let model_bg_rgb = model_space
        .custom_bg
        .unwrap_or(crate::ui::prefs::CLASSIC_CAD_DARK_BG);
    let paper_bg_rgb = model_space
        .custom_paper_bg
        .unwrap_or(crate::ui::prefs::DEFAULT_PAPER_BG);
    let desk_bg_rgb = model_space
        .custom_desk_bg
        .unwrap_or(crate::ui::prefs::DEFAULT_DESK_BG);
    let mode_options = crate::ui::prefs::ModelSpaceMode::ALL
        .into_iter()
        .map(|value| Labelled {
            label: crate::t!(value.label()).into_owned(),
            value,
        })
        .collect::<Vec<_>>();
    let selected_mode = mode_options
        .iter()
        .find(|choice| choice.value == model_space.mode)
        .cloned();
    let mut model_rows = vec![Setting::new(
        crate::t!("Canvas mode"),
        crate::ui::dropdown_list::pick_list(selected_mode, mode_options, |choice| choice
            .label
            .clone(),).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
        .on_select(|choice| Message::Options(OptionsMsg::ModelSpaceModeChanged(choice.value)))
        .width(CONTROL_WIDTH),
    )
    .desc(match model_space.mode {
        crate::ui::prefs::ModelSpaceMode::MatchTheme => {
            crate::t!("Canvas background, grid, and default line colors automatically adapt to the active theme.")
        }
        crate::ui::prefs::ModelSpaceMode::ClassicDark => {
            crate::t!("Model space canvas remains locked to classic CAD dark charcoal (#212830).")
        }
        crate::ui::prefs::ModelSpaceMode::Custom => {
            crate::t!("Custom background colors set above are applied to Model and Paper space.")
        }
    })];
    if model_space.mode == crate::ui::prefs::ModelSpaceMode::Custom {
        model_rows.push(Setting::new(
            crate::t!("Model background"),
            color_control(
                color_swatch(crate::ui::messages::UiColor::ModelBackground, model_bg_rgb),
                text_input("#RRGGBB", model_bg_input).style(crate::ui::style::panel_look::input_style).size(13).padding([6, 10])
                    .on_input(|v0| Message::Options(OptionsMsg::ModelSpaceBgChanged(v0))),
            ),
        ));
    }
    model_rows.push(Setting::new(
        crate::t!("Paper background"),
        color_control(
            color_swatch(crate::ui::messages::UiColor::PaperBackground, paper_bg_rgb),
            text_input("#RRGGBB", paper_bg_input).style(crate::ui::style::panel_look::input_style).size(13).padding([6, 10])
                .on_input(|v0| Message::Options(OptionsMsg::PaperSpaceBgChanged(v0))),
        ),
    ));
    model_rows.push(Setting::new(
        crate::t!("Desk surround"),
        color_control(
            color_swatch(crate::ui::messages::UiColor::DeskBackground, desk_bg_rgb),
            text_input("#RRGGBB", desk_bg_input).style(crate::ui::style::panel_look::input_style).size(13).padding([6, 10])
                .on_input(|v0| Message::Options(OptionsMsg::DeskSpaceBgChanged(v0))),
        ),
    ));
    model_rows.push(Setting::new(
        crate::t!("Grid opacity"),
        slider_value(
            slider(5..=100, model_space.grid_opacity.clamp(5, 100), |v0| {
                Message::Options(OptionsMsg::GridOpacityChanged(v0))
            }).style(crate::ui::style::panel_look::slider_style)
            .step(1),
            format!("{}%", model_space.grid_opacity.clamp(5, 100)),
        ),
    ));
    let major_opacity = model_space.resolve_grid_major_opacity();
    model_rows.push(Setting::new(
        crate::t!("Major grid line opacity"),
        slider_value(
            slider(5..=100, major_opacity, |v0| {
                Message::Options(OptionsMsg::GridMajorOpacityChanged(v0))
            }).style(crate::ui::style::panel_look::slider_style)
            .step(1),
            format!("{major_opacity}%"),
        ),
    ));
    let axis_opacity = model_space.grid_axis_opacity.clamp(5, 100);
    model_rows.push(Setting::new(
        crate::t!("Grid axis line opacity"),
        slider_value(
            slider(5..=100, axis_opacity, |v0| {
                Message::Options(OptionsMsg::GridAxisOpacityChanged(v0))
            }).style(crate::ui::style::panel_look::slider_style)
            .step(1),
            format!("{axis_opacity}%"),
        ),
    ));
    Section::new(crate::t!("Model Space Appearance"), model_rows).restores(OptionsSection::ModelSpace)
}

/// The crosshair, the snap marker and the command line text.
pub(super) fn crosshair<'a>(
    cursor_size: i32,
    cursor_type: CursorType,
    colors: &MarkerColors<'a>,
) -> Section<'a> {
    let MarkerColors {
        crosshair_color,
        crosshair_color_input,
        snap_marker_color,
        snap_marker_color_input,
        command_text_color,
        command_text_color_input,
    } = *colors;
    let cursor_options = CursorType::ALL
        .into_iter()
        .map(|value: CursorType| Labelled {
            label: crate::t!(value.label()).into_owned(),
            value,
        })
        .collect::<Vec<_>>();
    let selected_cursor = cursor_options
        .iter()
        .find(|choice| choice.value == cursor_type)
        .cloned();
    let crosshair_swatch = color_swatch(
        crate::ui::messages::UiColor::Crosshair,
        crosshair_color.unwrap_or([255, 255, 255]),
    );
    let command_swatch = color_swatch(
        crate::ui::messages::UiColor::CommandText,
        command_text_color.unwrap_or([220, 220, 220]),
    );
    let snap_swatch = color_swatch(
        crate::ui::messages::UiColor::SnapMarker,
        snap_marker_color.unwrap_or([255, 230, 26]),
    );
    Section::new(
        crate::t!("Crosshair"),
        vec![
            Setting::new(
                crate::t!("Crosshair size"),
                slider_value(
                    slider(1..=100, cursor_size.clamp(1, 100), |v0| {
                        Message::Options(OptionsMsg::CursorSizeChanged(v0))
                    }).style(crate::ui::style::panel_look::slider_style)
                    .step(1),
                    format!("{}%", cursor_size.clamp(1, 100)),
                ),
            )
            .var("CURSORSIZE"),
            Setting::new(
                crate::t!("Cursor type"),
                crate::ui::dropdown_list::pick_list(
                    selected_cursor,
                    cursor_options,
                    |choice| choice.label.clone(),
                ).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
                .on_select(|choice| Message::Options(OptionsMsg::CursorTypeChanged(choice.value)))
                .width(CONTROL_WIDTH),
            ),
            Setting::new(
                crate::t!("Crosshair color"),
                color_control(
                    crosshair_swatch,
                    text_input(crate::t!("#RRGGBB or blank").as_ref(), crosshair_color_input).style(crate::ui::style::panel_look::input_style).size(13).padding([6, 10])
                        .on_input(|v0| Message::Options(OptionsMsg::CrosshairColorChanged(v0))),
                ),
            ),
            Setting::new(
                crate::t!("Snap marker color"),
                color_control(
                    snap_swatch,
                    text_input(crate::t!("#RRGGBB or blank").as_ref(), snap_marker_color_input).style(crate::ui::style::panel_look::input_style).size(13).padding([6, 10])
                        .on_input(|v0| Message::Snap(SnapMsg::MarkerColorChanged(v0))),
                ),
            ),
            Setting::new(
                crate::t!("Command line text color"),
                color_control(
                    command_swatch,
                    text_input(crate::t!("#RRGGBB or blank").as_ref(), command_text_color_input).style(crate::ui::style::panel_look::input_style).size(13).padding([6, 10])
                        .on_input(|v0| Message::Options(OptionsMsg::CommandTextColorChanged(v0))),
                ),
            ),
            Setting::note(crate::t!("Leave the color blank to keep automatic viewport contrast.")),
        ],
    )
    .restores(OptionsSection::Crosshair)
}

/// How much references fade.
pub(super) fn fade<'a>(prefs: &AppPrefs) -> Section<'a> {
    Section::new(
        crate::t!("Fade"),
        vec![Setting::new(
            crate::t!("Xref fading"),
            row![
                switch(prefs.xref_fade > 0)
                    .on_toggle(|_| Message::Xref(XrefMsg::FadeToggle)),
                slider_value(
                    slider(
                        0..=90u8,
                        prefs.xref_fade.unsigned_abs().min(90) as u8,
                        |v0| Message::Xref(XrefMsg::FadeSlide(v0)),
                    )
                    .on_release(Message::Xref(XrefMsg::FadeCommit))
                    .style(crate::ui::style::panel_look::slider_style)
                    .step(1u8),
                    format!("{}%", prefs.xref_fade.unsigned_abs().min(90)),
                ),
            ]
            .spacing(8)
            .align_y(iced::Center),
        )
        .var("XDWGFADECTL")],
    )
    .restores(OptionsSection::Fade)
}

/// How lines and filled text are drawn.
pub(super) fn lineweight<'a>(
    prefs: &AppPrefs,
    lineweight_display_scale: i32,
    lineweight_display: bool,
    line_smoothing: bool,
    lineweights_always: bool,
) -> Section<'a> {
    Section::new(
        crate::t!("Lineweight"),
        vec![
            Setting::new(
                crate::t!("Show Lineweight"),
                switch(lineweight_display)
                    .on_toggle(|_| Message::StatusBar(StatusBarMsg::ToggleLineweightDisplay)),
            )
            .var("LWDISPLAY"),
            Setting::new(
                crate::t!("Show lineweights in every drawing"),
                switch(lineweights_always)
                    .on_toggle(|on| Message::Options(OptionsMsg::LineweightsAlwaysChanged(on))),
            ),
            Setting::new(
                crate::t!("Smooth lines"),
                switch(line_smoothing).on_toggle(|on| Message::Options(OptionsMsg::LineSmoothingChanged(on))),
            )
            .var("LINESMOOTHING"),
            Setting::new(
                crate::t!("Model display scale"),
                slider_value(
                    slider(
                        25..=200,
                        lineweight_display_scale.clamp(25, 200),
                        |v0| Message::Options(OptionsMsg::LineweightDisplayScaleChanged(v0)),
                    ).style(crate::ui::style::panel_look::slider_style)
                    .step(1),
                    format!("{}%", lineweight_display_scale.clamp(25, 200)),
                ),
            )
            .desc(crate::t!("Changes the on-screen width in Model without affecting plotted output.")),
            Setting::new(
                crate::t!("Fill TrueType glyphs (TEXTFILL)"),
                switch(prefs.textfill).on_toggle(|v0| Message::Options(OptionsMsg::TextFillChanged(v0))),
            )
            .var("TEXTFILL"),
        ],
    )
    .restores(OptionsSection::Lineweight)
}

/// The parts of the window that show, and where.
pub(super) fn window_elements<'a>(prefs: &AppPrefs) -> Section<'a> {
    // Window Elements: the same choices as Interface Settings.
    use crate::ui::menu_bar::MenuBarPosition;
    use crate::ui::ribbon::QatPosition;
    let menu_bar_positions: Vec<Labelled<MenuBarPosition>> =
        [MenuBarPosition::TitleBar, MenuBarPosition::OwnRow]
            .into_iter()
            .map(|value| Labelled {
                value,
                label: crate::ui::interface_settings::menu_bar_position_label(value),
            })
            .collect();
    let selected_menu_bar_position = menu_bar_positions
        .iter()
        .find(|choice| choice.value == prefs.menu_bar_position)
        .cloned();
    let qat_positions: Vec<Labelled<QatPosition>> = [
        QatPosition::TitleBar,
        QatPosition::BeforeTabs,
        QatPosition::BelowRibbon,
    ]
    .into_iter()
    .map(|value| Labelled {
        value,
        label: crate::ui::interface_settings::qat_position_label(value),
    })
    .collect();
    let selected_qat_position = qat_positions
        .iter()
        .find(|choice| choice.value == prefs.qat_position)
        .cloned();
    Section::new(
        crate::t!("Window Elements"),
        [
            Setting::new(
                crate::t!("Show the menu bar (MENUBAR)"),
                switch(prefs.show_menu_bar).on_toggle(|v0| Message::Options(OptionsMsg::MenuBarChanged(v0))),
            )
            .var("MENUBAR"),
            Setting::new(
                crate::tr!("interface-settings", "menu-bar-position-label"),
                crate::ui::dropdown_list::pick_list(
                    selected_menu_bar_position,
                    menu_bar_positions,
                    |choice| choice.label.clone(),
                ).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
                .on_select(|choice| Message::Options(OptionsMsg::MenuBarPositionChanged(choice.value)))
                .width(CONTROL_WIDTH),
            ),
            Setting::new(
                crate::t!("Show the ribbon (RIBBON / RIBBONCLOSE)"),
                switch(prefs.show_ribbon).on_toggle(|v0| Message::Ribbon(RibbonMsg::VisibleChanged(v0))),
            )
            .var("RIBBON / RIBBONCLOSE"),
            Setting::new(
                crate::tr!("interface-settings", "qat-position-label"),
                crate::ui::dropdown_list::pick_list(
                    selected_qat_position,
                    qat_positions,
                    |choice| choice.label.clone(),
                ).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
                .on_select(|choice| Message::Options(OptionsMsg::QatPositionChanged(choice.value)))
                .width(CONTROL_WIDTH),
            ),
            Setting::new(
                crate::tr!("interface-settings", "show-status-bar"),
                switch(prefs.show_status_bar)
                    .on_toggle(|v0| Message::Options(OptionsMsg::StatusBarChanged(v0))),
            )
            .var("STATUSBAR"),
            Setting::new(
                crate::tr!("ribbon-menu", "center-ribbon"),
                switch(prefs.ribbon_centered).on_toggle(|v0| Message::Ribbon(RibbonMsg::CenteredChanged(v0))),
            ),
            Setting::new(
                crate::tr!("ribbon-menu", "wheel-switches-tabs"),
                switch(prefs.ribbon_wheel_tabs)
                    .on_toggle(|v0| Message::Ribbon(RibbonMsg::WheelTabsChanged(v0))),
            ),
            Setting::new(
                crate::tr!("ribbon-menu", "animated-tips"),
                switch(prefs.animated_tips)
                    .on_toggle(|v0| Message::Ribbon(RibbonMsg::AnimatedTipsChanged(v0))),
            ),
            #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
            Setting::new(
                crate::t!("Remember the size of the main window"),
                switch(prefs.remember_window)
                    .on_toggle(|v0| Message::Options(OptionsMsg::RememberWindowChanged(v0))),
            )
            .desc(crate::t!("Off, the program always opens maximized")),
        ]
        .into_iter()
        .collect(),
    )
    .restores(OptionsSection::WindowElements)
}

/// The command line and its list of matches.
pub(super) fn command_line<'a>(prefs: &AppPrefs) -> Section<'a> {
    // The interface font first (stored as ""), then the installed
    // families.
    let default_label = crate::t!("Interface font").into_owned();
    let mut families = vec![default_label.clone()];
    families.extend(crate::scene::text::sysfont::picker_families());
    let selected_family = if prefs.command_line_font.is_empty() {
        default_label.clone()
    } else {
        prefs.command_line_font.clone()
    };
    Section::new(
        crate::t!("Command Line"),
        vec![
            Setting::new(
                crate::t!("Prompt lines"),
                slider_value(
                    slider(
                        0..=50,
                        prefs.cliprompt_lines.clamp(0, 50),
                        |v0| Message::Options(OptionsMsg::ClipromptLinesChanged(v0)),
                    ).style(crate::ui::style::panel_look::slider_style)
                    .step(1),
                    prefs.cliprompt_lines.clamp(0, 50).to_string(),
                ),
            )
            .var("CLIPROMPTLINES")
            .desc(crate::t!(
                "Temporary prompt lines shown above the command window (CLIPROMPTLINES)."
            )),
            Setting::new(
                crate::t!("Suggest commands while typing"),
                switch(prefs.autocomplete)
                    .on_toggle(|v0| Message::Options(OptionsMsg::AutocompleteChanged(v0))),
            )
            .var("AUTOCOMPLETEMODE")
            .desc(crate::t!(
                "List the matching commands and drawing names under the command line as you type. Off, a typed command name or alias runs as typed (AUTOCOMPLETEMODE)."
            )),
            Setting::new(
                crate::t!("Kinds of matches in the list"),
                suggestion_kinds(prefs.suggestion_kinds_hidden),
            )
            .below()
            .changed(prefs.suggestion_kinds_hidden != 0)
            .desc(crate::t!(
                "The kinds the list under the command line shows. Without the commands, Enter runs what you typed."
            )),
            Setting::new(
                crate::t!("Show command descriptions"),
                switch(prefs.command_descriptions).on_toggle(|v0| {
                    Message::Options(OptionsMsg::CommandDescriptionsChanged(v0))
                }),
            )
            .var("CMDDESCRIPTIONS")
            .desc(crate::t!(
                "Show a one-line description beside each command in the list under the command line. Off, the list shows the names only (CMDDESCRIPTIONS)."
            )),
            Setting::new(
                crate::t!("List commands above the command line"),
                switch(prefs.suggestions_at_command_line).on_toggle(|v0| {
                    Message::Options(OptionsMsg::SuggestionsAtCommandLineChanged(v0))
                }),
            )
            .desc(crate::t!(
                "With dynamic prompts on, list the matching commands above the command line while it is shown, also for what is typed in the drawing. Hide the command line (Ctrl+9) to list them at the cursor. Off, they are always listed at the cursor."
            )),
            #[cfg(not(target_arch = "wasm32"))]
            Setting::new(
                crate::t!("Show command line only on active tab"),
                switch(prefs.command_line_follow_active_tab).on_toggle(|v0| {
                    Message::Options(OptionsMsg::CommandLineFollowActiveTabChanged(v0))
                }),
            )
            .desc(crate::t!(
                "Move the command line into the active detached drawing window and hide it from the main window while a detached tab is active. Off, the command line stays in the main window."
            )),
            Setting::new(
                crate::t!("History fade time"),
                slider_value(
                    slider(
                        0..=60000,
                        prefs.commandline_fade_ms.clamp(0, 60000),
                        |v0| Message::CommandLine(CommandLineMsg::FadeChanged(v0)),
                    ).style(crate::ui::style::panel_look::slider_style)
                    .step(250),
                    if prefs.commandline_fade_ms <= 0 {
                        crate::t!("Never").into_owned()
                    } else {
                        format!("{:.1} s", prefs.commandline_fade_ms as f32 / 1000.0)
                    },
                ),
            )
            .var("COMMANDLINEFADETIME")
            .desc(crate::t!(
                "How long overlay history lines stay visible; 0 means never fade (COMMANDLINEFADETIME)."
            )),
            Setting::new(
                crate::t!("Command line opacity"),
                slider_value(
                    slider(
                        20..=100,
                        prefs.command_line_opacity.clamp(20, 100),
                        |v0| Message::CommandLine(CommandLineMsg::OpacityChanged(v0)),
                    ).style(crate::ui::style::panel_look::slider_style)
                    .step(5u8),
                    format!("{}%", prefs.command_line_opacity),
                ),
            ),
            Setting::new(
                crate::t!("Command line font"),
                row![
                    crate::ui::dropdown_list::pick_list(Some(selected_family), families, |family| family.clone()).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
                        .on_select(move |family| {
                            Message::CommandLine(CommandLineMsg::FontChanged(if family == default_label {
                                String::new()
                            } else {
                                family
                            }))
                        })
                        .width(CONTROL_WIDTH - 70.0),
                    crate::ui::dropdown_list::pick_list(
                        Some(prefs.command_line_font_size),
                        (8..=24u16).collect::<Vec<_>>(),
                        |size| size.to_string(),
                    ).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
                    .on_select(|v0| Message::CommandLine(CommandLineMsg::FontSizeChanged(v0)))
                    .width(60),
                ]
                .spacing(10)
                .align_y(iced::Center),
            ),
        ],
    )
    .restores(OptionsSection::CommandLine)
}
