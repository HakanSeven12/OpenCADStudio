//! The rows of the Properties palette: one per property.

use super::*;

/// A boolean toggle button row (for "Invisible" etc.).
pub(super) fn render_stepper_row<'a>(label: &'a str, display: &'a str) -> Element<'a, Message> {
    let arrow = |glyph: &'static str, delta: i8| {
        button(
            text(glyph)
                .size(ui_text::UI)
                .line_height(crate::ui::style::text::line()),
        )
        .on_press(Message::Prop(PropMsg::VertexStep(delta)))
        .padding([0, 6])
        .style(|theme: &Theme, status| {
            let pair = crate::ui::kit::cell_field_pair(theme, status);
            button::Style {
                background: Some(Background::Color(pair.color)),
                border: Border {
                    color: crate::ui::style::chrome::border(theme),
                    width: crate::ui::style::kit_metrics::line(),
                    radius: 2.0.into(),
                },
                text_color: pair.text,
                ..Default::default()
            }
        })
    };
    let widget = iced::widget::row![
        arrow("◀", -1),
        text(display)
            .size(ui_text::UI)
            .line_height(crate::ui::style::text::line())
            .width(Length::Fill)
            .align_x(iced::Center),
        arrow("▶", 1),
    ]
    .spacing(4)
    .align_y(iced::Center);
    prop_row_widget(label, widget.into())
}

pub(super) fn render_bool_row<'a>(label: &'a str, field: &'static str, value: bool) -> Element<'a, Message> {
    let btn_label = if value {
        t!("Yes").into_owned()
    } else {
        t!("No").into_owned()
    };
    let btn = button(
        text(btn_label)
            .size(ui_text::UI)
            .line_height(crate::ui::style::text::line())
            .style(move |theme: &Theme| iced::widget::text::Style {
                color: value.then_some(theme.palette().warning.base.color),
            }),
    )
    .on_press(Message::Prop(PropMsg::BoolToggle(field)))
    .style(move |theme: &Theme, status| {
        let palette = theme.palette();
        let pair = crate::ui::kit::cell_field_pair(theme, status);
        button::Style {
            background: Some(Background::Color(pair.color)),
            border: Border {
                color: crate::ui::style::chrome::border(theme),
                width: crate::ui::style::kit_metrics::line(),
                radius: 2.0.into(),
            },
            text_color: if value {
                palette.warning.base.color
            } else {
                pair.text
            },
            ..Default::default()
        }
    })
    .padding([2, 6])
    .width(Length::Fill);

    prop_row_widget(label, btn.into())
}

// ── Collapsible coordinate groups (Position / Start / Scale …) ────────────

/// Measure and render the same labels, including coordinate summaries.
/// The View section always lists its coordinates separately.
pub(super) fn property_groups(
    section: &PropSection,
) -> impl Iterator<Item = &[crate::scene::model::object::Property]> {
    let separate = section.title == t!("View").as_ref();
    let mut props = section.props.as_slice();
    std::iter::from_fn(move || {
        props.first()?;
        let count = if separate {
            1
        } else {
            coord_group_len(props, 0).max(1)
        };
        let (group, rest) = props.split_at(count);
        props = rest;
        Some(group)
    })
}

/// The X/Y/Z suffix rank of a coordinate row label, with its base ("Position
/// X" → ("Position", 0)). `None` for non-coordinate labels.
fn coord_suffix(label: &str) -> Option<(&str, usize)> {
    for (rank, suf) in [" X", " Y", " Z"].iter().enumerate() {
        if let Some(base) = label.strip_suffix(suf) {
            if !base.is_empty() {
                return Some((base, rank));
            }
        }
    }
    None
}

/// Length of the coordinate group starting at `idx`: consecutive text rows
/// labelled "<Base> X", "<Base> Y" and optionally "<Base> Z". 0/1 = no group.
pub fn coord_group_len(
    props: &[crate::scene::model::object::Property],
    idx: usize,
) -> usize {
    if matches!(props[idx].field, "pl3_vertex_x" | "pm_vx") {
        return 0;
    }
    let groupable = |p: &crate::scene::model::object::Property| {
        matches!(
            p.value,
            PropValue::EditText(_)
                | PropValue::EditNumber(..)
                | PropValue::ReadOnly(_)
                | PropValue::ReadOnlyWithTooltip { .. }
                | PropValue::BlockNumber { .. }
        )
    };
    let Some((base, 0)) = coord_suffix(&props[idx].label) else {
        return 0;
    };
    if !groupable(&props[idx]) {
        return 0;
    }
    let mut len = 1;
    while idx + len < props.len() && len < 3 {
        match coord_suffix(&props[idx + len].label) {
            Some((b, r)) if b == base && r == len && groupable(&props[idx + len]) => len += 1,
            _ => break,
        }
    }
    if len >= 2 {
        len
    } else {
        0
    }
}

