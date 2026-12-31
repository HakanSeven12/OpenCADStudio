//! The General page: language, applications and plotting.

use super::*;

/// The language of the interface.
pub(super) fn language<'a>(language: crate::i18n::Language) -> Section<'a> {
    let language_options = crate::i18n::Language::ALL
        .into_iter()
        .map(|value| Labelled {
            label: value.label(),
            value,
        })
        .collect::<Vec<_>>();
    let selected_language = language_options
        .iter()
        .find(|choice| choice.value == language)
        .cloned();
    Section::new(
        crate::tr!("options", "language-section"),
        vec![Setting::new(
            crate::tr!("options", "language-label"),
            crate::ui::dropdown_list::pick_list(
                selected_language,
                language_options,
                |choice| choice.label.clone(),
            ).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
            .on_select(|choice| Message::Options(OptionsMsg::LanguageChanged(choice.value)))
            .width(CONTROL_WIDTH),
        )],
    )
    .restores(OptionsSection::Language)
}

/// Plugins, updates and the interface editor.
pub(super) fn applications<'a>(prefs: &AppPrefs) -> Section<'a> {
    Section::new(
        crate::t!("Applications"),
        vec![
            Setting::new(
                crate::t!("Plugins"),
                row_button(
                    crate::t!("Plugins…"),
                    Some(Message::Plugin(PluginMsg::ManagerOpen)),
                ),
            )
            .desc(crate::t!("Installed plugins and their sources")),
            Setting::new(
                crate::t!("Check for updates at startup"),
                switch(prefs.check_updates_at_startup).on_toggle(|v0| {
                    Message::Options(OptionsMsg::CheckUpdatesAtStartupChanged(v0))
                }),
            ),
            Setting::new(
                crate::t!("Install updates automatically"),
                switch(prefs.install_updates_automatically).on_toggle(|v0| {
                    Message::Options(OptionsMsg::InstallUpdatesAutomaticallyChanged(v0))
                }),
            )
            .desc(crate::t!(
                "A newer release is put in place and opens at the next start"
            )),
            Setting::new(
                crate::t!("Customize User Interface"),
                row_button(
                    crate::t!("Customize User Interface…"),
                    Some(Message::Ribbon(RibbonMsg::CustomizeOpen)),
                ),
            )
            .desc(crate::t!(
                "Ribbon panels, your commands, keyboard shortcuts and command aliases"
            )),
        ],
    )
    .restores(OptionsSection::Applications)
}

/// The page setup.
pub(super) fn plotting<'a>(prefs: &AppPrefs) -> Section<'a> {
    Section::new(
        crate::t!("Plotting"),
        vec![
            Setting::new(
                crate::t!("Plot and page setup"),
                row_button(
                    crate::t!("Plot and Page Setup…"),
                    Some(Message::Plot(PlotMsg::DialogOpen)),
                ),
            )
            .desc(crate::t!("Plot device, paper, scale and plot styles")),
            Setting::new(
                crate::t!("Show the page setup for new layouts"),
                switch(prefs.page_setup_on_new_layout).on_toggle(|v0| {
                    Message::Options(OptionsMsg::PageSetupOnNewLayoutChanged(v0))
                }),
            ),
        ],
    )
    .restores(OptionsSection::Plotting)
}

/// Settings written to a file and read from one.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn settings_file<'a>() -> Section<'a> {
    Section::new(
        crate::tr!("options", "settings-file"),
        vec![Setting::new(
            crate::tr!("options", "settings-file-label"),
            row![
                row_button(
                    crate::tr!("options", "settings-export"),
                    Some(Message::Options(OptionsMsg::ExportSettings)),
                ),
                row_button(
                    crate::t!("Import…"),
                    Some(Message::Options(OptionsMsg::ImportSettings)),
                ),
            ]
            .spacing(6),
        )
        .desc(crate::tr!("options", "settings-file-help"))],
    )
}
