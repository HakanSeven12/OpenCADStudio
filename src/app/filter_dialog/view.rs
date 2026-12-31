use super::*;
use crate::t;
use crate::ui::style::form::{button_style, dialog_button, dialog_button_styled_opt};
use iced::widget::{
    button, checkbox, column, container, row, scrollable, text, text_input, Space,
};
use iced::{Background, Border, Element, Fill, Length, Theme};
use std::borrow::Cow;

/// Width of the scroll bar lane and the gap between it and the rows.
pub(super) const LANE_BAR_W: f32 = 8.0;
pub(super) const LANE_GAP: f32 = 6.0;

/// A list scrolled with an embedded bar: the bar takes its own lane
/// beside the rows instead of floating over the end of each row.
pub(super) fn lane_scrollable<'a, M: 'a>(
    content: impl Into<Element<'a, M>>,
) -> iced::widget::Scrollable<'a, M> {
    scrollable(content).direction(lane_direction())
}

pub(super) fn lane_direction() -> iced::widget::scrollable::Direction {
    iced::widget::scrollable::Direction::Vertical(
        iced::widget::scrollable::Scrollbar::new()
            .width(LANE_BAR_W)
            .scroller_width(LANE_BAR_W)
            .spacing(LANE_GAP),
    )
}

const ANY_TYPE: &str = "(Any type)";
const TYPE_ONLY: &str = "(type only)";

fn type_label(name: &str) -> String {
    if name == "Insert" {
        t!("Block Reference").into_owned()
    } else {
        t!(name).into_owned()
    }
}

fn muted<'a>(s: impl Into<Cow<'static, str>>) -> iced::widget::Text<'a> {
    text(s.into())
        .size(11)
        .style(|theme: &Theme| iced::widget::text::Style {
            color: Some(crate::ui::style::readable::muted_text(theme)),
        })
}

fn panel_style(theme: &Theme) -> container::Style {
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
}

/// A group's frame: a border, the dialog's own background (mockup).
fn frame_style(theme: &Theme) -> container::Style {
    container::Style {
        border: Border {
            color: theme.palette().background.neutral.color,
            width: 1.0,
            radius: 4.0.into(),
        },
        ..Default::default()
    }
}

/// The NOT toggle's width, shared with the column header.
const NOT_W: f32 = 48.0;
/// The conditions list and the Live result panel keep these heights in
/// the measuring copy, so the dialog does not resize as the filter changes.
const ROWS_H: f32 = 280.0;
const LIVE_H: f32 = 380.0;

/// NOT: on, an accent border and text; off, a quiet button (mockup).
fn not_style(on: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme: &Theme, status| {
        let palette = theme.palette();
        button::Style {
            background: Some(Background::Color(
                if matches!(status, button::Status::Hovered) {
                    palette.background.strong.color
                } else {
                    palette.background.weak.color
                },
            )),
            text_color: if on {
                palette.primary.base.color
            } else {
                crate::ui::style::readable::muted_text(theme)
            },
            border: Border {
                color: if on {
                    palette.primary.base.color
                } else {
                    palette.background.neutral.color
                },
                width: 1.0,
                radius: 3.0.into(),
            },
            ..Default::default()
        }
    }
}

fn msg(m: FilterMsg) -> Message {
    Message::FilterDialog(m)
}

/// "all of these" / "any of these".
fn match_picker<'a>(mode: Match, on: impl Fn(Match) -> Message + 'a) -> Element<'a, Message> {
    let label = |m: &Match| match m {
        Match::All => t!("all of these").into_owned(),
        Match::Any => t!("any of these").into_owned(),
    };
    crate::ui::dropdown_list::pick_list(Some(mode), vec![Match::All, Match::Any], label)
        .on_select(on)
        .text_size(12)
        .width(Length::Fixed(130.0))
        .into()
}

fn op_label(op: &Op) -> String {
    use super::super::QSelectOp;
    let qs = match op {
        Op::Any => QSelectOp::Any,
        Op::Eq => QSelectOp::Eq,
        Op::Ne => QSelectOp::Neq,
        Op::Gt => QSelectOp::Gt,
        Op::Ge => QSelectOp::Ge,
        Op::Lt => QSelectOp::Lt,
        Op::Le => QSelectOp::Le,
    };
    qs.to_string()
}

