//! The Modeling page: 3D display tools and solids.

use super::*;

/// The navigation cube and the UCS icon.
pub(super) fn display_tools<'a>(prefs: &AppPrefs) -> Section<'a> {
    Section::new(
        crate::t!("Display Tools"),
        vec![
            Setting::new(
                crate::t!("Show the navigation cube (NAVVCUBE)"),
                switch(prefs.show_viewcube)
                    .on_toggle(|v0| Message::Panels(PanelsMsg::ShowViewCubeChanged(v0))),
            )
            .var("NAVVCUBE"),
            Setting::new(
                crate::t!("Turn the navigation cube with the UCS (NAVVCUBEORIENT)"),
                switch(prefs.viewcube_follows_ucs)
                    .on_toggle(|v0| Message::Panels(PanelsMsg::ViewCubeFollowsUcs(v0))),
            )
            .var("NAVVCUBEORIENT"),
            Setting::new(
                crate::t!("Show the UCS icon (UCSICON)"),
                switch(prefs.show_ucs_icon)
                    .on_toggle(|v0| Message::Panels(PanelsMsg::ShowUcsIconChanged(v0))),
            )
            .var("UCSICON"),
            Setting::new(
                crate::t!("Place the UCS icon at the origin (UCSICON ORigin)"),
                switch(prefs.ucs_icon_at_origin)
                    .on_toggle(|v0| Message::Options(OptionsMsg::UcsIconAtOriginChanged(v0))),
            ),
        ],
    )
    .restores(OptionsSection::DisplayTools)
}

/// How finely the surfaces of the current drawing are drawn.
pub(super) fn display_resolution<'a>(drawing_prefs: DrawingPrefs) -> Section<'a> {
    let surface_type_options = [
        (5i16, "Quadratic B-spline"),
        (6, "Cubic B-spline"),
        (8, "Bezier"),
    ]
    .into_iter()
    .map(|(value, label)| Labelled {
        value,
        label: format!("{} ({value})", crate::t!(label)),
    })
    .collect::<Vec<_>>();
    let selected_surface_type = surface_type_options
        .iter()
        .find(|choice| choice.value == drawing_prefs.surface_type)
        .cloned();

    Section::new(
        crate::t!("Display Resolution"),
        vec![
            Setting::new(
                crate::t!("Isolines per surface"),
                slider_value(
                    // Retessellate once when dragging ends.
                    slider(0..=64, drawing_prefs.isolines.clamp(0, 64), |v0| {
                        Message::Options(OptionsMsg::IsolinesChanged(v0))
                    }).style(crate::ui::style::panel_look::slider_style)
                    .step(1i16)
                    .on_release(Message::Options(OptionsMsg::IsolinesReleased)),
                    drawing_prefs.isolines.clamp(0, 64).to_string(),
                ),
            )
            .var("ISOLINES"),
            Setting::new(
                crate::t!("Show silhouette edges on solids (DISPSILH)"),
                switch(drawing_prefs.display_silhouette)
                    .on_toggle(|v0| Message::Options(OptionsMsg::DispSilhChanged(v0))),
            )
            .var("DISPSILH"),
            Setting::new(
                crate::t!("Surface density U"),
                slider_value(
                    slider(0..=200, drawing_prefs.surface_u.clamp(0, 200), |v0| {
                        Message::Options(OptionsMsg::SurfaceUChanged(v0))
                    }).style(crate::ui::style::panel_look::slider_style)
                    .step(1i16),
                    drawing_prefs.surface_u.clamp(0, 200).to_string(),
                ),
            )
            .var("SURFU"),
            Setting::new(
                crate::t!("Surface density V"),
                slider_value(
                    slider(0..=200, drawing_prefs.surface_v.clamp(0, 200), |v0| {
                        Message::Options(OptionsMsg::SurfaceVChanged(v0))
                    }).style(crate::ui::style::panel_look::slider_style)
                    .step(1i16),
                    drawing_prefs.surface_v.clamp(0, 200).to_string(),
                ),
            )
            .var("SURFV"),
            Setting::new(
                crate::t!("Surface type"),
                crate::ui::dropdown_list::pick_list(
                    selected_surface_type,
                    surface_type_options,
                    |choice| choice.label.clone(),
                ).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
                .on_select(|choice| {
                    Message::Options(OptionsMsg::SurfaceTypeChanged(choice.value))
                })
                .width(CONTROL_WIDTH),
            )
            .var("SURFTYPE"),
        ],
    )
    .note(crate::t!("applies to the current drawing"))
}

/// The history of the composite solids of the current drawing.
pub(super) fn solid_history<'a>(drawing_prefs: DrawingPrefs) -> Section<'a> {
    let show_history_options = [(0i16, "Never"), (1, "As set per solid"), (2, "Always")]
        .into_iter()
        .map(|(value, label)| Labelled {
            value,
            label: crate::t!(label).into_owned(),
        })
        .collect::<Vec<_>>();
    let selected_show_history = show_history_options
        .iter()
        .find(|choice| choice.value == drawing_prefs.show_solid_history.clamp(0, 2))
        .cloned();

    Section::new(
        crate::t!("Solid History"),
        vec![
            Setting::new(
                crate::t!("Record the history of composite solids (SOLIDHIST)"),
                switch(drawing_prefs.record_solid_history)
                    .on_toggle(|v0| Message::Options(OptionsMsg::SolidHistChanged(v0))),
            )
            .var("SOLIDHIST"),
            Setting::new(
                crate::t!("Show solid history"),
                crate::ui::dropdown_list::pick_list(
                    selected_show_history,
                    show_history_options,
                    |choice| choice.label.clone(),
                ).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
                .on_select(|choice| {
                    Message::Panels(PanelsMsg::ShowHistChanged(choice.value))
                })
                .width(CONTROL_WIDTH),
            )
            .var("SHOWHIST"),
        ],
    )
    .note(crate::t!("applies to the current drawing"))
}
