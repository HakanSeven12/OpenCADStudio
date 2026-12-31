//! The Drafting page: rotation, polar tracking and snap markers.

use super::*;

/// The drafting rotation and polar tracking.
pub(super) fn drafting<'a>(
    prefs: &AppPrefs,
    snap_angle_input: &'a str,
    model_space: &'a crate::ui::prefs::ModelSpaceThemeConfig,
) -> Section<'a> {
    let polar_options = [90.0f32, 45.0, 30.0, 22.5, 18.0, 15.0, 10.0, 5.0, 1.0]
        .into_iter()
        .map(|value| Labelled {
            label: format!("{}°", crate::ui::prefs::format_snap_angle(value)),
            value,
        })
        .collect::<Vec<_>>();
    let selected_polar = polar_options
        .iter()
        .find(|choice| (choice.value - prefs.polar_increment_deg).abs() < 1e-4)
        .cloned()
        .unwrap_or_else(|| Labelled {
            value: prefs.polar_increment_deg,
            label: format!(
                "{}°",
                crate::ui::prefs::format_snap_angle(prefs.polar_increment_deg)
            ),
        });
    Section::new(
        crate::t!("Drafting"),
        vec![
            Setting::new(
                crate::t!("Drafting rotation"),
                row![
                    crate::ui::style::panel_look::number_checked(
                        text_input("0", snap_angle_input).size(13).padding([6, 10])
                            .on_input(|v0| Message::Snap(SnapMsg::AngleInputChanged(v0)))
                            .width(110),
                        snap_angle_input,
                        crate::entities::entry::EntryKind::Angle,
                        crate::ui::style::panel_look::input_style,
                    ),
                    ss::value_text(crate::t!("degrees")),
                ]
                .spacing(8)
                .align_y(iced::Center),
            )
            .var("SNAPANG")
            .desc(crate::t!(
                "Rotates the crosshair and the snap grid in the active UCS (SNAPANG)."
            )),
            Setting::new(
                crate::t!("Polar tracking increment"),
                crate::ui::dropdown_list::pick_list(Some(selected_polar), polar_options, |choice| {
                    choice.label.clone()
                }).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
                .on_select(|choice| Message::Options(OptionsMsg::PolarIncrementChanged(choice.value)))
                .width(CONTROL_WIDTH),
            ),
            Setting::new(
                crate::t!("Snap marker size"),
                slider_value(
                    slider(
                        1..=20,
                        model_space.snap_marker_size.clamp(1, 20),
                        |v0| Message::Snap(SnapMsg::MarkerSizeChanged(v0)),
                    ).style(crate::ui::style::panel_look::slider_style)
                    .step(1),
                    format!("{} px", model_space.snap_marker_size.clamp(1, 20)),
                ),
            ),
            Setting::new(
                crate::t!("Magnet"),
                switch(prefs.autosnap_magnet)
                    .on_toggle(|v0| Message::Options(OptionsMsg::AutoSnapMagnetChanged(v0))),
            )
            .var("AUTOSNAP")
            .desc(crate::t!(
                "The crosshairs lock onto the object snap point while its marker shows (AUTOSNAP)."
            )),
        ],
    )
    .restores(OptionsSection::Drafting)
}

/// The button of the Drafting Settings dialog.
pub(super) fn snap_and_grid<'a>() -> Section<'a> {
    Section::new(
        crate::t!("Snap and Grid"),
        vec![Setting::new(
            crate::t!("Snap modes, grid spacing and object snap"),
            row_button(
                crate::t!("Drafting Settings…"),
                Some(Message::StatusBar(StatusBarMsg::ToggleSnapPopup)),
            ),
        )],
    )
}
