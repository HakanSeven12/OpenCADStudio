//! Quick Select's window.

use super::*;
use iced::widget::column;
use crate::app::{
    QSelectMode, QSelectOp, QSelectParts, QSelectResult, QSelectScope, QSelectTarget,
    QSelectValueEditor,
};
use crate::ui::modal::ModalSizing;
use crate::ui::style::form::{button_style, dialog_button, dialog_button_styled_opt};
use std::borrow::Cow;

const QSELECT_ANY_TYPE: &str = "(Any type)";

const QSELECT_ANY_PROP: &str = "(Any property)";

/// Quick Select uses the application's shared movable modal frame. Its form
/// groups scope, filter, and result behavior while reusing the same compact
/// field and button styles as the other workspace dialogs.
/// Quick Select's content in its tool window.
pub(in crate::app) fn qselect_tool_content<'a>(
    state: &'a crate::app::QSelectState,
    transparent_for: Option<&'a str>,
    set_target: Option<crate::app::commands::SetTargetRow>,
    modal_resize: iced::Vector,
) -> Element<'a, Message> {
    let types = &state.available_types;
    let properties = &state.available_properties;
    let candidate_count = state.candidate_count;
    let measurement = qselect_content(
        state,
        transparent_for,
        set_target.clone(),
        types,
        properties,
        candidate_count,
        ModalSizing::INTRINSIC,
    );
    let content = qselect_content(
        state,
        transparent_for,
        set_target,
        types,
        properties,
        candidate_count,
        ModalSizing::FILL,
    );
    // Long imported values must not make the natural dialog span the viewport.
    crate::ui::modal::intrinsic(
        measurement,
        content,
        iced::Size::new(480.0, f32::INFINITY),
        modal_resize,
    )
}

/// Quick Select's window title: who it works for.
pub(in crate::app) fn qselect_tool_title(transparent_for: Option<&str>) -> String {
    match transparent_for {
        Some(command) => crate::tf!("Quick Select · for {}", command).to_string(),
        None => t!("Quick Select").into_owned(),
    }
}

/// Object type label for the selection filter; INSERT reads as a block reference.
fn qselect_type_label(name: &str) -> String {
    if name == "Insert" {
        t!("Block Reference").into_owned()
    } else {
        t!(name).into_owned()
    }
}

/// The width of a control that takes the room its row has left.
fn field_width(sizing: ModalSizing) -> iced::Length {
    if fills(sizing) {
        Fill
    } else {
        iced::Length::Shrink
    }
}

/// Whether the window is drawn at its real size, not measured.
fn fills(sizing: ModalSizing) -> bool {
    matches!(sizing.width, iced::Length::Fill)
}

fn muted<'a>(s: Cow<'static, str>) -> iced::widget::Text<'a> {
    text(s)
        .size(11)
        .style(|theme: &Theme| iced::widget::text::Style {
            color: Some(crate::ui::style::readable::muted_text(theme)),
        })
}

fn heading<'a>(s: Cow<'static, str>) -> iced::widget::Text<'a> {
    text(s).size(12)
}

fn label<'a>(s: Cow<'static, str>) -> iced::widget::Text<'a> {
    text(s).size(12).width(iced::Length::Fixed(96.0))
}

/// A row of buttons where one is chosen; the chosen one uses the theme's
/// accent, the rest stay neutral (#2611: no colours of its own).
fn segmented<'a>(
    options: Vec<(Message, Cow<'static, str>, bool)>,
    sizing: ModalSizing,
) -> iced::widget::Row<'a, Message> {
    let width = field_width(sizing);
    let buttons: Vec<Element<'a, Message>> = options
        .into_iter()
        .map(|(message, caption, chosen)| {
            button(
                text(caption)
                    .size(12)
                    .align_x(iced::Center)
                    .width(width),
            )
            .on_press(message)
            .style(button_style(chosen))
            .padding([4, 10])
            .width(width)
            .into()
        })
        .collect();
    iced::widget::Row::with_children(buttons)
        .spacing(2)
        .width(sizing.width)
}

