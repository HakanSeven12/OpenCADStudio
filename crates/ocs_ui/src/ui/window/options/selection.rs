//! The Selection page: pick box, selection modes, highlight and grips.

use super::*;

/// The pick box and how clicks add to the selection.
pub(super) fn selection<'a>(selection: SelectionPrefs) -> Section<'a> {
    Section::new(
        crate::t!("Selection"),
        vec![
            Setting::new(
                crate::t!("Pick box size"),
                slider_value(
                    slider(0..=50, selection.pick_box.clamp(0, 50), |v0| {
                        Message::Options(OptionsMsg::PickBoxChanged(v0))
                    }).style(crate::ui::style::panel_look::slider_style)
                    .step(1),
                    selection.pick_box.clamp(0, 50).to_string(),
                ),
            )
            .var("PICKBOX")
            .desc(crate::t!(
                "Controls both the visible selection box and the click aperture."
            )),
            Setting::new(
                crate::t!("Aperture size"),
                slider_value(
                    slider(
                        crate::snap::MIN_OSNAP_RADIUS_PX as i32..=crate::snap::MAX_OSNAP_RADIUS_PX as i32,
                        selection.aperture,
                        |v0| Message::Options(OptionsMsg::ApertureChanged(v0)),
                    ).style(crate::ui::style::panel_look::slider_style)
                    .step(1),
                    selection.aperture.to_string(),
                ),
            )
            .var("APERTURE")
            .desc(crate::t!("How close, in pixels, the cursor must come to catch an object snap.")),
        ],
    )
    .restores(OptionsSection::Selection)
}

/// What a click or a drag selects.
pub(super) fn selection_modes<'a>(selection: SelectionPrefs) -> Section<'a> {
    Section::new(
        crate::t!("Selection Modes"),
        vec![
            // On is the inverse of PICKADD: plain clicks replace and Shift adds.
            Setting::new(
                crate::t!("Use Shift to add to selection (PICKADD)"),
                switch(!selection.pick_add)
                    .on_toggle(|v0| Message::Options(OptionsMsg::ShiftToAddToggled(v0))),
            )
            .var("PICKADD"),
            Setting::new(
                crate::t!("Noun/Verb Selection (PICKFIRST)"),
                switch(selection.pick_first)
                    .on_toggle(|v0| Message::Options(OptionsMsg::PickFirstToggled(v0))),
            )
            .var("PICKFIRST"),
            Setting::new(
                crate::t!("Implied Windowing (PICKAUTO)"),
                switch(selection.pick_auto & 1 != 0)
                    .on_toggle(|checked| Message::Options(OptionsMsg::PickAutoBitToggled(1, checked))),
            )
            .var("PICKAUTO"),
            Setting::new(
                crate::t!("Allow Press and Drag on Object"),
                switch(selection.pick_auto & 2 != 0)
                    .on_toggle(|checked| Message::Options(OptionsMsg::PickAutoBitToggled(2, checked))),
            ),
            Setting::new(
                crate::t!("Allow Press and Drag for Lasso"),
                switch(selection.pick_auto & 4 != 0)
                    .on_toggle(|checked| Message::Options(OptionsMsg::PickAutoBitToggled(4, checked))),
            ),
            Setting::new(
                crate::t!("Window Selection Method (PICKDRAG)"),
                crate::ui::dropdown_list::pick_list(
                    Some(selection.pick_drag_mode),
                    vec![0_u8, 1, 2],
                    |mode| match mode {
                        0 => crate::t!("Two clicks").into_owned(),
                        1 => crate::t!("Press and drag").into_owned(),
                        _ => crate::t!("Two clicks or drag").into_owned(),
                    },
                ).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
                .on_select(|v0| Message::Options(OptionsMsg::PickDragModeChanged(v0)))
                .width(CONTROL_WIDTH),
            )
            .var("PICKDRAG"),
            Setting::new(
                crate::t!("Picked SCALE Factor (SCALEPICKMODE)"),
                crate::ui::dropdown_list::pick_list(
                    Some(selection.scale_pick_mode),
                    vec![0_u8, 1],
                    |mode| match mode {
                        0 => crate::t!("Distance from base point").into_owned(),
                        _ => crate::t!("Relative to selection size").into_owned(),
                    },
                ).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
                .on_select(|v0| Message::Options(OptionsMsg::ScalePickModeChanged(v0)))
                .width(CONTROL_WIDTH),
            )
            .var("SCALEPICKMODE"),
            Setting::new(
                crate::t!("Selection Cycling"),
                switch(selection.selection_cycling)
                    .on_toggle(|v0| Message::Selection(SelectionMsg::CyclingChanged(v0))),
            ),
        ],
    )
    .restores(OptionsSection::SelectionModes)
}

