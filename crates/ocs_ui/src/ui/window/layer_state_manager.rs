//! Layer State Manager — native DWG/DXF named layer-state UI.

use crate::ui::list_keys::{ListKeys, ListView};
use crate::ui::message::Message;

use crate::ui::messages::LayerStateLayerFlag;

use crate::ui::messages::LayerStateProperty;
use crate::t;
use crate::ui::properties::{LwItem, lw_options};
use crate::ui::style::form::{LABEL_WIDTH, hdivider};
use document::{LayerState, LayerStateMask};
use iced::widget::{Space, button, checkbox, column, container, row, scrollable, text, text_input};
use iced::{Background, Border, Element, Fill, Length, Theme};
use std::borrow::Cow;
use std::fmt;
use crate::ui::messages::ColorWindowMsg;

#[derive(Clone, PartialEq, Debug)]
struct TransparencyItem(Option<document::types::Transparency>);

impl fmt::Display for TransparencyItem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            None => write!(f, "{}", t!("Not set")),
            Some(value) => write!(f, "{}%", (value.as_percent() * 100.0).round() as u8),
        }
    }
}

fn transparency_options(current: Option<document::types::Transparency>) -> Vec<TransparencyItem> {
    let mut options = vec![TransparencyItem(None)];
    for percent in (0..=90).step_by(10) {
        options.push(TransparencyItem(Some(
            document::types::Transparency::from_percent(percent as f64 / 100.0),
        )));
    }
    let current = TransparencyItem(current);
    if !options.contains(&current) {
        options.insert(1, current);
    }
    options
}

fn muted(theme: &Theme) -> iced::widget::text::Style {
    iced::widget::text::Style {
        color: Some(crate::ui::style::readable::muted_text(theme)),
    }
}

fn list_style(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        if selected {
            button::primary(theme, status)
        } else {
            button::subtle(theme, status)
        }
    }
}

fn mask_summary(mask: LayerStateMask) -> String {
    let properties = [
        (LayerStateMask::ON, "On/Off"),
        (LayerStateMask::FROZEN, "Freeze"),
        (LayerStateMask::LOCKED, "Lock"),
        (LayerStateMask::PLOT, "Plot"),
        (LayerStateMask::NEW_VIEWPORT, "New VP Freeze"),
        (LayerStateMask::COLOR, "Color"),
        (LayerStateMask::LINE_TYPE, "Linetype"),
        (LayerStateMask::LINE_WEIGHT, "Lineweight"),
        (LayerStateMask::PLOT_STYLE, "Plot style"),
        (LayerStateMask::TRANSPARENCY, "Transparency"),
    ];
    properties
        .into_iter()
        .filter(|&(flag, _label)| mask.contains(flag))
        .map(|(_flag, label)| t!(label))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The id of the list of states, to scroll it to the row an arrow key
/// reaches.
pub fn list_id() -> iced::widget::Id {
    iced::widget::Id::new("layer-states-list")
}

/// The states the manager lists, in its order: those whose name or
/// description contains the search text.
pub fn shown_states<'s>(states: &'s [LayerState], filter: &str) -> Vec<&'s LayerState> {
    let query = filter.trim().to_lowercase();
    states
        .iter()
        .filter(|state| {
            query.is_empty()
                || state.name.to_lowercase().contains(&query)
                || state.description.to_lowercase().contains(&query)
        })
        .collect()
}