/// Where to search, with the number of objects there.
fn search_in<'a>(
    state: &'a crate::app::QSelectState,
    candidate_count: usize,
    sizing: ModalSizing,
) -> iced::widget::Column<'a, Message> {
    let scopes = [QSelectScope::CurrentSpace, QSelectScope::CurrentSelection];
    column![
        row![
            heading(t!("Search in")),
            Space::new().width(field_width(sizing)),
            muted(crate::tf!(
                "{} objects",
                crate::ui::live_result::fmt_count(candidate_count)
            )),
        ]
        .align_y(iced::Alignment::Center)
        .width(sizing.width),
        Space::new().height(5),
        segmented(
            scopes
                .iter()
                .map(|scope| {
                    (
                        Message::QSelect(QSelectMsg::SetScope(*scope)),
                        match scope {
                            QSelectScope::CurrentSelection => t!("Selection"),
                            _ => Cow::Owned(scope.to_string()),
                        },
                        state.scope == *scope,
                    )
                })
                // Window…: pick the objects to search in (#2611 mockup).
                .chain(std::iter::once((
                    Message::QSelect(QSelectMsg::Window),
                    t!("Window…"),
                    false,
                )))
                .collect(),
            sizing
        ),
        if state.scope == QSelectScope::CurrentSelection {
            crate::ui::live_result::selection_note(
                candidate_count,
                Message::QSelect(QSelectMsg::SetScope(QSelectScope::CurrentSpace)),
            )
        } else {
            Element::from(Space::new().height(0))
        },
    ]
}

fn type_picker<'a>(
    state: &'a crate::app::QSelectState,
    types: &[(String, usize)],
    sizing: ModalSizing,
) -> Element<'a, Message> {
    let mut type_options: Vec<String> = vec![QSELECT_ANY_TYPE.to_string()];
    type_options.extend(types.iter().map(|(name, _)| name.clone()));
    let counts: std::collections::HashMap<String, usize> = types.iter().cloned().collect();
    let type_sel = state
        .type_filter
        .clone()
        .unwrap_or_else(|| QSELECT_ANY_TYPE.to_string());
    crate::ui::dropdown_list::pick_list(Some(type_sel), type_options, move |name| match counts
        .get(name)
    {
        Some(count) => format!(
            "{}   {}",
            qselect_type_label(name),
            crate::ui::live_result::fmt_count(*count)
        ),
        None => t!(QSELECT_ANY_TYPE).into_owned(),
    })
    .on_select(|s: String| {
        if s == QSELECT_ANY_TYPE {
            Message::QSelect(QSelectMsg::SetType(None))
        } else {
            Message::QSelect(QSelectMsg::SetType(Some(s)))
        }
    })
    .text_size(12)
    .width(field_width(sizing))
    .into()
}

fn property_picker<'a>(
    state: &'a crate::app::QSelectState,
    properties: &[crate::app::QSelectPropertyChoice],
    sizing: ModalSizing,
) -> Element<'a, Message> {
    let any_property = crate::app::QSelectPropertyChoice {
        field: String::new(),
        label: t!(QSELECT_ANY_PROP).into_owned(),
        editor: QSelectValueEditor::Text,
    };
    let mut prop_options = vec![any_property.clone()];
    prop_options.extend(properties.iter().cloned());
    let prop_sel = state.property.clone().unwrap_or(any_property);
    crate::ui::dropdown_list::pick_list(Some(prop_sel), prop_options, |value| {
        value.to_string()
    })
    .on_select(|p: crate::app::QSelectPropertyChoice| {
        if p.field.is_empty() {
            Message::QSelect(QSelectMsg::SetProperty(None))
        } else {
            Message::QSelect(QSelectMsg::SetProperty(Some(p)))
        }
    })
    .text_size(12)
    .width(field_width(sizing))
    .into()
}