fn add_button<'a>(caption: Cow<'static, str>, message: Message) -> Element<'a, Message> {
    button(
        row![
            crate::ui::icons::themed(crate::ui::icons::PLUS, 11.0),
            text(caption).size(12)
        ]
        .spacing(4)
        .align_y(iced::Alignment::Center),
    )
    .on_press(message)
    .style(button::secondary)
    .padding([4, 10])
    .into()
}

fn condition_row<'a>(
    state: &'a FilterDialogState,
    row_id: FilterRow,
    condition: &'a Condition,
) -> Element<'a, Message> {
    let edit = move |e: FilterRowEdit| msg(FilterMsg::Edit(row_id, e));
    let not = button(text(t!("Not")).size(11).align_x(iced::Center))
        .on_press(edit(FilterRowEdit::Not(!condition.negate)))
        .style(not_style(condition.negate))
        .padding([4, 6])
        .width(Length::Fixed(NOT_W));

    let mut type_options = vec![ANY_TYPE.to_string()];
    type_options.extend(state.types.iter().map(|(t, _)| t.clone()));
    if let Some(t) = &condition.type_filter {
        if !type_options.contains(t) {
            type_options.push(t.clone());
        }
    }
    let counts: std::collections::HashMap<String, usize> =
        state.types.iter().cloned().collect();
    let type_picker = crate::ui::dropdown_list::pick_list(
        Some(
            condition
                .type_filter
                .clone()
                .unwrap_or_else(|| ANY_TYPE.to_string()),
        ),
        type_options,
        move |name: &String| match counts.get(name) {
            Some(n) => format!("{}  ({n})", type_label(name)),
            None if name == ANY_TYPE => t!(ANY_TYPE).into_owned(),
            None => type_label(name),
        },
    )
    .on_select(move |picked: String| {
        edit(FilterRowEdit::Type((picked != ANY_TYPE).then_some(picked)))
    })
    .text_size(12)
    .width(Length::Fixed(150.0));

    let properties = state.properties_for(condition.type_filter.as_deref());
    let mut property_options = if state.layer_filter.is_some() {
        Vec::new()
    } else {
        vec![(String::new(), t!(TYPE_ONLY).into_owned())]
    };
    property_options.extend(
        properties
            .iter()
            .map(|p| (p.field.clone(), p.label.clone())),
    );
    let ids: Vec<String> = property_options.iter().map(|(id, _)| id.clone()).collect();
    let labels: std::collections::HashMap<String, String> =
        property_options.into_iter().collect();
    let property_picker = crate::ui::dropdown_list::pick_list(
        Some(condition.property.clone().unwrap_or_default()),
        ids,
        move |id: &String| labels.get(id).cloned().unwrap_or_else(|| id.clone()),
    )
    .on_select(move |id: String| edit(FilterRowEdit::Property((!id.is_empty()).then_some(id))))
    .text_size(12)
    .width(Length::Fixed(150.0));

    let number = condition.property.as_deref().is_some_and(|id| {
        properties.iter().any(|p| {
            p.field == id && matches!(p.editor, super::super::QSelectValueEditor::Number)
        })
    });
    let mut ops = vec![Op::Eq, Op::Ne];
    if number {
        ops.extend([Op::Gt, Op::Ge, Op::Lt, Op::Le]);
    }
    ops.push(Op::Any);
    let has_property = condition.property.is_some();
    let op_cell: Element<'a, Message> = if has_property {
        crate::ui::dropdown_list::pick_list(Some(condition.op), ops, op_label)
            .on_select(move |op| edit(FilterRowEdit::Op(op)))
            .text_size(12)
            .width(Length::Fixed(140.0))
            .into()
    } else {
        Space::new().width(Length::Fixed(140.0)).into()
    };
    let choices = condition.property.as_deref().and_then(|id| {
        properties.iter().find_map(|p| match &p.editor {
            super::super::QSelectValueEditor::Choice(options) if p.field == id => {
                Some(options.clone())
            }
            _ => None,
        })
    });
    let value_cell: Element<'a, Message> = if !has_property || condition.op == Op::Any {
        Space::new().width(Fill).into()
    } else if let Some(options) = choices {
        let selected = (!condition.value.is_empty()).then(|| condition.value.clone());
        crate::ui::dropdown_list::pick_list(selected, options, |value: &String| {
            match value.as_str() {
                "1" => t!("Yes").into_owned(),
                "0" => t!("No").into_owned(),
                other => other.to_string(),
            }
        })
        .on_select(move |v| edit(FilterRowEdit::Value(v)))
        .text_size(12)
        .width(Fill)
        .into()
    } else if has_property {
        text_input("", &condition.value)
            .on_input(move |v| edit(FilterRowEdit::Value(v)))
            .size(12)
            .width(Fill)
            .into()
    } else {
        Space::new().width(Fill).into()
    };
    let remove = button(crate::ui::icons::themed(crate::ui::icons::CLOSE, 12.0))
        .on_press(edit(FilterRowEdit::Remove))
        .style(button::text)
        .padding([4, 6]);
    let mut cells = row![not].spacing(6).align_y(iced::Alignment::Center);
    if state.layer_filter.is_none() {
        cells = cells.push(type_picker);
    }
    cells
        .push(property_picker)
        .push(op_cell)
        .push(value_cell)
        .push(remove)
        .into()
}