pub fn coord_base(label: &str) -> &str {
    coord_suffix(label).map(|(b, _)| b).unwrap_or(label)
}

/// Short component label for an expanded row ("Position X" → indented "X").
pub fn coord_component(label: &str) -> &'static str {
    match coord_suffix(label) {
        Some((_, 0)) => "    X",
        Some((_, 1)) => "    Y",
        _ => "    Z",
    }
}

/// Display string of a text-valued property (grouped rows are always
/// EditText / ReadOnly — see `coord_group_len`).
/// Whether typed text could be a drawing parameter's name: a letter or `_`
/// first, then letters, digits and `_`.
pub(super) fn looks_like_name(text: &str) -> bool {
    let mut chars = text.trim().chars();
    chars.next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && chars.all(|c| c.is_alphanumeric() || c == '_')
}

pub(super) fn prop_text_value(prop: &crate::scene::model::object::Property) -> String {
    match &prop.value {
        PropValue::BlockNumber { value: s, .. }
        | PropValue::EditText(s)
        | PropValue::EditNumber(s, _)
        | PropValue::ReadOnly(s)
        | PropValue::ReadOnlyWithTooltip { value: s, .. } => display_value(s).into_owned(),
        _ => String::new(),
    }
}

/// The collapsed summary row of a coordinate group. The expand arrow leads
/// the label cell (clicking the cell toggles); the value cell is the same
/// read-only selectable field every other read-only row uses.
pub(super) fn render_group_row<'a>(
    base: &str,
    key: String,
    expanded: bool,
    joined: String,
) -> Element<'a, Message> {
    let toggle = Message::Prop(PropMsg::GroupToggle(key));
    let name = button(
        row![
            if expanded {
                crate::ui::icons::themed_arrow_down(crate::ui::style::kit_metrics::CARET)
            } else {
                crate::ui::icons::themed_arrow_right(crate::ui::style::kit_metrics::CARET)
            },
            crate::ui::kit::name_text(base),
        ]
        .spacing(crate::ui::style::kit_metrics::TOOL_GAP)
        .align_y(iced::Center),
    )
    .on_press(toggle)
    .style(crate::ui::kit::cell_button_style)
    .padding(0)
    .width(Length::Fill);
    // The field copies the value, so the locally-built `joined` is fine here.
    let value = crate::ui::kit::read_only_field(&joined);
    crate::ui::kit::row_view(
        name.into(),
        value,
        crate::ui::kit::row_selected(),
        crate::ui::kit::row_select(),
    )
}
pub(super) fn render_annotative_scale_row<'a>(label: &'a str, value: &'a str) -> Element<'a, Message> {
    let field = crate::ui::kit::read_only_field(&display_value(value));

    let manage = button(
        text("...")
            .size(ui_text::UI)
            .line_height(crate::ui::style::text::line()),
    )
    .on_press(Message::AnnoObject(AnnoObjectMsg::ScaleOpen))
    .style(crate::ui::kit::cell_button_style)
    .padding([0.0, crate::ui::style::kit_metrics::CELL_PAD_X]);
    let manage = crate::ui::kit::on_selected_row(manage);

    let controls = row![field, manage]
        .align_y(iced::Center)
        .width(Length::Fill);

    prop_row_widget(label, controls.into())
}
/// How many settings of the viewports differ from their view template, with a
/// button that takes them back to it.
pub(super) fn render_template_exceptions_row<'a>(label: &'a str, value: &'a str) -> Element<'a, Message> {
    let field = crate::ui::kit::read_only_field(&display_value(value));
    if value == "0" {
        return prop_row_widget(label, field);
    }
    let back = button(crate::ui::icons::themed_undo(
        crate::ui::style::kit_metrics::BAR_ICON,
        true,
    ))
    .on_press(Message::Prop(PropMsg::BackToViewTemplate))
    .style(crate::ui::kit::cell_button_style)
    .padding([0.0, crate::ui::style::kit_metrics::CELL_PAD_X]);
    let back = crate::ui::kit::tooltip(
        back,
        t!("Back to template"),
        crate::ui::kit::TipPosition::Top,
    );
    let controls = row![field, back].align_y(iced::Center).width(Length::Fill);
    prop_row_widget(label, controls.into())
}
pub(super) fn render_hyperlink_row<'a>(label: &'a str, value: &'a str) -> Element<'a, Message> {
    let field = crate::ui::kit::read_only_field(&display_value(value));
    let manage = button(
        text("...")
            .size(ui_text::UI)
            .line_height(crate::ui::style::text::line()),
    )
    .on_press(Message::Prop(PropMsg::HyperlinkOpen))
    .style(crate::ui::kit::cell_button_style)
    .padding([0.0, crate::ui::style::kit_metrics::CELL_PAD_X]);
    let manage = crate::ui::kit::on_selected_row(manage);
    let controls = row![field, manage]
        .align_y(iced::Center)
        .width(Length::Fill);
    prop_row_widget(label, controls.into())
}
pub(super) fn render_ro_row<'a>(label: &'a str, value: &str) -> Element<'a, Message> {
    // A read-only value is shown as a non-editable but selectable field: no
    // on_input means the caret never appears, but the text can be selected
    // (carrying the full, un-truncated value) and copied with Ctrl+C.
    let field = crate::ui::kit::read_only_field(&display_value(value));
    prop_row_widget(label, field)
}