fn operator_picker<'a>(state: &'a crate::app::QSelectState) -> Element<'a, Message> {
    let number_property = state
        .property
        .as_ref()
        .is_some_and(|property| matches!(property.editor, QSelectValueEditor::Number));
    let mut op_options = vec![QSelectOp::Eq, QSelectOp::Neq];
    if number_property {
        op_options.extend([QSelectOp::Gt, QSelectOp::Ge, QSelectOp::Lt, QSelectOp::Le]);
    }
    op_options.push(QSelectOp::Any);
    crate::ui::dropdown_list::pick_list(Some(state.operator), op_options, |value| {
        value.to_string()
    })
    .on_select(|v0| Message::QSelect(QSelectMsg::SetOperator(v0)))
    .text_size(12)
    .width(iced::Length::Fixed(120.0))
    .into()
}

/// Whether the chosen operator compares the property with a value.
fn takes_value(state: &crate::app::QSelectState) -> bool {
    state.property.is_some() && !matches!(state.operator, QSelectOp::Any)
}

fn value_editor<'a>(
    state: &'a crate::app::QSelectState,
    sizing: ModalSizing,
) -> Element<'a, Message> {
    let value_enabled = takes_value(state);
    // Room to type even in the dialog's natural size.
    let typed_width = if fills(sizing) {
        Fill
    } else {
        iced::Length::Fixed(150.0)
    };
    match state.property.as_ref() {
        Some(property) => match &property.editor {
            QSelectValueEditor::Choice(options) => {
                let selected = (!state.value.is_empty()).then(|| state.value.clone());
                let mut picker =
                    crate::ui::dropdown_list::pick_list(selected, options.clone(), |value| {
                        value.to_string()
                    })
                    .width(field_width(sizing));
                if property.field == "color" {
                    picker = picker.swatch(|value: &String| qselect_color_swatch(value));
                }
                if value_enabled {
                    picker.on_select(|v0| Message::QSelect(QSelectMsg::SetValue(v0))).into()
                } else {
                    picker.into()
                }
            }
            QSelectValueEditor::Text | QSelectValueEditor::Number => {
                let mut input = text_input("", &state.value).size(12).width(typed_width);
                if value_enabled {
                    input = input.on_input(|v0| Message::QSelect(QSelectMsg::InputValue(v0)));
                }
                input.into()
            }
        },
        None => text_input("", "")
            .size(12)
            .width(typed_width)
            .into(),
    }
}

/// The most frequent values in the scope, one click each.
fn value_shortcuts<'a>(state: &'a crate::app::QSelectState) -> iced::widget::Row<'a, Message> {
    let mut shortcuts = row![].spacing(4);
    if takes_value(state) {
        for (value, count) in state.value_counts.iter().take(3) {
            shortcuts = shortcuts.push(
                button(text(format!("{value}  ({count})")).size(11))
                    .on_press(Message::QSelect(QSelectMsg::SetValue(value.clone())))
                    .style(button_style(state.value == *value))
                    .padding([2, 8]),
            );
        }
    }
    shortcuts
}

/// Conditions from a picked object (#2611 mockup: the pipette).
fn pipette<'a>(state: &'a crate::app::QSelectState) -> Element<'a, Message> {
    iced::widget::tooltip(
        button(crate::ui::icons::themed(crate::ui::icons::EYEDROPPER, 13.0))
            .on_press_maybe(
                (state.editing_condition.is_none() && state.sample.is_none())
                    .then_some(Message::QSelect(QSelectMsg::PickObject)),
            )
            .style(button::secondary)
            .padding([5, 7]),
        container(text(t!("Select object")).size(11)).padding([3, 7]),
        iced::widget::tooltip::Position::Bottom,
    )
    .into()
}