/// The From object tick list, found by id in the layout test.
pub(in crate::app) const SAMPLE_LIST_ID: &str = "FILTER_SAMPLE_LIST";

pub(in crate::app) fn content<'a>(
    state: &'a FilterDialogState,
    set_target: Option<&crate::app::commands::SetTargetRow>,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let layers_mode = state.layer_filter.is_some();
    let saved_row = saved_filters_row(state);

    let rows = condition_rows(state);
    let add_buttons = add_row_buttons(state);
    let reads = read_back(state);
    let rows_area = rows_area(state, rows, sizing);
    let editor = column![rows_area, add_buttons, reads,]
        .spacing(8)
        .width(Fill);

    let live = live_panel(state, sizing);

    let problem = state.problem();
    let footer = footer(state, set_target, problem.is_some());
    let target_row = target_row(state, set_target);
    let mut body = column![].spacing(10);
    if !layers_mode {
        body = body.push(saved_row);
        if state.scope == QSelectScope::CurrentSelection {
            body = body.push(crate::ui::live_result::selection_note(
                state.candidate_count,
                msg(FilterMsg::Scope(QSelectScope::CurrentSpace)),
            ));
        }
    }
    if let Some(name) = &state.layer_filter {
        body = body.push(layer_name_row(state, name));
    }
    let body = body
        .extend([
            row![editor, live].spacing(12).into(),
            match problem {
                Some(problem) => {
                    text(problem)
                        .size(11)
                        .style(|theme: &Theme| iced::widget::text::Style {
                            color: Some(theme.palette().danger.base.color),
                        })
                }
                None => text("").size(11),
            }
            .into(),
            target_row,
            footer,
        ])
        .width(sizing.width)
        .height(sizing.height);
    container(body)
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

/// Search in: the space, or the selection.
fn scope_row(state: &FilterDialogState) -> Element<'_, Message> {
    let mut scope_row = row![text(t!("Search in")).size(12)]
        .spacing(4)
        .align_y(iced::Alignment::Center);
    for scope in [QSelectScope::CurrentSpace, QSelectScope::CurrentSelection] {
        let caption = match scope {
            QSelectScope::CurrentSelection => t!("Selection"),
            _ => Cow::Owned(scope.to_string()),
        };
        scope_row = scope_row.push(
            button(text(caption).size(12))
                .on_press(msg(FilterMsg::Scope(scope)))
                .style(button_style(state.scope == scope))
                .padding([4, 10]),
        );
    }
    // Window…: pick the objects to search in (#2611 mockup).
    scope_row
        .push(
            button(text(t!("Window…")).size(12))
                .on_press(msg(FilterMsg::Window))
                .style(button_style(false))
                .padding([4, 10]),
        )
        .into()
}