pub fn view_window<'a>(
    states: Vec<LayerState>,
    selected: Option<&'a str>,
    name: &'a str,
    description: &'a str,
    filter: &'a str,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let selected_state = selected.and_then(|selected| {
        states
            .iter()
            .find(|state| state.name.eq_ignore_ascii_case(selected))
    });
    let state_list = state_list(&states, selected, filter, sizing);

    let left = container(
        column![
            text_input(t!("Search layer states…").as_ref(), filter)
                .on_input(|v0| Message::LayerState(LayerStateMsg::ManagerFilter(v0)))
                .size(11)
                .padding([5, 8]),
            container(state_list)
                .width(sizing.width)
                .height(sizing.height)
                .padding(3)
                .style(|theme: &Theme| container::Style {
                    border: Border {
                        color: theme.palette().background.neutral.color,
                        width: 1.0,
                        radius: 3.0.into(),
                    },
                    ..Default::default()
                }),
        ]
        .spacing(8)
        .height(sizing.height),
    )
    .width(280)
    .height(sizing.height)
    .padding(iced::Padding {
        top: 12.0,
        right: 8.0,
        bottom: 12.0,
        left: 12.0,
    });

    let details = state_details(selected_state);

    let restore = if selected_state.is_some() {
        button(text(t!("Restore")).size(11))
            .on_press(Message::LayerState(LayerStateMsg::ManagerRestore))
            .style(button::primary)
    } else {
        button(text(t!("Restore")).size(11)).style(button::primary)
    };
    let delete = if selected_state.is_some() {
        button(text(t!("Delete")).size(11))
            .on_press(Message::LayerState(LayerStateMsg::ManagerDelete))
            .style(button::danger)
    } else {
        button(text(t!("Delete")).size(11)).style(button::danger)
    };
    let edit = if selected_state.is_some() {
        button(text(t!("Edit")).size(11))
            .on_press(Message::LayerState(LayerStateMsg::ManagerEdit))
            .style(button::secondary)
    } else {
        button(text(t!("Edit")).size(11)).style(button::secondary)
    };

    let right = container(
        column![
            row![
                button(text(t!("New")).size(11))
                    .on_press(Message::LayerState(LayerStateMsg::ManagerNew))
                    .style(button::secondary)
                    .padding([5, 12]),
                edit.padding([5, 12]),
                Space::new().width(sizing.width),
                restore.padding([5, 12]),
                delete.padding([5, 12]),
            ]
            .spacing(6)
            .align_y(iced::Center),
            hdivider(sizing.width),
            text(t!("Name")).size(10).style(muted),
            text_input(t!("Layer state name").as_ref(), name)
                .on_input(|v0| Message::LayerState(LayerStateMsg::ManagerName(v0)))
                .on_submit(Message::LayerState(LayerStateMsg::ManagerSave))
                .size(11)
                .padding([5, 8]),
            text(t!("Description")).size(10).style(muted),
            text_input(t!("Optional description").as_ref(), description)
                .on_input(|v0| Message::LayerState(LayerStateMsg::ManagerDescription(v0)))
                .size(11)
                .padding([5, 8]),
            Space::new().height(8),
            details,
            Space::new().height(sizing.height),
            text(t!("Layer states are stored inside the drawing and remain available after reopening it."))
                .size(10)
                .style(muted),
            button(text(if selected_state.is_some() {
                t!("Update from Drawing")
            } else {
                t!("Save New State")
            })
            .size(11))
            .on_press(Message::LayerState(LayerStateMsg::ManagerSave))
            .style(button::primary)
            .padding([6, 14]),
        ]
        .spacing(7)
        .height(sizing.height),
    )
    .width(sizing.width)
    .height(sizing.height)
    .padding([12, 12]);

    container(row![left, right].height(sizing.height))
        .width(sizing.width)
        .height(sizing.height)
        .into()
}

fn state_details(selected_state: Option<&LayerState>) -> iced::widget::Column<'static, Message> {
    if let Some(state) = selected_state {
        column![
            text(t!("Saved state details")).size(13),
            row![
                text(t!("Layers")).size(10).style(muted).width(LABEL_WIDTH),
                text(state.layers.len().to_string()).size(11),
            ]
            .spacing(8),
            row![
                text(t!("Current layer"))
                    .size(10)
                    .style(muted)
                    .width(LABEL_WIDTH),
                text(if state.current_layer.is_empty() {
                    "—".to_string()
                } else {
                    state.current_layer.clone()
                })
                .size(11),
            ]
            .spacing(8),
            text(t!("Restored properties")).size(10).style(muted),
            text(mask_summary(state.mask)).size(11),
        ]
        .spacing(7)
    } else {
        column![
            text(t!("New layer state")).size(13),
            text(t!(
                "Save captures the current settings of every layer in the drawing."
            ))
            .size(11)
            .style(muted),
        ]
        .spacing(7)
    }
}