/// Adds the condition being made, or updates the one being edited.
fn add_draft_button<'a>(state: &'a crate::app::QSelectState) -> Element<'a, Message> {
    let draft_ready = state.type_filter.is_some() || state.property.is_some();
    button(
        text(if state.editing_condition.is_some() {
            t!("Update")
        } else {
            t!("Add")
        })
        .size(12),
    )
    .on_press_maybe(
        (draft_ready
            && state.sample.is_none()
            && crate::app::QSelectCondition::validation_error_for(
                state.type_filter.as_deref(),
                state.property.as_ref(),
                state.operator,
                &state.value,
            )
            .is_none())
        .then_some(Message::QSelect(QSelectMsg::AddCondition)),
    )
    .style(button::secondary)
    .padding([5, 10])
    .into()
}

/// Object type, property and value of the condition being made.
fn condition_fields<'a>(
    state: &'a crate::app::QSelectState,
    types: &[(String, usize)],
    properties: &[crate::app::QSelectPropertyChoice],
    sizing: ModalSizing,
) -> iced::widget::Column<'a, Message> {
    // A value typed that is not one (a word where a number goes): said under
    // the field, not at the bottom.
    let inline_error = (!state.value.is_empty())
        .then(|| {
            crate::app::QSelectCondition::validation_error_for(
                state.type_filter.as_deref(),
                state.property.as_ref(),
                state.operator,
                &state.value,
            )
        })
        .flatten();
    column![
        row![label(t!("Object type")), type_picker(state, types, sizing), pipette(state)]
            .align_y(iced::Alignment::Center)
            .spacing(8)
            .width(sizing.width),
        Space::new().height(6),
        row![label(t!("Property")), property_picker(state, properties, sizing)]
            .align_y(iced::Alignment::Center)
            .spacing(8)
            .width(sizing.width),
        Space::new().height(6),
        row![
            label(t!("Value")),
            operator_picker(state),
            value_editor(state, sizing),
            crate::ui::live_result::pattern_help(),
            add_draft_button(state)
        ]
        .align_y(iced::Alignment::Center)
        .spacing(6)
        .width(sizing.width),
        // What is wrong with the value, right under it (mockup, States).
        match (&inline_error, takes_value(state)) {
            (Some(problem), true) => Element::from(row![
                Space::new().width(iced::Length::Fixed(104.0)),
                text(problem.clone()).size(11).style(|theme: &Theme| {
                    iced::widget::text::Style {
                        color: Some(theme.palette().danger.base.color),
                    }
                })
            ]),
            _ => Element::from(Space::new().height(0)),
        },
        Space::new().height(4),
        row![Space::new().width(iced::Length::Fixed(104.0)), value_shortcuts(state)],
    ]
}

/// The picked object's properties, to tick those that become conditions.
fn sample_rows<'a>(sample: &'a crate::app::QSelectSample, sizing: ModalSizing) -> Element<'a, Message> {
    let mut rows = column![].spacing(4);
    for (index, (condition, ticked)) in sample.rows.iter().enumerate() {
        rows = rows.push(
            checkbox(*ticked)
                .label(qselect_condition_summary(condition))
                .text_size(12)
                .size(14)
                .on_toggle(move |_| Message::QSelect(QSelectMsg::SampleToggle(index))),
        );
    }
    column![
        heading(crate::tf!(
            "Properties of the picked {}",
            qselect_type_label(&sample.type_name)
        )),
        Space::new().height(5),
        iced::widget::scrollable(rows)
            .height(150)
            .width(sizing.width),
        Space::new().height(6),
        row![
            dialog_button(
                t!("Add ticked conditions"),
                crate::ui::style::form::on_enter_first(Message::QSelect(QSelectMsg::SampleAdd)),
                true
            ),
            dialog_button(
                t!("Cancel"),
                crate::ui::style::form::on_escape_first(Message::QSelect(
                    QSelectMsg::SampleCancel
                )),
                false
            ),
        ]
        .spacing(6),
    ]
    .into()
}