/// The saved filters (kept in the drawing), with Search in beside them.
fn saved_filters_row(state: &FilterDialogState) -> Element<'_, Message> {
    let icon_button = |icon: &'static [u8], tip: Cow<'static, str>, on: Option<Message>| {
        iced::widget::tooltip(
            button(crate::ui::icons::themed(icon, 13.0))
                .on_press_maybe(on)
                .style(button::secondary)
                .padding([5, 8]),
            container(text(tip).size(11))
                .padding([3, 7])
                .style(panel_style),
            iced::widget::tooltip::Position::Bottom,
        )
    };
    let mut saved_row = row![text(t!("Saved")).size(12)]
        .spacing(6)
        .align_y(iced::Alignment::Center);
    // The first entry is the start state; the name beside it is
    // typed in place: a new name makes a filter, a loaded one
    // edited shows "name *".
    let new_label = t!("(new filter)").into_owned();
    let mut entries = vec![new_label.clone()];
    entries.extend(state.saved.iter().cloned());
    saved_row = saved_row.push(
        crate::ui::dropdown_list::pick_list(
            Some(state.saved_name.clone().unwrap_or_else(|| new_label.clone())),
            entries,
            |name: &String| name.clone(),
        )
        .on_select(move |name| {
            if name == new_label {
                msg(FilterMsg::NewFilter)
            } else {
                msg(FilterMsg::Saved(name))
            }
        })
        .text_size(12)
        .width(Length::Fixed(200.0)),
    );
    let typed = state
        .save_as
        .clone()
        .unwrap_or_else(|| state.saved_name.clone().unwrap_or_default());
    saved_row = saved_row.push(
        text_input(&t!("Name"), &typed)
            .on_input(|v| msg(FilterMsg::SaveAs(Some(v))))
            .on_submit(msg(FilterMsg::Save))
            .size(12)
            .width(Length::Fixed(150.0)),
    );
    if state.saved_snapshot.as_ref().is_some_and(|s| *s != state.filter) {
        saved_row = saved_row.push(text("*").size(12));
    }
    saved_row = saved_row
        .push(icon_button(
            crate::ui::icons::SAVE,
            t!("Save"),
            Some(msg(FilterMsg::Save)),
        ))
        .push(icon_button(
            crate::ui::icons::COPY,
            t!("Save As"),
            Some(msg(FilterMsg::SaveCopy)),
        ))
        .push(icon_button(
            crate::ui::icons::TRASH,
            t!("Delete"),
            state
                .saved_name
                .is_some()
                .then_some(msg(FilterMsg::DeleteSaved)),
        ));
    // Saved filters to and from a file, for another drawing (#2611).
    #[cfg(not(target_arch = "wasm32"))]
    {
        saved_row = saved_row
            .push(Space::new().width(6))
            .push(icon_button(
                crate::ui::icons::IMPORT,
                t!("Import"),
                Some(msg(FilterMsg::Import)),
            ))
            .push(icon_button(
                crate::ui::icons::FILE_EXPORT,
                t!("Export"),
                (!state.saved.is_empty()).then_some(msg(FilterMsg::Export)),
            ));
    }
    // Where they are kept, said quietly (#2611: no popup); Search in on
    // the same bar, as in the mockup.
    // In a narrow window Search in wraps to a second row instead of
    // being squeezed out of sight.
    row![
        saved_row.push(muted(t!("Saved in this drawing"))),
        scope_row(state)
    ]
    .spacing(16)
    .wrap()
    .vertical_spacing(4)
    .into()
}