/// The states the filter lets through, or why there are none.
fn state_list<'a>(
    states: &[LayerState],
    selected: Option<&str>,
    filter: &str,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let rows: Vec<Element<'_, Message>> = shown_states(states, filter)
        .into_iter()
        .map(|state| {
            let is_selected =
                selected.is_some_and(|selected| state.name.eq_ignore_ascii_case(selected));
            let subtitle = if state.description.is_empty() {
                t!("%{n} layers", n = state.layers.len()).to_string()
            } else {
                state.description.clone()
            };
            button(
                column![
                    text(state.name.clone()).size(12),
                    text(subtitle).size(10).style(muted),
                ]
                .spacing(2),
            )
            .on_press(Message::LayerState(LayerStateMsg::ManagerSelect(state.name.clone())))
            .style(list_style(is_selected))
            .padding([6, 9])
            .width(sizing.width)
            .into()
        })
        .collect();

    let empty: Element<'_, Message> = container(
        column![
            text(if states.is_empty() {
                t!("No layer states in this drawing")
            } else {
                t!("No matching layer states")
            })
            .size(11)
            .style(muted),
            text(t!("Choose New to capture the current layer settings."))
                .size(10)
                .style(muted),
        ]
        .spacing(4),
    )
    .padding(14)
    .into();

    if rows.is_empty() {
        empty
    } else {
        scrollable(column(rows).spacing(2))
            .id(list_id())
            .on_scroll(|viewport| {
                Message::LayerState(LayerStateMsg::ManagerListScrolled(ListView::from_viewport(
                    viewport,
                )))
            })
            .height(sizing.height)
            .into()
    }
}

fn mask_for(property: LayerStateProperty) -> LayerStateMask {
    match property {
        LayerStateProperty::On => LayerStateMask::ON,
        LayerStateProperty::Frozen => LayerStateMask::FROZEN,
        LayerStateProperty::Locked => LayerStateMask::LOCKED,
        LayerStateProperty::Plot => LayerStateMask::PLOT,
        LayerStateProperty::NewViewport => LayerStateMask::NEW_VIEWPORT,
        LayerStateProperty::Color => LayerStateMask::COLOR,
        LayerStateProperty::LineType => LayerStateMask::LINE_TYPE,
        LayerStateProperty::LineWeight => LayerStateMask::LINE_WEIGHT,
        LayerStateProperty::PlotStyle => LayerStateMask::PLOT_STYLE,
        LayerStateProperty::Transparency => LayerStateMask::TRANSPARENCY,
    }
}

fn mask_button<'a>(
    state: &LayerState,
    label: Cow<'static, str>,
    property: LayerStateProperty,
) -> Element<'a, Message> {
    let enabled = state.mask.contains(mask_for(property));
    button(
        row![
            text(if enabled { "✓" } else { " " }).size(10),
            text(label).size(10),
        ]
        .spacing(4)
        .align_y(iced::Center),
    )
    .on_press(Message::LayerState(LayerStateMsg::EditorMaskToggle(property)))
    .style(list_style(enabled))
    .padding([4, 7])
    .into()
}

fn bool_cell<'a>(
    value: bool,
    index: usize,
    flag: LayerStateLayerFlag,
    width: f32,
) -> Element<'a, Message> {
    container(
        checkbox(value)
            .on_toggle(move |_| Message::LayerState(LayerStateMsg::EditorLayerFlagToggle(index, flag)))
            .size(14),
    )
    .center_x(Length::Fixed(width))
    .width(Length::Fixed(width))
    .into()
}