/// The conditions added so far, one block per object type.
fn condition_list<'a>(
    state: &'a crate::app::QSelectState,
    sizing: ModalSizing,
) -> Element<'a, Message> {
    let flex_width = field_width(sizing);
    let mut rows = column![].spacing(2);
    if state.conditions.is_empty() {
        rows = rows.push(muted(t!("No conditions added.")));
    }
    // One block per object type, its count from the live result (#2611
    // mockup: "Line · Layer = FAL* · 312").
    let mut types_in_order: Vec<Option<String>> = Vec::new();
    for condition in &state.conditions {
        if !types_in_order.contains(&condition.type_filter) {
            types_in_order.push(condition.type_filter.clone());
        }
    }
    for type_filter in types_in_order {
        let count = type_filter.as_ref().and_then(|t| {
            state
                .live_by_type
                .iter()
                .find(|(name, _)| name == t)
                .map(|(_, n)| *n)
        });
        rows = rows.push(
            row![
                text(
                    type_filter
                        .as_deref()
                        .map(qselect_type_label)
                        .unwrap_or_else(|| t!(QSELECT_ANY_TYPE).into_owned())
                )
                .size(12)
                .width(flex_width),
                muted(Cow::Owned(
                    count
                        .map(crate::ui::live_result::fmt_count)
                        .unwrap_or_default()
                )),
            ]
            .align_y(iced::Alignment::Center),
        );
        for (index, condition) in state
            .conditions
            .iter()
            .enumerate()
            .filter(|(_, c)| c.type_filter == type_filter)
        {
            if condition.property.is_none() {
                continue;
            }
            let editing = state.editing_condition == Some(index);
            let mut summary = qselect_condition_summary(condition);
            if let Some((_, rest)) = summary.split_once(" · ") {
                summary = rest.to_string();
            }
            rows = rows.push(
                row![
                    Space::new().width(14),
                    text(summary)
                        .size(12)
                        .width(flex_width)
                        .style(move |theme: &Theme| iced::widget::text::Style {
                            color: editing.then_some(theme.palette().primary.base.color),
                        }),
                    button(text(t!("Edit")).size(11))
                        .on_press(Message::QSelect(QSelectMsg::EditCondition(index)))
                        .style(button::text)
                        .padding([2, 6]),
                    button(crate::ui::icons::themed(crate::ui::icons::TRASH, 12.0))
                        .on_press(Message::QSelect(QSelectMsg::RemoveCondition(index)))
                        .style(button::text)
                        .padding([2, 6]),
                ]
                .spacing(4)
                .align_y(iced::Alignment::Center),
            );
        }
    }
    let mut heading_row =
        row![heading(t!("Conditions (all of an object's type must match)")).width(flex_width)]
            .align_y(iced::Alignment::Center);
    if state.editing_condition.is_some() {
        heading_row = heading_row.push(
            button(text(t!("Cancel edit")).size(11))
                .on_press(Message::QSelect(QSelectMsg::CancelEdit))
                .style(button::text)
                .padding([2, 6]),
        );
    }
    if !state.conditions.is_empty() {
        heading_row = heading_row.push(
            button(text(t!("Clear")).size(11))
                .on_press(Message::QSelect(QSelectMsg::ClearConditions))
                .style(button::text)
                .padding([2, 6]),
        );
    }
    column![
        heading_row,
        Space::new().height(5),
        iced::widget::scrollable(rows)
            .height(if fills(sizing) { Fill } else { iced::Length::Shrink })
            .width(sizing.width),
    ]
    .into()
}