/// The filter's rows and groups, under their column heads.
fn condition_rows(state: &FilterDialogState) -> iced::widget::Column<'_, Message> {
    let layers_mode = state.layer_filter.is_some();
    let intro = if layers_mode {
        t!("Show layers that match")
    } else {
        t!("Select objects that match")
    };
    let head = |label: Cow<'static, str>, w: Length| -> Element<'_, Message> {
        muted(label).width(w).into()
    };
    let mut header = row![head(t!("NOT"), Length::Fixed(NOT_W))]
        .spacing(6)
        .align_y(iced::Alignment::Center);
    if !layers_mode {
        header = header.push(head(t!("Type"), Length::Fixed(150.0)));
    }
    let header = header
        .push(head(
            if layers_mode {
                t!("Layer property")
            } else {
                t!("Property")
            },
            Length::Fixed(150.0),
        ))
        .push(head(t!("Op"), Length::Fixed(140.0)))
        .push(
            row![muted(t!("Value")), crate::ui::live_result::pattern_help()]
                .spacing(2)
                .align_y(iced::Alignment::Center)
                .width(Fill),
        );
    let mut rows = column![
        row![
            text(intro).size(12),
            match_picker(state.filter.root, |m| msg(FilterMsg::Root(m))),
        ]
        .spacing(8)
        .align_y(iced::Alignment::Center),
        header,
    ]
    .spacing(6);
    for (index, item) in state.filter.items.iter().enumerate() {
        match item {
            Item::Condition(condition) => {
                rows = rows.push(condition_row(state, FilterRow::Root(index), condition));
            }
            Item::Group(group) => {
                let mut inner = column![row![
                    text(t!("Group: match")).size(12),
                    match_picker(group.mode, move |m| msg(FilterMsg::GroupMode(index, m))),
                    Space::new().width(Fill),
                    button(crate::ui::icons::themed(crate::ui::icons::TRASH, 12.0))
                        .on_press(msg(FilterMsg::GroupRemove(index)))
                        .style(button::text)
                        .padding([4, 6]),
                ]
                .spacing(8)
                .align_y(iced::Alignment::Center)]
                .spacing(6);
                for (i, condition) in group.conditions.iter().enumerate() {
                    inner =
                        inner.push(condition_row(state, FilterRow::Group(index, i), condition));
                }
                inner = inner.push(add_button(
                    t!("Condition"),
                    msg(FilterMsg::AddCondition(Some(index))),
                ));
                // A frame, no colour of its own (#2611).
                rows = rows.push(container(inner).padding(8).width(Fill).style(frame_style));
            }
        }
    }
    rows
}

/// The buttons that add rows.
fn add_row_buttons(state: &FilterDialogState) -> Element<'_, Message> {
    let mut add_buttons = row![
        add_button(t!("Condition"), msg(FilterMsg::AddCondition(None))),
        add_button(t!("Group"), msg(FilterMsg::AddGroup)),
    ]
    .spacing(6);
    if state.layer_filter.is_some() {
        // Rows from a layer's properties (#2610 mockup: From layer).
        let names: Vec<String> = state.all_layers.clone();
        add_buttons = add_buttons.push(
            crate::ui::dropdown_list::pick_list(None::<String>, names, |n: &String| n.clone())
                .on_select(|n| msg(FilterMsg::FromLayer(n)))
                .placeholder(t!("From layer").into_owned())
                .text_size(12)
                .width(Length::Fixed(170.0)),
        );
    } else {
        // Rows from a picked object's properties (#2611).
        add_buttons = add_buttons.push(
            button(
                row![
                    crate::ui::icons::themed(crate::ui::icons::EYEDROPPER, 12.0),
                    text(t!("From object")).size(12)
                ]
                .spacing(5)
                .align_y(iced::Alignment::Center),
            )
            .on_press(msg(FilterMsg::PickObject))
            .style(button_style(false))
            .padding([4, 10]),
        );
    }
    add_buttons.into()
}

/// The filter read back as a sentence.
fn read_back(state: &FilterDialogState) -> Element<'_, Message> {
    let property_label = |id: &str| -> String {
        state
            .properties
            .iter()
            .flat_map(|(_, list)| list.iter())
            .find(|p| p.field == id)
            .map(|p| p.label.clone())
            .unwrap_or_else(|| id.to_string())
    };
    let type_label_fn = |t: &str| type_label(t);
    let sentence = crate::filter::describe::describe(
        &state.filter,
        &crate::filter::describe::Labels {
            type_label: &type_label_fn,
            property_label: &property_label,
        },
    );
    container(
        row![
            muted(t!("Reads:")),
            crate::ui::live_result::reads(
                sentence,
                &[
                    t!("and").into_owned(),
                    t!("or").into_owned(),
                    t!("not").into_owned(),
                ],
            ),
        ]
        .spacing(6)
        .align_y(iced::Alignment::Start),
    )
    .padding([6, 8])
    .width(Fill)
    .style(panel_style)
    .into()
}