fn editor_header<'a>() -> Element<'a, Message> {
    container(
        row![
            text(t!("Layer"))
                .size(10)
                .style(muted)
                .width(Length::Fixed(170.0)),
            text(t!("On"))
                .size(10)
                .style(muted)
                .width(Length::Fixed(44.0)),
            text(t!("Freeze"))
                .size(10)
                .style(muted)
                .width(Length::Fixed(54.0)),
            text(t!("Lock"))
                .size(10)
                .style(muted)
                .width(Length::Fixed(44.0)),
            text(t!("Plot"))
                .size(10)
                .style(muted)
                .width(Length::Fixed(44.0)),
            text(t!("New VP"))
                .size(10)
                .style(muted)
                .width(Length::Fixed(54.0)),
            text(t!("Color"))
                .size(10)
                .style(muted)
                .width(Length::Fixed(135.0)),
            text(t!("Linetype"))
                .size(10)
                .style(muted)
                .width(Length::Fixed(150.0)),
            text(t!("Lineweight"))
                .size(10)
                .style(muted)
                .width(Length::Fixed(115.0)),
            text(t!("Plot style"))
                .size(10)
                .style(muted)
                .width(Length::Fixed(135.0)),
            text(t!("Transparency"))
                .size(10)
                .style(muted)
                .width(Length::Fixed(105.0)),
        ]
        .spacing(4)
        .align_y(iced::Center),
    )
    .padding([5, 8])
    .style(|theme: &Theme| container::Style {
        background: Some(Background::Color(theme.palette().background.weak.color)),
        border: Border {
            color: theme.palette().background.neutral.color,
            width: 1.0,
            radius: 0.0.into(),
        },
        ..Default::default()
    })
    .width(Fill)
    .into()
}

fn editor_layer_row<'a>(
    index: usize,
    layer: &'a document::LayerStateLayer,
    color_open: bool,
    linetypes: std::sync::Arc<[String]>,
) -> Element<'a, Message> {
    let current_linetype = Some(layer.line_type.clone());
    let current_lineweight = Some(LwItem(layer.line_weight));
    let color = crate::ui::color_select::color_selector(
        layer.color,
        color_open,
        crate::ui::color_select::ColorExtras {
            by_layer: false,
            by_block: false,
            ..Default::default()
        },
        move |color| Message::LayerState(LayerStateMsg::EditorLayerColor(index, color)),
        Message::LayerState(LayerStateMsg::EditorLayerColorToggle(index)),
        Message::ColorWindow(ColorWindowMsg::OpenColorWindow(crate::ui::messages::ColorPickTarget::LayerState(index), layer.color)),
    );

    container(
        row![
            text(layer.layer_name.as_str())
                .size(11)
                .width(Length::Fixed(170.0)),
            bool_cell(!layer.off, index, LayerStateLayerFlag::On, 44.0),
            bool_cell(layer.frozen, index, LayerStateLayerFlag::Frozen, 54.0),
            bool_cell(layer.locked, index, LayerStateLayerFlag::Locked, 44.0),
            bool_cell(layer.plottable, index, LayerStateLayerFlag::Plot, 44.0),
            bool_cell(
                layer.new_viewport_frozen,
                index,
                LayerStateLayerFlag::NewViewport,
                54.0
            ),
            container(color).width(Length::Fixed(135.0)),
            crate::ui::dropdown_list::pick_list(current_linetype, linetypes, |value| value
                .to_string(),)
            .on_select(move |value| Message::LayerState(LayerStateMsg::EditorLayerLinetype(index, value)))
            .text_size(11)
            .padding([3, 5])
            .width(Length::Fixed(150.0)),
            crate::ui::dropdown_list::pick_list(current_lineweight, lw_options(), |value| value
                .to_string(),)
            .on_select(move |item: LwItem| {
                Message::LayerState(LayerStateMsg::EditorLayerLineweight(index, item.0))
            })
            .text_size(11)
            .padding([3, 5])
            .width(Length::Fixed(115.0)),
            text_input(t!("Default").as_ref(), &layer.plot_style)
                .on_input(move |value| Message::LayerState(LayerStateMsg::EditorLayerPlotStyle(index, value)))
                .size(11)
                .padding([3, 5])
                .width(Length::Fixed(135.0)),
            crate::ui::dropdown_list::pick_list(
                Some(TransparencyItem(layer.transparency)),
                transparency_options(layer.transparency),
                |value| value.to_string(),
            )
            .on_select(move |item| Message::LayerState(LayerStateMsg::EditorLayerTransparency(index, item.0)))
            .text_size(11)
            .padding([3, 5])
            .width(Length::Fixed(105.0)),
        ]
        .spacing(4)
        .align_y(iced::Center),
    )
    .padding([3, 8])
    .style(move |theme: &Theme| container::Style {
        background: (index % 2 == 1)
            .then_some(Background::Color(theme.palette().background.weak.color)),
        ..Default::default()
    })
    .width(Fill)
    .into()
}