/// The colours of the selection.
pub(super) fn visual_effects(
    model_space: &crate::ui::prefs::ModelSpaceThemeConfig,
) -> Section<'_> {
    let rgb8 = |c: [f32; 4]| {
        [c[0], c[1], c[2]].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
    };
    let selected_default = rgb8(crate::scene::model::wire_model::WireModel::SELECTED);
    let hover_default = rgb8(crate::scene::model::wire_model::WireModel::HOVER);
    let trim_default = rgb8(crate::scene::model::wire_model::WireModel::REMOVE);
    Section::new(
        crate::t!("Visual Effect Settings"),
        vec![
            Setting::new(
                crate::t!("Indicate selection area with transparent fill (SELECTIONAREA)"),
                switch(model_space.selection_area)
                    .on_toggle(|v0| Message::Selection(SelectionMsg::AreaToggled(v0))),
            )
            .var("SELECTIONAREA"),
            Setting::new(
                crate::t!("Selection area opacity"),
                slider_value(
                    slider(
                        0..=100,
                        model_space.selection_opacity.clamp(0, 100),
                        |v0| Message::Selection(SelectionMsg::OpacityChanged(v0)),
                    ).style(crate::ui::style::panel_look::slider_style)
                    .step(1),
                    format!("{}%", model_space.selection_opacity.clamp(0, 100)),
                ),
            )
            .var("SELECTIONAREAOPACITY")
            .desc(crate::t!(
                "Transparency of the window and crossing selection areas (SELECTIONAREAOPACITY)."
            )),
            Setting::new(
                crate::t!("Window selection color"),
                color_pick(model_space.selection_window_color, |v| {
                    Message::Selection(SelectionMsg::WindowColorChanged(v))
                }),
            ),
            Setting::new(
                crate::t!("Crossing selection color"),
                color_pick(model_space.selection_crossing_color, |v| {
                    Message::Selection(SelectionMsg::CrossingColorChanged(v))
                }),
            ),
            Setting::new(
                crate::t!("Show selection effect (SELECTIONEFFECT)"),
                switch(model_space.selection_effect)
                    .on_toggle(|v0| Message::Selection(SelectionMsg::EffectToggled(v0))),
            )
            .var("SELECTIONEFFECT"),
            Setting::new(
                crate::t!("Selection highlight color"),
                custom_pick(
                    model_space.selection_highlight_color,
                    model_space.selection_highlight_rgb,
                    selected_default,
                    crate::ui::messages::UiColor::SelectionHighlight,
                    |v| Message::Selection(SelectionMsg::HighlightColorChanged(v)),
                ),
            ),
            Setting::new(
                crate::t!("Hover highlight color"),
                custom_pick(
                    model_space.hover_highlight_color,
                    model_space.hover_highlight_rgb,
                    hover_default,
                    crate::ui::messages::UiColor::HoverHighlight,
                    |v| Message::Selection(SelectionMsg::HoverColorChanged(v)),
                ),
            ),
            Setting::new(
                crate::t!("Trim highlight color"),
                custom_pick(
                    model_space.trim_highlight_color,
                    model_space.trim_highlight_rgb,
                    trim_default,
                    crate::ui::messages::UiColor::TrimHighlight,
                    |v| Message::Selection(SelectionMsg::TrimColorChanged(v)),
                ),
            ),
            Setting::new(
                crate::t!("Selection highlight opacity"),
                slider_value(
                    slider(
                        10..=100,
                        model_space.selection_highlight_opacity.clamp(10, 100),
                        |v0| Message::Selection(SelectionMsg::HighlightOpacityChanged(v0)),
                    ).style(crate::ui::style::panel_look::slider_style)
                    .step(5),
                    format!("{}%", model_space.selection_highlight_opacity.clamp(10, 100)),
                ),
            ),
            Setting::new(
                crate::t!("Selection highlight extra width"),
                slider_value(
                    slider(
                        0..=6,
                        model_space.selection_highlight_widen.min(6),
                        |v0| Message::Selection(SelectionMsg::HighlightWidenChanged(v0)),
                    ).style(crate::ui::style::panel_look::slider_style)
                    .step(1),
                    format!("{} px", model_space.selection_highlight_widen.min(6)),
                ),
            ),
            Setting::new(
                crate::t!("Selection halo width"),
                slider_value(
                    slider(
                        0..=14,
                        model_space.selection_halo_width.min(14),
                        |v0| Message::Selection(SelectionMsg::HaloWidthChanged(v0)),
                    ).style(crate::ui::style::panel_look::slider_style)
                    .step(1),
                    format!("{} px", model_space.selection_halo_width.min(14)),
                ),
            ),
        ],
    )
    .restores(OptionsSection::VisualEffects)
}