/// The filter's rows, or the picked object's properties in their place.
fn rows_area<'a>(
    state: &'a FilterDialogState,
    rows: iced::widget::Column<'a, Message>,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    // After From object: the picked object's properties to tick, in
    // place of the rows until they are added or dropped.
    match &state.sample {
        Some(sample) => {
            let mut ticks = column![].spacing(4);
            for (index, (condition, ticked)) in sample.rows.iter().enumerate() {
                let label = match &condition.property {
                    None => type_label(&sample.type_name),
                    Some(property) => format!("{} = {}", property.label, condition.value),
                };
                ticks = ticks.push(
                    checkbox(*ticked)
                        .label(label)
                        .text_size(12)
                        .size(14)
                        .on_toggle(move |_| msg(FilterMsg::SampleToggle(index))),
                );
            }
            column![
                text(crate::tf!(
                    "Properties of the picked {}",
                    type_label(&sample.type_name)
                ))
                .size(12),
                // The list fills the editor's width, the scroll bar at
                // its right edge with room kept for it (it sat in a
                // narrow column beside empty space).
                lane_scrollable(ticks.width(Fill))
                .id(iced::widget::Id::new(SAMPLE_LIST_ID))
                .width(Fill)
                .height(if sizing.height == Length::Fill {
                    Length::Fill
                } else {
                    Length::Fixed(240.0)
                }),
                row![dialog_button(
                    t!("Done"),
                    // Done is the only way out of the sample list:
                    // Escape presses it too.
                    crate::ui::style::form::on_escape_first(
                        crate::ui::style::form::on_enter_first(msg(FilterMsg::SampleDone)),
                    ),
                    true
                )]
                .spacing(6),
            ]
            .spacing(8)
            .width(Fill)
            .into()
        }
        // As tall as the rows (B3: the dialog fits its content), up to a
        // limit; a dialog the user made taller gives them the room.
        None => {
            let list = lane_scrollable(rows);
            if sizing.height == Length::Fill {
                list.height(Fill).into()
            } else {
                // A fixed height in the measuring copy: the
                // dialog keeps its size while conditions come and go;
                // the rows scroll inside it.
                list.height(Length::Fixed(ROWS_H)).into()
            }
        }
    }
}