pub fn view_editor<'a>(
    state: &'a LayerState,
    filter: &'a str,
    color_open: Option<usize>,
    linetypes: std::sync::Arc<[String]>,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let properties = [
        (t!("On / Off"), LayerStateProperty::On),
        (t!("Freeze"), LayerStateProperty::Frozen),
        (t!("Lock"), LayerStateProperty::Locked),
        (t!("Plot"), LayerStateProperty::Plot),
        (t!("New VP"), LayerStateProperty::NewViewport),
        (t!("Color"), LayerStateProperty::Color),
        (t!("Linetype"), LayerStateProperty::LineType),
        (t!("Lineweight"), LayerStateProperty::LineWeight),
        (t!("Plot style"), LayerStateProperty::PlotStyle),
        (t!("Transparency"), LayerStateProperty::Transparency),
    ];
    let mask_controls = properties
        .into_iter()
        .fold(row![].spacing(5), |row, (label, property)| {
            row.push(mask_button(state, label, property))
        });

    let layer_names: Vec<String> = state
        .layers
        .iter()
        .map(|layer| layer.layer_name.clone())
        .collect();
    let query: Cow<str> = if filter.trim().is_empty() {
        Cow::Borrowed("")
    } else {
        Cow::Owned(filter.trim().to_lowercase())
    };
    let rows = state
        .layers
        .iter()
        .enumerate()
        .filter(|(_, layer)| {
            query.is_empty() || layer.layer_name.to_lowercase().contains(query.as_ref())
        })
        .fold(column![].spacing(0), |rows, (index, layer)| {
            rows.push(editor_layer_row(
                index,
                layer,
                color_open == Some(index),
                std::sync::Arc::clone(&linetypes),
            ))
        });

    container(
        column![
            row![
                text(t!("Name")).size(10).style(muted),
                text_input(t!("Layer state name").as_ref(), &state.name)
                    .on_input(|v0| Message::LayerState(LayerStateMsg::EditorName(v0)))
                    .size(11)
                    .padding([3, 6])
                    .width(Length::Fixed(220.0)),
                text(t!("Description")).size(10).style(muted),
                text_input(t!("Optional description").as_ref(), &state.description)
                    .on_input(|v0| Message::LayerState(LayerStateMsg::EditorDescription(v0)))
                    .size(11)
                    .padding([3, 6])
                    .width(sizing.width),
            ]
            .spacing(8)
            .align_y(iced::Center),
            row![
                text(t!("%{n} saved layers", n = state.layers.len()))
                    .size(10)
                    .style(muted),
                Space::new().width(sizing.width),
                text(t!("Current layer")).size(10).style(muted),
                crate::ui::dropdown_list::pick_list(
                    Some(state.current_layer.clone()),
                    layer_names,
                    |value| { value.to_string() },
                )
                .on_select(|v0| Message::LayerState(LayerStateMsg::EditorCurrentLayer(v0)))
                .text_size(11)
                .padding([3, 6])
                .width(Length::Fixed(180.0)),
            ]
            .spacing(8)
            .align_y(iced::Center),
            hdivider(sizing.width),
            text(t!("Properties restored by this state"))
                .size(10)
                .style(muted),
            mask_controls,
            row![
                text(t!("Saved layer values")).size(12),
                Space::new().width(sizing.width),
                text_input(t!("Search layers…").as_ref(), filter)
                    .on_input(|v0| Message::LayerState(LayerStateMsg::EditorFilter(v0)))
                    .size(11)
                    .padding([4, 7])
                    .width(Length::Fixed(190.0)),
            ]
            .align_y(iced::Center),
            container(
                column![editor_header(), scrollable(rows).height(sizing.height)]
                    .spacing(0)
                    .height(sizing.height),
            )
            .height(sizing.height)
            .style(|theme: &Theme| container::Style {
                border: Border {
                    color: theme.palette().background.neutral.color,
                    width: 1.0,
                    radius: 3.0.into(),
                },
                ..Default::default()
            }),
            row![
                text(t!(
                    "Changes affect the saved state only; the drawing is unchanged until Restore."
                ))
                .size(10)
                .style(muted),
                Space::new().width(sizing.width),
                button(text(t!("Cancel")).size(11))
                    .on_press(Message::LayerState(LayerStateMsg::EditorCancel))
                    .style(button::secondary)
                    .padding([5, 12]),
                button(text(t!("Save Changes")).size(11))
                    .on_press(crate::ui::style::form::on_enter(Message::LayerState(
                        LayerStateMsg::EditorSave,
                    )))
                    .style(button::primary)
                    .padding([5, 12]),
            ]
            .spacing(7)
            .align_y(iced::Center),
        ]
        .spacing(8)
        .height(sizing.height),
    )
    .padding(12)
    .width(sizing.width)
    .height(sizing.height)
    .into()
}