/// The count large; with samples of several types, how many of each.
fn live_result<'a>(
    state: &'a crate::app::QSelectState,
    candidate_count: usize,
    sizing: ModalSizing,
) -> Element<'a, Message> {
    let of_scope = match state.scope {
        QSelectScope::CurrentSelection => crate::tf!(
            "of {} in the selection",
            crate::ui::live_result::fmt_count(candidate_count)
        ),
        _ => crate::tf!(
            "of {} in current space",
            crate::ui::live_result::fmt_count(candidate_count)
        ),
    };
    let first = if state.live_by_type.len() > 1 {
        state
            .live_by_type
            .iter()
            .map(|(name, n)| {
                format!(
                    "{} {}",
                    crate::ui::live_result::fmt_count(*n),
                    qselect_type_label(name)
                )
            })
            .collect::<Vec<_>>()
            .join(" · ")
    } else if state.live_count == 0 {
        t!("No match").into_owned()
    } else {
        t!("objects match").into_owned()
    };
    container(
        row![
            container(crate::ui::live_result::big_count_two_lines(
                state.live_count,
                first,
                of_scope,
            ))
            .width(field_width(sizing)),
            crate::ui::live_result::show_toggle(
                state.show,
                t!("Show").into_owned(),
                Message::QSelect(QSelectMsg::SetShow(!state.show)),
            ),
        ]
        .align_y(iced::Alignment::Center)
        .spacing(8)
        .width(sizing.width),
    )
    .padding([8, 10])
    .width(sizing.width)
    .style(|theme: &Theme| {
        let palette = theme.palette();
        container::Style {
            background: Some(Background::Color(palette.background.base.color)),
            border: Border {
                color: palette.background.neutral.color,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        }
    })
    .into()
}

/// What the matches do to the selection.
fn result_options<'a>(
    state: &'a crate::app::QSelectState,
    transparent_for: Option<&str>,
    sizing: ModalSizing,
) -> iced::widget::Column<'a, Message> {
    let results = [
        (QSelectResult::New, t!("New selection")),
        (QSelectResult::Add, t!("Add")),
        (QSelectResult::Remove, t!("Remove")),
    ];
    let result = column![
        heading(t!("Result")),
        Space::new().height(5),
        segmented(
            results
                .into_iter()
                .map(|(value, caption)| {
                    (
                        Message::QSelect(QSelectMsg::SetResult(value)),
                        caption,
                        state.result == value,
                    )
                })
                .collect(),
            sizing
        ),
        Space::new().height(6),
        checkbox(matches!(state.mode, QSelectMode::Exclude))
            .label(t!("Select the objects that do not match"))
            .text_size(12)
            .size(14)
            .on_toggle(|on| {
                Message::QSelect(QSelectMsg::SetMode(if on {
                    QSelectMode::Exclude
                } else {
                    QSelectMode::Include
                }))
            }),
    ];
    // What of the matches: them whole, or their parts of one kind.
    if transparent_for.is_none() && state.target == QSelectTarget::Selection {
        result
            .push(Space::new().height(10))
            .push(heading(t!("Select")))
            .push(Space::new().height(5))
            .push(segmented(
                [
                    (QSelectParts::Objects, t!("Objects")),
                    (QSelectParts::Vertices, t!("Vertices")),
                    (QSelectParts::Edges, t!("Edges")),
                    (QSelectParts::Faces, t!("Faces")),
                ]
                .into_iter()
                .map(|(value, caption)| {
                    (Message::QSelect(QSelectMsg::SetParts(value)), caption, state.parts == value)
                })
                .collect(),
                sizing,
            ))
    } else {
        result
    }
}