/// How much matches now, by type and layer.
fn live_panel(
    state: &FilterDialogState,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'_, Message> {
    let layers_mode = state.layer_filter.is_some();
    // A line per type or layer: a click shows only those, again shows
    // all of them.
    let bucket_line =
        |label: String, count: usize, bucket: FilterBucket| -> Element<'_, Message> {
            let on = state.focus.as_ref() == Some(&bucket);
            let next = (!on).then_some(bucket);
            crate::ui::live_result::bucket(
                label,
                count,
                state.live_count,
                on,
                msg(FilterMsg::Focus(next)),
            )
        };
    let mut live = column![
        row![
            text(t!("Live result")).size(12).width(Fill),
            crate::ui::kit::tooltip(
                crate::ui::live_result::show_toggle(
                    state.show,
                    t!("Show").into_owned(),
                    msg(FilterMsg::Show(!state.show)),
                ),
                t!("Highlights the matching objects in the drawing").into_owned(),
                crate::ui::kit::TipPosition::Bottom,
            ),
        ]
        .align_y(iced::Alignment::Center),
        crate::ui::live_result::big_count(
            state.live_count,
            if layers_mode {
                crate::tf!(
                    "of {} layers",
                    crate::ui::live_result::fmt_count(state.candidate_count)
                )
            } else {
                crate::tf!(
                    "of {}",
                    crate::ui::live_result::fmt_count(state.candidate_count)
                )
            },
        ),
        crate::ui::live_result::track(state.live_count, state.candidate_count, true),
    ]
    .push(if state.live_count == 0 {
        Element::from(muted(t!("No match")))
    } else {
        Element::from(Space::new().height(0))
    })
    .spacing(6)
    .width(Length::Fixed(240.0))
    .height(if sizing.height == Length::Fill && layers_mode {
        Length::Fill
    } else {
        Length::Shrink
    });
    if !layers_mode {
        live = live.push(muted(t!("By type")));
    }
    for (t, n) in &state.by_type {
        live = live.push(bucket_line(
            type_label(t),
            *n,
            FilterBucket::Type(t.clone()),
        ));
    }
    if layers_mode {
        // The layers themselves, each with why it is in (mockup).
        live = live.push(muted(t!("Matching layers")));
        let mut names = column![].spacing(2);
        for (at, (l, _)) in state.by_layer.iter().enumerate() {
            let reason = state.layer_reasons.get(at).cloned().unwrap_or_default();
            names = names.push(
                row![
                    text(crate::ui::text_util::elide(l, 18))
                        .size(11)
                        .width(Fill)
                        .wrapping(iced::widget::text::Wrapping::None),
                    muted(reason)
                ]
                .spacing(6),
            );
        }
        // A long list scrolls: at its natural size the dialog keeps a
        // modest height, and a dialog made taller gives the list the room
        // (it filled the screen and could not be made smaller).
        // The bar has its own lane: it covered the end of each row.
        let names = names.width(Fill);
        live = live.push(lane_scrollable(names).height(if sizing.height == Length::Fill {
            Length::Fill
        } else {
            Length::Fixed(190.0)
        }));
        live = live.push(
            text(t!(
                "The filter stays live: a new layer that matches shows up in it on its own."
            ))
            .size(11)
            .style(|theme: &Theme| iced::widget::text::Style {
                color: Some(crate::ui::style::readable::hint_text(theme)),
            }),
        );
    } else {
        live = live.push(muted(t!("By layer")));
        for (l, n) in &state.by_layer {
            live = live.push(bucket_line(l.clone(), *n, FilterBucket::Layer(l.clone())));
        }
        // The result's layers in the Layer manager (#2610).
        live = live.push(
            button(text(t!("Open in Layer manager")).size(11))
                .on_press_maybe((state.live_count > 0).then_some(msg(FilterMsg::ShowLayers)))
                .style(button::secondary)
                .padding([3, 8]),
        );
        live = live.push(
            text(t!(
                "Click a row to show only that type or layer in the drawing."
            ))
            .size(11)
            .style(|theme: &Theme| iced::widget::text::Style {
                color: Some(crate::ui::style::readable::hint_text(theme)),
            }),
        );
    }
    // Fixed height in the measuring copy: the Live result
    // changing ("No match", more types) never resizes the dialog; a long
    // list scrolls inside the panel.
    let live: Element<'_, Message> = if layers_mode {
        live.into()
    } else {
        // The bar takes its own lane: floating, it covered the counts and
        // the Show button.
        lane_scrollable(live).height(Fill).into()
    };
    container(live)
        .padding(10)
        .height(if sizing.height == Length::Fill {
            Fill
        } else {
            Length::Fixed(LIVE_H)
        })
        .style(panel_style)
        .into()
}

/// What to do with the matches, and the buttons.
fn footer<'a>(
    state: &'a FilterDialogState,
    set_target: Option<&crate::app::commands::SetTargetRow>,
    has_problem: bool,
) -> Element<'a, Message> {
    let mut result_row = row![].spacing(2);
    for (value, caption) in [
        (QSelectResult::New, t!("New selection")),
        (QSelectResult::Add, t!("Add")),
        (QSelectResult::Remove, t!("Remove")),
    ] {
        result_row = result_row.push(
            button(text(caption).size(12))
                .on_press(msg(FilterMsg::Result(value)))
                .style(button_style(state.result == value))
                .padding([4, 10]),
        );
    }
    // With the Set target the button names the set, or says why it cannot.
    let to_set = set_target.filter(|_| state.target == QSelectTarget::Set);
    let set_blocked = to_set.is_some_and(|row_info| row_info.problem.is_some());
    let select = dialog_button_styled_opt(
        match (&state.for_command, to_set) {
            (_, Some(row_info)) => Cow::Owned(row_info.problem.clone().unwrap_or_else(|| {
                crate::app::commands::set_target_caption(
                    state.result,
                    state.live_count,
                    &state.set_name,
                )
            })),
            (Some(command), None) => crate::tf!("Use {} in {}", state.live_count, command),
            (None, None) => crate::tf!("Select {}", state.live_count),
        },
        crate::ui::style::form::on_enter_maybe(
            (!has_problem && !set_blocked && state.live_count > 0)
                .then_some(msg(FilterMsg::Apply)),
        ),
        button::primary,
    );
    let footer = row![
        result_row,
        checkbox(state.invert)
            .label(t!("Select the objects that do not match"))
            .text_size(12)
            .size(14)
            .on_toggle(|on| msg(FilterMsg::Invert(on))),
        Space::new().width(Fill),
        dialog_button(t!("Cancel"), msg(FilterMsg::Close), false),
        select,
    ]
    .spacing(10)
    .align_y(iced::Alignment::Center);

    // Layer mode: the filter's name and Save filter instead.
    match &state.layer_filter {
        Some(name) => row![
            button(text(t!("Filter objects on these layers…")).size(12))
                .on_press_maybe(
                    (state.live_count > 0).then_some(msg(FilterMsg::ObjectsOnLayers))
                )
                .style(button::secondary)
                .padding([4, 10]),
            Space::new().width(Fill),
            dialog_button(t!("Cancel"), msg(FilterMsg::Close), false),
            dialog_button_styled_opt(
                t!("Save filter"),
                crate::ui::style::form::on_enter_maybe(
                    (!name.trim().is_empty() && !has_problem)
                        .then_some(msg(FilterMsg::SaveLayerFilter)),
                ),
                button::primary,
            ),
        ]
        .spacing(10)
        .align_y(iced::Alignment::Center)
        .into(),
        None => footer.into(),
    }
}