/// The Layer States Manager: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum LayerStateMsg {
    // ── Layer State Manager ─────────────────────────────────────────────
    ManagerOpen,
    ManagerSelect(String),
    /// The list of states scrolled.
    ManagerListScrolled(ListView),
    ManagerNew,
    ManagerFilter(String),
    ManagerName(String),
    ManagerDescription(String),
    ManagerSave,
    ManagerRestore,
    ManagerDelete,
    ManagerEdit,
    EditorMaskToggle(LayerStateProperty),
    EditorLayerFlagToggle(usize, LayerStateLayerFlag),
    EditorLayerColorToggle(usize),
    EditorLayerColor(usize, document::types::Color),
    EditorLayerLinetype(usize, String),
    EditorLayerLineweight(usize, document::types::LineWeight),
    EditorLayerPlotStyle(usize, String),
    EditorLayerTransparency(usize, Option<document::types::Transparency>),
    EditorName(String),
    EditorDescription(String),
    EditorCurrentLayer(String),
    EditorFilter(String),
    EditorSave,
    EditorCancel,
}

/// The Layer States Manager and editor's working state.
#[derive(Debug, Default)]
pub struct LayerStateEditor {
    /// The saved state the manager has selected.
    pub selected: Option<String>,
    pub name_buf: String,
    pub description_buf: String,
    pub filter: String,
    /// Up and Down in the manager's list.
    pub list_keys: ListKeys,
    /// The rows the list had when it last reported its scroll. A list that
    /// fits reports nothing, so with another count the view is out of date.
    pub list_view_rows: usize,
    /// The state the editor is changing; `None` while the editor is shut.
    pub edit_draft: Option<LayerState>,
    pub edit_filter: String,
    /// The layer row whose color picker is open.
    pub edit_color_open: Option<usize>,
}

impl LayerStateEditor {
    /// Drops the editor's draft and its view state.
    pub fn close_editor(&mut self) {
        self.edit_draft = None;
        self.edit_filter.clear();
        self.edit_color_open = None;
    }