/// The highlight under the cursor.
pub(super) fn preview(model_space: &crate::ui::prefs::ModelSpaceThemeConfig) -> Section<'_> {
    // SELECTIONPREVIEW is a bitmask; bit 1 is the idle rollover and
    // bit 2 the one that runs while a command is gathering objects.
    Section::new(
        crate::t!("Preview"),
        vec![
            Setting::new(
                crate::t!("Preview selection when no command is active"),
                switch(model_space.selection_preview & 1 != 0)
                    .on_toggle(|v0| Message::Selection(SelectionMsg::PreviewIdleToggled(v0))),
            )
            .var("SELECTIONPREVIEW"),
            Setting::new(
                crate::t!("Preview selection during a command"),
                switch(model_space.selection_preview & 2 != 0)
                    .on_toggle(|v0| Message::Selection(SelectionMsg::PreviewCommandToggled(v0))),
            )
            .var("SELECTIONPREVIEW"),
            Setting::note(crate::t!(
                "Highlights the object under the cursor before it is picked (SELECTIONPREVIEW)."
            )),
        ],
    )
    .restores(OptionsSection::Preview)
}

/// The size, the limit and the colours of the grips.
pub(super) fn grips(
    selection: SelectionPrefs,
    model_space: &crate::ui::prefs::ModelSpaceThemeConfig,
) -> Section<'_> {
    let grip_default = [128, 128, 128];
    Section::new(
        crate::t!("Grip Settings"),
        vec![
            Setting::new(
                crate::t!("Grip size"),
                slider_value(
                    slider(
                        1..=25,
                        model_space.grip_size.clamp(1, 25),
                        |v0| Message::Grip(GripMsg::SizeChanged(v0)),
                    ).style(crate::ui::style::panel_look::slider_style)
                    .step(1),
                    format!("{} px", model_space.grip_size.clamp(1, 25)),
                ),
            )
            .var("GRIPSIZE"),
            // Values above the slider range remain available through SETVAR.
            Setting::new(
                crate::t!("Object limit for grips"),
                slider_value(
                    slider(
                        0..=1000,
                        selection.grip_object_limit.clamp(0, 1000),
                        |v0| Message::Grip(GripMsg::ObjectLimitChanged(v0)),
                    ).style(crate::ui::style::panel_look::slider_style)
                    .step(1),
                    if selection.grip_object_limit == 0 {
                        crate::t!("Unlimited").into_owned()
                    } else {
                        selection.grip_object_limit.to_string()
                    },
                ),
            )
            .var("GRIPOBJLIMIT")
            .desc(crate::t!(
                "Past this many selected objects no grips are drawn; 0 removes the limit (GRIPOBJLIMIT)."
            )),
            Setting::new(
                crate::t!("Unselected grip color"),
                custom_pick(
                    model_space.grip_color,
                    model_space.grip_rgb,
                    grip_default,
                    crate::ui::messages::UiColor::Grip,
                    |v| Message::Grip(GripMsg::ColorChanged(v)),
                ),
            ),
            Setting::new(
                crate::t!("Selected/hot grip color"),
                custom_pick(
                    model_space.grip_hot,
                    model_space.grip_hot_rgb,
                    grip_default,
                    crate::ui::messages::UiColor::GripHot,
                    |v| Message::Grip(GripMsg::HotChanged(v)),
                ),
            ),
            Setting::new(
                crate::t!("Hover grip color"),
                custom_pick(
                    model_space.grip_hover,
                    model_space.grip_hover_rgb,
                    grip_default,
                    crate::ui::messages::UiColor::GripHover,
                    |v| Message::Grip(GripMsg::HoverChanged(v)),
                ),
            ),
        ],
    )
    .restores(OptionsSection::Grips)
}