/// Target: the selection or a saved set.
fn target_row<'a>(
    state: &'a FilterDialogState,
    set_target: Option<&crate::app::commands::SetTargetRow>,
) -> Element<'a, Message> {
    match set_target {
        None => Space::new().height(0).into(),
        Some(row_info) => {
            let mut target_row = row![text(t!("Target")).size(12)]
                .spacing(4)
                .align_y(iced::Alignment::Center);
            for (value, caption) in [
                (QSelectTarget::Selection, t!("Selection")),
                (QSelectTarget::Set, t!("Selection set")),
            ] {
                target_row = target_row.push(
                    button(text(caption).size(12))
                        .on_press(msg(FilterMsg::Target(value)))
                        .style(button_style(state.target == value))
                        .padding([4, 10]),
                );
            }
            if state.target == QSelectTarget::Set {
                target_row = target_row.push(
                    text_input(t!("Name of the set").as_ref(), &state.set_name)
                        .on_input(|name| msg(FilterMsg::SetName(name)))
                        .size(12)
                        .width(200),
                );
                for name in &row_info.suggestions {
                    target_row = target_row.push(
                        button(text(name.clone()).size(11))
                            .on_press(msg(FilterMsg::SetName(name.clone())))
                            .style(button_style(false))
                            .padding([2, 8]),
                    );
                }
            }
            target_row.into()
        }
    }
}

/// The name of a layer filter, and the filter it is under.
fn layer_name_row<'a>(state: &'a FilterDialogState, name: &'a str) -> Element<'a, Message> {
    // The name on top, as in the mockup; without one it can't be
    // saved, and says so.
    let mut name_row = row![
        text(t!("Name")).size(12),
        text_input("", name)
            .on_input(|v| msg(FilterMsg::LayerName(v)))
            .on_submit(msg(FilterMsg::SaveLayerFilter))
            .size(12)
            .width(Length::Fixed(260.0)),
    ]
    .spacing(8)
    .align_y(iced::Alignment::Center);
    if name.trim().is_empty() {
        name_row = name_row.push(muted(t!("A name is needed to save the filter.")));
    }
    // Under: at the top, or under another filter (#2610).
    let mut options = vec![String::new()];
    options.extend(state.layer_filter_parents.iter().cloned());
    name_row = name_row
        .push(Space::new().width(Fill))
        .push(text(t!("Under")).size(12))
        .push(
            crate::ui::dropdown_list::pick_list(
                Some(state.layer_filter_parent.clone().unwrap_or_default()),
                options,
                |o: &String| {
                    if o.is_empty() {
                        t!("Property filters").into_owned()
                    } else {
                        o.clone()
                    }
                },
            )
            .on_select(|o| msg(FilterMsg::LayerParent(o)))
            .text_size(12)
            .width(Length::Fixed(200.0)),
        );
    name_row.into()
}