/// The target below the result options: the selection or a saved set.
fn with_target<'a>(
    result: iced::widget::Column<'a, Message>,
    state: &'a crate::app::QSelectState,
    row_info: &crate::app::commands::SetTargetRow,
    sizing: ModalSizing,
) -> iced::widget::Column<'a, Message> {
    let mut result = result
        .push(Space::new().height(10))
        .push(heading(t!("Target")));
    result = result.push(Space::new().height(5)).push(segmented(
        vec![
            (
                Message::QSelect(QSelectMsg::SetTarget(QSelectTarget::Selection)),
                t!("Selection"),
                state.target == QSelectTarget::Selection,
            ),
            (
                Message::QSelect(QSelectMsg::SetTarget(QSelectTarget::Set)),
                t!("Selection set"),
                state.target == QSelectTarget::Set,
            ),
        ],
        sizing,
    ));
    if state.target == QSelectTarget::Set {
        result = result.push(Space::new().height(5)).push(
            text_input(t!("Name of the set").as_ref(), &state.set_name)
                .on_input(|name| Message::QSelect(QSelectMsg::SetSetName(name)))
                .size(12)
                .width(field_width(sizing)),
        );
        if !row_info.suggestions.is_empty() {
            let mut names = row![].spacing(4);
            for name in &row_info.suggestions {
                names = names.push(
                    button(text(name.clone()).size(11))
                        .on_press(Message::QSelect(QSelectMsg::SetSetName(name.clone())))
                        .style(button_style(false))
                        .padding([2, 8]),
                );
            }
            result = result.push(Space::new().height(4)).push(names);
        }
    }
    result
}

/// Advanced, Cancel and the button that applies the result.
fn footer<'a>(
    state: &'a crate::app::QSelectState,
    transparent_for: Option<&str>,
    set_target: Option<&crate::app::commands::SetTargetRow>,
    sizing: ModalSizing,
) -> iced::widget::Row<'a, Message> {
    let can_select = state.sample.is_none()
        && state.editing_condition.is_none()
        && state.live_count > 0
        && !(state.conditions.is_empty()
            && state.property.is_some()
            && state.value.is_empty()
            && !matches!(state.operator, QSelectOp::Any));
    // A property chosen and no value yet, nothing else to go on (mockup).
    let waiting_for_value = state.conditions.is_empty()
        && state.property.is_some()
        && state.value.is_empty()
        && !matches!(state.operator, QSelectOp::Any);
    // With the Set target the button names the set, or says why it cannot.
    let to_set = set_target.filter(|_| state.target == QSelectTarget::Set);
    let set_blocked = to_set.is_some_and(|row_info| row_info.problem.is_some());
    let select = dialog_button_styled_opt(
        match (transparent_for, to_set) {
            _ if waiting_for_value => t!("Choose a value first"),
            (_, Some(row_info)) => {
                Cow::Owned(row_info.problem.clone().unwrap_or_else(|| {
                    crate::app::commands::set_target_caption(
                        state.result,
                        state.live_count,
                        &state.set_name,
                    )
                }))
            }
            (Some(command), None) => crate::tf!("Use {} in {}", state.live_count, command),
            (None, None) => crate::tf!("Select {}", state.live_count),
        },
        crate::ui::style::form::on_enter_maybe(
            (can_select && !set_blocked).then_some(Message::QSelect(QSelectMsg::Apply)),
        ),
        button::primary,
    );
    // The same conditions in FILTER, with groups and NOT (#2611).
    let advanced = button(
        row![
            crate::ui::icons::themed(crate::ui::icons::ST_FILTER, 13.0),
            text(t!("Advanced…")).size(12),
        ]
        .spacing(5)
        .align_y(iced::Alignment::Center),
    )
    .on_press_maybe(state.sample.is_none().then_some(Message::QSelect(QSelectMsg::Advanced)))
    .style(button::secondary)
    .padding([6, 12]);
    row![
        advanced,
        Space::new().width(field_width(sizing)),
        dialog_button(t!("Cancel"), Message::QSelect(QSelectMsg::Close), false),
        Space::new().width(8),
        select,
    ]
    .align_y(iced::Alignment::Center)
}