    /// Applies a message that only edits this state. Hands back the
    /// messages that need the drawing, for the application to handle.
    pub fn edit(&mut self, msg: LayerStateMsg) -> Option<LayerStateMsg> {
        fn layer(
            draft: &mut Option<LayerState>,
            index: usize,
        ) -> Option<&mut document::LayerStateLayer> {
            draft.as_mut().and_then(|state| state.layers.get_mut(index))
        }
        match msg {
            LayerStateMsg::ManagerFilter(value) => {
                self.list_keys.active = false;
                self.filter = value;
            }
            LayerStateMsg::ManagerName(value) => {
                self.list_keys.active = false;
                self.name_buf = value;
            }
            LayerStateMsg::ManagerDescription(value) => {
                self.list_keys.active = false;
                self.description_buf = value;
            }
            LayerStateMsg::EditorMaskToggle(property) => {
                let flag = match property {
                    LayerStateProperty::On => LayerStateMask::ON,
                    LayerStateProperty::Frozen => LayerStateMask::FROZEN,
                    LayerStateProperty::Locked => LayerStateMask::LOCKED,
                    LayerStateProperty::Plot => LayerStateMask::PLOT,
                    LayerStateProperty::NewViewport => LayerStateMask::NEW_VIEWPORT,
                    LayerStateProperty::Color => LayerStateMask::COLOR,
                    LayerStateProperty::LineType => LayerStateMask::LINE_TYPE,
                    LayerStateProperty::LineWeight => LayerStateMask::LINE_WEIGHT,
                    LayerStateProperty::PlotStyle => LayerStateMask::PLOT_STYLE,
                    LayerStateProperty::Transparency => LayerStateMask::TRANSPARENCY,
                };
                if let Some(state) = self.edit_draft.as_mut() {
                    state.mask = LayerStateMask::from_bits(state.mask.bits() ^ flag.bits());
                }
            }
            LayerStateMsg::EditorLayerFlagToggle(index, flag) => {
                if let Some(layer) = layer(&mut self.edit_draft, index) {
                    match flag {
                        LayerStateLayerFlag::On => layer.off = !layer.off,
                        LayerStateLayerFlag::Frozen => layer.frozen = !layer.frozen,
                        LayerStateLayerFlag::Locked => layer.locked = !layer.locked,
                        LayerStateLayerFlag::Plot => layer.plottable = !layer.plottable,
                        LayerStateLayerFlag::NewViewport => {
                            layer.new_viewport_frozen = !layer.new_viewport_frozen
                        }
                    }
                }
            }
            LayerStateMsg::EditorLayerColorToggle(index) => {
                self.edit_color_open = (self.edit_color_open != Some(index)).then_some(index);
            }
            LayerStateMsg::EditorLayerColor(index, color) => {
                if let Some(layer) = layer(&mut self.edit_draft, index) {
                    layer.color = color;
                }
                self.edit_color_open = None;
            }
            LayerStateMsg::EditorLayerLinetype(index, value) => {
                if let Some(layer) = layer(&mut self.edit_draft, index) {
                    layer.line_type = value;
                }
            }
            LayerStateMsg::EditorLayerLineweight(index, value) => {
                if let Some(layer) = layer(&mut self.edit_draft, index) {
                    layer.line_weight = value;
                }
            }
            LayerStateMsg::EditorLayerPlotStyle(index, value) => {
                if let Some(layer) = layer(&mut self.edit_draft, index) {
                    layer.plot_style = value;
                }
            }
            LayerStateMsg::EditorLayerTransparency(index, value) => {
                if let Some(layer) = layer(&mut self.edit_draft, index) {
                    layer.transparency = value;
                }
            }
            LayerStateMsg::EditorName(value) => {
                if let Some(state) = self.edit_draft.as_mut() {
                    state.name = value;
                }
            }
            LayerStateMsg::EditorDescription(value) => {
                if let Some(state) = self.edit_draft.as_mut() {
                    state.description = value;
                }
            }
            LayerStateMsg::EditorCurrentLayer(value) => {
                if let Some(state) = self.edit_draft.as_mut() {
                    state.current_layer = value;
                }
            }
            LayerStateMsg::EditorFilter(value) => self.edit_filter = value,
            other => return Some(other),
        }
        None
    }
}