pub(super) fn render_ro_with_tooltip_row<'a>(
    label: &'a str,
    value: &'a str,
    tooltip_text: &'a str,
) -> Element<'a, Message> {
    let field = crate::ui::kit::read_only_field(&display_value(value));
    let wrapped = crate::ui::kit::tooltip(field, tooltip_text, crate::ui::kit::TipPosition::Top);
    prop_row_widget(label, wrapped)
}

// ── Constraints section row (clickable entity link) ───────────────────────

/// One persistent-constraint row in the Constraints properties section:
/// `label` is the glyph + kind name + resolved value (e.g. "↔ Distance:
/// hole_dia = 12.00"), rendered as the row's own clickable surface — there's
/// no natural separate "value" for a constraint row, unlike a Layer/Color
/// field, so this doesn't use the usual `prop_row_widget` label|value split.
/// Clicking it selects every entity in `handles`; a conflicting/redundant
/// constraint (mirrors the viewport glyph pill's own color cue) tints red.
pub(super) fn render_entity_link_row<'a>(
    label: &'a str,
    id: crate::scene::parametric_constraints::ConstraintId,
    handles: Vec<Handle>,
    conflicting: bool,
) -> Element<'a, Message> {
    let link = button(
        text(label)
            .size(ui_text::UI)
            .line_height(crate::ui::style::text::line())
            .width(Length::Fill),
    )
    .on_press(Message::Prop(PropMsg::ConstraintLinkClick(handles)))
    .style(move |theme: &Theme, status| {
        let palette = theme.palette();
        let pair = if conflicting {
            palette.danger.weak
        } else {
            crate::ui::kit::cell_field_pair(theme, status)
        };
        button::Style {
            background: Some(Background::Color(pair.color)),
            border: Border {
                color: crate::ui::style::chrome::border(theme),
                width: crate::ui::style::kit_metrics::line(),
                radius: 2.0.into(),
            },
            text_color: pair.text,
            ..Default::default()
        }
    })
    .padding([3, 8])
    .width(Length::Fill);
    let delete = button(
        text("\u{2715}")
            .size(ui_text::UI)
            .line_height(crate::ui::style::text::line()),
    )
    .on_press(Message::Prop(PropMsg::ConstraintDelete(id)))
    .style(button::text)
    .padding([2, 6]);
    container(row![link, delete].spacing(2).align_y(iced::Center))
        .width(Length::Fill)
        .into()
}

// ── Parameters section: "+ Add parameter" row ──────────────────────────────

/// The trailing "+ Add parameter" row: appends a fresh, uniquely-named
/// parameter (`param1`, `param2`, …) the user then renames/redefines inline
/// — avoids a separate "pending new row" concept, since every row always
/// reflects a real committed table entry.
pub(super) fn render_param_add_row<'a>() -> Element<'a, Message> {
    let btn = button(
        row![
            text("+")
                .size(ui_text::UI)
                .line_height(crate::ui::style::text::line()),
            text(t!("Add parameter").into_owned())
                .size(ui_text::UI)
                .line_height(crate::ui::style::text::line())
        ]
        .spacing(6)
        .align_y(iced::Center),
    )
    .on_press(Message::Prop(PropMsg::ParamAddNew))
    .style(button::text)
    .padding([4, 8])
    .width(Length::Fill);
    container(btn).width(Length::Fill).into()
}

// ── Parameters section: leading global visibility toggle ───────────────────