fn qselect_content<'a>(
    state: &'a crate::app::QSelectState,
    transparent_for: Option<&'a str>,
    set_target: Option<crate::app::commands::SetTargetRow>,
    types: &[(String, usize)],
    properties: &[crate::app::QSelectPropertyChoice],
    candidate_count: usize,
    sizing: ModalSizing,
) -> Element<'a, Message> {
    let conditions_block = match &state.sample {
        Some(sample) => sample_rows(sample, sizing),
        None => condition_list(state, sizing),
    };
    let result = result_options(state, transparent_for, sizing);
    let result = match &set_target {
        None => result,
        Some(row_info) => with_target(result, state, row_info, sizing),
    };
    // A half-made draft beside finished conditions is no error: Add stays
    // off until it is complete (#2611 mockup, States).
    let error = state.error.clone().or(if candidate_count == 0 {
        Some(t!("No objects are available in this scope.").into_owned())
    } else {
        // A value's problem shows under the value; a missing value is said
        // by the Select button.
        None
    });
    // Numbers compare as numbers: say so where it matters (mockup Sample).
    let numeric = state.conditions.iter().any(|c| {
        c.property
            .as_ref()
            .is_some_and(|p| matches!(p.editor, QSelectValueEditor::Number))
    });
    let divider = || container(iced::widget::rule::horizontal(1)).width(field_width(sizing));
    let panel_body = column![
        search_in(state, candidate_count, sizing),
        Space::new().height(10),
        divider(),
        Space::new().height(10),
        condition_fields(state, types, properties, sizing),
        Space::new().height(10),
        conditions_block,
        Space::new().height(10),
        live_result(state, candidate_count, sizing),
        if numeric {
            Element::from(
                muted(t!("Numbers compare as numbers: 3 also finds 3.0000.")).width(sizing.width),
            )
        } else {
            Element::from(Space::new().height(0))
        },
        Space::new().height(10),
        result,
        Space::new().height(8),
        match error {
            Some(message) =>
                text(message)
                    .size(11)
                    .style(|theme: &Theme| iced::widget::text::Style {
                        color: Some(theme.palette().danger.base.color),
                    }),
            None => text("").size(11),
        },
        Space::new().height(8),
        footer(state, transparent_for, set_target.as_ref(), sizing),
    ]
    .spacing(0)
    .width(sizing.width)
    .height(sizing.height);

    container(panel_body)
        .padding(16)
        .width(sizing.width)
        .height(sizing.height)
        .style(|theme: &Theme| {
            let palette = theme.palette();
            container::Style {
                background: Some(Background::Color(palette.background.weak.color)),
                border: Border {
                    color: palette.background.neutral.color,
                    width: 1.0,
                    radius: 6.0.into(),
                },
                ..Default::default()
            }
        })
        .into()
}

fn qselect_color_swatch(value: &str) -> Option<Color> {
    use document::types::Color as AcadColor;

    let color = crate::entities::common::parse_color(value);
    let rgb = match color {
        Some(AcadColor::Index(index)) => document::types::aci_to_rgb(index),
        Some(AcadColor::Rgb { r, g, b }) => Some((r, g, b)),
        _ => {
            let mut parts = value.split(',').map(str::trim);
            match (parts.next(), parts.next(), parts.next(), parts.next()) {
                (Some(r), Some(g), Some(b), None) => {
                    Some((r.parse().ok()?, g.parse().ok()?, b.parse().ok()?))
                }
                _ => None,
            }
        }
    }?;
    Some(Color::from_rgb8(rgb.0, rgb.1, rgb.2))
}

/// One condition as a line: "Line · Layer = FAL*".
fn qselect_condition_summary(condition: &crate::app::QSelectCondition) -> String {
    let type_label = condition
        .type_filter
        .as_deref()
        .map(qselect_type_label)
        .unwrap_or_else(|| t!(QSELECT_ANY_TYPE).into_owned());
    match &condition.property {
        None => type_label,
        Some(_) if condition.operator == QSelectOp::Any => type_label,
        Some(property) => {
            let op = match condition.operator {
                QSelectOp::Eq => "=",
                QSelectOp::Neq => "!=",
                QSelectOp::Gt => ">",
                QSelectOp::Ge => ">=",
                QSelectOp::Lt => "<",
                QSelectOp::Le => "<=",
                QSelectOp::Any => "",
            };
            format!("{type_label} · {property} {op} {}", condition.value)
        }
    }
}
