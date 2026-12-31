//! The Open and Save page: save format, file types, automatic save and backups.

use super::*;

/// What opens and saves, and what the Start page lists.
pub(super) fn open_files<'a>(
    default_save_format: &'static str,
    save_format_plugin: Option<&'a str>,
    file_assoc_enabled: bool,
    show_constraint_values: bool,
    prefs: &AppPrefs,
) -> Section<'a> {
    Section::new(
        crate::t!("Files"),
        vec![
            Setting::new(
                crate::tr!("options", "default-save-format-label"),
                crate::ui::dropdown_list::pick_list(
                    Some(default_save_format),
                    crate::io::drawing_save_formats(),
                    |value| value.to_string(),
                ).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
                .on_select(|format: &str| {
                    Message::Options(OptionsMsg::DefaultSaveFormatChanged(format.to_string()))
                })
                .width(CONTROL_WIDTH),
            )
            .desc(match save_format_plugin {
                Some(plugin) => crate::tr!("options", "default-save-format-plugin", plugin = plugin),
                None => crate::tr!("options", "default-save-format-help"),
            }),
            Setting::new(
                crate::t!("Open .dwg and .dxf files with Open CAD Studio"),
                switch(file_assoc_enabled).on_toggle(|v0| Message::Options(OptionsMsg::FileAssocChanged(v0))),
            )
            .desc(crate::t!(
                "Also installs the application and file-type icons the desktop shows."
            )),
            Setting::new(
                crate::t!(
                    "Show values and parameter names on constraint markers"
                ),
                switch(show_constraint_values)
                    .on_toggle(|v0| Message::Options(OptionsMsg::ShowConstraintValuesChanged(v0))),
            )
            .desc(crate::t!(
                "On by default. Turn off to show just the constraint glyph in the viewport — \
                         enough to see that a constraint is present — without the driven value or named \
                         parameter text covering nearby geometry."
            )),
            Setting::new(
                crate::tr!("options", "app-menu-recent"),
                switch(prefs.app_menu_recent)
                    .on_toggle(|v0| Message::Options(OptionsMsg::AppMenuRecentChanged(v0))),
            ),
            Setting::new(
                crate::tr!("options", "start-recent"),
                switch(prefs.start_recent)
                    .on_toggle(|v0| Message::Options(OptionsMsg::StartRecentChanged(v0))),
            ),
            Setting::new(
                crate::tr!("options", "start-recent-centre"),
                switch(prefs.start_recent_centre).on_toggle(|v0| {
                    Message::Options(OptionsMsg::StartRecentCentreChanged(v0))
                }),
            ),
            Setting::new(
                crate::tr!("options", "start-tutorials"),
                switch(prefs.start_tutorials)
                    .on_toggle(|v0| Message::Options(OptionsMsg::StartTutorialsChanged(v0))),
            ),
            Setting::new(
                crate::tr!("options", "start-discussions"),
                switch(prefs.start_discussions).on_toggle(|v0| {
                    Message::Options(OptionsMsg::StartDiscussionsChanged(v0))
                }),
            ),
        ],
    )
    .restores(OptionsSection::OpenFiles)
}

/// Automatic save, backups, missing fonts and transmittals.
pub(super) fn file_safety<'a>(prefs: &AppPrefs) -> Section<'a> {
    let transmittal_layout_options = vec![
        Labelled {
            value: crate::io::transmit::TransmittalLayout::Preserve,
            label: crate::tr!("options", "transmittal-layout-preserve"),
        },
        Labelled {
            value: crate::io::transmit::TransmittalLayout::Structured,
            label: crate::tr!("options", "transmittal-layout-structured"),
        },
        Labelled {
            value: crate::io::transmit::TransmittalLayout::Flat,
            label: crate::tr!("options", "transmittal-layout-flat"),
        },
    ];
    let selected_transmittal_layout = transmittal_layout_options
        .iter()
        .find(|choice| choice.value == prefs.transmittal_layout)
        .cloned();
    Section::new(
        crate::t!("File Safety"),
        vec![
            Setting::new(
                crate::t!("Automatic save"),
                slider_value(
                    slider(
                        0..=120,
                        prefs.savetime_min.clamp(0, 120),
                        |v0| Message::Save(SaveMsg::TimeChanged(v0))
                    ).style(crate::ui::style::panel_look::slider_style)
                    .step(1),
                    if prefs.savetime_min <= 0 {
                        crate::t!("Off").into_owned()
                    } else {
                        format!("{} min", prefs.savetime_min)
                    },
                ),
            )
            .var("SAVETIME")
            .desc(crate::t!(
                "Minutes between recovery saves to a .sv$ file; 0 turns it off (SAVETIME)."
            )),
            Setting::new(
                crate::t!(
                    "Keep a .bak copy when overwriting a drawing (ISAVEBAK)"
                ),
                switch(prefs.backup_on_save)
                    .on_toggle(|v0| Message::Options(OptionsMsg::BackupOnSaveChanged(v0))),
            )
            .var("ISAVEBAK"),
            Setting::new(
                crate::t!("Missing fonts"),
                switch(prefs.check_missing_fonts)
                    .on_toggle(|v0| Message::Options(OptionsMsg::CheckMissingFontsChanged(v0))),
            ),
            Setting::new(
                crate::tr!("options", "transmittal-layout-label"),
                crate::ui::dropdown_list::pick_list(
                    selected_transmittal_layout,
                    transmittal_layout_options,
                    |choice: &Labelled<crate::io::transmit::TransmittalLayout>| choice.label.clone(),
                ).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
                .on_select(|choice: Labelled<crate::io::transmit::TransmittalLayout>| {
                    Message::Options(OptionsMsg::TransmittalLayoutChanged(choice.value))
                })
                .width(CONTROL_WIDTH),
            )
            .desc(crate::tr!("options", "transmittal-layout-help")),
        ],
    )
    .restores(OptionsSection::FileSafety)
}