/// The Parameters section's leading header row (no-selection page): a
/// global on/off toggle for whether any constraint pill in the viewport
/// shows its driven value/parameter-name text — lives next to the
/// named-parameter table it governs.
pub(super) fn render_params_visibility_toggle_row<'a>(value: bool) -> Element<'a, Message> {
    let btn_label = if value { t!("On") } else { t!("Off") }.into_owned();
    let btn = button(
        row![
            crate::ui::icons::semantic(crate::ui::icons::layer_visible(value), 13.0),
            text(btn_label)
                .size(ui_text::UI)
                .line_height(crate::ui::style::text::line()),
        ]
        .spacing(6)
        .align_y(iced::Center),
    )
    .on_press(Message::Options(OptionsMsg::ShowConstraintValuesChanged(!value)))
    .style(move |theme: &Theme, status| {
        let pair = crate::ui::kit::cell_field_pair(theme, status);
        button::Style {
            background: Some(Background::Color(pair.color)),
            border: Border {
                color: crate::ui::style::chrome::border(theme),
                width: crate::ui::style::kit_metrics::line(),
                radius: 2.0.into(),
            },
            text_color: pair.text,
            ..Default::default()
        }
    })
    .padding([4, 8])
    .width(Length::Fill);
    // Same side padding as a property row's label column (`prop_row_with_active`),
    // so "Values" does not touch the panel's left edge.
    container(
        row![
            text(t!("Values").into_owned())
                .size(ui_text::UI)
                .line_height(crate::ui::style::text::line())
                .width(Length::Fill),
            btn
        ]
        .align_y(iced::Center),
    )
    .padding(Padding {
        top: 0.0,
        bottom: 0.0,
        left: 6.0,
        right: 6.0,
    })
    .width(Length::Fill)
    .into()
}

/// Build a label | widget property row.
/// Padding of a combo's right end: room for its arrow where that shows.
pub(super) fn caret_room() -> f32 {
    if crate::ui::kit::row_selected() { 18.0 } else { 6.0 }
}

/// `combo` with the arrow of a list at its right end, on the selected row
/// only, as the other lists of the palette have it. The arrow takes no clicks,
/// and the layers are there on every row, so selecting one keeps its list open.
pub(super) fn with_caret<'a>(combo: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let caret = crate::ui::kit::on_selected_row(crate::ui::icons::themed_arrow_down(9.0));
    crate::ui::kit::marked(combo, list_arrow(caret))
}

/// `arrow` at the right end of the box it is laid over.
pub(super) fn list_arrow<'a>(arrow: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(arrow)
        .align_right(Length::Fill)
        .center_y(Length::Fill)
        .padding([0.0, crate::ui::style::kit_metrics::CELL_PAD_X])
        .into()
}

pub(super) fn prop_row_widget<'a>(label: &'a str, widget: Element<'a, Message>) -> Element<'a, Message> {
    prop_row_with_active(label, widget, false)
}

/// Like [`prop_row_widget`], with `active` set while the row's value is
/// being edited: the row then reads as selected, as it does once its name
/// is pressed (see [`crate::ui::kit::building_row`]).
pub(super) fn prop_row_with_active<'a>(
    label: &'a str,
    widget: Element<'a, Message>,
    active: bool,
) -> Element<'a, Message> {
    crate::ui::kit::row_view(
        crate::ui::kit::name_text(label),
        widget,
        active || crate::ui::kit::row_selected(),
        crate::ui::kit::row_select(),
    )
}

/// `row` with its description in a tip, if it has one.
pub(super) fn with_description<'a>(
    row: Element<'a, Message>,
    description: &'a str,
) -> Element<'a, Message> {
    if description.is_empty() {
        row
    } else {
        crate::ui::kit::tooltip(row, description, crate::ui::kit::TipPosition::Top)
    }
}

/// The arrow beside a field that opens its list.
pub(super) fn edit_choice_caret<'a>(field: &'static str, open: bool) -> button::Button<'a, Message> {
    button(
        container(if open {
            crate::ui::icons::themed_arrow_up(9.0)
        } else {
            crate::ui::icons::themed_arrow_down(9.0)
        })
        .align_y(iced::Center),
    )
    .on_press(Message::Prop(PropMsg::EditChoiceToggle(field)))
    .style(|theme: &Theme, status| {
        let bg = match status {
            button::Status::Hovered | button::Status::Pressed => Some(Background::Color(
                crate::ui::style::chrome::surface_raised(theme),
            )),
            _ => None,
        };
        let text_color = match status {
            button::Status::Hovered | button::Status::Pressed => {
                crate::ui::style::chrome::strong(theme)
            }
            _ => crate::ui::style::chrome::text(theme),
        };
        button::Style {
            background: bg,
            text_color,
            border: Border::default(),
            ..Default::default()
        }
    })
    .padding(Padding {
        top: crate::ui::kit::FIELD_PAD_Y,
        bottom: crate::ui::kit::FIELD_PAD_Y,
        left: 3.0,
        right: 4.0,
    })
}