/// The index colours that a list offers.
fn color_choices() -> Vec<Labelled<u8>> {
    [
        (0u8, "0: Theme Default"),
        (1, "1: Red"),
        (2, "2: Yellow"),
        (3, "3: Green"),
        (4, "4: Cyan"),
        (5, "5: Blue"),
        (6, "6: Magenta"),
        (7, "7: White/Black"),
    ]
    .into_iter()
    .map(|(value, label)| Labelled {
        value,
        label: crate::t!(label).into_owned(),
    })
    .collect()
}

/// The listed choice for an ACI value, or the bare number.
fn color_choice(value: u8) -> Labelled<u8> {
    color_choices()
        .into_iter()
        .find(|c| c.value == value)
        .unwrap_or_else(|| Labelled {
            value,
            label: format!("ACI {value}"),
        })
}

/// A list of the index colours.
fn color_pick<'a>(value: u8, on: fn(u8) -> Message) -> Element<'a, Message> {
    crate::ui::dropdown_list::pick_list(
        Some(color_choice(value)),
        color_choices(),
        |choice| choice.label.clone(),
    ).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
    .on_select(move |choice| on(choice.value))
    .width(CONTROL_WIDTH)
    .into()
}

/// A colour that may also be any true colour: the quick list of index
/// colours, and beside it a swatch that opens the Select Color panel.
/// `fallback` is what the swatch shows for index 0 (the theme's own).
fn custom_pick<'a>(
    value: u8,
    rgb: Option<[u8; 3]>,
    fallback: [u8; 3],
    target: crate::ui::messages::UiColor,
    on: fn(u8) -> Message,
) -> Element<'a, Message> {
    let shown = crate::ui::prefs::display_rgb(rgb, value).unwrap_or(fallback);
    let current = match rgb {
        Some([r, g, b]) => Labelled {
            value,
            label: format!("#{r:02X}{g:02X}{b:02X}"),
        },
        None => color_choice(value),
    };
    let list = crate::ui::dropdown_list::pick_list(
        Some(current),
        color_choices(),
        |choice| choice.label.clone(),
    ).style(crate::ui::style::panel_look::choice_style).menu_style(crate::ui::style::panel_look::choice_menu).text_size(crate::ui::style::panel_look::CHOICE_TEXT).padding(crate::ui::style::panel_look::CHOICE_PADDING)
    .on_select(move |choice| on(choice.value))
    .width(CONTROL_WIDTH - 50.0);
    let current_color = match (rgb, value) {
        (Some([r, g, b]), _) => document::types::Color::Rgb { r, g, b },
        (None, 0) => {
            let [r, g, b] = shown;
            document::types::Color::Rgb { r, g, b }
        }
        (None, index) => document::types::Color::Index(index),
    };
    let swatch = button(pl::swatch_chip(iced::Color::from_rgb8(shown[0], shown[1], shown[2])))
        .on_press(Message::ColorWindow(ColorWindowMsg::OpenColorWindow(
            crate::ui::messages::ColorPickTarget::Interface(target),
            current_color,
        )))
        .padding([6, 8])
        .style(pl::field_button);
    row![list, swatch].spacing(8).align_y(iced::Center).into()
}
